// Playing a position towards a goal, against perfect defence (the
// tablebase, with seven pieces or fewer) or the coach's engine. Every move is
// judged; a mistake is shown on the board. Stars: solved, without hints,
// within the par number of moves.

import { useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Rating, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconBulb, IconCheck, IconRefresh, IconTarget, IconX } from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow } from "../board/Board";
import { commands, notifyError, unwrap, type GoalStatus, type PracticeStep } from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { usePositionInfo } from "../lib/usePositionInfo";
import { playSound } from "../lib/sounds";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { pause } from "./speak";
import { useStudy, type PracticeTarget, type StudyView } from "./store";

const OWNER = "study-practice";

/** The goal in words, from the way it's written ("draw in 20"). */
export function goalText(goal: string): string {
  const g = goal.trim().toLowerCase();
  const n = g.match(/(\d+)/)?.[1];
  if (g === "mate" || g === "win") return "Checkmate.";
  if (g.startsWith("mate in")) return n === "1" ? "Mate in one move." : `Mate in ${n} moves.`;
  if (g.startsWith("draw")) return `Hold the draw${n ? ` for ${n} moves` : ""}.`;
  if (g.startsWith("promot")) return "Promote a pawn and keep the win.";
  if (g.startsWith("equali") || g.startsWith("hold the balance")) return `Hold the balance for ${n} moves.`;
  if (g.startsWith("keep the advantage") || g.startsWith("+")) return `Keep your advantage for ${n} moves.`;
  return goal;
}

