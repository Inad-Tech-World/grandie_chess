// The welcome screen: today's puzzles, the puzzle rating and training
// streak, openings due for review, and the training tracks.

import { useEffect, useState, type ReactNode } from "react";
import { Anchor, Badge, Button, Card, Group, Skeleton, Stack, Text, Title, UnstyledButton } from "@mantine/core";
import { IconArrowRight, IconBolt, IconBook, IconBrain, IconMicroscope, IconPlayerPlay, IconPuzzle, IconSchool } from "@tabler/icons-react";
import { commands, notifyError, type DailySet, type DueOpening, type HomeOverview, type Puzzle } from "../lib/api";
import { openAnalysis, openNewGame } from "../lib/actions";
import { applyMove } from "../lib/applyMove";
import { useApp } from "../stores/app";
import { MiniBoard } from "../books/MiniBoard";
import { themeLabel, openPuzzles } from "../screens/PuzzlesScreen";
import { openOpenings } from "../screens/OpeningsScreen";
import { useStudy, type StudyView } from "../study/store";
import { PremiumBadge } from "../premium/PremiumBadge";

function openStudy(view: StudyView) {
  useStudy.getState().go(view);
  useApp.getState().setSection("study");
}

const plural = (n: number, word: string, many = `${word}s`) => `${n.toLocaleString()} ${n === 1 ? word : many}`;

/** Whether Leela can play: the lc0 engine and a Leela network installed. */
function useLeelaReady(): boolean | null {
  const [ready, setReady] = useState<boolean | null>(null);
  useEffect(() => {
    let alive = true;
    void Promise.all([commands.enginesList(), commands.networksList()])
      .then(([engines, networks]) => alive && setReady(engines.some((e) => e.kind === "lc0") && networks.some((n) => n.kind === "leela" && n.installed)))
      .catch(() => alive && setReady(false));
    return () => {
      alive = false;
    };
  }, []);
  return ready;
}

function EngineBadge() {
  const ready = useLeelaReady();
  if (ready === null) return null;
  return ready ? (
    <Badge className="home-status" variant="light" color="teal" size="lg" leftSection={<span className="home-dot" />}>
      Leela ready
    </Badge>
  ) : (
    <Badge
      className="home-status"
      variant="light"
      color="orange"
      size="lg"
      component="button"
      style={{ cursor: "pointer" }}
      onClick={() => useApp.getState().setSection("engines")}
    >
      Set up Leela
    </Badge>
  );
}

/** The puzzle's position once the opponent's first move is on the board. */
function useSolverFen(puzzle: Puzzle | null): string | null {
  const [fen, setFen] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    if (!puzzle) {
      setFen(null);
      return;
    }
    void applyMove(puzzle.fen, puzzle.moves[0], { sound: false })
      .then((r) => alive && setFen(r.position.fen))
      .catch(() => alive && setFen(puzzle.fen));
    return () => {
      alive = false;
    };
  }, [puzzle]);
  return fen;
}

