// Tactics by theme: your accuracy per theme, weakest first, and a lesson for
// each.

import { useEffect, useState } from "react";
import { Badge, Button, Card, Group, Progress, SegmentedControl, SimpleGrid, Skeleton, Text, Title } from "@mantine/core";
import { IconArrowLeft } from "@tabler/icons-react";
import { commands, notifyError, type TacticThemeView } from "../lib/api";
import { useStudy } from "./store";

export function TacticsHome({ track }: { track: "middlegame" | "endgame" }) {
  const go = useStudy((s) => s.go);
  const [themes, setThemes] = useState<TacticThemeView[] | null>(null);

  useEffect(() => {
    void commands.studyTacticThemes().then((r) => {
      if (r.status === "ok") setThemes(r.data);
      else notifyError("The themes couldn't be loaded", r.error);
    });
  }, []);

  const list = (themes ?? []).filter((t) => t.theme.track === track);
  const noPuzzles = themes !== null && themes.every((t) => t.available === 0);
  return (
    <div className="screen" style={{ maxWidth: 1080 }}>
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "home" })} mb="xs">
        Study
      </Button>
      <Group justify="space-between" align="flex-end" mb={4}>
        <Title order={2}>{track === "middlegame" ? "Middlegame tactics" : "Endgame puzzles"}</Title>
        <SegmentedControl
          value={track}
          onChange={(v) => go({ kind: "tactics", track: v as "middlegame" | "endgame" })}
          data={[
            { value: "middlegame", label: "Middlegame" },
            { value: "endgame", label: "Endgame" },
          ]}
        />
      </Group>
      <Text c="dimmed" mb="lg">
        Each lesson starts with the coach showing the idea on an example, then ten puzzles near your rating. Misses are explained on the board.
      </Text>
      {noPuzzles && (
        <Card withBorder radius="md" padding="md" mb="md">
          <Text size="sm">The puzzle database isn't downloaded yet. Download it once from the Puzzles screen.</Text>
        </Card>
      )}
      {themes === null ? (
        <SimpleGrid cols={{ base: 1, sm: 2, lg: 3 }} spacing="sm">
          {[0, 1, 2, 3, 4, 5].map((i) => (
            <Skeleton key={i} height={110} radius="md" />
          ))}
        </SimpleGrid>
      ) : (
        <SimpleGrid cols={{ base: 1, sm: 2, lg: 3 }} spacing="sm">
          {list.map((t) => {
            const accuracy = t.attempts ? Math.round((t.solved / t.attempts) * 100) : null;
            return (
              <Card key={t.theme.id} withBorder radius="md" padding="md" className="study-opening">
                <Group justify="space-between" mb={2}>
                  <Text fw={600}>{t.theme.title}</Text>
                  {accuracy !== null && (
                    <Badge variant="light" color={accuracy >= 70 ? "teal" : accuracy >= 50 ? "yellow" : "orange"}>
                      {accuracy}%
                    </Badge>
                  )}
                </Group>
                <Text size="sm" c="dimmed" style={{ flex: 1 }}>
                  {t.theme.description}
                </Text>
                {accuracy !== null && <Progress value={accuracy} size="xs" my={6} />}
                <Text size="xs" c="dimmed" mb="xs">
                  {t.attempts ? `${t.solved} of ${t.attempts} solved` : "Not tried yet"} · {t.available.toLocaleString()} puzzles
                </Text>
                <Button
                  size="xs"
                  variant="light"
                  disabled={t.available === 0}
                  onClick={() => go({ kind: "tacticsLesson", theme: t.theme.id, title: t.theme.title, openingTags: null, back: { kind: "tactics", track } })}
                >
                  Start the lesson
                </Button>
              </Card>
            );
          })}
        </SimpleGrid>
      )}
    </div>
  );
}
