// Structure spotting: a master-game position. Name its pawn structure, then
// pick the plan for the side to move; the coach then shows both sides'
// plans on the board and how the game went on. Opened on one structure
// ("Learn and spot it"), the coach explains it first on an example.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Progress, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconCheck, IconPlayerTrackNext, IconX } from "@tabler/icons-react";
import { Board, useBoardSize } from "../board/Board";
import { commands, notifyError, unwrap, type StructureQuestion } from "../lib/api";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { useStudy } from "./store";
import { usePatternCatalog } from "./patterns";

const OWNER = "study-structures";
const SESSION = 10;
type Stage = "loading" | "learn" | "name" | "plan" | "explain" | "done" | "empty";

export function StructureSpotting({ focus }: { focus: string | null }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const catalog = usePatternCatalog();
  const [question, setQuestion] = useState<StructureQuestion | null>(null);
  const [stage, setStage] = useState<Stage>("loading");
  const [named, setNamed] = useState<string | null>(null);
  const [planned, setPlanned] = useState<number | null>(null);
  const [score, setScore] = useState({ asked: 0, named: 0, planned: 0 });
  const seen = useRef<string[]>([]);
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  const coachStatus = useCoach((s) => (s.owner === OWNER ? s.status : "idle"));
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  const explain = useCallback(async (q: StructureQuestion) => {
    try {
      const script = await unwrap(commands.structureExplain(q));
      useCoach.getState().play(script, OWNER);
    } catch (e) {
      notifyError("The coach couldn't explain this structure", e);
    }
  }, []);

  /** The next question: about the focus structure half the time, any structure otherwise. */
  const next = useCallback(
    async (learn: boolean) => {
      useCoach.getState().stop();
      setNamed(null);
      setPlanned(null);
      setStage("loading");
      try {
        const about = focus && (learn || seen.current.length % 2 === 0) ? focus : null;
        let q = await unwrap(commands.structureQuestion(about, seen.current));
        if (!q && about) q = await unwrap(commands.structureQuestion(null, seen.current));
        if (!q) return setStage("empty");
        seen.current.push(q.id);
        setQuestion(q);
        // Only explain the structure asked for; another one found instead is just a question.
        if (learn && q.structure === focus) {
          setStage("learn");
          await explain(q);
        } else setStage("name");
      } catch (e) {
        notifyError("No position could be found", e);
        setStage("empty");
      }
    },
    [focus, explain],
  );

  useEffect(() => {
    void next(focus !== null);
    // Once, on opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function pickStructure(id: string) {
    if (!question || stage !== "name") return;
    setNamed(id);
    setStage("plan");
  }

  function pickPlan(i: number) {
    if (!question || stage !== "plan") return;
    setPlanned(i);
    const okName = named === question.structure;
    const okPlan = i === question.planAnswer;
    setScore((s) => ({ asked: s.asked + 1, named: s.named + Number(okName), planned: s.planned + Number(okPlan) }));
    void commands.structureAnswer(question.structure, okName, okPlan);
    setStage("explain");
    void explain(question);
  }

  const title = (id: string) => catalog?.patterns.find((p) => p.id === id)?.title ?? id;
  const toMove = question?.toMove === "black" ? "Black" : "White";
  const finished = score.asked >= SESSION;

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={coachBoard.fen ?? question?.fen ?? "8/8/8/8/8/8/8/8 w - - 0 1"}
          loading={stage === "loading" ? "Finding a master game…" : null}
          orientation={question?.toMove ?? "white"}
          turn={question?.toMove ?? "white"}
          dests={{}}
          lastMove={coachBoard.active ? coachBoard.lastMove : question?.lastMove}
          arrows={coachBoard.arrows}
          circles={coachBoard.circles}
          coaching={coachBoard.active}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "patterns", family: "structures" })} style={{ alignSelf: "flex-start" }}>
          Patterns
        </Button>
        <Title order={4}>{focus ? title(focus) : "Structure spotting"}</Title>
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            Position {Math.min(score.asked + (stage === "explain" ? 0 : 1), SESSION)} of {SESSION}
          </Text>
          <Text size="xs" c="dimmed">
            {score.named} named · {score.planned} plans right
          </Text>
        </Group>
        <Progress value={(score.asked / SESSION) * 100} size="xs" />
        {question && stage !== "loading" && (
          <Text size="xs" c="dimmed">
            {question.game}, {toMove} to move
          </Text>
        )}

        {stage === "learn" && (
          <>
            <Alert variant="light" color="blue">
              The coach explains the structure on a master game first.
            </Alert>
            {coachStatus === "done" ? (
              <Button onClick={() => void next(false)}>Now spot it</Button>
            ) : (
              <Button size="xs" variant="default" onClick={() => void next(false)}>
                Skip the explanation
              </Button>
            )}
          </>
        )}

        {question && (stage === "name" || stage === "plan" || stage === "explain") && (
          <Stack gap={6}>
            <Text size="sm" fw={600}>
              Which structure is this?
            </Text>
            {question.choices.map((c) => {
              const right = c.id === question.structure;
              const chosen = named === c.id;
              const color = named === null ? "gray" : right ? "teal" : chosen ? "red" : "gray";
              return (
                <Button
                  key={c.id}
                  variant={named !== null && (right || chosen) ? "light" : "default"}
                  color={color}
                  justify="space-between"
                  rightSection={named !== null && right ? <IconCheck size={16} /> : named !== null && chosen ? <IconX size={16} /> : null}
                  onClick={() => pickStructure(c.id)}
                  disabled={stage !== "name" && !right && !chosen}
                >
                  {c.title}
                </Button>
              );
            })}
          </Stack>
        )}

        {question && (stage === "plan" || stage === "explain") && (
          <Stack gap={6}>
            <Text size="sm" fw={600}>
              The plan for {toMove}?
            </Text>
            {question.plans.map((p, i) => {
              const right = i === question.planAnswer;
              const chosen = planned === i;
              return (
                <Button
                  key={p}
                  variant={planned !== null && (right || chosen) ? "light" : "default"}
                  color={planned === null ? "gray" : right ? "teal" : chosen ? "red" : "gray"}
                  styles={{ root: { height: "auto", padding: "8px 12px" }, label: { whiteSpace: "normal", textAlign: "left", lineHeight: 1.35 } }}
                  onClick={() => pickPlan(i)}
                  disabled={stage !== "plan" && !right && !chosen}
                >
                  {p}
                </Button>
              );
            })}
          </Stack>
        )}

        {stage === "explain" && (
          <Button leftSection={<IconPlayerTrackNext size={16} />} onClick={() => (finished ? setStage("done") : void next(false))}>
            {finished ? "Finish" : "Next position"}
          </Button>
        )}
        {stage === "done" && (
          <>
            <Alert variant="light" color="green">
              Done: {score.named} of {score.asked} structures named, {score.planned} plans right.
            </Alert>
            <Button onClick={() => go({ kind: "patterns", family: "structures" })}>Back</Button>
          </>
        )}
        {stage === "empty" && (
          <Alert variant="light" color="orange">
            No master game with {focus ? `the ${title(focus).toLowerCase()}` : "a classic structure"} was found. Download more master games in Masters (the
            positional masters play these structures a lot), then try again.
          </Alert>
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
