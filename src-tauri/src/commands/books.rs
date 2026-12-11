//! The book library and reader.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, State};

use super::{blocking, blocking_state};
use crate::ai::openrouter::CutOff;
use crate::books::ai as books_ai;
use crate::books::layout::{self, PdfExtract};
use crate::books::narrate::{self, ReadChunk};
use crate::books::store::{self, AddedBook, BookDetail};
use crate::books::{Book, BookFormat, ChapterContent, ChapterInfo, NodeRef, RawBlock, RawChapter, ReadPosition};
use crate::error::{Error, Result};
use crate::settings::SECOND_VISION_MODEL;
use crate::state::AppState;

/// Room for a model's answer about a page or a diagram. Generous, because
/// some models count their thinking against it; only what is used is paid.
const PAGE_MAX_TOKENS: u32 = 16_000;
const DIAGRAM_MAX_TOKENS: u32 = 4_000;

/// Only absolute paths to the kinds of files that can be books.
fn book_file(path: &str) -> Result<PathBuf> {
    let p = PathBuf::from(path);
    let known = p.extension().and_then(|e| e.to_str()).and_then(BookFormat::from_extension).is_some();
    if !p.is_absolute() || !known {
        return Err(Error::other("Grandie reads books as PDF, EPUB or PGN files."));
    }
    Ok(p)
}

#[tauri::command]
#[specta::specta]
pub async fn books_list(app: AppHandle) -> Result<Vec<Book>> {
    blocking_state(&app, |state| store::list(&state.db, &state.paths.books_dir)).await
}

/// Add a file the user chose to the library.
#[tauri::command]
#[specta::specta]
pub async fn book_add(app: AppHandle, path: String) -> Result<AddedBook> {
    let path = book_file(&path)?;
    blocking_state(&app, move |state| store::add_file(&state.db, &state.paths.books_dir, &path)).await
}

#[tauri::command]
#[specta::specta]
pub async fn book_get(app: AppHandle, id: i32) -> Result<BookDetail> {
    blocking_state(&app, move |state| store::detail(&state.db, &state.paths.books_dir, id)).await
}

/// A chapter for the reader: what it is and, once its text has been taken
/// out of the file, its content.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ChapterView {
    pub info: ChapterInfo,
    pub content: Option<ChapterContent>,
}

#[tauri::command]
#[specta::specta]
pub async fn book_chapter(state: State<'_, AppState>, chapter_id: i32) -> Result<ChapterView> {
    let pool = state.db.clone();
    blocking(move || {
        let content = store::chapter_content(&pool, chapter_id)?;
        Ok(ChapterView { info: store::chapter(&pool, chapter_id)?, content })
    })
    .await
}

/// The next stretch of a chapter to read aloud, from `from`. `board` is the
/// book move the board is showing.
#[tauri::command]
#[specta::specta]
pub async fn book_read(state: State<'_, AppState>, chapter_id: i32, from: ReadPosition, board: Option<NodeRef>) -> Result<ReadChunk> {
    let pool = state.db.clone();
    blocking(move || {
        let info = store::chapter(&pool, chapter_id)?;
        let content = store::chapter_content(&pool, chapter_id)?.ok_or_else(|| Error::other("This chapter isn't ready to read yet."))?;
        Ok(narrate::read_script(&content, chapter_id, &info.title, from, board))
    })
    .await
}

/// Remember where the reader is in a chapter.
#[tauri::command]
#[specta::specta]
pub async fn book_set_position(state: State<'_, AppState>, chapter_id: i32, position: ReadPosition, done: bool) -> Result<()> {
    let pool = state.db.clone();
    blocking(move || store::set_position(&pool, chapter_id, position, done)).await
}

#[tauri::command]
#[specta::specta]
pub async fn book_rename(state: State<'_, AppState>, id: i32, title: String, author: Option<String>) -> Result<()> {
    let pool = state.db.clone();
    blocking(move || store::rename(&pool, id, &title, author.as_deref())).await
}

/// A book's cover as a `data:` URL, or `None` when it has none.
#[tauri::command]
#[specta::specta]
pub async fn book_cover(app: AppHandle, id: i32) -> Result<Option<String>> {
    blocking_state(&app, move |state| store::cover(&state.paths.books_dir, id)).await
}

/// One of a book's pictures (a diagram or an illustration) as a `data:` URL.
#[tauri::command]
#[specta::specta]
pub async fn book_image(app: AppHandle, id: i32, name: String) -> Result<String> {
    blocking_state(&app, move |state| store::image(&state.paths.books_dir, id, &name)).await
}