export function PracticeBoard({ target, back }: { target: PracticeTarget; back: StudyView }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [fen, setFen] = useState(target.fen);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [history, setHistory] = useState<string[]>([]);
  const [moves, setMoves] = useState(0);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState<GoalStatus>({ state: "ongoing" });
  const [verdict, setVerdict] = useState<PracticeStep | null>(null);
  const [hintText, setHintText] = useState(0);
  const [hintMove, setHintMove] = useState<string | null>(null);
  const [hints, setHints] = useState(0);
  const [stars, setStars] = useState<number | null>(null);
  /** The position before the last move, to retry a mistake from. */
  const retry = useRef<{ fen: string; history: string[]; moves: number } | null>(null);
  const info = usePositionInfo(fen);
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  function restart() {
    useCoach.getState().stop();
    setFen(target.fen);
    setLastMove(null);
    setHistory([]);
    setMoves(0);
    setStatus({ state: "ongoing" });
    setVerdict(null);
    setHintText(0);
    setHintMove(null);
    setStars(null);
  }

  function retryMistake() {
    const r = retry.current;
    if (!r) return restart();
    useCoach.getState().stop();
    setFen(r.fen);
    setHistory(r.history);
    setMoves(r.moves);
    setLastMove(null);
    setStatus({ state: "ongoing" });
    setVerdict(null);
  }

  async function onMove(uci: string): Promise<boolean> {
    if (busy || status.state !== "ongoing") return false;
    const before = fen;
    setBusy(true);
    setHintMove(null);
    try {
      const shown = await applyMove(before, uci);
      setFen(shown.position.fen);
      setLastMove(shown.uci);
      const step = await unwrap(
        commands.studyPracticeMove({ fen: before, played: shown.uci, goal: target.goal, movesBefore: moves, history, startFen: target.fen }),
      );
      retry.current = { fen: before, history, moves };
      setVerdict(step);
      setMoves(step.moves);
      const newHistory = [...history, before];
      if (step.reply && step.status.state === "ongoing") {
        await pause(450, new AbortController().signal);
        const replied = await applyMove(step.fenAfter, step.reply.uci);
        setFen(replied.position.fen);
        setLastMove(replied.uci);
        setHistory([...newHistory, step.fenAfter]);
      } else {
        setHistory(newHistory);
      }
      setStatus(step.status);
      if (step.script) useCoach.getState().play(step.script, OWNER);
      if (step.status.state === "success") {
        playSound("correct");
        const earned = 1 + (hints === 0 ? 1 : 0) + (target.par !== null && step.moves <= target.par ? 1 : 0);
        setStars(earned);
        void commands.studyRecord({ kind: target.kind, item: target.item, success: true, stars: earned, moves: step.moves, hints, at: 0 });
      } else if (step.status.state === "failure") {
        playSound("wrong");
        void commands.studyRecord({ kind: target.kind, item: target.item, success: false, stars: 0, moves: step.moves, hints, at: 0 });
      }
      return true;
    } catch (e) {
      notifyError("The move couldn't be judged", e);
      setFen(before);
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function hint() {
    setHints((n) => n + 1);
    if (hintText < target.hints.length) {
      setHintText(hintText + 1);
      return;
    }
    const r = await commands.studyPracticeHint(fen);
    if (r.status === "ok" && r.data) setHintMove(r.data.uci);
  }

  const arrows: Arrow[] = hintMove ? [{ uci: hintMove, brush: "green" }] : [];
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  const bad = verdict && (verdict.class === "blunder" || verdict.class === "mistake");

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? fen}
          orientation={target.side}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && !busy && status.state === "ongoing" ? info?.dests : {}}
          movableColor={coachBoard.active ? undefined : target.side}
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
        <Title order={4}>{target.title}</Title>
        <Alert variant="light" color="blue" icon={<IconTarget size={18} />} aria-label="Goal">
          <Text size="sm" fw={600}>
            {target.goalText ?? goalText(target.goal)}
          </Text>
          <Text size="xs" c="dimmed">
            You play {target.side === "white" ? "White" : "Black"}
            {target.par ? ` · par ${target.par} moves` : ""} · moves played: {moves}
          </Text>
        </Alert>
        {target.intro && <Text size="sm">{target.intro}</Text>}
        {status.state === "success" && (
          <Alert variant="light" color="green" icon={<IconCheck size={18} />} aria-live="polite">
            <Stack gap={4}>
              <Text size="sm" fw={600}>
                {status.message}
              </Text>
              {stars !== null && <Rating value={stars} count={3} readOnly aria-label={`${stars} stars`} />}
            </Stack>
          </Alert>
        )}
        {status.state === "failure" && (
          <Alert variant="light" color="orange" icon={<IconX size={18} />} aria-live="polite">
            {status.message}
            {verdict?.bestSan ? ` ${verdict.bestSan} was the move.` : ""}
          </Alert>
        )}
        {status.state === "ongoing" && bad && (
          <Alert variant="light" color="yellow" aria-live="polite">
            {verdict?.san} was {verdict?.class === "blunder" ? "a blunder" : "a mistake"}
            {verdict?.bestSan ? `: ${verdict.bestSan} was better.` : "."}
          </Alert>
        )}
        {hintText > 0 && status.state === "ongoing" && (
          <Stack gap={2}>
            {target.hints.slice(0, hintText).map((h) => (
              <Text key={h} size="sm" c="dimmed">
                💡 {h}
              </Text>
            ))}
          </Stack>
        )}
        <Group gap="xs">
          {status.state === "ongoing" && (
            <Button size="xs" variant="light" leftSection={<IconBulb size={14} />} onClick={() => void hint()} disabled={busy}>
              {hintText < target.hints.length ? "Hint" : "Show a good move"}
            </Button>
          )}
          {status.state === "failure" && (
            <Button size="xs" onClick={retryMistake}>
              Try that move again
            </Button>
          )}
          <Button size="xs" variant="default" leftSection={<IconRefresh size={14} />} onClick={restart}>
            Start over
          </Button>
        </Group>
        {verdict && (
          <Text size="xs" c="dimmed">
            Judged by {verdict.judgedBy === "tablebase" ? "the endgame tablebase (perfect play)" : "the engine"}.
          </Text>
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
