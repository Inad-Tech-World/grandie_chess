//! Practice goals, written the way Lichess writes them in a study chapter's
//! `Termination` tag ("mate in 2", "draw in 20", "equalize in 10", "+500cp in
//! 7", "promotion with +100cp"), plus plain words ("win", "draw", "keep the
//! advantage in 15", "promote"), and positional plans ("knight to d5 in 8",
//! "rooks doubled on the c-file in 10", "win the pawn on d6 in 15").

use serde::{Deserialize, Serialize};
use shakmaty::{Bitboard, Chess, Color, Piece, Position, Role, Square};
use specta::Type;

/// A piece a plan puts somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PlanPiece {
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PlanPiece {
    fn role(self) -> Role {
        match self {
            PlanPiece::Knight => Role::Knight,
            PlanPiece::Bishop => Role::Bishop,
            PlanPiece::Rook => Role::Rook,
            PlanPiece::Queen => Role::Queen,
            PlanPiece::King => Role::King,
        }
    }

    fn name(self) -> &'static str {
        crate::coach::facts::role_name(self.role())
    }
}

/// What a positional plan must achieve. Squares and files are 0..63 / 0..7.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PlanCheck {
    /// A piece of the learner's on a square (still there after the reply).
    #[serde(rename_all = "camelCase")]
    PieceOn { piece: PlanPiece, square: u8 },
    /// Both of the learner's rooks on a file.
    #[serde(rename_all = "camelCase")]
    RooksDoubled { file: u8 },
    /// A rook of the learner's on their seventh rank.
    RookOnSeventh,
    /// The opponent's pawn on this square captured.
    #[serde(rename_all = "camelCase")]
    WinPawn { square: u8 },
    /// A pawn of the learner's on this square (a pawn break).
    #[serde(rename_all = "camelCase")]
    PawnTo { square: u8 },
    /// Both sides' bishops of one colour gone.
    #[serde(rename_all = "camelCase")]
    TradeBishops { dark: bool },
}

fn square_name(sq: u8) -> String {
    Square::new(u32::from(sq)).to_string()
}

fn file_letter(file: u8) -> char {
    (b'a' + file) as char
}

impl PlanCheck {
    fn describe(self) -> String {
        match self {
            PlanCheck::PieceOn { piece, square } => format!("Get a {} to {}", piece.name(), square_name(square)),
            PlanCheck::RooksDoubled { file } => format!("Double your rooks on the {}-file", file_letter(file)),
            PlanCheck::RookOnSeventh => "Put a rook on the seventh rank".into(),
            PlanCheck::WinPawn { square } => format!("Win the pawn on {}", square_name(square)),
            PlanCheck::PawnTo { square } => format!("Play the pawn break to {}", square_name(square)),
            PlanCheck::TradeBishops { dark } => format!("Trade the {}-squared bishops", if dark { "dark" } else { "light" }),
        }
    }

    /// Whether `pos` shows the plan done, for `learner`, starting from `start`.
    pub fn met(self, pos: &Chess, learner: Color, start: &Chess) -> bool {
        let board = pos.board();
        let mine = |role: Role| board.by_piece(Piece { color: learner, role });
        match self {
            PlanCheck::PieceOn { piece, square } => mine(piece.role()).contains(Square::new(u32::from(square))),
            PlanCheck::RooksDoubled { file } => (mine(Role::Rook) & Bitboard::from_file(shakmaty::File::new(u32::from(file)))).count() >= 2,
            PlanCheck::RookOnSeventh => {
                let rank = if learner == Color::White { shakmaty::Rank::Seventh } else { shakmaty::Rank::Second };
                !(mine(Role::Rook) & Bitboard::from_rank(rank)).is_empty()
            }
            PlanCheck::WinPawn { square } => {
                let theirs = |p: &Chess| p.board().by_piece(Piece { color: !learner, role: Role::Pawn });
                !theirs(pos).contains(Square::new(u32::from(square))) && theirs(pos).count() < theirs(start).count()
            }
            PlanCheck::PawnTo { square } => mine(Role::Pawn).contains(Square::new(u32::from(square))),
            PlanCheck::TradeBishops { dark } => {
                let complex = if dark { Bitboard::DARK_SQUARES } else { Bitboard::LIGHT_SQUARES };
                (board.by_role(Role::Bishop) & complex).is_empty()
            }
        }
    }
}

