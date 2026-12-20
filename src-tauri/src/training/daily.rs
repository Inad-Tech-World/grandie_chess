//! The daily puzzle set: five puzzles near the user's rating, chosen once a
//! day from their two weakest themes (or, until there's enough history,
//! from common motifs that change from day to day).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::puzzles::{self, Puzzle};
use crate::db::DbPool;
use crate::error::Result;

pub const SIZE: usize = 5;
/// A theme counts as known after this many attempts.
const MIN_ATTEMPTS: u32 = 5;
/// Motifs for days without enough history, rotated by the date.
const STARTER_THEMES: &[&str] = &[
    "fork",
    "pin",
    "skewer",
    "discoveredAttack",
    "backRankMate",
    "deflection",
    "hangingPiece",
    "attraction",
    "doubleCheck",
    "capturingDefender",
    "intermezzo",
    "trappedPiece",
];

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DailySet {
    /// The local date, YYYY-MM-DD.
    pub day: String,
    /// The themes the set was chosen for.
    pub themes: Vec<String>,
    pub puzzles: Vec<Puzzle>,
    /// Puzzles of the set tried today.
    pub attempted: Vec<String>,
    /// Of those, the ones solved.
    pub solved: Vec<String>,
}

/// The two themes with the lowest success rate among those tried enough,
/// topped up with the day's starter motifs.
pub fn choose_themes(conn: &Connection, day_index: i64) -> Result<Vec<String>> {
    let mut known: Vec<_> = crate::study::tactics::theme_stats(conn)?.into_iter().filter(|t| t.attempts >= MIN_ATTEMPTS).collect();
    known.sort_by(|a, b| (f64::from(a.solved) / f64::from(a.attempts)).total_cmp(&(f64::from(b.solved) / f64::from(b.attempts))));
    let mut themes: Vec<String> = known.into_iter().take(2).map(|t| t.theme).collect();
    let start = day_index.rem_euclid(STARTER_THEMES.len() as i64) as usize;
    for k in 0..STARTER_THEMES.len() {
        if themes.len() >= 2 {
            break;
        }
        let t = STARTER_THEMES[(start + k) % STARTER_THEMES.len()];
        if !themes.iter().any(|x| x == t) {
            themes.push(t.to_string());
        }
    }
    Ok(themes)
}

