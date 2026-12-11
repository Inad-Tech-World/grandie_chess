import { useCallback, useEffect, useState } from "react";
import { Badge, Button, Group, Skeleton, Stack, Text, Title } from "@mantine/core";
import { IconBookUpload, IconBooks } from "@tabler/icons-react";
import { commands, notifyError, type Book } from "../lib/api";
import { BookCover } from "./BookCover";
import { pickAndAddBooks } from "./importJob";
import { useBooks } from "./store";

const FORMAT_LABEL: Record<Book["format"], string> = { pdf: "PDF", epub: "EPUB", pgn: "PGN" };

function progressLine(book: Book): string {
  if (book.chapters === 0) return "Getting ready…";
  if (book.chaptersDone === 0) return `${book.chapters} chapter${book.chapters === 1 ? "" : "s"}`;
  if (book.chaptersDone >= book.chapters) return "Finished";
  return `${book.chaptersDone} of ${book.chapters} chapters read`;
}

/** The library: every book that was added, most recently opened first. */
export function Library({ refreshToken }: { refreshToken: number }) {
  const openBook = useBooks((s) => s.openBook);
  const [books, setBooks] = useState<Book[] | null>(null);

  const refresh = useCallback(async () => {
    const r = await commands.booksList();
    if (r.status === "ok") setBooks(r.data);
    else {
      notifyError("Couldn't load your books", r.error);
      setBooks([]);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh, refreshToken]);

  async function add() {
    const added = await pickAndAddBooks();
    await refresh();
    if (added.length === 1) openBook(added[0].id);
  }

  return (
    <div className="screen">
      <Group justify="space-between" align="flex-end" mb="lg">
        <div>
          <Title order={2}>Books</Title>
          <Text size="sm" c="dimmed">
            Add a chess book and study it on the board: the coach reads it to you while the moves are played.
          </Text>
        </div>
        <Button leftSection={<IconBookUpload size={16} />} onClick={() => void add()}>
          Add a book
        </Button>
      </Group>

      {books === null ? (
        <div className="book-grid loading-in" role="status" aria-label="Loading your books" aria-busy="true">
          {Array.from({ length: 4 }, (_, i) => (
            <Stack key={i} gap={8}>
              <Skeleton width={132} height={187} radius="sm" />
              <Skeleton width={110} height={12} />
            </Stack>
          ))}
        </div>
      ) : books.length === 0 ? (
        <Stack align="center" gap="sm" py={60}>
          <IconBooks size={44} stroke={1.3} color="var(--text-dim)" />
          <Text fw={600}>Your library is empty</Text>
          <Text size="sm" c="dimmed" ta="center" maw={460}>
            Add a book as a PDF, an EPUB or a PGN file (a Lichess study export works too), or drop the file on this window. Books stay on this
            computer.
          </Text>
          <Button variant="light" leftSection={<IconBookUpload size={16} />} onClick={() => void add()}>
            Add your first book
          </Button>
        </Stack>
      ) : (
        <div className="book-grid">
          {books.map((book) => (
            <button key={book.id} className="book-card" onClick={() => openBook(book.id)} aria-label={`Open ${book.title}`}>
              <BookCover book={book} />
              <Text size="sm" fw={600} lineClamp={2} mt={8}>
                {book.title}
              </Text>
              {book.author && (
                <Text size="xs" c="dimmed" lineClamp={1}>
                  {book.author}
                </Text>
              )}
              <Group gap={6} mt={4} wrap="nowrap">
                <Badge size="xs" variant="light" color="gray">
                  {FORMAT_LABEL[book.format]}
                </Badge>
                <Text size="xs" c="dimmed" lineClamp={1}>
                  {progressLine(book)}
                </Text>
              </Group>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
