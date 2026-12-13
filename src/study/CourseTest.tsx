// Testing what was learned: positions of learned lessons come back on a
// spaced-repetition schedule. The line is replayed, then you find the move.

import { useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Progress, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconX } from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow } from "../board/Board";
import { commands, notifyError, type Grade, type Side, type StudyCard } from "../lib/api";
import { START_FEN } from "../lib/tree";
import { applyMove } from "../lib/applyMove";
import { usePositionInfo } from "../lib/usePositionInfo";
import { playSound } from "../lib/sounds";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { useStudy } from "./store";

const OWNER = "study-test";
type Phase = "loading" | "replay" | "waiting" | "correct" | "wrong" | "done" | "empty";

const sideToMove = (fen: string): Side => (fen.split(" ")[1] === "b" ? "black" : "white");

export function CourseTest({ courseId }: { courseId: number | null }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [queue, setQueue] = useState<StudyCard[]>([]);
  const [index, setIndex] = useState(0);
  const [phase, setPhase] = useState<Phase>("loading");
  const [fen, setFen] = useState(START_FEN);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [wrongUci, setWrongUci] = useState<string | null>(null);
  const [score, setScore] = useState({ right: 0, wrong: 0 });
  const missed = useRef(new Set<string>());
  const info = usePositionInfo(fen);
  const card = queue[index];
  const back = () => go(courseId === null ? { kind: "home" } : { kind: "course", courseId });

  useEffect(() => {
    void commands.studyDue(courseId, 30, 10).then((r) => {
      if (r.status !== "ok") {
        notifyError("The test couldn't start", r.error);
        return;
      }
      setQueue(r.data);
      setPhase(r.data.length ? "replay" : "empty");
    });
    return () => useCoach.getState().release(OWNER);
  }, [courseId]);

  // Replay the line to the card's position.
  useEffect(() => {
    if (phase !== "replay" || !card) return;
    let cancelled = false;
    (async () => {
      let current = START_FEN;
      setFen(current);
      setLastMove(null);
      setWrongUci(null);
      for (const uci of card.line) {
        await new Promise((r) => setTimeout(r, 220));
        if (cancelled) return;
        const applied = await applyMove(current, uci, { sound: false });
        current = applied.position.fen;
        setFen(current);
        setLastMove(applied.uci);
      }
      if (!cancelled) setPhase("waiting");
    })();
    return () => {
      cancelled = true;
    };
  }, [phase, card]);

  async function grade(c: StudyCard, g: Grade) {
    const r = await commands.studyGrade(c.courseId, c.key, g);
    if (r.status === "error") notifyError("Your answer wasn't saved", r.error);
  }

  function next() {
    if (index + 1 >= queue.length) setPhase("done");
    else {
      setIndex(index + 1);
      setPhase("replay");
    }
  }

  async function onMove(uci: string): Promise<boolean> {
    if (!card || (phase !== "waiting" && phase !== "wrong")) return false;
    const applied = await applyMove(fen, uci, { sound: false }).catch(() => null);
    if (!applied) return false;
    if (card.expected.some((e) => e.uci === applied.uci)) {
      playSound("correct");
      setFen(applied.position.fen);
      setLastMove(applied.uci);
      if (phase === "waiting") {
        void grade(card, "good");
        setScore((s) => ({ ...s, right: s.right + 1 }));
      }
      setPhase("correct");
      setTimeout(next, 700);
      return true;
    }
    playSound("wrong");
    setWrongUci(applied.uci);
    if (phase === "waiting") {
      void grade(card, "again");
      setScore((s) => ({ ...s, wrong: s.wrong + 1 }));
      if (!missed.current.has(card.key)) {
        missed.current.add(card.key);
        setQueue((q) => [...q, card]);
      }
    }
    setPhase("wrong");
    return false;
  }

  async function whyNot() {
    if (!card || !wrongUci) return;
    const coach = useCoach.getState();
    coach.setLoading(OWNER, "Looking at your move…");
    const r = await commands.studyCheckMove(fen, wrongUci, lastMove, card.expected.map((e) => e.san));
    coach.setLoading(OWNER, null);
    if (r.status === "error") return notifyError("The coach couldn't explain this", r.error);
    if (r.data.script) coach.play(r.data.script, OWNER);
    else useCoach.getState().speak(OWNER, "That move is playable too, but it isn't the course's move.");
  }

  const side = card ? sideToMove(card.fen) : "white";
  const arrows: Arrow[] = phase === "wrong" && card ? card.expected.map((e) => ({ uci: e.uci, brush: "green" })) : [];
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));

  if (phase === "empty" || phase === "done") {
    return (
      <div className="screen" style={{ maxWidth: 620 }}>
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={back} mb="xs">
          Back
        </Button>
        <Stack align="center" gap="sm" mt="xl">
          <Title order={3}>{phase === "done" ? "Test complete" : "Nothing to test right now"}</Title>
          <Text c="dimmed" ta="center">
            {phase === "done"
              ? `${score.right} right · ${score.wrong} to see again soon.`
              : "Learn a lesson first, or come back later: positions return when they're due."}
          </Text>
          <Button onClick={back}>Back</Button>
        </Stack>
      </div>
    );
  }

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? fen}
          loading={phase === "loading" ? "Preparing the test…" : null}
          orientation={side}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && (phase === "waiting" || phase === "wrong") ? info?.dests : {}}
          movableColor={coachBoard.active ? undefined : side}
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
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={back} style={{ alignSelf: "flex-start" }}>
          Back
        </Button>
        <Title order={4}>Test yourself</Title>
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            {Math.min(index + 1, queue.length)} / {queue.length}
          </Text>
          <Text size="xs" c="dimmed">
            {score.right} right · {score.wrong} wrong
          </Text>
        </Group>
        <Progress value={(index / Math.max(1, queue.length)) * 100} size="xs" />
        <Alert
          variant="light"
          color={phase === "correct" ? "green" : phase === "wrong" ? "orange" : "blue"}
          icon={phase === "correct" ? <IconCheck size={18} /> : phase === "wrong" ? <IconX size={18} /> : undefined}
          aria-live="polite"
        >
          {phase === "replay" && "Watch the line…"}
          {phase === "waiting" && (card?.isNew ? "A new position from your lessons: your move." : "Your move.")}
          {phase === "correct" && "Correct!"}
          {phase === "wrong" && `The course plays ${card?.expected.map((e) => e.san).join(" or ")}. Play it to continue.`}
        </Alert>
        {phase === "wrong" && (
          <Group gap="xs">
            <Button size="xs" variant="light" color="teal" onClick={() => void whyNot()}>
              Why not my move?
            </Button>
            <Button size="xs" variant="default" onClick={next}>
              Skip
            </Button>
          </Group>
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
