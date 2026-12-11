// Taking the text out of a PDF with pdf.js: every piece of text with its
// place on the page and its font, plus where the pictures are. Putting the
// pieces back into lines, columns and paragraphs is done in Rust
// (src-tauri/src/books/layout.rs), from this dump.
//
// Nothing here touches the DOM, so the same code runs in the app's window
// and in Node (scripts/pdf-dump.ts, tests).

import type { PDFDocumentProxy, PDFPageProxy } from "pdfjs-dist";

/** A font of the book. */
export interface PdfFont {
  /** Its name in the file, without the subset prefix ("AGaramondPro-Bold"). */
  name: string;
  bold: boolean;
  italic: boolean;
  /** A font that draws chess diagrams (each character is a square). */
  diagram: boolean;
}

/** A piece of text: where its baseline starts (from the page's top left,
 *  in points), how wide it is, its font size and its font. */
export interface PdfItem {
  s: string;
  x: number;
  y: number;
  w: number;
  h: number;
  f: number;
}

export interface PdfRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PdfPage {
  /** Page number, from 1. */
  n: number;
  w: number;
  h: number;
  items: PdfItem[];
  /** Pictures on the page (their boxes, from the top left). */
  images: PdfRect[];
}

export interface PdfExtract {
  fonts: PdfFont[];
  pages: PdfPage[];
}

export interface PdfOutlineEntry {
  title: string;
  level: number;
  /** Page number, from 1; null when the entry points nowhere usable. */
  page: number | null;
}

/** Fonts that draw diagrams, by name: the Marroquin family (Merida, Alpha,
 *  Leipzig, ...), New in Chess's own, and anything calling itself a chess or
 *  diagram font that isn't a figurine font for the text. */
const DIAGRAM_FONT = /(merida|leipzig|condal|linares|hastings|roest|diagram|chess[-_ ]?(alpha|cases|kingdom|lucena|magnetic|mark|maya|mediaeval|motif|usual|berlin|adventurer|alfonso))/i;
const FIGURINE_FONT = /fig/i;

/** Glyphs with no character of their own (a diagram font embedded without
 *  its character table) are written as private-use characters carrying the
 *  glyph's code, so the diagram can still be read from the codes. */
export const GLYPH_CODE_BASE = 0xe000;

interface FontObject {
  name?: string;
  bold?: boolean;
  italic?: boolean;
  black?: boolean;
}

interface Glyph {
  originalCharCode: number;
  unicode: string;
}

function fontInfo(raw: FontObject | null | undefined): PdfFont {
  const name = (raw?.name ?? "").replace(/^[A-Z]{6}\+/, "");
  return {
    name,
    bold: raw?.bold === true || raw?.black === true || /bold|black|heavy|demi|semibold/i.test(name),
    italic: raw?.italic === true || /italic|oblique/i.test(name),
    diagram: DIAGRAM_FONT.test(name) && !FIGURINE_FONT.test(name),
  };
}

type Matrix = [number, number, number, number, number, number];

const multiply = (m: Matrix, n: Matrix): Matrix => [
  m[0] * n[0] + m[2] * n[1],
  m[1] * n[0] + m[3] * n[1],
  m[0] * n[2] + m[2] * n[3],
  m[1] * n[2] + m[3] * n[3],
  m[0] * n[4] + m[2] * n[5] + m[4],
  m[1] * n[4] + m[3] * n[5] + m[5],
];

interface Ops {
  OPS: Record<string, number>;
}

/** Collects the fonts of a document as its pages are read. */
export class PdfReader {
  readonly fonts: PdfFont[] = [];
  private fontIndex = new Map<string, number>();
  private doc: PDFDocumentProxy;
  private pdfjs: Ops;

  // (Written out, not as parameter properties, so Node can run this file
  // as it is: scripts/pdf-dump.ts.)
  constructor(doc: PDFDocumentProxy, pdfjs: Ops) {
    this.doc = doc;
    this.pdfjs = pdfjs;
  }

