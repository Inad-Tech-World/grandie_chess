//! Reading a move as books write it. Books are sloppier than PGN: "0-0",
//! "Nb1-d2", "e:d5", "ed", "exd6 e.p.", "e8Q", figurines, German or Spanish
//! piece letters, a missing "x". So a written move is parsed into a
//! [`MovePattern`] (what the text says about the move) and matched against
//! the legal moves of a position; it counts only when exactly one fits.

use std::collections::HashMap;

use shakmaty::{CastlingSide, Chess, File, Move, Position, Rank, Role, Square};

/// Which characters stand for which piece. Files are always lower case
/// (a–h), piece letters upper case, so the Spanish "A" (bishop) and the
/// a-file don't clash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceMap {
    pub name: &'static str,
    letters: HashMap<char, Role>,
}

/// Figurines as fonts print them: the Unicode chess symbols, and the
/// characters of the ChessBase-style figurine fonts many publishers use
/// (¢ king, £ queen, ¤ knight, ¥ bishop, ¦ rook).
const FIGURINES: [(char, Role); 15] = [
    ('¢', Role::King),
    ('£', Role::Queen),
    ('¤', Role::Knight),
    ('¥', Role::Bishop),
    ('¦', Role::Rook),
    ('♔', Role::King),
    ('♕', Role::Queen),
    ('♖', Role::Rook),
    ('♗', Role::Bishop),
    ('♘', Role::Knight),
    ('♚', Role::King),
    ('♛', Role::Queen),
    ('♜', Role::Rook),
    ('♝', Role::Bishop),
    ('♞', Role::Knight),
];

impl PieceMap {
    /// `letters` are the king, queen, rook, bishop and knight, in that order.
    fn new(name: &'static str, letters: [char; 5]) -> Self {
        let roles = [Role::King, Role::Queen, Role::Rook, Role::Bishop, Role::Knight];
        let mut map: HashMap<char, Role> = letters.into_iter().zip(roles).collect();
        // Figurines mean the same in every language.
        map.extend(FIGURINES);
        PieceMap { name, letters: map }
    }

    pub fn english() -> Self {
        PieceMap::new("English", ['K', 'Q', 'R', 'B', 'N'])
    }

    /// The piece letters of the languages chess books are commonly in.
    pub fn all() -> Vec<PieceMap> {
        vec![
            PieceMap::english(),
            PieceMap::new("German", ['K', 'D', 'T', 'L', 'S']),
            PieceMap::new("Spanish", ['R', 'D', 'T', 'A', 'C']),
            PieceMap::new("French", ['R', 'D', 'T', 'F', 'C']),
            PieceMap::new("Dutch", ['K', 'D', 'T', 'L', 'P']),
            PieceMap::new("Portuguese", ['R', 'D', 'T', 'B', 'C']),
        ]
    }

    pub fn role(&self, c: char) -> Option<Role> {
        self.letters.get(&c).copied()
    }

    /// Give a character a meaning (a figurine font's odd glyph, once it has
    /// been worked out which piece it prints).
    pub fn set(&mut self, c: char, role: Role) {
        self.letters.insert(c, role);
    }
}

/// What a written move says about itself. Anything `None` isn't stated.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MovePattern {
    pub castle: Option<CastlingSide>,
    /// The piece moving (a pawn when no piece letter is written).
    pub role: Option<Role>,
    pub from_file: Option<File>,
    pub from_rank: Option<Rank>,
    pub to: Option<Square>,
    /// "ed": only the file of the square is written.
    pub to_file: Option<File>,
    /// `Some(true)` for "x" or ":", `Some(false)` for a dash ("e2-e4").
    pub capture: Option<bool>,
    pub promotion: Option<Role>,
    /// Nothing but a square ("e4"): in prose that is often just a square.
    pub bare_square: bool,
}

