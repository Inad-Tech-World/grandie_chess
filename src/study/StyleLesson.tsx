// A play-style lesson: the coach shows an idea on the board, in Grandie's
// own words, then sends you to carry out the plan yourself.

import { useCallback, useEffect, useRef, useState } from "react";
import { Alert, Button, Group, Text, Title } from "@mantine/core";
import { IconArrowLeft, IconPlayerPlay, IconRefresh, IconTarget } from "@tabler/icons-react";
import { Board, useBoardSize } from "../board/Board";
import { commands, notifyError, unwrap, type CoachScript } from "../lib/api";
import { useSettings } from "../stores/settings";
import { useCoach } from "../stores/coach";
import { useCoachBoard } from "../coach/useCoachBoard";
import { lessonItem } from "./StyleHome";
import { useStudy } from "./store";

const OWNER = "study-style";

export function StyleLesson({ styleId, unitId, lessonId, title }: { styleId: string; unitId: string; lessonId: string; title: string }) {
  const go = useStudy((s) => s.go);
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(40, 0);
  const coachBoard = useCoachBoard(OWNER);
  const [script, setScript] = useState<CoachScript | null>(null);
  const caption = useCoach((s) => (s.owner === OWNER ? (s.caption ?? s.loadingLabel) : null));
  const status = useCoach((s) => (s.owner === OWNER ? s.status : "idle"));
  const recorded = useRef(false);
  useEffect(() => () => useCoach.getState().release(OWNER), []);

  const play = useCallback((s: CoachScript) => useCoach.getState().play(s, OWNER), []);

  useEffect(() => {
    void unwrap(commands.studyStyleLesson(styleId, unitId, lessonId))
      .then((s) => {
        setScript(s);
        play(s);
      })
      .catch((e) => notifyError("The lesson couldn't start", e));
  }, [styleId, unitId, lessonId, play]);

  // Watched to the end: the lesson counts as done.
  useEffect(() => {
    if (status !== "done" || recorded.current) return;
    recorded.current = true;
    void commands.studyRecord({ kind: "positional-lesson", item: lessonItem(styleId, unitId, lessonId), success: true, stars: null, moves: null, hints: null, at: 0 });
  }, [status, styleId, unitId, lessonId]);

  const fen = coachBoard.fen ?? script?.startFen ?? "8/8/8/8/8/8/8/8 w - - 0 1";
  const orientation = (script?.startFen.split(" ")[1] ?? "w") === "w" ? "white" : "black";
  const playing = status === "playing" || status === "paused" || status === "loading";

  return (
    <div className="workspace">
      <div className="board-column" ref={ref}>
        <Board
          fen={fen}
          loading={script ? null : "Setting up the lesson…"}
          orientation={orientation}
          turn={orientation}
          dests={{}}
          lastMove={coachBoard.active ? coachBoard.lastMove : null}
          arrows={coachBoard.arrows}
          circles={coachBoard.circles}
          coaching={coachBoard.active}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={async () => false}
        />
      </div>
      <div className="side-panel">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => go({ kind: "styleUnit", styleId, unitId })} style={{ alignSelf: "flex-start" }}>
          Back to the unit
        </Button>
        <Title order={4}>{title}</Title>
        {caption && (
          <Text size="sm" className="coach-caption" aria-live="polite">
            {caption}
          </Text>
        )}
        {status === "done" && (
          <Alert variant="light" color="teal">
            Now carry out the plan yourself: each unit has positions to practise against the engine.
          </Alert>
        )}
        <Group gap="xs">
          {playing ? (
            <Button size="xs" variant="default" onClick={() => useCoach.getState().stop()}>
              Stop
            </Button>
          ) : (
            <Button size="xs" variant="default" leftSection={script ? <IconRefresh size={14} /> : <IconPlayerPlay size={14} />} disabled={!script} onClick={() => script && play(script)}>
              Watch again
            </Button>
          )}
          <Button size="xs" leftSection={<IconTarget size={14} />} onClick={() => go({ kind: "styleUnit", styleId, unitId })}>
            Practise the plan
          </Button>
        </Group>
      </div>
    </div>
  );
}
