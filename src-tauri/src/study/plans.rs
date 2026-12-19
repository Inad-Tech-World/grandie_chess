//! "Find the plan": quiet moments from games of positional masters, where
//! the learner guesses the master's move. Any move the engine rates as just
//! as good counts, and the coach explains the master's idea positionally.

use rand::seq::SliceRandom;
use rusqlite::{params_from_iter, Connection};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};
use specta::Type;

use crate::coach::facts::material_for;
use crate::coach::positional;
use crate::coach::script::{CoachScript, CoachStep, SayRole, ScriptBuilder};
use crate::db::players::player_key;
use crate::error::Result;
use crate::game::position::{fen_of, parse_fen, parse_uci, san_of, Side, START_FEN};

/// Positional masters: the PGN Mentor file id and the name.
pub const POSITIONAL_MASTERS: &[(&str, &str)] = &[
    ("Capablanca", "José Raúl Capablanca"),
    ("Rubinstein", "Akiba Rubinstein"),
    ("Nimzowitsch", "Aron Nimzowitsch"),
    ("Botvinnik", "Mikhail Botvinnik"),
    ("Smyslov", "Vasily Smyslov"),
    ("Petrosian", "Tigran Petrosian"),
    ("Karpov", "Anatoly Karpov"),
    ("Andersson", "Ulf Andersson"),
    ("Kramnik", "Vladimir Kramnik"),
    ("Carlsen", "Magnus Carlsen"),
];

/// Quiet moments come from this stretch of the game (full moves).
const FIRST_MOVE: u32 = 12;
const LAST_MOVE: u32 = 40;
/// Games looked at per pick.
const GAMES_PER_PICK: u32 = 40;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanSource {
    /// PGN Mentor id, for downloading more games.
    pub id: String,
    pub name: String,
    /// Their games in the library (the bundled legends included).
    pub games: u32,
}