/// Marks written straight after a move: check and mate, "!" and "?", the
/// evaluation signs ("11.Be3±", "17.h4+–", "exd4µ"), zugzwang ("Kb5○"), and
/// initiative, attack and counterplay ("17.Rhg1!‚", "Qe7„": ChessBase fonts
/// print ∓ as "µ", ⩲ and ⩱ as "²" and "³", ↑ and ⇆ as "‚" and "„").
const MOVE_MARKS: &[char] = &[
    '!', '?', '+', '#', '†', '‡', '±', '∓', '⩲', '⩱', '∞', '=', 'µ', 'μ', '²', '³', '©', '○', '⊙', '‚', '„', '↑', '→', '⇆', '⇄', '-', '–',
    '—', '−',
];

/// The move without the marks after it: "Nxe5+!?" -> ("Nxe5", "+!?").
pub fn split_suffix(token: &str) -> (&str, &str) {
    let mut end = token.len();
    loop {
        let head = &token[..end];
        let trimmed = head.trim_end_matches(MOVE_MARKS);
        // "N" for a novelty: "13.Ng5!N", "13.h4N", "17.0-0-0N" (but "e8N" is
        // a pawn becoming a knight).
        let trimmed = match trimmed.strip_suffix('N') {
            Some(rest) if rest.ends_with(['!', '?', '+', '0', 'O']) || rest.ends_with(|c: char| ('2'..='7').contains(&c)) => rest,
            _ => trimmed,
        };
        let trimmed = ["e.p.", "e.p", "ep.", "ch.", "ch", "mate"]
            .iter()
            .find_map(|s| trimmed.strip_suffix(s).filter(|rest| rest.ends_with(|c: char| c.is_ascii_digit())))
            .unwrap_or(trimmed);
        if trimmed.len() == end {
            break;
        }
        end = trimmed.len();
    }
    token.split_at(end)
}

fn is_capture_mark(c: char) -> bool {
    matches!(c, 'x' | ':' | '×' | '✕')
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '–' | '—' | '−')
}

