//! Reading what can't be read on the computer: scanned pages and diagrams
//! that are pictures. An AI vision model (through OpenRouter) types out a
//! page, or says what stands on each square of a diagram; everything it
//! returns is checked here, and the moves it typed are placed on a board by
//! the same code as any other book's (so a misread move simply isn't
//! placed).

use serde::Deserialize;
use serde_json::Value;

use super::{RawBlock, Run};

pub const PAGE_SYSTEM: &str =
    "You transcribe scanned pages of chess books, exactly and completely. You never summarise, explain or correct the text.";

pub const PAGE_PROMPT: &str = r#"Transcribe this page of a chess book. Reply with JSON only, in this form:
{"blocks":[ ... ]}
The blocks are the page's parts in reading order (a left column before the right one). Each block is one of:
{"type":"heading","text":"..."} for a title or section heading.
{"type":"para","text":"...","bold":false} for a paragraph: the book's own words exactly, with words that were split at the end of a line joined again. Write chess piece symbols as the letters K, Q, R, B and N. Keep move numbers, dots and marks (!, ?, +, #) as printed. Set "bold" to true when the paragraph is printed in bold (books print a game's own moves in bold).
{"type":"diagram","rows":["........","........","........","........","........","........","........","........"],"caption":"..."} for a chess diagram: eight strings of eight characters, the top row of the printed board first, each row from left to right. Use K Q R B N P for White's king, queen, rook, bishop, knight and pawn, k q r b n p for Black's, and . for an empty square. "caption" is the text printed with the diagram, or "".
Leave out page numbers and the running title at the top of the page. If the page has no text and no diagram, reply {"blocks":[]}."#;

pub const DIAGRAM_SYSTEM: &str = "You read chess diagrams precisely, one square at a time.";

pub const DIAGRAM_PROMPT: &str = r#"This picture is a chess diagram from a book. List every piece with the square it stands on.
Work through the board one rank at a time, from rank 8 down to rank 1; within a rank go from the a-file to the h-file. For each piece, find its file by counting squares from the left edge of the board (a is the first square, h the eighth) and say the square. No two pieces stand on the same square.
Reply with JSON only:
{"white":["Kg1","Qd1","Ra1","Pa2"],"black":["Kg8","Pa7"],"white_at_bottom":true}
Use K Q R B N P for king, queen, rook, bishop, knight and pawn. "white_at_bottom" is false only when the board is printed from Black's side (rank 1 at the top)."#;

/// The JSON object in a model's reply (models sometimes wrap it in a code
/// fence or a sentence).
fn json_in(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(text.get(start..=end)?).ok()
}

