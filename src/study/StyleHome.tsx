// A play style's home: what it is about, its units with progress, "Find
// the plan" from the masters, games from classic structures, and the
// openings that suit the style.

import { useEffect, useMemo, useState } from "react";
import { Badge, Button, Card, Group, Modal, Progress, Select, SimpleGrid, Skeleton, Stack, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconBook2, IconChessKnight, IconCrown, IconPlayerPlay } from "@tabler/icons-react";
import { commands, notifyError, type OpponentLevel, type PlayStyle, type StudyResult } from "../lib/api";
import { MiniBoard } from "../books/MiniBoard";
import { withBusy } from "../stores/busy";
import { opponentFor, playStructure } from "./playOut";
import { useStudy } from "./store";

/** Lessons watched and practice results of a style, by item id. */
export interface StyleProgress {
  lessons: Set<string>;
  practice: Map<string, StudyResult>;
}

export function useStyleProgress(): StyleProgress | null {
  const [progress, setProgress] = useState<StyleProgress | null>(null);
  useEffect(() => {
    void Promise.all([commands.studyResults("positional-lesson"), commands.studyResults("positional")]).then(([l, p]) => {
      setProgress({
        lessons: new Set(l.status === "ok" ? l.data.filter((r) => r.success).map((r) => r.item) : []),
        practice: new Map(p.status === "ok" ? p.data.map((r) => [r.item, r]) : []),
      });
    });
  }, []);
  return progress;
}

export function usePlayStyle(styleId: string): PlayStyle | null {
  const [style, setStyle] = useState<PlayStyle | null>(null);
  useEffect(() => {
    void commands.studyStyles().then((r) => {
      if (r.status === "ok") setStyle(r.data.find((s) => s.id === styleId) ?? null);
      else notifyError("The style lessons couldn't be loaded", r.error);
    });
  }, [styleId]);
  return style;
}

function PlayStructureModal({ style, opened, onClose }: { style: PlayStyle; opened: boolean; onClose: () => void }) {
  const [levels, setLevels] = useState<OpponentLevel[]>([]);
  const [structureId, setStructureId] = useState<string | null>(style.structures[0]?.id ?? null);
  const [levelId, setLevelId] = useState<string | null>(null);
  useEffect(() => {
    if (!opened) return;
    void commands.levelsList().then((all) => setLevels(all.filter((l) => l.kind === "maia" || l.kind === "leela")));
    void opponentFor()
      .then((o) => setLevelId((id) => id ?? o.id))
      .catch(() => {});
  }, [opened]);
  const structure = style.structures.find((s) => s.id === structureId) ?? null;
  const level = levels.find((l) => l.id === levelId) ?? null;

  async function start() {
    if (!structure || !level) return;
    try {
      await withBusy("Starting the game…", () => playStructure(structure.fen, structure.title, structure.side, level));
      onClose();
    } catch (e) {
      notifyError("The game couldn't start", e);
    }
  }

  return (
    <Modal opened={opened} onClose={onClose} title="Play a positional game" centered size="lg">
      <Group align="flex-start" gap="lg" wrap="nowrap">
        {structure && <MiniBoard fen={structure.fen} size={200} flipped={structure.side === "black"} />}
        <Stack gap="sm" style={{ flex: 1 }}>
          <Select
            label="Structure"
            data={style.structures.map((s) => ({ value: s.id, label: `${s.title} (as ${s.side === "white" ? "White" : "Black"})` }))}
            value={structureId}
            onChange={setStructureId}
            allowDeselect={false}
          />
          {structure && (
            <>
              <Text size="sm">{structure.summary}</Text>
              <Text size="xs" c="dimmed" ff="monospace">
                {structure.moves}
              </Text>
            </>
          )}
          <Select
            label="Opponent"
            data={levels.map((l) => ({ value: l.id, label: l.elo ? `${l.name} (about ${l.elo})` : l.name }))}
            value={levelId}
            onChange={setLevelId}
            allowDeselect={false}
            placeholder="Choose an opponent"
          />
          <Text size="xs" c="dimmed">
            The positional coach watches the game: it explains mistakes, comments when a move changes the structure, and its Plan button reads the position
            for you. The game is untimed.
          </Text>
          <Button leftSection={<IconPlayerPlay size={16} />} disabled={!structure || !level} onClick={() => void start()}>
            Play
          </Button>
        </Stack>
      </Group>
    </Modal>
  );
}

