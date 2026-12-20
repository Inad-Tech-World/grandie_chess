//! How regularly the user trains: the streak of days with any training, and
//! how the puzzle rating moved over the last week.

use std::collections::BTreeSet;

use chrono::{DateTime, FixedOffset, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::error::Result;

const DAY: i64 = 86_400;
/// How far back the streak looks.
const LOOKBACK_DAYS: i64 = 400;

/// Every kind of training that counts towards the streak, as SQL returning
/// unix seconds. Games count only when played against Grandie's opponents.
const ACTIVITY: &[&str] = &[
    "SELECT attempted_at FROM puzzle_attempts WHERE attempted_at >= ?1",
    "SELECT reviewed_at FROM repertoire_reviews WHERE reviewed_at >= ?1",
    "SELECT at FROM study_results WHERE at >= ?1",
    "SELECT learned_at FROM study_lessons WHERE learned_at >= ?1",
    "SELECT CAST(last_review AS INTEGER) FROM study_cards WHERE last_review >= ?1",
    "SELECT last_review FROM mistake_cards WHERE last_review >= ?1",
    "SELECT CAST(last_review AS INTEGER) FROM pattern_cards WHERE last_review >= ?1",
    "SELECT at FROM woodpecker_attempts WHERE at >= ?1",
    "SELECT at FROM flash_rounds WHERE at >= ?1",
    "SELECT played_at FROM games WHERE collection = 'mine' AND opponent_level IS NOT NULL AND played_at >= ?1",
];

fn day_of(ts: i64, offset: FixedOffset) -> Option<NaiveDate> {
    DateTime::from_timestamp(ts, 0).map(|t| t.with_timezone(&offset).date_naive())
}

/// The local days (in `offset`) with any training, over the last year or so.
pub fn active_days(conn: &Connection, now: i64, offset: FixedOffset) -> Result<BTreeSet<NaiveDate>> {
    let since = now - LOOKBACK_DAYS * DAY;
    let mut days = BTreeSet::new();
    for sql in ACTIVITY {
        let mut stmt = conn.prepare(sql)?;
        for ts in stmt.query_map(params![since], |r| r.get::<_, Option<i64>>(0))? {
            if let Some(day) = ts?.and_then(|t| day_of(t, offset)) {
                days.insert(day);
            }
        }
    }
    Ok(days)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Streak {
    /// Consecutive days with training, ending today (or yesterday, when
    /// today hasn't started yet).
    pub days: u32,
    pub trained_today: bool,
}

pub fn streak(days: &BTreeSet<NaiveDate>, today: NaiveDate) -> Streak {
    let trained_today = days.contains(&today);
    let mut day = if trained_today { today } else { today.pred_opt().unwrap_or(today) };
    let mut count = 0;
    while days.contains(&day) {
        count += 1;
        match day.pred_opt() {
            Some(d) => day = d,
            None => break,
        }
    }
    Streak { days: count, trained_today }
}

pub fn current_streak(conn: &Connection, now: i64, offset: FixedOffset) -> Result<Streak> {
    let today = day_of(now, offset).unwrap_or_default();
    Ok(streak(&active_days(conn, now, offset)?, today))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PuzzleWeek {
    /// The rating now minus the rating a week ago (0 without attempts).
    pub change: f64,
    pub attempts_30d: u32,
    pub solved_30d: u32,
}

/// The puzzle rating's change over the last 7 days and the last 30 days' results.
pub fn puzzle_week(conn: &Connection, now: i64, rating_now: f64) -> Result<PuzzleWeek> {
    let week_ago = now - 7 * DAY;
    // The rating a week ago: after the last attempt before then, or before
    // the first attempt since (when the history starts within the week).
    let before: Option<f64> = conn
        .query_row(
            "SELECT rating_after FROM puzzle_attempts WHERE attempted_at < ?1 ORDER BY attempted_at DESC, id DESC LIMIT 1",
            [week_ago],
            |r| r.get(0),
        )
        .optional()?;
    let then = match before {
        Some(r) => Some(r),
        None => conn
            .query_row(
                "SELECT rating_before FROM puzzle_attempts WHERE attempted_at >= ?1 ORDER BY attempted_at, id LIMIT 1",
                [week_ago],
                |r| r.get(0),
            )
            .optional()?,
    };
    let (attempts_30d, solved_30d): (u32, u32) =
        conn.query_row("SELECT COUNT(*), COALESCE(SUM(solved), 0) FROM puzzle_attempts WHERE attempted_at >= ?1", [now - 30 * DAY], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    Ok(PuzzleWeek { change: then.map_or(0.0, |t| rating_now - t), attempts_30d, solved_30d })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn streaks_count_back_from_today_or_yesterday() {
        let days: BTreeSet<NaiveDate> = ["2026-12-10", "2026-12-15", "2026-12-16", "2026-12-17"].into_iter().map(date).collect();
        assert_eq!(streak(&days, date("2026-12-17")), Streak { days: 3, trained_today: true });
        // Today hasn't started: the streak from yesterday still stands.
        assert_eq!(streak(&days, date("2026-12-18")), Streak { days: 3, trained_today: false });
        // A day missed: the streak is over.
        assert_eq!(streak(&days, date("2026-12-19")).days, 0);
        assert_eq!(streak(&BTreeSet::new(), date("2026-12-19")).days, 0);
    }

    #[test]
    fn activity_comes_from_every_kind_of_training_in_local_days() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        // 2026-12-17 23:30 UTC is already the 18th at UTC+1.
        let late = 1_797_550_200;
        let offset = FixedOffset::east_opt(3600).unwrap();
        conn.execute(
            "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at) VALUES ('p', 1, 1500, 'fork', 1500, 1510, ?1)",
            [late],
        )
        .unwrap();
        conn.execute("INSERT INTO study_results (kind, item, success, at) VALUES ('endgame', 'mate-queen', 1, ?1)", [late - DAY]).unwrap();
        let days = active_days(&conn, late + 3600, offset).unwrap();
        assert_eq!(days.into_iter().collect::<Vec<_>>(), vec![date("2026-12-17"), date("2026-12-18")]);
        assert_eq!(current_streak(&conn, late + 3600, offset).unwrap().days, 2);
    }

    #[test]
    fn the_weekly_change_starts_from_last_weeks_rating() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let now = 1_800_000_000;
        let add = |before: f64, after: f64, at: i64, solved: bool| {
            conn.execute(
                "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at) VALUES ('p', ?1, 1500, 'fork', ?2, ?3, ?4)",
                params![solved, before, after, at],
            )
            .unwrap();
        };
        assert_eq!(puzzle_week(&conn, now, 1500.0).unwrap(), PuzzleWeek::default());
        add(1500.0, 1520.0, now - 3 * DAY, true);
        add(1520.0, 1530.0, now - DAY, true);
        // History only within the week: from the first rating.
        assert_eq!(puzzle_week(&conn, now, 1530.0).unwrap().change, 30.0);
        add(1480.0, 1500.0, now - 10 * DAY, false);
        let week = puzzle_week(&conn, now, 1530.0).unwrap();
        assert_eq!((week.change, week.attempts_30d, week.solved_30d), (30.0, 3, 2));
    }
}
