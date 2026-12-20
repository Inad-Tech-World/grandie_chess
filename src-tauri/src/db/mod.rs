//! The local game database (SQLite): games, a position index for search and
//! the opening tree, linked accounts, and stored reviews.

pub mod explorer;
pub mod games;
pub mod import;
pub mod players;
pub mod search;

use std::path::Path;
use std::time::Duration;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;

use crate::error::Result;

pub type DbPool = Pool<SqliteConnectionManager>;

/// Migrations, applied in order. `PRAGMA user_version` records how many ran.
const MIGRATIONS: &[&str] = &[
    // 1: games, positions, accounts, reviews
    r#"
    CREATE TABLE games (
        id INTEGER PRIMARY KEY,
        source TEXT NOT NULL,
        source_id TEXT NOT NULL,
        event TEXT,
        site TEXT,
        date TEXT,
        round TEXT,
        white TEXT,
        black TEXT,
        white_elo INTEGER,
        black_elo INTEGER,
        result TEXT NOT NULL DEFAULT '*',
        eco TEXT,
        opening TEXT,
        time_control TEXT,
        speed TEXT,
        termination TEXT,
        user_color TEXT,
        opponent_level TEXT,
        ply_count INTEGER NOT NULL,
        start_fen TEXT,
        moves TEXT NOT NULL,
        pgn TEXT NOT NULL,
        played_at INTEGER,
        imported_at INTEGER NOT NULL,
        UNIQUE (source, source_id)
    );
    CREATE INDEX games_played_at ON games (played_at);
    CREATE INDEX games_white ON games (white COLLATE NOCASE);
    CREATE INDEX games_black ON games (black COLLATE NOCASE);
    CREATE INDEX games_eco ON games (eco);
    CREATE INDEX games_user_color ON games (user_color);

    CREATE TABLE positions (
        hash INTEGER NOT NULL,
        game_id INTEGER NOT NULL,
        ply INTEGER NOT NULL,
        next_move TEXT,
        PRIMARY KEY (hash, game_id, ply)
    ) WITHOUT ROWID;
    CREATE INDEX positions_game ON positions (game_id);

    CREATE TABLE accounts (
        source TEXT NOT NULL,
        username TEXT NOT NULL,
        last_sync INTEGER,
        PRIMARY KEY (source, username)
    );

    CREATE TABLE reviews (
        game_id INTEGER PRIMARY KEY REFERENCES games (id) ON DELETE CASCADE,
        depth TEXT NOT NULL,
        white_accuracy REAL,
        black_accuracy REAL,
        user_accuracy REAL,
        user_inaccuracies INTEGER,
        user_mistakes INTEGER,
        user_blunders INTEGER,
        data TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    "#,
    // 2: opening repertoires and their spaced-repetition cards
    r#"
    CREATE TABLE repertoire_moves (
        id INTEGER PRIMARY KEY,
        color TEXT NOT NULL,
        parent_hash INTEGER NOT NULL,
        parent_fen TEXT NOT NULL,
        uci TEXT NOT NULL,
        san TEXT NOT NULL,
        child_hash INTEGER NOT NULL,
        child_fen TEXT NOT NULL,
        comment TEXT,
        created_at INTEGER NOT NULL,
        UNIQUE (color, parent_hash, uci)
    );
    CREATE INDEX repertoire_moves_parent ON repertoire_moves (color, parent_hash);

    CREATE TABLE repertoire_cards (
        color TEXT NOT NULL,
        hash INTEGER NOT NULL,
        fen TEXT NOT NULL,
        due INTEGER NOT NULL,
        stability REAL NOT NULL DEFAULT 0,
        difficulty REAL NOT NULL DEFAULT 0,
        elapsed_days INTEGER NOT NULL DEFAULT 0,
        scheduled_days INTEGER NOT NULL DEFAULT 0,
        reps INTEGER NOT NULL DEFAULT 0,
        lapses INTEGER NOT NULL DEFAULT 0,
        state INTEGER NOT NULL DEFAULT 0,
        last_review INTEGER,
        PRIMARY KEY (color, hash)
    );

    CREATE TABLE repertoire_reviews (
        id INTEGER PRIMARY KEY,
        color TEXT NOT NULL,
        hash INTEGER NOT NULL,
        grade TEXT NOT NULL,
        reviewed_at INTEGER NOT NULL
    );
    "#,
    // 3: puzzle attempts and ratings
    r#"
    CREATE TABLE puzzle_attempts (
        id INTEGER PRIMARY KEY,
        puzzle_id TEXT NOT NULL,
        solved INTEGER NOT NULL,
        puzzle_rating INTEGER NOT NULL,
        themes TEXT NOT NULL,
        rating_before REAL NOT NULL,
        rating_after REAL NOT NULL,
        attempted_at INTEGER NOT NULL
    );
    CREATE INDEX puzzle_attempts_time ON puzzle_attempts (attempted_at);

    CREATE TABLE ratings (
        kind TEXT PRIMARY KEY,
        rating REAL NOT NULL,
        deviation REAL NOT NULL,
        volatility REAL NOT NULL,
        updated_at INTEGER NOT NULL
    );
    "#,
    // 4: AI coach bookkeeping, and the "learn from your mistakes" deck
    r#"
    CREATE TABLE ai_usage (
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        model TEXT NOT NULL,
        purpose TEXT NOT NULL,
        tokens_in INTEGER NOT NULL DEFAULT 0,
        tokens_out INTEGER NOT NULL DEFAULT 0,
        cost REAL
    );
    CREATE INDEX ai_usage_at ON ai_usage (at);

    CREATE TABLE coach_cache (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );

    CREATE TABLE mistake_cards (
        id INTEGER PRIMARY KEY,
        game_id INTEGER REFERENCES games (id) ON DELETE CASCADE,
        fen TEXT NOT NULL,
        played TEXT NOT NULL,
        played_san TEXT NOT NULL,
        best TEXT NOT NULL,
        best_san TEXT NOT NULL,
        best_line TEXT NOT NULL,
        refutation TEXT NOT NULL,
        side TEXT NOT NULL,
        win_before REAL NOT NULL,
        win_after REAL NOT NULL,
        due INTEGER NOT NULL,
        stability REAL NOT NULL DEFAULT 0,
        difficulty REAL NOT NULL DEFAULT 0,
        elapsed_days INTEGER NOT NULL DEFAULT 0,
        scheduled_days INTEGER NOT NULL DEFAULT 0,
        reps INTEGER NOT NULL DEFAULT 0,
        lapses INTEGER NOT NULL DEFAULT 0,
        state INTEGER NOT NULL DEFAULT 0,
        last_review INTEGER,
        created_at INTEGER NOT NULL,
        UNIQUE (fen, played)
    );
    CREATE INDEX mistake_cards_due ON mistake_cards (due);
    "#,
    // 5: master games (kept apart from the user's own), players, profiles
    r#"
    ALTER TABLE games ADD COLUMN collection TEXT NOT NULL DEFAULT 'mine';
    ALTER TABLE games ADD COLUMN year INTEGER;
    UPDATE games SET year = CAST(substr(date, 1, 4) AS INTEGER) WHERE date GLOB '[0-9][0-9][0-9][0-9]*';
    CREATE INDEX games_collection ON games (collection, year);

    CREATE TABLE game_players (
        game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        color TEXT NOT NULL,
        player_key TEXT NOT NULL,
        PRIMARY KEY (game_id, color)
    );
    CREATE INDEX game_players_key ON game_players (player_key, color);

    CREATE TABLE game_subjects (
        game_id INTEGER NOT NULL REFERENCES games (id) ON DELETE CASCADE,
        subject TEXT NOT NULL,
        color TEXT,
        PRIMARY KEY (game_id, subject)
    );
    CREATE INDEX game_subjects_subject ON game_subjects (subject, color);

    CREATE TABLE player_profiles (
        subject TEXT PRIMARY KEY,
        data TEXT NOT NULL,
        version INTEGER NOT NULL,
        updated_at INTEGER NOT NULL
    );
    "#,
    // 6: the book library. A book's original file lives in books/<id>/; its
    // chapters keep the text extracted from it (raw) and that text with its
    // moves placed (content), both as zstd-compressed JSON.
    r#"
    CREATE TABLE books (
        id INTEGER PRIMARY KEY,
        title TEXT NOT NULL,
        author TEXT,
        format TEXT NOT NULL,
        file_name TEXT NOT NULL,
        sha256 TEXT NOT NULL UNIQUE,
        size INTEGER NOT NULL,
        pages INTEGER,
        language TEXT,
        -- The user agreed to parts of this book going to the AI service.
        ai_allowed INTEGER NOT NULL DEFAULT 0,
        added_at INTEGER NOT NULL,
        opened_at INTEGER,
        last_chapter INTEGER
    );

    CREATE TABLE book_chapters (
        id INTEGER PRIMARY KEY,
        book_id INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE,
        idx INTEGER NOT NULL,
        title TEXT NOT NULL,
        level INTEGER NOT NULL DEFAULT 0,
        page_from INTEGER,
        page_to INTEGER,
        raw BLOB,
        content BLOB,
        parser_version INTEGER NOT NULL DEFAULT 0,
        stats TEXT,
        error TEXT,
        pos_block INTEGER NOT NULL DEFAULT 0,
        pos_sentence INTEGER NOT NULL DEFAULT 0,
        done INTEGER NOT NULL DEFAULT 0,
        UNIQUE (book_id, idx)
    );

    -- Scanned pages as an AI model typed them out (so no page is paid for
    -- twice): the page's blocks as zstd-compressed JSON.
    CREATE TABLE book_pages (
        book_id INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE,
        page INTEGER NOT NULL,
        blocks BLOB NOT NULL,
        PRIMARY KEY (book_id, page)
    );

    -- Positions of a book's diagrams, by the picture's hash: worked out once
    -- (from the text, by the recogniser or AI) or corrected by the user.
    CREATE TABLE book_diagrams (
        book_id INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE,
        hash TEXT NOT NULL,
        board TEXT NOT NULL,
        source TEXT NOT NULL,
        PRIMARY KEY (book_id, hash)
    );
    "#,
    // 7: Study mode: opening courses (built from the explorer and the
    // engine), their lessons and spaced-repetition cards, practice results,
    // and answers from Lichess (explorer, tablebase) kept so courses and
    // endgames work offline once fetched.
    r#"
    CREATE TABLE study_courses (
        id INTEGER PRIMARY KEY,
        -- The catalogue's opening id; NULL for a line of the user's own or
        -- an imported Lichess study.
        opening_id TEXT,
        name TEXT NOT NULL,
        -- The side the user learns: 'white' or 'black'.
        side TEXT NOT NULL,
        source TEXT NOT NULL,
        -- The course (moves, statistics, lessons) as zstd-compressed JSON.
        content BLOB NOT NULL,
        version INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        opened_at INTEGER
    );

    CREATE TABLE study_lessons (
        course_id INTEGER NOT NULL REFERENCES study_courses (id) ON DELETE CASCADE,
        idx INTEGER NOT NULL,
        learned_at INTEGER,
        -- The fewest wrong moves in a run through the lesson.
        best_mistakes INTEGER,
        PRIMARY KEY (course_id, idx)
    );

    CREATE TABLE study_cards (
        course_id INTEGER NOT NULL REFERENCES study_courses (id) ON DELETE CASCADE,
        -- The position's hash, as text.
        key TEXT NOT NULL,
        fen TEXT NOT NULL,
        -- UCI moves from the start to the position.
        line TEXT NOT NULL,
        -- JSON [{uci, san}]: the course's moves here.
        expected TEXT NOT NULL,
        lesson INTEGER NOT NULL,
        due REAL NOT NULL,
        stability REAL NOT NULL DEFAULT 0,
        difficulty REAL NOT NULL DEFAULT 0,
        elapsed_days INTEGER NOT NULL DEFAULT 0,
        scheduled_days INTEGER NOT NULL DEFAULT 0,
        reps INTEGER NOT NULL DEFAULT 0,
        lapses INTEGER NOT NULL DEFAULT 0,
        state INTEGER NOT NULL DEFAULT 0,
        last_review REAL,
        PRIMARY KEY (course_id, key)
    );

    -- Endgame and middlegame practice, tactics lessons and played-out games.
    CREATE TABLE study_results (
        id INTEGER PRIMARY KEY,
        kind TEXT NOT NULL,
        item TEXT NOT NULL,
        success INTEGER NOT NULL,
        stars INTEGER,
        moves INTEGER,
        hints INTEGER,
        at INTEGER NOT NULL
    );
    CREATE INDEX study_results_item ON study_results (kind, item);

    CREATE TABLE net_cache (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );
    "#,
    // 8: the daily puzzle set, chosen once per local day
    r#"
    CREATE TABLE daily_puzzles (
        day TEXT PRIMARY KEY,
        -- Space-separated puzzle ids and the themes they were chosen for.
        ids TEXT NOT NULL,
        themes TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    "#,
    // 9: the Patterns track: solve times, Woodpecker sets and their cycles,
    // missed puzzles brought back with spaced repetition, and flash-memory
    // rounds.
    r#"
    ALTER TABLE puzzle_attempts ADD COLUMN ms INTEGER;

    CREATE TABLE woodpecker_sets (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL,
        -- Space-separated pattern ids the set was built from.
        patterns TEXT NOT NULL,
        -- Space-separated puzzle ids, in solving order.
        puzzle_ids TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );

    CREATE TABLE woodpecker_attempts (
        set_id INTEGER NOT NULL REFERENCES woodpecker_sets (id) ON DELETE CASCADE,
        cycle INTEGER NOT NULL,
        idx INTEGER NOT NULL,
        puzzle_id TEXT NOT NULL,
        themes TEXT NOT NULL,
        solved INTEGER NOT NULL,
        ms INTEGER NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY (set_id, cycle, idx)
    );
    CREATE INDEX woodpecker_attempts_at ON woodpecker_attempts (at);

    CREATE TABLE pattern_cards (
        puzzle_id TEXT PRIMARY KEY,
        themes TEXT NOT NULL,
        due REAL NOT NULL,
        stability REAL NOT NULL DEFAULT 0,
        difficulty REAL NOT NULL DEFAULT 0,
        elapsed_days INTEGER NOT NULL DEFAULT 0,
        scheduled_days INTEGER NOT NULL DEFAULT 0,
        reps INTEGER NOT NULL DEFAULT 0,
        lapses INTEGER NOT NULL DEFAULT 0,
        state INTEGER NOT NULL DEFAULT 0,
        last_review REAL,
        created_at INTEGER NOT NULL
    );
    CREATE INDEX pattern_cards_due ON pattern_cards (due);

    CREATE TABLE flash_rounds (
        id INTEGER PRIMARY KEY,
        level INTEGER NOT NULL,
        pieces INTEGER NOT NULL,
        seconds INTEGER NOT NULL,
        correct INTEGER NOT NULL,
        wrong INTEGER NOT NULL,
        missed INTEGER NOT NULL,
        source TEXT NOT NULL,
        at INTEGER NOT NULL
    );
    CREATE INDEX flash_rounds_at ON flash_rounds (at);
    "#,
];

/// Work a migration's SQL can't do, run in the same transaction.
fn after_migration(version: usize, tx: &rusqlite::Transaction) -> Result<()> {
    if version == 5 {
        // Normalised player names for games imported before version 5.
        let rows: Vec<(i64, Option<String>, Option<String>)> = {
            let mut stmt = tx.prepare("SELECT id, white, black FROM games")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut insert = tx.prepare("INSERT OR IGNORE INTO game_players (game_id, color, player_key) VALUES (?1, ?2, ?3)")?;
        for (id, white, black) in rows {
            for (color, name) in [("white", white), ("black", black)] {
                if let Some(key) = name.as_deref().map(players::player_key).filter(|k| !k.is_empty()) {
                    insert.execute(rusqlite::params![id, color, key])?;
                }
            }
        }
    }
    Ok(())
}

/// Per-connection settings. The busy timeout comes first so a connection waits
/// for a lock instead of failing.
fn configure(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )
}

/// Switch a database file to WAL mode. The mode is stored in the file, so this
/// runs once before a pool opens: switching needs an exclusive lock, which the
/// pool's connections would otherwise race for.
pub fn enable_wal(path: &Path) -> Result<()> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
    Ok(())
}

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let version: usize = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        after_migration(i + 1, &tx)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        log::info!("database migrated to version {}", i + 1);
    }
    Ok(())
}