function DailyCard({ overview, daily, loading }: { overview: HomeOverview | null; daily: DailySet | null; loading: boolean }) {
  const current = daily?.puzzles.find((p) => !daily.attempted.includes(p.id)) ?? daily?.puzzles[daily.puzzles.length - 1] ?? null;
  const fen = useSolverFen(current);
  const left = daily ? daily.puzzles.length - daily.attempted.length : 0;
  const index = daily && current ? daily.puzzles.indexOf(current) : 0;
  const motif =
    daily && current && daily.themes.length ? (current.themes.find((t) => daily.themes.includes(t)) ?? daily.themes[index % daily.themes.length]) : null;
  const solver = fen?.split(" ")[1] === "b" ? "Black" : "White";
  const noDatabase = overview !== null && overview.puzzleCount === 0;

  return (
    <Card withBorder radius="lg" padding="xl" className="home-card home-daily">
      <div className="home-daily-body">
        <div className="home-daily-board">
          {fen ? (
            <MiniBoard fen={fen} size={230} flipped={solver === "Black"} />
          ) : (
            <Skeleton width={230} height={230} radius="sm" animate={loading} aria-label={noDatabase ? "No puzzle yet" : "Loading the puzzle"} />
          )}
        </div>
        <Stack gap={10} style={{ flex: 1, minWidth: 0 }}>
          <Group justify="space-between" align="center" wrap="nowrap">
            <Text size="sm" c="teal.4" fw={500}>
              Daily puzzle set
            </Text>
            {daily &&
              (left > 0 ? (
                <Badge color="red" variant="filled" radius="xl" size="lg" className="home-num home-badge">
                  {left} left
                </Badge>
              ) : (
                <Badge color="teal" variant="light" radius="xl" size="lg" className="home-num home-badge">
                  done
                </Badge>
              ))}
          </Group>
          {noDatabase ? (
            <>
              <Title order={3}>Puzzles from real games</Title>
              <Text c="dimmed">
                Download the puzzle database once, and every day five puzzles near your rating are picked for you here.
              </Text>
            </>
          ) : daily ? (
            <>
              <Title order={3}>{daily.themes.map(themeLabel).join(" & ")}</Title>
              <Text c="dimmed">
                {left > 0
                  ? `${solver} to move. ${plural(daily.puzzles.length, "puzzle")} near your rating, picked for today around two motifs.`
                  : `Today's set is done: ${daily.solved.length} of ${daily.puzzles.length} solved. A new set comes tomorrow.`}
              </Text>
              {current && (
                <Group gap="lg" className="home-num" c="dimmed">
                  <Text span inherit size="sm">
                    Rating {current.rating.toLocaleString()}
                  </Text>
                  {motif && (
                    <Text span inherit size="sm">
                      Motif: {themeLabel(motif)}
                    </Text>
                  )}
                </Group>
              )}
            </>
          ) : (
            <>
              <Skeleton height={26} width="70%" animate={loading} />
              <Skeleton height={14} width="90%" animate={loading} />
              <Skeleton height={14} width="60%" animate={loading} />
            </>
          )}
        </Stack>
      </div>
      <div className="home-daily-actions">
        {overview === null ? (
          <>
            <Skeleton height={42} width={200} radius="sm" />
            <Skeleton height={42} width={130} radius="sm" />
          </>
        ) : noDatabase ? (
          <Button size="md" leftSection={<IconPuzzle size={18} />} onClick={() => openPuzzles("puzzles")}>
            Get the puzzles
          </Button>
        ) : (
          <>
            <Button size="md" leftSection={<IconPuzzle size={18} />} disabled={!daily} onClick={() => openPuzzles(left > 0 ? "daily" : "puzzles")}>
              {left > 0 || !daily ? "Solve daily puzzles" : "Keep training"}
            </Button>
            <Button size="md" variant="default" onClick={() => openPuzzles("puzzles")}>
              Custom drill
            </Button>
          </>
        )}
      </div>
    </Card>
  );
}

function Tile({ label, value, sub, subColor }: { label: string; value: ReactNode; sub: ReactNode; subColor?: string }) {
  return (
    <Card withBorder radius="lg" padding="lg" className="home-card">
      <Text size="sm" c="dimmed">
        {label}
      </Text>
      <Text className="home-big" mt={4}>
        {value}
      </Text>
      <Text size="sm" className="home-num" c={subColor ?? "dimmed"} mt={4}>
        {sub}
      </Text>
    </Card>
  );
}

function RatingTile({ o }: { o: HomeOverview | null }) {
  if (!o) return <Skeleton height={124} radius="lg" />;
  if (o.puzzleAttempts === 0) return <Tile label="Tactical rating" value="—" sub="Not rated yet" />;
  const change = Math.round(o.puzzleWeek.change ?? 0);
  return (
    <Tile
      label="Tactical rating"
      value={Math.round(o.puzzleRating ?? 1500).toLocaleString()}
      sub={change === 0 ? "no change this week" : `${change > 0 ? "+" : "−"}${Math.abs(change)} this week`}
      subColor={change > 0 ? "teal.4" : change < 0 ? "red.4" : undefined}
    />
  );
}