/// Bytes read per call of [`book_file_chunk`].
const FILE_CHUNK: u64 = 6 * 1024 * 1024;

/// A piece of a book's original file, base64-encoded, for the PDF reader
/// in the window (which has no other way to the file). `done` when this
/// was the last piece.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileChunk {
    pub data: String,
    pub done: bool,
    pub size: f64,
}

#[tauri::command]
#[specta::specta]
pub async fn book_file_chunk(app: AppHandle, id: i32, offset: f64) -> Result<FileChunk> {
    blocking_state(&app, move |state| {
        use base64::Engine;
        use std::io::{Read, Seek, SeekFrom};
        let book = store::book(&state.db, &state.paths.books_dir, id)?;
        let mut file = std::fs::File::open(store::original_path(&state.paths.books_dir, id, book.format))?;
        let size = file.metadata()?.len();
        let offset = (offset.max(0.0) as u64).min(size);
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = Vec::new();
        file.take(FILE_CHUNK).read_to_end(&mut bytes)?;
        let done = offset + bytes.len() as u64 >= size;
        Ok(FileChunk { data: base64::engine::general_purpose::STANDARD.encode(bytes), done, size: size as f64 })
    })
    .await
}

/// What the window read from a PDF when it was added: its title, how many
/// pages it has and its chapters (from the bookmarks).
#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BookOutline {
    pub title: Option<String>,
    pub author: Option<String>,
    pub pages: u32,
    pub chapters: Vec<store::NewChapter>,
    /// The first page as a small picture (base64), for the cover.
    pub cover: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn book_set_outline(app: AppHandle, id: i32, outline: BookOutline) -> Result<BookDetail> {
    blocking_state(&app, move |state| {
        use base64::Engine;
        store::set_metadata(&state.db, id, outline.title.as_deref(), outline.author.as_deref(), Some(outline.pages))?;
        store::set_chapters(&state.db, id, &outline.chapters)?;
        if let Some(cover) = outline.cover.as_deref().and_then(|c| base64::engine::general_purpose::STANDARD.decode(c).ok()) {
            std::fs::create_dir_all(store::book_dir(&state.paths.books_dir, id))?;
            std::fs::write(store::cover_path(&state.paths.books_dir, id), cover)?;
        }
        store::detail(&state.db, &state.paths.books_dir, id)
    })
    .await
}

/// A picture cut from a PDF page for one of its figures.
#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PageImage {
    pub page: u32,
    /// Which of the page's pictures (as in the page's `images`).
    pub index: u32,
    /// PNG or JPEG, base64.
    pub data: String,
}

/// The text the window took out of a PDF chapter's pages: lay it out, place
/// its moves, keep it, and give back the chapter ready to read.
#[tauri::command]
#[specta::specta]
pub async fn book_chapter_extract(app: AppHandle, chapter_id: i32, extract: PdfExtract, images: Vec<PageImage>) -> Result<ChapterView> {
    blocking_state(&app, move |state| {
        use base64::Engine;
        use sha2::{Digest, Sha256};
        let info = store::chapter(&state.db, chapter_id)?;
        let dir = store::images_dir(&state.paths.books_dir, info.book_id);
        let mut names = std::collections::HashMap::new();
        for image in &images {
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&image.data) else { continue };
            let ext = if bytes.starts_with(&[0xff, 0xd8]) { "jpg" } else { "png" };
            let name = format!("{}.{ext}", &hex::encode(Sha256::digest(&bytes))[..20]);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(&name), &bytes)?;
            names.insert((image.page, image.index as usize), name);
        }
        let blocks = layout::blocks(&extract, &names);
        store::set_chapter_raw(&state.db, chapter_id, &RawChapter::Blocks { blocks })?;
        let content = store::chapter_content(&state.db, chapter_id)?;
        Ok(ChapterView { info: store::chapter(&state.db, chapter_id)?, content })
    })
    .await
}

/// The user agreed that parts of this book may go to the AI service.
#[tauri::command]
#[specta::specta]
pub async fn book_allow_ai(state: State<'_, AppState>, id: i32) -> Result<()> {
    let pool = state.db.clone();
    blocking(move || store::allow_ai(&pool, id)).await
}

fn decode_image(data: &str) -> Result<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| Error::other("The picture didn't arrive whole."))
}

