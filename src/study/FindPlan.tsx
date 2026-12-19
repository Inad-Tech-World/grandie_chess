// "Find the plan": quiet moments from positional masters' games. You play
// the master's side and guess the move; any move the engine rates as good
// counts, and the coach explains the master's idea positionally.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Badge, Button, Card, Group, Progress, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconDownload, IconPlayerTrackNext, IconX } from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow } from "../board/Board";
import { commands, notifyError, unwrap, type GuessResult, type PlanMoment, type PlanSource } from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { usePositionInfo } from "../lib/usePositionInfo";
import { playSound } from "../lib/sounds";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { withBusy } from "../stores/busy";
import { useCoachBoard } from "../coach/useCoachBoard";
import { useStudy } from "./store";

const OWNER = "study-plan";
const SESSION = 10;
type Phase = "loading" | "guess" | "checking" | "result" | "done" | "empty";

export function FindPlan({ styleId }: { styleId: string }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [sources, setSources] = useState<PlanSource[] | null>(null);
  const [moment, setMoment] = useState<PlanMoment | null>(null);
  const [fen, setFen] = useState<string | null>(null);
  const [lastMove, setLastMove] = useState<string | null>(null);
  const [phase, setPhase] = useState<Phase>("loading");
  const [result, setResult] = useState<GuessResult | null>(null);
  const [guessUci, setGuessUci] = useState<string | null>(null);
  const [score, setScore] = useState({ points: 0, count: 0, exact: 0, good: 0 });
  const seen = useRef<string[]>([]);
  const info = usePositionInfo(fen ?? undefined);
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  const refreshSources = useCallback(() => {
    void commands.studyPlanSources().then((r) => r.status === "ok" && setSources(r.data));
  }, []);

  const next = useCallback(async () => {
    useCoach.getState().stop();
    setResult(null);
    setGuessUci(null);
    setPhase("loading");
    try {
      const m = await unwrap(commands.studyPlanMoment(seen.current));
      if (!m) return setPhase("empty");
      seen.current.push(m.id);
      setMoment(m);
      setFen(m.fen);
      setLastMove(m.lastMove);
      setPhase("guess");
    } catch (e) {
      notifyError("No position could be found", e);
      setPhase("empty");
    }
  }, []);

  useEffect(() => {
    refreshSources();
    void next();
  }, [refreshSources, next]);

  async function onMove(uci: string): Promise<boolean> {
    if (!moment || !fen || phase !== "guess") return false;
    setPhase("checking");
    setGuessUci(uci);
    try {
      const shown = await applyMove(fen, uci);
      setFen(shown.position.fen);
      setLastMove(shown.uci);
      const coach = useCoach.getState();
      coach.setLoading(OWNER, `Comparing your move with ${moment.masterName}'s…`);
      const r = await unwrap(commands.studyPlanGuess(moment.fen, shown.uci, moment.masterMove, moment.masterName));
      coach.setLoading(OWNER, null);
      playSound(r.points > 0 ? "correct" : "wrong");
      setResult(r);
      setScore((s) => ({ points: s.points + r.points, count: s.count + 1, exact: s.exact + (r.verdict === "exact" ? 1 : 0), good: s.good + (r.verdict === "alsoGood" ? 1 : 0) }));
      void commands.studyRecord({ kind: "plan", item: moment.id, success: r.points > 0, stars: r.points, moves: 1, hints: 0, at: 0 });
      // Back to the position before the guess; the coach shows both moves from there.
      setFen(moment.fen);
      setLastMove(moment.lastMove);
      if (r.script) coach.play(r.script, OWNER);
      setPhase("result");
      return true;
    } catch (e) {
      useCoach.getState().setLoading(OWNER, null);
      notifyError("The move couldn't be judged", e);
      setFen(moment.fen);
      setLastMove(moment.lastMove);
      setPhase("guess");
      return false;
    }
  }

  async function download(id: string, name: string) {
    try {
      await withBusy(`Downloading ${name}'s games…`, () => unwrap(commands.mastersDownload(id)));
      refreshSources();
      if (phase === "empty") void next();
    } catch (e) {
      notifyError("The games couldn't be downloaded", e);
    }
  }

  function advance() {
    if (score.count >= SESSION) {
      useCoach.getState().stop();
      setPhase("done");
    } else void next();
  }

  const side = moment?.side ?? "white";
  const arrows: Arrow[] =
    phase === "result" && moment && result && result.verdict !== "exact" && guessUci
      ? [
          { uci: moment.masterMove, brush: "green" },
          { uci: guessUci, brush: result.verdict === "alsoGood" ? "blue" : "red" },
        ]
      : phase === "result" && moment
        ? [{ uci: moment.masterMove, brush: "green" }]
        : [];
  const missing = (sources ?? []).filter((s) => s.games === 0);
  const inLibrary = (sources ?? []).filter((s) => s.games > 0);

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? fen ?? "8/8/8/8/8/8/8/8 w - - 0 1"}
          loading={phase === "loading" ? "Finding a master's position…" : null}
          orientation={side}
          turn={info?.turn ?? "white"}
          dests={!coachBoard.active && phase === "guess" ? info?.dests : {}}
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
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "style", styleId })} style={{ alignSelf: "flex-start" }}>
          Positional play
        </Button>
        <Title order={4}>Find the plan</Title>
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            Position {Math.min(score.count + (phase === "result" || phase === "done" ? 0 : 1), SESSION)} of {SESSION}
          </Text>
          <Text size="xs" c="dimmed" className="tabular" aria-label="Score">
            {score.points} of {score.count * 3} points
          </Text>
        </Group>
        <Progress value={(score.count / SESSION) * 100} size="xs" />
        {moment && phase !== "done" && (
          <Card withBorder radius="md" padding="sm">
            <Text size="sm" fw={600}>
              {moment.masterName} to move
            </Text>
            <Text size="xs" c="dimmed">
              {moment.game}
            </Text>
          </Card>
        )}
        <Alert
          variant="light"
          color={phase === "result" ? (result && result.points > 0 ? "green" : "orange") : phase === "done" ? "teal" : "blue"}
          icon={phase === "result" ? result && result.points > 0 ? <IconCheck size={18} /> : <IconX size={18} /> : undefined}
          aria-live="polite"
        >
          {phase === "loading" && "Finding a quiet moment in a master's game…"}
          {phase === "guess" && `A quiet position: no captures or checks needed. What would ${moment?.masterName} play? Think about weak pawns, outposts and your worst piece.`}
          {phase === "checking" && "The engine is looking at your move…"}
          {phase === "result" &&
            result &&
            (result.verdict === "exact"
              ? `Exactly ${moment?.masterName}'s move: ${result.masterSan}. +3`
              : result.verdict === "alsoGood"
                ? `${result.guessSan} is just as good by the engine. ${moment?.masterName} played ${result.masterSan}. +2`
                : `${moment?.masterName} played ${result.masterSan}; ${result.guessSan} is weaker here.`)}
          {phase === "done" && `Session over: ${score.points} of ${score.count * 3} points, ${score.exact} exactly like the masters and ${score.good} as good.`}
          {phase === "empty" && "No games of positional masters are in your library yet. Download some below."}
        </Alert>
        {phase === "result" && (
          <Button leftSection={<IconPlayerTrackNext size={16} />} onClick={advance}>
            {score.count >= SESSION ? "Finish" : "Next position"}
          </Button>
        )}
        {phase === "done" && (
          <Group gap="xs">
            <Button
              onClick={() => {
                setScore({ points: 0, count: 0, exact: 0, good: 0 });
                void next();
              }}
            >
              Another ten
            </Button>
            <Button variant="default" onClick={() => go({ kind: "style", styleId })}>
              Back
            </Button>
          </Group>
        )}
        {caption && (
          <Text size="sm" className="coach-caption" aria-live="polite">
            {caption}
          </Text>
        )}
        {sources && (
          <Stack gap={6} mt="sm">
            <Text size="xs" c="dimmed">
              Positions come from {inLibrary.length ? inLibrary.map((s) => s.name.split(" ").slice(-1)[0]).join(", ") : "no one yet"}
              {inLibrary.length ? " in your library." : "."} Download more masters for more variety:
            </Text>
            <Group gap={6}>
              {missing.map((s) => (
                <Badge
                  key={s.id}
                  variant="light"
                  color="gray"
                  leftSection={<IconDownload size={11} />}
                  component="button"
                  style={{ cursor: "pointer", textTransform: "none" }}
                  onClick={() => void download(s.id, s.name)}
                >
                  {s.name}
                </Badge>
              ))}
            </Group>
          </Stack>
        )}
      </div>
    </div>
  );
}
