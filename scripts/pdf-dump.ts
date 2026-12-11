// Dump what the app takes out of a PDF (text pieces, fonts, pictures), as
// the JSON the Rust layout code reads. For checking a real book without the
// app:
//
//   node --experimental-strip-types scripts/pdf-dump.ts book.pdf [from] [to] > dump.json
//   cargo run -p grandie-dev-tools --bin book-report -- dump.json 1
//
// Without page numbers the whole book is dumped; with `--info`, only its
// title, page count and bookmarks are printed.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chaptersFrom, info, outline, PdfReader } from "../src/books/pdfExtract.ts";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "node_modules", "pdfjs-dist");
const pdfjs = await import(join(root, "legacy", "build", "pdf.mjs"));

const args = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const file = args[0];
if (!file) {
  console.error("usage: pdf-dump.ts <book.pdf> [from page] [to page] [--info]");
  process.exit(2);
}
const doc = await pdfjs.getDocument({
  data: new Uint8Array(readFileSync(file)),
  cMapUrl: join(root, "cmaps") + "/",
  cMapPacked: true,
  standardFontDataUrl: join(root, "standard_fonts") + "/",
  wasmUrl: join(root, "wasm") + "/",
  fontExtraProperties: true,
  verbosity: 0,
}).promise;

if (process.argv.includes("--info")) {
  const meta = await info(doc);
  const entries = await outline(doc);
  console.log(JSON.stringify({ ...meta, chapters: chaptersFrom(entries, meta.pages) }, null, 1));
  process.exit(0);
}
const from = Number(args[1] ?? 1);
const to = Number(args[2] ?? doc.numPages);
const extract = await new PdfReader(doc, pdfjs).pages(from, Math.min(to, doc.numPages));
process.stdout.write(JSON.stringify({ type: "pdf", ...extract }));
