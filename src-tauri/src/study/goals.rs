//! Practice goals, written the way Lichess writes them in a study chapter's
//! `Termination` tag ("mate in 2", "draw in 20", "equalize in 10", "+500cp in
//! 7", "promotion with +100cp"), plus plain words ("win", "draw", "keep the
//! advantage in 15", "promote").

use serde::{Deserialize, Serialize};
use specta::Type;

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
}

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
