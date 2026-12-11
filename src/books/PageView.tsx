// The original page of a PDF book, as printed: to check a diagram or a
// passage against what the book really shows.

import { useEffect, useRef, useState } from "react";
import { ActionIcon, Group, Text } from "@mantine/core";
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import { LoadingBlock } from "../layout/Loading";
import { errorMessage } from "../lib/api";

export function PageView({ bookId, page, onPage }: { bookId: number; page: number; onPage: (page: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  const [pages, setPages] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    setUrl(null);
    setError(null);
    void (async () => {
      try {
        const { pageImage, pageCount } = await import("./pdf");
        const width = Math.max(320, Math.min(900, box.current?.clientWidth ?? 600));
        const [image, count] = await Promise.all([pageImage(bookId, page, width), pageCount(bookId)]);
        if (!live) return;
        setUrl(image);
        setPages(count);
      } catch (e) {
        if (live) setError(errorMessage(e));
      }
    })();
    return () => {
      live = false;
    };
  }, [bookId, page]);

  return (
    <div ref={box}>
      <Group justify="center" gap={8} mb={8}>
        <ActionIcon variant="default" aria-label="Previous page" disabled={page <= 1} onClick={() => onPage(page - 1)}>
          <IconChevronLeft size={16} />
        </ActionIcon>
        <Text size="sm" className="tabular">
          Page {page}
          {pages ? ` of ${pages}` : ""}
        </Text>
        <ActionIcon variant="default" aria-label="Next page" disabled={pages !== null && page >= pages} onClick={() => onPage(page + 1)}>
          <IconChevronRight size={16} />
        </ActionIcon>
      </Group>
      {error ? (
        <Text size="sm" c="red" role="alert">
          The page couldn't be shown: {error}
        </Text>
      ) : url ? (
        <img className="book-page-image" src={url} alt={`Page ${page} of the book`} />
      ) : (
        <LoadingBlock label="Drawing the page…" minHeight={320} />
      )}
    </div>
  );
}
