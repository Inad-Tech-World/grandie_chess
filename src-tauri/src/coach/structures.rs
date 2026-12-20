//! Classic pawn structures, recognised from the pawn skeleton: the IQP,
//! hanging pawns, Carlsbad, the French and King's Indian chains, Benoni,
//! Stonewall, Hedgehog, Maroczy bind and the Scheveningen small centre.
//!
//! Each structure "belongs" to one side (the one with the isolated pawn,
//! the stonewall, the advanced chain...), its owner. The tests are on files
//! and ranks counted from the owner's side, so a structure is found for
//! either colour.

use shakmaty::{Bitboard, Chess, Color, File, Piece, Position, Rank, Role, Square};

use super::positional::pawn_facts;
use super::script::CoachShape;

/// The structures recognised, by the ids of `patterns.json`.
pub const IDS: &[&str] =
    &["iqp", "hangingPawns", "carlsbad", "frenchChain", "kidChain", "benoni", "stonewall", "hedgehog", "maroczy", "scheveningen"];

/// The square on `file` at `rank` (1..=8) counted from `color`'s side.
fn rel(color: Color, file: File, rank: u32) -> Square {
    let r = if color == Color::White { rank - 1 } else { 8 - rank };
    Square::from_coords(file, Rank::new(r))
}

struct Skeleton {
    white: Bitboard,
    black: Bitboard,
}

impl Skeleton {
    fn of(pos: &Chess) -> Self {
        let b = pos.board();
        Skeleton {
            white: b.by_piece(Piece { color: Color::White, role: Role::Pawn }),
            black: b.by_piece(Piece { color: Color::Black, role: Role::Pawn }),
        }
    }

    fn pawns(&self, color: Color) -> Bitboard {
        if color == Color::White {
            self.white
        } else {
            self.black
        }
    }

    /// `color` has a pawn on `file` at relative `rank`.
    fn at(&self, color: Color, file: File, rank: u32) -> bool {
        self.pawns(color).contains(rel(color, file, rank))
    }

    /// `color` has no pawn on `file`.
    fn none(&self, color: Color, file: File) -> bool {
        (self.pawns(color) & Bitboard::from_file(file)).is_empty()
    }
}

/// The structure on the board and its owner, if any. Checked from the most
/// specific to the most general, so a position gets one name.
pub fn classify(pos: &Chess) -> Option<(&'static str, Color)> {
    let s = Skeleton::of(pos);
    for owner in [Color::White, Color::Black] {
        let o = !owner;
        use File::*;
        let facts = pawn_facts(pos, owner);
        // The isolated d-pawn on the fourth rank, the opponent's d-pawn gone.
        if facts.isolated_queen_pawn.is_some_and(|sq| sq == rel(owner, D, 4)) && s.none(o, D) {
            return Some(("iqp", owner));
        }
        if facts.hanging.is_some_and(|(c, d)| c == rel(owner, C, 4) && d == rel(owner, D, 4)) && s.none(o, C) && s.none(o, D) {
            return Some(("hangingPawns", owner));
        }
        // Carlsbad: d4 and e3 with no c-pawn, against d5 and c6 with no e-pawn.
        if s.at(owner, D, 4) && s.at(owner, E, 3) && s.none(owner, C) && s.at(o, D, 4) && s.at(o, C, 3) && s.none(o, E) {
            return Some(("carlsbad", owner));
        }
        // French: d4–e5 against d5–e6.
        if s.at(owner, D, 4) && s.at(owner, E, 5) && s.at(o, D, 4) && s.at(o, E, 3) {
            return Some(("frenchChain", owner));
        }
        // King's Indian: d5–e4 against d6–e5.
        if s.at(owner, D, 5) && s.at(owner, E, 4) && s.at(o, D, 3) && s.at(o, E, 4) {
            return Some(("kidChain", owner));
        }
        // Benoni: d5–e4 with no c-pawn, against c5–d6 with no e-pawn.
        if s.at(owner, D, 5) && s.at(owner, E, 4) && s.none(owner, C) && s.at(o, C, 4) && s.at(o, D, 3) && s.none(o, E) {
            return Some(("benoni", owner));
        }
        // Stonewall: c3–d4–e3–f4.
        if s.at(owner, C, 3) && s.at(owner, D, 4) && s.at(owner, E, 3) && s.at(owner, F, 4) {
            return Some(("stonewall", owner));
        }
        // Hedgehog: b6–d6–e6 with no c-pawn, against c4–e4 with no d-pawn.
        if s.at(owner, B, 3) && s.at(owner, D, 3) && s.at(owner, E, 3) && s.none(owner, C) && s.at(o, C, 4) && s.at(o, E, 4) && s.none(o, D)
        {
            return Some(("hedgehog", owner));
        }
        // Maroczy: c4–e4 with no d-pawn, against d6 with the e-pawn at home
        // and no c-pawn (a Sicilian with ...g6).
        if s.at(owner, C, 4) && s.at(owner, E, 4) && s.none(owner, D) && s.at(o, D, 3) && s.at(o, E, 2) && s.none(o, C) {
            return Some(("maroczy", owner));
        }
        // Scheveningen: d6–e6 with no c-pawn, against e4 with no d-pawn and
        // the c-pawn not on c4.
        if s.at(owner, D, 3) && s.at(owner, E, 3) && s.none(owner, C) && s.at(o, E, 4) && s.none(o, D) && !s.at(o, C, 4) {
            return Some(("scheveningen", owner));
        }
    }
    None
}

