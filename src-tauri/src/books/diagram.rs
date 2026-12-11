//! Diagrams that can be read exactly from a book's text: boards drawn with
//! characters, as plain-text editions of old books print them.
//!
//! ```text
//!     +---------------------------------------+
//!   8 | #R |    | #B |    | #K |    |    | #R |
//!     |---------------------------------------|
//!   7 | #P | #P |    |    |    | #P | #P | #P |
//!     ...
//!   1 |  R |    |  B |    |  K |    |    |  R |
//!     +---------------------------------------+
//!        a    b    c    d    e    f    g    h
//! ```
//!
//! Each rank is its own line (its own paragraph, once extracted): the rank's
//! number, then eight cells between bars. Black's men are marked with `#` or
//! `*`, or written in lower case; White's may be marked with `^`.

use super::RawBlock;

fn para_text(block: &RawBlock) -> Option<String> {
    match block {
        RawBlock::Para { runs, .. } => Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()),
        _ => None,
    }
}

/// A line of dashes and corners between two ranks, or under the board.
fn is_rule(text: &str) -> bool {
    let t = text.trim();
    t.len() >= 8 && t.chars().all(|c| "+-—–_|=. ".contains(c)) && t.chars().any(|c| "-—–_=".contains(c))
}

/// "a b c d e f g h" under (or over) the board.
fn is_file_letters(text: &str) -> bool {
    let letters: String = text.split_whitespace().collect();
    letters.eq_ignore_ascii_case("abcdefgh")
}

/// One cell of a text board as a FEN letter; `Some(None)` for an empty one.
fn cell(text: &str) -> Option<Option<char>> {
    let t = text.trim();
    if t.is_empty() || t.chars().all(|c| matches!(c, '.' | ':' | '_' | '-' | '/' | '\\')) {
        return Some(None);
    }
    // "#K" or "*K" is Black's king; "^K" (or just "K") is White's.
    let (black_mark, name) = match t.strip_prefix(['#', '*']) {
        Some(rest) => (true, rest.trim()),
        None => (false, t.strip_prefix('^').map_or(t, str::trim)),
    };
    let piece = match name.to_ascii_uppercase().as_str() {
        "K" => 'K',
        "Q" => 'Q',
        "R" => 'R',
        "B" => 'B',
        "N" | "KT" | "S" => 'N',
        "P" => 'P',
        _ => return None,
    };
    let black = black_mark || name.chars().all(|c| c.is_ascii_lowercase());
    Some(Some(if black { piece.to_ascii_lowercase() } else { piece }))
}

/// A rank of a text board: "6 | | | | #K | | | | |" is rank 6 with a black
/// king on the d-file.
fn rank_row(text: &str) -> Option<(u8, [Option<char>; 8])> {
    let t = text.trim();
    let (number, rest) = t.split_once('|')?;
    let rank: u8 = number.trim().parse().ok().filter(|r| (1..=8).contains(r))?;
    let mut cells: Vec<&str> = rest.split('|').collect();
    // What follows the last bar isn't a cell (often empty, or the number again).
    if cells.len() == 9 {
        cells.pop();
    }
    if cells.len() != 8 {
        return None;
    }
    let mut row = [None; 8];
    for (i, c) in cells.iter().enumerate() {
        row[i] = cell(c)?;
    }
    Some((rank, row))
}

