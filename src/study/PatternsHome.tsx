// The Patterns track: the training modes (review, Woodpecker, flash memory,
// structure spotting) and every pattern of a family with its mastery level,
// accuracy and solve time.

import { useCallback, useEffect, useRef, useState } from "react";
import { Badge, Button, Card, Group, Progress, SegmentedControl, SimpleGrid, Skeleton, Text, Title, Tooltip } from "@mantine/core";
import { IconArrowLeft, IconBolt, IconBrain, IconChessKnight, IconRefresh } from "@tabler/icons-react";
import { commands, events, notifyError, type Family, type PatternView, type PatternsHome as Home } from "../lib/api";
import { useApp } from "../stores/app";
import { MASTERY, seconds } from "./patterns";
import { useStudy } from "./store";

export function PatternsHome({ family }: { family: Family }) {
  const go = useStudy((s) => s.go);
  const [home, setHome] = useState<Home | null>(null);
  const [preparing, setPreparing] = useState<number | null>(null);

  const load = useCallback(() => {
    void commands.patternsHome().then((r) => {
      if (r.status === "ok") setHome(r.data);
      else notifyError("The patterns couldn't be loaded", r.error);
    });
  }, []);
  useEffect(load, [load]);

  // Puzzles downloaded before this track existed still need their
  // attacking sacrifices found: once, in the background.
  const started = useRef(false);
  useEffect(() => {
    if (!home?.needsPreparing || started.current) return;
    started.current = true;
    setPreparing(0);
    const un = events.importProgress.listen((e) => e.payload.jobId === "patterns" && setPreparing(e.payload.seen / Math.max(1, e.payload.imported)));
    void commands.patternsPrepare().then((r) => {
      void un.then((f) => f());
      if (r.status === "error") notifyError("The attacking sacrifices couldn't be prepared", r.error);
      setPreparing(1);
      load();
    });
  }, [home?.needsPreparing, load]);

  const list = (home?.patterns ?? []).filter((p) => p.pattern.family === family);
  const familyInfo = home?.families.find((f) => f.id === family);
  const woodpecker = home?.woodpecker;
  return (
    <div className="screen screen-wide">
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "home" })} mb="xs">
        Study
      </Button>
      <Title order={2} mb={4}>
        Patterns
      </Title>
      <Text c="dimmed" mb="lg">
        Strong players don't calculate more: they recognise. Each pattern has a lesson, then puzzles that are timed, because a pattern is learned once you
        see it at a glance. Misses come back for review until they stick.
      </Text>

      {home && home.puzzles === 0 && (
        <Card withBorder radius="md" padding="md" mb="md">
          <Group justify="space-between">
            <Text size="sm">The puzzle database isn't downloaded yet. Download it once from the Puzzles screen; structures and flash memory work without it.</Text>
            <Button size="xs" variant="light" onClick={() => useApp.getState().setSection("puzzles")}>
              Puzzles
            </Button>
          </Group>
        </Card>
      )}
      {preparing !== null && preparing < 1 && (
        <Card withBorder radius="md" padding="md" mb="md">
          <Text size="sm" mb={6}>
            Finding the attacking sacrifices among your puzzles… (once)
          </Text>
          <Progress value={preparing * 100} animated />
        </Card>
      )}

      <SimpleGrid cols={{ base: 1, sm: 2, xl: 4 }} spacing="md" mb="lg">
        <Card withBorder radius="lg" padding="md" className="study-track">
          <Group gap={6}>
            <IconRefresh size={22} stroke={1.5} />
            <Text fw={700}>Review</Text>
          </Group>
          <Text size="sm" c="dimmed" my={6}>
            Puzzles you missed come back with spaced repetition until you solve them quickly.
          </Text>
          {home ? (
            <Text size="xs" c="dimmed" mb="sm">
              {home.review.due} due · {home.review.total} in review
            </Text>
          ) : (
            <Skeleton height={12} width={100} mb="sm" />
          )}
          <Button mt="auto" disabled={!home || home.review.due === 0} onClick={() => go({ kind: "patternReview" })}>
            {home && home.review.due > 0 ? `Review ${home.review.due}` : "Nothing due"}
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="md" className="study-track">
          <Group gap={6}>
            <IconBolt size={22} stroke={1.5} />
            <Text fw={700}>Woodpecker</Text>
          </Group>
          <Text size="sm" c="dimmed" my={6}>
            One set of easier puzzles, solved again and again, each cycle in half the time, until the patterns are reflexes.
          </Text>
          {home ? (
            <Text size="xs" c="dimmed" mb="sm">
              {woodpecker
                ? `${woodpecker.name}: cycle ${woodpecker.cycle}, ${woodpecker.position} of ${woodpecker.size}${woodpecker.targetMs ? ` · target ${seconds(woodpecker.targetMs)}` : ""}`
                : "No set yet"}
            </Text>
          ) : (
            <Skeleton height={12} width={120} mb="sm" />
          )}
          <Button mt="auto" variant="light" disabled={home?.puzzles === 0} onClick={() => go({ kind: "woodpecker", setId: woodpecker?.id ?? null })}>
            {woodpecker ? "Continue" : "Build a set"}
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="md" className="study-track">
          <Group gap={6}>
            <IconBrain size={22} stroke={1.5} />
            <Text fw={700}>Flash memory</Text>
          </Group>
          <Text size="sm" c="dimmed" my={6}>
            See a master position for a few seconds, then rebuild it. Real positions are remembered in chunks: this trains them.
          </Text>
          {home ? (
            <Text size="xs" c="dimmed" mb="sm">
              Level {home.flash.level} of 4 · {home.flash.rounds} round{home.flash.rounds === 1 ? "" : "s"}
            </Text>
          ) : (
            <Skeleton height={12} width={100} mb="sm" />
          )}
          <Button mt="auto" variant="light" onClick={() => go({ kind: "flash" })}>
            Flash memory
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="md" className="study-track">
          <Group gap={6}>
            <IconChessKnight size={22} stroke={1.5} />
            <Text fw={700}>Structure spotting</Text>
          </Group>
          <Text size="sm" c="dimmed" my={6}>
            Name the pawn structure of a master game and choose its plan. The coach then shows both sides' plans.
          </Text>
          {home ? (
            <Text size="xs" c="dimmed" mb="sm">
              {home.masterGames.toLocaleString()} master games in your library
            </Text>
          ) : (
            <Skeleton height={12} width={120} mb="sm" />
          )}
          <Button mt="auto" variant="light" onClick={() => go({ kind: "structures", focus: null })}>
            Spot structures
          </Button>
        </Card>
      </SimpleGrid>

      <Group justify="space-between" align="flex-end" mb={4}>
        <Title order={3}>{familyInfo?.title ?? "Patterns"}</Title>
        <SegmentedControl
          value={family}
          onChange={(v) => go({ kind: "patterns", family: v as Family })}
          data={(home?.families ?? []).map((f) => ({ value: f.id, label: f.title }))}
          aria-label="Pattern family"
        />
      </Group>
      <Text c="dimmed" size="sm" mb="md">
        {familyInfo?.summary}
      </Text>
      {home === null ? (
        <SimpleGrid cols={{ base: 1, sm: 2, lg: 3, xl: 4 }} spacing="sm">
          {[0, 1, 2, 3, 4, 5].map((i) => (
            <Skeleton key={i} height={130} radius="md" />
          ))}
        </SimpleGrid>
      ) : (
        <SimpleGrid cols={{ base: 1, sm: 2, lg: 3, xl: 4 }} spacing="sm">
          {list.map((v) => (
            <PatternCard key={v.pattern.id} view={v} />
          ))}
        </SimpleGrid>
      )}
    </div>
  );
}

