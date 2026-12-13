// A tactics lesson: the coach demonstrates the theme on an example, then ten
// puzzles at your level. A miss is explained on the board, and the solution
// shown.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Progress, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconPlayerTrackNext, IconX } from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow } from "../board/Board";
import { commands, notifyError, unwrap, type Puzzle, type Side } from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { usePositionInfo } from "../lib/usePositionInfo";
import { playSound } from "../lib/sounds";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { pause } from "./speak";
import { useStudy, type StudyView } from "./store";

const OWNER = "study-tactics";
const PUZZLES = 10;
type Phase = "loading" | "demo" | "opponent" | "solving" | "wrong" | "solved" | "failed" | "done" | "empty";

export function TacticsLesson({ theme, title, openingTags, back }: { theme: string | null; title: string; openingTags: string[] | null; back: StudyView }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [puzzle, setPuzzle] = useState<Puzzle | null>(null);
  const [fen, setFen] = useState<string | null>(null);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [index, setIndex] = useState(1);
  const [phase, setPhase] = useState<Phase>("loading");
  const [count, setCount] = useState(0);
  const [solved, setSolved] = useState(0);
  const failed = useRef(false);
  const info = usePositionInfo(fen ?? undefined);
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  const coachStatus = useCoach((s) => (s.owner === OWNER ? s.status : "idle"));
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  const fetchPuzzle = useCallback(async () => (await unwrap(commands.studyTacticPuzzle(theme, openingTags))) ?? null, [theme, openingTags]);

  /** Set a puzzle up: its position, then the opponent's move. */
  const begin = useCallback(async (p: Puzzle) => {
    failed.current = false;
    setPuzzle(p);
    setIndex(1);
    setFen(p.fen);
    setLastMove(null);
    setPhase("opponent");
    await pause(500, new AbortController().signal);
    const applied = await applyMove(p.fen, p.moves[0]);
    setFen(applied.position.fen);
    setLastMove(applied.uci);
    setPhase("solving");
  }, []);

  // Start: the coach's example first (for a theme), then the first puzzle.
  useEffect(() => {
    void (async () => {
      try {
        const first = await fetchPuzzle();
        if (!first) return setPhase("empty");
        if (theme) {
          setPhase("demo");
          const script = await unwrap(commands.studyTacticDemo(first.id, theme));
          useCoach.getState().play(script, OWNER);
          return;
        }
        await begin(first);
      } catch (e) {
        notifyError("The lesson couldn't start", e);
        setPhase("empty");
      }
    })();
  }, [fetchPuzzle, theme, begin]);

  // After the example, the first puzzle to solve.
  useEffect(() => {
    if (phase !== "demo" || coachStatus !== "done") return;
    void fetchPuzzle().then((p) => (p ? begin(p) : setPhase("empty")));
  }, [phase, coachStatus, fetchPuzzle, begin]);

  async function finishPuzzle(ok: boolean) {
    if (!puzzle) return;
    void commands.puzzleFinish(puzzle.id, ok);
    setCount((c) => c + 1);
    if (ok) setSolved((s) => s + 1);
    setPhase(ok ? "solved" : "failed");
  }

  async function next() {
    useCoach.getState().stop();
    if (count >= PUZZLES) return setPhase("done");
    const p = await fetchPuzzle().catch(() => null);
    if (p) await begin(p);
    else setPhase("done");
  }

  async function onMove(uci: string): Promise<boolean> {
    if (!puzzle || !fen || (phase !== "solving" && phase !== "wrong")) return false;
    const r = await commands.puzzleCheck(puzzle.id, index, uci);
    if (r.status === "error") return false;
    if (r.data.correct) {
      const applied = await applyMove(fen, uci);
      setFen(applied.position.fen);
      setLastMove(applied.uci);
      if (r.data.done) {
        playSound("correct");
        await finishPuzzle(!failed.current);
        return true;
      }
      setPhase("solving");
      if (r.data.reply) {
        await pause(400, new AbortController().signal);
        const replied = await applyMove(applied.position.fen, r.data.reply);
        setFen(replied.position.fen);
        setLastMove(replied.uci);
      }
      setIndex(index + 2);
      return true;
    }
    playSound("wrong");
    if (!failed.current) {
      failed.current = true;
      const coach = useCoach.getState();
      coach.setLoading(OWNER, "Looking at your move…");
      const e = await commands.coachExplainMove({ fenBefore: fen, lastMoveBefore: lastMove, played: uci, known: null, returnFen: fen, returnLastMove: lastMove, coachId: null });
      coach.setLoading(OWNER, null);
      if (e.status === "ok") coach.play(e.data, OWNER);
    }
    setPhase("wrong");
    return false;
  }

  const solver: Side = puzzle ? (puzzle.fen.split(" ")[1] === "w" ? "black" : "white") : "white";
  const arrows: Arrow[] = phase === "wrong" && puzzle ? [{ uci: puzzle.moves[index], brush: "green" }] : [];

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? fen ?? "8/8/8/8/8/8/8/8 w - - 0 1"}
          loading={phase === "loading" ? "Finding a puzzle…" : null}
          orientation={solver}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && (phase === "solving" || phase === "wrong") ? info?.dests : {}}
          movableColor={coachBoard.active ? undefined : solver}
          lastMove={coachBoard.active ? coachBoard.lastMove : lastMove}
          check={!coachBoard.active && info?.check}
          arrows={coachBoard.active ? coachBoard.arrows : arrows}
          circles={coachBoard.circles}
          coaching={coachBoard.active}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={onMove}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go(back)} style={{ alignSelf: "flex-start" }}>
          Back
        </Button>
        <Title order={4}>{title}</Title>
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            Puzzle {Math.min(count + (phase === "solved" || phase === "failed" ? 0 : 1), PUZZLES)} of {PUZZLES}
          </Text>
          <Text size="xs" c="dimmed">
            {solved} solved
          </Text>
        </Group>
        <Progress value={(count / PUZZLES) * 100} size="xs" />
        <Alert
          variant="light"
          color={phase === "solved" || phase === "done" ? "green" : phase === "wrong" || phase === "failed" ? "orange" : "blue"}
          icon={phase === "solved" ? <IconCheck size={18} /> : phase === "wrong" || phase === "failed" ? <IconX size={18} /> : undefined}
          aria-live="polite"
        >
          {phase === "loading" && "Finding a puzzle…"}
          {phase === "demo" && "Watch the coach's example first."}
          {phase === "opponent" && "Your opponent moves…"}
          {phase === "solving" && `Find the best move for ${solver === "white" ? "White" : "Black"}.`}
          {phase === "wrong" && "Not this one. The green arrow shows the move: play it to go on."}
          {phase === "solved" && "Solved!"}
          {phase === "failed" && "Solved with help. It counts as a miss."}
          {phase === "done" && `Lesson done: ${solved} of ${count} solved.`}
          {phase === "empty" && "No puzzles were found for this lesson. Is the puzzle database downloaded (Puzzles screen)?"}
        </Alert>
        {(phase === "solved" || phase === "failed") && (
          <Button leftSection={<IconPlayerTrackNext size={16} />} onClick={() => void next()}>
            {count >= PUZZLES ? "Finish" : "Next puzzle"}
          </Button>
        )}
        {phase === "demo" && coachStatus !== "done" && (
          <Button size="xs" variant="default" onClick={() => useCoach.getState().stop()}>
            Skip the example
          </Button>
        )}
        {phase === "done" && <Button onClick={() => go(back)}>Back</Button>}
        {caption && (
          <Text size="sm" className="coach-caption" aria-live="polite">
            {caption}
          </Text>
        )}
      </div>
    </div>
  );
}
