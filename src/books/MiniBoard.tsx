// A small, still board for diagrams in the text. It uses the same board and
// piece styles as the main board (chessground's elements and class names),
// without a chessground instance per diagram.

import { createElement, memo } from "react";

const ROLES: Record<string, string> = { p: "pawn", n: "knight", b: "bishop", r: "rook", q: "queen", k: "king" };

interface Placed {
  role: string;
  color: "white" | "black";
  file: number;
  rank: number;
}

function pieces(fen: string): Placed[] {
  const out: Placed[] = [];
  const rows = fen.split(" ")[0].split("/");
  rows.forEach((row, r) => {
    let file = 0;
    for (const c of row) {
      if (c >= "1" && c <= "8") {
        file += Number(c);
        continue;
      }
      const role = ROLES[c.toLowerCase()];
      if (role && file < 8 && r < 8) out.push({ role, color: c === c.toLowerCase() ? "black" : "white", file, rank: r });
      file += 1;
    }
  });
  return out;
}

export const MiniBoard = memo(function MiniBoard({ fen, size = 176, flipped = false }: { fen: string; size?: number; flipped?: boolean }) {
  const turn = fen.split(" ")[1] === "b" ? "Black" : "White";
  // The pieces are chessground's <piece> elements, which React doesn't know;
  // the markup is built here from fixed class names and numbers only.
  const html = pieces(fen)
    .map((p) => `<piece class="${p.color} ${p.role}" style="left:${(flipped ? 7 - p.file : p.file) * 12.5}%;top:${(flipped ? 7 - p.rank : p.rank) * 12.5}%"></piece>`)
    .join("");
  return (
    <div className="cg-wrap mini-board" style={{ width: size, height: size }} role="img" aria-label={`Diagram, ${turn} to move`}>
      {createElement("cg-container", { style: { width: size, height: size } }, createElement("cg-board", { dangerouslySetInnerHTML: { __html: html } }))}
    </div>
  );
});
