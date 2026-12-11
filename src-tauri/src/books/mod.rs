//! Chess books. An uploaded file (PGN, EPUB or PDF) is kept as it is and
//! turned, chapter by chapter, into text whose moves are tied to game trees,
//! so the reader can show every move on a board and the coach can read the
//! book aloud while the pieces move.
//!
//! Two stages, both kept in the database:
//! - **raw**: what was extracted from the file ([`RawChapter`]), which never
//!   changes for a given file;
//! - **content**: the raw text with its moves placed ([`ChapterContent`]),
//!   rebuilt whenever [`PARSER_VERSION`] moves on.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::game::tree::GameTree;

pub mod ai;
pub mod diagram;
pub mod epub;
pub mod layout;
pub mod narrate;
pub mod notation;
pub mod pgn_book;
pub mod resolve;
pub mod store;
pub mod text;
pub mod tokens;

/// Bump when the way moves are found or placed changes: stored chapters are
/// then prepared again from their raw text the next time they are opened.
pub const PARSER_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum BookFormat {
    Pdf,
    Epub,
    Pgn,
}

impl BookFormat {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "pdf" => Some(BookFormat::Pdf),
            "epub" => Some(BookFormat::Epub),
            "pgn" => Some(BookFormat::Pgn),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            BookFormat::Pdf => "pdf",
            BookFormat::Epub => "epub",
            BookFormat::Pgn => "pgn",
        }
    }
}

/// A book in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i32,
    pub title: String,
    pub author: Option<String>,
    pub format: BookFormat,
    pub file_name: String,
    pub pages: Option<u32>,
    pub added_at: f64,
    pub opened_at: Option<f64>,
    pub chapters: u32,
    pub chapters_done: u32,
    /// The chapter last read, to continue from.
    pub last_chapter: Option<i32>,
    pub has_cover: bool,
    /// The user agreed that parts of this book may be sent to the AI
    /// service (to read scanned pages and picture diagrams).
    pub ai_allowed: bool,
}

/// Where a chapter is on its way from the file to the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ChapterState {
    /// Its text hasn't been taken out of the file yet.
    Waiting,
    Ready,
    /// It couldn't be read; `ChapterInfo::error` says why.
    Failed,
}

/// A place in a chapter: a block and a sentence in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadPosition {
    pub block: u32,
    pub sentence: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterInfo {
    pub id: i32,
    pub book_id: i32,
    pub idx: u32,
    pub title: String,
    /// Depth in the table of contents (0 = top level).
    pub level: u8,
    pub page_from: Option<u32>,
    pub page_to: Option<u32>,
    pub state: ChapterState,
    pub error: Option<String>,
    pub stats: Option<ParseStats>,
    /// Where the reader stopped.
    pub position: ReadPosition,
    pub done: bool,
}

/// How much of a chapter the app understood.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ParseStats {
    pub blocks: u32,
    pub sentences: u32,
    /// Moves written in the text.
    pub moves: u32,
    /// ...of which were placed on a board.
    pub placed: u32,
    pub diagrams: u32,
    /// ...of which have a known position.
    pub diagrams_known: u32,
}

// ---------------------------------------------------------------- raw text

/// A run of text in one style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    /// Which of the book's fonts this is in (figurine fonts print pieces as
    /// odd characters; the mapping is worked out per font).
    #[serde(default)]
    pub font: u16,
}

impl Run {
    pub fn plain(text: impl Into<String>) -> Self {
        Run { text: text.into(), bold: false, italic: false, font: 0 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RawBlock {
    #[serde(rename_all = "camelCase")]
    Heading { level: u8, text: String, page: Option<u32> },
    #[serde(rename_all = "camelCase")]
    Para { runs: Vec<Run>, page: Option<u32> },
    /// A picture, usually a diagram. `image` is its file in the book's
    /// folder; `board` is set when the diagram could be read exactly from
    /// the text (it was printed with a chess font).
    #[serde(rename_all = "camelCase")]
    Figure { image: Option<String>, board: Option<String>, caption: Option<String>, page: Option<u32> },
}

/// A chapter as extracted from the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RawChapter {
    /// One game of a PGN file, with its comments and variations.
    Pgn {
        pgn: String,
    },
    Blocks {
        blocks: Vec<RawBlock>,
    },
}

// ------------------------------------------------------------ prepared text

/// A move in one of a chapter's games.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NodeRef {
    pub game: u32,
    pub node: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Span {
    Text {
        text: String,
    },
    /// A move of a game: clicking it shows the position after it.
    #[serde(rename_all = "camelCase")]
    Move {
        text: String,
        node: NodeRef,
        main: bool,
    },
    /// A move that is talked about but not played ("...b5 is coming"): drawn
    /// as an arrow on the position `fen`.
    #[serde(rename_all = "camelCase")]
    Mention {
        text: String,
        fen: String,
        uci: String,
    },
    /// Written like a move, but it fits no position the text has reached.
    Unplaced {
        text: String,
    },
}

impl Span {
    pub fn text(text: impl Into<String>) -> Self {
        Span::Text { text: text.into() }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Span::Text { text } | Span::Move { text, .. } | Span::Mention { text, .. } | Span::Unplaced { text } => text,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Sentence {
    pub spans: Vec<Span>,
}

impl Sentence {
    pub fn text(&self) -> String {
        self.spans.iter().map(Span::as_str).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Block {
    #[serde(rename_all = "camelCase")]
    Heading { level: u8, text: String, page: Option<u32> },
    #[serde(rename_all = "camelCase")]
    Para { sentences: Vec<Sentence>, page: Option<u32> },
    /// A diagram. `fen` is its position when known; `node` when it is a
    /// position of one of the chapter's games; `image` the original picture.
    #[serde(rename_all = "camelCase")]
    Diagram { fen: Option<String>, node: Option<NodeRef>, image: Option<String>, caption: Option<String>, page: Option<u32> },
}

/// One game (or fragment starting from a diagram) that a chapter's text
/// walks through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BookGame {
    pub title: Option<String>,
    pub tree: GameTree,
}

/// A chapter ready for the reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterContent {
    pub parser_version: u32,
    pub blocks: Vec<Block>,
    pub games: Vec<BookGame>,
    pub stats: ParseStats,
}

impl ChapterContent {
    pub fn new(blocks: Vec<Block>, games: Vec<BookGame>) -> Self {
        let mut stats = ParseStats { blocks: blocks.len() as u32, ..Default::default() };
        for block in &blocks {
            match block {
                Block::Heading { .. } => stats.sentences += 1,
                Block::Para { sentences, .. } => {
                    stats.sentences += sentences.len() as u32;
                    for span in sentences.iter().flat_map(|s| &s.spans) {
                        match span {
                            Span::Move { .. } | Span::Mention { .. } => {
                                stats.moves += 1;
                                stats.placed += 1;
                            }
                            Span::Unplaced { .. } => stats.moves += 1,
                            Span::Text { .. } => {}
                        }
                    }
                }
                Block::Diagram { fen, .. } => {
                    stats.diagrams += 1;
                    stats.diagrams_known += u32::from(fen.is_some());
                }
            }
        }
        ChapterContent { parser_version: PARSER_VERSION, blocks, games, stats }
    }
}

/// Prepare a chapter for the reader from its raw text.
pub fn prepare(raw: &RawChapter) -> ChapterContent {
    match raw {
        RawChapter::Pgn { pgn } => pgn_book::content_from_pgn(pgn),
        RawChapter::Blocks { blocks } => resolve::content(blocks),
    }
}
