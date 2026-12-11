// PDF books in the window: pdf.js opens the file, and from it come the
// book's title, chapters and cover, the text of a chapter's pages (see
// pdfExtract.ts) and pictures of its pages.

import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import type { PDFDocumentProxy } from "pdfjs-dist";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { commands, unwrap, type ChapterInfo, type PageImage } from "../lib/api";
import { chaptersFrom, info as pdfInfo, outline, PdfReader, type PdfExtract } from "./pdfExtract";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

/** pdf.js's data files, copied into the app by scripts/copy-pdfjs.mjs. */
const DATA = `${import.meta.env.BASE_URL}pdfjs/`;

/** Pictures cut from a chapter's pages: more than this isn't worth the time. */
const MAX_CHAPTER_IMAGES = 60;

interface OpenPdf {
  bookId: number;
  doc: Promise<PDFDocumentProxy>;
  close: () => void;
}

/** One book is open at a time: a scanned book can be hundreds of megabytes. */
let open: OpenPdf | null = null;

async function fileBytes(bookId: number): Promise<Uint8Array> {
  const parts: Uint8Array[] = [];
  let offset = 0;
  for (;;) {
    const chunk = await unwrap(commands.bookFileChunk(bookId, offset));
    const bytes = Uint8Array.from(atob(chunk.data), (c) => c.charCodeAt(0));
    parts.push(bytes);
    offset += bytes.length;
    if (chunk.done || bytes.length === 0) break;
  }
  const all = new Uint8Array(offset);
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

/** The book's PDF, opened once and kept while it is being read. */
export function bookPdf(bookId: number): Promise<PDFDocumentProxy> {
  if (open?.bookId === bookId) return open.doc;
  open?.close();
  let task: ReturnType<typeof pdfjs.getDocument> | null = null;
  const doc = fileBytes(bookId).then((data) => {
    task = pdfjs.getDocument({
      data,
      cMapUrl: `${DATA}cmaps/`,
      cMapPacked: true,
      standardFontDataUrl: `${DATA}standard_fonts/`,
      wasmUrl: `${DATA}wasm/`,
      // Font names are kept: figurine and diagram fonts are told by name.
      fontExtraProperties: true,
    });
    return task.promise;
  });
  const mine: OpenPdf = {
    bookId,
    doc,
    close: () => void task?.destroy().catch(() => {}),
  };
  open = mine;
  // A book that can't be opened isn't kept as "open".
  doc.catch(() => {
    if (open === mine) open = null;
  });
  return doc;
}

export function closeBookPdf(bookId?: number) {
  if (open && (bookId === undefined || open.bookId === bookId)) {
    open.close();
    open = null;
  }
}

function canvasOf(width: number, height: number): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(width));
  canvas.height = Math.max(1, Math.round(height));
  return canvas;
}

const base64Of = (dataUrl: string) => dataUrl.slice(dataUrl.indexOf(",") + 1);

/** A page (or a part of it) as a picture. `rect` is in points from the
 *  page's top left; `scale` is pixels per point. */
async function renderPage(doc: PDFDocumentProxy, n: number, scale: number, rect?: { x: number; y: number; w: number; h: number }): Promise<HTMLCanvasElement> {
  const page = await doc.getPage(n);
  const whole = page.getViewport({ scale });
  const canvas = rect ? canvasOf(rect.w * scale, rect.h * scale) : canvasOf(whole.width, whole.height);
  const viewport = rect ? page.getViewport({ scale, offsetX: -rect.x * scale, offsetY: -rect.y * scale }) : whole;
  await page.render({ canvas, viewport }).promise;
  page.cleanup();
  return canvas;
}

/** What a PDF says about itself when it is added: title, chapters, cover. */
export async function describePdf(bookId: number) {
  const doc = await bookPdf(bookId);
  const meta = await pdfInfo(doc);
  const chapters = chaptersFrom(await outline(doc), meta.pages);
  let cover: string | null = null;
  try {
    const first = await doc.getPage(1);
    const scale = 300 / first.getViewport({ scale: 1 }).width;
    cover = base64Of((await renderPage(doc, 1, scale)).toDataURL("image/jpeg", 0.82));
  } catch {
    // No cover: the library draws one from the title.
  }
  return {
    title: meta.title,
    author: meta.author,
    pages: meta.pages,
    cover,
    chapters: chapters.map((c) => ({ title: c.title, level: c.level, pageFrom: c.pageFrom, pageTo: c.pageTo, raw: null })),
  };
}

/** Take a chapter's text (and the pictures on its pages) out of the PDF. */
export async function extractChapter(bookId: number, chapter: ChapterInfo, onProgress?: (done: number, total: number) => void): Promise<{ extract: PdfExtract; images: PageImage[] }> {
  const doc = await bookPdf(bookId);
  const from = Math.max(1, chapter.pageFrom ?? 1);
  const to = Math.min(doc.numPages, chapter.pageTo ?? doc.numPages);
  const extract = await new PdfReader(doc, pdfjs).pages(from, to, onProgress);
  const images: PageImage[] = [];
  for (const page of extract.pages) {
    for (const [index, rect] of page.images.entries()) {
      // Big enough to be a diagram or an illustration, and not the whole
      // page (that is a scan, read another way).
      const whole = rect.w > page.w * 0.9 && rect.h > page.h * 0.9;
      if (rect.w < 60 || rect.h < 60 || whole || images.length >= MAX_CHAPTER_IMAGES) continue;
      try {
        const scale = Math.min(3, 480 / rect.w);
        const canvas = await renderPage(doc, page.n, scale, rect);
        images.push({ page: page.n, index, data: base64Of(canvas.toDataURL("image/png")) });
      } catch {
        // The figure stays without its picture.
      }
    }
  }
  return { extract, images };
}

/** A page as a picture, `width` CSS pixels wide, for the "Page" tab. */
export async function pageImage(bookId: number, n: number, width: number): Promise<string> {
  const doc = await bookPdf(bookId);
  const page = await doc.getPage(n);
  const scale = (width * Math.min(2, window.devicePixelRatio || 1)) / page.getViewport({ scale: 1 }).width;
  return (await renderPage(doc, n, scale)).toDataURL("image/jpeg", 0.9);
}

export async function pageCount(bookId: number): Promise<number> {
  return (await bookPdf(bookId)).numPages;
}
