// Solving one puzzle on the board, shared by pattern lessons, the
// missed-pattern review and Woodpecker cycles: the opponent's move, then the
// user's moves checked one by one. A wrong move shows the right one as a
// green arrow (play it to go on) and, if asked, the coach explains the miss.
// The time runs from the opponent's move to the solution, or to the first
// miss.

import { useCallback, useEffect, useRef, useState } from "react";
import type { Arrow } from "../board/Board";
import { commands, type Puzzle, type Side } from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { playSound } from "../lib/sounds";
import { useCoach } from "../stores/coach";

export type SolvePhase = "idle" | "opponent" | "solving" | "wrong" | "solved" | "failed";

export interface SolveResult {
  puzzle: Puzzle;
  /** Solved without a wrong move. */
  solved: boolean;
  ms: number;
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export function usePuzzleSolver({
  owner,
  explainMisses,
  onDone,
  opponentDelay = 500,
}: {
  owner: string;
  /** The coach shows why a wrong move fails (lessons); Woodpecker keeps the pace. */
  explainMisses: boolean;
  onDone: (r: SolveResult) => void;
  opponentDelay?: number;
}) {
  const [puzzle, setPuzzle] = useState<Puzzle | null>(null);
  const [fen, setFen] = useState<string | null>(null);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [index, setIndex] = useState(1);
  const [phase, setPhase] = useState<SolvePhase>("idle");
  const failed = useRef(false);
  const startedAt = useRef(0);
  const missMs = useRef<number | null>(null);
  // Bumped for each puzzle: steps of an older one stop instead of touching it.
  const generation = useRef(0);
  const done = useRef(onDone);
  done.current = onDone;

  useEffect(
    () => () => {
      generation.current++;
    },
    [],
  );

  const begin = useCallback(
    async (p: Puzzle) => {
      const gen = ++generation.current;
      failed.current = false;
      missMs.current = null;
      setPuzzle(p);
      setIndex(1);
      setFen(p.fen);
      setLastMove(null);
      setPhase("opponent");
      await wait(opponentDelay);
      if (generation.current !== gen) return;
      const applied = await applyMove(p.fen, p.moves[0]);
      if (generation.current !== gen) return;
      setFen(applied.position.fen);
      setLastMove(applied.uci);
      startedAt.current = Date.now();
      setPhase("solving");
    },
    [opponentDelay],
  );

  /** Time on the puzzle so far (0 before it starts). */
  const elapsed = useCallback(() => (startedAt.current && (phase === "solving" || phase === "wrong") ? Date.now() - startedAt.current : 0), [phase]);

  const onMove = useCallback(
    async (uci: string): Promise<boolean> => {
      if (!puzzle || !fen || (phase !== "solving" && phase !== "wrong")) return false;
      const gen = generation.current;
      const r = await commands.puzzleCheck(puzzle.id, index, uci);
      if (r.status === "error" || generation.current !== gen) return false;
      if (r.data.correct) {
        const applied = await applyMove(fen, uci);
        if (generation.current !== gen) return false;
        setFen(applied.position.fen);
        setLastMove(applied.uci);
        if (r.data.done) {
          playSound("correct");
          const ms = missMs.current ?? Date.now() - startedAt.current;
          setPhase(failed.current ? "failed" : "solved");
          done.current({ puzzle, solved: !failed.current, ms });
          return true;
        }
        setPhase("solving");
        if (r.data.reply) {
          await wait(400);
          if (generation.current !== gen) return true;
          const replied = await applyMove(applied.position.fen, r.data.reply);
          if (generation.current !== gen) return true;
          setFen(replied.position.fen);
          setLastMove(replied.uci);
        }
        setIndex(index + 2);
        return true;
      }
      playSound("wrong");
      if (!failed.current) {
        failed.current = true;
        missMs.current = Date.now() - startedAt.current;
        if (explainMisses) {
          const coach = useCoach.getState();
          coach.setLoading(owner, "Looking at your move…");
          const e = await commands.coachExplainMove({ fenBefore: fen, lastMoveBefore: lastMove, played: uci, known: null, returnFen: fen, returnLastMove: lastMove, coachId: null });
          coach.setLoading(owner, null);
          if (e.status === "ok" && generation.current === gen) coach.play(e.data, owner);
        }
      }
      setPhase("wrong");
      return false;
    },
    [puzzle, fen, phase, index, lastMove, owner, explainMisses],
  );

  const solver: Side = puzzle ? (puzzle.fen.split(" ")[1] === "w" ? "black" : "white") : "white";
  const arrows: Arrow[] = phase === "wrong" && puzzle ? [{ uci: puzzle.moves[index], brush: "green" }] : [];
  return { puzzle, fen, lastMove, phase, solver, arrows, begin, onMove, elapsed };
}