pub fn open(path: &Path) -> Result<DbPool> {
    enable_wal(path)?;
    let manager = SqliteConnectionManager::file(path).with_init(configure);
    let pool = Pool::builder().max_size(6).build(manager)?;
    let mut conn = pool.get()?;
    migrate(&mut conn)?;
    drop(conn);
    Ok(pool)
}

/// An in-memory database for tests.
pub fn open_memory() -> Result<DbPool> {
    let manager = SqliteConnectionManager::memory().with_init(configure);
    // A single connection: each in-memory connection is its own database.
    let pool = Pool::builder().max_size(1).build(manager)?;
    let mut conn = pool.get()?;
    migrate(&mut conn)?;
    drop(conn);
    Ok(pool)
}

pub fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_run_once() {
        let pool = open_memory().unwrap();
        let mut conn = pool.get().unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        migrate(&mut conn).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM games", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn version_8_databases_keep_their_puzzle_history() {
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&mut conn).unwrap();
        for sql in &MIGRATIONS[..8] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 8).unwrap();
        conn.execute(
            "INSERT INTO puzzle_attempts (puzzle_id, solved, puzzle_rating, themes, rating_before, rating_after, attempted_at)
             VALUES ('p1', 1, 1500, 'fork', 1500, 1510, 100)",
            [],
        )
        .unwrap();
        migrate(&mut conn).unwrap();
        let (id, ms): (String, Option<i64>) =
            conn.query_row("SELECT puzzle_id, ms FROM puzzle_attempts", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((id.as_str(), ms), ("p1", None));
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM pattern_cards", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn file_pool_connections_share_wal_mode() {
        let dir = tempfile::tempdir().unwrap();
        let pool = open(&dir.path().join("grandie.db")).unwrap();
        let conns: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        for conn in &conns {
            let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            assert_eq!(mode, "wal");
            let timeout: i64 = conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
            assert_eq!(timeout, 5000);
        }
    }
}
