//! Tactical patterns recognised in a line of moves, by the rules.
//!
//! - [`puzzle_tags`]: the attacking sacrifices (Greek gift, knight
//!   sacrifices on f5/d5/e6, exchange and queen sacrifices), tagged onto
//!   Lichess puzzles that have no such theme;
//! - [`detect`]: the motif behind a winning line in a game (a fork, a pin,
//!   a back-rank mate...), so a review can name what was missed or allowed.
//!
//! Written for Grandie Chess from the definitions of the patterns; the
//! detectors are checked against Lichess's own puzzle themes by the
//! `pattern-report` dev tool.

use shakmaty::{attacks, Bitboard, Chess, Color, File, Move, Piece, Position, Rank, Role, Square};

use super::facts::{phase, value};
use crate::game::position::{parse_fen, parse_uci};

/// The tags [`puzzle_tags`] can add, also the ids of their patterns.
pub const DETECTOR_TAGS: &[&str] = &["greekGift", "knightSac", "exchangeSac", "queenSac"];

/// The square on `file` at `rank` (1..=8) counted from `color`'s side.
fn rel(color: Color, file: File, rank: u32) -> Square {
    let r = if color == Color::White { rank - 1 } else { 8 - rank };
    Square::from_coords(file, Rank::new(r))
}

/// One move of a line, with the positions around it.
struct Ply {
    before: Chess,
    m: Move,
    after: Chess,
}

/// Play a line of UCI moves from `pos`, stopping at the first illegal one.
fn play(pos: &Chess, line: &[String]) -> Vec<Ply> {
    let mut out = Vec::new();
    let mut p = pos.clone();
    for uci in line {
        let Ok(m) = parse_uci(&p, uci) else { break };
        let mut after = p.clone();
        after.play_unchecked(m);
        out.push(Ply { before: p, m, after: after.clone() });
        p = after;
    }
    out
}

fn enemy_pawns_attacking(pos: &Chess, sq: Square, color: Color) -> Bitboard {
    attacks::pawn_attacks(color, sq) & pos.board().by_piece(Piece { color: !color, role: Role::Pawn })
}

// ---- attacking sacrifices, for puzzles ----

/// Bxh7+ (or ...Bxh2+) against a king castled on g8, which answers with a
/// king move.
fn greek_gift(solver: Color, plies: &[Ply]) -> bool {
    let (Some(first), Some(reply)) = (plies.first(), plies.get(1)) else { return false };
    first.m.role() == Role::Bishop
        && first.m.capture() == Some(Role::Pawn)
        && first.m.to() == rel(solver, File::H, 7)
        && first.after.is_check()
        && first.before.board().king_of(!solver) == Some(rel(solver, File::G, 8))
        && reply.m.role() == Role::King
}

/// The key move puts a knight on f5, d5 or e6 (f4, d4, e3 for Black), where
/// a pawn can take it.
fn knight_sac(solver: Color, plies: &[Ply]) -> bool {
    let Some(first) = plies.first() else { return false };
    let squares = [rel(solver, File::F, 5), rel(solver, File::D, 5), rel(solver, File::E, 6)];
    first.m.role() == Role::Knight
        && squares.contains(&first.m.to())
        && matches!(first.m.capture(), None | Some(Role::Pawn))
        && enemy_pawns_attacking(&first.after, first.m.to(), solver).any()
}

/// The classic exchange sacrifice: before the endgame, a rook takes a
/// knight or bishop and a pawn takes it back, wrecking the pawns in front of
/// it (...Rxc3 bxc3). One of the first two moves of the solution.
fn exchange_sac(plies: &[Ply]) -> bool {
    plies.iter().enumerate().step_by(2).take(2).any(|(i, p)| {
        p.m.role() == Role::Rook
            && matches!(p.m.capture(), Some(Role::Knight | Role::Bishop))
            && phase(&p.before) != "endgame"
            && plies.get(i + 1).is_some_and(|reply| reply.m.to() == p.m.to() && reply.m.role() == Role::Pawn)
    })
}

/// The opponent takes the solver's queen, and not in a queen trade.
fn queen_sac(plies: &[Ply]) -> bool {
    plies.iter().enumerate().skip(1).step_by(2).any(|(i, reply)| {
        let took_queen = reply.m.capture() == Some(Role::Queen);
        let trade = plies.get(i - 1).is_some_and(|mine| mine.m.capture() == Some(Role::Queen));
        took_queen && !trade
    })
}

