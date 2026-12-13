//! Courses, lesson progress and practice results in the database.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use specta::Type;

use super::course::Course;
use crate::error::{Error, Result};
use crate::game::position::Side;

fn pack<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(zstd::encode_all(serde_json::to_vec(value)?.as_slice(), 3)?)
}

fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(&zstd::decode_all(bytes)?)?)
}

fn side_text(side: Side) -> &'static str {
    match side {
        Side::White => "white",
        Side::Black => "black",
    }
}

/// A course in the library list.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CourseInfo {
    pub id: i32,
    pub opening_id: Option<String>,
    pub name: String,
    pub side: Side,
    pub source: String,
    pub lessons: u32,
    pub learned: u32,
    /// Test positions due now, and not yet seen.
    pub due: u32,
    pub new_cards: u32,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    #[specta(type = Option<specta_typescript::Number>)]
    pub opened_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LessonState {
    pub idx: u32,
    #[specta(type = Option<specta_typescript::Number>)]
    pub learned_at: Option<i64>,
    pub best_mistakes: Option<u32>,
}

pub fn save_course(conn: &Connection, course: &Course, source: &str, now: i64) -> Result<i32> {
    conn.execute(
        "INSERT INTO study_courses (opening_id, name, side, source, content, version, created_at, opened_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![course.opening_id, course.name, side_text(course.side), source, pack(course)?, course.version, now],
    )?;
    Ok(conn.last_insert_rowid() as i32)
}

/// Put a rebuilt course in place of the old one. Lessons learned are kept
/// by index; test cards are kept (positions are the same or fall away).
pub fn replace_course(conn: &Connection, id: i32, course: &Course) -> Result<()> {
    let n =
        conn.execute("UPDATE study_courses SET content = ?2, version = ?3 WHERE id = ?1", params![id, pack(course)?, course.version])?;
    if n == 0 {
        return Err(Error::NotFound("That course isn't in your library any more.".into()));
    }
    Ok(())
}