/// How many games of each positional master the library holds.
pub fn sources(conn: &Connection) -> Result<Vec<PlanSource>> {
    let mut stmt = conn.prepare(
        "SELECT COUNT(DISTINCT p.game_id) FROM game_players p JOIN games g ON g.id = p.game_id
         WHERE g.collection = 'masters' AND p.player_key = ?1",
    )?;
    POSITIONAL_MASTERS
        .iter()
        .map(|(id, name)| {
            Ok(PlanSource { id: id.to_string(), name: name.to_string(), games: stmt.query_row([player_key(name)], |r| r.get(0))? })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanMoment {
    /// "game:ply", to avoid serving the same moment twice.
    pub id: String,
    pub game_id: i32,
    pub ply: u32,
    pub fen: String,
    pub last_move: Option<String>,
    /// The master's move (UCI).
    pub master_move: String,
    pub master_name: String,
    /// The master's side: the learner plays it.
    pub side: Side,
    /// "Karpov – Kasparov, 1985".
    pub game: String,
}

/// The moments in a game where `master` made a quiet move: no capture,
/// check or promotion, not a recapture, with material about level.
pub fn quiet_moments(start_fen: &str, moves: &[String], master: Color) -> Vec<(u32, String, Option<String>, String)> {
    let Ok(mut pos) = parse_fen(start_fen) else { return vec![] };
    let mut out = Vec::new();
    let mut last: Option<(String, bool)> = None;
    for (ply, uci) in moves.iter().enumerate() {
        let Ok(m) = parse_uci(&pos, uci) else { break };
        let fullmove = pos.fullmoves().get();
        if pos.turn() == master && (FIRST_MOVE..=LAST_MOVE).contains(&fullmove) && !pos.is_check() {
            let mut after = pos.clone();
            after.play_unchecked(m);
            let quiet = !m.is_capture() && !m.is_promotion() && !after.is_check();
            let recapture = last.as_ref().is_some_and(|(_, capture)| *capture);
            if quiet && !recapture && material_for(&pos, master).abs() <= 2 {
                out.push((ply as u32, fen_of(&pos), last.as_ref().map(|(u, _)| u.clone()), uci.clone()));
            }
        }
        last = Some((uci.clone(), m.is_capture()));
        pos.play_unchecked(m);
    }
    out
}

fn short_name(name: &str) -> String {
    name.split_whitespace().last().unwrap_or(name).to_string()
}

/// A random quiet moment from a positional master's game, avoiding `exclude`.
pub fn pick(conn: &Connection, exclude: &[String]) -> Result<Option<PlanMoment>> {
    let keys: Vec<(String, String)> = POSITIONAL_MASTERS.iter().map(|(_, n)| (player_key(n), short_name(n))).collect();
    let marks = vec!["?"; keys.len()].join(",");
    let sql = format!(
        "SELECT g.id, COALESCE(g.start_fen, ''), g.moves, COALESCE(g.white, '?'), COALESCE(g.black, '?'), g.year, p.color, p.player_key
         FROM game_players p JOIN games g ON g.id = p.game_id
         WHERE g.collection = 'masters' AND p.player_key IN ({marks})
         ORDER BY random() LIMIT {GAMES_PER_PICK}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(params_from_iter(keys.iter().map(|(k, _)| k)), |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut rng = rand::rng();
    for (game_id, start, moves, white, black, year, color, key) in rows {
        let master = if color == "white" { Color::White } else { Color::Black };
        let moves: Vec<String> = moves.split_whitespace().map(String::from).collect();
        let start = if start.is_empty() { START_FEN.to_string() } else { start };
        let mut moments: Vec<_> =
            quiet_moments(&start, &moves, master).into_iter().filter(|(ply, ..)| !exclude.contains(&format!("{game_id}:{ply}"))).collect();
        moments.shuffle(&mut rng);
        if let Some((ply, fen, last_move, uci)) = moments.into_iter().next() {
            let name = keys.iter().find(|(k, _)| *k == key).map(|(_, n)| n.clone()).unwrap_or_default();
            let names = |n: &str| n.split(',').next().unwrap_or(n).trim().to_string();
            return Ok(Some(PlanMoment {
                id: format!("{game_id}:{ply}"),
                game_id,
                ply,
                fen,
                last_move,
                master_move: uci,
                master_name: name,
                side: if master == Color::White { Side::White } else { Side::Black },
                game: match year {
                    Some(y) => format!("{} – {}, {y}", names(&white), names(&black)),
                    None => format!("{} – {}", names(&white), names(&black)),
                },
            }));
        }
    }
    Ok(None)
}

/// The positional explanation of the master's move: what it changes, with
/// shapes, or else how much more active the moved piece is. Ends where it
/// began. `None` when the move changes nothing the coach can name (the
/// engine's verdict then speaks for itself).
pub fn explanation(fen: &str, master_uci: &str, master: &str, coach_id: &str) -> Result<Option<CoachScript>> {
    let pos: Chess = parse_fen(fen)?;
    let m = parse_uci(&pos, master_uci)?;
    let changes = positional::diff(&pos, m);
    let san = san_of(&pos, m);
    let mut b = ScriptBuilder::new(fen, None)?;
    let Some(main) = changes.first() else {
        // A quiet improving move: say how many more good squares the piece has.
        let (Some(from), role) = (m.from(), m.role()) else { return Ok(None) };
        let mut after = pos.clone();
        after.play_unchecked(m);
        let (before, now) = (positional::mobility(&pos, from), positional::mobility(&after, m.to()));
        if now <= before {
            return Ok(None);
        }
        b.play_san(&san);
        b.shapes(crate::coach::script::CoachShape::arrow(master_uci, "green").into_iter().collect());
        b.say(
            SayRole::Idea,
            format!(
                "Why {san}? A quiet improvement: the {} goes from {from}, with {before} good square{}, to {}, with {now}.",
                crate::coach::facts::role_name(role),
                if before == 1 { "" } else { "s" },
                m.to()
            ),
        );
        b.clear_shapes();
        b.back_to_start();
        return Ok(Some(b.finish(format!("plan-{master_uci}"), coach_id, format!("{master}'s idea: {san}"), fen.to_string(), None)));
    };
    b.play_san(&san);
    b.shapes(main.shapes());
    b.say(SayRole::Idea, format!("Why {san}? {}", main.sentence(master)));
    if let Some(second) = changes.get(1).filter(|c| c.weight() >= 2) {
        b.shapes(second.shapes());
        b.say(SayRole::Idea, second.sentence(master));
    }
    b.clear_shapes();
    b.back_to_start();
    Ok(Some(b.finish(format!("plan-{master_uci}"), coach_id, format!("{master}'s idea: {san}"), fen.to_string(), None)))
}

/// Append `extra`'s steps to `script` (both start and end on the same
/// position), keeping the spoken lines' ids apart.
pub fn append(mut script: CoachScript, extra: CoachScript) -> CoachScript {
    for step in extra.steps {
        script.steps.push(match step {
            CoachStep::Say { id, role, text } => CoachStep::Say { id: format!("p{id}"), role, text },
            other => other,
        });
    }
    script
}

/// The positional facts behind an explanation, for the narration.
pub fn facts(fen: &str, master_uci: &str) -> serde_json::Value {
    let Ok(pos) = parse_fen(fen) else { return serde_json::Value::Null };
    let Ok(m) = parse_uci(&pos, master_uci) else { return serde_json::Value::Null };
    serde_json::to_value(positional::diff(&pos, m)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::study::catalog::uci_moves;

    #[test]
    fn quiet_moments_skip_captures_checks_and_recaptures() {
        // A Sveshnikov: 9.Bxf6 gxf6 10.Nd5 is a capture, a recapture and then a quiet move.
        let moves =
            uci_moves("e4 c5 Nf3 Nc6 d4 cxd4 Nxd4 Nf6 Nc3 e5 Ndb5 d6 Bg5 a6 Na3 b5 Bxf6 gxf6 Nd5 f5 Bd3 Be6 O-O Bxd5 exd5 Ne7 c3 Bg7")
                .unwrap();
        let white = quiet_moments(START_FEN, &moves, Color::White);
        let sans: Vec<String> = white
            .iter()
            .map(|(_, fen, _, uci)| {
                let p = parse_fen(fen).unwrap();
                san_of(&p, parse_uci(&p, uci).unwrap())
            })
            .collect();
        // From move 12 on: 12.O-O and 14.c3 (13.exd5 is a capture).
        assert_eq!(sans, vec!["O-O", "c3"]);
        assert!(quiet_moments(START_FEN, &moves, Color::Black).iter().all(|(ply, ..)| ply % 2 == 1));
    }

    #[test]
    fn moments_come_from_positional_masters_only() {
        let pool = crate::db::open_memory().unwrap();
        crate::masters::ensure_legends(&pool).unwrap();
        let conn = pool.get().unwrap();
        let sources = sources(&conn).unwrap();
        let in_legends: Vec<&str> = sources.iter().filter(|s| s.games > 0).map(|s| s.id.as_str()).collect();
        assert!(in_legends.contains(&"Capablanca") && in_legends.contains(&"Karpov"), "{in_legends:?}");
        let mut seen = Vec::new();
        for _ in 0..5 {
            let m = pick(&conn, &seen).unwrap().expect("the legends have positional games");
            assert!(POSITIONAL_MASTERS.iter().any(|(_, n)| short_name(n) == m.master_name), "{}", m.master_name);
            let pos = parse_fen(&m.fen).unwrap();
            assert_eq!(pos.turn() == Color::White, m.side == Side::White);
            assert!(parse_uci(&pos, &m.master_move).is_ok());
            assert!(!seen.contains(&m.id));
            seen.push(m.id);
        }
    }

    #[test]
    fn the_masters_idea_is_explained_positionally() {
        let fen = "r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9";
        let script = explanation(fen, "c3d5", "Karpov", "stockfish").unwrap().unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(said[0].starts_with("Why Nd5? Karpov's knight takes the outpost on d5"), "{said:?}");
        assert_eq!(script.return_fen, fen);
        let merged = append(script.clone(), script);
        let ids: Vec<&str> = merged.says().map(|(id, _, _)| id).collect();
        let unique: std::collections::HashSet<&&str> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        // A developing move with no structural change: the piece's activity.
        let quiet = "r3k1nr/2pq2pp/1pn1p3/3pP1N1/8/1NPQR3/P4PPP/R5K1 b kq - 1 16";
        let script = explanation(quiet, "g8e7", "Carlsen", "stockfish").unwrap().unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(
            said[0].starts_with("Why Nge7? A quiet improvement: the knight goes from g8, with 2 good squares, to e7, with 4."),
            "{said:?}"
        );
    }
}