/// The attacking-sacrifice tags of a puzzle (Lichess format: `moves[0]` is
/// the opponent's move, then the solver's and the opponent's in turn).
pub fn puzzle_tags(fen: &str, moves: &[String]) -> Vec<&'static str> {
    let Ok(start) = parse_fen(fen) else { return vec![] };
    let Some(first) = moves.first().and_then(|u| parse_uci(&start, u).ok()) else { return vec![] };
    let mut pos = start;
    pos.play_unchecked(first);
    let solver = pos.turn();
    let plies = play(&pos, &moves[1..]);
    let mut tags = Vec::new();
    if greek_gift(solver, &plies) {
        tags.push("greekGift");
    }
    if knight_sac(solver, &plies) {
        tags.push("knightSac");
    }
    if exchange_sac(&plies) {
        tags.push("exchangeSac");
    }
    if queen_sac(&plies) {
        tags.push("queenSac");
    }
    tags
}

// ---- the motif behind a winning line, for reviews ----

/// Solver moves looked at: the idea of a tactic is in its first few moves.
const LOOK_AHEAD: usize = 7;

/// A mated king boxed in by its own pieces, mated by a knight.
fn smothered(end: &Chess, last: &Ply) -> bool {
    let Some(king) = end.board().king_of(end.turn()) else { return false };
    last.m.role() == Role::Knight
        && end.checkers().count() == 1
        && attacks::king_attacks(king).into_iter().all(|sq| end.board().color_at(sq) == Some(end.turn()))
}

/// A mated king on its back rank, mated along that rank by a rook or queen,
/// held in by its own pieces in front of it (usually unmoved pawns): the
/// mating side doesn't cover those squares, the king's own army blocks them.
fn back_rank(end: &Chess) -> bool {
    let loser = end.turn();
    let board = end.board();
    let Some(king) = board.king_of(loser) else { return false };
    let home = if loser == Color::White { Rank::First } else { Rank::Eighth };
    let forward: Vec<Square> = attacks::king_attacks(king).into_iter().filter(|s| s.rank() != home).collect();
    king.rank() == home
        && end.checkers().into_iter().all(|c| c.rank() == home && matches!(board.role_at(c), Some(Role::Rook | Role::Queen)))
        && !forward.is_empty()
        && forward.iter().all(|s| board.color_at(*s) == Some(loser) && board.attacks_to(*s, !loser, board.occupied()).is_empty())
}

/// After `ply`, the long-range pieces of the mover (not the one that moved)
/// that newly attack a king or a valuable piece through the square just
/// left: (attacker, target, the target's role).
fn discovered(ply: &Ply) -> Vec<(Square, Square, Role)> {
    let mover = ply.before.turn();
    let Some(from) = ply.m.from() else { return vec![] };
    let board = ply.after.board();
    let sliders = board.by_color(mover) & (board.bishops_and_queens() | board.rooks_and_queens());
    let mut out = Vec::new();
    for s in sliders.into_iter().filter(|s| *s != ply.m.to()) {
        let Some(piece) = board.piece_at(s) else { continue };
        for t in attacks::attacks(s, piece, board.occupied()) & board.by_color(!mover) {
            let Some(role) = board.role_at(t) else { continue };
            if attacks::between(s, t).contains(from) && (role == Role::King || value(role) >= 3) {
                out.push((s, t, role));
            }
        }
    }
    out
}