  private font(page: PDFPageProxy, id: string): number {
    const known = this.fontIndex.get(id);
    if (known !== undefined) return known;
    let raw: FontObject | null = null;
    try {
      raw = page.commonObjs.get(id) as FontObject;
    } catch {
      // Not loaded (a font the page names but never draws with).
    }
    const info = fontInfo(raw);
    // The same font is often embedded several times: one entry per look.
    let index = this.fonts.findIndex((f) => f.name === info.name && f.bold === info.bold && f.italic === info.italic);
    if (index < 0) index = this.fonts.push(info) - 1;
    this.fontIndex.set(id, index);
    return index;
  }

  /** One page's text and pictures. */
  async page(n: number): Promise<PdfPage> {
    const page = await this.doc.getPage(n);
    const view = page.getViewport({ scale: 1 });
    const { OPS } = this.pdfjs;
    // The operator list loads the fonts (their real names), and holds the
    // pictures and the glyph codes.
    const ops = await page.getOperatorList();
    const text = await page.getTextContent({ disableNormalization: true });

    const images: PdfRect[] = [];
    const glyphs = new Map<string, Glyph[]>();
    let ctm: Matrix = [1, 0, 0, 1, 0, 0];
    const stack: Matrix[] = [];
    let font = "";
    for (let i = 0; i < ops.fnArray.length; i++) {
      const fn = ops.fnArray[i];
      const args = ops.argsArray[i] as unknown[];
      if (fn === OPS.save) stack.push(ctm);
      else if (fn === OPS.restore) ctm = stack.pop() ?? ctm;
      else if (fn === OPS.transform) ctm = multiply(ctm, args.slice(0, 6) as Matrix);
      else if (fn === OPS.setFont) font = String(args[0]);
      else if (fn === OPS.paintImageXObject || fn === OPS.paintInlineImageXObject || fn === OPS.paintImageXObjectRepeat) {
        // A picture fills the unit square of the current coordinates.
        const xs = [ctm[4], ctm[4] + ctm[0], ctm[4] + ctm[2], ctm[4] + ctm[0] + ctm[2]];
        const ys = [ctm[5], ctm[5] + ctm[1], ctm[5] + ctm[3], ctm[5] + ctm[1] + ctm[3]];
        const [x0, x1, y0, y1] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
        const [vx0, vy0] = view.convertToViewportPoint(x0, y1);
        images.push({ x: vx0, y: vy0, w: x1 - x0, h: y1 - y0 });
      } else if (fn === OPS.showText || fn === OPS.showSpacedText) {
        const list = glyphs.get(font) ?? [];
        for (const g of args[0] as unknown[]) {
          if (g && typeof g === "object") list.push(g as Glyph);
        }
        glyphs.set(font, list);
      }
    }

    // Where a diagram font came without its characters, fill them in from
    // the glyph codes: the text pieces and the glyphs are in the same order.
    const taken = new Map<string, number>();
    const aligned = new Map<string, boolean>();
    const items: PdfItem[] = [];
    for (const item of text.items) {
      if (!("str" in item) || !item.fontName) continue;
      const f = this.font(page, item.fontName);
      const size = item.height || Math.hypot(item.transform[2], item.transform[3]);
      let s = item.str;
      if (this.fonts[f].diagram && size > 0) {
        const stream = glyphs.get(item.fontName) ?? [];
        // Each glyph of a diagram font is as wide as the font is high. A
        // space comes through with almost no width, but it is a glyph.
        const count = item.str === " " ? 1 : Math.max(item.str.length, Math.round(item.width / size));
        const from = taken.get(item.fontName) ?? 0;
        const mine = stream.slice(from, from + count);
        taken.set(item.fontName, from + count);
        const filled = mine.map((g) => g.unicode || String.fromCharCode(GLYPH_CODE_BASE + g.originalCharCode)).join("");
        // The characters that did come through must agree, or the two lists
        // have slipped against each other and the codes can't be trusted.
        const known = mine.map((g) => g.unicode).join("");
        const agrees = item.str === "" || item.str === " " || known === item.str;
        if (!agrees) aligned.set(item.fontName, false);
        if (aligned.get(item.fontName) !== false && mine.length === count) s = filled;
      }
      if (!s) continue;
      const [x, y] = view.convertToViewportPoint(item.transform[4], item.transform[5]);
      items.push({ s, x: round(x), y: round(y), w: round(item.width), h: round(size), f });
    }
    page.cleanup();
    return { n, w: round(view.width), h: round(view.height), items, images: images.map((r) => ({ x: round(r.x), y: round(r.y), w: round(r.w), h: round(r.h) })) };
  }

