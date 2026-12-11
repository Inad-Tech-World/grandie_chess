//! The library on disk and in the database: each book's original file in
//! `books/<id>/`, and its chapters (raw text, prepared content and reading
//! position) in SQLite.

use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension, Row};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use super::{
    epub, pgn_book, prepare, Book, BookFormat, ChapterContent, ChapterInfo, ChapterState, ParseStats, RawBlock, RawChapter, ReadPosition,
    PARSER_VERSION,
};
use crate::db::{now_secs, DbPool};
use crate::error::{Error, Result};

/// Larger files than this are refused (a scanned book is rarely over 200 MB).
const MAX_BOOK_BYTES: u64 = 600 * 1024 * 1024;

/// A chapter to store: its place in the book and, when already extracted,
/// its raw text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NewChapter {
    pub title: String,
    pub level: u8,
    pub page_from: Option<u32>,
    pub page_to: Option<u32>,
    pub raw: Option<RawChapter>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AddedBook {
    pub book: Book,
    /// The same file was already in the library; `book` is that one.
    pub duplicate: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BookDetail {
    pub book: Book,
    pub chapters: Vec<ChapterInfo>,
}

fn pack<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(zstd::encode_all(serde_json::to_vec(value)?.as_slice(), 3)?)
}

fn unpack<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    Ok(serde_json::from_slice(&zstd::decode_all(bytes)?)?)
}

fn format_name(f: BookFormat) -> &'static str {
    f.extension()
}

pub fn book_dir(books_dir: &Path, id: i32) -> PathBuf {
    books_dir.join(id.to_string())
}

pub fn original_path(books_dir: &Path, id: i32, format: BookFormat) -> PathBuf {
    book_dir(books_dir, id).join(format!("original.{}", format.extension()))
}

/// The cover picture (whatever kind of picture it is: readers go by its
/// contents, not its name).
pub fn cover_path(books_dir: &Path, id: i32) -> PathBuf {
    book_dir(books_dir, id).join("cover.jpg")
}

/// Where a book's pictures (diagrams and illustrations) are kept.
pub fn images_dir(books_dir: &Path, id: i32) -> PathBuf {
    book_dir(books_dir, id).join("img")
}