/// The motif behind a line won by its first mover: the pattern id of the
/// catalogue (fork, discoveredAttack, discoveredCheck, doubleCheck,
/// backRankMate, smotheredMate, greekGift, mateIn1..4), or `None` when the
/// line isn't a clear case of one. Named only when sure: a wrong name
/// teaches the wrong thing.
pub fn detect(pos: &Chess, line: &[Move]) -> Option<&'static str> {
    let solver = pos.turn();
    let ucis: Vec<String> = line.iter().take(LOOK_AHEAD).map(|m| crate::game::position::uci_of(*m)).collect();
    let plies = play(pos, &ucis);
    let first = plies.first()?;
    let end = &plies.last()?.after;

    // The Greek gift, accepted: Bxh7+ Kxh7 (a Bxh7+ that unmasks a rook or
    // queen is a discovered attack instead).
    let follow_up = plies.get(2).is_some_and(|p| matches!(p.m.role(), Role::Knight | Role::Queen) && p.after.is_check());
    if greek_gift(solver, &plies)
        && plies.get(1).is_some_and(|r| r.m.capture() == Some(Role::Bishop))
        && follow_up
        && discovered(first).is_empty()
    {
        return Some("greekGift");
    }
    if end.is_checkmate() && plies.len() % 2 == 1 {
        let last = plies.last()?;
        if smothered(end, last) {
            return Some("smotheredMate");
        }
        if back_rank(end) {
            return Some("backRankMate");
        }
        return match plies.len().div_ceil(2) {
            1 => Some("mateIn1"),
            2 => Some("mateIn2"),
            3 => Some("mateIn3"),
            4 => Some("mateIn4"),
            _ => None,
        };
    }

    // Otherwise only a clear material win counts, not one counted
    // mid-exchange: a last capture that can be taken back doesn't count.
    let last = plies.last()?;
    let retaken = last.m.is_capture() && !end.board().attacks_to(last.m.to(), end.turn(), end.board().occupied()).is_empty();
    let settled = if retaken && plies.len() > 1 { &plies[plies.len() - 2].after } else { end };
    let gain = material(settled, solver) - material(pos, solver);
    if gain < 2 {
        return None;
    }
    if first.after.checkers().count() >= 2 {
        return Some("doubleCheck");
    }
    let unmasked = discovered(first);
    if unmasked.iter().any(|(_, _, role)| *role == Role::King) {
        return Some("discoveredCheck");
    }
    // A discovered attack: the unmasked piece takes its target, a rook or
    // the queen, soon after.
    let takes = |s: Square, t: Square| plies.iter().skip(2).step_by(2).take(2).any(|p| p.m.from() == Some(s) && p.m.to() == t);
    if unmasked.iter().any(|(s, t, role)| matches!(role, Role::Rook | Role::Queen) && takes(*s, *t)) {
        return Some("discoveredAttack");
    }
    // Fork: the moved piece hits two targets (the king or queen among them,
    // or both worth more than itself) and takes one of them soon.
    let targets = crate::coach::facts::attacked_targets(&first.after, first.m.to());
    let own = value(first.m.role());
    let pieces = targets.iter().filter(|t| t.role != "pawn").count();
    let big =
        targets.iter().any(|t| t.role == "king" || t.role == "queen") || targets.iter().filter(|t| piece_value(t.role) > own).count() >= 2;
    if pieces >= 2 && big && first.m.role() != Role::King {
        let squares: Vec<String> = targets.iter().map(|t| t.square.clone()).collect();
        let mut at = first.m.to();
        for p in plies.iter().skip(2).step_by(2).take(2) {
            if p.m.from() == Some(at) {
                if p.m.is_capture() && squares.contains(&p.m.to().to_string()) {
                    return Some("fork");
                }
                at = p.m.to();
            }
        }
    }
    // Pins, skewers and loose pieces are left unnamed: told apart from forks
    // and other motifs by the rules alone, they were named wrongly too often
    // (pattern-report: 50–77% right against Lichess's themes, where every
    // name kept is 91% or better).
    None
}

fn piece_value(name: &str) -> i32 {
    match name {
        "pawn" => 1,
        "knight" | "bishop" => 3,
        "rook" => 5,
        "queen" => 9,
        _ => 0,
    }
}

fn material(pos: &Chess, color: Color) -> i32 {
    crate::coach::facts::material_for(pos, color)
}

