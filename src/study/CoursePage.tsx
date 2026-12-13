// A course: its lessons (most common lines first), the test, playing it
// out, positions to practise and tactics from the opening.

import { useCallback, useEffect, useState } from "react";
import { ActionIcon, Badge, Button, Card, Group, Menu, Progress, SimpleGrid, Skeleton, Stack, Text, Title } from "@mantine/core";
import { modals } from "@mantine/modals";
import { IconArrowLeft, IconCheck, IconDots, IconEye, IconPlayerPlay, IconRefresh, IconSwords, IconTarget, IconTrash } from "@tabler/icons-react";
import { commands, notifyError, unwrap, type CourseView } from "../lib/api";
import { newId } from "../stores/app";
import { withBusy } from "../stores/busy";
import { playOut } from "./playOut";
import { useStudy } from "./store";

const pct = (x: number) => (x >= 0.01 ? `${Math.round(x * 100)}%` : "under 1%");

export function CoursePage({ courseId }: { courseId: number }) {
  const go = useStudy((s) => s.go);
  const [view, setView] = useState<CourseView | null>(null);
  const [rebuilding, setRebuilding] = useState<string | null>(null);

  const load = useCallback(async () => {
    const r = await commands.studyCourse(courseId);
    if (r.status === "ok") setView(r.data);
    else {
      notifyError("The course couldn't be opened", r.error);
      go({ kind: "openings" });
    }
  }, [courseId, go]);
  useEffect(() => void load(), [load]);

  if (!view) {
    return (
      <div className="screen" style={{ maxWidth: 980 }}>
        <Skeleton height={28} width={260} mb="md" />
        <Skeleton height={200} />
      </div>
    );
  }
  const { course, lessons, drill } = view;
  const learned = new Set(lessons.filter((l) => l.learnedAt !== null).map((l) => l.idx));
  const nextLesson = course.lessons.findIndex((_, i) => !learned.has(i));
  const imported = view.source === "lichess-study";

  async function rebuild() {
    const job = newId("rebuild");
    setRebuilding(job);
    try {
      await withBusy("Rebuilding the course…", () => unwrap(commands.studyCourseRebuild(courseId, job)));
      await load();
    } catch (e) {
      notifyError("The course couldn't be rebuilt", e);
    } finally {
      setRebuilding(null);
    }
  }

  function remove() {
    modals.openConfirmModal({
      title: "Remove this course?",
      children: <Text size="sm">Its lessons, your progress and its test positions are removed. You can build it again later.</Text>,
      labels: { confirm: "Remove", cancel: "Keep" },
      confirmProps: { color: "red" },
      onConfirm: () => void commands.studyCourseDelete(courseId).then(() => go({ kind: "openings" })),
    });
  }

  async function startPlayOut() {
    try {
      await withBusy("Setting up the game…", () => playOut(courseId, course.name, course.side));
    } catch (e) {
      notifyError("The game couldn't start", e);
    }
  }

  return (
    <div className="screen" style={{ maxWidth: 980 }}>
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "openings" })} mb="xs">
        Openings
      </Button>
      <Group justify="space-between" align="flex-start" mb={4}>
        <div>
          <Title order={2}>{course.name}</Title>
          <Group gap="xs" mt={4}>
            <Badge variant="light" color={course.side === "white" ? "gray" : "dark"}>
              as {course.side === "white" ? "White" : "Black"}
            </Badge>
            {imported ? (
              <Badge variant="light">Lichess study</Badge>
            ) : (
              <Text size="xs" c="dimmed">
                Master games since {course.since} · players rated {course.ratings.join("–")}
              </Text>
            )}
          </Group>
        </div>
        <Menu position="bottom-end">
          <Menu.Target>
            <ActionIcon variant="default" aria-label="Course options">
              <IconDots size={16} />
            </ActionIcon>
          </Menu.Target>
          <Menu.Dropdown>
            {!imported && (
              <Menu.Item leftSection={<IconRefresh size={14} />} onClick={() => void rebuild()} disabled={!!rebuilding}>
                Rebuild with the latest games
              </Menu.Item>
            )}
            <Menu.Item color="red" leftSection={<IconTrash size={14} />} onClick={remove}>
              Remove the course
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </Group>

      <SimpleGrid cols={{ base: 1, sm: 3 }} spacing="sm" my="md">
        <Card withBorder radius="md" padding="md">
          <Text size="xs" c="dimmed">
            Lessons
          </Text>
          <Text fw={700} size="lg">
            {learned.size} / {course.lessons.length}
          </Text>
          <Progress value={(learned.size / Math.max(1, course.lessons.length)) * 100} size="xs" my={6} />
          {nextLesson >= 0 && (
            <Button size="xs" leftSection={<IconPlayerPlay size={14} />} onClick={() => go({ kind: "lesson", courseId, index: nextLesson, watch: false })}>
              Lesson {nextLesson + 1}
            </Button>
          )}
        </Card>
        <Card withBorder radius="md" padding="md">
          <Text size="xs" c="dimmed">
            Test yourself
          </Text>
          <Text fw={700} size="lg">
            {drill.dueNow} due · {drill.newCards} new
          </Text>
          <Text size="xs" c="dimmed" my={6}>
            {drill.cards === 0 ? "Learn a lesson first: its positions come back to test you." : `${drill.cards} positions in all`}
          </Text>
          <Button size="xs" variant="light" leftSection={<IconTarget size={14} />} disabled={drill.dueNow + drill.newCards === 0} onClick={() => go({ kind: "test", courseId })}>
            Test
          </Button>
        </Card>
        <Card withBorder radius="md" padding="md">
          <Text size="xs" c="dimmed">
            Play it out
          </Text>
          <Text size="sm" my={6}>
            A game against an opponent at your level that follows the course, then plays on to the end. The coach watches for mistakes.
          </Text>
          <Button size="xs" variant="light" leftSection={<IconSwords size={14} />} disabled={imported && course.lessons.length === 0} onClick={() => void startPlayOut()}>
            Play it out
          </Button>
        </Card>
      </SimpleGrid>

      {course.lessons.length > 0 && (
        <>
          <Text fw={600} mb="xs">
            Lessons
          </Text>
          <Stack gap={6} mb="lg" role="list" aria-label="Lessons">
            {course.lessons.map((l, i) => (
              <Card key={i} withBorder radius="md" padding="sm" role="listitem">
                <Group justify="space-between" wrap="nowrap">
                  <Group gap="sm" wrap="nowrap">
                    <Text fw={700} c="dimmed" w={22} ta="right">
                      {i + 1}
                    </Text>
                    <div>
                      <Text fw={500}>{l.title}</Text>
                      <Text size="xs" c="dimmed">
                        {(l.reach ?? 0) >= 0.05 ? `In about ${pct(l.reach ?? 0)} of your games · ` : ""}
                        {l.path.length} moves
                      </Text>
                    </div>
                  </Group>
                  <Group gap={6} wrap="nowrap">
                    {learned.has(i) && <IconCheck size={16} color="var(--mantine-color-teal-5)" aria-label="Learned" />}
                    <ActionIcon variant="subtle" color="gray" aria-label={`Watch lesson ${i + 1}`} onClick={() => go({ kind: "lesson", courseId, index: i, watch: true })}>
                      <IconEye size={16} />
                    </ActionIcon>
                    <Button size="compact-sm" variant={learned.has(i) ? "default" : "light"} onClick={() => go({ kind: "lesson", courseId, index: i, watch: false })}>
                      {learned.has(i) ? "Review" : "Learn"}
                    </Button>
                  </Group>
                </Group>
              </Card>
            ))}
          </Stack>
        </>
      )}

      {view.positions.length > 0 && (
        <>
          <Text fw={600} mb={4}>
            Practise the positions
          </Text>
          <Text size="sm" c="dimmed" mb="xs">
            Play on from where the lessons end, against the engine, and keep the position under control.
          </Text>
          <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="xs" mb="lg">
            {view.positions.map((p) => (
              <Card
                key={p.title}
                withBorder
                radius="md"
                padding="sm"
                role="button"
                className="study-row"
                onClick={() =>
                  go({
                    kind: "practice",
                    target: { kind: "position", item: `course:${courseId}:${p.title}`, title: p.title, fen: p.fen, goal: p.goal, side: p.side, intro: p.intro, hints: [], par: null },
                    back: { kind: "course", courseId },
                  })
                }
              >
                <Text size="sm" fw={500}>
                  {p.title}
                </Text>
                <Text size="xs" c="dimmed">
                  Goal: {p.goal}
                </Text>
              </Card>
            ))}
          </SimpleGrid>
        </>
      )}

      {view.openingTags.length > 0 && (
        <Card withBorder radius="md" padding="md">
          <Group justify="space-between">
            <div>
              <Text fw={600}>Tactics from this opening</Text>
              <Text size="sm" c="dimmed">
                Puzzles from real games that began like yours.
              </Text>
            </div>
            <Button
              variant="light"
              onClick={() =>
                go({ kind: "tacticsLesson", theme: null, title: `Tactics: ${course.name}`, openingTags: view.openingTags, back: { kind: "course", courseId } })
              }
            >
              Start
            </Button>
          </Group>
        </Card>
      )}
    </div>
  );
}
