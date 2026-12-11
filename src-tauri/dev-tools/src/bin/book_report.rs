//! Report how well a book file is understood: its chapters, how many of the
//! moves written in each were placed on a board, and examples of what
//! wasn't. For checking a real book (or a reader's complaint) without the
//! app:
//!
//!     cargo run -p grandie-dev-tools --bin book-report -- book.epub [chapter]
//!
//! With a chapter number, that chapter's text is printed with its moves
//! marked: `[move]` on the game's line, `(move)` on a side line, `~move~`
//! talked about, `?move?` not placed.

use std::collections::BTreeMap;

use grandie_chess_lib::books::{self, epub, pgn_book, Block, ChapterContent, RawChapter, Span};

fn chapters_of(path: &str) -> Result<(String, Vec<(String, RawChapter)>), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let lower = path.to_lowercase();
    if lower.ends_with(".epub") {
        let book = epub::read(&bytes).map_err(|e| e.to_string())?;
        let title = format!("{} — {} ({} pictures)", book.title.unwrap_or_default(), book.author.unwrap_or_default(), book.images.len());
        Ok((title, book.chapters.into_iter().filter_map(|c| Some((c.title, c.raw?))).collect()))
    } else if lower.ends_with(".pgn") {
        let (chapters, trees, _) = pgn_book::chapters(&String::from_utf8_lossy(&bytes));
        let title = pgn_book::book_title(&trees).unwrap_or_default();
        Ok((title, chapters.into_iter().map(|(t, pgn)| (t, RawChapter::Pgn { pgn })).collect()))
    } else if lower.ends_with(".json") {
        // Pages dumped from a PDF (scripts/pdf-dump.ts), or a chapter's raw
        // blocks saved from the app.
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let raw = if value.get("pages").is_some() {
            let extract: books::layout::PdfExtract = serde_json::from_value(value).map_err(|e| e.to_string())?;
            RawChapter::Blocks { blocks: books::layout::blocks(&extract, &Default::default()) }
        } else {
            serde_json::from_value(value).map_err(|e| e.to_string())?
        };
        Ok((path.to_string(), vec![("chapter".into(), raw)]))
    } else {
        Err("give an .epub, .pgn or raw-chapter .json file".into())
    }
}

fn print_chapter(content: &ChapterContent) {
    for block in &content.blocks {
        match block {
            Block::Heading { text, .. } => println!("\n# {text}\n"),
            Block::Diagram { fen, image, caption, .. } => {
                println!(
                    "    [diagram: {} {}]",
                    fen.as_deref().unwrap_or(if image.is_some() { "picture, position unknown" } else { "unknown" }),
                    caption.as_deref().unwrap_or("")
                )
            }
            Block::Para { sentences, .. } => {
                let mut line = String::new();
                for span in sentences.iter().flat_map(|s| &s.spans) {
                    match span {
                        Span::Text { text } => line.push_str(text),
                        Span::Move { text, main: true, .. } => line.push_str(&format!("[{text}]")),
                        Span::Move { text, .. } => line.push_str(&format!("({text})")),
                        Span::Mention { text, .. } => line.push_str(&format!("~{text}~")),
                        Span::Unplaced { text } => line.push_str(&format!("?{text}?")),
                    }
                }
                println!("{line}\n");
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: book-report <book.epub|book.pgn|chapter.json> [chapter number]");
        std::process::exit(2);
    };
    let (title, chapters) = match chapters_of(path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{path}: {e}");
            std::process::exit(1);
        }
    };
    if let Some(n) = args.get(1).and_then(|n| n.parse::<usize>().ok()) {
        let Some((name, raw)) = chapters.get(n.saturating_sub(1)) else {
            eprintln!("there are {} chapters", chapters.len());
            std::process::exit(1);
        };
        println!("== {n}. {name}");
        print_chapter(&books::prepare(raw));
        return;
    }
    println!("{title}\n{} chapters\n", chapters.len());
    println!("  #   moves placed     %   diag games  chapter");
    let (mut moves, mut placed) = (0, 0);
    let mut missed: BTreeMap<String, usize> = BTreeMap::new();
    for (i, (name, raw)) in chapters.iter().enumerate() {
        let content = books::prepare(raw);
        let s = content.stats;
        moves += s.moves;
        placed += s.placed;
        let pct = if s.moves > 0 { format!("{:.0}%", 100.0 * f64::from(s.placed) / f64::from(s.moves)) } else { "-".into() };
        println!(
            "{:>3}  {:>6} {:>6} {:>5}  {:>5} {:>5}  {}",
            i + 1,
            s.moves,
            s.placed,
            pct,
            s.diagrams,
            content.games.len(),
            name.chars().take(60).collect::<String>()
        );
        for block in &content.blocks {
            if let Block::Para { sentences, .. } = block {
                for span in sentences.iter().flat_map(|s| &s.spans) {
                    if let Span::Unplaced { text } = span {
                        *missed.entry(text.clone()).or_default() += 1;
                    }
                }
            }
        }
    }
    println!("\n{placed} of {moves} moves placed ({:.1}%)", if moves > 0 { 100.0 * f64::from(placed) / f64::from(moves) } else { 0.0 });
    let mut top: Vec<(String, usize)> = missed.into_iter().collect();
    top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    if !top.is_empty() {
        println!("most common unplaced: {}", top.iter().take(25).map(|(t, n)| format!("{t}×{n}")).collect::<Vec<_>>().join("  "));
    }
}
