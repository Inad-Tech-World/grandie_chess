//! The Patterns track of Study: pattern lessons, the missed-pattern review,
//! Woodpecker sets, flash memory and structure spotting. See
//! [`crate::study::patterns`].

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_specta::Event;

use super::blocking_state;
use crate::coach::script::CoachScript;
use crate::error::{Error, Result};
use crate::events::ImportProgress;
use crate::state::AppState;
use crate::study::flash::{self, FlashPosition, FlashScore, FlashStats};
use crate::study::patterns::{self, FamilyInfo, Pattern, PatternSource, PatternStats};
use crate::study::store::{self, StudyResult};
use crate::study::structure_drill::{self, StructureQuestion};
use crate::study::tactics;
use crate::training::pattern_review::{self, ReviewStats};
use crate::training::puzzles::{self, Puzzle};
use crate::training::srs::CardState;
use crate::training::woodpecker::{self, WoodpeckerSet};

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternView {
    pub pattern: Pattern,
    /// Puzzles (or, for a structure, 0: they come from master games).
    pub available: u32,
    pub stats: PatternStats,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternsHome {
    pub families: Vec<FamilyInfo>,
    pub patterns: Vec<PatternView>,
    /// Puzzles in the database (0: not downloaded).
    pub puzzles: u32,
    /// The attacking sacrifices still need finding among the puzzles.
    pub needs_preparing: bool,
    pub review: ReviewStats,
    /// The latest Woodpecker set.
    pub woodpecker: Option<WoodpeckerSet>,
    pub flash: FlashStats,
    /// Master games in the library (structure spotting and flash memory).
    pub master_games: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PatternCatalogue {
    pub families: Vec<FamilyInfo>,
    pub patterns: Vec<Pattern>,
}

/// The families and patterns, without stats.
#[tauri::command]
#[specta::specta]
pub fn patterns_catalog() -> PatternCatalogue {
    PatternCatalogue { families: patterns::families().to_vec(), patterns: patterns::patterns().to_vec() }
}

/// Structure answers per structure, as pattern stats.
fn structure_stats(conn: &rusqlite::Connection, id: &str) -> Result<PatternStats> {
    let mut stmt =
        conn.prepare_cached("SELECT success FROM study_results WHERE kind = 'structure' AND item = ?1 ORDER BY at DESC, id DESC")?;
    let all: Vec<bool> = stmt.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    // Recognising a structure isn't a race: every answer counts as quick.
    let recent: Vec<(bool, Option<u32>)> = all.iter().take(patterns::WINDOW).map(|ok| (*ok, Some(0))).collect();
    let (mastery, _) = patterns::mastery(&recent);
    Ok(PatternStats {
        attempts: all.len() as u32,
        solved: all.iter().filter(|ok| **ok).count() as u32,
        recent_attempts: recent.len() as u32,
        recent_solved: recent.iter().filter(|(ok, _)| *ok).count() as u32,
        median_ms: None,
        mastery,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn patterns_home(app: AppHandle) -> Result<PatternsHome> {
    blocking_state(&app, |state| {
        let conn = state.db.get()?;
        let counts = puzzles::themes(&state.puzzles).unwrap_or_default();
        let mut views = Vec::new();
        for p in patterns::patterns() {
            let (available, stats) = match &p.source {
                PatternSource::Structure(id) => (0, structure_stats(&conn, id)?),
                _ => (counts.iter().find(|c| c.theme == p.id).map_or(0, |c| c.count), patterns::stats(&conn, &p.id)?),
            };
            views.push(PatternView { pattern: p.clone(), available, stats });
        }
        let now = crate::db::now_secs();
        Ok(PatternsHome {
            families: patterns::families().to_vec(),
            patterns: views,
            puzzles: puzzles::count(&state.puzzles)?,
            needs_preparing: puzzles::needs_pattern_tags(&state.puzzles)?,
            review: pattern_review::stats(&conn, now)?,
            woodpecker: woodpecker::list(&conn)?.into_iter().next(),
            flash: flash::stats(&conn)?,
            master_games: conn.query_row("SELECT COUNT(*) FROM games WHERE collection = 'masters'", [], |r| r.get(0))?,
        })
    })
    .await
}

/// Find the attacking sacrifices among the puzzles (once per puzzle
/// download, or when the detectors improve). Progress comes as
/// `ImportProgress` events with the job id "patterns".
#[tauri::command]
#[specta::specta]
pub async fn patterns_prepare(app: AppHandle) -> Result<u32> {
    let app2 = app.clone();
    blocking_state(&app, move |state| {
        if !puzzles::needs_pattern_tags(&state.puzzles)? {
            return Ok(0);
        }
        let tagged = puzzles::tag_patterns(
            &state.puzzles,
            crate::coach::motifs::DETECTOR_TAGS,
            crate::coach::motifs::puzzle_tags,
            |done, total| {
                let _ = ImportProgress {
                    job_id: "patterns".into(),
                    phase: "Finding the attacking sacrifices".into(),
                    seen: done.min(u32::MAX as u64) as u32,
                    imported: total.min(u32::MAX as u64) as u32,
                    bytes: 0.0,
                }
                .emit(&app2);
            },
        )?;
        Ok(tagged.min(u32::MAX as u64) as u32)
    })
    .await
}

/// A puzzle for a pattern lesson near the learner's puzzle rating,
/// optionally from games in an opening (one of its Lichess tags).
#[tauri::command]
#[specta::specta]
pub async fn pattern_puzzle(app: AppHandle, pattern: Option<String>, opening_tags: Option<Vec<String>>) -> Result<Option<Puzzle>> {
    blocking_state(&app, move |state| {
        let conn = state.db.get()?;
        let rating = puzzles::rating(&conn)?.rating;
        let recent = puzzles::recent_ids(&conn, 300)?;
        match opening_tags.filter(|t| !t.is_empty()) {
            Some(tags) => {
                for tag in tags {
                    if let Some(p) = puzzles::next_matching(&state.puzzles, rating, pattern.as_deref(), Some(&tag), &recent)? {
                        return Ok(Some(p));
                    }
                }
                Ok(None)
            }
            None => puzzles::next(&state.puzzles, rating, pattern.as_deref(), &recent),
        }
    })
    .await
}

/// The coach demonstrates a pattern on a puzzle.
#[tauri::command]
#[specta::specta]
pub async fn pattern_demo(app: AppHandle, state: State<'_, AppState>, puzzle_id: String, pattern: String) -> Result<CoachScript> {
    let coach = state.coach.resolve(&state, None)?;
    let puzzle = blocking_state(&app, move |state| puzzles::get(&state.puzzles, &puzzle_id)).await?;
    tactics::demo_script(&puzzle, &pattern, &coach.id)
}

// ---- missed-pattern review ----

/// The missed puzzles due again, most overdue first.
#[tauri::command]
#[specta::specta]
pub async fn pattern_review_due(app: AppHandle, limit: u32) -> Result<Vec<Puzzle>> {
    blocking_state(&app, move |state| {
        let ids = pattern_review::due(&*state.db.get()?, crate::db::now_secs(), limit)?;
        Ok(ids.iter().filter_map(|id| puzzles::get(&state.puzzles, id).ok()).collect())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn pattern_review_grade(app: AppHandle, puzzle_id: String, solved: bool, ms: u32) -> Result<Option<CardState>> {
    blocking_state(&app, move |state| pattern_review::grade(&*state.db.get()?, &puzzle_id, solved, ms, crate::db::now_secs())).await
}

// ---- Woodpecker ----

#[tauri::command]
#[specta::specta]
pub async fn woodpecker_sets(app: AppHandle) -> Result<Vec<WoodpeckerSet>> {
    blocking_state(&app, |state| woodpecker::list(&*state.db.get()?)).await
}

#[tauri::command]
#[specta::specta]
pub async fn woodpecker_create(app: AppHandle, name: String, patterns: Vec<String>, size: u32) -> Result<WoodpeckerSet> {
    if !woodpecker::SIZES.contains(&size) {
        return Err(Error::other(format!(
            "A set has {} puzzles.",
            woodpecker::SIZES.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
        )));
    }
    blocking_state(&app, move |state| {
        woodpecker::create(&*state.db.get()?, &state.puzzles, name.trim(), &patterns, size, crate::db::now_secs())
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WoodpeckerStep {
    pub set: WoodpeckerSet,
    /// The next puzzle of the cycle.
    pub puzzle: Option<Puzzle>,
}

#[tauri::command]
#[specta::specta]
pub async fn woodpecker_next(app: AppHandle, set_id: i32) -> Result<WoodpeckerStep> {
    blocking_state(&app, move |state| {
        let conn = state.db.get()?;
        let set = woodpecker::get(&conn, set_id)?;
        let puzzle = match woodpecker::puzzle_id(&conn, set_id, set.position)? {
            Some(id) => puzzles::get(&state.puzzles, &id).ok(),
            None => None,
        };
        Ok(WoodpeckerStep { set, puzzle })
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn woodpecker_record(app: AppHandle, set_id: i32, puzzle_id: String, solved: bool, ms: u32) -> Result<WoodpeckerSet> {
    blocking_state(&app, move |state| {
        let p = puzzles::get(&state.puzzles, &puzzle_id)?;
        woodpecker::record(&*state.db.get()?, set_id, &p, solved, ms, crate::db::now_secs())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn woodpecker_delete(app: AppHandle, set_id: i32) -> Result<()> {
    blocking_state(&app, move |state| woodpecker::delete(&*state.db.get()?, set_id)).await
}

// ---- flash memory ----

#[tauri::command]
#[specta::specta]
pub async fn flash_next(app: AppHandle, level: u32, exclude: Vec<String>) -> Result<Option<FlashPosition>> {
    blocking_state(&app, move |state| flash::pick(&*state.db.get()?, &state.puzzles, level, &exclude)).await
}

#[tauri::command]
#[specta::specta]
pub async fn flash_record(app: AppHandle, level: u32, fen: String, guess: String, seconds: u32, source: String) -> Result<FlashScore> {
    blocking_state(&app, move |state| flash::record(&*state.db.get()?, level, &fen, &guess, seconds, &source, crate::db::now_secs())).await
}

#[tauri::command]
#[specta::specta]
pub async fn flash_stats(app: AppHandle) -> Result<FlashStats> {
    blocking_state(&app, |state| flash::stats(&*state.db.get()?)).await
}

// ---- structure spotting ----

#[tauri::command]
#[specta::specta]
pub async fn structure_question(app: AppHandle, focus: Option<String>, exclude: Vec<String>) -> Result<Option<StructureQuestion>> {
    blocking_state(&app, move |state| structure_drill::question(&*state.db.get()?, focus.as_deref(), &exclude)).await
}

/// Record an answer: both the structure and the plan right is a success.
#[tauri::command]
#[specta::specta]
pub async fn structure_answer(app: AppHandle, structure: String, named: bool, planned: bool) -> Result<()> {
    blocking_state(&app, move |state| {
        store::record_result(
            &*state.db.get()?,
            &StudyResult {
                kind: "structure".into(),
                item: structure,
                success: named && planned,
                stars: Some(u32::from(named) + u32::from(planned)),
                moves: None,
                hints: None,
                at: crate::db::now_secs(),
            },
        )
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn structure_explain(state: State<'_, AppState>, question: StructureQuestion) -> Result<CoachScript> {
    let coach = state.coach.resolve(&state, None)?;
    structure_drill::explain(&question, &coach.id)
}
