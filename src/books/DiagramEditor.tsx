// Putting a diagram's position right: a board to set up, beside the book's
// own picture of the diagram when there is one. Used to correct a diagram
// the app misread, and to check one an AI model read.

import { useEffect, useState } from "react";
import { Alert, Button, Group, Modal, Stack, Text } from "@mantine/core";
import { BoardEditor } from "../board/BoardEditor";
import type { Side } from "../lib/api";
import { BookImage } from "./BookText";

export interface DiagramDraft {
  /** Which of the chapter's diagrams (in order). */
  figure: number;
  /** The board to start from (the board part of a FEN). */
  board: string;
  /** The book's picture of the diagram, if it has one. */
  image: string | null;
  /** What to tell the user about this draft. */
  note: string | null;
}

const EMPTY_BOARD = "8/8/8/8/8/8/8/8";

function problem(board: string): string | null {
  const count = (piece: string) => board.split(piece).length - 1;
  if (count("K") !== 1 || count("k") !== 1) return "Each side needs exactly one king.";
  const rows = board.split("/");
  if (/[Pp]/.test(rows[0] ?? "") || /[Pp]/.test(rows[7] ?? "")) return "A pawn can't stand on the first or last rank.";
  return null;
}

export function DiagramEditor({ bookId, draft, saving, onSave, onClose }: { bookId: number; draft: DiagramDraft | null; saving: boolean; onSave: (board: string) => void; onClose: () => void }) {
  const [board, setBoard] = useState(EMPTY_BOARD);
  const [turn, setTurn] = useState<Side>("white");
  useEffect(() => {
    if (draft) setBoard(draft.board || EMPTY_BOARD);
  }, [draft]);
  const wrong = problem(board);

  return (
    <Modal opened={draft !== null} onClose={onClose} title="Set the diagram's position" size="auto" centered>
      {draft && (
        <Stack gap="sm">
          {draft.note && (
            <Alert color="yellow" variant="light" py={8}>
              {draft.note}
            </Alert>
          )}
          <Group align="flex-start" gap="lg" wrap="nowrap">
            {draft.image && (
              <Stack gap={4} align="center">
                <BookImage bookId={bookId} name={draft.image} alt="The diagram as the book prints it" />
                <Text size="xs" c="dimmed">
                  As printed in the book
                </Text>
              </Stack>
            )}
            <BoardEditor key={`${draft.figure}:${draft.board}`} initialBoard={draft.board || EMPTY_BOARD} size={340} turn={turn} onTurnChange={setTurn} onChange={setBoard} />
          </Group>
          <Group justify="space-between">
            <Text size="sm" c={wrong ? "red" : "dimmed"} role={wrong ? "alert" : undefined}>
              {wrong ?? "The moves after the diagram are placed from this position."}
            </Text>
            <Group gap="xs">
              <Button variant="default" onClick={onClose}>
                Cancel
              </Button>
              <Button onClick={() => onSave(board)} disabled={wrong !== null} loading={saving}>
                Use this position
              </Button>
            </Group>
          </Group>
        </Stack>
      )}
    </Modal>
  );
}
