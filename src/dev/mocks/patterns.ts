// Mock Patterns track: a small catalogue, two missed puzzles due for review,
// Woodpecker sets in memory, a flash-memory position and a Carlsbad
// structure question, for e2e tests and previews. Every puzzle is the same
// two-move puzzle under different ids (the main mock checks moves by its
// solution).

import type {
  CoachScript,
  FlashStats,
  Pattern,
  PatternCatalogue,
  PatternStats,
  Puzzle,
  StructureQuestion,
  WoodpeckerSet,
} from "../../bindings";
import type { Register } from "./index";

const PUZZLE: Puzzle = {
  id: "0000D",
  fen: "5rk1/1p3ppp/pq3b2/8/8/1P1Q1N2/P4PPP/3R2K1 w - - 2 27",
  moves: ["d3d6", "f8d8", "d6d8", "f6d8"],
  rating: 1529,
  deviation: 74,
  popularity: 96,
  plays: 37506,
  themes: ["advantage", "endgame", "short", "fork"],
  gameUrl: null,
  opening: null,
};

const puzzle = (id: string): Puzzle => ({ ...PUZZLE, id });

const CATALOG: PatternCatalogue = {
  families: [
    { id: "tactics", title: "Tactics", summary: "The basic tactical motifs." },
    { id: "mates", title: "Mates", summary: "The named mating patterns." },
    { id: "attacking", title: "Attacking sacrifices", summary: "The classic sacrifices against the king." },
    { id: "structures", title: "Pawn structures", summary: "Recognise the structure, and you know the plan." },
    { id: "endgame", title: "Endgame", summary: "Patterns of the endgame." },
  ],
  patterns: [
    { id: "fork", family: "tactics", source: { theme: "fork" }, title: "Forks", description: "One piece attacks two at once.", signals: ["Two enemy pieces a knight's jump apart"] },
    { id: "pin", family: "tactics", source: { theme: "pin" }, title: "Pins", description: "A piece can't move.", signals: ["A piece in front of the king"] },
    { id: "backRankMate", family: "mates", source: { theme: "backRankMate" }, title: "Back-rank mates", description: "A king hemmed in by its own pawns.", signals: ["King on the back rank"] },
    { id: "greekGift", family: "attacking", source: { detector: "greekGift" }, title: "The Greek gift", description: "The bishop sacrifice on h7.", signals: ["Bishop aimed at h7"] },
    { id: "carlsbad", family: "structures", source: { structure: "carlsbad" }, title: "Carlsbad structure", description: "The home of the minority attack.", signals: [] },
    { id: "iqp", family: "structures", source: { structure: "iqp" }, title: "Isolated queen's pawn", description: "A lone d-pawn.", signals: [] },
    { id: "rookEndgame", family: "endgame", source: { theme: "rookEndgame" }, title: "Rook endgames", description: "The most common endgames.", signals: ["Rooks behind passed pawns"] },
  ],
};

const NEW_STATS: PatternStats = { attempts: 0, solved: 0, recentAttempts: 0, recentSolved: 0, medianMs: null, mastery: "new" };

/** A coach script of a few lines (long enough to be skipped when the
 *  coach isn't in fast mode). */
function script(title: string, fen: string, text: string): CoachScript {
  return {
    id: `mock-${Date.now()}`,
    coachId: "stockfish",
    title,
    startFen: fen,
    startLastMove: null,
    returnFen: fen,
    returnLastMove: null,
    steps: [
      { type: "say", id: "s1", role: "intro", text },
      { type: "say", id: "s2", role: "idea", text: "What to look for: two enemy pieces a knight's jump apart, or on one line." },
      { type: "say", id: "s3", role: "summary", text: "The position is won. Now it's your turn to find the idea yourself." },
    ],
    aiNarrated: false,
    notice: null,
  };
}

const CARLSBAD_FEN = "r1bqrnk1/pp2bppp/2p2n2/3p2B1/3P4/2NBPN2/PPQ2PPP/R4RK1 w - - 6 11";

