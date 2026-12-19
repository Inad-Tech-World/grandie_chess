// Mock play-style training: one positional unit with a lesson and a plan to
// carry out, one structure to play, "Find the plan" with a Karpov moment, and
// the positional coach's Plan button.

import type { CoachScript, GuessResult, PlanMoment, PlayStyle } from "../../bindings";
import type { MockHelpers, Register } from "./index";

/** A Sveshnikov: d5 is White's outpost, Nd5 takes it. */
const OUTPOST = "r1bqkb1r/5ppp/p1np1n2/1p2p1B1/4P3/N1N5/PPP2PPP/R2QKB1R w KQkq - 0 9";
const CLEAR_D5 = "r4rk1/1p2bppp/p2p1n2/4p3/4P3/2N1B3/PPP2PPP/R4RK1 w - - 0 1";
const CARLSBAD = "r1bqrnk1/pp2bppp/2p2n2/3p2B1/3P4/2NBPN2/PPQ2PPP/R4RK1 w - - 8 11";

const STYLE: PlayStyle = {
  id: "positional",
  title: "Positional play",
  tagline: "Win with structure, outposts and plans, not only tactics.",
  description: "Positional players win by small, lasting advantages. The coach shows each idea on the board, then you carry out the plan yourself.",
  units: [
    {
      id: "outposts",
      title: "Outposts and weak squares",
      summary: "A square no enemy pawn can attack is a home for your pieces.",
      lessons: [{ id: "the-d5-outpost", title: "The hole on d5" }],
      practice: [
        {
          id: "clear-the-way-to-d5",
          title: "Clear the way to d5",
          fen: CLEAR_D5,
          side: "white",
          goal: "knight to d5 in 6",
          goalText: "Get a knight to d5 within 6 moves, and keep a good position.",
          par: 4,
          intro: "d5 is a perfect square for your knight, but the knight on f6 guards it. Remove its last defender and settle there.",
          hints: ["Your dark-squared bishop can trade itself for the knight on f6.", "Bg5, then Bxf6, then Nd5."],
        },
      ],
    },
  ],
  structures: [
    { id: "carlsbad", title: "Carlsbad structure", side: "white", fen: CARLSBAD, moves: "1. d4 d5 2. c4 e6 3. Nc3 Nf6", summary: "Play the minority attack with the b-pawn." },
  ],
};

function script(id: string, title: string, fen: string, steps: CoachScript["steps"]): CoachScript {
  return { id, coachId: "stockfish", title, startFen: fen, startLastMove: null, returnFen: fen, returnLastMove: null, steps, aiNarrated: false, notice: null };
}

export function install(register: Register, h: MockHelpers) {
  const afterNd5 = h.apply(OUTPOST, "c3d5").position.fen;
  let moments = 0;

  register("study_styles", () => [STYLE]);
  register("study_style_lesson", () =>
    script("style-lesson", "The hole on d5", OUTPOST, [
      { type: "shapes", shapes: [{ orig: "d5", dest: null, brush: "green" }] },
      { type: "say", id: "s1", role: "intro", text: "No black pawn can ever attack d5 again: that is an outpost." },
      { type: "move", uci: "c3d5", san: "Nd5", fen: afterNd5 },
      { type: "say", id: "s2", role: "idea", text: "Nd5. The knight lands on the outpost." },
      { type: "back", fen: OUTPOST, lastMove: null },
      { type: "shapes", shapes: [] },
      { type: "say", id: "s3", role: "summary", text: "Look for holes in your opponent's camp, and put a knight on them." },
    ]),
  );
  register("study_plan_sources", () => [
    { id: "Capablanca", name: "José Raúl Capablanca", games: 1 },
    { id: "Karpov", name: "Anatoly Karpov", games: 1 },
    { id: "Petrosian", name: "Tigran Petrosian", games: 0 },
  ]);
  register("study_plan_moment", (): PlanMoment => {
    moments += 1;
    return { id: `m${moments}`, gameId: 1, ply: 16, fen: OUTPOST, lastMove: null, masterMove: "c3d5", masterName: "Karpov", side: "white", game: "Karpov – Example, 1980" };
  });
  register("study_plan_guess", (a): GuessResult => {
    const exact = a.guess === a.masterMove;
    const guessSan = h.apply(a.fen as string, a.guess as string).san;
    return {
      points: exact ? 3 : 0,
      verdict: exact ? "exact" : "miss",
      guessSan,
      masterSan: "Nd5",
      guessWin: exact ? 55 : 40,
      masterWin: 55,
      script: script("plan", "Karpov's idea: Nd5", OUTPOST, [
        { type: "move", uci: "c3d5", san: "Nd5", fen: afterNd5 },
        { type: "say", id: "ps1", role: "idea", text: "Why Nd5? Karpov's knight takes the outpost on d5: no pawn can ever chase it away." },
        { type: "back", fen: OUTPOST, lastMove: null },
      ]),
    };
  });
  register("coach_positional_plan", (a) =>
    script("plan", "The plan", a.fen as string, [
      { type: "say", id: "s1", role: "intro", text: "Here is how I read the position for White." },
      { type: "say", id: "s2", role: "idea", text: "The c-file is open: a rook belongs there." },
    ]),
  );
}
