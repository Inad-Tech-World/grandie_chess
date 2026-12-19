//! Study mode: opening courses, lessons, tests, practice positions,
//! endgames and tactics lessons. See [`crate::study`].

use std::future::Future;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_specta::Event;

use super::{blocking, blocking_state};
use crate::analysis::classify::MoveClass;
use crate::coach::engine::{CoachAnalysis, CoachDef};
use crate::coach::script::CoachScript;
use crate::coach::{self, MoveContext, Players, Student};
use crate::db::explorer::ExplorerResult;
use crate::error::{Error, Result};
use crate::events::StudyProgress;
use crate::game::openings::OpeningBook;
use crate::game::position::Side;
use crate::game::session::BookEntry;
use crate::net::tablebase::TbPosition;
use crate::state::AppState;
use crate::study::catalog::{self, CatalogOpening};
use crate::study::course::{self, Course, CourseSpec, PracticePosition, MODERN_SINCE};
use crate::study::drill::{self, DrillStats, StudyCard};
use crate::study::endgames::{self, EndgameSection};
use crate::study::lesson::{self, LessonScript};
use crate::study::plans::{self, PlanMoment, PlanSource};
use crate::study::practice::{self, PracticeRequest, PracticeStep};
use crate::study::store::{self, CourseInfo, LessonState, StudyResult, Tally};
use crate::study::style::{self, PlayStyle};
use crate::study::tactics::{self, TacticTheme, ThemeStat};
use crate::study::{cache, import};
use crate::training::puzzles::{self, Puzzle};
use crate::training::srs::{CardState, Grade};

fn new_id(prefix: &str) -> String {
    format!("{prefix}-{}", chrono::Utc::now().timestamp_millis())
}

/// The learner's strength for the rating band: their playing strength
/// estimate, else a settled puzzle rating.
fn strength(state: &AppState) -> Option<f64> {
    let conn = state.db.get().ok()?;
    let now = crate::db::now_secs();
    let played = crate::training::progress::summary(&conn, &state.catalog, now).ok().and_then(|s| s.strength.last().map(|p| p.rating));
    played.or_else(|| puzzles::rating(&conn).ok().filter(|r| r.deviation < 150.0).map(|r| r.rating))
}

// ---- building courses ----

struct LiveSource<'a> {
    state: &'a AppState,
    app: &'a AppHandle,
    coach: CoachDef,
    token: (String, crate::secrets::TokenSource),
    ratings: Vec<u32>,
    job: String,
}

fn busy(e: &Error) -> bool {
    let t = e.to_string();
    t.contains("busy") || t.contains("rate-limiting")
}

