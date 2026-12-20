// A pattern lesson: the coach demonstrates the pattern on an example, then
// ten puzzles at your level, each one timed. A miss is explained on the
// board and comes back later in the missed-pattern review. The review itself
// runs here too: the puzzles due again, without the demo, graded by outcome
// and time.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Alert, Badge, Button, Group, List, Progress, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconPlayerTrackNext, IconX } from "@tabler/icons-react";
import { Board, useBoardSize } from "../board/Board";
import { commands, notifyError, unwrap, type Pattern, type Puzzle } from "../lib/api";
import { usePositionInfo } from "../lib/usePositionInfo";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { useStudy, type StudyView } from "./store";
import { usePuzzleSolver, type SolveResult } from "./usePuzzleSolver";
import { forSide, mainPattern, seconds, usePatternCatalog } from "./patterns";

const OWNER = "study-patterns";
const PUZZLES = 10;
type Stage = "loading" | "demo" | "puzzle" | "done" | "empty";

export function PatternLesson({
  pattern,
  title,
  openingTags,
  back,
  review = false,
}: {
  pattern: string | null;
  title: string;
  openingTags: string[] | null;
  back: StudyView;
  /** The missed-pattern review instead of a lesson. */
  review?: boolean;
}) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const catalog = usePatternCatalog();
  const [stage, setStage] = useState<Stage>("loading");
  const [results, setResults] = useState<SolveResult[]>([]);
  const queue = useRef<Puzzle[]>([]);
  const [total, setTotal] = useState(review ? 0 : PUZZLES);
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  const coachStatus = useCoach((s) => (s.owner === OWNER ? s.status : "idle"));
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  const record = useCallback(
    (r: SolveResult) => {
      setResults((all) => [...all, r]);
      if (review) void commands.patternReviewGrade(r.puzzle.id, r.solved, r.ms);
      else void commands.puzzleFinish(r.puzzle.id, r.solved, r.ms);
    },
    [review],
  );
  const solver = usePuzzleSolver({ owner: OWNER, explainMisses: true, onDone: record });
  const begin = solver.begin;
  const info = usePositionInfo(solver.fen ?? undefined);
  const demoOver = useRef(false);

  const fetchPuzzle = useCallback(async (): Promise<Puzzle | null> => {
    if (review) return queue.current.shift() ?? null;
    return (await unwrap(commands.patternPuzzle(pattern, openingTags))) ?? null;
  }, [review, pattern, openingTags]);

  const start = useCallback(
    async (p: Puzzle) => {
      setStage("puzzle");
      await begin(p);
    },
    [begin],
  );

  // Start: the review's queue, or the coach's example (for a pattern), then the first puzzle.
  useEffect(() => {
    void (async () => {
      try {
        if (review) {
          queue.current = await unwrap(commands.patternReviewDue(20));
          setTotal(queue.current.length);
        }
        const first = await fetchPuzzle();
        if (!first) return setStage("empty");
        if (pattern && !review) {
          setStage("demo");
          const script = await unwrap(commands.patternDemo(first.id, pattern));
          useCoach.getState().play(script, OWNER);
          return;
        }
        await start(first);
      } catch (e) {
        notifyError("The lesson couldn't start", e);
        setStage("empty");
      }
    })();
    // Once, on opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** The example is over (or skipped): the first puzzle to solve. */
  const afterDemo = useCallback(() => {
    if (demoOver.current) return;
    demoOver.current = true;
    void fetchPuzzle().then((p) => (p ? start(p) : setStage("empty")));
  }, [fetchPuzzle, start]);
  useEffect(() => {
    if (stage === "demo" && coachStatus === "done") afterDemo();
  }, [stage, coachStatus, afterDemo]);

  function skipDemo() {
    // Stopping leaves the coach "idle", not "done": go on from here.
    useCoach.getState().stop();
    afterDemo();
  }

  async function next() {
    useCoach.getState().stop();
    if (results.length >= total) return setStage("done");
    const p = await fetchPuzzle().catch(() => null);
    if (p) await start(p);
    else setStage("done");
  }

  const current: Pattern | null = useMemo(() => {
    if (!catalog) return null;
    if (pattern) return catalog.patterns.find((p) => p.id === pattern) ?? null;
    return solver.puzzle ? mainPattern(catalog.patterns, solver.puzzle.themes) : null;
  }, [catalog, pattern, solver.puzzle]);

  const phase = solver.phase;
  const topic = !!pattern && !review;
  const finished = phase === "solved" || phase === "failed";
  const last = results[results.length - 1];
  const solvedCount = results.filter((r) => r.solved).length;
  const solvedTimes = results.filter((r) => r.solved).map((r) => r.ms).sort((a, b) => a - b);
  const median = solvedTimes.length ? solvedTimes[Math.floor(solvedTimes.length / 2)] : null;
  const counter = Math.min(results.length + (finished ? 0 : 1), Math.max(total, 1));

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? solver.fen ?? "8/8/8/8/8/8/8/8 w - - 0 1"}
          loading={stage === "loading" ? "Finding a puzzle…" : null}
          orientation={solver.solver}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && (phase === "solving" || phase === "wrong") ? info?.dests : {}}
          movableColor={coachBoard.active ? undefined : solver.solver}
          lastMove={coachBoard.active ? coachBoard.lastMove : solver.lastMove}
          check={!coachBoard.active && info?.check}
          arrows={coachBoard.active ? coachBoard.arrows : solver.arrows}
          circles={coachBoard.circles}
          coaching={coachBoard.active}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={solver.onMove}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go(back)} style={{ alignSelf: "flex-start" }}>
          Back
        </Button>
        <Title order={4}>{title}</Title>
        {total > 0 && (
          <>
            <Group justify="space-between">
              <Text size="xs" c="dimmed">
                {review ? "Review" : "Puzzle"} {counter} of {total}
              </Text>
              <Text size="xs" c="dimmed">
                {solvedCount} solved{median !== null ? ` · median ${seconds(median)}` : ""}
              </Text>
            </Group>
            <Progress value={(results.length / total) * 100} size="xs" />
          </>
        )}
        <Alert
          variant="light"
          color={phase === "solved" || stage === "done" ? "green" : phase === "wrong" || phase === "failed" ? "orange" : "blue"}
          icon={phase === "solved" ? <IconCheck size={18} /> : phase === "wrong" || phase === "failed" ? <IconX size={18} /> : undefined}
          aria-live="polite"
        >
          {stage === "loading" && "Finding a puzzle…"}
          {stage === "demo" && "Watch the coach's example first."}
          {stage === "puzzle" && phase === "opponent" && "Your opponent moves…"}
          {stage === "puzzle" && phase === "solving" && `Find the best move for ${solver.solver === "white" ? "White" : "Black"}.`}
          {stage === "puzzle" && phase === "wrong" && "Not this one. The green arrow shows the move: play it to go on."}
          {stage === "puzzle" && phase === "solved" && last && `Solved in ${seconds(last.ms)}!`}
          {stage === "puzzle" && phase === "failed" && (review ? "Missed again: it comes back soon." : "Solved with help. It counts as a miss and comes back in your review.")}
          {stage === "done" &&
            (review
              ? `Review done: ${solvedCount} of ${results.length} solved.`
              : `Lesson done: ${solvedCount} of ${results.length} solved${median !== null ? `, median time ${seconds(median)}` : ""}.`)}
          {stage === "empty" &&
            (review ? "Nothing to review right now. Missed puzzles come back here when they are due." : "No puzzles were found for this lesson. Is the puzzle database downloaded (Puzzles screen)?")}
        </Alert>
        {finished && stage === "puzzle" && (
          <Button leftSection={<IconPlayerTrackNext size={16} />} onClick={() => void next()}>
            {results.length >= total ? "Finish" : "Next puzzle"}
          </Button>
        )}
        {stage === "demo" && coachStatus !== "done" && (
          <Button size="xs" variant="default" onClick={skipDemo}>
            Skip the example
          </Button>
        )}
        {(stage === "done" || stage === "empty") && <Button onClick={() => go(back)}>Back</Button>}
        {/* A lesson's pattern is known from the start; otherwise it is named
            once the puzzle is over, since naming it first would give it away. */}
        {current && (current.signals?.length ?? 0) > 0 && (topic || finished) && (
          <div>
            <Group gap={6} mb={4}>
              <Text size="sm" fw={600}>
                What to look for
              </Text>
              {!topic && (
                <Badge size="sm" variant="light">
                  {current.title}
                </Badge>
              )}
            </Group>
            <List size="sm" spacing={2} c="dimmed">
              {/* Written from White's side: told from Black's when Black solves. */}
              {current.signals!.map((s) => (
                <List.Item key={s}>{forSide(s, solver.puzzle ? solver.solver : "white")}</List.Item>
              ))}
            </List>
          </div>
        )}
        {caption && (
          <Text size="sm" className="coach-caption" aria-live="polite">
            {caption}
          </Text>
        )}
      </div>
    </div>
  );
}