function StreakTile({ o }: { o: HomeOverview | null }) {
  if (!o) return <Skeleton height={124} radius="lg" />;
  const { days, trainedToday } = o.streak;
  const accuracy = o.puzzleWeek.attempts30d > 0 ? (o.puzzleWeek.solved30d / o.puzzleWeek.attempts30d) * 100 : null;
  const sub =
    days > 0 && !trainedToday ? "train today to keep it" : accuracy !== null ? `${accuracy.toFixed(1)}% accuracy` : days === 0 ? "train today to start" : "";
  return <Tile label="Training streak" value={plural(days, "day")} sub={sub} />;
}

function openDue(d: DueOpening) {
  if (d.source.kind === "course") openStudy({ kind: "test", courseId: d.source.courseId });
  else openOpenings("train");
}

function DueCard({ o }: { o: HomeOverview | null }) {
  return (
    <Card withBorder radius="lg" padding="lg" className="home-card" style={{ flex: 1 }}>
      <Group justify="space-between" mb="sm">
        <Text fw={600} size="lg">
          Openings due for review
        </Text>
        <Anchor size="sm" component="button" onClick={() => openOpenings("train")}>
          All repertoires
        </Anchor>
      </Group>
      {!o ? (
        <Stack gap="xs">
          <Skeleton height={58} radius="md" />
          <Skeleton height={58} radius="md" />
        </Stack>
      ) : o.openingsDue.length > 0 ? (
        <Stack gap="xs">
          {o.openingsDue.slice(0, 3).map((d) => (
            <UnstyledButton key={`${d.source.kind}-${d.name}-${d.side}`} className="home-row" onClick={() => openDue(d)}>
              <Group justify="space-between" wrap="nowrap" gap="sm">
                <div style={{ minWidth: 0 }}>
                  <Text fw={600} truncate>
                    {d.name}
                  </Text>
                  {d.moves && (
                    <Text size="sm" className="home-num" c="dimmed" truncate>
                      {d.moves}
                    </Text>
                  )}
                </div>
                <Text size="sm" className="home-num" c="red.4" style={{ whiteSpace: "nowrap" }}>
                  {d.due} due
                </Text>
              </Group>
            </UnstyledButton>
          ))}
        </Stack>
      ) : o.courses > 0 || o.repertoireMoves > 0 ? (
        <Text size="sm" c="dimmed">
          Nothing to review right now. Positions come back here when they are due.
        </Text>
      ) : (
        <Stack gap="xs" align="flex-start">
          <Text size="sm" c="dimmed">
            Build an opening course in Study, or your own repertoire in Openings, and the lines to review show up here.
          </Text>
          <Button size="xs" variant="light" onClick={() => openStudy({ kind: "openings" })}>
            Choose an opening
          </Button>
        </Stack>
      )}
    </Card>
  );
}

function Track({ icon, count, title, text, action, onClick }: { icon: ReactNode; count: ReactNode; title: string; text: string; action: string; onClick: () => void }) {
  return (
    <Card withBorder radius="lg" padding="lg" className="home-card home-track">
      <Group justify="space-between" mb="sm">
        <span className="home-track-icon">{icon}</span>
        <Text size="sm" className="home-num" c="dimmed">
          {count}
        </Text>
      </Group>
      <Text fw={600} size="lg" mb={6}>
        {title}
      </Text>
      <Text size="sm" c="dimmed" style={{ flex: 1 }}>
        {text}
      </Text>
      <Anchor component="button" size="sm" mt="md" onClick={onClick} className="home-track-link">
        {action} <IconArrowRight size={14} />
      </Anchor>
    </Card>
  );
}

