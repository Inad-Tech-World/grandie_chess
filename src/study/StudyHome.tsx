// Study's front page: the three tracks, what's waiting (tests due, the
// course in progress), and importing a Lichess study.

import { useEffect, useState } from "react";
import { Badge, Button, Card, Group, Progress, SimpleGrid, Skeleton, Stack, Text, TextInput, Title } from "@mantine/core";
import { IconBook2, IconBrain, IconChess, IconCrown, IconDownload, IconPlayerPlay } from "@tabler/icons-react";
import { commands, notifyError, unwrap, type StudyOverview } from "../lib/api";
import { withBusy } from "../stores/busy";
import { themeLabel } from "../screens/PuzzlesScreen";
import { useStudy } from "./store";
import { usePatternCatalog } from "./patterns";

export function StudyHome() {
  const go = useStudy((s) => s.go);
  const [overview, setOverview] = useState<StudyOverview | null>(null);
  const [link, setLink] = useState("");
  const catalog = usePatternCatalog();
  const patternTitle = (id: string) => catalog?.patterns.find((p) => p.id === id)?.title ?? themeLabel(id);

  useEffect(() => {
    void commands.studyOverview().then((r) => {
      if (r.status === "ok") setOverview(r.data);
      else notifyError("Couldn't load your studies", r.error);
    });
  }, []);

  async function importStudy() {
    try {
      const ids = await withBusy("Importing the study…", () => unwrap(commands.studyImport(link.trim())));
      setLink("");
      if (ids[0] !== undefined) go({ kind: "course", courseId: ids[0] });
    } catch (e) {
      notifyError("The study couldn't be imported", e);
    }
  }

  const current = overview?.courses[0];
  const due = overview?.drill.dueNow ?? 0;
  // The weakest few, leaving out any solved every time so far.
  const weakest = overview?.themes.filter((t) => t.solved < t.attempts).slice(0, 3) ?? [];
  return (
    <div className="screen screen-wide">
      <Title order={2} mb={4}>
        Study
      </Title>
      <Text c="dimmed" mb="lg">
        Your coach teaches you openings with the replies you'll really meet, then you test yourself and play on to the endgame. Patterns (tactics, mates,
        sacrifices and pawn structures), the essential endgames and a playing style complete the picture.
      </Text>

      {overview && (current || due > 0) && (
        <Card withBorder radius="lg" padding="md" mb="md">
          <Group justify="space-between">
            <div>
              {current && (
                <Text fw={600}>
                  Continue: {current.name}{" "}
                  <Text span size="sm" c="dimmed">
                    {current.learned} of {current.lessons} lessons learned
                  </Text>
                </Text>
              )}
              {due > 0 && (
                <Text size="sm" c="dimmed">
                  {due} position{due === 1 ? "" : "s"} to test today
                </Text>
              )}
            </div>
            <Group gap="xs">
              {due > 0 && (
                <Button variant="light" onClick={() => go({ kind: "test", courseId: null })}>
                  Test yourself
                </Button>
              )}
              {current && (
                <Button leftSection={<IconPlayerPlay size={16} />} onClick={() => go({ kind: "course", courseId: current.id })}>
                  Continue
                </Button>
              )}
            </Group>
          </Group>
        </Card>
      )}

      <SimpleGrid cols={{ base: 1, sm: 2, xl: 4 }} spacing="md" mb="lg">
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconBook2 size={28} stroke={1.5} />
          <Text fw={700} mt={6}>
            Openings
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            Learn an opening move by move, with the common replies at your level and today's master moves. Then test yourself and play it out.
          </Text>
          {overview ? (
            <Text size="xs" c="dimmed" mb="sm">
              {overview.courses.length} course{overview.courses.length === 1 ? "" : "s"}
            </Text>
          ) : (
            <Skeleton height={12} width={80} mb="sm" />
          )}
          <Button fullWidth mt="auto" onClick={() => go({ kind: "openings" })}>
            Choose an opening
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconBrain size={28} stroke={1.5} />
          <Text fw={700} mt={6}>
            Patterns
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            Train your eye: tactics, named mates, attacking sacrifices and pawn structures, timed so they become automatic. With Woodpecker cycles and
            flash memory.
          </Text>
          {weakest.length > 0 ? (
            <Group gap={4} mb="sm">
              {weakest.map((t) => (
                <Badge key={t.theme} variant="light" color="orange">
                  {patternTitle(t.theme)}: {Math.round((t.solved / Math.max(1, t.attempts)) * 100)}%
                </Badge>
              ))}
            </Group>
          ) : (
            <Text size="xs" c="dimmed" mb="sm">
              Your weakest patterns will show here.
            </Text>
          )}
          {overview?.woodpecker && (
            <Text size="xs" c="dimmed" mb="sm">
              Woodpecker: cycle {overview.woodpecker.cycle}, {overview.woodpecker.position} of {overview.woodpecker.size}
            </Text>
          )}
          <Group gap="xs" mt="auto">
            <Button style={{ flex: "1 1 auto" }} onClick={() => go({ kind: "patterns", family: "tactics" })}>
              Train patterns
            </Button>
            {overview && overview.patternsDue > 0 && (
              <Button style={{ flex: "1 1 auto" }} variant="light" onClick={() => go({ kind: "patternReview" })}>
                Review {overview.patternsDue}
              </Button>
            )}
          </Group>
        </Card>
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconCrown size={28} stroke={1.5} />
          <Text fw={700} mt={6}>
            Endgame
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            The essential endgames, played against perfect defence: basic mates, pawn endings, Lucena and Philidor, and more.
          </Text>
          {overview ? (
            <>
              <Text size="xs" c="dimmed">
                {overview.endgamesSolved} of {overview.endgamesTotal} solved · {overview.endgameStars} stars
              </Text>
              <Progress value={(overview.endgamesSolved / Math.max(1, overview.endgamesTotal)) * 100} size="xs" mt={4} mb="sm" />
            </>
          ) : (
            <Skeleton height={12} width={120} mb="sm" />
          )}
          <Group gap="xs" mt="auto">
            <Button style={{ flex: "1 1 auto" }} onClick={() => go({ kind: "endgames" })}>
              Endgames
            </Button>
            <Button style={{ flex: "1 1 auto" }} variant="light" onClick={() => go({ kind: "patterns", family: "endgame" })}>
              Puzzles
            </Button>
          </Group>
        </Card>
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconChess size={28} stroke={1.5} />
          <Group gap={6} mt={6}>
            <Text fw={700}>Play style</Text>
            <Badge size="xs" variant="light" color="teal">
              Positional
            </Badge>
          </Group>
          <Text size="sm" c="dimmed" mb="sm">
            Learn to play like Capablanca and Karpov: weak pawns, outposts, open files and good bishops. The coach shows each plan, then you carry it out.
          </Text>
          <Button fullWidth mt="auto" onClick={() => go({ kind: "style", styleId: "positional" })}>
            Positional play
          </Button>
        </Card>
      </SimpleGrid>

      <Card withBorder radius="lg" padding="md">
        <Text fw={600} mb={4}>
          Import a Lichess study
        </Text>
        <Text size="sm" c="dimmed" mb="sm">
          Paste the link of a public study: its chapters become lessons, and chapters with a goal become practice positions.
        </Text>
        <Stack gap="xs">
          <Group gap="xs" align="flex-end">
            <TextInput
              style={{ flex: 1 }}
              placeholder="https://lichess.org/study/…"
              value={link}
              onChange={(e) => setLink(e.currentTarget.value)}
              aria-label="Lichess study link"
            />
            <Button leftSection={<IconDownload size={16} />} disabled={!link.trim()} onClick={() => void importStudy()}>
              Import
            </Button>
          </Group>
        </Stack>
      </Card>
    </div>
  );
}