/// A board from eight rows of eight characters, if it can be a real
/// position: one king each, no pawns on the first or last rank, no more men
/// than a side can have.
pub fn board_from_rows(rows: &[String], white_at_bottom: bool) -> Option<String> {
    if rows.len() != 8 {
        return None;
    }
    let mut grid: Vec<Vec<char>> = Vec::with_capacity(8);
    for row in rows {
        // A space is an empty square when the row is eight long with it.
        let spaced = row.chars().count() == 8;
        let cells: Vec<char> = row
            .chars()
            .filter(|c| spaced || !c.is_whitespace())
            .map(|c| if matches!(c, '-' | '_' | '0' | '1' | ' ') { '.' } else { c })
            .collect();
        if cells.len() != 8 || cells.iter().any(|c| !"KQRBNPkqrbnp.".contains(*c)) {
            return None;
        }
        grid.push(cells);
    }
    if !white_at_bottom {
        grid.reverse();
        for row in &mut grid {
            row.reverse();
        }
    }
    let count = |piece: char| grid.iter().flatten().filter(|c| **c == piece).count();
    let men = |white: bool| grid.iter().flatten().filter(|c| c.is_alphabetic() && c.is_uppercase() == white).count();
    let pawn_on_end = grid[0].iter().chain(&grid[7]).any(|c| matches!(c, 'P' | 'p'));
    if count('K') != 1 || count('k') != 1 || count('P') > 8 || count('p') > 8 || men(true) > 16 || men(false) > 16 || pawn_on_end {
        return None;
    }
    let fen = grid
        .iter()
        .map(|row| {
            let mut out = String::new();
            let mut empty = 0;
            for c in row {
                if *c == '.' {
                    empty += 1;
                } else {
                    if empty > 0 {
                        out.push_str(&empty.to_string());
                        empty = 0;
                    }
                    out.push(*c);
                }
            }
            if empty > 0 {
                out.push_str(&empty.to_string());
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/");
    Some(fen)
}

#[derive(Deserialize)]
struct DiagramReply {
    #[serde(default)]
    white: Vec<String>,
    #[serde(default)]
    black: Vec<String>,
}

/// A model's reading of a diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct DiagramReading {
    /// The board as read (the board part of a FEN).
    pub board: String,
    /// It can be a real position, and no two pieces were put on one
    /// square: worth believing, though still to be checked by eye.
    pub sound: bool,
}

/// The board in a model's reading of a diagram ("Kg1", "Pa7", ...). Even a
/// reading with a mistake in it is worth having: it is a draft the user
/// puts right, instead of setting up the whole position.
pub fn parse_diagram(reply: &str) -> Option<DiagramReading> {
    let reply: DiagramReply = serde_json::from_value(json_in(reply)?).ok()?;
    let mut grid = vec![vec!['.'; 8]; 8];
    let mut clash = false;
    let mut placed = 0;
    for (pieces, white) in [(&reply.white, true), (&reply.black, false)] {
        for piece in pieces {
            let chars: Vec<char> = piece.trim().chars().collect();
            let [kind, file, rank] = chars[..] else { continue };
            let kind = kind.to_ascii_uppercase();
            let (f, r) = ((file.to_ascii_lowercase() as i32) - 'a' as i32, (rank as i32) - '1' as i32);
            if !"KQRBNP".contains(kind) || !(0..8).contains(&f) || !(0..8).contains(&r) {
                continue;
            }
            // Squares are named from White's side whichever way the board
            // is printed.
            let cell = &mut grid[(7 - r) as usize][f as usize];
            clash |= *cell != '.';
            *cell = if white { kind } else { kind.to_ascii_lowercase() };
            placed += 1;
        }
    }
    if placed < 2 {
        return None;
    }
    let rows: Vec<String> = grid.iter().map(|r| r.iter().collect()).collect();
    match board_from_rows(&rows, true) {
        Some(board) => Some(DiagramReading { board, sound: !clash }),
        // Not a possible position as read: still a draft.
        None => Some(DiagramReading { board: rows.iter().map(|r| compress(r)).collect::<Vec<_>>().join("/"), sound: false }),
    }
}

/// "..k....." as FEN writes a rank: "2k5".
fn compress(row: &str) -> String {
    let mut out = String::new();
    let mut empty = 0;
    for c in row.chars() {
        if c == '.' {
            empty += 1;
        } else {
            if empty > 0 {
                out.push_str(&empty.to_string());
                empty = 0;
            }
            out.push(c);
        }
    }
    if empty > 0 {
        out.push_str(&empty.to_string());
    }
    out
}

/// The blocks in a model's transcription of a page. A diagram whose rows
/// don't make a position is kept as a diagram with no known position.
pub fn parse_page(reply: &str, page: u32) -> Option<Vec<RawBlock>> {
    let value = json_in(reply)?;
    let blocks = value.get("blocks")?.as_array()?;
    let text_of = |b: &Value| {
        b.get("text").and_then(Value::as_str).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty())
    };
    let mut out = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("heading") => {
                if let Some(text) = text_of(block) {
                    out.push(RawBlock::Heading { level: 1, text, page: Some(page) });
                }
            }
            Some("para") => {
                if let Some(text) = text_of(block) {
                    // Some models mark bold the Markdown way as well (or instead).
                    let marked = text.len() > 4 && text.starts_with("**") && text.ends_with("**");
                    let text = text.replace("**", "");
                    let bold = marked || block.get("bold").and_then(Value::as_bool).unwrap_or(false);
                    out.push(RawBlock::Para { runs: vec![Run { text, bold, italic: false, font: 0 }], page: Some(page) });
                }
            }
            Some("diagram") => {
                let rows: Vec<String> = block
                    .get("rows")
                    .and_then(Value::as_array)
                    .map(|r| r.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                let caption = block.get("caption").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
                out.push(RawBlock::Figure { image: None, board: board_from_rows(&rows, true), caption, page: Some(page) });
            }
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: [&str; 8]) -> Vec<String> {
        r.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_diagram_reading_is_checked_before_it_is_believed() {
        let good = rows(["r...k..r", "ppp..ppp", "........", "........", "........", "........", "PPP..PPP", "R...K..R"]);
        assert_eq!(board_from_rows(&good, true).as_deref(), Some("r3k2r/ppp2ppp/8/8/8/8/PPP2PPP/R3K2R"));
        // Printed from Black's side: turned round.
        let flipped = rows(["R..K...R", "PPP..PPP", "........", "........", "........", "........", "ppp..ppp", "r..k...r"]);
        assert_eq!(board_from_rows(&flipped, false).as_deref(), Some("r3k2r/ppp2ppp/8/8/8/8/PPP2PPP/R3K2R"));
        // Two white kings, a row of seven, a pawn on the last rank: not a position.
        let mut two_kings = good.clone();
        two_kings[3] = "...K....".into();
        assert_eq!(board_from_rows(&two_kings, true), None);
        let mut short = good.clone();
        short[2] = ".......".into();
        assert_eq!(board_from_rows(&short, true), None);
        let mut pawn = good.clone();
        pawn[0] = "r..Pk..r".into();
        assert_eq!(board_from_rows(&pawn, true), None);
    }

    #[test]
    fn a_list_of_pieces_becomes_a_board_and_slips_are_noticed() {
        let reply = "Here it is:\n```json\n{\"white\":[\"Kg1\",\"Qd1\",\"Pa2\"],\"black\":[\"Kg8\",\"Pa7\"],\"white_at_bottom\":true}\n```";
        assert_eq!(parse_diagram(reply), Some(DiagramReading { board: "6k1/p7/8/8/8/8/P7/3Q2K1".into(), sound: true }));
        // Two pieces on b6: a slip. The reading is kept as a draft.
        let clash = r#"{"white":["Kg1"],"black":["Kg8","Bb6","Pb6"]}"#;
        let reading = parse_diagram(clash).unwrap();
        assert!(!reading.sound);
        assert_eq!(reading.board, "6k1/8/1p6/8/8/8/8/6K1");
        // No black king: not a position, but still a draft to correct.
        let draft = parse_diagram(r#"{"white":["Kg1","Qd1"],"black":["Pa7"]}"#).unwrap();
        assert!(!draft.sound);
        assert_eq!(draft.board, "8/p7/8/8/8/8/8/3Q2K1");
        assert_eq!(parse_diagram("I can't read it."), None);
        assert_eq!(parse_diagram(r#"{"white":[],"black":[]}"#), None);
    }

    #[test]
    fn rows_may_use_spaces_for_empty_squares() {
        let spaced = rows(["r   k  r", "ppp  ppp", "        ", "        ", "        ", "        ", "PPP  PPP", "R   K  R"]);
        assert_eq!(board_from_rows(&spaced, true).as_deref(), Some("r3k2r/ppp2ppp/8/8/8/8/PPP2PPP/R3K2R"));
    }

    #[test]
    fn a_transcribed_page_becomes_blocks() {
        let reply = r#"{"blocks":[
            {"type":"heading","text":"The  Italian Game"},
            {"type":"para","text":"**1.e4 e5 2.Nf3 Nc6**","bold":false},
            {"type":"para","text":"A quiet\nopening."},
            {"type":"diagram","rows":["r.bqkbnr","pppp.ppp","..n.....","....p...","....P...",".....N..","PPPP.PPP","RNBQKB.R"],"caption":"After 2...Nc6"},
            {"type":"diagram","rows":["garbage"],"caption":""},
            {"type":"para","text":"  "}
        ]}"#;
        let blocks = parse_page(reply, 7).unwrap();
        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[0], RawBlock::Heading { level: 1, text: "The Italian Game".into(), page: Some(7) });
        assert!(matches!(&blocks[1], RawBlock::Para { runs, .. } if runs[0].bold && runs[0].text == "1.e4 e5 2.Nf3 Nc6"));
        assert!(matches!(&blocks[2], RawBlock::Para { runs, .. } if runs[0].text == "A quiet opening."));
        assert!(
            matches!(&blocks[3], RawBlock::Figure { board: Some(b), caption: Some(c), .. } if b == "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R" && c == "After 2...Nc6")
        );
        assert!(matches!(&blocks[4], RawBlock::Figure { board: None, .. }));
        // And the moves land on the board like any other book's.
        let content = crate::books::resolve::content(&blocks);
        assert_eq!(content.stats.placed, 4);
        assert_eq!(parse_page("not json", 1), None);
    }
}