export function Welcome() {
  const [overview, setOverview] = useState<HomeOverview | null>(null);
  const [daily, setDaily] = useState<DailySet | null>(null);
  const [loadingDaily, setLoadingDaily] = useState(true);

  useEffect(() => {
    let alive = true;
    void commands.homeOverview().then((r) => {
      if (!alive) return;
      if (r.status === "ok") setOverview(r.data);
      else notifyError("Couldn't load your training overview", r.error);
    });
    void commands.puzzlesDaily().then((r) => {
      if (!alive) return;
      setLoadingDaily(false);
      if (r.status === "ok") setDaily(r.data);
    });
    return () => {
      alive = false;
    };
  }, []);

  const o = overview;
  return (
    <div className="screen home" aria-label="Welcome">
      <header className="home-header">
        <div className="home-logo">
          <img src="/grandie-logo.jpg" alt="" />
        </div>
        <div style={{ minWidth: 0 }}>
          <Group gap="md" align="center">
            <Title order={1} className="home-title">
              Grandie Chess
            </Title>
            <EngineBadge />
            <PremiumBadge />
          </Group>
          <Text c="dimmed" size="lg" mt={4}>
            Play, review, and train tactical patterns with Leela.
          </Text>
        </div>
        <Group gap="sm" className="home-actions">
          <Button size="md" variant="default" leftSection={<IconPlayerPlay size={18} />} onClick={openNewGame}>
            New game
          </Button>
          <Button size="md" variant="default" leftSection={<IconMicroscope size={18} />} onClick={() => openAnalysis()}>
            Analysis board
          </Button>
        </Group>
      </header>

      <div className="home-top">
        <DailyCard overview={o} daily={daily} loading={loadingDaily} />
        <div className="home-side">
          <div className="home-tiles">
            <RatingTile o={o} />
            <StreakTile o={o} />
          </div>
          <DueCard o={o} />
        </div>
      </div>

      <Title order={3} mb="md" className="home-section-title">
        Training &amp; study tracks
      </Title>
      <div className="home-tracks">
        <Track
          icon={<IconBook size={24} stroke={1.6} />}
          count={!o ? "" : o.repertoireMoves === 0 ? "not started" : o.repertoireDue > 0 ? `${o.repertoireDue} due` : o.repertoireNew > 0 ? `${o.repertoireNew} new` : "up to date"}
          title="Opening repertoire"
          text="Drill your White and Black lines with spaced repetition and move-tree hints."
          action={o && o.repertoireMoves === 0 ? "Build a repertoire" : "Start review"}
          onClick={() => openOpenings(o && o.repertoireMoves === 0 ? "build" : "train")}
        />
        <Track
          icon={<IconBrain size={24} stroke={1.6} />}
          count={o ? (o.patternsDue > 0 ? `${o.patternsDue} to review` : "up to date") : ""}
          title="Pattern training"
          text="Tactics, named mates, sacrifices and pawn structures, timed until you see them at a glance."
          action={o && o.patternsDue > 0 ? "Review misses" : "Train patterns"}
          onClick={() => openStudy(o && o.patternsDue > 0 ? { kind: "patternReview" } : { kind: "patterns", family: "tactics" })}
        />
        <Track
          icon={<IconBolt size={24} stroke={1.6} />}
          count={o ? `${o.endgamesSolved}/${o.endgamesTotal} solved` : ""}
          title="Endgame drills"
          text="Convert Lucena, hold Philidor and win the basic endings against perfect defence."
          action="Launch drill"
          onClick={() => openStudy({ kind: "endgames" })}
        />
        <Track
          icon={<IconSchool size={24} stroke={1.6} />}
          count={o ? `${o.courses + o.books} active` : ""}
          title="Studies & PGN books"
          text="Continue your opening courses and positional lessons, or study a book or PGN on the board."
          action="Open studies"
          onClick={() => openStudy({ kind: "home" })}
        />
      </div>
    </div>
  );
}