fn board_fen(rows: &[[Option<char>; 8]; 8]) -> String {
    rows.iter()
        .map(|row| {
            let mut out = String::new();
            let mut empty = 0;
            for square in row {
                match square {
                    Some(piece) => {
                        if empty > 0 {
                            out.push_str(&empty.to_string());
                            empty = 0;
                        }
                        out.push(*piece);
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

/// Replace boards drawn in text with diagrams whose position is known. The
/// lines that draw a board (ranks, rules, file letters) are dropped; a
/// heading or short line right after it ("DIAGRAM 6.") becomes its caption.
pub fn lift_text_diagrams(blocks: &[RawBlock]) -> Vec<RawBlock> {
    let mut out: Vec<RawBlock> = Vec::with_capacity(blocks.len());
    let mut i = 0;
    while i < blocks.len() {
        // Eight ranks, 8 down to 1, with rules between them.
        let mut rows: [[Option<char>; 8]; 8] = [[None; 8]; 8];
        let mut next_rank = 8;
        let mut j = i;
        let mut page = None;
        while j < blocks.len() && next_rank >= 1 {
            let Some(text) = para_text(&blocks[j]) else { break };
            if let Some((rank, row)) = rank_row(&text) {
                if rank != next_rank {
                    break;
                }
                rows[(8 - rank) as usize] = row;
                next_rank -= 1;
                if let RawBlock::Para { page: p, .. } = &blocks[j] {
                    page = page.or(*p);
                }
            } else if !(is_rule(&text) || is_file_letters(&text)) {
                break;
            }
            j += 1;
        }
        if next_rank == 0 {
            // The rest of the drawing, then perhaps a caption.
            while j < blocks.len() && para_text(&blocks[j]).is_some_and(|t| is_rule(&t) || is_file_letters(&t)) {
                j += 1;
            }
            let caption = blocks.get(j).and_then(|b| match b {
                RawBlock::Heading { text, .. } if text.to_lowercase().contains("diagram") => Some(text.trim().to_string()),
                RawBlock::Para { .. } => para_text(b)
                    .filter(|t| t.len() <= 40 && t.to_lowercase().trim_start().starts_with("diagram"))
                    .map(|t| t.trim().to_string()),
                _ => None,
            });
            if caption.is_some() {
                j += 1;
            }
            // Rules printed above the board went out as text: take them back.
            while out.last().and_then(para_text).is_some_and(|t| is_rule(&t) || is_file_letters(&t)) {
                out.pop();
            }
            out.push(RawBlock::Figure { image: None, board: Some(board_fen(&rows)), caption, page });
            i = j;
            continue;
        }
        out.push(blocks[i].clone());
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::Run;

    fn para(text: &str) -> RawBlock {
        RawBlock::Para { runs: vec![Run::plain(text)], page: None }
    }

    #[test]
    fn a_board_drawn_in_text_becomes_a_diagram() {
        let lines = [
            "White mates in one.",
            "+———————————————————-+",
            "8 | | | | | | | #K | |",
            "|———————————————————-|",
            "7 | | | | | | #P | #P | #P |",
            "|———————————————————-|",
            "6 | | | | | | | | |",
            "|———————————————————-|",
            "5 | | | | | | | | |",
            "|———————————————————-|",
            "4 | | | | | | | | |",
            "|———————————————————-|",
            "3 | | | | | | | | |",
            "|———————————————————-|",
            "2 | | | | | | ^P | ^P | ^P |",
            "|———————————————————-|",
            "1 | | | | ^R | | | ^K | |",
            "+———————————————————-+",
            "a b c d e f g h",
            "DIAGRAM 6.",
            "The rook goes to d8.",
        ];
        let blocks: Vec<RawBlock> = lines.iter().map(|l| para(l)).collect();
        let lifted = lift_text_diagrams(&blocks);
        assert_eq!(lifted.len(), 3, "{lifted:?}");
        assert_eq!(lifted[0], para("White mates in one."));
        assert_eq!(
            lifted[1],
            RawBlock::Figure {
                image: None,
                board: Some("6k1/5ppp/8/8/8/8/5PPP/3R2K1".into()),
                caption: Some("DIAGRAM 6.".into()),
                page: None
            }
        );
        assert_eq!(lifted[2], para("The rook goes to d8."));
    }

    #[test]
    fn knights_as_kt_lower_case_for_black_and_dots_for_empty_squares() {
        let rows = [
            "8 | r | kt | b | q | k | b | kt | r |",
            "7 | p | p | p | p | p | p | p | p |",
            "6 | . | . | . | . | . | . | . | . |",
            "5 | . | . | . | . | . | . | . | . |",
            "4 | . | . | . | . | P | . | . | . |",
            "3 | . | . | . | . | . | . | . | . |",
            "2 | P | P | P | P | . | P | P | P |",
            "1 | R | Kt | B | Q | K | B | Kt | R |",
        ];
        let blocks: Vec<RawBlock> = rows.iter().map(|l| para(l)).collect();
        let lifted = lift_text_diagrams(&blocks);
        assert_eq!(
            lifted,
            vec![RawBlock::Figure {
                image: None,
                board: Some("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR".into()),
                caption: None,
                page: None
            }]
        );
    }

    #[test]
    fn text_that_only_looks_a_bit_like_a_board_is_left_alone() {
        let blocks = vec![para("8 | a table | of | things |"), para("7 | | | | | | | | |"), para("Just prose with a | bar.")];
        assert_eq!(lift_text_diagrams(&blocks), blocks);
        // A board that stops half way is not a board.
        let half: Vec<RawBlock> =
            ["8 | | | | | | | | |", "7 | | | | | | | | |", "And then the text goes on."].iter().map(|l| para(l)).collect();
        assert_eq!(lift_text_diagrams(&half), half);
    }
}