fn circle(sq: Square, brush: &str) -> CoachShape {
    CoachShape::circle(&sq.to_string(), brush)
}

/// A pawn of `color` on `file` pushed to relative `to`, as an arrow from
/// where it stands now, if it stands behind `to`.
fn push(pos: &Chess, color: Color, file: File, to: u32, brush: &str) -> Option<CoachShape> {
    let target = rel(color, file, to);
    let pawns = pos.board().by_piece(Piece { color, role: Role::Pawn }) & Bitboard::from_file(file);
    let from = pawns.into_iter().find(|p| if color == Color::White { p.rank() < target.rank() } else { p.rank() > target.rank() })?;
    CoachShape::arrow(&format!("{from}{target}"), brush)
}

/// The board shapes of a structure's typical plans: (owner's, opponent's).
pub fn plan_shapes(pos: &Chess, id: &str, owner: Color) -> (Vec<CoachShape>, Vec<CoachShape>) {
    use File::*;
    let o = !owner;
    let mut mine = Vec::new();
    let mut theirs = Vec::new();
    match id {
        "iqp" => {
            mine.extend([circle(rel(owner, E, 5), "green"), circle(rel(owner, C, 5), "green")]);
            theirs.push(circle(rel(owner, D, 5), "red"));
        }
        "hangingPawns" => {
            mine.extend(push(pos, owner, D, 5, "green"));
            theirs.extend([circle(rel(owner, C, 4), "red"), circle(rel(owner, D, 4), "red")]);
        }
        "carlsbad" => {
            mine.extend(push(pos, owner, B, 5, "green"));
            mine.push(circle(rel(o, C, 3), "red"));
            theirs.push(circle(rel(o, E, 5), "green"));
        }
        "frenchChain" => {
            mine.extend(push(pos, owner, F, 5, "green"));
            theirs.extend(push(pos, o, C, 4, "green"));
            theirs.extend(push(pos, o, F, 3, "green"));
            theirs.push(circle(rel(owner, D, 4), "red"));
        }
        "kidChain" => {
            mine.extend(push(pos, owner, C, 5, "green"));
            theirs.extend(push(pos, o, F, 4, "green"));
        }
        "benoni" => {
            mine.extend(push(pos, owner, E, 5, "green"));
            theirs.extend(push(pos, o, B, 4, "green"));
        }
        "stonewall" => {
            mine.push(circle(rel(owner, E, 5), "green"));
            theirs.push(circle(rel(owner, E, 4), "red"));
        }
        "hedgehog" => {
            mine.extend(push(pos, owner, B, 4, "green"));
            mine.extend(push(pos, owner, D, 4, "green"));
        }
        "maroczy" => {
            mine.push(circle(rel(owner, D, 5), "green"));
            theirs.extend(push(pos, o, B, 4, "green"));
            theirs.extend(push(pos, o, F, 4, "green"));
        }
        "scheveningen" => {
            mine.extend(push(pos, owner, B, 4, "green"));
            mine.extend(push(pos, owner, D, 4, "green"));
            theirs.extend(push(pos, o, G, 5, "green"));
        }
        _ => {}
    }
    (mine, theirs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::position::{parse_fen, parse_san, START_FEN};

    fn after(line: &str) -> Chess {
        let mut pos = parse_fen(START_FEN).unwrap();
        for san in line.split_whitespace() {
            let m = parse_san(&pos, san).unwrap();
            pos.play_unchecked(m);
        }
        pos
    }

    #[test]
    fn the_positional_structures_are_recognised() {
        // The lines of positional.json's structures.
        let cases = [
            ("d4 d5 c4 e6 Nc3 Nf6 cxd5 exd5 Bg5 Be7 e3 c6 Bd3 Nbd7 Qc2 O-O Nf3 Re8 O-O Nf8", "carlsbad", Color::White),
            ("e4 c6 d4 d5 exd5 cxd5 c4 Nf6 Nc3 e6 Nf3 Be7 cxd5 Nxd5 Bd3 Nc6 O-O O-O Re1 Bf6", "iqp", Color::White),
            ("e4 c5 Nf3 Nc6 d4 cxd4 Nxd4 g6 c4 Bg7 Be3 Nf6 Nc3 O-O Be2 d6 O-O Bd7", "maroczy", Color::White),
            ("e4 e6 d4 d5 e5 c5 c3 Nc6 Nf3 Qb6 a3 Bd7 b4 cxd4 cxd4 Rc8 Be2 Nge7 O-O", "frenchChain", Color::White),
            ("d4 Nf6 c4 g6 Nc3 Bg7 e4 d6 Nf3 O-O Be2 e5 O-O Nc6 d5 Ne7", "kidChain", Color::White),
            ("c4 c5 Nf3 Nf6 g3 b6 Bg2 Bb7 O-O e6 Nc3 Be7 d4 cxd4 Qxd4 d6 Rd1 a6 b3 Nbd7 e4 Qc7", "hedgehog", Color::Black),
        ];
        for (line, id, owner) in cases {
            assert_eq!(classify(&after(line)), Some((id, owner)), "{line}");
        }
    }

    #[test]
    fn more_structures_for_either_side() {
        // Modern Benoni.
        let benoni = after("d4 Nf6 c4 c5 d5 e6 Nc3 exd5 cxd5 d6 e4 g6 Nf3 Bg7 Be2 O-O O-O");
        assert_eq!(classify(&benoni), Some(("benoni", Color::White)));
        // A Black Stonewall in the Dutch.
        let dutch = after("d4 f5 c4 Nf6 g3 e6 Bg2 d5 Nf3 c6 O-O Bd6");
        assert_eq!(classify(&dutch), Some(("stonewall", Color::Black)));
        // Scheveningen.
        let scheveningen = after("e4 c5 Nf3 d6 d4 cxd4 Nxd4 Nf6 Nc3 e6 Be2 Be7 O-O O-O");
        assert_eq!(classify(&scheveningen), Some(("scheveningen", Color::Black)));
        // Hanging pawns for Black (QGD Tartakower).
        let hanging = parse_fen("r2q1rk1/p3bppp/5n2/2pp4/8/1P2PN2/PB3PPP/R2Q1RK1 w - - 0 14").unwrap();
        assert_eq!(classify(&hanging), Some(("hangingPawns", Color::Black)));
        // With a b-pawn beside them, and a White d-pawn in front, they aren't.
        let not = parse_fen("r2q1rk1/p3bppp/1p3n2/2pp4/3P4/1P2PN2/PB3PPP/R2Q1RK1 w - - 0 14").unwrap();
        assert_eq!(classify(&not), None);
    }

    #[test]
    fn ordinary_positions_have_no_name() {
        assert_eq!(classify(&after("")), None);
        assert_eq!(classify(&after("e4 e5 Nf3 Nc6 Bb5 a6 Ba4 Nf6 O-O Be7")), None);
    }

    #[test]
    fn plans_have_shapes() {
        let carlsbad = after("d4 d5 c4 e6 Nc3 Nf6 cxd5 exd5 Bg5 Be7 e3 c6 Bd3 Nbd7 Qc2 O-O Nf3 Re8 O-O Nf8");
        let (mine, theirs) = plan_shapes(&carlsbad, "carlsbad", Color::White);
        assert!(mine.iter().any(|s| s.orig == "b2" && s.dest.as_deref() == Some("b5")), "{mine:?}");
        assert!(theirs.iter().any(|s| s.orig == "e4"), "{theirs:?}");
        for id in IDS {
            let _ = plan_shapes(&carlsbad, id, Color::Black);
        }
    }
}
