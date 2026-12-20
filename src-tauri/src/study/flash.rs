//! Flash memory: a position from a master game is shown for a few seconds,
//! then rebuilt from memory on an empty board. Chase and Simon found that
//! masters recall real positions far better than weaker players, but random
//! ones hardly better: they remember chunks (a castled king, a pawn chain),
//! not single pieces. Rebuilding real positions trains those chunks.
//!
//! Four levels by the number of pieces; three good rounds in a row move up
//! a level, two poor ones move down.

use rand::seq::IndexedRandom;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use shakmaty::Position;
use specta::Type;

use crate::db::DbPool;
use crate::error::Result;
use crate::game::position::{fen_of, parse_fen, parse_uci, START_FEN};
use crate::training::puzzles;

/// Pieces on the board (kings included) per level, 1 to 4.
pub const LEVELS: [(u32, u32); 4] = [(3, 10), (11, 16), (17, 24), (25, 32)];
/// A round this good counts towards the next level...
const UP_ACCURACY: f64 = 0.9;
const UP_ROUNDS: usize = 3;
/// ...and this poor towards the one below.
const DOWN_ACCURACY: f64 = 0.5;
const DOWN_ROUNDS: usize = 2;
/// With fewer master games in the library, positions come from puzzles
/// (taken from real games too).
const MIN_MASTER_GAMES: u32 = 200;
const GAMES_PER_PICK: u32 = 30;

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FlashPosition {
    /// "game:ply" or "puzzle:id", to avoid showing it twice.
    pub id: String,
    pub fen: String,
    pub pieces: u32,
    pub level: u32,
    /// Where it comes from, in words ("Karpov – Kasparov, 1985").
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FlashScore {
    /// Pieces put on the right square.
    pub correct: u32,
    /// Pieces put where the position had another piece or none.
    pub wrong: u32,
    /// Pieces of the position left off the board.
    pub missed: u32,
    /// 0..1: right pieces over the position's pieces plus extra ones.
    pub accuracy: f64,
}

/// The 64 squares of a board FEN (its first field), a8 first, '.' empty.
fn squares(board: &str) -> Vec<char> {
    let board = board.split_whitespace().next().unwrap_or_default();
    let mut out = Vec::with_capacity(64);
    for row in board.split('/') {
        for c in row.chars() {
            match c.to_digit(10) {
                Some(n) => out.extend(std::iter::repeat_n('.', n as usize)),
                None => out.push(c),
            }
        }
    }
    out.resize(64, '.');
    out
}

/// Compare the rebuilt board with the position (both FENs or board FENs).
pub fn score(actual: &str, guess: &str) -> FlashScore {
    let (a, g) = (squares(actual), squares(guess));
    let (mut correct, mut wrong, mut missed, mut extra) = (0, 0, 0, 0);
    for (x, y) in a.iter().zip(g.iter()) {
        match (*x, *y) {
            ('.', '.') => {}
            (x, y) if x == y => correct += 1,
            ('.', _) => {
                wrong += 1;
                extra += 1;
            }
            (_, '.') => missed += 1,
            _ => wrong += 1,
        }
    }
    let pieces = a.iter().filter(|c| **c != '.').count() as u32;
    FlashScore { correct, wrong, missed, accuracy: f64::from(correct) / f64::from((pieces + extra).max(1)) }
}

pub fn pieces(fen: &str) -> u32 {
    squares(fen).iter().filter(|c| **c != '.').count() as u32
}

/// The level a piece count belongs to.
pub fn level_of(pieces: u32) -> u32 {
    LEVELS.iter().position(|(lo, hi)| (*lo..=*hi).contains(&pieces)).map_or(4, |i| i as u32 + 1)
}

/// The level after a history of (level, accuracy), oldest first.
pub fn current_level(rounds: &[(u32, f64)]) -> u32 {
    let mut level = 1u32;
    let (mut good, mut poor) = (0usize, 0usize);
    for &(at, accuracy) in rounds {
        if at != level {
            // Rounds played at another level (chosen by hand) don't move it.
            continue;
        }
        if accuracy >= UP_ACCURACY {
            good += 1;
            poor = 0;
        } else if accuracy < DOWN_ACCURACY {
            poor += 1;
            good = 0;
        } else {
            good = 0;
            poor = 0;
        }
        if good >= UP_ROUNDS && level < LEVELS.len() as u32 {
            level += 1;
            good = 0;
        } else if poor >= DOWN_ROUNDS && level > 1 {
            level -= 1;
            poor = 0;
        }
    }
    level
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FlashStats {
    pub level: u32,
    pub rounds: u32,
    /// The best accuracy at each level, 1 to 4.
    pub best: Vec<Option<f64>>,
    /// The latest accuracies, oldest first.
    pub recent: Vec<f64>,
}

fn history(conn: &Connection) -> Result<Vec<(u32, f64)>> {
    let mut stmt = conn.prepare("SELECT level, correct, wrong, missed, pieces FROM flash_rounds ORDER BY at, id")?;
    let rows = stmt
        .query_map([], |r| {
            let (level, correct, wrong, missed, pieces): (u32, u32, u32, u32, u32) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            // Extra pieces are the wrong ones beyond the position's own.
            let extra = (correct + wrong + missed).saturating_sub(pieces);
            Ok((level, f64::from(correct) / f64::from((pieces + extra).max(1))))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn stats(conn: &Connection) -> Result<FlashStats> {
    let rounds = history(conn)?;
    let mut best = vec![None; LEVELS.len()];
    for &(level, acc) in &rounds {
        let slot: &mut Option<f64> = &mut best[(level.clamp(1, 4) - 1) as usize];
        *slot = Some(slot.map_or(acc, |b: f64| b.max(acc)));
    }
    Ok(FlashStats {
        level: current_level(&rounds),
        rounds: rounds.len() as u32,
        best,
        recent: rounds.iter().rev().take(10).rev().map(|r| r.1).collect(),
    })
}

pub fn record(conn: &Connection, level: u32, fen: &str, guess: &str, seconds: u32, source: &str, now: i64) -> Result<FlashScore> {
    let s = score(fen, guess);
    conn.execute(
        "INSERT INTO flash_rounds (level, pieces, seconds, correct, wrong, missed, source, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![level, pieces(fen), seconds, s.correct, s.wrong, s.missed, source, now],
    )?;
    Ok(s)
}

fn game_title(white: &str, black: &str, year: Option<i64>) -> String {
    let short = |n: &str| n.split(',').next().unwrap_or(n).trim().to_string();
    match year {
        Some(y) => format!("{} – {}, {y}", short(white), short(black)),
        None => format!("{} – {}", short(white), short(black)),
    }
}

fn master_games(conn: &Connection) -> Result<u32> {
    Ok(conn.query_row("SELECT COUNT(*) FROM games WHERE collection = 'masters'", [], |r| r.get(0))?)
}

/// A random position at `level` from the master games, or from puzzles
/// when the library has few master games.
pub fn pick(conn: &Connection, puzzles_db: &DbPool, level: u32, exclude: &[String]) -> Result<Option<FlashPosition>> {
    let (lo, hi) = LEVELS[(level.clamp(1, 4) - 1) as usize];
    if master_games(conn)? >= MIN_MASTER_GAMES {
        if let Some(p) = from_masters(conn, level, lo, hi, exclude)? {
            return Ok(Some(p));
        }
    }
    if let Some(p) = from_puzzles(puzzles_db, level, lo, hi, exclude)? {
        return Ok(Some(p));
    }
    from_masters(conn, level, lo, hi, exclude)
}

fn from_masters(conn: &Connection, level: u32, lo: u32, hi: u32, exclude: &[String]) -> Result<Option<FlashPosition>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, COALESCE(start_fen, ''), moves, COALESCE(white, '?'), COALESCE(black, '?'), year
         FROM games WHERE collection = 'masters' ORDER BY random() LIMIT {GAMES_PER_PICK}"
    ))?;
    let games = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<i64>>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut rng = rand::rng();
    for (id, start, moves, white, black, year) in games {
        let Ok(mut pos) = parse_fen(if start.is_empty() { START_FEN } else { &start }) else { continue };
        let mut candidates = Vec::new();
        for (ply, uci) in moves.split_whitespace().enumerate() {
            let Ok(m) = parse_uci(&pos, uci) else { break };
            pos.play_unchecked(m);
            let n = pos.board().occupied().count() as u32;
            let key = format!("{id}:{}", ply + 1);
            // Not straight out of the opening, and not mid-capture.
            if ply >= 16 && (lo..=hi).contains(&n) && !m.is_capture() && !pos.is_check() && !exclude.contains(&key) {
                candidates.push((key, fen_of(&pos), n));
            }
        }
        if let Some((key, fen, n)) = candidates.choose(&mut rng).cloned() {
            return Ok(Some(FlashPosition { id: key, fen, pieces: n, level, source: game_title(&white, &black, year) }));
        }
    }
    Ok(None)
}

fn from_puzzles(pool: &DbPool, level: u32, lo: u32, hi: u32, exclude: &[String]) -> Result<Option<FlashPosition>> {
    let theme = if level <= 2 { "endgame" } else { "middlegame" };
    let mut seen: Vec<String> = exclude.iter().filter_map(|e| e.strip_prefix("puzzle:").map(String::from)).collect();
    for _ in 0..40 {
        let rating = rand::random_range(1200.0..2200.0);
        let Some(p) = puzzles::next(pool, rating, Some(theme), &seen)? else { return Ok(None) };
        seen.push(p.id.clone());
        let n = pieces(&p.fen);
        if (lo..=hi).contains(&n) {
            let master = p.themes.iter().any(|t| t == "master" || t == "masterVsMaster");
            return Ok(Some(FlashPosition {
                id: format!("puzzle:{}", p.id),
                fen: p.fen,
                pieces: n,
                level,
                source: if master { "A game between titled players".into() } else { "An online game".into() },
            }));
        }
    }
    Ok(None)
}

/// A master game for tests.
#[cfg(test)]
pub fn add_master_game(conn: &Connection, white: &str, black: &str, year: i64, moves: &str) {
    conn.execute(
        "INSERT INTO games (source, source_id, white, black, year, ply_count, moves, pgn, imported_at, collection)
         VALUES ('test', ?1, ?2, ?3, ?4, ?5, ?6, '', 0, 'masters')",
        params![format!("{white}-{black}-{year}-{}", moves.len()), white, black, year, moves.split_whitespace().count() as i64, moves],
    )
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_count_right_wrong_and_missed_pieces() {
        let start = START_FEN;
        let s = score(start, "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR");
        assert_eq!((s.correct, s.wrong, s.missed, s.accuracy), (32, 0, 0, 1.0));
        // Knights and bishops swapped on one side, a pawn forgotten, and an
        // extra queen on an empty square.
        let s = score(start, "rbnqknbr/pppppppp/8/8/3Q4/8/PPPPPPP1/RNBQKBNR");
        assert_eq!((s.correct, s.wrong, s.missed), (27, 5, 1));
        assert!((s.accuracy - 27.0 / 33.0).abs() < 1e-9);
        let empty = score(start, "8/8/8/8/8/8/8/8");
        assert_eq!((empty.correct, empty.missed, empty.accuracy), (0, 32, 0.0));
    }

    #[test]
    fn levels_go_up_after_three_good_rounds_and_down_after_two_poor() {
        assert_eq!(level_of(8), 1);
        assert_eq!(level_of(16), 2);
        assert_eq!(level_of(30), 4);
        assert_eq!(current_level(&[]), 1);
        assert_eq!(current_level(&[(1, 0.95), (1, 0.92), (1, 1.0)]), 2);
        assert_eq!(current_level(&[(1, 0.95), (1, 0.7), (1, 1.0), (1, 0.9)]), 1, "not in a row");
        assert_eq!(current_level(&[(1, 0.95), (1, 0.92), (1, 1.0), (2, 0.3), (2, 0.4)]), 1);
        assert_eq!(current_level(&[(1, 0.95), (1, 0.92), (1, 1.0), (3, 0.1), (3, 0.1)]), 2, "other levels don't count");
    }

    #[test]
    fn rounds_are_recorded_with_their_stats() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        let fen = "8/5k2/8/3K4/8/8/4R3/8 w - - 0 1";
        let s = record(&conn, 1, fen, "8/5k2/8/3K4/8/8/4R3/8", 5, "masters", 10).unwrap();
        assert_eq!(s.accuracy, 1.0);
        record(&conn, 1, fen, "8/5k2/8/8/3K4/8/4R3/8", 5, "masters", 11).unwrap();
        let st = stats(&conn).unwrap();
        assert_eq!((st.rounds, st.level), (2, 1));
        assert_eq!(st.best[0], Some(1.0));
        assert!((st.recent[1] - 2.0 / 4.0).abs() < 1e-9, "{:?}", st.recent);
    }

    #[test]
    fn positions_come_from_master_games_at_the_level() {
        let pool = crate::db::open_memory().unwrap();
        let conn = pool.get().unwrap();
        add_master_game(
            &conn,
            "Capablanca, Jose",
            "Lasker, Emanuel",
            1921,
            "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1 f8e7 f1e1 b7b5 a4b3 d7d6 c2c3 e8g8 h2h3 c6a5 b3c2 c7c5 d2d4 d8c7",
        );
        let dir = tempfile::tempdir().unwrap();
        let puzzles_db = puzzles::open(&dir.path().join("p.db")).unwrap();
        let p = pick(&conn, &puzzles_db, 4, &[]).unwrap().unwrap();
        assert_eq!(p.pieces, 32);
        assert_eq!(p.source, "Capablanca – Lasker, 1921");
        assert!(p.id.starts_with("1:"));
        assert!(pick(&conn, &puzzles_db, 1, &[]).unwrap().is_none(), "no endgame in that game");
    }
}