/// Today's set, choosing it on the first call of the day. `None` without a
/// puzzle database.
pub fn today(conn: &Connection, pool: &DbPool, day: &str, day_index: i64, day_start: i64, now: i64) -> Result<Option<DailySet>> {
    let stored: Option<(String, String)> =
        conn.query_row("SELECT ids, themes FROM daily_puzzles WHERE day = ?1", [day], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (puzzles, themes) = match stored {
        Some((ids, themes)) => {
            let found: Vec<Puzzle> = ids.split_whitespace().filter_map(|id| puzzles::get(pool, id).ok()).collect();
            (found, themes.split_whitespace().map(String::from).collect::<Vec<_>>())
        }
        None => {
            if puzzles::count(pool)? == 0 {
                return Ok(None);
            }
            let themes = choose_themes(conn, day_index)?;
            let rating = puzzles::rating(conn)?.rating;
            let mut exclude = puzzles::recent_ids(conn, 300)?;
            let mut chosen = Vec::new();
            for i in 0..SIZE {
                let theme = themes.get(i % themes.len().max(1)).map(String::as_str);
                let p = match puzzles::next(pool, rating, theme, &exclude)? {
                    Some(p) => Some(p),
                    None => puzzles::next(pool, rating, None, &exclude)?,
                };
                if let Some(p) = p {
                    exclude.push(p.id.clone());
                    chosen.push(p);
                }
            }
            let ids: Vec<&str> = chosen.iter().map(|p| p.id.as_str()).collect();
            conn.execute(
                "INSERT OR REPLACE INTO daily_puzzles (day, ids, themes, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![day, ids.join(" "), themes.join(" "), now],
            )?;
            (chosen, themes)
        }
    };
    if puzzles.is_empty() {
        return Ok(None);
    }
    let (mut attempted, mut solved) = (Vec::new(), Vec::new());
    let mut stmt =
        conn.prepare("SELECT solved FROM puzzle_attempts WHERE puzzle_id = ?1 AND attempted_at >= ?2 ORDER BY attempted_at, id LIMIT 1")?;
    for p in &puzzles {
        if let Some(ok) = stmt.query_row(params![p.id, day_start], |r| r.get::<_, bool>(0)).optional()? {
            attempted.push(p.id.clone());
            if ok {
                solved.push(p.id.clone());
            }
        }
    }
    Ok(Some(DailySet { day: day.to_string(), themes, puzzles, attempted, solved }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_puzzle_db() -> DbPool {
        let dir = tempfile::tempdir().unwrap();
        let pool = crate::training::puzzles::open(&dir.path().join("p.db")).unwrap();
        std::mem::forget(dir); // keep the file for the test's lifetime
        pool
    }

    fn puzzle_db() -> DbPool {
        let pool = empty_puzzle_db();
        let mut csv = String::from("PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\n");
        for i in 0..40 {
            let theme = ["fork", "pin", "skewer", "backRankMate"][i % 4];
            csv.push_str(&format!(
                "p{i},r6k/pp2r2p/4Rp1Q/3p4/8/1N1P2R1/PqP2bPP/7K b - - 0 24,f2g3 e6e7 b2b1 b3c1,{},80,90,1000,{theme} middlegame,,\n",
                1400 + i * 5
            ));
        }
        crate::training::puzzles::import_csv(&pool, csv.as_bytes(), None, |_, _| {}).unwrap();
        pool
    }

    #[test]
    fn new_users_get_rotating_starter_themes_and_history_picks_the_weakest() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        assert_eq!(choose_themes(&conn, 0).unwrap(), vec!["fork", "pin"]);
        assert_eq!(choose_themes(&conn, 1).unwrap(), vec!["pin", "skewer"]);
        for (themes, solved, n) in [("fork middlegame", 1, 6), ("pin", 0, 5), ("skewer", 1, 3), ("deflection", 0, 4), ("deflection", 1, 2)]
        {
            for _ in 0..n {
                conn.execute(
                    "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at) VALUES ('x', ?1, 1500, ?2, 1500, 1500, 0)",
                    params![solved, themes],
                )
                .unwrap();
            }
        }
        // Pin 0/5 then deflection 2/6 (fork 6/6 is strong; skewer has too few).
        assert_eq!(choose_themes(&conn, 0).unwrap(), vec!["pin", "deflection"]);
    }

    #[test]
    fn the_set_is_chosen_once_a_day_and_tracks_attempts() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let puzzles = puzzle_db();
        let set = today(&conn, &puzzles, "2026-12-18", 0, 1000, 1000).unwrap().unwrap();
        assert_eq!(set.puzzles.len(), SIZE);
        assert_eq!(set.themes, vec!["fork", "pin"]);
        assert!(set.puzzles[0].themes.contains(&"fork".to_string()));
        assert!(set.puzzles[1].themes.contains(&"pin".to_string()));
        assert!(set.attempted.is_empty());
        let first = set.puzzles[0].clone();
        crate::training::puzzles::record_attempt(&conn, &first, true, None, 2000).unwrap();
        // An attempt from before today doesn't count.
        crate::training::puzzles::record_attempt(&conn, &set.puzzles[1], false, None, 500).unwrap();
        let again = today(&conn, &puzzles, "2026-12-18", 0, 1000, 3000).unwrap().unwrap();
        assert_eq!(again.puzzles.iter().map(|p| &p.id).collect::<Vec<_>>(), set.puzzles.iter().map(|p| &p.id).collect::<Vec<_>>());
        assert_eq!(again.attempted, vec![first.id.clone()]);
        assert_eq!(again.solved, vec![first.id]);
        // A new day, a new set.
        let tomorrow = today(&conn, &puzzles, "2026-12-19", 1, 90_000, 90_000).unwrap().unwrap();
        assert_ne!(tomorrow.puzzles[0].id, set.puzzles[0].id);
    }

    #[test]
    fn no_puzzle_database_means_no_set() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let empty = empty_puzzle_db();
        assert!(today(&conn, &empty, "2026-12-18", 0, 0, 0).unwrap().is_none());
    }
}
