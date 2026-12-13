// An interactive lesson, like a Lichess interactive lesson: the coach plays
// and explains the opponent's moves; on your turn it waits for your move,
// with hints (the piece, then the arrow); a wrong move is explained on the
// board and you try again. "Watch" plays the whole lesson as a
// demonstration.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Badge, Button, Group, Progress, ScrollArea, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconBulb, IconCheck, IconPlayerPause, IconPlayerPlay, IconX } from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow, type Circle } from "../board/Board";
import { commands, notifyError, type LessonScript, type LessonStep } from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { usePositionInfo } from "../lib/usePositionInfo";
import { playSound } from "../lib/sounds";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { pause, sayAndWait } from "./speak";
import { useStudy } from "./store";

const OWNER = "study-lesson";

type Phase = "loading" | "running" | "waiting" | "wrong" | "done";

interface Line {
  text: string;
  kind: "coach" | "good" | "bad" | "info";
}

export function LessonPlayer({ courseId, index, watch }: { courseId: number; index: number; watch: boolean }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [lesson, setLesson] = useState<LessonScript | null>(null);
  const [phase, setPhase] = useState<Phase>("loading");
  const [step, setStep] = useState(0);
  const [fen, setFen] = useState<string | null>(null);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [lines, setLines] = useState<Line[]>([]);
  const [hint, setHint] = useState(0);
  const [mistakes, setMistakesState] = useState(0);
  const mistakesRef = useRef(0);
  const setMistakes = (f: (m: number) => number) => {
    mistakesRef.current = f(mistakesRef.current);
    setMistakesState(mistakesRef.current);
  };
  const [hints, setHints] = useState(0);
  const [added, setAdded] = useState<number | null>(null);
  const [paused, setPaused] = useState(false);
  const run = useRef<AbortController | null>(null);
  const fenRef = useRef<string | null>(null);
  const info = usePositionInfo(fen ?? undefined);

  const note = (text: string, kind: Line["kind"] = "coach") => setLines((l) => [...l, { text, kind }]);
  const setBoard = (f: string, last: string | null) => {
    fenRef.current = f;
    setFen(f);
    setLastMove(last);
  };

  useEffect(() => {
    void commands.studyLesson(courseId, index).then((r) => {
      if (r.status === "ok") setLesson(r.data);
      else {
        notifyError("The lesson couldn't be opened", r.error);
        go({ kind: "course", courseId });
      }
    });
    return () => {
      run.current?.abort();
      useCoach.getState().release(OWNER);
    };
  }, [courseId, index, go]);

  /** Play the lesson from step `from` until the learner's turn or the end. */
  const advance = useCallback(
    async (l: LessonScript, from: number, intro: boolean) => {
      run.current?.abort();
      const ctrl = new AbortController();
      run.current = ctrl;
      const { signal } = ctrl;
      setPhase("running");
      if (intro) {
        note(l.intro);
        await sayAndWait(OWNER, l.intro, signal);
      }
      for (let i = from; i < l.steps.length; i++) {
        if (signal.aborted) return;
        const s = l.steps[i];
        setStep(i);
        setHint(0);
        if (s.byLearner && !s.known && !watch) {
          if (s.before) note(s.before, "info");
          setPhase("waiting");
          if (s.before) await sayAndWait(OWNER, s.before, signal);
          return;
        }
        await pause(s.known ? 350 : 500, signal);
        if (signal.aborted) return;
        const applied = await applyMove(fenRef.current ?? s.fenBefore, s.uci);
        setBoard(applied.position.fen, applied.uci);
        if (s.known) continue;
        note(s.after);
        await sayAndWait(OWNER, s.after, signal);
      }
      if (signal.aborted) return;
      setStep(l.steps.length);
      setPhase("done");
      note(l.outro);
      if (!watch) {
        const r = await commands.studyLessonDone(courseId, index, mistakesRef.current);
        if (r.status === "ok") setAdded(r.data);
      }
      await sayAndWait(OWNER, l.outro, signal);
    },
    [watch, courseId, index],
  );

  // Start: the board at the course's start, then the intro.
  useEffect(() => {
    if (!lesson) return;
    setBoard(lesson.startFen, lesson.startLastMove);
    void advance(lesson, 0, true);
  }, [lesson, advance]);

  const current: LessonStep | undefined = lesson?.steps[step];

  async function onMove(uci: string): Promise<boolean> {
    if (!lesson || !current || (phase !== "waiting" && phase !== "wrong") || !fenRef.current) return false;
    const before = fenRef.current;
    if (uci === current.uci || uci.slice(0, 4) === current.uci.slice(0, 4)) {
      playSound("correct");
      const applied = await applyMove(before, current.uci, { sound: false });
      setBoard(applied.position.fen, applied.uci);
      note(current.after, "good");
      const ctrl = new AbortController();
      run.current = ctrl;
      setPhase("running");
      await sayAndWait(OWNER, current.after, ctrl.signal);
      if (!ctrl.signal.aborted) void advance(lesson, step + 1, false);
      return true;
    }
    const alt = current.alternatives.find((a) => a.uci === uci);
    if (alt?.comment) {
      playSound("wrong");
      setMistakes((m) => m + 1);
      setPhase("wrong");
      note(`${alt.san}: ${alt.comment}`, "bad");
      void sayAndWait(OWNER, alt.comment, new AbortController().signal);
      return false;
    }
    if (alt) {
      note(`${alt.san} is also played by strong players, but this course plays another move here. Try again.`, "info");
      return false;
    }
    playSound("wrong");
    setPhase("wrong");
    const line = lesson.steps.slice(step, step + 6).map((s) => s.san);
    const coach = useCoach.getState();
    coach.setLoading(OWNER, "Looking at your move…");
    const r = await commands.studyCheckMove(before, uci, lastMove, line);
    coach.setLoading(OWNER, null);
    if (r.status === "error") {
      notifyError("The coach couldn't check the move", r.error);
      return false;
    }
    if (r.data.playable) {
      note("That move is playable, but it isn't this course's move. Try again: the course plays the main line here.", "info");
      return false;
    }
    setMistakes((m) => m + 1);
    setHint(2);
    note("Not this one. Watch why, then try again.", "bad");
    if (r.data.script) coach.play(r.data.script, OWNER);
    return false;
  }

  function showHint() {
    setHint((h) => Math.min(2, h + 1));
    setHints((n) => n + 1);
  }

  function togglePause() {
    const coach = useCoach.getState();
    if (paused) coach.resume();
    else coach.pause();
    setPaused(!paused);
  }

  const learnerTurn = phase === "waiting" || phase === "wrong";
  const arrows: Arrow[] = learnerTurn && current && hint >= 2 ? [{ uci: current.uci, brush: "green" }] : [];
  const circles: Circle[] = learnerTurn && current && hint === 1 ? [{ square: current.uci.slice(0, 2), brush: "green" }] : [];
  const total = lesson?.steps.length ?? 1;

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? fen ?? lesson?.startFen ?? "8/8/8/8/8/8/8/8 w - - 0 1"}
          loading={phase === "loading" ? "Preparing the lesson…" : null}
          orientation={lesson?.side ?? "white"}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && learnerTurn ? info?.dests : {}}
          movableColor={coachBoard.active || !learnerTurn ? undefined : lesson?.side}
          lastMove={coachBoard.active ? coachBoard.lastMove : lastMove}
          check={!coachBoard.active && info?.check}
          arrows={coachBoard.active ? coachBoard.arrows : arrows}
          circles={coachBoard.active ? coachBoard.circles : circles}
          coaching={coachBoard.active}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={onMove}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "course", courseId })} style={{ alignSelf: "flex-start" }}>
          Course
        </Button>
        <div>
          <Group gap="xs">
            <Title order={4}>{lesson ? `Lesson ${index + 1}: ${lesson.title}` : "Lesson"}</Title>
            {watch && <Badge variant="light">Watching</Badge>}
          </Group>
          {lesson && lesson.openingMoves.length > 0 && (
            <Text size="xs" c="dimmed">
              From {lesson.openingMoves.map((m, i) => (i % 2 === 0 ? `${i / 2 + 1}.${m}` : m)).join(" ")}
            </Text>
          )}
          <Progress value={(Math.min(step, total) / Math.max(1, total)) * 100} size="xs" mt={6} />
        </div>
        {phase === "waiting" && (
          <Alert variant="light" color="blue" aria-live="polite">
            Your move{lesson?.side ? ` (${lesson.side === "white" ? "White" : "Black"})` : ""}.
          </Alert>
        )}
        {phase === "wrong" && (
          <Alert variant="light" color="orange" icon={<IconX size={18} />} aria-live="polite">
            Try again{hint >= 2 && current ? `: the green arrow shows the course's move.` : "."}
          </Alert>
        )}
        {phase === "done" && (
          <Alert variant="light" color="green" icon={<IconCheck size={18} />}>
            {watch ? "End of the lesson." : `Lesson learned${mistakes ? ` with ${mistakes} mistake${mistakes === 1 ? "" : "s"}` : " without a mistake"}.`}
            {added ? ` ${added} position${added === 1 ? "" : "s"} added to your test.` : ""}
          </Alert>
        )}
        <Group gap="xs">
          {learnerTurn && (
            <Button size="xs" variant="light" leftSection={<IconBulb size={14} />} onClick={showHint} disabled={hint >= 2}>
              {hint === 0 ? "Hint" : "Show the move"}
            </Button>
          )}
          {phase === "running" && (
            <Button size="xs" variant="default" leftSection={paused ? <IconPlayerPlay size={14} /> : <IconPlayerPause size={14} />} onClick={togglePause}>
              {paused ? "Resume" : "Pause"}
            </Button>
          )}
          {learnerTurn && current?.hint && hint >= 1 && (
            <Text size="xs" c="dimmed">
              {current.hint}
            </Text>
          )}
        </Group>
        {phase === "done" && lesson && (
          <Group gap="xs">
            {index + 1 < lesson.lessons && (
              <Button size="xs" onClick={() => go({ kind: "lesson", courseId, index: index + 1, watch: false })}>
                Next lesson
              </Button>
            )}
            <Button size="xs" variant="light" onClick={() => go({ kind: "test", courseId })}>
              Test yourself
            </Button>
            <Button size="xs" variant="default" onClick={() => go({ kind: "course", courseId })}>
              Back to the course
            </Button>
          </Group>
        )}
        <ScrollArea className="panel" style={{ flex: 1, minHeight: 160 }} p="sm" aria-label="Lesson transcript">
          <Stack gap={8}>
            {lines.map((l, i) => (
              <Text key={i} size="sm" c={l.kind === "bad" ? "orange" : l.kind === "good" ? "teal" : l.kind === "info" ? "dimmed" : undefined}>
                {l.text}
              </Text>
            ))}
          </Stack>
        </ScrollArea>
        {lesson?.notice && (
          <Text size="xs" c="dimmed">
            {lesson.notice}
          </Text>
        )}
        {hints > 0 && phase === "done" && (
          <Text size="xs" c="dimmed">
            Hints used: {hints}
          </Text>
        )}
      </div>
    </div>
  );
}
