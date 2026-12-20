// Woodpecker cycles: build a set of easier puzzles from chosen patterns, then
// solve it again and again, each cycle aiming at half the time of the one
// before. Cycles are unrated, kept at a quick pace (no coach in between) and
// can be stopped and resumed.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Alert, Badge, Button, Card, Chip, Group, MultiSelect, Progress, SegmentedControl, Stack, Text, TextInput, Title } from "@mantine/core";
import { IconArrowLeft, IconPlayerPause, IconPlayerPlay, IconTrash } from "@tabler/icons-react";
import { Bar, BarChart, CartesianGrid, ReferenceLine, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { Board, useBoardSize } from "../board/Board";
import { commands, notifyError, unwrap, type Family, type Puzzle, type WoodpeckerSet } from "../lib/api";
import { usePositionInfo } from "../lib/usePositionInfo";
import { useSettings } from "../stores/settings";
import { withBusy } from "../stores/busy";
import { useStudy } from "./store";
import { usePuzzleSolver, type SolveResult } from "./usePuzzleSolver";
import { seconds, usePatternCatalog } from "./patterns";

const OWNER = "study-woodpecker";
const SIZES = [50, 100, 200];
const PUZZLE_FAMILIES: Family[] = ["tactics", "mates", "attacking", "endgame"];

export function Woodpecker({ setId }: { setId: number | null }) {
  return setId === null ? <SetList /> : <SetRun key={setId} setId={setId} />;
}

function SetList() {
  const go = useStudy((s) => s.go);
  const catalog = usePatternCatalog();
  const [sets, setSets] = useState<WoodpeckerSet[] | null>(null);
  const [families, setFamilies] = useState<string[]>(["tactics"]);
  const [picked, setPicked] = useState<string[]>([]);
  const [size, setSize] = useState("100");
  const [name, setName] = useState("");

  const load = useCallback(() => {
    void commands.woodpeckerSets().then((r) => (r.status === "ok" ? setSets(r.data) : notifyError("The sets couldn't be loaded", r.error)));
  }, []);
  useEffect(load, [load]);

  const options = useMemo(
    () =>
      (catalog?.families ?? [])
        .filter((f) => PUZZLE_FAMILIES.includes(f.id))
        .map((f) => ({ group: f.title, items: catalog!.patterns.filter((p) => p.family === f.id).map((p) => ({ value: p.id, label: p.title })) })),
    [catalog],
  );
  // Chosen patterns, or else every pattern of the chosen families.
  const patterns = picked.length > 0 ? picked : (catalog?.patterns ?? []).filter((p) => families.includes(p.family)).map((p) => p.id);
  const defaultName = picked.length > 0 ? `${picked.length} pattern${picked.length === 1 ? "" : "s"}` : families.map((f) => catalog?.families.find((x) => x.id === f)?.title ?? f).join(" + ");

  async function create() {
    try {
      const set = await withBusy("Building the set…", () => unwrap(commands.woodpeckerCreate(name.trim() || defaultName || "Woodpecker set", patterns, Number(size))));
      go({ kind: "woodpecker", setId: set.id });
    } catch (e) {
      notifyError("The set couldn't be built", e);
    }
  }

  async function remove(id: number) {
    await commands.woodpeckerDelete(id);
    load();
  }

  return (
    <div className="screen" style={{ maxWidth: 900 }}>
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "patterns", family: "tactics" })} mb="xs">
        Patterns
      </Button>
      <Title order={2} mb={4}>
        Woodpecker
      </Title>
      <Text c="dimmed" mb="lg">
        The Woodpecker Method: one fixed set of fairly easy puzzles, solved in cycles. Take your time in the first cycle; each cycle after aims at half the
        time of the one before. Patterns you have solved many times start to jump out at you. Cycles don't change your puzzle rating.
      </Text>

      {sets && sets.length > 0 && (
        <Stack gap="xs" mb="lg">
          {sets.map((s) => (
            <Card key={s.id} withBorder radius="md" padding="sm">
              <Group justify="space-between">
                <div>
                  <Text fw={600}>{s.name}</Text>
                  <Text size="xs" c="dimmed">
                    {s.size} puzzles · cycle {s.cycle}
                    {s.position > 0 ? `, ${s.position} of ${s.size} done` : ""}
                    {s.cycles.filter((c) => c.complete).length > 0 ? ` · ${s.cycles.filter((c) => c.complete).length} cycle(s) complete` : ""}
                  </Text>
                </div>
                <Group gap="xs">
                  <Button size="xs" leftSection={<IconPlayerPlay size={14} />} onClick={() => go({ kind: "woodpecker", setId: s.id })}>
                    {s.position > 0 ? "Resume" : `Cycle ${s.cycle}`}
                  </Button>
                  <Button size="xs" variant="subtle" color="red" aria-label={`Delete ${s.name}`} onClick={() => void remove(s.id)}>
                    <IconTrash size={14} />
                  </Button>
                </Group>
              </Group>
            </Card>
          ))}
        </Stack>
      )}

      <Card withBorder radius="lg" padding="md">
        <Text fw={600} mb="xs">
          New set
        </Text>
        <Text size="sm" mb={4}>
          Families
        </Text>
        <Chip.Group multiple value={families} onChange={setFamilies}>
          <Group gap="xs" mb="sm">
            {(catalog?.families ?? [])
              .filter((f) => PUZZLE_FAMILIES.includes(f.id))
              .map((f) => (
                <Chip key={f.id} value={f.id} disabled={picked.length > 0}>
                  {f.title}
                </Chip>
              ))}
          </Group>
        </Chip.Group>
        <MultiSelect
          label="Or choose patterns"
          placeholder="Any pattern of the families above"
          data={options}
          value={picked}
          onChange={setPicked}
          searchable
          clearable
          mb="sm"
        />
        <Group align="flex-end" gap="sm">
          <TextInput label="Name" placeholder={defaultName} value={name} onChange={(e) => setName(e.currentTarget.value)} style={{ flex: 1 }} />
          <div>
            <Text size="sm" mb={4}>
              Puzzles
            </Text>
            <SegmentedControl value={size} onChange={setSize} data={SIZES.map(String)} aria-label="Set size" />
          </div>
          <Button disabled={patterns.length === 0} onClick={() => void create()}>
            Build the set
          </Button>
        </Group>
      </Card>
    </div>
  );
}

