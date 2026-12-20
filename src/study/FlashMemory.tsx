// Flash memory: a master position for a few seconds, then rebuild it on an
// empty board. Scored square by square; the level (by number of pieces)
// follows your results.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Progress, SegmentedControl, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconEye, IconPlayerTrackNext } from "@tabler/icons-react";
import { Board, useBoardSize, type Circle } from "../board/Board";
import { BoardEditor } from "../board/BoardEditor";
import { commands, notifyError, unwrap, type FlashPosition, type FlashScore, type FlashStats } from "../lib/api";
import { useSettings } from "../stores/settings";
import { useStudy } from "./store";

type Stage = "intro" | "loading" | "show" | "rebuild" | "result" | "empty";
const EMPTY = "8/8/8/8/8/8/8/8";
const FILES = "abcdefgh";

/** The 64 squares of a board FEN, a8 first, "." for empty. */
function squares(board: string): string[] {
  const out: string[] = [];
  for (const row of board.split(" ")[0].split("/")) {
    for (const c of row) {
      const n = Number(c);
      if (Number.isNaN(n)) out.push(c);
      else for (let i = 0; i < n; i++) out.push(".");
    }
  }
  while (out.length < 64) out.push(".");
  return out;
}

/** Green where the piece is right, red where a piece is wrong, yellow where one is missing. */
export function flashMarks(actual: string, guess: string): Circle[] {
  const a = squares(actual);
  const g = squares(guess);
  const marks: Circle[] = [];
  for (let i = 0; i < 64; i++) {
    const square = `${FILES[i % 8]}${8 - Math.floor(i / 8)}`;
    if (a[i] === "." && g[i] === ".") continue;
    if (a[i] === g[i]) marks.push({ square, brush: "green" });
    else if (g[i] === ".") marks.push({ square, brush: "yellow" });
    else marks.push({ square, brush: "red" });
  }
  return marks;
}

