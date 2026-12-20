// Shared helpers of the Patterns track: the catalogue (loaded once), the
// main pattern of a puzzle, mastery labels and times in words.

import { useEffect, useState } from "react";
import { commands, type Mastery, type Pattern, type PatternCatalogue } from "../lib/api";

let cached: PatternCatalogue | null = null;
let loading: Promise<PatternCatalogue> | null = null;

/** The families and patterns (without stats), loaded once per session. */
export function usePatternCatalog(): PatternCatalogue | null {
  const [catalog, setCatalog] = useState<PatternCatalogue | null>(cached);
  useEffect(() => {
    if (cached) return;
    loading ??= commands.patternsCatalog();
    let live = true;
    void loading.then((c) => {
      cached = c;
      if (live) setCatalog(c);
    });
    return () => {
      live = false;
    };
  }, []);
  return catalog;
}

const GENERIC = new Set(["mateIn1", "mateIn2", "mateIn3", "mateIn4", "sacrifice", "kingsideAttack"]);

/** The most specific catalogue pattern among a puzzle's tags: a named mate
 *  or a sacrifice before "mate in 2" or "kingside attack". */
export function mainPattern(patterns: Pattern[], tags: string[]): Pattern | null {
  const has = (p: Pattern) => !("structure" in p.source) && tags.includes(p.id);
  return patterns.find((p) => has(p) && !GENERIC.has(p.id)) ?? patterns.find(has) ?? null;
}

/** Text written from White's side told from `side`'s: for Black every
 *  square name has its rank mirrored ("h7" → "h2"), as the coach does. */
export function forSide(text: string, side: "white" | "black"): string {
  if (side === "white") return text;
  return text.replace(/(^|[^A-Za-z0-9])([a-h])([1-8])(?![A-Za-z0-9])/g, (_, before: string, file: string, rank: string) => `${before}${file}${9 - Number(rank)}`);
}

/** 7400 → "7.4 s", 95000 → "1 min 35 s". */
export function seconds(ms: number): string {
  const s = ms / 1000;
  if (s < 60) return `${s < 10 ? s.toFixed(1) : Math.round(s)} s`;
  const m = Math.floor(s / 60);
  const rest = Math.round(s - m * 60);
  return rest ? `${m} min ${rest} s` : `${m} min`;
}

export const MASTERY: Record<Mastery, { label: string; color: string; hint: string }> = {
  new: { label: "New", color: "gray", hint: "Fewer than five tries so far." },
  learning: { label: "Learning", color: "orange", hint: "Solved less than 70% of the time." },
  solid: { label: "Solid", color: "yellow", hint: "Usually solved: now find it faster." },
  automatic: { label: "Automatic", color: "teal", hint: "Solved nearly every time, in seconds." },
};