type RunState = "ready" | "running" | "cycleDone";

function SetRun({ setId }: { setId: number }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const [set, setSet] = useState<WoodpeckerSet | null>(null);
  /** The next puzzle's position, shown while the cycle waits to (re)start. */
  const [preview, setPreview] = useState<Puzzle | null>(null);
  const [run, setRun] = useState<RunState>("ready");
  const [, tick] = useState(0);
  const running = useRef(false);

  const advance = useRef<() => void>(() => {});
  const onDone = useCallback(
    (r: SolveResult) => {
      void commands.woodpeckerRecord(setId, r.puzzle.id, r.solved, r.ms).then((res) => {
        if (res.status !== "ok") return notifyError("The result wasn't saved", res.error);
        setSet(res.data);
        if (res.data.position === 0) {
          running.current = false;
          setRun("cycleDone");
        } else if (running.current) {
          setTimeout(() => advance.current(), r.solved ? 350 : 900);
        }
      });
    },
    [setId],
  );
  const solver = usePuzzleSolver({ owner: OWNER, explainMisses: false, onDone, opponentDelay: 300 });
  const begin = solver.begin;
  const info = usePositionInfo(solver.fen ?? undefined);

  const next = useCallback(async () => {
    try {
      const step = await unwrap(commands.woodpeckerNext(setId));
      setSet(step.set);
      if (!running.current) return;
      if (step.puzzle) await begin(step.puzzle);
      else notifyError("A puzzle of the set is missing", "Was the puzzle database downloaded again? Build a new set.");
    } catch (e) {
      notifyError("The next puzzle couldn't be loaded", e);
    }
  }, [setId, begin]);
  advance.current = () => void next();

  useEffect(() => {
    void commands.woodpeckerNext(setId).then((r) => {
      if (r.status !== "ok") return notifyError("The set couldn't be loaded", r.error);
      setSet(r.data.set);
      setPreview(r.data.puzzle);
    });
  }, [setId]);

  // The clock ticks while a cycle runs.
  useEffect(() => {
    if (run !== "running") return;
    const id = setInterval(() => tick((n) => n + 1), 250);
    return () => clearInterval(id);
  }, [run]);

  function start() {
    running.current = true;
    setRun("running");
    void next();
  }

  function pause() {
    running.current = false;
    setRun("ready");
  }

  const cycle = set?.cycles.find((c) => c.cycle === set.cycle && !c.complete);
  const spent = (cycle?.ms ?? 0) + (run === "running" ? solver.elapsed() : 0);
  const target = set?.targetMs ?? null;
  const complete = set?.cycles.filter((c) => c.complete) ?? [];
  const last = complete[complete.length - 1];
  const phase = solver.phase;
  // Before the cycle (re)starts, the puzzle that comes next, from its solver's side.
  const previewSide = preview && preview.fen.split(" ")[1] === "w" ? "black" : "white";
  const boardFen = solver.fen ?? preview?.fen ?? "8/8/8/8/8/8/8/8 w - - 0 1";
  const orientation = solver.puzzle ? solver.solver : previewSide;

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={boardFen}
          orientation={orientation}
          turn={info?.turn ?? "white"}
          dests={run === "running" && (phase === "solving" || phase === "wrong") ? info?.dests : {}}
          movableColor={solver.solver}
          lastMove={solver.lastMove}
          check={info?.check}
          arrows={solver.arrows}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={solver.onMove}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "woodpecker", setId: null })} style={{ alignSelf: "flex-start" }}>
          Sets
        </Button>
        <Title order={4}>{set?.name ?? "Woodpecker"}</Title>
        {set && (
          <>
            <Group justify="space-between">
              <Text size="sm" fw={600}>
                Cycle {set.cycle}
              </Text>
              <Text size="xs" c="dimmed">
                {set.position} of {set.size} · {cycle ? `${cycle.solved} solved` : "not started"}
              </Text>
            </Group>
            <Progress value={(set.position / set.size) * 100} size="xs" />
            <Group justify="space-between">
              <Text size="sm" aria-live="off">
                Time: {seconds(spent)}
              </Text>
              {target !== null && (
                <Badge variant="light" color={spent > target ? "red" : "teal"}>
                  Target {seconds(target)}
                </Badge>
              )}
            </Group>
            {target !== null && <Progress value={Math.min(100, (spent / target) * 100)} size="xs" color={spent > target ? "red" : "teal"} />}
          </>
        )}
        {run === "ready" && set && (
          <>
            <Alert variant="light" color="blue">
              {set.position > 0
                ? `Resume cycle ${set.cycle} at puzzle ${set.position + 1}. The clock only counts time spent solving.`
                : set.cycle === 1
                  ? "First cycle: take your time and solve accurately. The clock only counts time spent solving."
                  : `Cycle ${set.cycle}: the same puzzles again. Aim for ${target !== null ? seconds(target) : "half your last time"}.`}
            </Alert>
            <Button leftSection={<IconPlayerPlay size={16} />} onClick={start}>
              {set.position > 0 ? "Resume" : `Start cycle ${set.cycle}`}
            </Button>
          </>
        )}
        {run === "running" && (
          <>
            <Alert
              variant="light"
              color={phase === "solved" ? "green" : phase === "wrong" || phase === "failed" ? "orange" : "blue"}
              aria-live="polite"
            >
              {phase === "opponent" && "Your opponent moves…"}
              {phase === "solving" && `Find the best move for ${solver.solver === "white" ? "White" : "Black"}.`}
              {phase === "wrong" && "Not this one: play the green arrow to go on."}
              {phase === "solved" && "Solved!"}
              {phase === "failed" && "Missed: it will come round again next cycle."}
              {phase === "idle" && "Loading…"}
            </Alert>
            <Button variant="default" leftSection={<IconPlayerPause size={16} />} onClick={pause}>
              Pause
            </Button>
          </>
        )}
        {run === "cycleDone" && last && (
          <>
            <Alert variant="light" color="green">
              Cycle {last.cycle} complete: {last.solved} of {last.attempted} solved in {seconds(last.ms ?? 0)}. Next cycle: aim for {seconds((last.ms ?? 0) / 2)}.
            </Alert>
            <Button onClick={() => setRun("ready")}>Next cycle</Button>
          </>
        )}
        {set && set.cycles.some((c) => c.complete) && <CycleHistory set={set} />}
      </div>
    </div>
  );
}

