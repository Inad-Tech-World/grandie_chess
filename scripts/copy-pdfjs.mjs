// pdf.js needs a few data files at run time (character maps, the standard
// fonts, and its image decoders). They are copied from the package into
// public/pdfjs/ so the app serves them itself; the folder isn't committed.
// Runs after `pnpm install`.

import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(root, "node_modules", "pdfjs-dist");
const to = join(root, "public", "pdfjs");

if (!existsSync(from)) {
  console.warn("copy-pdfjs: pdfjs-dist isn't installed yet; skipping");
  process.exit(0);
}
rmSync(to, { recursive: true, force: true });
mkdirSync(to, { recursive: true });
for (const dir of ["cmaps", "standard_fonts", "wasm"]) {
  cpSync(join(from, dir), join(to, dir), { recursive: true });
}
console.log("copy-pdfjs: public/pdfjs is up to date");