/// What kind of picture `bytes` is, by how it starts.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn data_url(bytes: &[u8]) -> Option<String> {
    use base64::Engine;
    Some(format!("data:{};base64,{}", image_type(bytes)?, base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// A book's cover as a `data:` URL, if it has one.
pub fn cover(books_dir: &Path, id: i32) -> Result<Option<String>> {
    let path = cover_path(books_dir, id);
    if !path.exists() {
        return Ok(None);
    }
    Ok(data_url(&std::fs::read(path)?))
}

/// One of a book's pictures as a `data:` URL. `name` is the stored file
/// name from the chapter's content; anything else is refused.
pub fn image(books_dir: &Path, id: i32, name: &str) -> Result<String> {
    let plain = !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') && !name.contains("..");
    if !plain {
        return Err(Error::other("That isn't one of the book's pictures."));
    }
    let bytes = std::fs::read(images_dir(books_dir, id).join(name))
        .map_err(|_| Error::NotFound("That picture is no longer in the book.".into()))?;
    data_url(&bytes).ok_or_else(|| Error::other("That picture can't be shown."))
}

const BOOK_COLUMNS: &str = "b.id, b.title, b.author, b.format, b.file_name, b.pages, b.added_at, b.opened_at, b.last_chapter, b.ai_allowed,
    (SELECT COUNT(*) FROM book_chapters c WHERE c.book_id = b.id),
    (SELECT COUNT(*) FROM book_chapters c WHERE c.book_id = b.id AND c.done = 1)";

fn book_from_row(row: &Row, books_dir: &Path) -> rusqlite::Result<Book> {
    let id: i32 = row.get(0)?;
    let format: String = row.get(3)?;
    Ok(Book {
        id,
        title: row.get(1)?,
        author: row.get(2)?,
        format: BookFormat::from_extension(&format).unwrap_or(BookFormat::Pdf),
        file_name: row.get(4)?,
        pages: row.get(5)?,
        added_at: row.get::<_, i64>(6)? as f64,
        opened_at: row.get::<_, Option<i64>>(7)?.map(|t| t as f64),
        last_chapter: row.get(8)?,
        ai_allowed: row.get(9)?,
        chapters: row.get(10)?,
        chapters_done: row.get(11)?,
        has_cover: cover_path(books_dir, id).exists(),
    })
}

/// Every book, most recently opened (or added) first.
pub fn list(pool: &DbPool, books_dir: &Path) -> Result<Vec<Book>> {
    let conn = pool.get()?;
    let mut stmt =
        conn.prepare(&format!("SELECT {BOOK_COLUMNS} FROM books b ORDER BY COALESCE(b.opened_at, b.added_at) DESC, b.id DESC"))?;
    let books = stmt.query_map([], |r| book_from_row(r, books_dir))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(books)
}

pub fn book(pool: &DbPool, books_dir: &Path, id: i32) -> Result<Book> {
    let conn = pool.get()?;
    conn.query_row(&format!("SELECT {BOOK_COLUMNS} FROM books b WHERE b.id = ?1"), [id], |r| book_from_row(r, books_dir))
        .optional()?
        .ok_or_else(|| Error::NotFound("That book is no longer in the library.".into()))
}

const CHAPTER_COLUMNS: &str =
    "id, book_id, idx, title, level, page_from, page_to, raw IS NOT NULL, content IS NOT NULL, stats, error, pos_block, pos_sentence, done";

fn chapter_from_row(row: &Row) -> rusqlite::Result<ChapterInfo> {
    let has_text: bool = row.get::<_, bool>(7)? || row.get::<_, bool>(8)?;
    let error: Option<String> = row.get(10)?;
    let stats: Option<String> = row.get(9)?;
    Ok(ChapterInfo {
        id: row.get(0)?,
        book_id: row.get(1)?,
        idx: row.get(2)?,
        title: row.get(3)?,
        level: row.get(4)?,
        page_from: row.get(5)?,
        page_to: row.get(6)?,
        state: match (&error, has_text) {
            (Some(_), _) => ChapterState::Failed,
            (None, true) => ChapterState::Ready,
            (None, false) => ChapterState::Waiting,
        },
        error,
        stats: stats.and_then(|s| serde_json::from_str::<ParseStats>(&s).ok()),
        position: ReadPosition { block: row.get(11)?, sentence: row.get(12)? },
        done: row.get(13)?,
    })
}

pub fn chapter(pool: &DbPool, chapter_id: i32) -> Result<ChapterInfo> {
    let conn = pool.get()?;
    conn.query_row(&format!("SELECT {CHAPTER_COLUMNS} FROM book_chapters WHERE id = ?1"), [chapter_id], chapter_from_row)
        .optional()?
        .ok_or_else(|| Error::NotFound("That chapter is no longer in the library.".into()))
}

pub fn detail(pool: &DbPool, books_dir: &Path, id: i32) -> Result<BookDetail> {
    let book = book(pool, books_dir, id)?;
    let conn = pool.get()?;
    let mut stmt = conn.prepare(&format!("SELECT {CHAPTER_COLUMNS} FROM book_chapters WHERE book_id = ?1 ORDER BY idx"))?;
    let chapters = stmt.query_map([id], chapter_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(BookDetail { book, chapters })
}

/// "my_great-book (2nd ed)" from a file name, for a book with no title of
/// its own.
fn title_from_file(file_name: &str) -> String {
    let stem = Path::new(file_name).file_stem().and_then(|s| s.to_str()).unwrap_or(file_name);
    let spaced = stem.replace(['_', '.'], " ");
    let title = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        "Untitled book".into()
    } else {
        title
    }
}

/// Replace a book's chapters (the first time its table of contents is read).
pub fn set_chapters(pool: &DbPool, book_id: i32, chapters: &[NewChapter]) -> Result<()> {
    let mut conn = pool.get()?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM book_chapters WHERE book_id = ?1", [book_id])?;
    {
        let mut insert = tx.prepare(
            "INSERT INTO book_chapters (book_id, idx, title, level, page_from, page_to, raw) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (idx, c) in chapters.iter().enumerate() {
            let raw = c.raw.as_ref().map(|r| pack(&*with_text_diagrams(r))).transpose()?;
            let title = if c.title.trim().is_empty() { format!("Chapter {}", idx + 1) } else { c.title.trim().to_string() };
            insert.execute(params![book_id, idx as i64, title, c.level, c.page_from, c.page_to, raw])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Boards drawn in the text become figures before a chapter is stored, so
/// the figures of its raw text are its diagrams, one for one, in order.
fn with_text_diagrams(raw: &RawChapter) -> std::borrow::Cow<'_, RawChapter> {
    match raw {
        RawChapter::Blocks { blocks } => std::borrow::Cow::Owned(RawChapter::Blocks { blocks: super::diagram::lift_text_diagrams(blocks) }),
        other => std::borrow::Cow::Borrowed(other),
    }
}

/// Store the raw text extracted for a chapter; it is prepared when opened.
pub fn set_chapter_raw(pool: &DbPool, chapter_id: i32, raw: &RawChapter) -> Result<()> {
    let raw = &*with_text_diagrams(raw);
    let conn = pool.get()?;
    conn.execute(
        "UPDATE book_chapters SET raw = ?2, content = NULL, parser_version = 0, error = NULL WHERE id = ?1",
        params![chapter_id, pack(raw)?],
    )?;
    Ok(())
}

pub fn set_chapter_error(pool: &DbPool, chapter_id: i32, error: &str) -> Result<()> {
    pool.get()?.execute("UPDATE book_chapters SET error = ?2 WHERE id = ?1", params![chapter_id, error])?;
    Ok(())
}

pub fn chapter_raw(pool: &DbPool, chapter_id: i32) -> Result<Option<RawChapter>> {
    let conn = pool.get()?;
    let raw: Option<Vec<u8>> = conn
        .query_row("SELECT raw FROM book_chapters WHERE id = ?1", [chapter_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::NotFound("That chapter is no longer in the library.".into()))?;
    raw.map(|b| unpack(&b)).transpose()
}

/// The chapter ready for the reader, preparing it from its raw text when it
/// hasn't been yet or the parser has changed since. `None` while its text
/// hasn't been extracted from the file.
pub fn chapter_content(pool: &DbPool, chapter_id: i32) -> Result<Option<ChapterContent>> {
    let (content, version): (Option<Vec<u8>>, u32) = {
        let conn = pool.get()?;
        conn.query_row("SELECT content, parser_version FROM book_chapters WHERE id = ?1", [chapter_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound("That chapter is no longer in the library.".into()))?
    };
    if let Some(bytes) = content.filter(|_| version == PARSER_VERSION) {
        return Ok(Some(unpack(&bytes)?));
    }
    let Some(raw) = chapter_raw(pool, chapter_id)? else { return Ok(None) };
    let content = prepare(&raw);
    save_content(pool, chapter_id, &content)?;
    Ok(Some(content))
}

pub fn save_content(pool: &DbPool, chapter_id: i32, content: &ChapterContent) -> Result<()> {
    let conn = pool.get()?;
    conn.execute(
        "UPDATE book_chapters SET content = ?2, parser_version = ?3, stats = ?4, error = NULL WHERE id = ?1",
        params![chapter_id, pack(content)?, content.parser_version, serde_json::to_string(&content.stats)?],
    )?;
    Ok(())
}

/// Remember where the reader is in a chapter (and that the book was opened).
pub fn set_position(pool: &DbPool, chapter_id: i32, position: ReadPosition, done: bool) -> Result<()> {
    let conn = pool.get()?;
    conn.execute(
        "UPDATE book_chapters SET pos_block = ?2, pos_sentence = ?3, done = MAX(done, ?4) WHERE id = ?1",
        params![chapter_id, position.block, position.sentence, done],
    )?;
    conn.execute(
        "UPDATE books SET opened_at = ?2, last_chapter = ?1 WHERE id = (SELECT book_id FROM book_chapters WHERE id = ?1)",
        params![chapter_id, now_secs()],
    )?;
    Ok(())
}

pub fn rename(pool: &DbPool, id: i32, title: &str, author: Option<&str>) -> Result<()> {
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::other("A book needs a title."));
    }
    let author = author.map(str::trim).filter(|a| !a.is_empty());
    pool.get()?.execute("UPDATE books SET title = ?2, author = ?3 WHERE id = ?1", params![id, title, author])?;
    Ok(())
}

/// Set what was read from inside the file (PDF and EPUB metadata).
pub fn set_metadata(pool: &DbPool, id: i32, title: Option<&str>, author: Option<&str>, pages: Option<u32>) -> Result<()> {
    let clean = |v: Option<&str>| v.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("untitled")).map(str::to_string);
    pool.get()?.execute(
        "UPDATE books SET title = COALESCE(?2, title), author = COALESCE(?3, author), pages = COALESCE(?4, pages) WHERE id = ?1",
        params![id, clean(title), clean(author), pages],
    )?;
    Ok(())
}

/// The user agreed to parts of this book going to the AI service.
pub fn allow_ai(pool: &DbPool, id: i32) -> Result<()> {
    pool.get()?.execute("UPDATE books SET ai_allowed = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// A scanned page as it was typed out before, if it was.
pub fn page_blocks(pool: &DbPool, book_id: i32, page: u32) -> Result<Option<Vec<RawBlock>>> {
    let conn = pool.get()?;
    let bytes: Option<Vec<u8>> = conn
        .query_row("SELECT blocks FROM book_pages WHERE book_id = ?1 AND page = ?2", params![book_id, page], |r| r.get(0))
        .optional()?;
    bytes.map(|b| unpack(&b)).transpose()
}

pub fn set_page_blocks(pool: &DbPool, book_id: i32, page: u32, blocks: &[RawBlock]) -> Result<()> {
    pool.get()?
        .execute("INSERT OR REPLACE INTO book_pages (book_id, page, blocks) VALUES (?1, ?2, ?3)", params![book_id, page, pack(&blocks)?])?;
    Ok(())
}

/// The `index`-th figure of a chapter's raw text (figures in order are the
/// chapter's diagrams in order).
pub fn figure(pool: &DbPool, chapter_id: i32, index: u32) -> Result<RawBlock> {
    let Some(RawChapter::Blocks { blocks }) = chapter_raw(pool, chapter_id)? else {
        return Err(Error::other("This chapter has no diagrams to change."));
    };
    blocks
        .into_iter()
        .filter(|b| matches!(b, RawBlock::Figure { .. }))
        .nth(index as usize)
        .ok_or_else(|| Error::NotFound("That diagram is no longer in the chapter.".into()))
}

/// Set the position of a chapter's `index`-th figure (read by AI, or put
/// right by the user) and prepare the chapter again, so the moves after
/// the diagram are placed from it.
pub fn set_figure_board(pool: &DbPool, chapter_id: i32, index: u32, board: &str) -> Result<()> {
    let board = board.split(' ').next().unwrap_or("").to_string();
    if crate::game::position::parse_fen(&format!("{board} w - - 0 1")).is_err() {
        return Err(Error::other("That isn't a possible position (each side needs exactly one king)."));
    }
    let Some(RawChapter::Blocks { mut blocks }) = chapter_raw(pool, chapter_id)? else {
        return Err(Error::other("This chapter has no diagrams to change."));
    };
    let figure = blocks.iter_mut().filter(|b| matches!(b, RawBlock::Figure { .. })).nth(index as usize);
    match figure {
        Some(RawBlock::Figure { board: b, .. }) => *b = Some(board),
        _ => return Err(Error::NotFound("That diagram is no longer in the chapter.".into())),
    }
    set_chapter_raw(pool, chapter_id, &RawChapter::Blocks { blocks })
}

/// Remove a book: its rows and its folder.
pub fn remove(pool: &DbPool, books_dir: &Path, id: i32) -> Result<()> {
    pool.get()?.execute("DELETE FROM books WHERE id = ?1", [id])?;
    let dir = book_dir(books_dir, id);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Check the file is what its name says, with a message for the user when
/// it can't be read.
fn check_file(format: BookFormat, bytes: &[u8]) -> Result<()> {
    match format {
        BookFormat::Pdf if !bytes.starts_with(b"%PDF") => Err(Error::other("That file isn't a PDF, although its name ends in .pdf.")),
        BookFormat::Epub if !bytes.starts_with(b"PK") => Err(Error::other("That file isn't an EPUB, although its name ends in .epub.")),
        _ => Ok(()),
    }
}

/// Add a book file to the library: copy it in, and for a PGN file make its
/// chapters straight away. Adding the same file twice returns the book
/// that is already there.
pub fn add_file(pool: &DbPool, books_dir: &Path, source: &Path) -> Result<AddedBook> {
    let file_name = source.file_name().and_then(|n| n.to_str()).unwrap_or("book").to_string();
    let format = source
        .extension()
        .and_then(|e| e.to_str())
        .and_then(BookFormat::from_extension)
        .ok_or_else(|| Error::other("Grandie reads books as PDF, EPUB or PGN files."))?;
    let size = std::fs::metadata(source)?.len();
    if size > MAX_BOOK_BYTES {
        return Err(Error::other("That file is too large to add as a book (the limit is 600 MB)."));
    }
    let bytes = std::fs::read(source)?;
    check_file(format, &bytes)?;
    let sha = sha256_hex(&bytes);
    let existing: Option<i32> = pool.get()?.query_row("SELECT id FROM books WHERE sha256 = ?1", [&sha], |r| r.get(0)).optional()?;
    if let Some(id) = existing {
        return Ok(AddedBook { book: book(pool, books_dir, id)?, duplicate: true });
    }

    let mut title = title_from_file(&file_name);
    let mut author = None;
    let mut chapters: Vec<NewChapter> = Vec::new();
    let mut images: Vec<(String, Vec<u8>)> = Vec::new();
    let mut cover: Option<Vec<u8>> = None;
    if format == BookFormat::Epub {
        let book = epub::read(&bytes)?;
        title = book.title.filter(|t| !t.trim().is_empty()).unwrap_or(title);
        author = book.author;
        chapters = book.chapters;
        images = book.images;
        cover = book.cover;
    }
    if format == BookFormat::Pgn {
        let text = String::from_utf8_lossy(&bytes);
        let (games, trees, errors) = pgn_book::chapters(&text);
        // Text that isn't PGN still "parses" as one game with no moves.
        if trees.iter().all(|t| t.nodes.len() <= 1) {
            let why = errors.first().map(|e| format!(" ({e})")).unwrap_or_default();
            return Err(Error::other(format!("No games could be read from that PGN file{why}.")));
        }
        title = pgn_book::book_title(&trees).unwrap_or(title);
        author = pgn_book::book_author(&trees);
        chapters = games
            .into_iter()
            .map(|(title, pgn)| NewChapter { title, level: 0, page_from: None, page_to: None, raw: Some(RawChapter::Pgn { pgn }) })
            .collect();
    }

    let id: i32 = {
        let conn = pool.get()?;
        conn.execute(
            "INSERT INTO books (title, author, format, file_name, sha256, size, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![title, author, format_name(format), file_name, sha, size as i64, now_secs()],
        )?;
        conn.last_insert_rowid() as i32
    };
    let stored = (|| -> Result<()> {
        std::fs::create_dir_all(book_dir(books_dir, id))?;
        std::fs::write(original_path(books_dir, id, format), &bytes)?;
        if !images.is_empty() {
            std::fs::create_dir_all(images_dir(books_dir, id))?;
            for (name, data) in &images {
                std::fs::write(images_dir(books_dir, id).join(name), data)?;
            }
        }
        if let Some(cover) = &cover {
            std::fs::write(cover_path(books_dir, id), cover)?;
        }
        set_chapters(pool, id, &chapters)?;
        Ok(())
    })();
    if let Err(e) = stored {
        // Leave nothing half-added behind.
        let _ = remove(pool, books_dir, id);
        return Err(e);
    }
    // PGN chapters are quick to prepare: do it now, so the chapter list
    // shows them ready.
    if format == BookFormat::Pgn {
        for c in detail(pool, books_dir, id)?.chapters {
            chapter_content(pool, c.id)?;
        }
    }
    Ok(AddedBook { book: book(pool, books_dir, id)?, duplicate: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::books::{Block, RawBlock, Run};

    const PGN: &str = "[Event \"Openings: Italian\"]\n[Site \"https://lichess.org/study/a/b\"]\n\n1. e4 { Best by test. } e5 2. Nf3 *\n\n[Event \"Openings: Sicilian\"]\n[Site \"https://lichess.org/study/a/c\"]\n\n1. e4 c5 *\n";

    fn library() -> (DbPool, tempfile::TempDir) {
        (crate::db::open_memory().unwrap(), tempfile::tempdir().unwrap())
    }

    fn write(dir: &Path, name: &str, contents: &[u8]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn a_pgn_file_becomes_a_book_with_ready_chapters() {
        let (pool, dir) = library();
        let books = dir.path().join("books");
        let added = add_file(&pool, &books, &write(dir.path(), "my_openings.pgn", PGN.as_bytes())).unwrap();
        assert!(!added.duplicate);
        assert_eq!(added.book.title, "Openings");
        assert_eq!(added.book.chapters, 2);
        assert!(original_path(&books, added.book.id, BookFormat::Pgn).exists(), "the original file is kept");

        let detail = detail(&pool, &books, added.book.id).unwrap();
        assert_eq!(detail.chapters.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), vec!["Italian", "Sicilian"]);
        assert!(detail.chapters.iter().all(|c| c.state == ChapterState::Ready));
        assert_eq!(detail.chapters[0].stats.unwrap().placed, 3);

        let content = chapter_content(&pool, detail.chapters[0].id).unwrap().unwrap();
        assert!(matches!(&content.blocks[0], Block::Para { .. }));
        assert_eq!(content.games.len(), 1);

        // The same file again is the same book.
        let again = add_file(&pool, &books, &write(dir.path(), "copy.pgn", PGN.as_bytes())).unwrap();
        assert!(again.duplicate);
        assert_eq!(again.book.id, added.book.id);
        assert_eq!(list(&pool, &books).unwrap().len(), 1);
    }

    #[test]
    fn reading_position_and_removal() {
        let (pool, dir) = library();
        let books = dir.path().join("books");
        let id = add_file(&pool, &books, &write(dir.path(), "a.pgn", PGN.as_bytes())).unwrap().book.id;
        let chapter_id = detail(&pool, &books, id).unwrap().chapters[1].id;
        set_position(&pool, chapter_id, ReadPosition { block: 2, sentence: 1 }, false).unwrap();
        set_position(&pool, chapter_id, ReadPosition { block: 3, sentence: 0 }, true).unwrap();
        // Going back later doesn't un-finish the chapter.
        set_position(&pool, chapter_id, ReadPosition { block: 1, sentence: 0 }, false).unwrap();
        let d = detail(&pool, &books, id).unwrap();
        assert_eq!(d.chapters[1].position, ReadPosition { block: 1, sentence: 0 });
        assert!(d.chapters[1].done);
        assert_eq!(d.book.chapters_done, 1);
        assert_eq!(d.book.last_chapter, Some(chapter_id));
        assert!(d.book.opened_at.is_some());

        remove(&pool, &books, id).unwrap();
        assert!(list(&pool, &books).unwrap().is_empty());
        assert!(!book_dir(&books, id).exists());
        assert!(chapter(&pool, chapter_id).is_err(), "its chapters go with it");
    }

    #[test]
    fn chapters_wait_for_their_text_and_are_prepared_again_after_a_parser_change() {
        let (pool, dir) = library();
        let books = dir.path().join("books");
        let id = add_file(&pool, &books, &write(dir.path(), "Some Book.pdf", b"%PDF-1.7 pretend")).unwrap().book.id;
        assert_eq!(book(&pool, &books, id).unwrap().title, "Some Book");
        set_chapters(&pool, id, &[NewChapter { title: "One".into(), level: 0, page_from: Some(1), page_to: Some(9), raw: None }]).unwrap();
        let c = detail(&pool, &books, id).unwrap().chapters.remove(0);
        assert_eq!(c.state, ChapterState::Waiting);
        assert_eq!(chapter_content(&pool, c.id).unwrap(), None);

        let raw =
            RawChapter::Blocks { blocks: vec![RawBlock::Para { runs: vec![Run::plain("Hello there. General remarks.")], page: Some(1) }] };
        set_chapter_raw(&pool, c.id, &raw).unwrap();
        let content = chapter_content(&pool, c.id).unwrap().unwrap();
        assert_eq!(content.stats.sentences, 2);
        assert_eq!(chapter(&pool, c.id).unwrap().state, ChapterState::Ready);

        // An older parser's content is thrown away and rebuilt from the raw text.
        pool.get().unwrap().execute("UPDATE book_chapters SET parser_version = 0, content = x'00' WHERE id = ?1", [c.id]).unwrap();
        assert_eq!(chapter_content(&pool, c.id).unwrap().unwrap(), content);
    }

    #[test]
    fn an_epub_becomes_a_book_with_chapters_pictures_and_a_cover() {
        let (pool, dir) = library();
        let books = dir.path().join("books");
        let container = br#"<container><rootfiles><rootfile full-path="content.opf"/></rootfiles></container>"#;
        let opf = br#"<package><metadata><dc:title>Endgame Lessons</dc:title><dc:creator>B. Author</dc:creator></metadata>
<manifest><item id="a" href="a.xhtml" media-type="application/xhtml+xml"/><item id="c" href="c.png" media-type="image/png" properties="cover-image"/></manifest>
<spine><itemref idref="a"/></spine></package>"#;
        let page = b"<html><body><h1>Rook endings</h1><p>Start with <b>1.e4 e5</b>.</p><p><img src='d.png'/></p></body></html>";
        let png = b"\x89PNG\r\n\x1a\n picture";
        let bytes = crate::books::epub::tests::epub(&[
            ("META-INF/container.xml", container),
            ("content.opf", opf),
            ("a.xhtml", page),
            ("d.png", png),
            ("c.png", png),
        ]);
        let added = add_file(&pool, &books, &write(dir.path(), "lessons.epub", &bytes)).unwrap();
        assert_eq!(added.book.title, "Endgame Lessons");
        assert_eq!(added.book.author.as_deref(), Some("B. Author"));
        assert!(added.book.has_cover);
        assert!(cover(&books, added.book.id).unwrap().unwrap().starts_with("data:image/png;base64,"));

        let d = detail(&pool, &books, added.book.id).unwrap();
        assert_eq!(d.chapters.len(), 1);
        assert_eq!(d.chapters[0].title, "Rook endings");
        let content = chapter_content(&pool, d.chapters[0].id).unwrap().unwrap();
        assert_eq!(content.stats.placed, 2);
        let picture = content.blocks.iter().find_map(|b| if let Block::Diagram { image, .. } = b { image.clone() } else { None }).unwrap();
        assert!(image(&books, added.book.id, &picture).unwrap().starts_with("data:image/png;base64,"));
        // Only the book's own pictures can be asked for.
        assert!(image(&books, added.book.id, "../original.epub").is_err());
        assert!(image(&books, added.book.id, "missing.png").is_err());
    }

    #[test]
    fn files_that_are_not_books_are_refused_with_a_reason() {
        let (pool, dir) = library();
        let books = dir.path().join("books");
        let err = |name: &str, bytes: &[u8]| add_file(&pool, &books, &write(dir.path(), name, bytes)).unwrap_err().to_string();
        assert!(err("notes.docx", b"PK").contains("PDF, EPUB or PGN"));
        assert!(err("fake.pdf", b"hello").contains("isn't a PDF"));
        assert!(err("empty.pgn", b"no games here").contains("No games"));
        assert!(list(&pool, &books).unwrap().is_empty(), "nothing half-added is left");
    }
}
