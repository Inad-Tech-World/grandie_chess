// Mock Study mode: one opening course (Caro-Kann as Black, two lessons), a
// small endgame curriculum and tactics lessons, for e2e tests and previews.

import type { CoachScript, Course, CourseMove, GameTree, LessonScript, LessonStep, StudyCard, StudyResult, TreeNode } from "../../bindings";
import type { MockHelpers, Register } from "./index";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

const CATALOG = [
  { id: "caro-kann", group: "Black against 1.e4", side: "black", name: "Caro-Kann Defence", moves: "e4 c6", plan: [], summary: "Rock-solid.", style: "positional" },
  { id: "italian", group: "White: 1.e4", side: "white", name: "Italian Game", moves: "e4 e5 Nf3 Nc6 Bc4", plan: [], summary: "Quick development.", style: "universal" },
  { id: "kings-gambit", group: "White: 1.e4", side: "white", name: "King's Gambit", moves: "e4 e5 f4", plan: [], summary: "Sharp and romantic.", style: "dynamic" },
];

const MOCK_PUZZLE = {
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

const ENDGAMES = [
  {
    id: "basics",
    title: "Basic checkmates",
    positions: [
      {
        id: "mate-in-one",
        title: "Queen and king: the final blow",
        fen: "k7/3Q4/1K6/8/8/8/8/8 w - - 0 1",
        goal: "mate in 1",
        par: 1,
        intro: "The king is on the edge and your king guards the queen. Deliver mate, but beware of stalemate.",
        hints: ["Give check where the king guards the queen.", "The a-file is the edge."],
      },
    ],
  },
];

interface MockCourse {
  id: number;
  course: Course;
  learned: number[];
  cards: StudyCard[];
}

export function install(register: Register, h: MockHelpers) {
  const courses: MockCourse[] = [];
  const results: StudyResult[] = [];
  let nextId = 1;

  /** The mock Caro-Kann: 1.e4 c6, then 2.d4 d5 3.e5 Bf5 and 2.d4 d5 3.Nc3 dxe4. */
  function caroKann(): Course {
    const nodes: TreeNode[] = [{ id: 0, parent: null, children: [], ply: 0, fen: START, uci: null, san: null, comment: null, nags: [], clockMs: null, eval: null }];
    const add = (parent: number, uci: string) => {
      const existing = nodes[parent].children.find((c) => nodes[c].uci === uci);
      if (existing !== undefined) return existing;
      const applied = h.apply(nodes[parent].fen, uci);
      const id = nodes.length;
      nodes.push({ id, parent, children: [], ply: nodes[parent].ply + 1, fen: applied.position.fen, uci: applied.uci, san: applied.san, comment: null, nags: [], clockMs: null, eval: null });
      nodes[parent].children.push(id);
      return id;
    };
    const e4 = add(0, "e2e4");
    const start = add(e4, "c7c6");
    const d4 = add(start, "d2d4");
    const d5 = add(d4, "d7d5");
    const e5 = add(d5, "e4e5");
    const bf5 = add(e5, "c8f5");
    const nc3 = add(d5, "b1c3");
    const dxe4 = add(nc3, "d5e4");
    const mv = (node: number, byLearner: boolean, share: number): CourseMove => ({
      node,
      uci: nodes[node].uci!,
      san: nodes[node].san!,
      byLearner,
      clubShare: byLearner ? null : share,
      clubGames: 1000,
      mastersShare: byLearner ? share : null,
      mastersGames: 500,
      whiteWin: 52,
      choice: byLearner ? "masters" : null,
      others: [],
      comment: null,
    });
    const tree: GameTree = { headers: [], nodes };
    return {
      version: 1,
      name: "Caro-Kann Defence",
      openingId: "caro-kann",
      side: "black",
      tree,
      start,
      moves: [mv(d4, false, 0.7), mv(d5, true, 0.95), mv(e5, false, 0.4), mv(bf5, true, 0.8), mv(nc3, false, 0.3), mv(dxe4, true, 0.9)],
      lessons: [
        { title: "Caro-Kann Defense: Advance Variation", path: [d4, d5, e5, bf5], reach: 0.28 },
        { title: "Caro-Kann Defense: Main Line", path: [d4, d5, nc3, dxe4], reach: 0.21 },
      ],
      ratings: [1600, 1800],
      since: 2015,
      builtAt: 0,
      practice: [],
      sourceUrl: null,
    };
  }

  const find = (id: unknown) => {
    const c = courses.find((x) => x.id === id);
    if (!c) throw { kind: "notFound", message: "That course isn't in your library any more." };
    return c;
  };
  const info = (c: MockCourse) => ({
    id: c.id,
    openingId: c.course.openingId,
    name: c.course.name,
    side: c.course.side,
    source: "explorer",
    lessons: c.course.lessons.length,
    learned: c.learned.length,
    due: 0,
    newCards: c.cards.length,
    createdAt: 0,
    openedAt: 0,
  });
  const drillStats = (cards: StudyCard[]) => ({ cards: cards.length, dueNow: 0, newCards: cards.length, nextDue: null });

  register("study_catalog", () => CATALOG);
  register("study_courses", () => courses.map(info));
  register("study_course_build", async (a) => {
    const existing = courses.find((c) => c.course.openingId === a.openingId);
    if (existing) return existing.id;
    for (const done of [10, 30, 60]) {
      await h.emit("study-progress", { job: a.job, done, note: `Looking at move ${done / 10}` });
      await new Promise((r) => setTimeout(r, 60));
    }
    const id = nextId++;
    courses.push({ id, course: caroKann(), learned: [], cards: [] });
    return id;
  });
  register("study_course", (a) => {
    const c = find(a.id);
    return {
      id: c.id,
      source: "explorer",
      course: c.course,
      lessons: c.learned.map((idx) => ({ idx, learnedAt: 1, bestMistakes: 0 })),
      drill: drillStats(c.cards),
      openingTags: ["Caro-Kann_Defense"],
      positions: [{ title: "After lesson 1: Advance Variation", fen: c.course.tree.nodes[c.course.lessons[0].path[3]].fen, goal: "equalize in 15", side: "black", intro: null }],
    };
  });
  register("study_course_delete", (a) => {
    const i = courses.findIndex((c) => c.id === a.id);
    if (i >= 0) courses.splice(i, 1);
    return null;
  });
  register("study_course_rebuild", () => null);
  register("study_lesson", (a) => {
    const c = find(a.courseId);
    const lesson = c.course.lessons[a.index as number];
    const nodes = c.course.tree.nodes;
    const steps: LessonStep[] = lesson.path.map((node) => {
      const mv = c.course.moves.find((m) => m.node === node)!;
      const parent = nodes[node].parent!;
      return {
        node,
        fenBefore: nodes[parent].fen,
        lastMoveBefore: nodes[parent].uci,
        uci: mv.uci,
        san: mv.san,
        byLearner: mv.byLearner,
        known: false,
        before: mv.byLearner ? "Your move." : null,
        after: mv.byLearner ? `${mv.san} is today's main move among strong players.` : `White plays ${mv.san}, the choice of most players at your level.`,
        alternatives: [],
        hint: mv.byLearner ? "Strong players choose this move in most games." : null,
      };
    });
    const start = nodes[c.course.start];
    const script: LessonScript = {
      courseId: c.id,
      index: a.index as number,
      lessons: c.course.lessons.length,
      title: lesson.title,
      side: "black",
      startFen: start.fen,
      startLastMove: start.uci,
      openingMoves: ["e4", "c6"],
      intro: `Lesson ${(a.index as number) + 1}: ${lesson.title}.`,
      steps,
      outro: "That's the end of the lesson.",
      aiNarrated: false,
      notice: null,
    };
    return script;
  });
  register("study_lesson_done", (a) => {
    const c = find(a.courseId);
    const index = a.index as number;
    if (!c.learned.includes(index)) c.learned.push(index);
    let added = 0;
    for (const node of c.course.lessons[index].path) {
      const mv = c.course.moves.find((m) => m.node === node)!;
      if (!mv.byLearner) continue;
      const parent = c.course.tree.nodes[node].parent!;
      const key = String(parent);
      if (c.cards.some((k) => k.key === key)) continue;
      const line: string[] = [];
      for (let at: number | null = parent; at !== null && at !== 0; at = c.course.tree.nodes[at].parent) line.unshift(c.course.tree.nodes[at].uci!);
      c.cards.push({ courseId: c.id, key, fen: c.course.tree.nodes[parent].fen, line, expected: [{ uci: mv.uci, san: mv.san }], lesson: index, isNew: true });
      added++;
    }
    return added;
  });
  register("study_check_move", (a) => {
    const script: CoachScript = {
      id: `study-check-${Date.now()}`,
      coachId: "stockfish",
      title: "Not that move",
      startFen: a.fen as string,
      startLastMove: null,
      returnFen: a.fen as string,
      returnLastMove: null,
      steps: [{ type: "say", id: "s1", role: "intro", text: "That move leaves your position worse: the course move keeps it solid." }],
      aiNarrated: false,
      notice: null,
    };
    return { class: "mistake", playable: false, script };
  });
  register("study_due", (a) => (a.courseId === null ? courses.flatMap((c) => c.cards) : find(a.courseId).cards).slice(0, a.limit as number));
  register("study_grade", (a) => {
    const c = find(a.courseId);
    c.cards = c.cards.filter((k) => !(k.key === a.key && a.grade !== "again"));
    return { due: 0, stability: 1, difficulty: 5, elapsedDays: 0, scheduledDays: 1, reps: 1, lapses: 0, state: 2, lastReview: 0 };
  });
  register("study_book", () => []);
  register("study_endgames", () => ENDGAMES);
  register("study_practice_move", (a) => {
    const r = a.request as { fen: string; played: string; movesBefore: number; goal: string };
    const after = h.apply(r.fen, r.played);
    // A positional plan ("knight to d5 in 6"): carried out when a move lands there.
    const plan = r.goal.match(/^knight to ([a-h][1-8]) in/);
    if (plan) {
      const done = r.played.slice(2, 4) === plan[1];
      return {
        class: "good",
        bestSan: null,
        san: after.san,
        fenAfter: after.position.fen,
        reply: null,
        moves: r.movesBefore + 1,
        status: done ? { state: "success", message: "Plan carried out, and your position is still good!" } : { state: "ongoing" },
        judgedBy: "engine",
        script: null,
      };
    }
    const mate = r.played === "d7a7";
    return {
      class: mate ? "best" : "blunder",
      bestSan: "Qa7#",
      san: after.san,
      fenAfter: after.position.fen,
      reply: null,
      moves: r.movesBefore + 1,
      status: mate ? { state: "success", message: "Checkmate!" } : { state: "failure", message: r.played === "d7c7" ? "That's a draw: the win slipped away." : "No mate in 1." },
      judgedBy: "tablebase",
      script: null,
    };
  });
  register("study_practice_hint", () => ({ uci: "d7a7", san: "Qa7#" }));
  register("study_record", (a) => {
    results.push(a.result as StudyResult);
    return null;
  });
  register("study_results", (a) => results.filter((r) => r.kind === a.kind));
  register("study_tactic_themes", () => [
    { theme: { id: "fork", title: "Forks", description: "One piece attacks two at once.", track: "middlegame" }, available: 1200, attempts: 4, solved: 2 },
    { theme: { id: "pin", title: "Pins", description: "A piece can't move.", track: "middlegame" }, available: 900, attempts: 0, solved: 0 },
    { theme: { id: "rookEndgame", title: "Rook endgames", description: "The most common endgames.", track: "endgame" }, available: 800, attempts: 0, solved: 0 },
  ]);
  register("study_tactic_puzzle", () => MOCK_PUZZLE);
  register("study_tactic_demo", () => ({
    id: `demo-${Date.now()}`,
    coachId: "stockfish",
    title: "Example",
    startFen: MOCK_PUZZLE.fen,
    startLastMove: null,
    returnFen: MOCK_PUZZLE.fen,
    returnLastMove: null,
    steps: [{ type: "say", id: "s1", role: "intro", text: "Here is an example of forks. Watch the move before it." }],
    aiNarrated: false,
    notice: null,
  }));
  register("study_import", () => {
    throw { kind: "notFound", message: "That study wasn't found, or it isn't public." };
  });
  register("study_overview", () => ({
    courses: courses.map(info),
    drill: drillStats(courses.flatMap((c) => c.cards)),
    endgamesTotal: 1,
    endgamesSolved: results.filter((r) => r.kind === "endgame" && r.success).length > 0 ? 1 : 0,
    endgameStars: results.filter((r) => r.kind === "endgame" && r.success).reduce((n, r) => Math.max(n, r.stars ?? 0), 0),
    positions: { tries: 0, successes: 0 },
    themes: [{ theme: "fork", attempts: 4, solved: 2 }],
  }));
}
