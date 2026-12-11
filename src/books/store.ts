import { create } from "zustand";

/** Where the Books section is: the library, a book's chapters, or a chapter
 *  in the reader. Kept in a store so it survives switching sections. */
export type BooksView = { kind: "library" } | { kind: "book"; bookId: number } | { kind: "chapter"; bookId: number; chapterId: number };

interface BooksStore {
  view: BooksView;
  openLibrary: () => void;
  openBook: (bookId: number) => void;
  openChapter: (bookId: number, chapterId: number) => void;
}

export const useBooks = create<BooksStore>()((set) => ({
  view: { kind: "library" },
  openLibrary: () => set({ view: { kind: "library" } }),
  openBook: (bookId) => set({ view: { kind: "book", bookId } }),
  openChapter: (bookId, chapterId) => set({ view: { kind: "chapter", bookId, chapterId } }),
}));