function PatternCard({ view }: { view: PatternView }) {
  const go = useStudy((s) => s.go);
  const { pattern, stats, available } = view;
  const structure = "structure" in pattern.source;
  const mastery = MASTERY[stats.mastery];
  const accuracy = stats.recentAttempts ? Math.round((stats.recentSolved / stats.recentAttempts) * 100) : null;
  const back = { kind: "patterns" as const, family: pattern.family };
  return (
    <Card withBorder radius="md" padding="md" className="study-opening">
      <Group justify="space-between" mb={2} wrap="nowrap">
        <Text fw={600}>{pattern.title}</Text>
        <Tooltip label={mastery.hint} withArrow>
          <Badge variant="light" color={mastery.color}>
            {mastery.label}
          </Badge>
        </Tooltip>
      </Group>
      <Text size="sm" c="dimmed" style={{ flex: 1 }}>
        {pattern.description}
      </Text>
      {accuracy !== null && <Progress value={accuracy} size="xs" my={6} color={mastery.color} />}
      <Text size="xs" c="dimmed" mb="xs">
        {stats.attempts
          ? `${accuracy}% of the last ${stats.recentAttempts}${stats.medianMs !== null ? ` · median ${seconds(stats.medianMs)}` : ""}`
          : "Not tried yet"}
        {!structure && ` · ${available.toLocaleString()} puzzles`}
      </Text>
      <Button
        size="xs"
        variant="light"
        disabled={!structure && available === 0}
        onClick={() =>
          structure
            ? go({ kind: "structures", focus: pattern.id })
            : go({ kind: "patternLesson", pattern: pattern.id, title: pattern.title, openingTags: null, back })
        }
      >
        {structure ? "Learn and spot it" : "Start the lesson"}
      </Button>
    </Card>
  );
}