/// Parts of a book go to the AI service only once the user has agreed
/// to it for that book.
async fn ensure_ai_allowed(app: &AppHandle, book_id: i32) -> Result<()> {
    let book = blocking_state(app, move |state| store::book(&state.db, &state.paths.books_dir, book_id)).await?;
    if book.ai_allowed {
        Ok(())
    } else {
        Err(Error::other("Reading this book with AI hasn't been agreed to yet."))
    }
}

async fn record_reading(state: &AppState, model: String, usage: crate::ai::openrouter::Usage) {
    let (pool, now) = (state.db.clone(), crate::db::now_secs());
    let _ = blocking(move || crate::ai::store::record(&*pool.get()?, crate::ai::store::Purpose::ReadBook, &model, &usage, now)).await;
}

/// Models that were stopped by their maker's service while reading a book's
/// pictures, by book. Such a model stops on most pages of that book, so for
/// the rest of this run of the app it is asked last.
static STOPPED: Mutex<BTreeSet<(i32, String)>> = Mutex::new(BTreeSet::new());

fn was_stopped(book_id: i32, model: &str) -> bool {
    STOPPED.lock().unwrap_or_else(|e| e.into_inner()).contains(&(book_id, model.to_string()))
}

/// The models to read a book's pictures with, in the order to try them: the
/// one from Settings, then a second from another maker; a model that was
/// stopped on this book before goes last.
fn reading_models(from_settings: &str, stopped: impl Fn(&str) -> bool) -> Vec<String> {
    let mut models: Vec<String> = Vec::new();
    for model in [from_settings.trim(), SECOND_VISION_MODEL] {
        if !model.is_empty() && !models.iter().any(|m| m == model) {
            models.push(model.to_string());
        }
    }
    models.sort_by_key(|m| stopped(m));
    models
}

/// Have a seeing model read a picture from a book; `parse` turns its answer
/// into what was asked for. The models are tried in turn until one gives an
/// answer that parses. `None` when none did.
async fn read_picture<T>(
    state: &AppState,
    book_id: i32,
    (system, prompt): (&str, &str),
    image: &[u8],
    max_tokens: u32,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<Option<T>> {
    let client = state.openrouter().await?;
    let models = reading_models(&state.settings().ai.vision_model, |m| was_stopped(book_id, m));
    let mut failure = None;
    for model in &models {
        // An answer that isn't in the form asked for gets one more try.
        for _ in 0..2 {
            let seen = match client.vision(model, system, prompt, image, max_tokens).await {
                Ok(seen) => seen,
                Err(e) => {
                    log::warn!("book {book_id}: {model} couldn't read a picture: {e}");
                    failure = Some(e);
                    break;
                }
            };
            if seen.usage.prompt_tokens + seen.usage.completion_tokens > 0 {
                record_reading(state, seen.answered_by.clone(), seen.usage).await;
            }
            match seen.cut_off {
                None => {
                    if let Some(read) = parse(&seen.text) {
                        return Ok(Some(read));
                    }
                }
                // Asking the same model again ends the same way.
                Some(CutOff::Length) => break,
                Some(CutOff::Stopped(why)) => {
                    log::info!("book {book_id}: {} was stopped while reading ({why})", seen.answered_by);
                    STOPPED.lock().unwrap_or_else(|e| e.into_inner()).insert((book_id, model.clone()));
                    break;
                }
            }
        }
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(None),
    }
}

/// Have the AI model type out a scanned page (`image` is the page as a
/// JPEG or PNG, base64). A page read before comes from the book's own
/// store, so it is never paid for twice.
#[tauri::command]
#[specta::specta]
pub async fn book_page_transcribe(
    app: AppHandle,
    state: State<'_, AppState>,
    book_id: i32,
    page: u32,
    image: String,
) -> Result<Vec<RawBlock>> {
    let pool = state.db.clone();
    if let Some(blocks) = blocking(move || store::page_blocks(&pool, book_id, page)).await? {
        return Ok(blocks);
    }
    ensure_ai_allowed(&app, book_id).await?;
    let bytes = decode_image(&image)?;
    let blocks = read_picture(&state, book_id, (books_ai::PAGE_SYSTEM, books_ai::PAGE_PROMPT), &bytes, PAGE_MAX_TOKENS, |reply| {
        books_ai::parse_page(reply, page)
    })
    .await?
    .ok_or_else(|| Error::Ai(format!("page {page} couldn't be read")))?;
    let (pool, stored) = (state.db.clone(), blocks.clone());
    blocking(move || store::set_page_blocks(&pool, book_id, page, &stored)).await?;
    Ok(blocks)
}

/// Store a chapter's text as blocks (a scanned chapter, once its pages have
/// been typed out) and give back the chapter ready to read.
#[tauri::command]
#[specta::specta]
pub async fn book_chapter_set_blocks(state: State<'_, AppState>, chapter_id: i32, blocks: Vec<RawBlock>) -> Result<ChapterView> {
    let pool = state.db.clone();
    blocking(move || {
        store::set_chapter_raw(&pool, chapter_id, &RawChapter::Blocks { blocks })?;
        let content = store::chapter_content(&pool, chapter_id)?;
        Ok(ChapterView { info: store::chapter(&pool, chapter_id)?, content })
    })
    .await
}

/// Set the position of a chapter's `figure`-th diagram (the user put it
/// right on a board). The chapter is prepared again from it.
#[tauri::command]
#[specta::specta]
pub async fn book_figure_set_board(state: State<'_, AppState>, chapter_id: i32, figure: u32, board: String) -> Result<ChapterView> {
    let pool = state.db.clone();
    blocking(move || {
        store::set_figure_board(&pool, chapter_id, figure, &board)?;
        let content = store::chapter_content(&pool, chapter_id)?;
        Ok(ChapterView { info: store::chapter(&pool, chapter_id)?, content })
    })
    .await
}

/// An AI model's reading of a diagram: a draft for the user to check.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FigureReading {
    /// The board as read (the board part of a FEN).
    pub board: String,
    /// The reading holds together (a possible position, no two pieces on
    /// one square). It should still be checked against the picture.
    pub sound: bool,
}

