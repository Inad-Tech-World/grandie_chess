//! Answers from Lichess (explorer, tablebase) kept in the database, so a
//! course or an endgame fetched once works offline and Lichess isn't asked
//! twice.

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::Result;

/// The cached answer for `key`, if any (and not older than `max_age` seconds).
pub fn get(conn: &Connection, key: &str, max_age: Option<i64>, now: i64) -> Result<Option<String>> {
    let row: Option<(String, i64)> = conn
        .query_row("SELECT value, fetched_at FROM net_cache WHERE key = ?1", params![key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(row.filter(|(_, at)| max_age.is_none_or(|age| now - at <= age)).map(|(v, _)| v))
}

pub fn put(conn: &Connection, key: &str, value: &str, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO net_cache (key, value, fetched_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value, fetched_at = excluded.fetched_at",
        params![key, value, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_kept_and_expire() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        assert_eq!(get(&conn, "k", None, 100).unwrap(), None);
        put(&conn, "k", "v1", 100).unwrap();
        put(&conn, "k", "v2", 200).unwrap();
        assert_eq!(get(&conn, "k", None, 1_000_000).unwrap().as_deref(), Some("v2"));
        assert_eq!(get(&conn, "k", Some(50), 300).unwrap(), None);
    }
}