export function install(register: Register) {
  let review = ["r1", "r2"];
  const sets: { id: number; name: string; patterns: string[]; ids: string[]; attempts: { cycle: number; solved: boolean; ms: number }[] }[] = [];
  const flash: { level: number; accuracy: number }[] = [];
  let forkStats: PatternStats = { attempts: 4, solved: 2, recentAttempts: 4, recentSolved: 2, medianMs: 14_000, mastery: "new" };

  const setView = (s: (typeof sets)[number]): WoodpeckerSet => {
    const size = s.ids.length;
    const cycles: WoodpeckerSet["cycles"] = [];
    for (const a of s.attempts) {
      let c = cycles.find((x) => x.cycle === a.cycle);
      if (!c) cycles.push((c = { cycle: a.cycle, attempted: 0, solved: 0, ms: 0, complete: false }));
      c.attempted++;
      c.solved += a.solved ? 1 : 0;
      c.ms = (c.ms ?? 0) + a.ms;
    }
    for (const c of cycles) c.complete = c.attempted >= size;
    const last = cycles[cycles.length - 1];
    const cycle = !last ? 1 : last.complete ? last.cycle + 1 : last.cycle;
    const position = !last || last.complete ? 0 : last.attempted;
    const prev = cycles.find((c) => c.cycle === cycle - 1 && c.complete);
    return { id: s.id, name: s.name, patterns: s.patterns, size, createdAt: 0, cycle, position, targetMs: prev ? (prev.ms ?? 0) / 2 : null, cycles };
  };

  const flashStats = (): FlashStats => ({
    level: 1,
    rounds: flash.length,
    best: [1, 2, 3, 4].map((l) => flash.filter((f) => f.level === l).reduce<number | null>((b, f) => Math.max(b ?? 0, f.accuracy), null)),
    recent: flash.slice(-10).map((f) => f.accuracy),
  });

  register("patterns_catalog", () => CATALOG);
  register("patterns_home", () => ({
    families: CATALOG.families,
    patterns: CATALOG.patterns.map((p: Pattern) => ({
      pattern: p,
      available: "structure" in p.source ? 0 : 1200,
      stats: p.id === "fork" ? forkStats : NEW_STATS,
    })),
    puzzles: 3_000_000,
    needsPreparing: false,
    review: { due: review.length, total: review.length + 3 },
    woodpecker: sets.length ? setView(sets[sets.length - 1]) : null,
    flash: flashStats(),
    masterGames: 8180,
  }));
  register("patterns_prepare", () => 0);
  register("pattern_puzzle", () => puzzle(`p${Date.now()}`));
  register("pattern_demo", (a) => script("Example: Forks", PUZZLE.fen, `Here is an example of ${a.pattern === "fork" ? "forks" : a.pattern}. Watch the move before it.`));
  register("pattern_review_due", () => review.map(puzzle));
  register("pattern_review_grade", (a) => {
    review = review.filter((id) => id !== a.puzzleId);
    return null;
  });
  register("woodpecker_sets", () => [...sets].reverse().map(setView));
  register("woodpecker_create", (a) => {
    const s = { id: sets.length + 1, name: a.name as string, patterns: a.patterns as string[], ids: Array.from({ length: a.size as number }, (_, i) => `w${i}`), attempts: [] };
    sets.push(s);
    return setView(s);
  });
  register("woodpecker_next", (a) => {
    const s = sets.find((x) => x.id === a.setId)!;
    const view = setView(s);
    return { set: view, puzzle: puzzle(s.ids[view.position]) };
  });
  register("woodpecker_record", (a) => {
    const s = sets.find((x) => x.id === a.setId)!;
    s.attempts.push({ cycle: setView(s).cycle, solved: a.solved as boolean, ms: a.ms as number });
    if (s.patterns.includes("fork")) forkStats = { ...forkStats, attempts: forkStats.attempts + 1 };
    return setView(s);
  });
  register("woodpecker_delete", (a) => {
    const i = sets.findIndex((x) => x.id === a.setId);
    if (i >= 0) sets.splice(i, 1);
    return null;
  });
  register("flash_stats", flashStats);
  register("flash_next", (a) => ({ id: `flash-${flash.length}`, fen: "8/5k2/8/3K4/8/8/4R3/8 w - - 0 1", pieces: 3, level: a.level, source: "Capablanca – Lasker, 1921" }));
  register("flash_record", (a) => {
    const squares = (b: string) => b.split(" ")[0].replace(/\d/g, (d) => ".".repeat(Number(d))).replace(/\//g, "");
    const real = squares(a.fen as string);
    const guess = squares(a.guess as string);
    let correct = 0;
    let wrong = 0;
    let missed = 0;
    let extra = 0;
    for (let i = 0; i < 64; i++) {
      if (real[i] === "." && guess[i] === ".") continue;
      if (real[i] === guess[i]) correct++;
      else if (real[i] === ".") {
        wrong++;
        extra++;
      } else if (guess[i] === ".") missed++;
      else wrong++;
    }
    const pieces = [...real].filter((c) => c !== ".").length;
    const accuracy = correct / Math.max(1, pieces + extra);
    flash.push({ level: a.level as number, accuracy });
    return { correct, wrong, missed, accuracy };
  });
  register("structure_question", (): StructureQuestion => ({
    id: `1:${Date.now()}`,
    fen: CARLSBAD_FEN,
    lastMove: null,
    game: "Botvinnik – Keres, 1952",
    structure: "carlsbad",
    owner: "white",
    toMove: "white",
    choices: [
      { id: "iqp", title: "Isolated queen's pawn" },
      { id: "carlsbad", title: "Carlsbad structure" },
      { id: "frenchChain", title: "French pawn chain" },
      { id: "hedgehog", title: "Hedgehog" },
    ],
    plans: [
      "Keep the pieces on and use the space.",
      "The minority attack: push the b-pawn up to b5.",
      "Stay compact behind the pawns.",
    ],
    planAnswer: 1,
    continuation: ["Rab1", "a5"],
  }));
  register("structure_answer", () => null);
  register("structure_explain", () => script("Carlsbad structure", CARLSBAD_FEN, "This is the Carlsbad structure. From the Queen's Gambit Exchange."));
}
