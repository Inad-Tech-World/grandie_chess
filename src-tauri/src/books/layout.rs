//! Putting a PDF page back together. pdf.js (in the app's window) gives
//! every piece of text with its place on the page and its font; here the
//! pieces become lines, columns and paragraphs again, running heads and
//! page numbers are dropped, and diagrams drawn with a chess font are read
//! as positions.
//!
//! The input is plain data ([`PdfExtract`]), so everything here is tested
//! from saved page dumps (see `scripts/pdf-dump.ts`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::{RawBlock, Run};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PdfFont {
    pub name: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    /// A font that draws chess diagrams: every character is a square.
    #[serde(default)]
    pub diagram: bool,
}

/// A piece of text: where its baseline starts (points from the page's top
/// left), its width, its font size and its font (an index into the fonts).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PdfItem {
    pub s: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub f: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct PdfRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PdfPage {
    /// Page number, from 1.
    pub n: u32,
    pub w: f32,
    pub h: f32,
    pub items: Vec<PdfItem>,
    #[serde(default)]
    pub images: Vec<PdfRect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PdfExtract {
    pub fonts: Vec<PdfFont>,
    pub pages: Vec<PdfPage>,
}

// ------------------------------------------------------- font diagrams

/// What a character of a diagram font draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cell {
    /// A square: its piece as a FEN letter, or empty.
    Square(Option<char>),
    /// The frame around the board, or a coordinate.
    Border,
}

/// The chess fonts of Armando Marroquin (Merida, Alpha, Leipzig, Cases,
/// Condal, ...), which most typeset chess books use: lower case is a piece
/// on a light square, upper case the same piece on a dark one.
fn marroquin(c: char) -> Option<Cell> {
    let piece = match c.to_ascii_lowercase() {
        'p' => 'P',
        'n' => 'N',
        'b' => 'B',
        'r' => 'R',
        'q' => 'Q',
        'k' => 'K',
        'o' => 'p',
        'm' => 'n',
        'v' => 'b',
        't' => 'r',
        'w' => 'q',
        'l' => 'k',
        _ => {
            return match c {
                ' ' | '+' | '*' | '\u{a0}' => Some(Cell::Square(None)),
                '!'..='/' | '1'..='9' | '<'..='>' | '[' | ']' | '\u{c0}'..='\u{cf}' => Some(Cell::Border),
                _ => None,
            }
        }
    };
    Some(Cell::Square(Some(piece)))
}

/// New in Chess's diagram font: letters by piece, their case by the colour
/// of the square.
fn new_in_chess(c: char) -> Option<Cell> {
    let piece = match c.to_ascii_lowercase() {
        'i' => 'P',
        'n' => 'N',
        'b' => 'B',
        'r' => 'R',
        'q' => 'Q',
        'k' => 'K',
        'j' => 'p',
        's' => 'n',
        'l' => 'b',
        't' => 'r',
        'd' => 'q',
        'm' => 'k',
        '.' | '_' | ' ' => return Some(Cell::Square(None)),
        _ => return None,
    };
    Some(Cell::Square(Some(piece)))
}

fn decoder(font: &str) -> fn(char) -> Option<Cell> {
    if font.to_lowercase().contains("roest") {
        new_in_chess
    } else {
        marroquin
    }
}

/// Symbol fonts put their characters in a private range (U+F000 plus the
/// character's code in the font): give them back as the characters.
fn font_char(c: char) -> char {
    match c as u32 {
        code @ 0xf020..=0xf0ff => char::from_u32(code - 0xf000).unwrap_or(c),
        _ => c,
    }
}

#[derive(Clone, Copy)]
struct Glyph {
    x: f32,
    y: f32,
    size: f32,
    c: char,
}

/// A diagram read from a page: its board and where it is.
struct FontDiagram {
    board: String,
    rect: PdfRect,
}