export function FlashMemory() {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(110, 0);
  const [stats, setStats] = useState<FlashStats | null>(null);
  const [level, setLevel] = useState<number | null>(null);
  const [secondsShown, setSecondsShown] = useState("5");
  const [stage, setStage] = useState<Stage>("intro");
  const [position, setPosition] = useState<FlashPosition | null>(null);
  const [guess, setGuess] = useState(EMPTY);
  const [score, setScore] = useState<FlashScore | null>(null);
  const [showMine, setShowMine] = useState(false);
  const [left, setLeft] = useState(0);
  const [resetToken, setResetToken] = useState(0);
  const seen = useRef<string[]>([]);

  const refresh = useCallback(async () => {
    const s = await unwrap(commands.flashStats());
    setStats(s);
    return s;
  }, []);
  useEffect(() => {
    void refresh()
      .then((s) => setLevel((l) => l ?? s.level))
      .catch((e) => notifyError("Flash memory couldn't load", e));
  }, [refresh]);

  const round = useCallback(async () => {
    if (level === null) return;
    setStage("loading");
    setScore(null);
    setShowMine(false);
    try {
      const p = await unwrap(commands.flashNext(level, seen.current));
      if (!p) return setStage("empty");
      seen.current.push(p.id);
      setPosition(p);
      setGuess(EMPTY);
      setResetToken((t) => t + 1);
      setLeft(Number(secondsShown) * 1000);
      setStage("show");
    } catch (e) {
      notifyError("No position could be found", e);
      setStage("empty");
    }
  }, [level, secondsShown]);

  // The countdown while the position is shown.
  useEffect(() => {
    if (stage !== "show") return;
    const end = Date.now() + left;
    const id = setInterval(() => {
      const rest = end - Date.now();
      if (rest <= 0) {
        clearInterval(id);
        setLeft(0);
        setStage("rebuild");
      } else setLeft(rest);
    }, 100);
    return () => clearInterval(id);
    // Started once per round.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stage]);

  async function check() {
    if (!position || level === null) return;
    try {
      const s = await unwrap(commands.flashRecord(level, position.fen, guess, Number(secondsShown), position.id.startsWith("puzzle:") ? "puzzles" : "masters"));
      setScore(s);
      setStage("result");
      const before = stats?.level ?? level;
      const after = await refresh();
      // Follow the level when it moves (unless chosen by hand above or below it).
      if (after.level !== before && level === before) setLevel(after.level);
    } catch (e) {
      notifyError("The round couldn't be scored", e);
    }
  }

  const total = Number(secondsShown) * 1000;
  const board = position?.fen ?? `${EMPTY} w - - 0 1`;
  const pieces = position?.pieces ?? 0;
  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        {stage === "rebuild" ? (
          <BoardEditor initialBoard={EMPTY} resetToken={resetToken} size={size} turn="white" onTurnChange={() => {}} onChange={setGuess} showTurn={false} />
        ) : (
          <Board
            fen={stage === "result" && showMine ? `${guess} w - - 0 1` : stage === "show" || stage === "result" ? board : `${EMPTY} w - - 0 1`}
            loading={stage === "loading" ? "Finding a position…" : null}
            orientation="white"
            turn="white"
            dests={{}}
            circles={stage === "result" && position ? flashMarks(position.fen, guess) : []}
            coordinates={settings.showCoordinates}
            animationMs={0}
            size={size}
          />
        )}
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "patterns", family: "tactics" })} style={{ alignSelf: "flex-start" }}>
          Patterns
        </Button>
        <Title order={4}>Flash memory</Title>
        <Group gap="sm" align="flex-end">
          <div>
            <Text size="xs" c="dimmed" mb={2}>
              Level (pieces)
            </Text>
            <SegmentedControl
              size="xs"
              value={String(level ?? 1)}
              onChange={(v) => setLevel(Number(v))}
              disabled={stage === "show" || stage === "rebuild"}
              data={[
                { value: "1", label: "≤10" },
                { value: "2", label: "11–16" },
                { value: "3", label: "17–24" },
                { value: "4", label: "25+" },
              ]}
              aria-label="Level"
            />
          </div>
          <div>
            <Text size="xs" c="dimmed" mb={2}>
              Seconds
            </Text>
            <SegmentedControl
              size="xs"
              value={secondsShown}
              onChange={setSecondsShown}
              disabled={stage === "show" || stage === "rebuild"}
              data={["3", "5", "10"]}
              aria-label="Seconds shown"
            />
          </div>
        </Group>
        {stats && (
          <Text size="xs" c="dimmed">
            Your level: {stats.level} of 4 · {stats.rounds} round{stats.rounds === 1 ? "" : "s"}
            {stats.best[(level ?? 1) - 1] != null ? ` · best here ${Math.round(stats.best[(level ?? 1) - 1]! * 100)}%` : ""}
          </Text>
        )}

        {stage === "intro" && (
          <>
            <Alert variant="light" color="blue">
              A position from a master game appears for a few seconds. Then the board empties: put the pieces back where they were. Masters remember real
              positions in chunks, such as a castled king with its pawns or a pawn chain, not piece by piece. Look for those chunks. Three rounds of 90% or
              more take you up a level.
            </Alert>
            <Button onClick={() => void round()} disabled={level === null}>
              Start
            </Button>
          </>
        )}
        {stage === "show" && (
          <>
            <Alert variant="light" color="blue" aria-live="polite">
              Remember the position: {pieces} pieces. {position?.source}
            </Alert>
            <Progress value={(left / total) * 100} size="sm" aria-label="Time left" />
            <Button variant="default" onClick={() => setStage("rebuild")}>
              I've got it
            </Button>
          </>
        )}
        {stage === "rebuild" && (
          <>
            <Alert variant="light" color="blue">
              Put the {pieces} pieces back: pick a piece above or below the board, then click its squares. Drag a piece off the board to remove it.
            </Alert>
            <Button leftSection={<IconCheck size={16} />} onClick={() => void check()}>
              Check
            </Button>
          </>
        )}
        {stage === "result" && score && (
          <>
            <Alert variant="light" color={(score.accuracy ?? 0) >= 0.9 ? "green" : (score.accuracy ?? 0) >= 0.5 ? "yellow" : "orange"} aria-live="polite">
              {score.correct} of {pieces} pieces right ({Math.round((score.accuracy ?? 0) * 100)}%)
              {score.wrong ? ` · ${score.wrong} wrong` : ""}
              {score.missed ? ` · ${score.missed} missing` : ""}. Green: right; red: wrong piece or square; yellow: forgotten.
            </Alert>
            <Text size="xs" c="dimmed">
              {position?.source}
            </Text>
            <Group gap="xs">
              <Button leftSection={<IconPlayerTrackNext size={16} />} onClick={() => void round()}>
                Next position
              </Button>
              <Button variant="default" leftSection={<IconEye size={16} />} onClick={() => setShowMine((m) => !m)}>
                {showMine ? "The real position" : "My board"}
              </Button>
            </Group>
          </>
        )}
        {stage === "empty" && (
          <Alert variant="light" color="orange">
            No position at this level was found. Download master games in Masters, or the puzzle database in Puzzles, then try again.
          </Alert>
        )}
      </div>
    </div>
  );
}
