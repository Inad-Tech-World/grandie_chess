//! Missed-pattern review: every rated puzzle the user misses becomes a card,
//! scheduled with spaced repetition (FSRS), so the pattern comes back until
//! it is solved at a glance. The grade comes from the outcome and the time.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::puzzles::Puzzle;
use super::srs::{review, CardState, Grade};
use crate::error::Result;

/// Solved faster than this: easy.
const EASY_MS: u32 = 10_000;
/// Solved slower than this: hard.
const HARD_MS: u32 = 30_000;

/// The grade of a retry: a miss is "again", then by the time taken.
pub fn grade_for(solved: bool, ms: u32) -> Grade {
    match (solved, ms) {
        (false, _) => Grade::Again,
        (true, t) if t < EASY_MS => Grade::Easy,
        (true, t) if t <= HARD_MS => Grade::Good,
        _ => Grade::Hard,
    }
}

/// Make (or bring forward) the card of a missed puzzle.
pub fn add_miss(conn: &Connection, p: &Puzzle, now: i64) -> Result<()> {
    let card = CardState::new(now);
    conn.execute(
        "INSERT INTO pattern_cards (puzzle_id, themes, due, created_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (puzzle_id) DO UPDATE SET due = MIN(due, excluded.due)",
        params![p.id, p.themes.join(" "), card.due, now],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStats {
    pub total: u32,
    pub due: u32,
}

pub fn stats(conn: &Connection, now: i64) -> Result<ReviewStats> {
    let (total, due): (i64, i64) =
        conn.query_row("SELECT COUNT(*), COALESCE(SUM(due <= ?1), 0) FROM pattern_cards", [now], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(ReviewStats { total: total as u32, due: due as u32 })
}

/// The ids of the puzzles due now, most overdue first.
pub fn due(conn: &Connection, now: i64, limit: u32) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT puzzle_id FROM pattern_cards WHERE due <= ?1 ORDER BY due LIMIT ?2")?;
    let ids = stmt.query_map(params![now, limit], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

/// Record a retry and schedule the card's next review.
pub fn grade(conn: &Connection, puzzle_id: &str, solved: bool, ms: u32, now: i64) -> Result<Option<CardState>> {
    let card: Option<CardState> = conn
        .query_row(
            "SELECT due, stability, difficulty, elapsed_days, scheduled_days, reps, lapses, state, last_review FROM pattern_cards WHERE puzzle_id = ?1",
            [puzzle_id],
            |r| {
                Ok(CardState {
                    due: r.get(0)?,
                    stability: r.get(1)?,
                    difficulty: r.get(2)?,
                    elapsed_days: r.get(3)?,
                    scheduled_days: r.get(4)?,
                    reps: r.get(5)?,
                    lapses: r.get(6)?,
                    state: r.get(7)?,
                    last_review: r.get(8)?,
                })
            },
        )
        .optional()?;
    let Some(card) = card else { return Ok(None) };
    let next = review(card, grade_for(solved, ms), now);
    conn.execute(
        "UPDATE pattern_cards SET due = ?2, stability = ?3, difficulty = ?4, elapsed_days = ?5, scheduled_days = ?6,
            reps = ?7, lapses = ?8, state = ?9, last_review = ?10 WHERE puzzle_id = ?1",
        params![
            puzzle_id,
            next.due,
            next.stability,
            next.difficulty,
            next.elapsed_days,
            next.scheduled_days,
            next.reps,
            next.lapses,
            next.state,
            next.last_review
        ],
    )?;
    Ok(Some(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puzzle(id: &str) -> Puzzle {
        Puzzle {
            id: id.into(),
            fen: crate::game::position::START_FEN.into(),
            moves: vec!["e2e4".into(), "e7e5".into()],
            rating: 1500,
            deviation: 80,
            popularity: 90,
            plays: 100,
            themes: vec!["fork".into(), "short".into()],
            game_url: None,
            opening: None,
        }
    }

    #[test]
    fn grades_come_from_outcome_and_time() {
        assert_eq!(grade_for(false, 1_000), Grade::Again);
        assert_eq!(grade_for(true, 6_000), Grade::Easy);
        assert_eq!(grade_for(true, 20_000), Grade::Good);
        assert_eq!(grade_for(true, 60_000), Grade::Hard);
    }

    #[test]
    fn a_miss_comes_back_until_solved() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let now = 1_800_000_000;
        add_miss(&conn, &puzzle("a"), now).unwrap();
        add_miss(&conn, &puzzle("a"), now + 10).unwrap();
        assert_eq!(stats(&conn, now).unwrap().total, 1, "one card per puzzle");
        assert_eq!(due(&conn, now, 10).unwrap(), vec!["a"]);
        let again = grade(&conn, "a", false, 5_000, now).unwrap().unwrap();
        assert!(again.due - (now as f64) < 86_400.0, "back the same day");
        let good = grade(&conn, "a", true, 8_000, again.due as i64).unwrap().unwrap();
        assert!(good.due > again.due);
        assert!(due(&conn, again.due as i64, 10).unwrap().is_empty());
        assert!(grade(&conn, "unknown", true, 1, now).unwrap().is_none());
    }
}