/// Have the AI model read a chapter's `figure`-th diagram from its
/// picture. Nothing is changed: the reading is a draft, shown on a board
/// for the user to check and correct before it is kept.
#[tauri::command]
#[specta::specta]
pub async fn book_figure_read(app: AppHandle, state: State<'_, AppState>, chapter_id: i32, figure: u32) -> Result<FigureReading> {
    let pool = state.db.clone();
    let (info, raw_figure) = blocking(move || Ok((store::chapter(&pool, chapter_id)?, store::figure(&pool, chapter_id, figure)?))).await?;
    ensure_ai_allowed(&app, info.book_id).await?;
    let RawBlock::Figure { image: Some(name), .. } = raw_figure else {
        return Err(Error::other("This diagram has no picture to read. Set its position on the board instead."));
    };
    let book_id = info.book_id;
    let bytes =
        blocking_state(&app, move |state| Ok(std::fs::read(store::images_dir(&state.paths.books_dir, book_id).join(name))?)).await?;
    let reading = read_picture(
        &state,
        book_id,
        (books_ai::DIAGRAM_SYSTEM, books_ai::DIAGRAM_PROMPT),
        &bytes,
        DIAGRAM_MAX_TOKENS,
        books_ai::parse_diagram,
    )
    .await?
    .ok_or_else(|| Error::Ai("the diagram couldn't be read; you can set its position on the board".into()))?;
    Ok(FigureReading { board: reading.board, sound: reading.sound })
}

/// Remove a book and everything kept for it.
#[tauri::command]
#[specta::specta]
pub async fn book_remove(app: AppHandle, id: i32) -> Result<()> {
    blocking_state(&app, move |state| store::remove(&state.db, &state.paths.books_dir, id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_model_stands_behind_the_one_from_settings() {
        let none = |_: &str| false;
        assert_eq!(reading_models("@preset/document", none), ["@preset/document", SECOND_VISION_MODEL]);
        // The same model isn't asked twice, and an empty setting leaves the second.
        assert_eq!(reading_models(SECOND_VISION_MODEL, none), [SECOND_VISION_MODEL]);
        assert_eq!(reading_models("  ", none), [SECOND_VISION_MODEL]);
        // A model that was stopped on this book is asked last.
        assert_eq!(reading_models("@preset/document", |m| m == "@preset/document"), [SECOND_VISION_MODEL, "@preset/document"]);
    }

    #[test]
    fn only_book_files_are_accepted() {
        let abs = if cfg!(windows) { "C:\\books\\" } else { "/books/" };
        assert!(book_file(&format!("{abs}Capablanca.PDF")).is_ok());
        assert!(book_file(&format!("{abs}study.pgn")).is_ok());
        assert!(book_file(&format!("{abs}book.epub")).is_ok());
        assert!(book_file(&format!("{abs}id_rsa")).is_err());
        assert!(book_file(&format!("{abs}book.mobi")).is_err());
        assert!(book_file("relative.pdf").is_err());
    }
}