pub fn load_course(conn: &Connection, id: i32) -> Result<(Course, String)> {
    let row: Option<(Vec<u8>, String)> = conn
        .query_row("SELECT content, source FROM study_courses WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let (bytes, source) = row.ok_or_else(|| Error::NotFound("That course isn't in your library any more.".into()))?;
    Ok((unpack(&bytes)?, source))
}

pub fn touch_course(conn: &Connection, id: i32, now: i64) -> Result<()> {
    conn.execute("UPDATE study_courses SET opened_at = ?2 WHERE id = ?1", params![id, now])?;
    Ok(())
}

pub fn delete_course(conn: &Connection, id: i32) -> Result<()> {
    conn.execute("DELETE FROM study_courses WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn find_course(conn: &Connection, opening_id: &str, side: Side) -> Result<Option<i32>> {
    Ok(conn
        .query_row(
            "SELECT id FROM study_courses WHERE opening_id = ?1 AND side = ?2 ORDER BY id DESC LIMIT 1",
            params![opening_id, side_text(side)],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn list_courses(conn: &Connection, now: i64) -> Result<Vec<CourseInfo>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.opening_id, c.name, c.side, c.source, c.content, c.created_at, c.opened_at,
                (SELECT COUNT(*) FROM study_lessons l WHERE l.course_id = c.id AND l.learned_at IS NOT NULL),
                (SELECT COUNT(*) FROM study_cards k WHERE k.course_id = c.id AND k.state != 0 AND k.due <= ?1),
                (SELECT COUNT(*) FROM study_cards k WHERE k.course_id = c.id AND k.state = 0)
         FROM study_courses c ORDER BY COALESCE(c.opened_at, c.created_at) DESC",
    )?;
    let rows = stmt.query_map(params![now as f64], |r| {
        Ok((
            r.get::<_, i32>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Vec<u8>>(5)?,
            r.get::<_, i64>(6)?,
            r.get::<_, Option<i64>>(7)?,
            r.get::<_, u32>(8)?,
            r.get::<_, u32>(9)?,
            r.get::<_, u32>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, opening_id, name, side, source, content, created_at, opened_at, learned, due, new_cards) = row?;
        let lessons = unpack::<Course>(&content).map(|c| c.lessons.len() as u32).unwrap_or(0);
        out.push(CourseInfo {
            id,
            opening_id,
            name,
            side: if side == "black" { Side::Black } else { Side::White },
            source,
            lessons,
            learned,
            due,
            new_cards,
            created_at,
            opened_at,
        });
    }
    Ok(out)
}

pub fn lesson_states(conn: &Connection, course_id: i32) -> Result<Vec<LessonState>> {
    let mut stmt = conn.prepare("SELECT idx, learned_at, best_mistakes FROM study_lessons WHERE course_id = ?1 ORDER BY idx")?;
    let rows =
        stmt.query_map(params![course_id], |r| Ok(LessonState { idx: r.get(0)?, learned_at: r.get(1)?, best_mistakes: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn lesson_done(conn: &Connection, course_id: i32, idx: u32, mistakes: u32, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO study_lessons (course_id, idx, learned_at, best_mistakes) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (course_id, idx) DO UPDATE SET
            learned_at = COALESCE(study_lessons.learned_at, excluded.learned_at),
            best_mistakes = MIN(COALESCE(study_lessons.best_mistakes, excluded.best_mistakes), excluded.best_mistakes)",
        params![course_id, idx, now, mistakes],
    )?;
    Ok(())
}

/// One finished practice: an endgame, a typical position, a tactics lesson
/// or a played-out game.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyResult {
    pub kind: String,
    pub item: String,
    pub success: bool,
    pub stars: Option<u32>,
    pub moves: Option<u32>,
    pub hints: Option<u32>,
    #[specta(type = specta_typescript::Number)]
    pub at: i64,
}

pub fn record_result(conn: &Connection, r: &StudyResult) -> Result<()> {
    conn.execute(
        "INSERT INTO study_results (kind, item, success, stars, moves, hints, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![r.kind, r.item, r.success, r.stars, r.moves, r.hints, r.at],
    )?;
    Ok(())
}

/// The best result per item of a kind (most stars, then the latest).
pub fn best_results(conn: &Connection, kind: &str) -> Result<Vec<StudyResult>> {
    let mut stmt = conn.prepare(
        "SELECT kind, item, MAX(success), MAX(COALESCE(stars, 0)), MIN(moves), MIN(hints), MAX(at)
         FROM study_results WHERE kind = ?1 GROUP BY item",
    )?;
    let rows = stmt.query_map(params![kind], |r| {
        Ok(StudyResult {
            kind: r.get(0)?,
            item: r.get(1)?,
            success: r.get::<_, i64>(2)? != 0,
            stars: r.get::<_, Option<u32>>(3)?,
            moves: r.get(4)?,
            hints: r.get(5)?,
            at: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// How many results of a kind were recorded, and how many succeeded.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Tally {
    pub tries: u32,
    pub successes: u32,
}

pub fn tally(conn: &Connection, kind: &str) -> Result<Tally> {
    Ok(conn.query_row("SELECT COUNT(*), COALESCE(SUM(success), 0) FROM study_results WHERE kind = ?1", params![kind], |r| {
        Ok(Tally { tries: r.get(0)?, successes: r.get(1)? })
    })?)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn tiny_course() -> Course {
        let mut tree = crate::game::tree::GameTree::new(None).unwrap();
        let start = tree.add_move(0, "e2e4").unwrap();
        let reply = tree.add_move(start, "c7c6").unwrap();
        Course {
            version: super::super::course::COURSE_VERSION,
            name: "Test".into(),
            opening_id: Some("test".into()),
            side: Side::White,
            tree,
            start,
            moves: vec![],
            lessons: vec![super::super::course::Lesson { title: "One".into(), path: vec![reply], reach: 1.0 }],
            ratings: vec![1600],
            since: 2015,
            built_at: 0,
            practice: vec![],
            source_url: None,
        }
    }

    #[test]
    fn courses_and_lessons_are_kept() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let id = save_course(&conn, &tiny_course(), "explorer", 10).unwrap();
        assert_eq!(find_course(&conn, "test", Side::White).unwrap(), Some(id));
        assert_eq!(find_course(&conn, "test", Side::Black).unwrap(), None);
        let (course, source) = load_course(&conn, id).unwrap();
        assert_eq!((course.name.as_str(), source.as_str()), ("Test", "explorer"));
        lesson_done(&conn, id, 0, 3, 20).unwrap();
        lesson_done(&conn, id, 0, 1, 30).unwrap();
        let states = lesson_states(&conn, id).unwrap();
        assert_eq!((states[0].learned_at, states[0].best_mistakes), (Some(20), Some(1)));
        let list = list_courses(&conn, 40).unwrap();
        assert_eq!((list[0].lessons, list[0].learned), (1, 1));
        delete_course(&conn, id).unwrap();
        assert!(list_courses(&conn, 40).unwrap().is_empty());
        assert!(lesson_states(&conn, id).unwrap().is_empty(), "lessons go with the course");
    }

    #[test]
    fn results_keep_the_best_per_item() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        for (success, stars, at) in [(false, None, 1), (true, Some(2), 2), (true, Some(3), 3), (true, Some(1), 4)] {
            record_result(
                &conn,
                &StudyResult { kind: "endgame".into(), item: "lucena".into(), success, stars, moves: Some(9), hints: Some(0), at },
            )
            .unwrap();
        }
        let best = best_results(&conn, "endgame").unwrap();
        assert_eq!((best.len(), best[0].success, best[0].stars), (1, true, Some(3)));
        assert_eq!(tally(&conn, "endgame").unwrap().tries, 4);
    }
}
