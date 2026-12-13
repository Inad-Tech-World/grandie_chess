//! Testing what was learned: each position of a learned lesson where the
//! learner must find the move becomes a spaced-repetition card (FSRS, like
//! the repertoire drill).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::course::Course;
use crate::error::{Error, Result};
use crate::training::srs::{review, CardState, Grade};

/// The same shape as the repertoire drill's.
pub use crate::training::repertoire::ExpectedMove;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StudyCard {
    pub course_id: i32,
    pub key: String,
    pub fen: String,
    /// UCI moves from the initial position to the card's position.
    pub line: Vec<String>,
    pub expected: Vec<ExpectedMove>,
    pub lesson: u32,
    pub is_new: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DrillStats {
    pub cards: u32,
    pub due_now: u32,
    pub new_cards: u32,
    /// When the next card falls due (unix seconds), if none is due now.
    pub next_due: Option<f64>,
}

/// Cards for the learner's moves of a lesson; returns how many were new.
pub fn add_lesson_cards(conn: &Connection, course_id: i32, course: &Course, index: u32, now: i64) -> Result<u32> {
    let lesson = course.lessons.get(index as usize).ok_or_else(|| Error::NotFound("That lesson isn't in the course.".into()))?;
    let mut added = 0;
    for node in &lesson.path {
        let Some(mv) = course.move_at(*node).filter(|m| m.by_learner) else { continue };
        let parent = course.tree.nodes[*node as usize].parent.unwrap_or(0);
        let pos = course.tree.position(parent)?;
        let key = (crate::game::position::hash_of(&pos) as i64).to_string();
        let expected: Vec<ExpectedMove> = course
            .moves_after(parent)
            .into_iter()
            .filter(|m| m.by_learner)
            .map(|m| ExpectedMove { uci: m.uci.clone(), san: m.san.clone() })
            .collect();
        let expected = if expected.is_empty() { vec![ExpectedMove { uci: mv.uci.clone(), san: mv.san.clone() }] } else { expected };
        let line = course.tree.uci_moves_to(parent).join(" ");
        let card = CardState::new(now);
        added += conn.execute(
            "INSERT OR IGNORE INTO study_cards (course_id, key, fen, line, expected, lesson, due) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![course_id, key, crate::game::position::fen_of(&pos), line, serde_json::to_string(&expected)?, index, card.due],
        )? as u32;
    }
    Ok(added)
}

fn item(row: &rusqlite::Row) -> rusqlite::Result<(StudyCard, String)> {
    let line: String = row.get(3)?;
    let expected: String = row.get(4)?;
    Ok((
        StudyCard {
            course_id: row.get(0)?,
            key: row.get(1)?,
            fen: row.get(2)?,
            line: line.split_whitespace().map(str::to_string).collect(),
            expected: vec![],
            lesson: row.get(5)?,
            is_new: row.get::<_, i64>(6)? == 0,
        },
        expected,
    ))
}

/// Cards to test now: those due first, then up to `new_limit` new ones (in
/// lesson order), `limit` in all. All courses when `course_id` is `None`.
pub fn due(conn: &Connection, course_id: Option<i32>, now: i64, limit: u32, new_limit: u32) -> Result<Vec<StudyCard>> {
    let fetch = |sql: &str, n: u32| -> Result<Vec<StudyCard>> {
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params![course_id, now as f64, n], item)?;
        let mut items = Vec::new();
        for row in rows {
            let (mut it, expected) = row?;
            it.expected = serde_json::from_str(&expected)?;
            items.push(it);
        }
        Ok(items)
    };
    let mut out = fetch(
        "SELECT course_id, key, fen, line, expected, lesson, state FROM study_cards
         WHERE (?1 IS NULL OR course_id = ?1) AND state != 0 AND due <= ?2 ORDER BY due LIMIT ?3",
        limit,
    )?;
    let room = limit.saturating_sub(out.len() as u32).min(new_limit);
    if room > 0 {
        out.extend(fetch(
            "SELECT course_id, key, fen, line, expected, lesson, state FROM study_cards
             WHERE (?1 IS NULL OR course_id = ?1) AND state = 0 AND due <= ?2 ORDER BY lesson, length(line) LIMIT ?3",
            room,
        )?);
    }
    Ok(out)
}

pub fn grade(conn: &Connection, course_id: i32, key: &str, g: Grade, now: i64) -> Result<CardState> {
    let card: Option<CardState> = conn
        .query_row(
            "SELECT due, stability, difficulty, elapsed_days, scheduled_days, reps, lapses, state, last_review
             FROM study_cards WHERE course_id = ?1 AND key = ?2",
            params![course_id, key],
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
    let card = card.ok_or_else(|| Error::NotFound("That test position isn't in the course any more.".into()))?;
    let next = review(card, g, now);
    conn.execute(
        "UPDATE study_cards SET due = ?3, stability = ?4, difficulty = ?5, elapsed_days = ?6, scheduled_days = ?7,
            reps = ?8, lapses = ?9, state = ?10, last_review = ?11 WHERE course_id = ?1 AND key = ?2",
        params![
            course_id,
            key,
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
    Ok(next)
}

pub fn stats(conn: &Connection, course_id: Option<i32>, now: i64) -> Result<DrillStats> {
    Ok(conn.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(CASE WHEN state != 0 AND due <= ?2 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN state = 0 THEN 1 ELSE 0 END), 0),
                MIN(CASE WHEN state != 0 AND due > ?2 THEN due END)
         FROM study_cards WHERE (?1 IS NULL OR course_id = ?1)",
        params![course_id, now as f64],
        |r| Ok(DrillStats { cards: r.get(0)?, due_now: r.get(1)?, new_cards: r.get(2)?, next_due: r.get(3)? }),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::position::Side;
    use crate::study::course::{build, tests::caro_fake, CourseSpec};

    #[tokio::test]
    async fn learned_lessons_become_cards_that_come_back_later() {
        let spec = CourseSpec {
            name: "Caro-Kann Defence".into(),
            opening_id: None,
            side: Side::Black,
            root: crate::study::catalog::uci_moves("e4 c6").unwrap(),
            plan: vec![],
            ratings: vec![1600],
        };
        let course = build(&caro_fake(), &spec, 0).await.unwrap();
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let id = crate::study::store::save_course(&conn, &course, "explorer", 0).unwrap();
        let t0 = 1_800_000_000;
        // Lesson 1 (2.d4 d5 3.e5 Bf5): two positions to find a move in.
        assert_eq!(add_lesson_cards(&conn, id, &course, 0, t0).unwrap(), 2);
        assert_eq!(add_lesson_cards(&conn, id, &course, 0, t0).unwrap(), 0, "no duplicates");
        let items = due(&conn, Some(id), t0, 10, 10).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.is_new));
        // The first card: after 1.e4 c6 2.d4, Black plays ...d5.
        assert_eq!(items[0].line, vec!["e2e4", "c7c6", "d2d4"]);
        assert_eq!(items[0].expected[0].san, "d5");
        grade(&conn, id, &items[0].key, Grade::Good, t0).unwrap();
        let s = stats(&conn, Some(id), t0).unwrap();
        assert_eq!((s.cards, s.new_cards, s.due_now), (2, 1, 0));
        assert!(s.next_due.unwrap() > t0 as f64);
        // A day later the graded card is due again, at the head of the queue.
        let later = due(&conn, Some(id), t0 + 30 * 86_400, 10, 0).unwrap();
        assert_eq!(later.len(), 1);
        assert!(!later[0].is_new);
    }
}
