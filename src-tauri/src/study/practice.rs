//! Practising a position towards a goal, like "practice with the computer"
//! on Lichess: the learner moves, the move is judged, the other side
//! answers with its best move, and the goal decides when it's over.
//!
//! With seven pieces or fewer the tablebase judges and defends perfectly:
//! a move that changes the result (a win into a draw, a draw into a loss)
//! is a blunder. Otherwise the coach's engine judges and answers.

use std::future::Future;

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};
use specta::Type;

use super::goals::{self, GoalStatus, Situation};
use crate::analysis::classify::MoveClass;
use crate::coach::MoveContext;
use crate::error::{Error, Result};
use crate::game::position::{fen_of, parse_fen, parse_uci, san_of, uci_of};
use crate::net::tablebase::{covers, TbPosition};

/// What judges and answers the moves.
pub trait Judge: Sync {
    /// The tablebase's view of a position (`None` when it can't be asked).
    fn tablebase(&self, fen: &str) -> impl Future<Output = Option<TbPosition>> + Send;
    /// The tablebase's best line from a position, in SAN.
    fn tablebase_line(&self, fen: &str) -> impl Future<Output = Vec<String>> + Send;
    /// The engine's verdict on a move.
    fn engine_verdict(&self, fen: &str, played: &str) -> impl Future<Output = Result<MoveContext>> + Send;
    /// The engine's best move in a position (UCI).
    fn engine_best(&self, fen: &str) -> impl Future<Output = Result<Option<String>>> + Send;
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PracticeRequest {
    /// The position before the learner's move.
    pub fen: String,
    pub played: String,
    pub goal: String,
    /// The learner's moves before this one.
    pub moves_before: u32,
    /// The positions so far, as FENs, for repetitions.
    pub history: Vec<String>,
    /// The practice position, for plans that compare with it ("win the
    /// pawn on d6"); the current position when missing.
    #[serde(default)]
    pub start_fen: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PracticeReply {
    pub uci: String,
    pub san: String,
    pub fen: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PracticeStep {
    pub class: MoveClass,
    pub best_san: Option<String>,
    pub san: String,
    /// The position after the learner's move.
    pub fen_after: String,
    /// The other side's answer, unless the game is over.
    pub reply: Option<PracticeReply>,
    pub moves: u32,
    pub status: GoalStatus,
    /// "tablebase" or "engine".
    pub judged_by: String,
    /// The coach's demonstration of a mistake (filled in by the command).
    pub script: Option<crate::coach::script::CoachScript>,
}

/// The move and what to explain about it, before the coach's words.
pub struct Judged {
    pub step: PracticeStep,
    pub explain: Option<MoveContext>,
}

fn key(fen: &str) -> String {
    fen.split(' ').take(4).collect::<Vec<_>>().join(" ")
}

fn score_win(score: i8) -> f64 {
    match score {
        1 => 100.0,
        0 => 50.0,
        _ => 0.0,
    }
}

fn drawn(pos: &Chess, history: &[String]) -> bool {
    if pos.is_stalemate() || pos.is_insufficient_material() {
        return true;
    }
    let k = key(&fen_of(pos));
    history.iter().filter(|h| key(h) == k).count() >= 2
}

pub async fn step<J: Judge>(judge: &J, req: &PracticeRequest) -> Result<Judged> {
    let goal = goals::parse(&req.goal).ok_or_else(|| Error::other(format!("unknown goal {}", req.goal)))?;
    let pos = parse_fen(&req.fen)?;
    let learner: Color = pos.turn();
    let m = parse_uci(&pos, &req.played)?;
    let san = san_of(&pos, m);
    let mut after = pos.clone();
    after.play_unchecked(m);
    let fen_after = fen_of(&after);

    let tb = if covers(&pos) { judge.tablebase(&req.fen).await } else { None };
    let (class, best_san, tablebase, learner_win, explain, judged_by);
    match tb {
        Some(tb) => {
            let before = tb.category.score().unwrap_or(0);
            let after_score = tb.moves.iter().find(|x| x.uci == uci_of(m)).and_then(|x| x.category.score()).map(|s| -s);
            let best = tb.moves.first();
            class = match after_score {
                Some(a) if a < before => MoveClass::Blunder,
                _ if best.is_some_and(|b| b.uci == uci_of(m)) => MoveClass::Best,
                _ => MoveClass::Good,
            };
            best_san = best.map(|b| b.san.clone());
            tablebase = after_score;
            learner_win = None;
            explain = if class == MoveClass::Blunder {
                Some(MoveContext {
                    fen_before: req.fen.clone(),
                    last_move_before: None,
                    played: uci_of(m),
                    best_line: judge.tablebase_line(&req.fen).await.into_iter().take(6).collect(),
                    reply_line: if after.is_game_over() {
                        vec![]
                    } else {
                        judge.tablebase_line(&fen_after).await.into_iter().take(6).collect()
                    },
                    win_before: score_win(before),
                    win_after: score_win(after_score.unwrap_or(before)),
                    class,
                })
            } else {
                None
            };
            judged_by = "tablebase";
        }
        None => {
            let ctx = judge.engine_verdict(&req.fen, &uci_of(m)).await?;
            class = ctx.class;
            best_san = ctx.best_line.first().cloned();
            tablebase = None;
            learner_win = Some(ctx.win_after);
            explain = matches!(class, MoveClass::Mistake | MoveClass::Blunder).then(|| ctx.clone());
            judged_by = "engine";
        }
    }

    let mut history = req.history.clone();
    history.push(req.fen.clone());
    let mut situation = Situation {
        moves: req.moves_before + 1,
        learner_mated_opponent: after.is_checkmate(),
        promoted: m.is_promotion(),
        drawn: drawn(&after, &history),
        tablebase,
        learner_win,
        blunder: class == MoveClass::Blunder && judged_by == "engine",
        ..Default::default()
    };
    let mut reply = None;
    if !after.is_game_over() && !situation.drawn {
        let answer =
            if covers(&after) { judge.tablebase(&fen_after).await.and_then(|t| t.moves.first().map(|b| b.uci.clone())) } else { None };
        let answer = match answer {
            Some(a) => Some(a),
            None => judge.engine_best(&fen_after).await?,
        };
        if let Some(uci) = answer {
            let r = parse_uci(&after, &uci)?;
            let reply_san = san_of(&after, r);
            let mut next = after.clone();
            next.play_unchecked(r);
            history.push(fen_after.clone());
            situation.learner_mated = next.is_checkmate() && next.turn() == learner;
            situation.drawn = drawn(&next, &history);
            reply = Some(PracticeReply { uci: uci_of(r), san: reply_san, fen: fen_of(&next) });
        }
    }
    if let goals::Goal::Plan { check, .. } = goal {
        let now = match &reply {
            Some(r) => parse_fen(&r.fen)?,
            None => after.clone(),
        };
        let start = req.start_fen.as_deref().map(parse_fen).transpose()?.unwrap_or_else(|| pos.clone());
        situation.plan_met = check.met(&now, learner, &start);
    }
    let status = goals::status(goal, &situation);
    Ok(Judged {
        step: PracticeStep {
            class,
            best_san,
            san,
            fen_after,
            reply,
            moves: situation.moves,
            status,
            judged_by: judged_by.into(),
            script: None,
        },
        explain,
    })
}

/// The best move in a position, for a hint: the tablebase's, else the engine's.
pub async fn best_move<J: Judge>(judge: &J, fen: &str) -> Result<Option<(String, String)>> {
    let pos = parse_fen(fen)?;
    let uci = match if covers(&pos) { judge.tablebase(fen).await } else { None } {
        Some(tb) => tb.moves.first().map(|m| m.uci.clone()),
        None => judge.engine_best(fen).await?,
    };
    Ok(uci.and_then(|u| parse_uci(&pos, &u).ok().map(|m| (uci_of(m), san_of(&pos, m)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::tablebase::{Category, TbMove};

    /// A judge for KQ v K: every queen or king move keeps the win except
    /// stalemating ones, which the fake tablebase calls draws.
    struct Fake;

    fn verdicts(fen: &str) -> TbPosition {
        let pos = parse_fen(fen).unwrap();
        let moves = pos
            .legal_moves()
            .iter()
            .map(|m| {
                let mut after = pos.clone();
                after.play_unchecked(*m);
                let category = if after.is_stalemate() || after.is_insufficient_material() {
                    Category::Draw
                } else if pos.board().occupied().count() == 3 && pos.turn() == Color::White {
                    Category::Loss
                } else {
                    Category::Win
                };
                TbMove {
                    uci: uci_of(*m),
                    san: san_of(&pos, *m),
                    category,
                    dtz: None,
                    dtm: None,
                    checkmate: after.is_checkmate(),
                    stalemate: after.is_stalemate(),
                    zeroing: false,
                }
            })
            .collect::<Vec<_>>();
        let mut moves = moves;
        // Best first: for White a winning (loss-for-Black) move; mates first.
        moves.sort_by_key(|m| (!m.checkmate, m.category != Category::Loss));
        let category = if pos.turn() == Color::White { Category::Win } else { Category::Loss };
        TbPosition { category, dtz: None, dtm: None, checkmate: false, stalemate: false, insufficient_material: false, moves }
    }

    impl Judge for Fake {
        fn tablebase(&self, fen: &str) -> impl Future<Output = Option<TbPosition>> + Send {
            let v = verdicts(fen);
            async move { Some(v) }
        }
        fn tablebase_line(&self, fen: &str) -> impl Future<Output = Vec<String>> + Send {
            let first = verdicts(fen).moves.first().map(|m| m.san.clone()).into_iter().collect();
            async move { first }
        }
        async fn engine_verdict(&self, _: &str, _: &str) -> Result<MoveContext> {
            Err(Error::other("no engine in this test"))
        }
        async fn engine_best(&self, _: &str) -> Result<Option<String>> {
            Ok(None)
        }
    }

    fn req(fen: &str, played: &str) -> PracticeRequest {
        PracticeRequest { fen: fen.into(), played: played.into(), goal: "mate".into(), moves_before: 3, history: vec![], start_fen: None }
    }

    #[tokio::test]
    async fn the_mating_move_succeeds() {
        // White Kb6 and Qd7 against Ka8: Qa7 is mate (the king guards the queen).
        let judged = step(&Fake, &req("k7/3Q4/1K6/8/8/8/8/8 w - - 0 1", "d7a7")).await.unwrap();
        assert_eq!(judged.step.status, GoalStatus::Success { message: "Checkmate!".into() });
        assert!(judged.step.reply.is_none());
        assert_eq!(judged.step.moves, 4);
        assert_eq!(judged.step.judged_by, "tablebase");
    }

    #[tokio::test]
    async fn stalemate_lets_the_win_slip_and_is_explained() {
        // Qc7 stalemates the king on a8.
        let judged = step(&Fake, &req("k7/3Q4/1K6/8/8/8/8/8 w - - 0 1", "d7c7")).await.unwrap();
        assert_eq!(judged.step.class, MoveClass::Blunder);
        assert!(matches!(judged.step.status, GoalStatus::Failure { .. }));
        let explain = judged.explain.unwrap();
        assert_eq!((explain.win_before, explain.win_after), (100.0, 50.0));
        assert_eq!(explain.best_line.first().map(String::as_str), Some("Qa7#"));
    }

    #[tokio::test]
    async fn a_quiet_good_move_gets_the_defenders_answer() {
        let judged = step(&Fake, &req("8/8/8/4k3/8/8/8/3QK3 w - - 0 1", "e1e2")).await.unwrap();
        assert_eq!(judged.step.status, GoalStatus::Ongoing);
        let reply = judged.step.reply.unwrap();
        assert!(parse_fen(&reply.fen).unwrap().turn() == Color::White);
    }
}
