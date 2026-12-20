//! The welcome screen: what's waiting and how training is going.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

use super::blocking_state;
use crate::error::Result;
use crate::game::openings::OpeningBook;
use crate::game::position::{parse_fen, parse_uci, san_of, Side, START_FEN};
use crate::study::{catalog, endgames, store};
use crate::training::streak::{self, PuzzleWeek, Streak};
use crate::training::{puzzles, repertoire};

/// Where an opening that's due lives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DueSource {
    #[serde(rename_all = "camelCase")]
    Course {
        course_id: i32,
    },
    Repertoire,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DueOpening {
    pub name: String,
    /// The opening's first moves, numbered ("1. e4 c5 2. Nf3 d6").
    pub moves: Option<String>,
    pub side: Side,
    pub due: u32,
    pub source: DueSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HomeOverview {
    /// Puzzles in the database (0: not downloaded yet).
    pub puzzle_count: u32,
    pub puzzle_rating: f64,
    /// Puzzles ever tried (0: not rated yet).
    pub puzzle_attempts: u32,
    pub puzzle_week: PuzzleWeek,
    pub streak: Streak,
    /// Courses and repertoire openings with positions to review, most first.
    pub openings_due: Vec<DueOpening>,
    /// Repertoire positions due for review, and not yet learned.
    pub repertoire_due: u32,
    pub repertoire_new: u32,
    pub repertoire_moves: u32,
    pub endgames_total: u32,
    pub endgames_solved: u32,
    pub courses: u32,
    pub books: u32,
    /// Missed puzzles due again in the Patterns track.
    pub patterns_due: u32,
}

/// UCI moves from the initial position as numbered SAN, at most `max` half-moves.
fn numbered_line(ucis: &[String], max: usize) -> Option<String> {
    let mut pos = parse_fen(START_FEN).ok()?;
    let mut out = Vec::new();
    for (i, uci) in ucis.iter().take(max).enumerate() {
        let m = parse_uci(&pos, uci).ok()?;
        let san = san_of(&pos, m);
        out.push(if i % 2 == 0 { format!("{}. {san}", i / 2 + 1) } else { san });
        shakmaty::Position::play_unchecked(&mut pos, m);
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// Repertoire positions due now, grouped by the opening they belong to.
fn repertoire_due_by_opening(conn: &rusqlite::Connection, now: i64) -> Result<Vec<DueOpening>> {
    let items = repertoire::due(conn, None, now, 2000, 0)?;
    let book = OpeningBook::get();
    let mut groups: HashMap<(String, Side), (u32, Vec<String>)> = HashMap::new();
    for item in items {
        let name = book.classify(None, &item.line).map(|o| o.name).unwrap_or_else(|| "Your repertoire".to_string());
        let entry = groups.entry((name, item.color)).or_insert((0, item.line.clone()));
        entry.0 += 1;
        if item.line.len() < entry.1.len() {
            entry.1 = item.line;
        }
    }
    Ok(groups
        .into_iter()
        .map(|((name, side), (due, line))| DueOpening { name, moves: numbered_line(&line, 6), side, due, source: DueSource::Repertoire })
        .collect())
}

pub fn overview(conn: &rusqlite::Connection, puzzle_count: u32, now: i64, offset: chrono::FixedOffset) -> Result<HomeOverview> {
    let rating = puzzles::rating(conn)?.rating;
    let puzzle_attempts: u32 = conn.query_row("SELECT COUNT(*) FROM puzzle_attempts", [], |r| r.get(0))?;

    let courses = store::list_courses(conn, now)?;
    let mut openings_due: Vec<DueOpening> = courses
        .iter()
        .filter(|c| c.due > 0)
        .map(|c| DueOpening {
            name: c.name.clone(),
            moves: c
                .opening_id
                .as_deref()
                .and_then(|id| catalog::find(id).ok())
                .and_then(|o| catalog::uci_moves(&o.moves).ok())
                .and_then(|u| numbered_line(&u, 6)),
            side: c.side,
            due: c.due,
            source: DueSource::Course { course_id: c.id },
        })
        .collect();
    openings_due.extend(repertoire_due_by_opening(conn, now)?);
    openings_due.sort_by(|a, b| b.due.cmp(&a.due).then_with(|| a.name.cmp(&b.name)));
    openings_due.truncate(5);

    let (mut repertoire_due, mut repertoire_new, mut repertoire_moves) = (0, 0, 0);
    for side in [Side::White, Side::Black] {
        let s = repertoire::stats(conn, side, now)?;
        repertoire_due += s.due_now;
        repertoire_new += s.new_cards;
        repertoire_moves += s.moves;
    }

    let endgame_ids: Vec<String> = endgames::sections().into_iter().flat_map(|s| s.positions).map(|p| p.id).collect();
    let endgames_solved =
        store::best_results(conn, "endgame")?.iter().filter(|r| r.success && endgame_ids.contains(&r.item)).count() as u32;
    let books: u32 = conn.query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0))?;

    Ok(HomeOverview {
        puzzle_count,
        puzzle_rating: rating,
        puzzle_attempts,
        puzzle_week: streak::puzzle_week(conn, now, rating)?,
        streak: streak::current_streak(conn, now, offset)?,
        openings_due,
        repertoire_due,
        repertoire_new,
        repertoire_moves,
        endgames_total: endgame_ids.len() as u32,
        endgames_solved,
        courses: courses.len() as u32,
        books,
        patterns_due: crate::training::pattern_review::stats(conn, now)?.due,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn home_overview(app: AppHandle) -> Result<HomeOverview> {
    blocking_state(&app, move |state| {
        let offset = *chrono::Local::now().offset();
        overview(&*state.db.get()?, puzzles::count(&state.puzzles)?, crate::db::now_secs(), offset)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_numbered() {
        let ucis: Vec<String> = ["e2e4", "c7c5", "g1f3", "d7d6", "d2d4"].iter().map(|s| s.to_string()).collect();
        assert_eq!(numbered_line(&ucis, 4).as_deref(), Some("1. e4 c5 2. Nf3 d6"));
        assert_eq!(numbered_line(&[], 4), None);
    }

    #[test]
    fn an_empty_profile_has_nothing_due() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let o = overview(&conn, 0, 1_800_000_000, chrono::FixedOffset::east_opt(0).unwrap()).unwrap();
        assert!(o.openings_due.is_empty());
        assert_eq!((o.puzzle_attempts, o.streak.days, o.courses, o.books), (0, 0, 0, 0));
        assert!(o.endgames_total >= 18);
    }

    #[test]
    fn repertoire_positions_due_are_grouped_by_opening() {
        let pool = crate::db::open_memory().unwrap();
        let mut conn = pool.get().unwrap();
        let line = |s: &str| catalog::uci_moves(s).unwrap();
        repertoire::add_line(&mut conn, Side::White, &line("e4 c5 Nf3 d6 d4"), 0).unwrap();
        repertoire::add_line(&mut conn, Side::White, &line("e4 c5 Nf3 Nc6 d4"), 0).unwrap();
        // New cards are learned before they are due; make them all due reviews.
        conn.execute("UPDATE repertoire_cards SET state = 2, due = 0", []).unwrap();
        let due = repertoire_due_by_opening(&conn, 100).unwrap();
        assert!(!due.is_empty());
        assert!(due.iter().all(|d| d.side == Side::White && d.source == DueSource::Repertoire));
        assert!(due.iter().any(|d| d.name.starts_with("Sicilian Defense")), "{due:?}");
    }
}
