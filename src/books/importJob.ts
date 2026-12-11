// Adding book files to the library, from the file picker or a drop on the
// window.

import { open } from "@tauri-apps/plugin-dialog";
import { notifications } from "@mantine/notifications";
import { commands, notifyError, unwrap, type Book } from "../lib/api";
import { withBusy } from "../stores/busy";

export const BOOK_EXTENSIONS = ["pdf", "epub", "pgn"];

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function isBookFile(path: string): boolean {
  const ext = path.split(".").pop()?.toLowerCase() ?? "";
  return BOOK_EXTENSIONS.includes(ext);
}

/** Read a newly added PDF's title, chapter list and cover, and store them.
 *  (pdf.js is loaded only when a PDF is first handled.) */
export async function preparePdf(book: Book): Promise<Book> {
  const { describePdf } = await import("./pdf");
  const outline = await describePdf(book.id);
  const detail = await unwrap(commands.bookSetOutline(book.id, outline));
  return detail.book;
}

/** Add files to the library. Returns the books that are now in it (new ones
 *  and ones that were already there). */
export async function addBookFiles(paths: string[]): Promise<Book[]> {
  const books: Book[] = [];
  for (const path of paths) {
    const name = fileName(path);
    try {
      const added = await withBusy(`Adding ${name}…`, async () => {
        const result = await unwrap(commands.bookAdd(path));
        // A PDF's title, chapters and cover are read here, in the window.
        if (result.book.format === "pdf" && result.book.chapters === 0) {
          result.book = await preparePdf(result.book);
        }
        return result;
      });
      books.push(added.book);
      notifications.show({
        color: added.duplicate ? "blue" : "green",
        message: added.duplicate ? `${added.book.title} is already in your library` : `Added ${added.book.title}`,
      });
    } catch (e) {
      notifyError(`${name} wasn't added`, e);
    }
  }
  return books;
}

/** Ask for book files and add them. */
export async function pickAndAddBooks(): Promise<Book[]> {
  const picked = await open({ multiple: true, filters: [{ name: "Chess books", extensions: BOOK_EXTENSIONS }] });
  const paths = Array.isArray(picked) ? picked : picked ? [picked] : [];
  return paths.length ? addBookFiles(paths) : [];
}