impl LiveSource<'_> {
    async fn explore(&self, db: &'static str, fen: &str) -> Result<ExplorerResult> {
        let speeds: Vec<String> = if db == "lichess" { vec!["blitz".into(), "rapid".into(), "classical".into()] } else { vec![] };
        let ratings = if db == "lichess" { self.ratings.clone() } else { vec![] };
        let since = (db == "masters").then_some(MODERN_SINCE);
        let key = format!("explorer|{}", crate::net::explorer::query_key(db, fen, &speeds, &ratings, since));
        let pool = self.state.db.clone();
        let cached = {
            let key = key.clone();
            blocking(move || cache::get(&*pool.get()?, &key, None, crate::db::now_secs())).await?
        };
        if let Some(r) = cached.and_then(|json| serde_json::from_str::<ExplorerResult>(&json).ok()) {
            return Ok(r);
        }
        let mut waited = false;
        loop {
            let token = (self.token.0.as_str(), self.token.1);
            match crate::net::explorer::explore(&self.state.http, &self.state.explorer_cache, token, db, fen, &speeds, &ratings, since)
                .await
            {
                Ok(r) => {
                    let json = serde_json::to_string(&r)?;
                    let pool = self.state.db.clone();
                    let _ = blocking(move || cache::put(&*pool.get()?, &key, &json, crate::db::now_secs())).await;
                    return Ok(r);
                }
                Err(e) if !waited && busy(&e) => {
                    waited = true;
                    let _ =
                        StudyProgress {
                            job: self.job.clone(), done: 0, note: "Lichess asks for a short pause; waiting a minute…".into()
                        }
                        .emit(self.app);
                    tokio::time::sleep(std::time::Duration::from_secs(61)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl course::Source for LiveSource<'_> {
    fn masters(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send {
        self.explore("masters", fen)
    }
    fn club(&self, fen: &str) -> impl Future<Output = Result<ExplorerResult>> + Send {
        self.explore("lichess", fen)
    }
    fn engine(&self, fen: &str) -> impl Future<Output = Result<CoachAnalysis>> + Send {
        self.state.coach.analyse(self.state, &self.coach, fen, 3)
    }
    fn progress(&self, done: usize, note: &str) {
        let _ = StudyProgress { job: self.job.clone(), done: done as u32, note: note.to_string() }.emit(self.app);
    }
}

async fn build_course(app: &AppHandle, state: &AppState, spec: CourseSpec, job: String) -> Result<Course> {
    let token = blocking(|| Ok(crate::secrets::lichess_token()))
        .await?
        .ok_or_else(|| Error::NotFound("Building a course needs Lichess access: add a Lichess API token in Settings → Accounts.".into()))?;
    let coach = state.coach.resolve(state, None)?;
    let src = LiveSource { state, app, coach, token, ratings: spec.ratings.clone(), job };
    course::build(&src, &spec, crate::db::now_secs()).await
}

#[tauri::command]
#[specta::specta]
pub fn study_catalog() -> Vec<CatalogOpening> {
    catalog::openings()
}

#[tauri::command]
#[specta::specta]
pub async fn study_courses(app: AppHandle) -> Result<Vec<CourseInfo>> {
    blocking_state(&app, |state| store::list_courses(&*state.db.get()?, crate::db::now_secs())).await
}

/// Build a course (once; an existing course for the opening and side is
/// returned as it is). Either a catalogue opening, or the user's own line
/// (`moves` in UCI from the initial position, with `side`). Progress comes
/// as [`StudyProgress`] events for `job`.
#[tauri::command]
#[specta::specta]
pub async fn study_course_build(
    app: AppHandle,
    state: State<'_, AppState>,
    opening_id: Option<String>,
    moves: Option<Vec<String>>,
    side: Option<Side>,
    job: String,
) -> Result<i32> {
    let spec_base = match (&opening_id, &moves) {
        (Some(id), _) => {
            let o = catalog::find(id)?;
            let pool = state.db.clone();
            let (oid, oside) = (id.clone(), o.side);
            if let Some(existing) = blocking(move || store::find_course(&*pool.get()?, &oid, oside)).await? {
                return Ok(existing);
            }
            CourseSpec {
                name: o.name.clone(),
                opening_id: Some(o.id.clone()),
                side: o.side,
                root: catalog::uci_moves(&o.moves)?,
                plan: o.plan.clone(),
                ratings: vec![],
            }
        }
        (None, Some(moves)) => {
            let name = OpeningBook::get().classify(None, moves).map(|o| o.name).unwrap_or_else(|| "My line".into());
            CourseSpec { name, opening_id: None, side: side.unwrap_or(Side::White), root: moves.clone(), plan: vec![], ratings: vec![] }
        }
        _ => return Err(Error::other("Choose an opening, or play the moves of your own line.")),
    };
    let strength = {
        let app = app.clone();
        blocking_state(&app, |state| Ok(strength(state))).await?
    };
    let spec = CourseSpec { ratings: course::rating_band(strength), ..spec_base };
    let built = build_course(&app, &state, spec, job.clone()).await?;
    let pool = state.db.clone();
    let id = blocking(move || store::save_course(&*pool.get()?, &built, "explorer", crate::db::now_secs())).await?;
    let _ = StudyProgress { job, done: u32::MAX, note: "Done".into() }.emit(&app);
    Ok(id)
}

/// Build a course again from its opening (new statistics, a newer way of
/// building). Lessons learned and test cards are kept.
#[tauri::command]
#[specta::specta]
pub async fn study_course_rebuild(app: AppHandle, state: State<'_, AppState>, id: i32, job: String) -> Result<()> {
    let pool = state.db.clone();
    let (old, source) = blocking(move || store::load_course(&*pool.get()?, id)).await?;
    if source != "explorer" {
        return Err(Error::other("An imported study can't be rebuilt; import it again instead."));
    }
    let plan = old.opening_id.as_deref().and_then(|o| catalog::find(o).ok()).map(|o| o.plan).unwrap_or_default();
    let strength = blocking_state(&app, |state| Ok(strength(state))).await?;
    let spec = CourseSpec {
        name: old.name.clone(),
        opening_id: old.opening_id.clone(),
        side: old.side,
        root: old.tree.uci_moves_to(old.start),
        plan,
        ratings: course::rating_band(strength),
    };
    let built = build_course(&app, &state, spec, job).await?;
    let pool = state.db.clone();
    blocking(move || store::replace_course(&*pool.get()?, id, &built)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_course_delete(app: AppHandle, id: i32) -> Result<()> {
    blocking_state(&app, move |state| store::delete_course(&*state.db.get()?, id)).await
}

/// A course with everything its page shows.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CourseView {
    pub id: i32,
    pub source: String,
    pub course: Course,
    pub lessons: Vec<LessonState>,
    pub drill: DrillStats,
    /// Lichess puzzle opening tags for "tactics from this opening".
    pub opening_tags: Vec<String>,
    /// Positions to play on from: the ends of the lessons' lines, and an
    /// imported study's practice chapters.
    pub positions: Vec<PracticePosition>,
}

fn typical_positions(course: &Course) -> Vec<PracticePosition> {
    let learner_white = course.side == Side::White;
    let mut out: Vec<PracticePosition> = course
        .lessons
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let leaf = *l.path.last()?;
            let fen = course.tree.nodes.get(leaf as usize)?.fen.clone();
            let white_win = course.move_at(leaf).and_then(|m| m.white_win)?;
            let win = if learner_white { white_win } else { 100.0 - white_win };
            let goal = if win >= 60.0 { "keep the advantage in 15" } else { "equalize in 15" };
            Some(PracticePosition {
                title: format!("After lesson {}: {}", i + 1, l.title),
                fen,
                goal: goal.into(),
                side: course.side,
                intro: Some(format!(
                    "Play on from the end of lesson {} against the engine. {}",
                    i + 1,
                    crate::study::goals::describe(
                        crate::study::goals::parse(goal).unwrap_or(crate::study::goals::Goal::Equalize { moves: 15 })
                    )
                )),
            })
        })
        .collect();
    out.extend(course.practice.iter().cloned());
    out
}

fn opening_tags(course: &Course) -> Vec<String> {
    let book = OpeningBook::get();
    let mut tags = Vec::new();
    let mut add = |node: u32| {
        if let Some(name) = book.classify(None, &course.tree.uci_moves_to(node)).map(|o| o.name) {
            for t in tactics::opening_tags(&name) {
                if !tags.contains(&t) {
                    tags.push(t);
                }
            }
        }
    };
    if let Some(l) = course.lessons.first().and_then(|l| l.path.last()) {
        add(*l);
    }
    add(course.start);
    tags
}

#[tauri::command]
#[specta::specta]
pub async fn study_course(app: AppHandle, id: i32) -> Result<CourseView> {
    blocking_state(&app, move |state| {
        let conn = state.db.get()?;
        let now = crate::db::now_secs();
        let (course, source) = store::load_course(&conn, id)?;
        store::touch_course(&conn, id, now)?;
        Ok(CourseView {
            id,
            source,
            lessons: store::lesson_states(&conn, id)?,
            drill: drill::stats(&conn, Some(id), now)?,
            opening_tags: opening_tags(&course),
            positions: typical_positions(&course),
            course,
        })
    })
    .await
}

/// A lesson with its words (rewritten by the coach when AI is on).
#[tauri::command]
#[specta::specta]
pub async fn study_lesson(app: AppHandle, state: State<'_, AppState>, course_id: i32, index: u32) -> Result<LessonScript> {
    let pool = state.db.clone();
    let (course, learned) = blocking(move || {
        let conn = pool.get()?;
        let (course, _) = store::load_course(&conn, course_id)?;
        let learned: Vec<u32> =
            store::lesson_states(&conn, course_id)?.into_iter().filter(|l| l.learned_at.is_some()).map(|l| l.idx).collect();
        Ok((course, learned))
    })
    .await?;
    let mut lesson = lesson::build(&course, course_id, index, &learned)?;
    if state.ai_ready().await {
        let coach = state.coach.resolve(&state, None)?;
        let (script, ctx) = lesson::as_script(&lesson, &course, &coach.id);
        let script = super::coach::narrate_public(&state, &coach, script, ctx).await;
        lesson::apply_words(&mut lesson, &script);
    }
    let _ = app;
    Ok(lesson)
}

/// The lesson was gone through: it counts as learned, and its positions
/// join the test. Returns how many test positions were added.
#[tauri::command]
#[specta::specta]
pub async fn study_lesson_done(app: AppHandle, course_id: i32, index: u32, mistakes: u32) -> Result<u32> {
    blocking_state(&app, move |state| {
        let conn = state.db.get()?;
        let now = crate::db::now_secs();
        let (course, _) = store::load_course(&conn, course_id)?;
        store::lesson_done(&conn, course_id, index, mistakes, now)?;
        drill::add_lesson_cards(&conn, course_id, &course, index, now)
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyMoveCheck {
    pub class: MoveClass,
    /// Not an error: playable, though not the course's move.
    pub playable: bool,
    /// The coach shows why it fails, and the course's move instead.
    pub script: Option<CoachScript>,
}

/// A move in a lesson that isn't the course's: is it playable, or does it
/// fail (then the coach shows why, and the course's line instead)?
#[tauri::command]
#[specta::specta]
pub async fn study_check_move(
    state: State<'_, AppState>,
    fen: String,
    played: String,
    last_move: Option<String>,
    course_line: Vec<String>,
) -> Result<StudyMoveCheck> {
    let coach = state.coach.resolve(&state, None)?;
    let mut ctx = MoveContext::from_engine(&state, &coach, &fen, &played).await?;
    ctx.last_move_before = last_move.clone();
    let playable = !ctx.class.is_error();
    let script = if playable {
        None
    } else {
        if !course_line.is_empty() {
            ctx.best_line = course_line;
        }
        let (script, nctx) =
            coach::explain_move_script(new_id("lesson"), &coach, &ctx, &fen, last_move, Student::Mover, &Players::default())?;
        Some(super::coach::narrate_public(&state, &coach, script, nctx).await)
    };
    Ok(StudyMoveCheck { class: ctx.class, playable, script })
}

#[tauri::command]
#[specta::specta]
pub async fn study_due(app: AppHandle, course_id: Option<i32>, limit: u32, new_limit: u32) -> Result<Vec<StudyCard>> {
    blocking_state(&app, move |state| drill::due(&*state.db.get()?, course_id, crate::db::now_secs(), limit, new_limit)).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_grade(app: AppHandle, course_id: i32, key: String, grade: Grade) -> Result<CardState> {
    blocking_state(&app, move |state| drill::grade(&*state.db.get()?, course_id, &key, grade, crate::db::now_secs())).await
}

/// The course as an opening book for "play it out" (`PlaySetup.book`).
#[tauri::command]
#[specta::specta]
pub async fn study_book(app: AppHandle, course_id: i32) -> Result<Vec<BookEntry>> {
    blocking_state(&app, move |state| Ok(store::load_course(&*state.db.get()?, course_id)?.0.book())).await
}

// ---- practice: endgames and typical positions ----

struct LiveJudge<'a> {
    state: &'a AppState,
    coach: CoachDef,
}

impl LiveJudge<'_> {
    async fn cached(&self, key: String, fetch: impl Future<Output = Result<String>>) -> Option<String> {
        let pool = self.state.db.clone();
        let k = key.clone();
        if let Ok(Some(hit)) = blocking(move || cache::get(&*pool.get()?, &k, None, crate::db::now_secs())).await {
            return Some(hit);
        }
        let value = fetch.await.map_err(|e| log::warn!("tablebase: {e}")).ok()?;
        let pool = self.state.db.clone();
        let v = value.clone();
        let _ = blocking(move || cache::put(&*pool.get()?, &key, &v, crate::db::now_secs())).await;
        Some(value)
    }
}

impl practice::Judge for LiveJudge<'_> {
    fn tablebase(&self, fen: &str) -> impl Future<Output = Option<TbPosition>> + Send {
        let fen = fen.to_string();
        async move {
            let key = format!("tablebase|{}", crate::game::session::book_key(&fen));
            let http = self.state.http.clone();
            let f = fen.clone();
            let json = self.cached(key, async move { crate::net::tablebase::probe(&http, &f).await.map(|(_, raw)| raw) }).await?;
            crate::net::tablebase::parse(&json).ok()
        }
    }
    fn tablebase_line(&self, fen: &str) -> impl Future<Output = Vec<String>> + Send {
        let fen = fen.to_string();
        async move {
            let key = format!("tablebase-line|{}", crate::game::session::book_key(&fen));
            let http = self.state.http.clone();
            let f = fen.clone();
            let json = self
                .cached(key, async move {
                    let line = crate::net::tablebase::mainline(&http, &f).await?;
                    Ok(serde_json::to_string(&line.into_iter().map(|(_, san)| san).collect::<Vec<_>>())?)
                })
                .await;
            json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
        }
    }
    fn engine_verdict(&self, fen: &str, played: &str) -> impl Future<Output = Result<MoveContext>> + Send {
        MoveContext::from_engine(self.state, &self.coach, fen, played)
    }
    fn engine_best(&self, fen: &str) -> impl Future<Output = Result<Option<String>>> + Send {
        let fen = fen.to_string();
        async move { Ok(self.state.coach.analyse(self.state, &self.coach, &fen, 1).await?.best_uci().map(str::to_string)) }
    }
}

#[tauri::command]
#[specta::specta]
pub fn study_endgames() -> Vec<EndgameSection> {
    endgames::sections()
}

/// The learner's move in a practice position: judged, answered, and the
/// goal checked. A mistake comes with the coach's demonstration.
#[tauri::command]
#[specta::specta]
pub async fn study_practice_move(state: State<'_, AppState>, request: PracticeRequest) -> Result<PracticeStep> {
    let coach = state.coach.resolve(&state, None)?;
    let judge = LiveJudge { state: &state, coach: coach.clone() };
    let judged = practice::step(&judge, &request).await?;
    let mut step = judged.step;
    if let Some(ctx) = judged.explain {
        let (script, nctx) =
            coach::explain_move_script(new_id("practice"), &coach, &ctx, &request.fen, None, Student::Mover, &Players::default())?;
        step.script = Some(super::coach::narrate_public(&state, &coach, script, nctx).await);
    }
    Ok(step)
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HintMove {
    pub uci: String,
    pub san: String,
}

#[tauri::command]
#[specta::specta]
pub async fn study_practice_hint(state: State<'_, AppState>, fen: String) -> Result<Option<HintMove>> {
    let coach = state.coach.resolve(&state, None)?;
    let judge = LiveJudge { state: &state, coach };
    Ok(practice::best_move(&judge, &fen).await?.map(|(uci, san)| HintMove { uci, san }))
}

#[tauri::command]
#[specta::specta]
pub async fn study_record(app: AppHandle, result: StudyResult) -> Result<()> {
    blocking_state(&app, move |state| store::record_result(&*state.db.get()?, &StudyResult { at: crate::db::now_secs(), ..result })).await
}

#[tauri::command]
#[specta::specta]
pub async fn study_results(app: AppHandle, kind: String) -> Result<Vec<StudyResult>> {
    blocking_state(&app, move |state| store::best_results(&*state.db.get()?, &kind)).await
}

// ---- tactics ----

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TacticThemeView {
    pub theme: TacticTheme,
    /// Puzzles with this theme in the database.
    pub available: u32,
    pub attempts: u32,
    pub solved: u32,
}

#[tauri::command]
#[specta::specta]
pub async fn study_tactic_themes(app: AppHandle) -> Result<Vec<TacticThemeView>> {
    blocking_state(&app, |state| {
        let counts = puzzles::themes(&state.puzzles).unwrap_or_default();
        let stats = tactics::theme_stats(&*state.db.get()?)?;
        Ok(tactics::themes()
            .into_iter()
            .map(|t| {
                let available = counts.iter().find(|c| c.theme == t.id).map_or(0, |c| c.count);
                let s = stats.iter().find(|s| s.theme == t.id);
                TacticThemeView { available, attempts: s.map_or(0, |s| s.attempts), solved: s.map_or(0, |s| s.solved), theme: t }
            })
            .collect())
    })
    .await
}

/// A puzzle for a tactics lesson: a theme near the learner's puzzle rating,
/// optionally from games in an opening (one of its Lichess tags).
#[tauri::command]
#[specta::specta]
pub async fn study_tactic_puzzle(app: AppHandle, theme: Option<String>, opening_tags: Option<Vec<String>>) -> Result<Option<Puzzle>> {
    blocking_state(&app, move |state| {
        let conn = state.db.get()?;
        let rating = puzzles::rating(&conn)?.rating;
        let recent = puzzles::recent_ids(&conn, 300)?;
        match opening_tags.filter(|t| !t.is_empty()) {
            Some(tags) => {
                for tag in tags {
                    if let Some(p) = puzzles::next_matching(&state.puzzles, rating, theme.as_deref(), Some(&tag), &recent)? {
                        return Ok(Some(p));
                    }
                }
                Ok(None)
            }
            None => puzzles::next(&state.puzzles, rating, theme.as_deref(), &recent),
        }
    })
    .await
}

/// The coach demonstrates a theme on a puzzle.
#[tauri::command]
#[specta::specta]
pub async fn study_tactic_demo(app: AppHandle, state: State<'_, AppState>, puzzle_id: String, theme: String) -> Result<CoachScript> {
    let coach = state.coach.resolve(&state, None)?;
    let puzzle = blocking_state(&app, move |state| puzzles::get(&state.puzzles, &puzzle_id)).await?;
    tactics::demo_script(&puzzle, &theme, &coach.id)
}

// ---- Lichess studies ----

/// Import a public Lichess study by its link; returns the new courses.
#[tauri::command]
#[specta::specta]
pub async fn study_import(state: State<'_, AppState>, url: String) -> Result<Vec<i32>> {
    let id = import::study_id(&url).ok_or_else(|| Error::other("That doesn't look like a Lichess study link (lichess.org/study/…)."))?;
    let pgn = import::fetch(&state.http, &id).await?;
    let link = format!("https://lichess.org/study/{id}");
    let courses = import::courses_from_pgn(&pgn, &link, crate::db::now_secs())?;
    let pool = state.db.clone();
    blocking(move || {
        let conn = pool.get()?;
        courses.iter().map(|c| store::save_course(&conn, c, "lichess-study", crate::db::now_secs())).collect()
    })
    .await
}

// ---- overview ----

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyOverview {
    pub courses: Vec<CourseInfo>,
    pub drill: DrillStats,
    pub endgames_total: u32,
    pub endgames_solved: u32,
    pub endgame_stars: u32,
    pub positions: Tally,
    /// Themes tried, weakest first.
    pub themes: Vec<ThemeStat>,
}

#[tauri::command]
#[specta::specta]
pub async fn study_overview(app: AppHandle) -> Result<StudyOverview> {
    blocking_state(&app, |state| {
        let conn = state.db.get()?;
        let now = crate::db::now_secs();
        let endgame_ids: Vec<String> = endgames::sections().into_iter().flat_map(|s| s.positions).map(|p| p.id).collect();
        let results = store::best_results(&conn, "endgame")?;
        let mine: Vec<&StudyResult> = results.iter().filter(|r| endgame_ids.contains(&r.item)).collect();
        let mut themes: Vec<ThemeStat> = tactics::theme_stats(&conn)?.into_iter().filter(|t| t.attempts > 0).collect();
        themes.sort_by(|a, b| (f64::from(a.solved) / f64::from(a.attempts)).total_cmp(&(f64::from(b.solved) / f64::from(b.attempts))));
        Ok(StudyOverview {
            courses: store::list_courses(&conn, now)?,
            drill: drill::stats(&conn, None, now)?,
            endgames_total: endgame_ids.len() as u32,
            endgames_solved: mine.iter().filter(|r| r.success).count() as u32,
            endgame_stars: mine.iter().map(|r| r.stars.unwrap_or(0)).sum(),
            positions: store::tally(&conn, "position")?,
            themes,
        })
    })
    .await
}

// ---- play styles ----

/// The play styles with their units, practice positions and structures.
#[tauri::command]
#[specta::specta]
pub fn study_styles() -> Result<Vec<PlayStyle>> {
    style::styles()
}

/// A style lesson as a coach script, in Grandie's own words.
#[tauri::command]
#[specta::specta]
pub async fn study_style_lesson(state: State<'_, AppState>, style: String, unit: String, lesson: String) -> Result<CoachScript> {
    let coach = state.coach.resolve(&state, None)?;
    style::lesson_script(&style, &unit, &lesson, &coach.id)
}

/// The positional masters and how many of their games the library holds.
#[tauri::command]
#[specta::specta]
pub async fn study_plan_sources(app: AppHandle) -> Result<Vec<PlanSource>> {
    blocking_state(&app, |state| {
        crate::masters::ensure_legends(&state.db)?;
        plans::sources(&*state.db.get()?)
    })
    .await
}

/// A quiet moment from a positional master's game, where the position is
/// still open (the master's side has 25 to 85 % by the engine). `None` when
/// the library has no such games.
#[tauri::command]
#[specta::specta]
pub async fn study_plan_moment(app: AppHandle, state: State<'_, AppState>, exclude: Vec<String>) -> Result<Option<PlanMoment>> {
    let coach = state.coach.resolve(&state, None)?;
    let mut exclude = exclude;
    let mut fallback = None;
    for _ in 0..6 {
        let ex = exclude.clone();
        let Some(moment) = blocking_state(&app, move |state| {
            crate::masters::ensure_legends(&state.db)?;
            plans::pick(&*state.db.get()?, &ex)
        })
        .await?
        else {
            break;
        };
        let an = state.coach.analyse(&state, &coach, &moment.fen, 1).await?;
        let win = if moment.side == Side::White { an.white_win(0) } else { 100.0 - an.white_win(0) };
        if (25.0..=85.0).contains(&win) {
            return Ok(Some(moment));
        }
        exclude.push(moment.id.clone());
        fallback.get_or_insert(moment);
    }
    Ok(fallback)
}

/// Score a guess at the master's move, and explain the master's idea.
#[tauri::command]
#[specta::specta]
pub async fn study_plan_guess(
    state: State<'_, AppState>,
    fen: String,
    guess: String,
    master_move: String,
    master_name: String,
) -> Result<crate::masters::study::GuessResult> {
    let coach = state.coach.resolve(&state, None)?;
    let master = MoveContext::from_engine(&state, &coach, &fen, &master_move).await?;
    let guess_ctx = if guess == master_move { master.clone() } else { MoveContext::from_engine(&state, &coach, &fen, &guess).await? };
    let (mut result, ctx) = crate::masters::study::guess_script(
        format!("plan-{}", chrono::Utc::now().timestamp_millis()),
        &coach,
        &fen,
        &guess_ctx,
        &master,
        &master_name,
    )?;
    let why = plans::explanation(&fen, &master_move, &master_name, &coach.id)?;
    result.script = match (result.script.take(), why) {
        (Some(script), Some(why)) => Some(plans::append(script, why)),
        (Some(script), None) => Some(script),
        (None, why) => why,
    };
    if let Some(script) = result.script.take() {
        let ctx = match ctx {
            Some(mut c) => {
                c.facts["positional"] = plans::facts(&fen, &master_move);
                c.student = "The student made the guess: speak to them as \"you\" and call the guess \"your move\".".into();
                c
            }
            None => crate::coach::narrate::NarrationContext {
                side_to_move: if fen.split(' ').nth(1) == Some("b") { "Black".into() } else { "White".into() },
                phase: "middlegame".into(),
                opening: None,
                facts: serde_json::json!({ "master": master_name, "studentFoundMastersMove": true, "positional": plans::facts(&fen, &master_move) }),
                allowed_moves: vec![result.master_san.clone()],
                student: "The student found the master's move: speak to them as \"you\".".into(),
                teaching: false,
            },
        };
        result.script = Some(super::coach::narrate_public(&state, &coach, script, ctx).await);
    }
    Ok(result)
}
