// Choosing an opening to study: the catalogue by group, the courses already
// built, and a course from a line of the user's own. Building looks the
// opening up once (a minute or two) and then works offline.

import { useEffect, useMemo, useState } from "react";
import { Badge, Button, Card, Group, Loader, Modal, SegmentedControl, SimpleGrid, Stack, Text, TextInput, Title } from "@mantine/core";
import { IconArrowLeft, IconChevronRight } from "@tabler/icons-react";
import { commands, events, notifyError, unwrap, type CatalogOpening, type CourseInfo, type Side } from "../lib/api";
import { START_FEN } from "../lib/tree";
import { newId } from "../stores/app";
import { useStudy } from "./store";

interface Building {
  job: string;
  name: string;
  done: number;
  note: string;
}

/** About how many positions a course looks up, for the progress bar. */
const EXPECTED_POSITIONS = 80;

export function OpeningCatalog() {
  const go = useStudy((s) => s.go);
  const [openings, setOpenings] = useState<CatalogOpening[]>([]);
  const [courses, setCourses] = useState<CourseInfo[] | null>(null);
  const [building, setBuilding] = useState<Building | null>(null);
  const [line, setLine] = useState("");
  const [lineSide, setLineSide] = useState<Side>("white");

  useEffect(() => {
    void commands.studyCatalog().then(setOpenings);
    void commands.studyCourses().then((r) => setCourses(r.status === "ok" ? r.data : []));
  }, []);

  useEffect(() => {
    const un = events.studyProgress.listen((e) => {
      setBuilding((b) => (b && b.job === e.payload.job ? { ...b, done: e.payload.done === 4294967295 ? b.done : e.payload.done, note: e.payload.note } : b));
    });
    return () => void un.then((f) => f());
  }, []);

  const groups = useMemo(() => {
    const out = new Map<string, CatalogOpening[]>();
    for (const o of openings) out.set(o.group, [...(out.get(o.group) ?? []), o]);
    return [...out.entries()];
  }, [openings]);
  const courseFor = (o: CatalogOpening) => courses?.find((c) => c.openingId === o.id && c.side === o.side);

  async function build(name: string, run: (job: string) => Promise<number>) {
    const job = newId("course");
    setBuilding({ job, name, done: 0, note: "Starting…" });
    try {
      const id = await run(job);
      go({ kind: "course", courseId: id });
    } catch (e) {
      notifyError("The course couldn't be built", e);
    } finally {
      setBuilding(null);
    }
  }

  async function buildLine() {
    const sans = line
      .replace(/\d+\.(\.\.)?/g, " ")
      .split(/\s+/)
      .filter(Boolean);
    try {
      const applied = await unwrap(commands.chessApplySanLine(START_FEN, sans));
      if (applied.length !== sans.length) throw new Error(`The move "${sans[applied.length]}" isn't legal there.`);
      await build("Your line", (job) => unwrap(commands.studyCourseBuild(null, applied.map((m) => m.uci), lineSide, job)));
    } catch (e) {
      notifyError("That line can't be used", e);
    }
  }

  return (
    <div className="screen" style={{ maxWidth: 1080 }}>
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "home" })} mb="xs">
        Study
      </Button>
      <Title order={2} mb={4}>
        Openings
      </Title>
      <Text c="dimmed" mb="lg">
        Each course follows today's master moves for your side and the replies players at your level really choose, checked by the engine.
      </Text>

      {courses && courses.length > 0 && (
        <>
          <Text fw={600} mb="xs">
            Your courses
          </Text>
          <Stack gap={6} mb="lg">
            {courses.map((c) => (
              <Card key={c.id} withBorder radius="md" padding="sm" className="study-row" onClick={() => go({ kind: "course", courseId: c.id })} role="button">
                <Group justify="space-between">
                  <Group gap="xs">
                    <Text fw={600}>{c.name}</Text>
                    <Badge variant="light" color={c.side === "white" ? "gray" : "dark"}>
                      as {c.side === "white" ? "White" : "Black"}
                    </Badge>
                    {c.source === "lichess-study" && <Badge variant="light">Lichess study</Badge>}
                  </Group>
                  <Group gap="md">
                    <Text size="xs" c="dimmed">
                      {c.learned}/{c.lessons} lessons
                      {c.due > 0 ? ` · ${c.due} to test` : ""}
                    </Text>
                    <IconChevronRight size={16} />
                  </Group>
                </Group>
              </Card>
            ))}
          </Stack>
        </>
      )}

      {groups.map(([group, list]) => (
        <div key={group}>
          <Text fw={600} mb="xs">
            {group}
          </Text>
          <SimpleGrid cols={{ base: 1, sm: 2, lg: 3 }} spacing="sm" mb="lg">
            {list.map((o) => {
              const existing = courseFor(o);
              return (
                <Card key={o.id} withBorder radius="md" padding="md" className="study-opening">
                  <Text fw={600}>{o.name}</Text>
                  <Text size="xs" c="dimmed" mb={4}>
                    {o.moves}
                  </Text>
                  <Text size="sm" mb="sm" style={{ flex: 1 }}>
                    {o.summary}
                  </Text>
                  <Button
                    size="xs"
                    variant={existing ? "light" : "filled"}
                    onClick={() =>
                      existing ? go({ kind: "course", courseId: existing.id }) : void build(o.name, (job) => unwrap(commands.studyCourseBuild(o.id, null, null, job)))
                    }
                    disabled={!!building}
                  >
                    {existing ? `Open course (${existing.learned}/${existing.lessons})` : "Build the course"}
                  </Button>
                </Card>
              );
            })}
          </SimpleGrid>
        </div>
      ))}

      <Card withBorder radius="lg" padding="md">
        <Text fw={600} mb={4}>
          A line of your own
        </Text>
        <Text size="sm" c="dimmed" mb="sm">
          Type the moves that lead to your position, for example "1.e4 c5 2.Nc3", and choose your side.
        </Text>
        <Group gap="xs" align="flex-end">
          <TextInput style={{ flex: 1 }} placeholder="1.e4 c5 2.Nc3" value={line} onChange={(e) => setLine(e.currentTarget.value)} aria-label="Your line" />
          <SegmentedControl
            value={lineSide}
            onChange={(v) => setLineSide(v as Side)}
            data={[
              { value: "white", label: "As White" },
              { value: "black", label: "As Black" },
            ]}
          />
          <Button disabled={!line.trim() || !!building} onClick={() => void buildLine()}>
            Build
          </Button>
        </Group>
      </Card>

      <Modal opened={!!building} onClose={() => {}} withCloseButton={false} centered title={building ? `Building: ${building.name}` : ""}>
        <Stack gap="xs" align="center">
          <Loader size="sm" />
          <Text size="sm">{building?.note}</Text>
          <Text size="xs" c="dimmed" ta="center">
            Looking up what masters and players at your level play, and checking it with the engine ({Math.min(building?.done ?? 0, EXPECTED_POSITIONS)} positions
            so far). This takes a minute or two, once.
          </Text>
        </Stack>
      </Modal>
    </div>
  );
}
