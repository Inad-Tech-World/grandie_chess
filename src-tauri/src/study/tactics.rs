//! Tactics lessons from the puzzle database (Lichess puzzles, CC0): a theme
//! is demonstrated by the coach once, then practised on puzzles near the
//! learner's rating. Accuracy per theme comes from the puzzle history.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use shakmaty::Position;
use specta::Type;

use crate::coach::facts::{color_name, line_facts};
use crate::coach::script::{CoachScript, SayRole, ScriptBuilder};
use crate::error::Result;
use crate::game::position::{parse_fen, parse_uci, san_of};
use crate::training::puzzles::Puzzle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Track {
    Middlegame,
    Endgame,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TacticTheme {
    /// The Lichess puzzle theme.
    pub id: String,
    pub title: String,
    pub description: String,
    pub track: Track,
}

const THEMES: &[(&str, &str, &str, Track)] = &[
    ("fork", "Forks", "One piece attacks two at once; only one can be saved.", Track::Middlegame),
    ("pin", "Pins", "A piece can't move without exposing a more valuable one behind it.", Track::Middlegame),
    ("skewer", "Skewers", "A pin the other way round: the valuable piece in front must move, and the one behind falls.", Track::Middlegame),
    ("discoveredAttack", "Discovered attacks", "Moving one piece unmasks an attack by another.", Track::Middlegame),
    ("doubleCheck", "Double checks", "Two pieces give check at once: only the king can move.", Track::Middlegame),
    ("deflection", "Deflection", "Lure a defender away from what it protects.", Track::Middlegame),
    ("attraction", "Attraction", "Force a piece, often the king, onto a fatal square.", Track::Middlegame),
    ("clearance", "Clearance", "Clear a square or a line for another piece.", Track::Middlegame),
    ("interference", "Interference", "Put a piece between an enemy piece and what it defends.", Track::Middlegame),
    ("intermezzo", "In-between moves", "Before the expected move, a stronger one in between.", Track::Middlegame),
    ("xRayAttack", "X-ray attacks", "A piece attacks or defends through another.", Track::Middlegame),
    ("sacrifice", "Sacrifices", "Give material to gain more, or to mate.", Track::Middlegame),
    ("trappedPiece", "Trapped pieces", "A piece with no safe squares left.", Track::Middlegame),
    ("hangingPiece", "Hanging pieces", "Spot the undefended piece and take it.", Track::Middlegame),
    ("capturingDefender", "Removing the defender", "Take the piece that holds the position together.", Track::Middlegame),
    ("attackingF2F7", "Attacking f2 and f7", "The weakest squares at the start of the game.", Track::Middlegame),
    ("kingsideAttack", "Kingside attacks", "Break through to the castled king.", Track::Middlegame),
    ("exposedKing", "Exposed king", "Hunt a king that has lost its shelter.", Track::Middlegame),
    ("quietMove", "Quiet moves", "No check, no capture, but decisive.", Track::Middlegame),
    ("defensiveMove", "Defensive moves", "Find the only move that saves the position.", Track::Middlegame),
    ("backRankMate", "Back-rank mates", "A king hemmed in by its own pawns.", Track::Middlegame),
    ("smotheredMate", "Smothered mates", "A knight mates a king surrounded by its own pieces.", Track::Middlegame),
    ("mateIn2", "Mate in two", "Two moves to checkmate.", Track::Middlegame),
    ("mateIn3", "Mate in three", "Three moves to checkmate.", Track::Middlegame),
    ("pawnEndgame", "Pawn endgames", "Kings and pawns: every tempo counts.", Track::Endgame),
    ("rookEndgame", "Rook endgames", "The most common endgames of all.", Track::Endgame),
    ("bishopEndgame", "Bishop endgames", "Bishops and pawns.", Track::Endgame),
    ("knightEndgame", "Knight endgames", "Knights and pawns.", Track::Endgame),
    ("queenEndgame", "Queen endgames", "Queens and pawns: checks everywhere.", Track::Endgame),
    ("promotion", "Promotion", "Get a pawn through to the last rank.", Track::Endgame),
    ("zugzwang", "Zugzwang", "Every move makes things worse for the side to move.", Track::Endgame),
];

pub fn themes() -> Vec<TacticTheme> {
    THEMES
        .iter()
        .map(|(id, title, description, track)| TacticTheme {
            id: id.to_string(),
            title: title.to_string(),
            description: description.to_string(),
            track: *track,
        })
        .collect()
}

pub fn theme_title(id: &str) -> String {
    THEMES.iter().find(|t| t.0 == id).map(|t| t.1.to_string()).unwrap_or_else(|| id.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThemeStat {
    pub theme: String,
    pub attempts: u32,
    pub solved: u32,
}

/// Puzzles tried and solved per theme of the catalogue.
pub fn theme_stats(conn: &Connection) -> Result<Vec<ThemeStat>> {
    let mut stmt = conn.prepare("SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM puzzle_attempts WHERE (' ' || themes || ' ') LIKE ?1")?;
    let mut out = Vec::new();
    for (id, ..) in THEMES {
        let (attempts, solved): (u32, u32) = stmt.query_row(params![format!("% {id} %")], |r| Ok((r.get(0)?, r.get(1)?)))?;
        out.push(ThemeStat { theme: id.to_string(), attempts, solved });
    }
    Ok(out)
}

/// The Lichess puzzle opening tags of an opening name: the variation's tag
/// first ("Sicilian_Defense_Najdorf_Variation"), then the family's.
pub fn opening_tags(name: &str) -> Vec<String> {
    let tag = |s: &str| s.replace(": ", "_").replace(", ", "_").replace(['\'', '.'], "").replace(' ', "_");
    let mut tags = vec![tag(name)];
    if let Some((family, _)) = name.split_once(':') {
        tags.push(tag(family));
    }
    tags.dedup();
    tags
}

/// The coach shows a puzzle's solution: the opponent's move, then the
/// winning idea, move by move.
pub fn demo_script(puzzle: &Puzzle, theme: &str, coach_id: &str) -> Result<CoachScript> {
    let start = parse_fen(&puzzle.fen)?;
    let first = parse_uci(&start, puzzle.moves.first().map(String::as_str).unwrap_or_default())?;
    let mut pos = start.clone();
    pos.play_unchecked(first);
    let solver = pos.turn();
    let mut sans = Vec::new();
    let mut p = pos.clone();
    for uci in puzzle.moves.iter().skip(1) {
        let m = parse_uci(&p, uci)?;
        sans.push(san_of(&p, m));
        p.play_unchecked(m);
    }
    let facts = line_facts(&pos, &sans);
    let mut b = ScriptBuilder::new(&puzzle.fen, None)?;
    b.say(SayRole::Intro, format!("Here is an example of {}. Watch the move before it.", theme_title(theme).to_lowercase()));
    b.play_san(&san_of(&start, first));
    b.say(SayRole::Idea, format!("Now {} to play finds the idea.", color_name(solver)));
    let mut first_move = true;
    for (k, san) in sans.iter().enumerate() {
        b.play_san(san);
        if k % 2 == 0 && first_move {
            first_move = false;
            let attacks: Vec<String> = facts
                .first_move_attacks
                .iter()
                .filter(|a| a.role != "pawn")
                .take(2)
                .map(|a| format!("the {} on {}", a.role, a.square))
                .collect();
            let text = match attacks.len() {
                2 => format!("{san}! It attacks {} and {} at once.", attacks[0], attacks[1]),
                1 => format!("{san}! It attacks {}.", attacks[0]),
                _ => format!("{san}! The key move."),
            };
            b.say(SayRole::Played, text);
        }
    }
    let end = if facts.mate {
        "And that's checkmate.".to_string()
    } else if facts.material_change >= 1 {
        format!("{} comes out {} ahead.", color_name(solver), if facts.material_change >= 3 { "a piece or more" } else { "material" })
    } else if facts.promotes {
        "And the pawn promotes.".to_string()
    } else {
        "The position is won.".to_string()
    };
    b.say(SayRole::Summary, format!("{end} Now it's your turn."));
    b.back_to_start();
    let fen = crate::game::position::fen_of(&pos);
    Ok(b.finish(
        format!("demo-{}", puzzle.id),
        coach_id,
        format!("Example: {}", theme_title(theme)),
        fen,
        Some(crate::game::position::uci_of(first)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_names_become_puzzle_tags() {
        assert_eq!(opening_tags("Sicilian Defense: Najdorf Variation"), vec!["Sicilian_Defense_Najdorf_Variation", "Sicilian_Defense"]);
        assert_eq!(opening_tags("Caro-Kann Defense"), vec!["Caro-Kann_Defense"]);
        assert_eq!(opening_tags("King's Gambit Accepted"), vec!["Kings_Gambit_Accepted"]);
    }

    #[test]
    fn a_fork_is_demonstrated() {
        // Black's king steps to e8; Nc7+ forks it and the rook on a8.
        let puzzle = Puzzle {
            id: "t1".into(),
            fen: "r4k2/8/8/3N4/8/8/8/4K3 b - - 0 1".into(),
            moves: vec!["f8e8".into(), "d5c7".into(), "e8d7".into(), "c7a8".into()],
            rating: 1500,
            deviation: 80,
            popularity: 90,
            plays: 1000,
            themes: vec!["fork".into()],
            game_url: None,
            opening: None,
        };
        let script = demo_script(&puzzle, "fork", "stockfish").unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(said[0].starts_with("Here is an example of forks"), "{said:?}");
        assert!(said.iter().any(|t| t.starts_with("Nc7+! It attacks") && t.contains("rook on a8")), "{said:?}");
        assert!(said.last().unwrap().starts_with("White comes out a piece or more ahead."), "{said:?}");
        // The board is left after the opponent's move, ready for the learner.
        assert_eq!(script.return_last_move.as_deref(), Some("f8e8"));
    }

    #[test]
    fn stats_count_attempts_per_theme() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        for (themes, solved) in [("fork middlegame", 1), ("fork short", 0), ("pin", 1)] {
            conn.execute(
                "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at) VALUES ('p', ?1, 1500, ?2, 1500, 1500, 0)",
                params![solved, themes],
            )
            .unwrap();
        }
        let stats = theme_stats(&conn).unwrap();
        let fork = stats.iter().find(|s| s.theme == "fork").unwrap();
        assert_eq!((fork.attempts, fork.solved), (2, 1));
        assert_eq!(stats.iter().find(|s| s.theme == "pin").unwrap().attempts, 1);
    }
}