export function StyleHome({ styleId }: { styleId: string }) {
  const go = useStudy((s) => s.go);
  const style = usePlayStyle(styleId);
  const progress = useStyleProgress();
  const [playing, setPlaying] = useState(false);

  const totals = useMemo(() => {
    if (!style || !progress) return null;
    const lessons = style.units.flatMap((u) => u.lessons.map((l) => `${style.id}:${u.id}:${l.id}`));
    const practice = style.units.flatMap((u) => u.practice.map((p) => `${style.id}:${u.id}:${p.id}`));
    return {
      lessons: lessons.length,
      watched: lessons.filter((id) => progress.lessons.has(id)).length,
      practice: practice.length,
      solved: practice.filter((id) => progress.practice.get(id)?.success).length,
    };
  }, [style, progress]);

  return (
    <div className="screen screen-wide">
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "home" })} mb="xs">
        Study
      </Button>
      <Group justify="space-between" align="flex-end" mb={4}>
        <div>
          <Text size="sm" c="teal.4" fw={500}>
            Play style
          </Text>
          <Title order={2}>{style?.title ?? "Positional play"}</Title>
        </div>
        {totals && (
          <Text size="sm" c="dimmed" className="tabular">
            {totals.watched}/{totals.lessons} lessons · {totals.solved}/{totals.practice} plans carried out
          </Text>
        )}
      </Group>
      {style ? (
        <Text c="dimmed" mb="lg">
          {style.description}
        </Text>
      ) : (
        <Skeleton height={40} mb="lg" />
      )}

      <SimpleGrid cols={{ base: 1, md: 3 }} spacing="md" mb="lg">
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconCrown size={26} stroke={1.5} />
          <Text fw={700} mt={6}>
            Find the plan
          </Text>
          <Text size="sm" c="dimmed" mb="sm" style={{ flex: 1 }}>
            Quiet moments from games of Capablanca, Karpov, Petrosian, Carlsen and other positional masters. Guess their move; any move as good counts.
          </Text>
          <Button fullWidth onClick={() => go({ kind: "findPlan", styleId })}>
            Find the plan
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconChessKnight size={26} stroke={1.5} />
          <Text fw={700} mt={6}>
            Play a positional game
          </Text>
          <Text size="sm" c="dimmed" mb="sm" style={{ flex: 1 }}>
            Start from a classic structure (Carlsbad, isolated pawn, Maroczy bind and more) and play it out with the positional coach beside you.
          </Text>
          <Button fullWidth disabled={!style} onClick={() => setPlaying(true)}>
            Choose a structure
          </Button>
        </Card>
        <Card withBorder radius="lg" padding="lg" className="study-track">
          <IconBook2 size={26} stroke={1.5} />
          <Text fw={700} mt={6}>
            Openings for this style
          </Text>
          <Text size="sm" c="dimmed" mb="sm" style={{ flex: 1 }}>
            Openings that lead to games about structure and plans: the Queen's Gambit, Catalan, Caro-Kann, London, Berlin and more.
          </Text>
          <Button fullWidth variant="light" onClick={() => go({ kind: "openings", style: "positional" })}>
            Positional openings
          </Button>
        </Card>
      </SimpleGrid>

      <Text fw={600} mb="xs">
        Units
      </Text>
      {!style ? (
        <SimpleGrid cols={{ base: 1, sm: 2, xl: 3 }} spacing="sm">
          {[0, 1, 2, 3].map((i) => (
            <Skeleton key={i} height={120} radius="md" />
          ))}
        </SimpleGrid>
      ) : (
        <SimpleGrid cols={{ base: 1, sm: 2, xl: 3 }} spacing="sm">
          {style.units.map((u, i) => {
            const items = [...u.lessons.map((l) => `${style.id}:${u.id}:${l.id}`), ...u.practice.map((p) => `${style.id}:${u.id}:${p.id}`)];
            const done = progress ? items.filter((id) => progress.lessons.has(id) || progress.practice.get(id)?.success).length : 0;
            const stars = progress ? u.practice.reduce((n, p) => n + (progress.practice.get(`${style.id}:${u.id}:${p.id}`)?.stars ?? 0), 0) : 0;
            return (
              <Card key={u.id} withBorder radius="md" padding="md" className="study-row" role="button" onClick={() => go({ kind: "styleUnit", styleId, unitId: u.id })}>
                <Group justify="space-between" mb={2} wrap="nowrap">
                  <Text fw={600}>
                    {i + 1}. {u.title}
                  </Text>
                  {done === items.length && items.length > 0 ? (
                    <Badge color="teal" variant="light">
                      done
                    </Badge>
                  ) : stars > 0 ? (
                    <Badge variant="light" color="yellow">
                      {stars} ★
                    </Badge>
                  ) : null}
                </Group>
                <Text size="sm" c="dimmed">
                  {u.summary}
                </Text>
                <Progress value={(done / Math.max(1, items.length)) * 100} size="xs" mt={8} aria-label={`${u.title} progress`} />
                <Text size="xs" c="dimmed" mt={4}>
                  {u.lessons.length} lesson{u.lessons.length === 1 ? "" : "s"} · {u.practice.length} plan{u.practice.length === 1 ? "" : "s"} to carry out
                </Text>
              </Card>
            );
          })}
        </SimpleGrid>
      )}
      {style && <PlayStructureModal style={style} opened={playing} onClose={() => setPlaying(false)} />}
    </div>
  );
}

/** The results id of a style lesson or practice position. */
export function lessonItem(styleId: string, unitId: string, lessonId: string) {
  return `${styleId}:${unitId}:${lessonId}`;
}
