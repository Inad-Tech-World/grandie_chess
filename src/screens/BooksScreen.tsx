// Books: a library of chess books the user has added, and a reader that
// shows a chapter's text beside a board and reads it aloud.

import { useEffect, useState } from "react";
import { BookPage } from "../books/BookPage";
import { addBookFiles, isBookFile } from "../books/importJob";
import { Library } from "../books/Library";
import { Reader } from "../books/Reader";
import { useBooks } from "../books/store";

export function BooksScreen() {
  const view = useBooks((s) => s.view);
  const openBook = useBooks((s) => s.openBook);
  /** Bumped when books were added by a drop, so the library reloads. */
  const [added, setAdded] = useState(0);

  // Book files dropped on the window are added to the library.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    void (async () => {
      try {
        const { getCurrentWebview } = await import("@tauri-apps/api/webview");
        const stop = await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type !== "drop") return;
          const paths = event.payload.paths.filter(isBookFile);
          if (!paths.length) return;
          void addBookFiles(paths).then((books) => {
            setAdded((n) => n + 1);
            if (books.length === 1 && useBooks.getState().view.kind === "library") openBook(books[0].id);
          });
        });
        if (gone) stop();
        else unlisten = stop;
      } catch {
        // Not running in the app window (browser preview): no file drops.
      }
    })();
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [openBook]);

  switch (view.kind) {
    case "chapter":
      return <Reader key={view.chapterId} bookId={view.bookId} chapterId={view.chapterId} />;
    case "book":
      return <BookPage key={view.bookId} bookId={view.bookId} />;
    default:
      return <Library refreshToken={added} />;
  }
}
