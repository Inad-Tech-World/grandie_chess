//! Woodpecker cycles (after Smith and Tikkanen's Woodpecker Method): a fixed
//! set of fairly easy puzzles, solved again and again, each cycle in half
//! the time of the one before, until the patterns are reflexes. Cycles are
//! unrated: repeats would only inflate the puzzle rating.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::puzzles::{self, Puzzle};
use crate::db::DbPool;
use crate::error::{Error, Result};

/// The set sizes offered.
pub const SIZES: &[u32] = &[50, 100, 200];
/// Puzzles this far below the user's rating: the method wants patterns
/// seen fast, not long calculation.
pub const RATING_OFFSET: f64 = 200.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CycleSummary {
    pub cycle: u32,
    pub attempted: u32,
    pub solved: u32,
    /// Time spent solving, without the pauses between puzzles.
    pub ms: f64,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WoodpeckerSet {
    pub id: i32,
    pub name: String,
    pub patterns: Vec<String>,
    pub size: u32,
    #[specta(type = specta_typescript::Number)]
    pub created_at: i64,
    /// The cycle in progress (or about to start), from 1.
    pub cycle: u32,
    /// Puzzles done in that cycle: the next one's index.
    pub position: u32,
    /// Half the previous cycle's time, from the second cycle on.
    pub target_ms: Option<f64>,
    pub cycles: Vec<CycleSummary>,
}

/// Build a set from `patterns` (taken in turn), avoiding recently seen
/// puzzles.
pub fn create(conn: &Connection, pool: &DbPool, name: &str, patterns: &[String], size: u32, now: i64) -> Result<WoodpeckerSet> {
    if patterns.is_empty() {
        return Err(Error::other("Choose at least one pattern for the set."));
    }
    let rating = puzzles::rating(conn)?.rating - RATING_OFFSET;
    let mut exclude = puzzles::recent_ids(conn, 300)?;
    let mut ids = Vec::new();
    for i in 0..size as usize {
        let theme = patterns[i % patterns.len()].as_str();
        if let Some(p) = puzzles::next(pool, rating, Some(theme), &exclude)? {
            exclude.push(p.id.clone());
            ids.push(p.id);
        }
    }
    if ids.is_empty() {
        return Err(Error::other("No puzzles were found for these patterns. Is the puzzle database downloaded?"));
    }
    conn.execute(
        "INSERT INTO woodpecker_sets (name, patterns, puzzle_ids, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![name, patterns.join(" "), ids.join(" "), now],
    )?;
    get(conn, conn.last_insert_rowid() as i32)
}

/// The cycles from the attempts (cycle, solved, ms), and where the set stands.
fn summarise(size: u32, attempts: &[(u32, bool, u32)]) -> (Vec<CycleSummary>, u32, u32, Option<f64>) {
    let mut cycles: Vec<CycleSummary> = Vec::new();
    for &(cycle, solved, ms) in attempts {
        if cycles.last().is_none_or(|c| c.cycle != cycle) {
            cycles.push(CycleSummary { cycle, attempted: 0, solved: 0, ms: 0.0, complete: false });
        }
        let c = cycles.last_mut().expect("just pushed");
        c.attempted += 1;
        c.solved += u32::from(solved);
        c.ms += f64::from(ms);
    }
    for c in &mut cycles {
        c.complete = c.attempted >= size;
    }
    let (cycle, position) = match cycles.last() {
        None => (1, 0),
        Some(c) if c.complete => (c.cycle + 1, 0),
        Some(c) => (c.cycle, c.attempted),
    };
    let target = cycles.iter().find(|c| c.cycle + 1 == cycle && c.complete).map(|c| c.ms / 2.0);
    (cycles, cycle, position, target)
}

pub fn get(conn: &Connection, id: i32) -> Result<WoodpeckerSet> {
    let (name, patterns, ids, created_at): (String, String, String, i64) = conn
        .query_row("SELECT name, patterns, puzzle_ids, created_at FROM woodpecker_sets WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .map_err(|_| Error::NotFound(format!("Woodpecker set {id}")))?;
    let size = ids.split_whitespace().count() as u32;
    let mut stmt = conn.prepare("SELECT cycle, solved, ms FROM woodpecker_attempts WHERE set_id = ?1 ORDER BY cycle, idx")?;
    let attempts = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let (cycles, cycle, position, target_ms) = summarise(size, &attempts);
    Ok(WoodpeckerSet {
        id,
        name,
        patterns: patterns.split_whitespace().map(String::from).collect(),
        size,
        created_at,
        cycle,
        position,
        target_ms,
        cycles,
    })
}

pub fn list(conn: &Connection) -> Result<Vec<WoodpeckerSet>> {
    let mut stmt = conn.prepare("SELECT id FROM woodpecker_sets ORDER BY created_at DESC, id DESC")?;
    let ids = stmt.query_map([], |r| r.get::<_, i32>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter().map(|id| get(conn, id)).collect()
}

/// The set's puzzle at `idx`.
pub fn puzzle_id(conn: &Connection, id: i32, idx: u32) -> Result<Option<String>> {
    let ids: String = conn.query_row("SELECT puzzle_ids FROM woodpecker_sets WHERE id = ?1", [id], |r| r.get(0))?;
    Ok(ids.split_whitespace().nth(idx as usize).map(String::from))
}

/// Record the attempt at the set's current position.
pub fn record(conn: &Connection, set_id: i32, puzzle: &Puzzle, solved: bool, ms: u32, now: i64) -> Result<WoodpeckerSet> {
    let set = get(conn, set_id)?;
    if puzzle_id(conn, set_id, set.position)?.as_deref() != Some(puzzle.id.as_str()) {
        return Err(Error::other("That puzzle isn't the next one of the set."));
    }
    conn.execute(
        "INSERT OR REPLACE INTO woodpecker_attempts (set_id, cycle, idx, puzzle_id, themes, solved, ms, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![set_id, set.cycle, set.position, puzzle.id, puzzle.themes.join(" "), solved, ms, now],
    )?;
    get(conn, set_id)
}

pub fn delete(conn: &Connection, id: i32) -> Result<()> {
    conn.execute("DELETE FROM woodpecker_sets WHERE id = ?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_halve_the_time_of_the_last_one() {
        let (cycles, cycle, position, target) = summarise(3, &[]);
        assert!(cycles.is_empty());
        assert_eq!((cycle, position, target), (1, 0, None));
        let first = [(1, true, 10_000), (1, false, 20_000), (1, true, 30_000)];
        let (cycles, cycle, position, target) = summarise(3, &first);
        assert_eq!(cycles, vec![CycleSummary { cycle: 1, attempted: 3, solved: 2, ms: 60_000.0, complete: true }]);
        assert_eq!((cycle, position, target), (2, 0, Some(30_000.0)));
        let mut more = first.to_vec();
        more.push((2, true, 5_000));
        let (_, cycle, position, target) = summarise(3, &more);
        assert_eq!((cycle, position, target), (2, 1, Some(30_000.0)), "the target stays while the cycle runs");
    }

    #[test]
    fn a_set_is_built_and_worked_through() {
        let dir = tempfile::tempdir().unwrap();
        let pool = puzzles::open(&dir.path().join("p.db")).unwrap();
        {
            let c = pool.get().unwrap();
            for i in 0..6 {
                c.execute(
                    "INSERT INTO puzzles (id, fen, moves, rating, deviation, popularity, plays, themes) VALUES (?1, ?2, 'e2e4 e7e5', 1300, 75, 90, 100, ?3)",
                    params![format!("p{i}"), crate::game::position::START_FEN, if i % 2 == 0 { " fork " } else { " pin " }],
                )
                .unwrap();
            }
        }
        let main = crate::db::open_memory().unwrap();
        let conn = main.get().unwrap();
        let set = create(&conn, &pool, "Forks and pins", &["fork".into(), "pin".into()], 4, 100).unwrap();
        assert_eq!((set.size, set.cycle, set.position), (4, 1, 0));
        for k in 0..4 {
            let id = puzzle_id(&conn, set.id, k).unwrap().unwrap();
            let p = puzzles::get(&pool, &id).unwrap();
            let wrong = puzzles::get(&pool, &puzzle_id(&conn, set.id, (k + 1) % 4).unwrap().unwrap()).unwrap();
            assert!(record(&conn, set.id, &wrong, true, 1_000, 200).is_err(), "only the next puzzle counts");
            let now = record(&conn, set.id, &p, k != 2, 4_000, 200).unwrap();
            assert_eq!(now.position, (k + 1) % 4);
        }
        let set = get(&conn, set.id).unwrap();
        assert_eq!((set.cycle, set.target_ms), (2, Some(8_000.0)));
        assert_eq!(set.cycles[0].solved, 3);
        assert_eq!(list(&conn).unwrap().len(), 1);
        delete(&conn, set.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
    }
}
