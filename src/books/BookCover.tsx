import { useEffect, useState } from "react";
import { commands, type Book } from "../lib/api";

const PALETTE: [string, string][] = [
  ["#1f3a5f", "#4a78a8"],
  ["#3b2f4a", "#7a5c99"],
  ["#1e4d46", "#3f8f7f"],
  ["#5a2e2e", "#a8584a"],
  ["#40401f", "#8c8a3f"],
  ["#2b3340", "#5d6b80"],
];

function hash(text: string): number {
  let h = 0;
  for (let i = 0; i < text.length; i++) h = (h * 31 + text.charCodeAt(i)) >>> 0;
  return h;
}

/** Covers already fetched, by book id (they are small and don't change). */
const covers = new Map<number, Promise<string | null>>();

function useCover(book: Pick<Book, "id" | "hasCover">): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!book.hasCover) return setUrl(null);
    let live = true;
    let cover = covers.get(book.id);
    if (!cover) {
      cover = commands.bookCover(book.id).then((r) => (r.status === "ok" ? r.data : null));
      covers.set(book.id, cover);
    }
    void cover.then((u) => live && setUrl(u));
    return () => {
      live = false;
    };
  }, [book.id, book.hasCover]);
  return url;
}

/** A book's cover: its own when it has one, otherwise a plain one made
 *  from its title. */
export function BookCover({ book, width = 132 }: { book: Pick<Book, "id" | "title" | "author" | "hasCover">; width?: number }) {
  const height = Math.round(width * 1.42);
  const coverUrl = useCover(book);
  if (book.hasCover && coverUrl) {
    return <img className="book-cover" src={coverUrl} alt="" width={width} height={height} style={{ objectFit: "cover" }} />;
  }
  const [from, to] = PALETTE[hash(book.title) % PALETTE.length];
  return (
    <div className="book-cover book-cover-plain" style={{ width, height, background: `linear-gradient(155deg, ${from}, ${to})`, fontSize: Math.max(11, width / 10) }} aria-hidden>
      <span className="book-cover-title">{book.title}</span>
      {book.author && <span className="book-cover-author">{book.author}</span>}
    </div>
  );
}
