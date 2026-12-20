//! Structure spotting: a moment from a master game with a classic pawn
//! structure. The learner names the structure, then picks the plan for the
//! side to move; the coach then shows both sides' plans on the board and
//! how the game went on.

use rand::seq::{IndexedRandom, SliceRandom};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};
use specta::Type;

use super::patterns;
use crate::coach::facts::{color_name, phase};
use crate::coach::script::{CoachScript, SayRole, ScriptBuilder};
use crate::coach::structures::{classify, plan_shapes};
use crate::error::Result;
use crate::game::position::{fen_of, parse_fen, parse_uci, san_of, Side, START_FEN};

/// Moments come from this stretch of the game (plies).
const FIRST_PLY: usize = 18;
const LAST_PLY: usize = 80;
/// The structure must have stood this many plies around the moment.
const STEADY: usize = 4;
/// Games looked at per question: many more for one structure, since the
/// rarest (the Hedgehog) is in under 1% of master games. Games are read
/// until a moment is found, so common structures stay quick.
const GAMES_PER_PICK: u32 = 160;
const GAMES_PER_FOCUSED_PICK: u32 = 1200;
const CONTINUATION: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StructureChoice {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StructureQuestion {
    /// "game:ply", to avoid asking twice.
    pub id: String,
    pub fen: String,
    pub last_move: Option<String>,
    /// The game, in words.
    pub game: String,
    /// The right answer.
    pub structure: String,
    pub owner: Side,
    pub to_move: Side,
    /// Four structures to choose from, the right one among them.
    pub choices: Vec<StructureChoice>,
    /// Three plans for the side to move.
    pub plans: Vec<String>,
    /// The index of the right plan.
    pub plan_answer: u32,
    /// How the game went on, in SAN.
    pub continuation: Vec<String>,
}

fn side(c: Color) -> Side {
    if c == Color::White {
        Side::White
    } else {
        Side::Black
    }
}

/// A moment of a game with a steady structure.
pub type Moment = (usize, Chess, Option<String>, &'static str, Color, Vec<String>);

/// The steady structure moments of a game: (ply, position after that many
/// plies, the move that led there, structure, owner, the next moves in SAN).
pub fn moments(start: &str, moves: &[String]) -> Vec<Moment> {
    let Ok(mut pos) = parse_fen(if start.is_empty() { START_FEN } else { start }) else { return vec![] };
    let mut positions: Vec<(Chess, Option<String>)> = vec![(pos.clone(), None)];
    for uci in moves.iter().take(LAST_PLY + STEADY + 1) {
        let Ok(m) = parse_uci(&pos, uci) else { break };
        pos.play_unchecked(m);
        positions.push((pos.clone(), Some(uci.clone())));
    }
    let names: Vec<Option<(&'static str, Color)>> =
        positions.iter().map(|(p, _)| if phase(p) == "endgame" { None } else { classify(p) }).collect();
    let mut out = Vec::new();
    for ply in FIRST_PLY..positions.len().min(LAST_PLY) {
        let Some((id, owner)) = names[ply] else { continue };
        let lo = ply.saturating_sub(STEADY / 2);
        let hi = (ply + STEADY / 2).min(names.len() - 1);
        if (lo..=hi).all(|k| names[k] == Some((id, owner))) && !positions[ply].0.is_check() {
            let mut p = positions[ply].0.clone();
            let mut next = Vec::new();
            for uci in moves.iter().skip(ply).take(CONTINUATION) {
                let Ok(m) = parse_uci(&p, uci) else { break };
                next.push(san_of(&p, m));
                p.play_unchecked(m);
            }
            out.push((ply, positions[ply].0.clone(), positions[ply].1.clone(), id, owner, next));
        }
    }
    out
}

/// The plan of `role` ("owner" or "opponent") for a structure.
fn plan(id: &str, owner: bool) -> Option<String> {
    patterns::structure(id).map(|s| if owner { s.plans.owner.clone() } else { s.plans.opponent.clone() })
}

/// A question about a random master-game moment, about `focus` if given.
pub fn question(conn: &Connection, focus: Option<&str>, exclude: &[String]) -> Result<Option<StructureQuestion>> {
    let limit = if focus.is_some() { GAMES_PER_FOCUSED_PICK } else { GAMES_PER_PICK };
    let mut stmt = conn.prepare(&format!(
        "SELECT id, COALESCE(start_fen, ''), moves, COALESCE(white, '?'), COALESCE(black, '?'), year
         FROM games WHERE collection = 'masters' ORDER BY random() LIMIT {limit}"
    ))?;
    let games = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut rng = rand::rng();
    for (game_id, start, moves, white, black, year) in games {
        let moves: Vec<String> = moves.split_whitespace().map(String::from).collect();
        let found: Vec<_> = moments(&start, &moves)
            .into_iter()
            .filter(|m| focus.is_none_or(|f| f == m.3) && !exclude.contains(&format!("{game_id}:{}", m.0)))
            .collect();
        let Some((ply, pos, last_move, id, owner, continuation)) = found.choose(&mut rng).cloned() else { continue };
        let to_move = pos.turn();
        let is_owner = to_move == owner;
        let Some(right_plan) = plan(id, is_owner) else { continue };
        // Three other structures to choose from, and two other plans for the
        // same role.
        let mut others: Vec<&str> = crate::coach::structures::IDS.iter().copied().filter(|s| *s != id).collect();
        others.shuffle(&mut rng);
        let mut choices: Vec<StructureChoice> = std::iter::once(id)
            .chain(others.iter().copied().take(3))
            .map(|s| StructureChoice { id: s.into(), title: patterns::title(s) })
            .collect();
        choices.shuffle(&mut rng);
        let mut plans: Vec<String> = others.iter().skip(3).filter_map(|s| plan(s, is_owner)).filter(|p| *p != right_plan).take(2).collect();
        plans.push(right_plan.clone());
        plans.shuffle(&mut rng);
        let plan_answer = plans.iter().position(|p| *p == right_plan).unwrap_or(0) as u32;
        let short = |n: &str| n.split(',').next().unwrap_or(n).trim().to_string();
        return Ok(Some(StructureQuestion {
            id: format!("{game_id}:{ply}"),
            fen: fen_of(&pos),
            last_move,
            game: match year {
                Some(y) => format!("{} – {}, {y}", short(&white), short(&black)),
                None => format!("{} – {}", short(&white), short(&black)),
            },
            structure: id.to_string(),
            owner: side(owner),
            to_move: side(to_move),
            choices,
            plans,
            plan_answer,
            continuation,
        }));
    }
    Ok(None)
}

/// The coach explains the structure of a question: what it is, both sides'
/// plans with their shapes, and how the game went on.
pub fn explain(q: &StructureQuestion, coach_id: &str) -> Result<CoachScript> {
    let pos = parse_fen(&q.fen)?;
    let owner = if q.owner == Side::White { Color::White } else { Color::Black };
    let def = patterns::structure(&q.structure);
    let pattern = patterns::pattern(&q.structure);
    let title = patterns::title(&q.structure);
    let (mine, theirs) = plan_shapes(&pos, &q.structure, owner);
    let mut b = ScriptBuilder::new(&q.fen, q.last_move.clone())?;
    // The description names the usual owner's squares (the Maroczy's c4 and
    // e4): mirrored, and said so, when the colours are reversed.
    let what = match (pattern, def) {
        (Some(p), Some(d)) if d.canonical != q.owner => {
            format!("{} Here with the colours reversed.", patterns::mirror_squares(&p.description))
        }
        (Some(p), _) => p.description.clone(),
        _ => String::new(),
    };
    b.say(SayRole::Intro, format!("{} {what}", naming(&q.structure, &title)));
    if let Some(def) = def {
        b.shapes(mine);
        b.say(SayRole::Idea, format!("{}, {}: {}", color_name(owner), def.owner, lower_first(&def.plans.owner)));
        b.shapes(theirs);
        b.say(SayRole::Idea, format!("{}: {}", color_name(!owner), lower_first(&def.plans.opponent)));
        b.clear_shapes();
    }
    if !q.continuation.is_empty() {
        b.say(SayRole::Moment, format!("Here is how the game went on: {}.", q.game));
        b.play_line(&q.continuation, CONTINUATION);
        b.back_to_start();
    }
    Ok(b.finish(format!("structure-{}", q.id), coach_id, title, q.fen.clone(), q.last_move.clone()))
}

/// The opening words: "This is the Carlsbad structure.", "These are hanging
/// pawns.", "This is the isolated queen's pawn."
fn naming(id: &str, title: &str) -> String {
    match id {
        "hangingPawns" => "These are hanging pawns.".into(),
        "iqp" | "scheveningen" => format!("This is the {}.", lower_first(title)),
        _ => format!("This is the {title}."),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::study::flash::add_master_game;

    // Queen's Gambit Exchange, Carlsbad structure, and on a few moves.
    const CARLSBAD: &str = "d2d4 d7d5 c2c4 e7e6 b1c3 g8f6 c4d5 e6d5 c1g5 f8e7 e2e3 c7c6 f1d3 b8d7 d1c2 e8g8 g1f3 f8e8 e1g1 d7f8 a1b1 a7a5 a2a3 f8e6 g5h4 g7g6 b2b4 a5b4 a3b4 e6g7 b4b5 c8f5 b5c6 b7c6";

    #[test]
    fn a_carlsbad_question_and_its_explanation() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        add_master_game(&conn, "Botvinnik, Mikhail", "Keres, Paul", 1952, CARLSBAD);
        let q = question(&conn, None, &[]).unwrap().expect("a Carlsbad moment");
        assert_eq!(q.structure, "carlsbad");
        assert_eq!(q.owner, Side::White);
        assert_eq!(q.game, "Botvinnik – Keres, 1952");
        assert_eq!(q.choices.len(), 4);
        assert!(q.choices.iter().any(|c| c.id == "carlsbad"));
        assert_eq!(q.plans.len(), 3);
        let def = patterns::structure("carlsbad").unwrap();
        let right = if q.to_move == Side::White { &def.plans.owner } else { &def.plans.opponent };
        assert_eq!(&q.plans[q.plan_answer as usize], right);
        assert!(!q.continuation.is_empty());

        let script = explain(&q, "stockfish").unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(said[0].starts_with("This is the Carlsbad structure."), "{said:?}");
        assert!(said.iter().any(|t| t.contains("minority attack")), "{said:?}");
        assert!(said.last().unwrap().starts_with("Here is how the game went on"));

        // Another structure isn't in this game, and asked moments aren't asked again.
        assert!(question(&conn, Some("iqp"), &[]).unwrap().is_none());
        let game = q.id.split(':').next().unwrap();
        let all: Vec<String> = (0..40).map(|ply| format!("{game}:{ply}")).collect();
        assert!(question(&conn, None, &all).unwrap().is_none());
    }

    #[test]
    fn a_reversed_structure_is_described_from_its_owners_side() {
        let q = StructureQuestion {
            id: "1:30".into(),
            fen: crate::game::position::START_FEN.into(),
            last_move: None,
            game: "A – B, 2024".into(),
            structure: "maroczy".into(),
            owner: Side::Black,
            to_move: Side::White,
            choices: vec![],
            plans: vec![],
            plan_answer: 0,
            continuation: vec![],
        };
        let script = explain(&q, "stockfish").unwrap();
        let intro = script.says().next().unwrap().2;
        assert_eq!(
            intro,
            "This is the Maroczy bind. Pawns on c5 and e5 clamp the d4 square against a Sicilian set-up. Here with the colours reversed."
        );
        // The usual owner gets the description as written.
        let usual = StructureQuestion { owner: Side::White, ..q };
        let intro = explain(&usual, "stockfish").unwrap().says().next().unwrap().2.to_string();
        assert!(intro.contains("Pawns on c4 and e4") && !intro.contains("reversed"), "{intro}");
    }
}
