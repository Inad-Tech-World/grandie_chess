// One unit of a play style: the coach's lessons, then the plans to carry out.

import { Badge, Button, Card, Group, Rating, SimpleGrid, Skeleton, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconPlayerPlay, IconTarget } from "@tabler/icons-react";
import { MiniBoard } from "../books/MiniBoard";
import { lessonItem, usePlayStyle, useStyleProgress } from "./StyleHome";
import { useStudy } from "./store";

export function StyleUnit({ styleId, unitId }: { styleId: string; unitId: string }) {
  const go = useStudy((s) => s.go);
  const style = usePlayStyle(styleId);
  const progress = useStyleProgress();
  const unit = style?.units.find((u) => u.id === unitId) ?? null;
  const back = { kind: "styleUnit" as const, styleId, unitId };

  return (
    <div className="screen screen-wide">
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "style", styleId })} mb="xs">
        {style?.title ?? "Play style"}
      </Button>
      {!unit ? (
        <Skeleton height={200} radius="md" />
      ) : (
        <>
          <Title order={2} mb={4}>
            {unit.title}
          </Title>
          <Text c="dimmed" mb="lg">
            {unit.summary}
          </Text>

          <Text fw={600} mb="xs">
            Watch the coach
          </Text>
          <Stack gap={6} mb="lg">
            {unit.lessons.map((l) => {
              const watched = progress?.lessons.has(lessonItem(styleId, unitId, l.id));
              return (
                <Card key={l.id} withBorder radius="md" padding="sm">
                  <Group justify="space-between">
                    <Group gap="xs">
                      <Text fw={600}>{l.title}</Text>
                      {watched && (
                        <Badge color="teal" variant="light">
                          watched
                        </Badge>
                      )}
                    </Group>
                    <Button
                      size="xs"
                      variant={watched ? "light" : "filled"}
                      leftSection={<IconPlayerPlay size={14} />}
                      onClick={() => go({ kind: "styleLesson", styleId, unitId, lessonId: l.id, title: l.title })}
                    >
                      {watched ? "Watch again" : "Watch"}
                    </Button>
                  </Group>
                </Card>
              );
            })}
          </Stack>

          <Text fw={600} mb="xs">
            Carry out the plan
          </Text>
          <SimpleGrid cols={{ base: 1, sm: 2, xl: 3 }} spacing="sm">
            {unit.practice.map((p) => {
              const result = progress?.practice.get(lessonItem(styleId, unitId, p.id));
              return (
                <Card key={p.id} withBorder radius="md" padding="md" className="study-opening">
                  <Group align="flex-start" gap="md" wrap="nowrap">
                    <MiniBoard fen={p.fen} size={120} flipped={p.side === "black"} />
                    <Stack gap={4} style={{ flex: 1, minWidth: 0 }}>
                      <Text fw={600}>{p.title}</Text>
                      <Text size="sm">{p.goalText}</Text>
                      <Text size="xs" c="dimmed">
                        You play {p.side === "white" ? "White" : "Black"} · par {p.par} moves
                      </Text>
                      {result?.success ? (
                        <Rating value={result.stars ?? 1} count={3} readOnly size="sm" aria-label={`${result.stars ?? 1} stars`} />
                      ) : result ? (
                        <Text size="xs" c="orange">
                          Not carried out yet
                        </Text>
                      ) : null}
                    </Stack>
                  </Group>
                  <Button
                    size="xs"
                    mt="sm"
                    variant={result?.success ? "light" : "filled"}
                    leftSection={<IconTarget size={14} />}
                    onClick={() =>
                      go({
                        kind: "practice",
                        target: {
                          kind: "positional",
                          item: lessonItem(styleId, unitId, p.id),
                          title: p.title,
                          fen: p.fen,
                          goal: p.goal,
                          goalText: p.goalText,
                          side: p.side,
                          intro: p.intro,
                          hints: p.hints,
                          par: p.par,
                        },
                        back,
                      })
                    }
                  >
                    {result?.success ? "Practise again" : "Practise"}
                  </Button>
                </Card>
              );
            })}
          </SimpleGrid>
        </>
      )}
    </div>
  );
}