const axis = { stroke: "var(--text-dim)", fontSize: 11, tickLine: false, axisLine: false } as const;
const tooltipStyle = {
  contentStyle: { background: "var(--surface-raised)", border: "1px solid var(--hairline)", borderRadius: 8, fontSize: 12 },
  labelStyle: { color: "var(--mantine-color-text)" },
  itemStyle: { color: "var(--mantine-color-text)" },
};

/** Minutes per complete cycle (one series, one axis); accuracy in the
 *  tooltip and in the list below, which is also the chart's table. */
function CycleHistory({ set }: { set: WoodpeckerSet }) {
  const done = set.cycles.filter((c) => c.complete);
  const data = done.map((c) => ({
    cycle: `Cycle ${c.cycle}`,
    minutes: Math.round(((c.ms ?? 0) / 60_000) * 10) / 10,
    accuracy: Math.round((c.solved / Math.max(1, c.attempted)) * 100),
  }));
  return (
    <div>
      <Text size="sm" fw={600} mb={4}>
        Your cycles
      </Text>
      {data.length >= 2 && (
        <div style={{ height: 140 }} aria-hidden>
          <ResponsiveContainer>
            <BarChart data={data} margin={{ top: 6, right: 8, bottom: 0, left: -18 }}>
              <CartesianGrid stroke="var(--hairline)" vertical={false} />
              <XAxis dataKey="cycle" {...axis} />
              <YAxis {...axis} allowDecimals={false} unit=" min" width={56} />
              {set.targetMs !== null && (
                <ReferenceLine y={set.targetMs / 60_000} stroke="var(--text-dim)" strokeDasharray="4 4" label={{ value: "target", fill: "var(--text-dim)", fontSize: 11, position: "insideTopRight" }} />
              )}
              <Tooltip
                {...tooltipStyle}
                cursor={{ fill: "var(--hairline)" }}
                formatter={(v, _n, item) => [`${v} min · ${item.payload.accuracy}% solved`, "Time"]}
              />
              <Bar dataKey="minutes" fill="var(--mantine-color-blue-5)" radius={[4, 4, 0, 0]} maxBarSize={28} isAnimationActive={false} />
            </BarChart>
          </ResponsiveContainer>
        </div>
      )}
      <Stack gap={2}>
        {done.map((c) => (
          <Text key={c.cycle} size="xs" c="dimmed">
            Cycle {c.cycle}: {seconds(c.ms ?? 0)}, {c.solved} of {c.attempted} solved ({Math.round((c.solved / Math.max(1, c.attempted)) * 100)}%)
          </Text>
        ))}
      </Stack>
    </div>
  );
}
