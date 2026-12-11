import { useCallback, useEffect, useState } from "react";
import { ActionIcon, Badge, Button, Group, Menu, Modal, Stack, Text, TextInput, Title, Tooltip } from "@mantine/core";
import { modals } from "@mantine/modals";
import { IconArrowLeft, IconCheck, IconDots, IconPencil, IconPlayerPlay, IconTrash } from "@tabler/icons-react";
import { SkeletonRows } from "../layout/Loading";
import { commands, errorMessage, notifyError, tryCommand, type BookDetail, type ChapterInfo } from "../lib/api";
import { BookCover } from "./BookCover";
import { useBooks } from "./store";

function chapterNote(c: ChapterInfo): string {
  if (c.state === "failed") return c.error ?? "This chapter couldn't be read";
  if (c.state === "waiting") return "Not prepared yet";
  const s = c.stats;
  if (!s) return "";
  const parts: string[] = [];
  if (s.moves > 0) parts.push(s.placed === s.moves ? `${s.moves} moves on the board` : `${s.placed} of ${s.moves} moves on the board`);
  if (s.diagrams > 0) parts.push(`${s.diagrams} diagram${s.diagrams === 1 ? "" : "s"}`);
  if (parts.length === 0) parts.push("Text only");
  return parts.join(" · ");
}

function chapterProgress(c: ChapterInfo): string | null {
  if (c.done) return null;
  const blocks = c.stats?.blocks ?? 0;
  if (!blocks || c.position.block === 0) return null;
  return `${Math.min(99, Math.round((c.position.block / blocks) * 100))}% read`;
}

/** A book: its chapters, how far each has been read, and what to continue. */
export function BookPage({ bookId }: { bookId: number }) {
  const { openLibrary, openChapter } = useBooks();
  const [detail, setDetail] = useState<BookDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [renaming, setRenaming] = useState(false);
  const [title, setTitle] = useState("");
  const [author, setAuthor] = useState("");

  const load = useCallback(async () => {
    const r = await commands.bookGet(bookId);
    if (r.status === "ok") {
      setDetail(r.data);
      setError(null);
    } else setError(errorMessage(r.error));
  }, [bookId]);

  useEffect(() => {
    setDetail(null);
    void load();
  }, [load]);

  if (error) {
    return (
      <div className="screen">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={openLibrary}>
          Library
        </Button>
        <Text c="red" mt="md" role="alert">
          {error}
        </Text>
      </div>
    );
  }

  const book = detail?.book;
  const chapters = detail?.chapters ?? [];
  const resume = chapters.find((c) => c.id === book?.lastChapter && !c.done) ?? chapters.find((c) => !c.done && c.state === "ready") ?? chapters[0];

  function remove() {
    if (!book) return;
    modals.openConfirmModal({
      title: `Remove ${book.title}?`,
      children: <Text size="sm">The book, its chapters and your place in it are removed from this computer. The file you added it from isn't touched.</Text>,
      labels: { confirm: "Remove the book", cancel: "Keep it" },
      confirmProps: { color: "red" },
      onConfirm: async () => {
        const ok = await tryCommand(commands.bookRemove(book.id), "The book wasn't removed");
        if (ok !== undefined) openLibrary();
      },
    });
  }

  async function saveName() {
    if (!book) return;
    const r = await commands.bookRename(book.id, title, author.trim() || null);
    if (r.status === "error") return notifyError("The book wasn't renamed", r.error);
    setRenaming(false);
    void load();
  }

  return (
    <div className="screen">
      <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={openLibrary} mb="md">
        Library
      </Button>
      {!book ? (
        <SkeletonRows rows={8} label="Loading the book" />
      ) : (
        <>
          <Group align="flex-start" gap="lg" wrap="nowrap" mb="lg">
            <BookCover book={book} width={120} />
            <Stack gap={6} style={{ flex: 1, minWidth: 0 }}>
              <Group justify="space-between" wrap="nowrap" align="flex-start">
                <div style={{ minWidth: 0 }}>
                  <Title order={2} lineClamp={2}>
                    {book.title}
                  </Title>
                  {book.author && <Text c="dimmed">{book.author}</Text>}
                </div>
                <Menu position="bottom-end">
                  <Menu.Target>
                    <ActionIcon variant="default" aria-label="Book options">
                      <IconDots size={16} />
                    </ActionIcon>
                  </Menu.Target>
                  <Menu.Dropdown>
                    <Menu.Item
                      leftSection={<IconPencil size={14} />}
                      onClick={() => {
                        setTitle(book.title);
                        setAuthor(book.author ?? "");
                        setRenaming(true);
                      }}
                    >
                      Rename…
                    </Menu.Item>
                    <Menu.Item color="red" leftSection={<IconTrash size={14} />} onClick={remove}>
                      Remove from the library…
                    </Menu.Item>
                  </Menu.Dropdown>
                </Menu>
              </Group>
              <Text size="sm" c="dimmed">
                {chapters.length} chapter{chapters.length === 1 ? "" : "s"}
                {book.chaptersDone > 0 ? ` · ${book.chaptersDone} read` : ""}
                {book.pages ? ` · ${book.pages} pages` : ""}
              </Text>
              {resume && (
                <Group mt={4}>
                  <Button leftSection={<IconPlayerPlay size={16} />} onClick={() => openChapter(book.id, resume.id)}>
                    {book.lastChapter === resume.id || book.chaptersDone > 0 ? "Continue reading" : "Start reading"}
                  </Button>
                  <Text size="sm" c="dimmed" lineClamp={1} style={{ flex: 1 }}>
                    {resume.title}
                  </Text>
                </Group>
              )}
            </Stack>
          </Group>

          {chapters.length === 0 ? (
            <Text c="dimmed" size="sm">
              This book's chapters aren't available yet.
            </Text>
          ) : (
            <div className="chapter-list" role="list" aria-label="Chapters">
              {chapters.map((c) => (
                <button key={c.id} role="listitem" className="chapter-row" style={{ paddingLeft: 14 + c.level * 18 }} onClick={() => openChapter(book.id, c.id)}>
                  <span className="chapter-number">{c.idx + 1}</span>
                  <span className="chapter-title">
                    <Text size="sm" fw={500} lineClamp={1}>
                      {c.title}
                    </Text>
                    <Text size="xs" c={c.state === "failed" ? "red" : "dimmed"} lineClamp={1}>
                      {chapterNote(c)}
                    </Text>
                  </span>
                  {c.done ? (
                    <Tooltip label="Read">
                      <IconCheck size={16} color="var(--mantine-color-teal-5)" aria-label="Read" />
                    </Tooltip>
                  ) : (
                    chapterProgress(c) && (
                      <Badge size="sm" variant="light">
                        {chapterProgress(c)}
                      </Badge>
                    )
                  )}
                </button>
              ))}
            </div>
          )}
        </>
      )}

      <Modal opened={renaming} onClose={() => setRenaming(false)} title="Rename the book" centered>
        <Stack gap="sm">
          <TextInput label="Title" value={title} onChange={(e) => setTitle(e.currentTarget.value)} data-autofocus />
          <TextInput label="Author" value={author} onChange={(e) => setAuthor(e.currentTarget.value)} />
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setRenaming(false)}>
              Cancel
            </Button>
            <Button onClick={() => void saveName()} disabled={!title.trim()}>
              Save
            </Button>
          </Group>
        </Stack>
      </Modal>
    </div>
  );
}
