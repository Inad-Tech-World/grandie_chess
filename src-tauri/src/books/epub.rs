//! EPUB books. An EPUB is a zip of web pages with a reading order (the
//! "spine") and a table of contents. The pages' text and pictures are taken
//! out here; nothing in the book is ever run or shown as a web page.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use dom_query::{Document, NodeRef};
use sha2::{Digest, Sha256};

use super::store::NewChapter;
use super::{RawBlock, RawChapter, Run};
use crate::error::{Error, Result};

/// No single file inside a book is read past this size.
const MAX_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
/// Text in front of the first chapter is kept as a chapter of its own only
/// when there is this much of it (a title page isn't a chapter).
const MIN_FRONT_MATTER_CHARS: usize = 400;

/// What was taken out of an EPUB file.
pub struct EpubBook {
    pub title: Option<String>,
    pub author: Option<String>,
    pub chapters: Vec<NewChapter>,
    /// Pictures the text shows, by the file name they are stored under.
    pub images: Vec<(String, Vec<u8>)>,
    pub cover: Option<Vec<u8>>,
}

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

fn read_entry(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let entry = zip.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry.take(MAX_ENTRY_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn read_text(zip: &mut Zip, name: &str) -> Option<String> {
    read_entry(zip, name).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `href` as written in the file at `base`, as a path inside the zip:
/// "../Images/a%20b.png#x" from "OEBPS/Text/ch1.xhtml" is "OEBPS/Images/a b.png".
fn resolve(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or("");
    let decoded = percent_decode(href);
    let mut parts: Vec<&str> = match base.rfind('/') {
        Some(i) if !decoded.starts_with('/') => base[..i].split('/').collect(),
        _ => Vec::new(),
    };
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn clean(text: &str) -> String {
    text.replace('\u{a0}', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn name_of(node: &NodeRef) -> String {
    node.node_name().map(|n| n.to_lowercase()).unwrap_or_default()
}

/// An EPUB with copy protection can't be read (and getting around it isn't
/// this app's business). Fonts scrambled the standard way aren't protection.
fn check_not_protected(zip: &mut Zip) -> Result<()> {
    let protected = || Error::other("This EPUB is copy-protected (DRM), so it can't be read. A copy without protection can be added.");
    if zip.by_name("META-INF/rights.xml").is_ok() {
        return Err(protected());
    }
    if let Some(xml) = read_text(zip, "META-INF/encryption.xml") {
        let doc = Document::from(xml);
        for node in doc.root().descendants() {
            if name_of(&node).ends_with("encryptionmethod") {
                let algorithm = node.attr("algorithm").map(|a| a.to_string()).unwrap_or_default();
                if !algorithm.contains("idpf.org/2008/embedding") && !algorithm.contains("ns.adobe.com/pdf/enc") {
                    return Err(protected());
                }
            }
        }
    }
    Ok(())
}

struct Manifest {
    title: Option<String>,
    author: Option<String>,
    /// Pages in reading order.
    spine: Vec<String>,
    nav: Option<String>,
    ncx: Option<String>,
    cover: Option<String>,
}

fn manifest(zip: &mut Zip) -> Result<Manifest> {
    let not_epub = || Error::other("That file isn't a readable EPUB (its contents list is missing).");
    let container = read_text(zip, "META-INF/container.xml").ok_or_else(not_epub)?;
    let opf_path = Document::from(container)
        .root()
        .descendants()
        .into_iter()
        .find(|n| name_of(n) == "rootfile")
        .and_then(|n| n.attr("full-path"))
        .map(|p| p.to_string())
        .ok_or_else(not_epub)?;
    let opf = read_text(zip, &opf_path).ok_or_else(not_epub)?;
    let doc = Document::from(opf);
    let nodes = doc.root().descendants();
    let text_of = |tag: &str| nodes.iter().find(|n| name_of(n) == tag).map(|n| clean(&n.text())).filter(|t| !t.is_empty());

    // id -> (path, media type, properties)
    let mut items: HashMap<String, (String, String, String)> = HashMap::new();
    for n in nodes.iter().filter(|n| name_of(n) == "item") {
        if let (Some(id), Some(href)) = (n.attr("id"), n.attr("href")) {
            let media = n.attr("media-type").map(|m| m.to_string()).unwrap_or_default();
            let properties = n.attr("properties").map(|m| m.to_string()).unwrap_or_default();
            items.insert(id.to_string(), (resolve(&opf_path, &href), media, properties));
        }
    }
    let spine: Vec<String> = nodes
        .iter()
        .filter(|n| name_of(n) == "itemref")
        .filter_map(|n| n.attr("idref"))
        .filter_map(|id| items.get(id.as_ref()).map(|i| i.0.clone()))
        .collect();
    if spine.is_empty() {
        return Err(not_epub());
    }
    let nav = items.values().find(|i| i.2.split_whitespace().any(|p| p == "nav")).map(|i| i.0.clone());
    let ncx = nodes
        .iter()
        .find(|n| name_of(n) == "spine")
        .and_then(|n| n.attr("toc"))
        .and_then(|id| items.get(id.as_ref()))
        .or_else(|| items.values().find(|i| i.1 == "application/x-dtbncx+xml"))
        .map(|i| i.0.clone());
    let cover = items
        .values()
        .find(|i| i.2.split_whitespace().any(|p| p == "cover-image"))
        .or_else(|| {
            // EPUB 2: <meta name="cover" content="the-item-id"/>
            let id =
                nodes.iter().find(|n| name_of(n) == "meta" && n.attr("name").is_some_and(|v| v.as_ref() == "cover"))?.attr("content")?;
            items.get(id.as_ref())
        })
        .filter(|i| i.1.starts_with("image/"))
        .map(|i| i.0.clone());
    Ok(Manifest { title: text_of("dc:title"), author: text_of("dc:creator"), spine, nav, ncx, cover })
}

/// A line of the table of contents: its title, the page it points to (and
/// the place in that page, when it names one) and how deep it is nested.
struct TocEntry {
    title: String,
    file: String,
    anchor: Option<String>,
    level: u8,
}

fn anchor_of(href: &str) -> Option<String> {
    href.split_once('#').map(|(_, a)| percent_decode(a)).filter(|a| !a.is_empty())
}

fn toc(zip: &mut Zip, manifest: &Manifest) -> Vec<TocEntry> {
    let mut entries = Vec::new();
    // EPUB 3: a page with <nav epub:type="toc"> holding nested lists of links.
    if let Some(path) = &manifest.nav {
        if let Some(html) = read_text(zip, path) {
            let doc = Document::from(html);
            let navs: Vec<NodeRef> = doc.root().descendants().into_iter().filter(|n| name_of(n) == "nav").collect();
            let toc_nav = navs.iter().find(|n| n.attr("epub:type").is_some_and(|t| t.contains("toc"))).or(navs.first());
            if let Some(nav) = toc_nav {
                for a in nav.descendants().into_iter().filter(|n| name_of(n) == "a") {
                    let Some(href) = a.attr("href") else { continue };
                    let depth = a.ancestors(None).iter().filter(|n| name_of(n) == "ol" || name_of(n) == "ul").count();
                    let title = clean(&a.text());
                    if !title.is_empty() {
                        entries.push(TocEntry {
                            title,
                            file: resolve(path, &href),
                            anchor: anchor_of(&href),
                            level: depth.saturating_sub(1).min(5) as u8,
                        });
                    }
                }
            }
        }
    }
    // EPUB 2: toc.ncx with nested <navPoint>s.
    if entries.is_empty() {
        if let Some(path) = &manifest.ncx {
            if let Some(xml) = read_text(zip, path) {
                let doc = Document::from(xml);
                for point in doc.root().descendants().into_iter().filter(|n| name_of(n) == "navpoint") {
                    let inside = point.descendants();
                    // Its own label and target come before any nested point.
                    let own = |tag: &str| inside.iter().take_while(|n| name_of(n) != "navpoint").find(|n| name_of(n) == tag).cloned();
                    let title = own("text").map(|n| clean(&n.immediate_text())).unwrap_or_default();
                    let Some(src) = own("content").and_then(|n| n.attr("src")) else { continue };
                    let depth = point.ancestors(None).iter().filter(|n| name_of(n) == "navpoint").count();
                    if !title.is_empty() {
                        entries.push(TocEntry { title, file: resolve(path, &src), anchor: anchor_of(&src), level: depth.min(5) as u8 });
                    }
                }
            }
        }
    }
    entries
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
}

/// Turns one page into blocks: headings, paragraphs of styled text, and
/// pictures.
struct PageReader<'a, 'z> {
    zip: &'a mut Zip<'z>,
    page: &'a str,
    images: &'a mut Vec<(String, Vec<u8>)>,
    /// Places in this page the table of contents points to.
    wanted: &'a [String],
    /// Where each of them is: the block that starts there.
    anchors: Vec<(String, usize)>,
    blocks: Vec<RawBlock>,
    runs: Vec<Run>,
}

const SKIPPED: &[&str] =
    &["script", "style", "head", "nav", "template", "noscript", "svg", "math", "iframe", "object", "audio", "video", "form"];
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "aside",
    "header",
    "footer",
    "main",
    "blockquote",
    "li",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "table",
    "tbody",
    "thead",
    "tr",
    "td",
    "th",
    "figure",
    "figcaption",
    "pre",
    "hr",
    "body",
    "center",
    "address",
];

impl PageReader<'_, '_> {
    fn flush(&mut self) {
        let mut runs = std::mem::take(&mut self.runs);
        // Tidy the spaces: none at the ends, one between words.
        if let Some(first) = runs.first_mut() {
            first.text = first.text.trim_start().to_string();
        }
        if let Some(last) = runs.last_mut() {
            last.text = last.text.trim_end().to_string();
        }
        runs.retain(|r| !r.text.is_empty());
        if !runs.is_empty() {
            self.blocks.push(RawBlock::Para { runs, page: None });
        }
    }

    fn text(&mut self, text: &str, style: Style) {
        let text = text.replace('\u{a0}', " ");
        if text.is_empty() {
            return;
        }
        let mut collapsed = String::with_capacity(text.len());
        let mut space = self.runs.last().is_none_or(|r| r.text.ends_with(' '));
        for c in text.chars() {
            if c.is_whitespace() {
                if !space {
                    collapsed.push(' ');
                }
                space = true;
            } else {
                collapsed.push(c);
                space = false;
            }
        }
        if collapsed.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.bold == style.bold && last.italic == style.italic => last.text.push_str(&collapsed),
            _ => self.runs.push(Run { text: collapsed, bold: style.bold, italic: style.italic, font: 0 }),
        }
    }

    /// Keep a picture the text shows; returns the name it is stored under.
    fn image(&mut self, src: &str) -> Option<String> {
        let path = resolve(self.page, src);
        let bytes = read_entry(self.zip, &path)?;
        let ext =
            path.rsplit('.').next().map(str::to_lowercase).filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp"))?;
        let name = format!("{}.{ext}", &hex::encode(Sha256::digest(&bytes))[..20]);
        if !self.images.iter().any(|(n, _)| *n == name) {
            self.images.push((name.clone(), bytes));
        }
        Some(name)
    }

    fn styled(node: &NodeRef, name: &str, style: Style) -> Style {
        let class = node.class().map(|c| c.to_lowercase()).unwrap_or_default();
        let css = node.attr("style").map(|c| c.to_lowercase().replace(' ', "")).unwrap_or_default();
        let weight = css.split("font-weight:").nth(1).map(|w| w.split(';').next().unwrap_or(""));
        Style {
            bold: style.bold && !matches!(weight, Some("normal" | "400"))
                || matches!(name, "b" | "strong")
                || class.split_whitespace().any(|c| c.contains("bold") || c == "b")
                || matches!(weight, Some(w) if w.starts_with("bold") || matches!(w, "600" | "700" | "800" | "900")),
            italic: style.italic
                || matches!(name, "i" | "em" | "cite")
                || class.split_whitespace().any(|c| c.contains("ital"))
                || css.contains("font-style:italic"),
        }
    }

    fn walk(&mut self, node: &NodeRef, style: Style) {
        if node.is_text() {
            return self.text(&node.text(), style);
        }
        if !node.is_element() {
            return;
        }
        let name = name_of(node);
        if SKIPPED.contains(&name.as_str()) || node.has_attr("hidden") {
            return;
        }
        // A place the table of contents points to: a chapter starts here.
        for id in [node.id_attr(), node.attr("name")].into_iter().flatten() {
            if self.wanted.iter().any(|w| w.as_str() == id.as_ref()) && !self.anchors.iter().any(|(a, _)| a.as_str() == id.as_ref()) {
                self.flush();
                self.anchors.push((id.to_string(), self.blocks.len()));
            }
        }
        if let Some(level) = name.strip_prefix('h').and_then(|l| l.parse::<u8>().ok()).filter(|l| (1..=6).contains(l)) {
            self.flush();
            let text = clean(&node.text());
            if !text.is_empty() {
                self.blocks.push(RawBlock::Heading { level: level - 1, text, page: None });
            }
            return;
        }
        match name.as_str() {
            "br" => return self.flush(),
            "img" | "image" => {
                let src = node.attr("src").or_else(|| node.attr("xlink:href")).or_else(|| node.attr("href"));
                // A picture in the middle of a sentence is a figurine or an
                // ornament, not a diagram.
                let inline = self.runs.iter().any(|r| !r.text.trim().is_empty());
                if let Some(image) = src.filter(|_| !inline).and_then(|s| self.image(&s)) {
                    self.flush();
                    let caption = node.attr("alt").map(|a| clean(&a)).filter(|a| {
                        a.len() > 3
                            && !["image", "illustration", "diagram", "figure", "picture"].iter().any(|w| a.to_lowercase().contains(w))
                    });
                    self.blocks.push(RawBlock::Figure { image: Some(image), board: None, caption, page: None });
                }
                return;
            }
            _ => {}
        }
        let block = BLOCKS.contains(&name.as_str());
        if block {
            self.flush();
        }
        let style = Self::styled(node, &name, style);
        for child in node.children() {
            self.walk(&child, style);
        }
        if block {
            self.flush();
        }
    }
}

/// A page's blocks, and where in them the places named in `wanted` are.
fn page_blocks(zip: &mut Zip, page: &str, wanted: &[String], images: &mut Vec<(String, Vec<u8>)>) -> (Vec<RawBlock>, Vec<(String, usize)>) {
    let Some(html) = read_text(zip, page) else { return (Vec::new(), Vec::new()) };
    let doc = Document::from(html);
    let body = doc.root().descendants().into_iter().find(|n| name_of(n) == "body").unwrap_or_else(|| doc.root());
    let mut reader = PageReader { zip, page, images, wanted, anchors: Vec::new(), blocks: Vec::new(), runs: Vec::new() };
    reader.walk(&body, Style::default());
    reader.flush();
    (reader.blocks, reader.anchors)
}

fn text_len(blocks: &[RawBlock]) -> usize {
    blocks
        .iter()
        .map(|b| match b {
            RawBlock::Heading { text, .. } => text.len(),
            RawBlock::Para { runs, .. } => runs.iter().map(|r| r.text.len()).sum(),
            RawBlock::Figure { .. } => 0,
        })
        .sum()
}

/// Read an EPUB: its title, its chapters (by the table of contents, in
/// reading order) and the pictures they show.
pub fn read(bytes: &[u8]) -> Result<EpubBook> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::other("That file isn't a readable EPUB."))?;
    check_not_protected(&mut zip)?;
    let manifest = manifest(&mut zip)?;
    let toc = toc(&mut zip, &manifest);
    let mut images = Vec::new();
    // Every page's blocks one after another, with where each page starts
    // and where the places the table of contents names are.
    let mut blocks: Vec<RawBlock> = Vec::new();
    let mut page_starts: Vec<usize> = Vec::new();
    let mut anchors: HashMap<(usize, String), usize> = HashMap::new();
    for (index, page) in manifest.spine.iter().enumerate() {
        let wanted: Vec<String> = toc.iter().filter(|e| e.file == *page).filter_map(|e| e.anchor.clone()).collect();
        let (page_blocks, page_anchors) = page_blocks(&mut zip, page, &wanted, &mut images);
        page_starts.push(blocks.len());
        for (anchor, at) in page_anchors {
            anchors.insert((index, anchor), blocks.len() + at);
        }
        blocks.extend(page_blocks);
    }

    // A chapter starts wherever the table of contents points (the first
    // entry for a place names it) and runs to the next such place.
    let mut starts: Vec<(usize, String, u8)> = Vec::new();
    for entry in &toc {
        let Some(page) = manifest.spine.iter().position(|p| *p == entry.file) else { continue };
        let at = entry.anchor.as_ref().and_then(|a| anchors.get(&(page, a.clone())).copied()).unwrap_or(page_starts[page]);
        if !starts.iter().any(|(s, _, _)| *s == at) {
            starts.push((at, entry.title.clone(), entry.level));
        }
    }
    starts.sort_by_key(|(at, _, _)| *at);
    if starts.is_empty() {
        // No usable table of contents: every page is a chapter, named by
        // its first heading.
        for (index, start) in page_starts.iter().enumerate() {
            let end = page_starts.get(index + 1).copied().unwrap_or(blocks.len());
            let heading =
                blocks[*start..end].iter().find_map(|b| if let RawBlock::Heading { text, .. } = b { Some(text.clone()) } else { None });
            starts.push((*start, heading.unwrap_or_default(), 0));
        }
    } else if starts[0].0 > 0 && text_len(&blocks[..starts[0].0]) >= MIN_FRONT_MATTER_CHARS {
        starts.insert(0, (0, manifest.title.clone().unwrap_or_else(|| "Beginning".into()), 0));
    }

    let mut chapters = Vec::new();
    for (n, (start, title, level)) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(blocks.len(), |(next, _, _)| *next);
        let blocks = blocks[*start..end].to_vec();
        if text_len(&blocks) == 0 && !blocks.iter().any(|b| matches!(b, RawBlock::Figure { .. })) {
            continue;
        }
        chapters.push(NewChapter {
            title: title.clone(),
            level: *level,
            page_from: None,
            page_to: None,
            raw: Some(RawChapter::Blocks { blocks }),
        });
    }
    if chapters.is_empty() {
        return Err(Error::other("No text could be read from that EPUB."));
    }
    let cover = manifest.cover.as_deref().and_then(|path| read_entry(&mut zip, path));
    Ok(EpubBook { title: manifest.title, author: manifest.author, chapters, images, cover })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A small EPUB built in memory from (path, contents) pairs.
    pub(crate) fn epub(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut out);
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            for (path, contents) in files {
                zip.start_file(*path, options).unwrap();
                zip.write_all(contents).unwrap();
            }
            zip.finish().unwrap();
        }
        out.into_inner()
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;

    const OPF: &str = r#"<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>My System of Openings</dc:title><dc:creator>A. Writer</dc:creator></metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="t" href="Text/title.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1" href="Text/ch1.xhtml" media-type="application/xhtml+xml"/>
    <item id="c1b" href="Text/ch1b.xhtml" media-type="application/xhtml+xml"/>
    <item id="c2" href="Text/ch2.xhtml" media-type="application/xhtml+xml"/>
    <item id="d1" href="Images/d%201.png" media-type="image/png"/>
    <item id="cov" href="Images/cover.jpg" media-type="image/jpeg" properties="cover-image"/>
  </manifest>
  <spine><itemref idref="t"/><itemref idref="c1"/><itemref idref="c1b"/><itemref idref="c2"/></spine>
</package>"#;

    const NAV: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol>
  <li><a href="Text/ch1.xhtml">1. The Open Games</a><ol><li><a href="Text/ch1.xhtml#italian">The Italian</a></li></ol></li>
  <li><a href="Text/ch2.xhtml">2. The Sicilian</a></li>
</ol></nav></body></html>"#;

    const CH1: &str = r#"<html><head><title>x</title><style>p{color:red}</style></head><body>
<h1>The Open Games</h1>
<p class="main"><b>1.e4 e5 2.Nf3 Nc6</b></p>
<p>Both sides develop.&nbsp;White can now choose <i>3.Bb5</i> or the &#8220;Italian&#8221;:</p>
<p><span style="font-weight: bold">3.Bc4</span><br/>A quiet move.</p>
<div class="figure"><img src="../Images/d%201.png" alt="Diagram 1"/></div>
<script>alert(1)</script>
</body></html>"#;

    fn sample() -> Vec<u8> {
        epub(&[
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", OPF.as_bytes()),
            ("OEBPS/nav.xhtml", NAV.as_bytes()),
            ("OEBPS/Text/title.xhtml", b"<html><body><h1>My System of Openings</h1><p>A. Writer</p></body></html>"),
            ("OEBPS/Text/ch1.xhtml", CH1.as_bytes()),
            ("OEBPS/Text/ch1b.xhtml", b"<html><body><p><strong>3...Bc5</strong> and the game is level.</p></body></html>"),
            ("OEBPS/Text/ch2.xhtml", b"<html><body><h1>The Sicilian</h1><p><b>1.e4 c5</b></p></body></html>"),
            ("OEBPS/Images/d 1.png", b"\x89PNG not really"),
            ("OEBPS/Images/cover.jpg", b"\xff\xd8 cover"),
        ])
    }

    #[test]
    fn reads_title_chapters_text_and_pictures() {
        let book = read(&sample()).unwrap();
        assert_eq!(book.title.as_deref(), Some("My System of Openings"));
        assert_eq!(book.author.as_deref(), Some("A. Writer"));
        assert_eq!(book.cover.as_deref(), Some(&b"\xff\xd8 cover"[..]));
        // The title page is too short to be a chapter; the two pages of
        // chapter 1 are one chapter.
        assert_eq!(book.chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["1. The Open Games", "2. The Sicilian"]);
        let Some(RawChapter::Blocks { blocks }) = &book.chapters[0].raw else { panic!("no text") };
        let shown: Vec<String> = blocks
            .iter()
            .map(|b| match b {
                RawBlock::Heading { text, .. } => format!("# {text}"),
                RawBlock::Para { runs, .. } => runs
                    .iter()
                    .map(|r| {
                        if r.bold {
                            format!("**{}**", r.text)
                        } else if r.italic {
                            format!("_{}_", r.text)
                        } else {
                            r.text.clone()
                        }
                    })
                    .collect(),
                RawBlock::Figure { image, .. } => format!("[image {}]", image.is_some()),
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                "# The Open Games",
                "**1.e4 e5 2.Nf3 Nc6**",
                "Both sides develop. White can now choose _3.Bb5_ or the “Italian”:",
                "**3.Bc4**",
                "A quiet move.",
                "[image true]",
                "**3...Bc5** and the game is level.",
            ]
        );
        assert_eq!(book.images.len(), 1);
        assert!(book.images[0].0.ends_with(".png"));
    }

    #[test]
    fn the_moves_of_an_epub_chapter_land_on_the_board() {
        let book = read(&sample()).unwrap();
        let Some(raw) = &book.chapters[0].raw else { panic!() };
        let content = crate::books::prepare(raw);
        assert_eq!(content.stats.moves, 7);
        assert_eq!(content.stats.placed, 7);
        let pgn = crate::game::pgn::write_pgn(&content.games[0].tree);
        assert!(pgn.contains("1. e4 e5 2. Nf3 Nc6 3. Bc4 (3. Bb5) 3... Bc5"), "{pgn}");
    }

    #[test]
    fn an_old_style_contents_file_works_too() {
        let opf = OPF
            .replace(
                r#"<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>"#,
                r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#,
            )
            .replace("<spine>", r#"<spine toc="ncx">"#);
        let ncx = r#"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/"><navMap>
<navPoint id="a"><navLabel><text>Open Games</text></navLabel><content src="Text/ch1.xhtml"/>
  <navPoint id="a1"><navLabel><text>Italian</text></navLabel><content src="Text/ch1b.xhtml"/></navPoint>
</navPoint>
<navPoint id="b"><navLabel><text>Sicilian</text></navLabel><content src="Text/ch2.xhtml"/></navPoint>
</navMap></ncx>"#;
        let bytes = epub(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/toc.ncx", ncx.as_bytes()),
            ("OEBPS/Text/title.xhtml", b"<html><body><p>Title</p></body></html>"),
            ("OEBPS/Text/ch1.xhtml", CH1.as_bytes()),
            ("OEBPS/Text/ch1b.xhtml", b"<html><body><p>More.</p></body></html>"),
            ("OEBPS/Text/ch2.xhtml", b"<html><body><p>Last.</p></body></html>"),
        ]);
        let book = read(&bytes).unwrap();
        let chapters: Vec<(&str, u8)> = book.chapters.iter().map(|c| (c.title.as_str(), c.level)).collect();
        assert_eq!(chapters, vec![("Open Games", 0), ("Italian", 1), ("Sicilian", 0)]);
    }

    #[test]
    fn chapters_can_start_in_the_middle_of_a_page() {
        // One long page, with the contents pointing at places inside it.
        let opf = r#"<package><metadata><dc:title>One Page</dc:title></metadata><manifest><item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/><item id="a" href="all.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let nav = r#"<html><body><nav epub:type="toc"><ol><li><a href="all.xhtml#one">Openings</a></li><li><a href="all.xhtml#two">Endings</a></li></ol></nav></body></html>"#;
        let page = r#"<html><body><p>Title page.</p><h2 id="one">Openings</h2><p>1.e4 e5</p><p><a id="two"></a>Endings begin here.</p><p>The king is strong.</p></body></html>"#;
        let book = read(&epub(&[
            ("META-INF/container.xml", CONTAINER.replace("OEBPS/", "").as_bytes()),
            ("content.opf", opf.as_bytes()),
            ("nav.xhtml", nav.as_bytes()),
            ("all.xhtml", page.as_bytes()),
        ]))
        .unwrap();
        let chapters: Vec<(String, usize)> = book
            .chapters
            .iter()
            .map(|c| (c.title.clone(), if let Some(RawChapter::Blocks { blocks }) = &c.raw { blocks.len() } else { 0 }))
            .collect();
        assert_eq!(chapters, vec![("Openings".to_string(), 2), ("Endings".to_string(), 2)]);
    }

    #[test]
    fn protected_and_broken_files_are_refused() {
        let enc = r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><EncryptedData xmlns="http://www.w3.org/2001/04/xmlenc#"><EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes128-cbc"/></EncryptedData></encryption>"#;
        let protected = epub(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("META-INF/encryption.xml", enc.as_bytes()),
            ("OEBPS/content.opf", OPF.as_bytes()),
        ]);
        assert!(read(&protected).err().unwrap().to_string().contains("copy-protected"));
        // Scrambled fonts alone are fine.
        let fonts = enc.replace("http://www.w3.org/2001/04/xmlenc#aes128-cbc", "http://www.idpf.org/2008/embedding");
        let mut files: Vec<(&str, &[u8])> = vec![("META-INF/encryption.xml", fonts.as_bytes())];
        let sample_files: Vec<(&str, &[u8])> = vec![
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", OPF.as_bytes()),
            ("OEBPS/nav.xhtml", NAV.as_bytes()),
            ("OEBPS/Text/ch1.xhtml", CH1.as_bytes()),
            ("OEBPS/Text/ch2.xhtml", b"<html><body><p>x</p></body></html>"),
        ];
        files.extend(sample_files);
        assert!(read(&epub(&files)).is_ok());
        assert!(read(b"PK not a zip").is_err());
        assert!(read(&epub(&[("hello.txt", b"hi")])).err().unwrap().to_string().contains("isn't a readable EPUB"));
    }

    #[test]
    fn paths_inside_the_book_are_resolved() {
        assert_eq!(resolve("OEBPS/Text/ch1.xhtml", "../Images/a%20b.png#x"), "OEBPS/Images/a b.png");
        assert_eq!(resolve("OEBPS/content.opf", "Text/ch1.xhtml"), "OEBPS/Text/ch1.xhtml");
        assert_eq!(resolve("content.opf", "ch1.xhtml"), "ch1.xhtml");
        // A path can't climb out of the book.
        assert_eq!(resolve("a/b.xhtml", "../../../etc/passwd"), "etc/passwd");
    }
}