fn parse_square(text: &str) -> Option<u8> {
    text.trim().trim_end_matches(['.', ',']).parse::<Square>().ok().map(|s| s.to_u32() as u8)
}

/// "knight to d5", "rooks doubled on the c-file", "rook to the 7th", "win
/// the pawn on d6", "play b5", "trade the dark-squared bishops".
fn parse_plan(t: &str) -> Option<PlanCheck> {
    let pieces = [
        ("knight", PlanPiece::Knight),
        ("bishop", PlanPiece::Bishop),
        ("rook", PlanPiece::Rook),
        ("queen", PlanPiece::Queen),
        ("king", PlanPiece::King),
    ];
    if t.starts_with("rook to the 7th") || t.starts_with("rook to the seventh") {
        return Some(PlanCheck::RookOnSeventh);
    }
    for (word, piece) in pieces {
        if let Some(rest) = t.strip_prefix(word).and_then(|r| r.trim().strip_prefix("to ")) {
            return parse_square(rest).map(|square| PlanCheck::PieceOn { piece, square });
        }
    }
    if let Some(rest) = t.strip_prefix("rooks doubled on the ").or_else(|| t.strip_prefix("double rooks on the ")) {
        let c = rest.chars().next()?;
        return ('a'..='h').contains(&c).then(|| PlanCheck::RooksDoubled { file: c as u8 - b'a' });
    }
    if let Some(rest) = t.strip_prefix("win the pawn on ") {
        return parse_square(rest).map(|square| PlanCheck::WinPawn { square });
    }
    if let Some(rest) = t.strip_prefix("play ") {
        return parse_square(rest).map(|square| PlanCheck::PawnTo { square });
    }
    match t {
        "trade the dark-squared bishops" => Some(PlanCheck::TradeBishops { dark: true }),
        "trade the light-squared bishops" => Some(PlanCheck::TradeBishops { dark: false }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Goal {
    /// Checkmate, however long it takes.
    Mate,
    #[serde(rename_all = "camelCase")]
    MateIn { moves: u32 },
    /// Keep the draw for this many moves (or reach a drawn end).
    #[serde(rename_all = "camelCase")]
    DrawIn { moves: u32 },
    /// Promote a pawn and still be winning.
    Promote,
    /// Hold the balance for this many moves.
    #[serde(rename_all = "camelCase")]
    Equalize { moves: u32 },
    /// Keep an advantage (at least `win` % winning chances) for this many moves.
    #[serde(rename_all = "camelCase")]
    Advantage { moves: u32, win: u32 },
    /// Carry out a positional plan within this many moves, keeping at least
    /// `keep` % winning chances.
    #[serde(rename_all = "camelCase")]
    Plan { check: PlanCheck, moves: u32, keep: u32 },
}

/// The winning chances a plan must keep: about equal or better (the
/// practice positions start balanced, and engine scores wobble a little).
pub const PLAN_KEEP: u32 = 42;

/// A goal in Lichess's or plain words; `None` when it isn't one.
pub fn parse(text: &str) -> Option<Goal> {
    let t = text.trim().to_lowercase();
    let number_after = |prefix: &str| t.strip_prefix(prefix).and_then(|r| r.trim().parse::<u32>().ok());
    if t == "mate" || t == "win" || t == "checkmate" {
        return Some(Goal::Mate);
    }
    if let Some(n) = number_after("mate in") {
        return Some(Goal::MateIn { moves: n.max(1) });
    }
    if t == "draw" {
        return Some(Goal::DrawIn { moves: 30 });
    }
    if let Some(n) = number_after("draw in") {
        return Some(Goal::DrawIn { moves: n.max(1) });
    }
    if t == "promote" || t == "promotion" || t.starts_with("promotion with") {
        return Some(Goal::Promote);
    }
    if let Some(n) = number_after("equalize in").or_else(|| number_after("equalise in")).or_else(|| number_after("hold the balance in")) {
        return Some(Goal::Equalize { moves: n.max(1) });
    }
    if let Some(n) = number_after("keep the advantage in") {
        return Some(Goal::Advantage { moves: n.max(1), win: 62 });
    }
    // A positional plan: "knight to d5 in 8".
    if let Some((plan, moves)) = t.rsplit_once(" in ") {
        if let (Some(check), Ok(moves)) = (parse_plan(plan.trim()), moves.trim().parse::<u32>()) {
            return Some(Goal::Plan { check, moves: moves.max(1), keep: PLAN_KEEP });
        }
    }
    // "+500cp in 7": an evaluation to reach (a rough win % for it).
    if let Some(rest) = t.strip_prefix('+') {
        let (cp, moves) = rest.split_once("cp in")?;
        let cp: f64 = cp.trim().parse().ok()?;
        let moves: u32 = moves.trim().parse().ok()?;
        let win = (50.0 + 50.0 * (2.0 / (1.0 + (-0.00368208 * cp).exp()) - 1.0)).round() as u32;
        return Some(Goal::Advantage { moves: moves.max(1), win: win.clamp(55, 97) });
    }
    None
}

/// The goal as a task for the learner.
pub fn describe(goal: Goal) -> String {
    match goal {
        Goal::Mate => "Checkmate.".into(),
        Goal::MateIn { moves: 1 } => "Mate in one move.".into(),
        Goal::MateIn { moves } => format!("Mate in {moves} moves."),
        Goal::DrawIn { moves } => format!("Hold the draw for {moves} moves."),
        Goal::Promote => "Promote a pawn and keep the win.".into(),
        Goal::Equalize { moves } => format!("Hold the balance for {moves} moves."),
        Goal::Advantage { moves, .. } => format!("Keep your advantage for {moves} moves."),
        Goal::Plan { check, moves, .. } => format!("{} within {moves} moves, and keep a good position.", check.describe()),
    }
}

/// How the game stands after a learner's move and the reply.
#[derive(Debug, Clone, Copy, Default)]
pub struct Situation {
    /// The learner's moves so far.
    pub moves: u32,
    pub learner_mated_opponent: bool,
    pub learner_mated: bool,
    /// Stalemate, insufficient material or repetition.
    pub drawn: bool,
    pub promoted: bool,
    /// The tablebase's verdict for the learner: 1 won, 0 drawn, -1 lost.
    pub tablebase: Option<i8>,
    /// The engine's winning chances for the learner (when there is no
    /// tablebase verdict).
    pub learner_win: Option<f64>,
    /// The learner's last move was a blunder (engine positions).
    pub blunder: bool,
    /// The position (after the reply) shows the goal's plan carried out.
    pub plan_met: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum GoalStatus {
    Ongoing,
    Success { message: String },
    Failure { message: String },
}

fn winning(s: &Situation) -> Option<bool> {
    match (s.tablebase, s.learner_win) {
        (Some(t), _) => Some(t == 1),
        (None, Some(w)) => Some(w >= 70.0),
        _ => None,
    }
}

fn lost(s: &Situation) -> bool {
    s.learner_mated || s.tablebase == Some(-1) || (s.tablebase.is_none() && s.learner_win.is_some_and(|w| w < 20.0))
}

pub fn status(goal: Goal, s: &Situation) -> GoalStatus {
    let ok = |m: &str| GoalStatus::Success { message: m.to_string() };
    let fail = |m: &str| GoalStatus::Failure { message: m.to_string() };
    match goal {
        Goal::Mate | Goal::MateIn { .. } => {
            if s.learner_mated_opponent {
                return ok("Checkmate!");
            }
            if let Goal::MateIn { moves } = goal {
                if s.moves >= moves {
                    return fail(&format!("No mate in {moves}."));
                }
            }
            if s.drawn {
                return fail("That's a draw: the win slipped away.");
            }
            if winning(s) == Some(false) || s.blunder {
                return fail("The win slipped away.");
            }
            GoalStatus::Ongoing
        }
        Goal::Promote => {
            if s.drawn || winning(s) == Some(false) || s.blunder {
                return fail("The win slipped away.");
            }
            if s.promoted || s.learner_mated_opponent {
                return ok("Promoted, and still winning!");
            }
            GoalStatus::Ongoing
        }
        Goal::DrawIn { moves } => {
            if lost(s) {
                return fail("That position is lost.");
            }
            if s.drawn {
                return ok("A draw: well held!");
            }
            if s.moves >= moves {
                return ok(&format!("You held the draw for {moves} moves."));
            }
            GoalStatus::Ongoing
        }
        Goal::Equalize { moves } => {
            if lost(s) || s.blunder || s.learner_win.is_some_and(|w| w < 25.0) {
                return fail("The balance tipped against you.");
            }
            if s.moves >= moves {
                return if s.learner_win.is_none_or(|w| w >= 38.0) || s.tablebase.is_some_and(|t| t >= 0) {
                    ok("You held the balance.")
                } else {
                    fail("The position has become worse.")
                };
            }
            GoalStatus::Ongoing
        }
        Goal::Plan { moves, keep, .. } => {
            let keep = f64::from(keep);
            if lost(s) || s.blunder || s.learner_win.is_some_and(|w| w < keep - 15.0) {
                return fail("The position slipped away before the plan was done.");
            }
            if s.plan_met || s.learner_mated_opponent {
                return if s.learner_win.is_none_or(|w| w >= keep) {
                    ok("Plan carried out, and your position is still good!")
                } else {
                    fail("The plan is done, but the position got worse on the way.")
                };
            }
            if s.moves >= moves {
                return fail(&format!("The plan wasn't carried out in {moves} moves."));
            }
            GoalStatus::Ongoing
        }
        Goal::Advantage { moves, win } => {
            if lost(s) || s.blunder || s.learner_win.is_some_and(|w| w < 50.0) {
                return fail("The advantage slipped away.");
            }
            if s.learner_mated_opponent {
                return ok("Checkmate!");
            }
            if s.moves >= moves {
                return if s.learner_win.is_none_or(|w| w >= f64::from(win)) || s.tablebase == Some(1) {
                    ok("You kept your advantage.")
                } else {
                    fail("The advantage has shrunk too much.")
                };
            }
            GoalStatus::Ongoing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lichess_goals_are_read() {
        assert_eq!(parse("mate"), Some(Goal::Mate));
        assert_eq!(parse("mate in 2"), Some(Goal::MateIn { moves: 2 }));
        assert_eq!(parse("draw in 20"), Some(Goal::DrawIn { moves: 20 }));
        assert_eq!(parse("equalize in 10"), Some(Goal::Equalize { moves: 10 }));
        assert_eq!(parse("promotion with +100cp"), Some(Goal::Promote));
        let Some(Goal::Advantage { moves: 7, win }) = parse("+500cp in 7") else { panic!() };
        assert!(win > 80, "{win}");
        assert_eq!(parse("keep the advantage in 15"), Some(Goal::Advantage { moves: 15, win: 62 }));
        assert_eq!(parse("1-0"), None);
        assert_eq!(parse("Normal"), None);
    }

    #[test]
    fn plans_are_read_and_checked() {
        let sq = |s: &str| s.parse::<Square>().unwrap().to_u32() as u8;
        assert_eq!(
            parse("knight to d5 in 8"),
            Some(Goal::Plan { check: PlanCheck::PieceOn { piece: PlanPiece::Knight, square: sq("d5") }, moves: 8, keep: PLAN_KEEP })
        );
        assert_eq!(
            parse("Rooks doubled on the c-file in 10"),
            Some(Goal::Plan { check: PlanCheck::RooksDoubled { file: 2 }, moves: 10, keep: PLAN_KEEP })
        );
        assert_eq!(parse("rook to the 7th in 12"), Some(Goal::Plan { check: PlanCheck::RookOnSeventh, moves: 12, keep: PLAN_KEEP }));
        assert_eq!(
            parse("win the pawn on d6 in 15"),
            Some(Goal::Plan { check: PlanCheck::WinPawn { square: sq("d6") }, moves: 15, keep: PLAN_KEEP })
        );
        assert_eq!(parse("play b5 in 8"), Some(Goal::Plan { check: PlanCheck::PawnTo { square: sq("b5") }, moves: 8, keep: PLAN_KEEP }));
        assert_eq!(
            parse("trade the dark-squared bishops in 10"),
            Some(Goal::Plan { check: PlanCheck::TradeBishops { dark: true }, moves: 10, keep: PLAN_KEEP })
        );
        assert_eq!(parse("knight to z9 in 8"), None);
        assert_eq!(describe(parse("knight to d5 in 8").unwrap()), "Get a knight to d5 within 8 moves, and keep a good position.");

        let start = crate::game::position::parse_fen("4k3/8/3p4/8/8/8/8/R2RK3 w - - 0 1").unwrap();
        let doubled = crate::game::position::parse_fen("4k3/8/3p4/8/8/8/3R4/3RK3 w - - 0 1").unwrap();
        assert!(PlanCheck::RooksDoubled { file: 3 }.met(&doubled, Color::White, &start));
        assert!(!PlanCheck::RooksDoubled { file: 3 }.met(&start, Color::White, &start));
        let won = crate::game::position::parse_fen("4k3/8/3R4/8/8/8/8/R3K3 b - - 0 1").unwrap();
        assert!(PlanCheck::WinPawn { square: sq("d6") }.met(&won, Color::White, &start));
        // The pawn moving on isn't winning it.
        let moved = crate::game::position::parse_fen("4k3/8/8/3p4/8/8/8/R2RK3 w - - 0 1").unwrap();
        assert!(!PlanCheck::WinPawn { square: sq("d6") }.met(&moved, Color::White, &start));
        assert!(PlanCheck::RookOnSeventh.met(
            &crate::game::position::parse_fen("4k3/3R4/3p4/8/8/8/8/R3K3 b - - 0 1").unwrap(),
            Color::White,
            &start
        ));
    }

    #[test]
    fn plans_are_judged() {
        let goal = parse("knight to d5 in 8").unwrap();
        let s = |f: fn(&mut Situation)| {
            let mut s = Situation::default();
            f(&mut s);
            s
        };
        assert_eq!(status(goal, &s(|s| s.learner_win = Some(60.0))), GoalStatus::Ongoing);
        assert!(matches!(
            status(
                goal,
                &s(|s| {
                    s.plan_met = true;
                    s.learner_win = Some(62.0)
                })
            ),
            GoalStatus::Success { .. }
        ));
        assert!(matches!(
            status(
                goal,
                &s(|s| {
                    s.plan_met = true;
                    s.learner_win = Some(35.0)
                })
            ),
            GoalStatus::Failure { .. }
        ));
        assert!(matches!(status(goal, &s(|s| s.learner_win = Some(20.0))), GoalStatus::Failure { .. }));
        assert!(matches!(
            status(
                goal,
                &s(|s| {
                    s.moves = 8;
                    s.learner_win = Some(60.0)
                })
            ),
            GoalStatus::Failure { .. }
        ));
    }

    #[test]
    fn goals_are_judged() {
        let s = |f: fn(&mut Situation)| {
            let mut s = Situation::default();
            f(&mut s);
            s
        };
        assert!(matches!(status(Goal::Mate, &s(|s| s.learner_mated_opponent = true)), GoalStatus::Success { .. }));
        assert!(matches!(status(Goal::Mate, &s(|s| s.tablebase = Some(0))), GoalStatus::Failure { .. }));
        assert_eq!(status(Goal::Mate, &s(|s| s.tablebase = Some(1))), GoalStatus::Ongoing);
        assert!(matches!(status(Goal::MateIn { moves: 2 }, &s(|s| s.moves = 2)), GoalStatus::Failure { .. }));
        assert!(matches!(status(Goal::DrawIn { moves: 20 }, &s(|s| s.moves = 20)), GoalStatus::Success { .. }));
        assert!(matches!(status(Goal::DrawIn { moves: 20 }, &s(|s| s.tablebase = Some(-1))), GoalStatus::Failure { .. }));
        assert!(matches!(status(Goal::DrawIn { moves: 20 }, &s(|s| s.drawn = true)), GoalStatus::Success { .. }));
        assert!(matches!(
            status(
                Goal::Promote,
                &s(|s| {
                    s.promoted = true;
                    s.tablebase = Some(1)
                })
            ),
            GoalStatus::Success { .. }
        ));
        assert!(matches!(
            status(
                Goal::Promote,
                &s(|s| {
                    s.promoted = true;
                    s.tablebase = Some(0)
                })
            ),
            GoalStatus::Failure { .. }
        ));
        assert!(matches!(
            status(
                Goal::Equalize { moves: 10 },
                &s(|s| {
                    s.moves = 10;
                    s.learner_win = Some(45.0)
                })
            ),
            GoalStatus::Success { .. }
        ));
        assert!(matches!(status(Goal::Equalize { moves: 10 }, &s(|s| s.blunder = true)), GoalStatus::Failure { .. }));
        assert!(matches!(
            status(
                Goal::Advantage { moves: 5, win: 62 },
                &s(|s| {
                    s.moves = 5;
                    s.learner_win = Some(55.0)
                })
            ),
            GoalStatus::Failure { .. }
        ));
    }
}