  /** Pages `from`..`to` (inclusive), reporting progress after each. */
  async pages(from: number, to: number, onPage?: (done: number, total: number) => void): Promise<PdfExtract> {
    const pages: PdfPage[] = [];
    for (let n = from; n <= to; n++) {
      pages.push(await this.page(n));
      onPage?.(n - from + 1, to - from + 1);
    }
    return { fonts: this.fonts, pages };
  }
}

const round = (v: number) => Math.round(v * 10) / 10;

/** The document's bookmarks as a flat list, with the page each points to. */
export async function outline(doc: PDFDocumentProxy): Promise<PdfOutlineEntry[]> {
  const out: PdfOutlineEntry[] = [];
  type Node = { title: string; dest: unknown; items?: Node[] };
  const walk = async (nodes: Node[], level: number) => {
    for (const node of nodes) {
      let page: number | null = null;
      try {
        const dest = typeof node.dest === "string" ? await doc.getDestination(node.dest) : (node.dest as unknown[] | null);
        if (Array.isArray(dest) && dest[0]) {
          page = typeof dest[0] === "number" ? dest[0] + 1 : (await doc.getPageIndex(dest[0] as Parameters<PDFDocumentProxy["getPageIndex"]>[0])) + 1;
        }
      } catch {
        // A bookmark that points nowhere.
      }
      const title = node.title.replace(/\s+/g, " ").trim();
      if (title) out.push({ title, level, page });
      if (node.items?.length && level < 3) await walk(node.items, level + 1);
    }
  };
  const top = ((await doc.getOutline().catch(() => null)) ?? []) as Node[];
  await walk(top, 0);
  return out;
}

export interface PdfInfo {
  title: string | null;
  author: string | null;
  pages: number;
}

export async function info(doc: PDFDocumentProxy): Promise<PdfInfo> {
  const meta = await doc.getMetadata().catch(() => null);
  const data = (meta?.info ?? {}) as { Title?: string; Author?: string };
  const clean = (v?: string) => {
    const t = (v ?? "").trim();
    // File names and tool names left in the title field aren't titles.
    return t && !/\.(pdf|indd|docx?|qxp)$/i.test(t) && !/^(untitled|microsoft word)/i.test(t) ? t : null;
  };
  return { title: clean(data.Title), author: clean(data.Author), pages: doc.numPages };
}

/** A chapter list from the bookmarks: each chapter runs to the page before
 *  the next one starts. Without usable bookmarks, the book is cut into
 *  stretches of pages. */
export function chaptersFrom(entries: PdfOutlineEntry[], pages: number): { title: string; level: number; pageFrom: number; pageTo: number }[] {
  const starts = entries
    .filter((e): e is PdfOutlineEntry & { page: number } => e.page !== null && e.page >= 1 && e.page <= pages)
    // Two bookmarks for the same page: the first names the chapter.
    .filter((e, i, all) => all.findIndex((o) => o.page === e.page) === i)
    .sort((a, b) => a.page - b.page);
  // A single bookmark (or a few for a long book) isn't a chapter list.
  if (starts.length >= 3 || (starts.length >= 2 && pages <= 40)) {
    const chapters = starts.map((e, i) => ({ title: e.title, level: Math.min(e.level, 2), pageFrom: e.page, pageTo: (starts[i + 1]?.page ?? pages + 1) - 1 }));
    if (chapters[0].pageFrom > 1) chapters.unshift({ title: "Beginning", level: 0, pageFrom: 1, pageTo: chapters[0].pageFrom - 1 });
    return chapters;
  }
  const STRETCH = 12;
  const chapters = [];
  for (let from = 1; from <= pages; from += STRETCH) {
    const to = Math.min(pages, from + STRETCH - 1);
    chapters.push({ title: from === to ? `Page ${from}` : `Pages ${from}–${to}`, level: 0, pageFrom: from, pageTo: to });
  }
  return chapters;
}
