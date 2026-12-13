// The endgame curriculum: classic positions by section, with your stars.

import { useEffect, useState } from "react";
import { Badge, Button, Card, Group, Rating, SimpleGrid, Text, Title } from "@mantine/core";
import { IconArrowLeft } from "@tabler/icons-react";
import { commands, type EndgameSection, type StudyResult } from "../lib/api";
import { MiniBoard } from "../books/MiniBoard";
import { goalText } from "./PracticeBoard";
import { useStudy } from "./store";

export function EndgameList() {
  const go = useStudy((s) => s.go);
  const [sections, setSections] = useState<EndgameSection[]>([]);
  const [results, setResults] = useState<StudyResult[]>([]);

  useEffect(() => {
    void commands.studyEndgames().then(setSections);
    void commands.studyResults("endgame").then((r) => r.status === "ok" && setResults(r.data));
  }, []);

  return (
    <div className="screen" style={{ maxWidth: 1080 }}>
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "home" })} mb="xs">
        Study
      </Button>
      <Title order={2} mb={4}>
        Endgames
      </Title>
      <Text c="dimmed" mb="lg">
        The endgames every player should know. You play against perfect defence from the endgame tablebase: if a move lets the result slip, the coach shows
        you why. Three stars: solved, without hints, within the par number of moves.
      </Text>
      {sections.map((section) => (
        <div key={section.id}>
          <Text fw={600} mb="xs">
            {section.title}
          </Text>
          <SimpleGrid cols={{ base: 1, sm: 2, lg: 3 }} spacing="sm" mb="lg">
            {section.positions.map((p) => {
              const r = results.find((x) => x.item === p.id);
              const side = p.fen.split(" ")[1] === "b" ? "black" : "white";
              return (
                <Card
                  key={p.id}
                  withBorder
                  radius="md"
                  padding="sm"
                  role="button"
                  className="study-row"
                  aria-label={`Endgame: ${p.title}`}
                  onClick={() =>
                    go({
                      kind: "practice",
                      target: { kind: "endgame", item: p.id, title: p.title, fen: p.fen, goal: p.goal, side, intro: p.intro, hints: p.hints, par: p.par },
                      back: { kind: "endgames" },
                    })
                  }
                >
                  <Group wrap="nowrap" align="flex-start" gap="sm">
                    <div style={{ flex: "none" }}>
                      <MiniBoard fen={p.fen} size={96} flipped={side === "black"} />
                    </div>
                    <div>
                      <Text size="sm" fw={600}>
                        {p.title}
                      </Text>
                      <Text size="xs" c="dimmed" mb={4}>
                        {side === "white" ? "White" : "Black"} to play · {goalText(p.goal)}
                      </Text>
                      {r?.success ? (
                        <Rating value={r.stars ?? 1} count={3} readOnly size="xs" aria-label={`${r.stars ?? 1} stars`} />
                      ) : r ? (
                        <Badge size="xs" variant="light" color="orange">
                          Not solved yet
                        </Badge>
                      ) : null}
                    </div>
                  </Group>
                </Card>
              );
            })}
          </SimpleGrid>
        </div>
      ))}
    </div>
  );
}