/// Parse a move as written. `None` when the text isn't a move at all.
pub fn parse_move(token: &str, map: &PieceMap) -> Option<MovePattern> {
    let (core, _) = split_suffix(token);
    if core.is_empty() {
        return None;
    }
    // Castling, with letters (older books: "o-o") or zeros and any kind of
    // dash.
    let castle: String = core
        .chars()
        .map(|c| {
            if c == '0' || c == 'o' {
                'O'
            } else if is_dash(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    match castle.as_str() {
        "O-O" => return Some(MovePattern { castle: Some(CastlingSide::KingSide), ..Default::default() }),
        "O-O-O" => return Some(MovePattern { castle: Some(CastlingSide::QueenSide), ..Default::default() }),
        _ => {}
    }

    let chars: Vec<char> = core.chars().collect();
    let mut i = 0;
    let role = match map.role(chars[0]) {
        // Older English books write the knight "Kt" ("Kt-f3", "Ktxe5").
        Some(Role::King) if map.name == "English" && chars.get(1) == Some(&'t') && chars.len() > 2 => {
            i = 2;
            Role::Knight
        }
        Some(role) => {
            i = 1;
            role
        }
        // ...and name the pawn: "P-e4", "Pxd5".
        None if map.name == "English" && chars[0] == 'P' && chars.get(1).is_some_and(|c| is_dash(*c) || is_capture_mark(*c)) => {
            i = 1;
            Role::Pawn
        }
        None => Role::Pawn,
    };
    let named_pawn = i == 1 && role == Role::Pawn;
    // Coordinates, as groups of (file, rank): "b1" "d2" in "Nb1-d2", or
    // "b" "d7" in "Nbd7", or "1" "e2" in "R1e2".
    let mut groups: Vec<(Option<File>, Option<Rank>)> = Vec::new();
    let mut capture = None;
    let mut promotion = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(file) = File::from_char(c).filter(|_| c.is_ascii_lowercase()) {
            groups.push((Some(file), None));
        } else if let Some(rank) = Rank::from_char(c) {
            match groups.last_mut() {
                Some((Some(_), r @ None)) => *r = Some(rank),
                _ => groups.push((None, Some(rank))),
            }
        } else if is_capture_mark(c) {
            capture = Some(true);
        } else if is_dash(c) {
            capture.get_or_insert(false);
        } else if c == '=' || c == '(' || c == ')' || c == '/' {
            // Promotion punctuation: "e8=Q", "e8(Q)", "e8/Q".
        } else {
            // A piece letter after the squares is what the pawn becomes;
            // anything else means this isn't a move.
            let piece = map.role(c).filter(|r| *r != Role::King)?;
            if role != Role::Pawn || promotion.is_some() || i + 1 < chars.len() && chars[i + 1] != ')' {
                return None;
            }
            promotion = Some(piece);
        }
        i += 1;
    }
    let (from, to) = match groups.as_slice() {
        [to] => ((None, None), *to),
        [from, to] => (*from, *to),
        _ => return None,
    };
    let mut pattern = MovePattern { role: Some(role), from_file: from.0, from_rank: from.1, capture, promotion, ..Default::default() };
    match to {
        (Some(file), Some(rank)) => pattern.to = Some(Square::from_coords(file, rank)),
        // "ed" or "exd": a pawn capture named by files only, which are
        // always next to each other ("ch" is a check mark, not a move).
        (Some(file), None)
            if role == Role::Pawn && from.1.is_none() && from.0.is_some_and(|f| (u32::from(f)).abs_diff(u32::from(file)) == 1) =>
        {
            pattern.to_file = Some(file);
            pattern.capture = Some(true);
        }
        _ => return None,
    }
    if promotion.is_some() && !pattern.to.is_some_and(|sq| sq.rank() == Rank::First || sq.rank() == Rank::Eighth) {
        return None;
    }
    // "a7-g1" is a diagonal, not a pawn's move: a pawn named by both its
    // squares goes one file across at most, and one or two ranks.
    if let (Role::Pawn, Some(from_file), Some(from_rank), Some(to)) = (role, from.0, from.1, pattern.to) {
        let files = u32::from(from_file).abs_diff(u32::from(to.file()));
        let ranks = u32::from(from_rank).abs_diff(u32::from(to.rank()));
        if files > 1 || !(1..=2).contains(&ranks) {
            return None;
        }
    }
    pattern.bare_square = role == Role::Pawn && !named_pawn && groups.len() == 1 && capture.is_none() && promotion.is_none();
    // "P-e4" is a plain pawn move; "Pxd5" doesn't say which pawn takes.
    if named_pawn && capture == Some(false) {
        pattern.capture = None;
    }
    Some(pattern)
}

fn fits(m: Move, p: &MovePattern, check_capture: bool) -> bool {
    if let Some(side) = p.castle {
        return m.castling_side() == Some(side);
    }
    if m.is_castle() {
        return false;
    }
    if p.role.is_some_and(|r| m.role() != r) {
        return false;
    }
    if p.to.is_some_and(|sq| m.to() != sq) || p.to_file.is_some_and(|f| m.to().file() != f) {
        return false;
    }
    let from = m.from();
    if p.from_file.is_some_and(|f| from.is_none_or(|sq| sq.file() != f))
        || p.from_rank.is_some_and(|r| from.is_none_or(|sq| sq.rank() != r))
    {
        return false;
    }
    // A promotion that doesn't say to what means a queen.
    if m.promotion() != p.promotion && !(p.promotion.is_none() && m.promotion() == Some(Role::Queen)) {
        return false;
    }
    !check_capture || m.is_capture() == p.capture.unwrap_or(false)
}

/// The one legal move in `pos` that the written move can mean. The capture
/// mark is taken seriously first ("Nd5" is not "Nxd5"); when nothing fits,
/// it is ignored, since books often leave the "x" out.
pub fn find_move(pos: &Chess, pattern: &MovePattern) -> Option<Move> {
    let legal = pos.legal_moves();
    // Only a piece move can lose its "x": a pawn capture always names the
    // pawn's file, so "b5" is never "axb5".
    let passes: &[bool] = if pattern.role == Some(Role::Pawn) && pattern.capture.is_none() { &[true] } else { &[true, false] };
    for &check_capture in passes {
        let mut found = legal.iter().filter(|m| fits(**m, pattern, check_capture));
        match (found.next(), found.next()) {
            (Some(m), None) => return Some(*m),
            (Some(_), Some(_)) => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::position::{parse_fen, san_of, START_FEN};

    fn played(fen: &str, written: &str) -> Option<String> {
        let pos = parse_fen(fen).unwrap();
        let pattern = parse_move(written, &PieceMap::english())?;
        find_move(&pos, &pattern).map(|m| san_of(&pos, m))
    }

    const ITALIAN: &str = "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";

    #[test]
    fn reads_moves_the_way_books_write_them() {
        assert_eq!(played(START_FEN, "e4").as_deref(), Some("e4"));
        assert_eq!(played(START_FEN, "e2-e4").as_deref(), Some("e4"));
        assert_eq!(played(START_FEN, "Nf3!").as_deref(), Some("Nf3"));
        assert_eq!(played(START_FEN, "Ng1-f3").as_deref(), Some("Nf3"));
        assert_eq!(played(START_FEN, "♘f3").as_deref(), Some("Nf3"));
        assert_eq!(played(ITALIAN, "0-0").as_deref(), Some("O-O"));
        assert_eq!(played(ITALIAN, "O–O!?").as_deref(), Some("O-O"));
        assert_eq!(played(ITALIAN, "o-o").as_deref(), Some("O-O"));
        assert_eq!(played(ITALIAN, "Bxf7+").as_deref(), Some("Bxf7+"));
        assert_eq!(played(ITALIAN, "B:f7").as_deref(), Some("Bxf7+"));
        // The "x" left out, and a check mark that isn't there.
        assert_eq!(played(ITALIAN, "Bf7").as_deref(), Some("Bxf7+"));
        assert_eq!(played(ITALIAN, "d4+").as_deref(), Some("d4"));
    }

    #[test]
    fn pawn_captures_promotions_and_en_passant() {
        let fen = "rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2";
        assert_eq!(played(fen, "exd5").as_deref(), Some("exd5"));
        assert_eq!(played(fen, "ed").as_deref(), Some("exd5"));
        assert_eq!(played(fen, "e4xd5").as_deref(), Some("exd5"));
        let ep = "rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3";
        assert_eq!(played(ep, "exf6e.p.").as_deref(), Some("exf6"));
        assert_eq!(played(ep, "exf6").as_deref(), Some("exf6"));
        let promo = "8/4P1k1/8/8/8/8/8/4K3 w - - 0 1";
        assert_eq!(played(promo, "e8=Q").as_deref(), Some("e8=Q"));
        assert_eq!(played(promo, "e8Q+").as_deref(), Some("e8=Q"));
        assert_eq!(played(promo, "e8(N)").as_deref(), Some("e8=N+"));
        assert_eq!(played(promo, "e8").as_deref(), Some("e8=Q"), "a promotion that doesn't say to what is a queen");
    }

    #[test]
    fn a_move_must_be_the_only_one_that_fits() {
        // Both knights can go to d2.
        let fen = "rnbqkbnr/pppppppp/8/8/8/5N2/PPPPPPPP/RNBQKB1R w KQkq - 0 1";
        let two = "r1bqkbnr/pppppppp/2n5/8/3P4/5N2/PPP1PPPP/RNBQKB1R w KQkq - 0 1";
        assert_eq!(played(two, "Nd2"), None);
        assert_eq!(played(two, "Nbd2").as_deref(), Some("Nbd2"));
        assert_eq!(played(two, "Nfd2").as_deref(), Some("Nfd2"));
        assert_eq!(played(two, "Nb1-d2").as_deref(), Some("Nbd2"));
        // Not legal here at all.
        assert_eq!(played(fen, "Qh5"), None);
        assert_eq!(played(fen, "O-O"), None);
    }

    #[test]
    fn words_are_not_moves() {
        let map = PieceMap::english();
        for word in [
            "Be", "the", "Black", "King", "a", "Rook", "e", "x", "B12", "N95", "e9", "i4", "Nf3Nf6", "O-O-O-O", "a7-g1", "a1-h8", "e1-h4",
            "",
        ] {
            assert_eq!(parse_move(word, &map), None, "{word}");
        }
        assert!(parse_move("e4", &map).unwrap().bare_square);
        assert!(!parse_move("exd5", &map).unwrap().bare_square);
        assert!(!parse_move("Nf3", &map).unwrap().bare_square);
    }

    #[test]
    fn other_languages_use_their_own_letters() {
        let german = PieceMap::all().into_iter().find(|m| m.name == "German").unwrap();
        let pos = parse_fen(START_FEN).unwrap();
        let m = find_move(&pos, &parse_move("Sf3", &german).unwrap()).unwrap();
        assert_eq!(san_of(&pos, m), "Nf3");
        assert_eq!(parse_move("Sf3", &PieceMap::english()), None);
        // The Spanish bishop is "A", which is not the a-file.
        let spanish = PieceMap::all().into_iter().find(|m| m.name == "Spanish").unwrap();
        assert_eq!(parse_move("Ac4", &spanish).unwrap().role, Some(Role::Bishop));
        assert_eq!(parse_move("a4", &spanish).unwrap().role, Some(Role::Pawn));
    }

    #[test]
    fn old_books_name_the_pawn_and_write_kt_for_the_knight() {
        assert_eq!(played(START_FEN, "P-e4").as_deref(), Some("e4"));
        assert_eq!(played(START_FEN, "Kt-f3").as_deref(), Some("Nf3"));
        assert_eq!(played(ITALIAN, "Ktxe5").as_deref(), Some("Nxe5"));
        assert_eq!(played(ITALIAN, "B-b5").as_deref(), Some("Bb5"));
        let fen = "rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 2";
        assert_eq!(played(fen, "Pxd5").as_deref(), Some("exd5"));
        assert!(!parse_move("P-e4", &PieceMap::english()).unwrap().bare_square, "a named pawn move is a move wherever it stands");
        // "ch" after a move is "check", and two files apart is no capture.
        assert_eq!(parse_move("ch", &PieceMap::english()), None);
        assert_eq!(parse_move("be", &PieceMap::english()), None);
        assert!(parse_move("ed", &PieceMap::english()).is_some());
    }

    #[test]
    fn suffixes_come_off() {
        assert_eq!(split_suffix("Nxe5+!?"), ("Nxe5", "+!?"));
        assert_eq!(split_suffix("exd6e.p."), ("exd6", "e.p."));
        assert_eq!(split_suffix("Qh7mate"), ("Qh7", "mate"));
        assert_eq!(split_suffix("O-O"), ("O-O", ""));
        assert_eq!(split_suffix("O-O-O"), ("O-O-O", ""));
        // Evaluation signs stuck to the move.
        assert_eq!(split_suffix("Be3±"), ("Be3", "±"));
        assert_eq!(split_suffix("h4+–"), ("h4", "+–"));
        assert_eq!(split_suffix("Bf5–+"), ("Bf5", "–+"));
        assert_eq!(split_suffix("exd4µ"), ("exd4", "µ"));
        assert_eq!(split_suffix("0-0="), ("0-0", "="));
        assert_eq!(split_suffix("e8=Q+"), ("e8=Q", "+"));
        assert_eq!(split_suffix("Rhg1!‚"), ("Rhg1", "!‚"));
        assert_eq!(split_suffix("Qe7„"), ("Qe7", "„"));
        // A novelty, and a pawn becoming a knight.
        assert_eq!(split_suffix("Ng5!N"), ("Ng5", "!N"));
        assert_eq!(split_suffix("h4N"), ("h4", "N"));
        assert_eq!(split_suffix("0-0-0N"), ("0-0-0", "N"));
        assert_eq!(split_suffix("O-ON"), ("O-O", "N"));
        assert_eq!(split_suffix("e8N"), ("e8N", ""));
        // "ch" is only a check mark after a square.
        assert_eq!(split_suffix("much"), ("much", ""));
    }
}
