//! Tactics lessons from the puzzle database (Lichess puzzles, CC0): a
//! pattern is demonstrated by the coach once, then practised on puzzles near
//! the learner's rating. Accuracy per theme comes from the puzzle history.
//! The patterns themselves are listed in [`super::patterns`].

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use shakmaty::Position;
use specta::Type;

use super::patterns;
use crate::coach::facts::{color_name, line_facts};
use crate::coach::script::{CoachScript, SayRole, ScriptBuilder};
use crate::error::Result;
use crate::game::position::{parse_fen, parse_uci, san_of};
use crate::training::puzzles::Puzzle;

pub fn theme_title(id: &str) -> String {
    patterns::title(id)
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ThemeStat {
    pub theme: String,
    pub attempts: u32,
    pub solved: u32,
}

/// Puzzles tried and solved per puzzle pattern of the catalogue.
pub fn theme_stats(conn: &Connection) -> Result<Vec<ThemeStat>> {
    let mut stmt = conn.prepare("SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM puzzle_attempts WHERE (' ' || themes || ' ') LIKE ?1")?;
    let mut out = Vec::new();
    for id in patterns::puzzle_patterns().map(|p| p.id.as_str()) {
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
/// winning idea, move by move. With the pattern's first signal, the coach
/// says what to look for before the key move.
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
    b.say(SayRole::Intro, format!("Here is an example of {}. Watch the move before it.", in_sentence(&theme_title(theme))));
    b.play_san(&san_of(&start, first));
    // Signals are written from White's side: told from Black's when Black solves.
    let signal = patterns::pattern(theme).and_then(|p| p.signals.first()).map(|s| match solver {
        shakmaty::Color::White => s.clone(),
        shakmaty::Color::Black => patterns::mirror_squares(s),
    });
    match signal {
        Some(signal) => {
            b.say(SayRole::Idea, format!("What to look for: {}. {} to play finds the idea.", lower_first(&signal), color_name(solver)))
        }
        None => b.say(SayRole::Idea, format!("Now {} to play finds the idea.", color_name(solver))),
    };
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

/// A pattern's name inside a sentence: "forks", "a dovetail mate",
/// "Anastasia's mate", "the Greek gift".
fn in_sentence(title: &str) -> String {
    if let Some(rest) = title.strip_prefix("The ") {
        return format!("the {rest}");
    }
    let first = title.split_whitespace().next().unwrap_or_default();
    if first.ends_with("'s") {
        return title.to_string();
    }
    let proper = matches!(first, "Opera" | "Arabian" | "Vuković" | "Balestra");
    let text = if proper { title.to_string() } else { lower_first(title) };
    if title.ends_with(" mate") {
        let article = if text.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
        return format!("{article} {text}");
    }
    text
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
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
    fn the_hint_is_told_from_the_solvers_side() {
        // Black's Greek gift: ...Bxh2+ against a king on g1.
        let puzzle = Puzzle {
            id: "g1".into(),
            fen: "rnbqk2r/ppp2ppp/3b1n2/3p4/3Pp3/4P3/PPPNBPPP/R1BQ1RK1 w kq - 0 8".into(),
            moves: ["c2c4", "d6h2", "g1h2", "f6g4", "h2g1", "d8h4"].iter().map(|s| s.to_string()).collect(),
            rating: 1500,
            deviation: 80,
            popularity: 90,
            plays: 1000,
            themes: vec!["greekGift".into()],
            game_url: None,
            opening: None,
        };
        let script = demo_script(&puzzle, "greekGift", "stockfish").unwrap();
        let said: Vec<&str> = script.says().map(|(_, _, t)| t).collect();
        assert!(said.contains(&"What to look for: bishop aimed at h2, king castled on g1. Black to play finds the idea."), "{said:?}");
    }

    #[test]
    fn pattern_names_read_well_in_a_sentence() {
        assert_eq!(in_sentence("Forks"), "forks");
        assert_eq!(in_sentence("Dovetail mate"), "a dovetail mate");
        assert_eq!(in_sentence("Opera mate"), "an Opera mate");
        assert_eq!(in_sentence("Epaulette mate"), "an epaulette mate");
        assert_eq!(in_sentence("Anastasia's mate"), "Anastasia's mate");
        assert_eq!(in_sentence("The Greek gift"), "the Greek gift");
        assert_eq!(in_sentence("Mate in two"), "mate in two");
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