fn board_fen(rows: &[Vec<Option<char>>]) -> String {
    rows.iter()
        .map(|row| {
            let mut out = String::new();
            let mut empty = 0;
            for square in row {
                match square {
                    Some(p) => {
                        if empty > 0 {
                            out.push_str(&empty.to_string());
                            empty = 0;
                        }
                        out.push(*p);
                    }
                    None => empty += 1,
                }
            }
            if empty > 0 {
                out.push_str(&empty.to_string());
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The diagrams drawn on a page with one diagram font: rows of squares, one
/// character each, eight rows under each other.
fn font_diagrams(glyphs: &[Glyph], decode: fn(char) -> Option<Cell>) -> Vec<FontDiagram> {
    // Lines of glyphs, top to bottom.
    let mut sorted: Vec<Glyph> = glyphs.to_vec();
    sorted.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut lines: Vec<Vec<Glyph>> = Vec::new();
    for g in sorted {
        match lines.last_mut() {
            Some(line) if (line[0].y - g.y).abs() < g.size * 0.3 => line.push(g),
            _ => lines.push(vec![g]),
        }
    }
    // A row of a board: eight squares side by side, each one glyph wide.
    struct Row {
        x: f32,
        y: f32,
        size: f32,
        squares: Vec<Option<char>>,
    }
    let mut rows: Vec<Row> = Vec::new();
    for line in &mut lines {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        // Some books print every square twice (board, then pieces).
        line.dedup_by(|b, a| (a.x - b.x).abs() < a.size * 0.3);
        let mut start = 0;
        for i in 1..=line.len() {
            let ends = i == line.len() || line[i].x - line[i - 1].x > line[i - 1].size * 1.5;
            if !ends {
                continue;
            }
            let segment = &line[start..i];
            start = i;
            let cells: Vec<(f32, Cell)> = segment.iter().filter_map(|g| decode(g.c).map(|cell| (g.x, cell))).collect();
            if cells.len() != segment.len() {
                continue;
            }
            let squares: Vec<(f32, Option<char>)> =
                cells.iter().filter_map(|(x, c)| if let Cell::Square(p) = c { Some((*x, *p)) } else { None }).collect();
            if squares.len() == 8 {
                rows.push(Row {
                    x: squares[0].0,
                    y: segment[0].y,
                    size: segment[0].size,
                    squares: squares.into_iter().map(|(_, p)| p).collect(),
                });
            }
        }
    }
    // Eight rows at the same place across, one under another.
    rows.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut diagrams = Vec::new();
    let mut i = 0;
    while i + 8 <= rows.len() {
        let stack = &rows[i..i + 8];
        let aligned =
            stack.windows(2).all(|w| (w[0].x - w[1].x).abs() < w[0].size * 0.5 && (w[1].y - w[0].y - w[0].size).abs() < w[0].size * 0.35);
        let board: Vec<Vec<Option<char>>> = stack.iter().map(|r| r.squares.clone()).collect();
        let kings = |k: char| board.iter().flatten().filter(|p| **p == Some(k)).count();
        if aligned && kings('K') == 1 && kings('k') == 1 {
            let size = stack[0].size;
            diagrams.push(FontDiagram {
                board: board_fen(&board),
                rect: PdfRect { x: stack[0].x, y: stack[0].y - size, w: size * 8.0, h: size * 8.0 },
            });
            i += 8;
        } else {
            i += 1;
        }
    }
    diagrams
}

// ------------------------------------------------------------- text lines

/// A stretch of text on one line: a whole line of a column, or the part of a
/// line that belongs to one column.
#[derive(Clone, Debug)]
struct Fragment {
    x0: f32,
    x1: f32,
    /// Baseline.
    y: f32,
    /// Font size of most of its text.
    size: f32,
    runs: Vec<Run>,
}

impl Fragment {
    fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn bold_start(&self) -> bool {
        self.runs.first().is_some_and(|r| r.bold)
    }
}

/// Something on the page in reading order: a line of text or a figure.
#[derive(Clone, Debug)]
enum Piece {
    Line(Fragment),
    Figure { rect: PdfRect, board: Option<String>, image: Option<String>, caption: Option<String> },
}

impl Piece {
    /// Where it stands down the page: a line by its baseline, a figure by
    /// its top (so it comes with the text that is level with it).
    fn y(&self) -> f32 {
        match self {
            Piece::Line(f) => f.y,
            Piece::Figure { rect, .. } => rect.y + rect.h * 0.1,
        }
    }

    fn span(&self) -> (f32, f32) {
        match self {
            Piece::Line(f) => (f.x0, f.x1),
            Piece::Figure { rect, .. } => (rect.x, rect.x + rect.w),
        }
    }
}

/// A line that labels a diagram rather than being part of the text: "Ex.
/// 3-10", "Diagram 4", "White to move". (A sentence that happens to stand
/// above a diagram stays in the text.)
fn caption_like(text: &str) -> bool {
    let t = text.trim();
    let lower = t.to_lowercase();
    t.chars().count() <= 48
        && (super::resolve::diagram_label(t).is_some()
            || lower.contains("to move")
            || lower.contains("to play")
            || lower.starts_with("diagram")
            || lower.starts_with("position after")
            || lower.starts_with("after "))
        && !lower.ends_with(':')
}

/// Fonts whose characters are ornaments (stars, arrows, bullets), not text.
fn is_ornament_font(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("wingdings") || n.contains("dingbat") || n.contains("webdings")
}

/// The gap between a page's two columns, from where its pieces of text
/// are (pieces of one column don't reach into the other).
fn page_gutter(page: &PdfPage, fonts: &[PdfFont]) -> Option<f32> {
    let spans: Vec<(f32, f32, f32)> = page
        .items
        .iter()
        .filter(|i| i.h > 0.0 && !i.s.trim().is_empty() && fonts.get(i.f as usize).is_none_or(|f| !f.diagram && !is_ornament_font(&f.name)))
        .map(|i| (i.x, i.x + i.w, i.y))
        .collect();
    gutter(&spans, page.w)
}

/// The text pieces of a page as lines, split where two columns meet (at
/// the page's gutter, or at any gap too wide to be a space).
fn fragments(page: &PdfPage, fonts: &[PdfFont], gutter: Option<f32>) -> Vec<Fragment> {
    let font = |i: u16| fonts.get(i as usize);
    let mut items: Vec<&PdfItem> = page
        .items
        .iter()
        .filter(|i| font(i.f).is_none_or(|f| !f.diagram && !is_ornament_font(&f.name)) && (i.h > 0.0 || i.s.trim().is_empty()))
        .collect();
    items.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut lines: Vec<Vec<&PdfItem>> = Vec::new();
    for item in items {
        match lines.last_mut() {
            // On the same line: baselines closer than a third of the text's
            // height. (A space has no height of its own.)
            Some(line) if (line[0].y - item.y).abs() < line.iter().map(|i| i.h).fold(item.h, f32::max).max(4.0) * 0.35 => line.push(item),
            _ => lines.push(vec![item]),
        }
    }
    let mut out = Vec::new();
    for mut line in lines {
        line.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut current: Option<Fragment> = None;
        let mut sizes: Vec<(f32, usize)> = Vec::new();
        let finish = |f: Option<Fragment>, sizes: &mut Vec<(f32, usize)>, out: &mut Vec<Fragment>| {
            if let Some(mut f) = f {
                // Its size is the size of most of its characters.
                sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut best = (0.0, 0);
                let mut i = 0;
                while i < sizes.len() {
                    let mut n = 0;
                    let mut j = i;
                    while j < sizes.len() && (sizes[j].0 - sizes[i].0).abs() < 0.2 {
                        n += sizes[j].1;
                        j += 1;
                    }
                    if n > best.1 {
                        best = (sizes[i].0, n);
                    }
                    i = j;
                }
                f.size = best.0;
                sizes.clear();
                if let Some(last) = f.runs.last_mut() {
                    last.text = last.text.trim_end().to_string();
                }
                f.runs.retain(|r| !r.text.is_empty());
                if !f.runs.is_empty() {
                    out.push(f);
                }
            }
        };
        for item in line {
            let text = item.s.replace('\u{a0}', " ");
            let blank = text.trim().is_empty();
            // A gap this wide isn't a space between words: another column.
            let gap = current.as_ref().map(|f| item.x - f.x1);
            let across_gutter = current.as_ref().zip(gutter).is_some_and(|(f, g)| f.x1 <= g + 1.5 && item.x >= g - 1.5);
            if !blank && (gap.is_some_and(|g| g > (item.h * 2.2).max(14.0)) || across_gutter) {
                finish(current.take(), &mut sizes, &mut out);
            }
            if blank && current.is_none() {
                continue;
            }
            let (bold, italic) = font(item.f).map_or((false, false), |f| (f.bold, f.italic));
            let fragment = current.get_or_insert_with(|| Fragment { x0: item.x, x1: item.x, y: item.y, size: item.h, runs: Vec::new() });
            // A small gap with no space written is still a space.
            let needs_space = item.x - fragment.x1 > item.h * 0.22
                && !blank
                && fragment.runs.last().is_some_and(|r| !r.text.ends_with(' '))
                && !text.starts_with(' ');
            let piece = if needs_space { format!(" {text}") } else { text };
            match fragment.runs.last_mut() {
                Some(last) if (last.bold == bold && last.italic == italic && last.font == item.f) || blank => {
                    if !(blank && last.text.ends_with(' ')) {
                        last.text.push_str(if blank { " " } else { &piece });
                    }
                }
                _ => fragment.runs.push(Run { text: piece, bold, italic, font: item.f }),
            }
            if !blank {
                fragment.x1 = fragment.x1.max(item.x + item.w);
                sizes.push((item.h, item.s.chars().count()));
            }
        }
        finish(current.take(), &mut sizes, &mut out);
    }
    out
}

/// A key for "the same text at the same place on another page": running
/// heads, page numbers and margin labels.
fn running_key(f: &Fragment) -> Option<(String, i32, i32)> {
    let text = f.text();
    if text.chars().count() > 40 {
        return None;
    }
    let shape: String = text.chars().map(|c| if c.is_ascii_digit() { '#' } else { c.to_ascii_lowercase() }).collect();
    Some((shape, (f.x0 / 6.0).round() as i32, (f.y / 4.0).round() as i32))
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f32::total_cmp);
    Some(values[values.len() / 2])
}

/// Where the gap between two columns is, when the page has two: a band
/// down the middle part of the page that hardly any line of text crosses,
/// with several lines wholly on each side of it. (In one column of text
/// nearly every line has a word across any given place; in two columns only
/// a heading across both does.) `spans` are pieces of text as (left, right,
/// baseline).
fn gutter(spans: &[(f32, f32, f32)], page_width: f32) -> Option<f32> {
    // Lines: pieces on the same baseline.
    let mut by_line: HashMap<i32, Vec<(f32, f32)>> = HashMap::new();
    for (x0, x1, y) in spans {
        by_line.entry((y / 3.0).round() as i32).or_default().push((*x0, *x1));
    }
    let lines: Vec<Vec<(f32, f32)>> = by_line.into_values().collect();
    if lines.len() < 8 {
        return None;
    }
    let mut best: Option<(f32, f32)> = None;
    let mut band_start: Option<f32> = None;
    let mut widest = |start: f32, end: f32| {
        if best.is_none_or(|(a, b)| end - start > b - a) {
            best = Some((start, end));
        }
    };
    let mut x = page_width * 0.3;
    while x <= page_width * 0.7 {
        let crossing = lines.iter().filter(|l| l.iter().any(|(x0, x1)| *x0 < x - 1.5 && *x1 > x + 1.5)).count();
        // A line can have a part on each side (two columns level with each other).
        let left = lines.iter().filter(|l| l.iter().any(|(_, x1)| *x1 <= x + 1.5)).count();
        let right = lines.iter().filter(|l| l.iter().any(|(x0, _)| *x0 >= x - 1.5)).count();
        let clear = crossing * 8 <= lines.len() && left >= 5 && right >= 5 && left.min(right) * 4 >= lines.len().min(left.max(right));
        match (clear, band_start) {
            (true, None) => band_start = Some(x),
            (false, Some(start)) => {
                widest(start, x);
                band_start = None;
            }
            _ => {}
        }
        x += 2.0;
    }
    if let Some(start) = band_start {
        widest(start, x);
    }
    best.filter(|(a, b)| b - a >= 6.0).map(|(a, b)| (a + b) / 2.0)
}

/// The pieces of a page in reading order: down the left column, then down
/// the right; anything across both columns in its place between them.
fn reading_order(mut pieces: Vec<Piece>, gutter: Option<f32>) -> Vec<Piece> {
    pieces.sort_by(|a, b| a.y().total_cmp(&b.y()).then(a.span().0.total_cmp(&b.span().0)));
    let Some(gutter) = gutter else { return pieces };
    let mut out = Vec::with_capacity(pieces.len());
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for piece in pieces {
        let (x0, x1) = piece.span();
        if x0 < gutter - 6.0 && x1 > gutter + 6.0 {
            out.append(&mut left);
            out.append(&mut right);
            out.push(piece);
        } else if (x0 + x1) / 2.0 < gutter {
            left.push(piece);
        } else {
            right.push(piece);
        }
    }
    out.append(&mut left);
    out.append(&mut right);
    out
}

/// Join a paragraph's lines: a word broken with a hyphen at the end of a
/// line is put back together.
fn join_lines(lines: Vec<Fragment>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for line in lines {
        let broken_word = runs.last().is_some_and(|r| {
            let mut tail = r.text.chars().rev();
            tail.next() == Some('-') && tail.next().is_some_and(char::is_lowercase)
        }) && line.runs.first().is_some_and(|r| r.text.starts_with(char::is_lowercase));
        if broken_word {
            if let Some(last) = runs.last_mut() {
                last.text.pop();
            }
        } else if let Some(last) = runs.last_mut() {
            if !last.text.ends_with(' ') {
                last.text.push(' ');
            }
        }
        for run in line.runs {
            match runs.last_mut() {
                Some(last) if last.bold == run.bold && last.italic == run.italic && last.font == run.font => last.text.push_str(&run.text),
                _ => runs.push(run),
            }
        }
    }
    runs
}

/// The blocks of some pages of a PDF, in reading order. `images` names the
/// picture kept for a figure, by page number and the figure's index on it.
pub fn blocks(extract: &PdfExtract, images: &HashMap<(u32, usize), String>) -> Vec<RawBlock> {
    let fonts = &extract.fonts;
    let gutters: Vec<Option<f32>> = extract.pages.iter().map(|p| page_gutter(p, fonts)).collect();
    let per_page: Vec<Vec<Fragment>> = extract.pages.iter().zip(&gutters).map(|(p, g)| fragments(p, fonts, *g)).collect();

    // Text at the same place on three or more pages is a running head, a
    // page number or a margin label.
    let mut seen: HashMap<(String, i32, i32), usize> = HashMap::new();
    for page in &per_page {
        let mut keys: Vec<_> = page.iter().filter_map(running_key).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            *seen.entry(key).or_default() += 1;
        }
    }
    // The size most of the text is in: larger lines are headings.
    let mut sizes: HashMap<i32, usize> = HashMap::new();
    for f in per_page.iter().flatten() {
        *sizes.entry((f.size * 2.0).round() as i32).or_default() += f.text().len();
    }
    let body = sizes.iter().max_by_key(|(_, n)| **n).map_or(10.0, |(s, _)| *s as f32 / 2.0);

    let mut out: Vec<RawBlock> = Vec::new();
    for ((page, lines), gutter) in extract.pages.iter().zip(per_page).zip(gutters) {
        let lines: Vec<Fragment> = lines
            .into_iter()
            .filter(|f| {
                // Only at the edges of the page: the same short line can
                // honestly start the text of several pages.
                let top_or_bottom = f.y < page.h * 0.07 || f.y > page.h * 0.94;
                let edge = f.y < page.h * 0.1 || f.y > page.h * 0.92 || f.x1 < page.w * 0.12 || f.x0 > page.w * 0.88;
                let number = f.text().trim().chars().all(|c| c.is_ascii_digit());
                let running = edge && running_key(f).is_some_and(|k| seen.get(&k).copied().unwrap_or(0) >= 3);
                !(running || (top_or_bottom && number))
            })
            .collect();

        // Diagrams drawn with a chess font, one font at a time.
        let mut figures: Vec<Piece> = Vec::new();
        for (index, font) in fonts.iter().enumerate().filter(|(_, f)| f.diagram) {
            let glyphs: Vec<Glyph> = page
                .items
                .iter()
                .filter(|i| i.f as usize == index && i.h > 0.0)
                .flat_map(|i| {
                    let single = i.s.chars().count() == 1;
                    i.s.chars()
                        .enumerate()
                        .map(move |(n, c)| Glyph { x: if single { i.x } else { i.x + n as f32 * i.h }, y: i.y, size: i.h, c: font_char(c) })
                        .collect::<Vec<_>>()
                })
                .collect();
            for d in font_diagrams(&glyphs, decoder(&font.name)) {
                // Some books draw a diagram in two layers, with two fonts.
                let twice = figures
                    .iter()
                    .any(|f| matches!(f, Piece::Figure { rect, .. } if (rect.x - d.rect.x).abs() < 6.0 && (rect.y - d.rect.y).abs() < 6.0));
                if !twice {
                    figures.push(Piece::Figure { rect: d.rect, board: Some(d.board), image: None, caption: None });
                }
            }
        }
        // Pictures: big enough to be a diagram or an illustration, and not
        // the whole page (a scan) or under a diagram that was just read.
        for (index, rect) in page.images.iter().enumerate() {
            let big = rect.w >= 60.0 && rect.h >= 60.0;
            let whole_page = rect.w > page.w * 0.9 && rect.h > page.h * 0.9;
            let covered = figures
                .iter()
                .any(|f| matches!(f, Piece::Figure { rect: r, .. } if (r.x - rect.x).abs() < 20.0 && (r.y - rect.y).abs() < 20.0));
            if big && !whole_page && !covered {
                figures.push(Piece::Figure { rect: *rect, board: None, image: images.get(&(page.n, index)).cloned(), caption: None });
            }
        }

        // A short line right above or below a figure, within its width, is
        // its label or caption ("Ex. 3-10", "Diagram 4"): it goes with the
        // figure, whatever else stands beside it on the page.
        let mut lines = lines;
        for figure in &mut figures {
            let Piece::Figure { rect, caption, .. } = figure else { continue };
            let near = |f: &Fragment| {
                let centre = (f.x0 + f.x1) / 2.0;
                let within = centre > rect.x - 4.0 && centre < rect.x + rect.w + 4.0 && f.x1 - f.x0 <= rect.w * 1.3;
                let above = rect.y - f.y;
                let below = f.y - (rect.y + rect.h);
                let reach = f.size * 2.6;
                (within && caption_like(&f.text()))
                    .then(|| {
                        if (-2.0..reach).contains(&above) {
                            Some(above)
                        } else if (0.0..reach).contains(&below) {
                            Some(below + 0.5)
                        } else {
                            None
                        }
                    })
                    .flatten()
            };
            let best = lines.iter().enumerate().filter_map(|(i, f)| near(f).map(|d| (i, d))).min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((index, _)) = best {
                *caption = Some(lines.remove(index).text().trim().to_string());
            }
        }
        let mut pieces: Vec<Piece> = lines.into_iter().map(Piece::Line).collect();
        pieces.extend(figures);
        let ordered = reading_order(pieces, gutter);

        // Lines into paragraphs and headings.
        let pitch = median(
            ordered
                .windows(2)
                .filter_map(|w| match (&w[0], &w[1]) {
                    (Piece::Line(a), Piece::Line(b)) if b.y > a.y && (a.size - b.size).abs() < 0.5 => Some(b.y - a.y),
                    _ => None,
                })
                .collect(),
        )
        .unwrap_or(body * 1.2);
        let mut para: Vec<Fragment> = Vec::new();
        let flush = |para: &mut Vec<Fragment>, out: &mut Vec<RawBlock>| {
            if para.is_empty() {
                return;
            }
            let lines = std::mem::take(para);
            let size = lines[0].size;
            let text_len: usize = lines.iter().map(|l| l.text().chars().count()).sum();
            let runs = join_lines(lines);
            if size >= body * 1.18 && text_len <= 120 {
                let text: String = runs.iter().map(|r| r.text.as_str()).collect();
                let level = if size >= body * 1.6 { 0 } else { 1 };
                out.push(RawBlock::Heading { level, text: text.trim().to_string(), page: Some(page.n) });
            } else {
                out.push(RawBlock::Para { runs, page: Some(page.n) });
            }
        };
        // The left edge of the column a line is in: the leftmost start of
        // the lines near it across the page.
        let column_left = |f: &Fragment| -> f32 {
            ordered
                .iter()
                .filter_map(|p| match p {
                    Piece::Line(o) if (o.x0 - f.x0).abs() < 40.0 && gutter.is_none_or(|g| (o.x0 < g) == (f.x0 < g)) => Some(o.x0),
                    _ => None,
                })
                .fold(f.x0, f32::min)
        };
        let column_right = |f: &Fragment| -> f32 {
            ordered
                .iter()
                .filter_map(|p| match p {
                    Piece::Line(o) if gutter.is_none_or(|g| (o.x0 < g) == (f.x0 < g)) => Some(o.x1),
                    _ => None,
                })
                .fold(f.x1, f32::max)
        };
        // A figure beside the text (in the margin or the other half of the
        // page) mustn't cut a paragraph in two: it waits for its end.
        let mut waiting: Vec<RawBlock> = Vec::new();
        for piece in &ordered {
            match piece {
                Piece::Figure { rect, board, image, caption } => {
                    let figure =
                        RawBlock::Figure { image: image.clone(), board: board.clone(), caption: caption.clone(), page: Some(page.n) };
                    let beside = para.last().is_some_and(|l| rect.x + rect.w < l.x0 || rect.x > l.x1);
                    if beside {
                        waiting.push(figure);
                    } else {
                        flush(&mut para, &mut out);
                        out.append(&mut waiting);
                        out.push(figure);
                    }
                }
                Piece::Line(line) => {
                    let starts_new = match para.last() {
                        None => false,
                        Some(prev) => {
                            let gap = line.y - prev.y;
                            let indented =
                                line.x0 - column_left(line) > line.size * 0.35 && prev.x0 - column_left(prev) <= prev.size * 0.35;
                            let prev_short = column_right(prev) - prev.x1 > prev.size * 2.5;
                            gap > pitch * 1.45
                                || gap < -1.0
                                || (line.size - prev.size).abs() > 0.6
                                || indented
                                || prev_short
                                || line.bold_start() != prev.bold_start()
                        }
                    };
                    if starts_new {
                        flush(&mut para, &mut out);
                        out.append(&mut waiting);
                    }
                    para.push(line.clone());
                }
            }
        }
        flush(&mut para, &mut out);
        out.append(&mut waiting);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Vec<PdfFont> {
        vec![
            PdfFont { name: "Body-Regular".into(), bold: false, italic: false, diagram: false },
            PdfFont { name: "Body-Bold".into(), bold: true, italic: false, diagram: false },
            PdfFont { name: "Chess-Merida-Regular".into(), bold: false, italic: false, diagram: true },
            PdfFont { name: "NICRoest".into(), bold: false, italic: false, diagram: true },
        ]
    }

    /// A line of text as pdf.js would give it: one piece per word.
    fn line(x: f32, y: f32, text: &str, f: u16, size: f32) -> Vec<PdfItem> {
        let mut out = Vec::new();
        let mut at = x;
        for (i, word) in text.split(' ').enumerate() {
            if i > 0 {
                out.push(PdfItem { s: " ".into(), x: at, y, w: size * 0.25, h: 0.0, f });
                at += size * 0.25;
            }
            let w = word.chars().count() as f32 * size * 0.5;
            out.push(PdfItem { s: word.into(), x: at, y, w, h: size, f });
            at += w;
        }
        out
    }

    fn page(n: u32, items: Vec<PdfItem>) -> PdfPage {
        PdfPage { n, w: 480.0, h: 700.0, items, images: vec![] }
    }

    fn shown(blocks: &[RawBlock]) -> Vec<String> {
        blocks
            .iter()
            .map(|b| match b {
                RawBlock::Heading { text, .. } => format!("# {text}"),
                RawBlock::Para { runs, .. } => {
                    runs.iter().map(|r| if r.bold { format!("**{}**", r.text) } else { r.text.clone() }).collect()
                }
                RawBlock::Figure { board, caption, .. } => {
                    format!("[D {}{}]", board.as_deref().unwrap_or("?"), caption.as_deref().map(|c| format!(" | {c}")).unwrap_or_default())
                }
            })
            .collect()
    }

    #[test]
    fn lines_become_paragraphs_and_headings() {
        let mut items = line(60.0, 80.0, "The Italian Game", 1, 18.0);
        items.extend(line(60.0, 110.0, "1.e4 e5 2.Nf3 Nc6 3.Bc4", 1, 10.0));
        items.extend(line(70.0, 122.0, "One of the oldest openings. White devel-", 0, 10.0));
        items.extend(line(60.0, 134.0, "ops quickly and aims at f7 with the bishop.", 0, 10.0));
        items.extend(line(70.0, 146.0, "Black has several good replies here.", 0, 10.0));
        items.extend(line(230.0, 680.0, "17", 0, 9.0));
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages: vec![page(17, items)] }, &HashMap::new());
        assert_eq!(
            shown(&blocks),
            vec![
                "# The Italian Game",
                "**1.e4 e5 2.Nf3 Nc6 3.Bc4**",
                "One of the oldest openings. White develops quickly and aims at f7 with the bishop.",
                "Black has several good replies here.",
            ]
        );
        assert!(matches!(&blocks[1], RawBlock::Para { page: Some(17), .. }));
    }

    #[test]
    fn two_columns_are_read_one_after_the_other() {
        let mut items = Vec::new();
        for i in 0..8 {
            let y = 100.0 + i as f32 * 12.0;
            items.extend(line(50.0, y, &format!("left column line number {i} here"), 0, 10.0));
            items.extend(line(260.0, y, &format!("right column line number {i} here"), 0, 10.0));
        }
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages: vec![page(1, items)] }, &HashMap::new());
        // Each column is read to its end before the other begins.
        let text = shown(&blocks);
        assert_eq!(text.len(), 2, "{text:?}");
        assert!(text[0].starts_with("left column line number 0") && text[0].ends_with("number 7 here") && !text[0].contains("right"));
        assert!(text[1].starts_with("right column line number 0") && !text[1].contains("left"));
    }

    #[test]
    fn running_heads_and_page_numbers_are_dropped() {
        let pages = (1..=4)
            .map(|n| {
                let mut items = line(180.0, 30.0, "Chapter 3 – Tactics", 0, 9.0);
                items.extend(line(60.0, 100.0, &format!("Text of page {n} goes here."), 0, 10.0));
                items.extend(line(230.0, 670.0, &format!("{}", 30 + n), 0, 9.0));
                page(n, items)
            })
            .collect();
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages }, &HashMap::new());
        assert_eq!(shown(&blocks), (1..=4).map(|n| format!("Text of page {n} goes here.")).collect::<Vec<_>>());
    }

    /// A diagram as a Merida-family font draws it: a frame, then ten
    /// characters a rank (frame, eight squares, frame).
    fn merida(x: f32, y: f32, rows: [&str; 8]) -> Vec<PdfItem> {
        let size = 17.0;
        let mut items = vec![PdfItem { s: "1222222223".into(), x, y, w: size * 10.0, h: size, f: 2 }];
        for (i, row) in rows.iter().enumerate() {
            let label = char::from_u32(0xc7 - i as u32).unwrap();
            // As private-use characters, the way symbol fonts come through.
            let squares: String = row.chars().map(|c| if c == ' ' { c } else { char::from_u32(0xf000 + c as u32).unwrap() }).collect();
            items.push(PdfItem { s: format!("{label}{squares}5"), x, y: y + (i as f32 + 1.0) * size, w: size * 10.0, h: size, f: 2 });
        }
        items.push(PdfItem { s: "7ÈÉÊËÌÍÎÏ9".into(), x, y: y + 9.0 * size, w: size * 10.0, h: size, f: 2 });
        items
    }

    #[test]
    fn diagrams_drawn_with_a_chess_font_are_read_exactly() {
        // The position after 1.e4 e5 2.Nf3: lower case on light squares,
        // upper case on dark ones, "+" an empty dark square.
        let rows = ["tMvWlVmT", "OoOo+oOo", " + + + +", "+ + o + ", " + +p+ +", "+ + +n+ ", "pPpP PpP", "RnBqKb+r"];
        let mut items = line(60.0, 60.0, "After 2.Nf3 the position is:", 0, 10.0);
        items.extend(merida(60.0, 80.0, rows));
        items.extend(line(60.0, 280.0, "Black to move.", 0, 10.0));
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages: vec![page(1, items)] }, &HashMap::new());
        assert_eq!(
            shown(&blocks),
            vec!["After 2.Nf3 the position is:", "[D rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R]", "Black to move."]
        );
    }

    #[test]
    fn two_diagrams_side_by_side_and_the_new_in_chess_font() {
        let start = ["tMvWlVmT", "OoOoOoOo", " + + + +", "+ + + + ", " + + + +", "+ + + + ", "pPpPpPpP", "RnBqKbNr"];
        let mut items = merida(40.0, 80.0, start);
        items.extend(merida(250.0, 80.0, start));
        // New in Chess: eight rows of eight, no frame, each printed twice.
        for (i, row) in ["TsLdMlSt", "jJjJjJjJ", "._._._._", "_._._._.", "._._._._", "_._._._.", "IiIiIiIi", "rNbQkBnR"].iter().enumerate()
        {
            for _ in 0..2 {
                items.push(PdfItem { s: (*row).into(), x: 94.0, y: 400.0 + i as f32 * 14.0, w: 112.0, h: 14.0, f: 3 });
            }
        }
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages: vec![page(1, items)] }, &HashMap::new());
        let start_fen = "[D rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR]";
        assert_eq!(shown(&blocks), vec![start_fen, start_fen, start_fen]);
    }

    #[test]
    fn a_label_goes_with_the_diagram_it_stands_at() {
        // Two exercises side by side, each with its label above it.
        let start = ["tMvWlVmT", "OoOoOoOo", " + + + +", "+ + + + ", " + + + +", "+ + + + ", "pPpPpPpP", "RnBqKbNr"];
        let mut items = line(60.0, 72.0, "Ex. 3-1", 1, 10.0);
        items.extend(line(270.0, 72.0, "Ex. 3-4", 1, 10.0));
        items.extend(merida(40.0, 80.0, start));
        items.extend(merida(250.0, 80.0, start));
        let blocks = blocks(&PdfExtract { fonts: fonts(), pages: vec![page(1, items)] }, &HashMap::new());
        let board = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";
        assert_eq!(shown(&blocks), vec![format!("[D {board} | Ex. 3-1]"), format!("[D {board} | Ex. 3-4]")]);
    }
}