/// [`detect`] from a FEN and SAN moves (a review's lines).
pub fn detect_san(fen: &str, sans: &[String]) -> Option<&'static str> {
    let pos = parse_fen(fen).ok()?;
    let mut p = pos.clone();
    let mut moves = Vec::new();
    for san in sans.iter().take(LOOK_AHEAD) {
        let Ok(m) = crate::game::position::parse_san(&p, san) else { break };
        p.play_unchecked(m);
        moves.push(m);
    }
    detect(&pos, &moves)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(fen: &str, moves: &str) -> Vec<&'static str> {
        puzzle_tags(fen, &moves.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn finds_the_greek_gift() {
        // Bxh7+ Kxh7 Ng5+ Kg8 Qh5.
        let fen = "r1bq1rk1/pppnbppp/4p3/3pP3/3P4/3B1N2/PPP2PPP/RNBQK2R b KQ - 0 8";
        assert_eq!(tags(fen, "c7c5 d3h7 g8h7 f3g5 h7g8 d1h5"), vec!["greekGift"]);
        // The same capture with the king on h8 gives no check: not the pattern.
        let fen = "r1bq1r1k/pppnbppp/4p3/3pP3/3P4/3B1N2/PPP2PPP/RNBQK2R b KQ - 0 8";
        assert!(tags(fen, "c7c5 d3h7").is_empty());
    }

    #[test]
    fn finds_the_greek_gift_for_black() {
        // Mirrored: ...Bxh2+ Kxh2 Ng4+ Kg1 Qh4.
        let fen = "rnbqk2r/ppp2ppp/3b1n2/3p4/3Pp3/4P3/PPPNBPPP/R1BQ1RK1 w kq - 0 8";
        assert_eq!(tags(fen, "c2c4 d6h2 g1h2 f6g4 h2g1 d8h4"), vec!["greekGift"]);
    }

    #[test]
    fn the_double_bishop_sacrifice_starts_as_a_greek_gift() {
        // Lasker's combination: Bxh7+ Kxh7 Qh5+ Kg8 Bxg7. Too rare among the
        // puzzles for a pattern of its own, it counts as a Greek gift.
        let fen = "r2q1rk1/pb2bppp/1p2p3/8/2P5/1P1BP3/PB3PPP/R2Q1RK1 b - - 0 15";
        assert_eq!(tags(fen, "a8c8 d3h7 g8h7 d1h5 h7g8 b2g7"), vec!["greekGift"]);
    }

    #[test]
    fn finds_knight_and_exchange_sacrifices() {
        // Nf5, where the g6 pawn can take it.
        let fen = "r1bq1rk1/pp2bp1p/2np1np1/4p3/3NP3/2N1BP2/PPPQ2PP/R3KB1R b KQ - 0 10";
        assert_eq!(tags(fen, "a7a6 d4f5 g6f5"), vec!["knightSac"]);
        // ...Rxc3 bxc3: the Sicilian exchange sacrifice.
        let fen = "2r2rk1/pp1bppbp/3p1np1/q7/3NP3/2N1BP2/PPPQ2PP/2KR1B1R w - - 0 13";
        assert_eq!(tags(fen, "g2g4 c8c3 b2c3 a5a2"), vec!["exchangeSac"]);
    }

    #[test]
    fn queen_sacrifices_but_not_queen_trades() {
        // Philidor's legacy: Qg8+ Rxg8 Nf7#.
        let fen = "5r1k/p5pp/7N/8/2Q5/8/8/6K1 b - - 0 1";
        assert_eq!(tags(fen, "a7a6 c4g8 f8g8 h6f7"), vec!["queenSac"]);
        let fen = "3qk3/8/8/8/8/8/8/3QK3 w - - 0 1";
        assert!(tags(fen, "e1e2 d8d1 e2d1").is_empty(), "a queen trade");
    }

    fn named(fen: &str, line: &str) -> Option<&'static str> {
        let pos = parse_fen(fen).unwrap();
        let mut p = pos.clone();
        let mut moves = Vec::new();
        for u in line.split_whitespace() {
            let m = parse_uci(&p, u).unwrap();
            p.play_unchecked(m);
            moves.push(m);
        }
        detect(&pos, &moves)
    }

    #[test]
    fn names_the_mates() {
        // Re8#: the king's own pawns hold it in.
        assert_eq!(named("6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1", "e1e8"), Some("backRankMate"));
        // Philidor's legacy.
        assert_eq!(named("5r1k/6pp/p6N/8/2Q5/8/8/6K1 w - - 0 2", "c4g8 f8g8 h6f7"), Some("smotheredMate"));
        // Scholar's mate: just a mate in one.
        assert_eq!(named("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4", "h5f7"), Some("mateIn1"));
    }

    #[test]
    fn names_forks_and_discovered_checks() {
        // ...Nxc2+ forks king and rook, and the rook falls.
        assert_eq!(named("r1bqkbnr/pppp1ppp/8/4p3/1n2P3/8/PPPP1PPP/RNBQKBNR b KQkq - 1 3", "b4c2 e1e2 c2a1"), Some("fork"));
        // Bxa8+: the bishop takes the queen and uncovers the rook's check.
        assert_eq!(named("q3k3/5ppp/8/8/4B3/8/5PPP/4R1K1 w - - 0 1", "e4a8 e8d7"), Some("discoveredCheck"));
    }

    #[test]
    fn names_the_accepted_greek_gift() {
        let fen = "r1bq1rk1/pp1nbppp/4p3/2ppP3/3P4/3B1N2/PPP2PPP/RNBQK2R w KQ - 0 9";
        assert_eq!(named(fen, "d3h7 g8h7 f3g5 h7g8 d1h5"), Some("greekGift"));
    }

    #[test]
    fn quiet_or_unclear_lines_have_no_name() {
        assert_eq!(named(crate::game::position::START_FEN, "e2e4 e7e5 g1f3"), None);
        // Winning a pawn isn't a tactic worth naming.
        assert_eq!(named("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2", "e4d5"), None);
    }

    #[test]
    fn reads_review_lines_in_san() {
        assert_eq!(detect_san("6k1/5ppp/8/8/8/8/5PPP/4R1K1 w - - 0 1", &["Re8#".into()]), Some("backRankMate"));
    }
}
