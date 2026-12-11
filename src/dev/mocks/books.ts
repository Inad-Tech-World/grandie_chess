// A small library for the browser preview and e2e tests: adding a "file"
// adds a sample book whose chapters are built with the mock's chess rules,
// and reading aloud produces scripts with the same shape as the real ones.

import type { Block, Book, BookGame, ChapterContent, ChapterInfo, CoachScript, CoachStep, NodeRef, ReadCue, ReadPosition, Span, TreeNode } from "../../bindings";
import type { MockHelpers, Register } from "./index";

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

interface MockChapter {
  info: ChapterInfo;
  content: ChapterContent;
}

interface MockBook {
  book: Book;
  chapters: MockChapter[];
}

function fail(message: string): never {
  throw { kind: "notFound", message };
}

export function install(register: Register, helpers: MockHelpers) {
  const library: MockBook[] = [];
  let nextId = 1;
  let nextChapterId = 100;

  /** A game tree from UCI moves; `side` hangs a line off the move before
   *  `side.after` (an index into the main line). */
  function game(main: string[], side?: { after: number; moves: string[] }): { game: BookGame; mainIds: number[]; sideIds: number[] } {
    const nodes: TreeNode[] = [{ id: 0, parent: null, children: [], ply: 0, fen: START, uci: null, san: null, comment: null, nags: [], clockMs: null, eval: null }];
    const add = (parent: number, uci: string): number => {
      const applied = helpers.apply(nodes[parent].fen, uci);
      const id = nodes.length;
      nodes.push({ id, parent, children: [], ply: nodes[parent].ply + 1, fen: applied.position.fen, uci, san: applied.san, comment: null, nags: [], clockMs: null, eval: null });
      nodes[parent].children.push(id);
      return id;
    };
    const mainIds: number[] = [];
    let at = 0;
    for (const uci of main) mainIds.push((at = add(at, uci)));
    const sideIds: number[] = [];
    if (side) {
      at = side.after === 0 ? 0 : mainIds[side.after - 1];
      for (const uci of side.moves) sideIds.push((at = add(at, uci)));
    }
    return { game: { title: null, tree: { headers: [], nodes } }, mainIds, sideIds };
  }

  const text = (t: string): Span => ({ type: "text", text: t });

  function chapterOne(): ChapterContent {
    const { game: g, mainIds, sideIds } = game(["e2e4", "e7e5", "g1f3", "b8c6", "f1c4", "f8c5"], { after: 5, moves: ["g8f6", "f3g5"] });
    const mv = (id: number, label: string, main = true): Span => ({ type: "move", text: label, node: { game: 0, node: id }, main });
    const blocks: Block[] = [
      { type: "heading", level: 0, text: "The Italian Game", page: null },
      { type: "para", page: null, sentences: [{ spans: [text("One of the oldest openings. ")] }, { spans: [text("White develops quickly and aims at f7.")] }] },
      {
        type: "para",
        page: null,
        sentences: [{ spans: [mv(mainIds[0], "1.e4"), text(" "), mv(mainIds[1], "e5"), text(" "), mv(mainIds[2], "2.Nf3"), text(" "), mv(mainIds[3], "Nc6"), text(" "), mv(mainIds[4], "3.Bc4")] }],
      },
      { type: "para", page: null, sentences: [{ spans: [text("The bishop takes aim at the weakest point in Black's camp.")] }] },
      { type: "para", page: null, sentences: [{ spans: [mv(mainIds[5], "3...Bc5")] }] },
      {
        type: "para",
        page: null,
        sentences: [{ spans: [text("("), mv(sideIds[0], "3...Nf6", false), text(" is the Two Knights; after "), mv(sideIds[1], "4.Ng5", false), text(" Black must know what he is doing.)")] }],
      },
      { type: "diagram", fen: g.tree.nodes[mainIds[5]].fen, node: { game: 0, node: mainIds[5] }, image: null, caption: "After 3...Bc5", page: null },
      { type: "para", page: null, sentences: [{ spans: [text("Both sides have developed their bishops to active squares.")] }] },
    ];
    return { parserVersion: 1, blocks, games: [g], stats: { blocks: blocks.length, sentences: 8, moves: 8, placed: 8, diagrams: 1, diagramsKnown: 1 } };
  }

  function chapterTwo(): ChapterContent {
    const { game: g, mainIds } = game(["e2e4", "c7c5", "g1f3"]);
    const mv = (id: number, label: string): Span => ({ type: "move", text: label, node: { game: 0, node: id }, main: true });
    const blocks: Block[] = [
      { type: "heading", level: 0, text: "The Sicilian Defence", page: null },
      { type: "para", page: null, sentences: [{ spans: [mv(mainIds[0], "1.e4"), text(" "), mv(mainIds[1], "c5"), text(" "), mv(mainIds[2], "2.Nf3")] }] },
      { type: "para", page: null, sentences: [{ spans: [text("Black fights for the centre from the side.")] }] },
    ];
    return { parserVersion: 1, blocks, games: [g], stats: { blocks: blocks.length, sentences: 3, moves: 3, placed: 3, diagrams: 0, diagramsKnown: 0 } };
  }

  function addSample(fileName: string): MockBook {
    const id = nextId++;
    const chapter = (idx: number, title: string, content: ChapterContent): MockChapter => ({
      info: {
        id: nextChapterId++,
        bookId: id,
        idx,
        title,
        level: 0,
        pageFrom: null,
        pageTo: null,
        state: "ready",
        error: null,
        stats: content.stats,
        position: { block: 0, sentence: 0 },
        done: false,
      },
      content,
    });
    const book: MockBook = {
      book: {
        id,
        title: "Opening Ideas",
        author: "A. Coach",
        format: fileName.toLowerCase().endsWith(".pdf") ? "pdf" : fileName.toLowerCase().endsWith(".epub") ? "epub" : "pgn",
        fileName,
        pages: null,
        addedAt: Date.now() / 1000,
        openedAt: null,
        chapters: 2,
        chaptersDone: 0,
        lastChapter: null,
        hasCover: false,
        aiAllowed: false,
      },
      chapters: [],
    };
    book.chapters = [chapter(0, "The Italian Game", chapterOne()), chapter(1, "The Sicilian Defence", chapterTwo())];
    library.push(book);
    return book;
  }

  const summary = (b: MockBook): Book => ({ ...b.book, chapters: b.chapters.length, chaptersDone: b.chapters.filter((c) => c.info.done).length });
  const findBook = (id: number) => library.find((b) => b.book.id === id) ?? fail("That book is no longer in the library.");
  const findChapter = (id: number) => {
    for (const b of library) {
      const c = b.chapters.find((c) => c.info.id === id);
      if (c) return { book: b, chapter: c };
    }
    return fail("That chapter is no longer in the library.");
  };

  /** The same script the real backend makes: a "read" step per sentence,
   *  with a cue for every move (back or jump first when it isn't the next
   *  move on the board). */
  function readScript(chapterId: number, content: ChapterContent, from: ReadPosition, board: NodeRef | null): { script: CoachScript; next: ReadPosition | null; board: NodeRef | null } {
    const nodeOf = (r: NodeRef) => content.games[r.game].tree.nodes[r.node];
    let at: NodeRef | null = board ?? (content.games.length ? { game: 0, node: 0 } : null);
    const startNode = at ? nodeOf(at) : null;
    const steps: CoachStep[] = [];
    content.blocks.forEach((block, b) => {
      if (b < from.block) return;
      const firstSentence = b === from.block ? from.sentence : 0;
      if (block.type === "heading") {
        if (firstSentence === 0) steps.push({ type: "read", id: `b${b}`, text: block.text, block: b, sentence: 0, cues: [] });
      } else if (block.type === "diagram") {
        if (firstSentence > 0) return;
        const cues: ReadCue[] = [];
        if (block.node) {
          const n = nodeOf(block.node);
          cues.push({ offset: 0, kind: "jump", fen: n.fen, lastMove: n.uci, san: null, node: block.node });
          at = block.node;
        }
        steps.push({ type: "read", id: `b${b}`, text: "", block: b, sentence: 0, cues });
      } else {
        block.sentences.forEach((sentence, s) => {
          if (s < firstSentence) return;
          let line = "";
          const cues: ReadCue[] = [];
          for (const span of sentence.spans) {
            if (span.type === "move") {
              const n = nodeOf(span.node);
              const parent: NodeRef = { game: span.node.game, node: n.parent ?? 0 };
              if (!at || at.game !== parent.game || at.node !== parent.node) {
                const p = nodeOf(parent);
                const oneBack = at && at.game === parent.game && nodeOf(at).parent === parent.node;
                cues.push({ offset: line.length, kind: oneBack ? "back" : "jump", fen: p.fen, lastMove: p.uci, san: null, node: parent });
              }
              cues.push({ offset: line.length, kind: "move", fen: n.fen, lastMove: n.uci, san: n.san, node: span.node });
              at = span.node;
            }
            line += span.text;
          }
          steps.push({ type: "read", id: `b${b}s${s}`, text: line, block: b, sentence: s, cues });
        });
      }
    });
    const script: CoachScript = {
      id: `read-${chapterId}-${from.block}-${from.sentence}`,
      coachId: "",
      title: "",
      startFen: startNode?.fen ?? "",
      startLastMove: startNode?.uci ?? null,
      returnFen: startNode?.fen ?? "",
      returnLastMove: startNode?.uci ?? null,
      steps,
      aiNarrated: false,
      notice: null,
    };
    return { script, next: null, board: at };
  }

  register("books_list", () => library.map(summary));
  register("book_add", (a) => {
    const path = String(a.path ?? "");
    const fileName = path.split(/[\\/]/).pop() ?? path;
    if (!/\.(pdf|epub|pgn)$/i.test(fileName)) throw { kind: "other", message: "Grandie reads books as PDF, EPUB or PGN files." };
    const existing = library.find((b) => b.book.fileName === fileName);
    if (existing) return { book: summary(existing), duplicate: true };
    return { book: summary(addSample(fileName)), duplicate: false };
  });
  register("book_get", (a) => {
    const b = findBook(Number(a.id));
    return { book: summary(b), chapters: b.chapters.map((c) => c.info) };
  });
  register("book_chapter", (a) => {
    const { chapter } = findChapter(Number(a.chapterId));
    return { info: chapter.info, content: chapter.content };
  });
  register("book_read", (a) => {
    const { chapter } = findChapter(Number(a.chapterId));
    return readScript(chapter.info.id, chapter.content, a.from as ReadPosition, (a.board as NodeRef | null) ?? null);
  });
  register("book_set_position", (a) => {
    const { book, chapter } = findChapter(Number(a.chapterId));
    chapter.info = { ...chapter.info, position: a.position as ReadPosition, done: chapter.info.done || a.done === true };
    book.book = { ...book.book, lastChapter: chapter.info.id, openedAt: Date.now() / 1000 };
    return null;
  });
  // PDFs aren't opened in the preview: adding one gives the sample book,
  // already prepared.
  register("book_file_chunk", () => ({ data: "", done: true, size: 0 }));
  register("book_set_outline", (a) => {
    const b = findBook(Number(a.id));
    return { book: summary(b), chapters: b.chapters.map((c) => c.info) };
  });
  register("book_chapter_extract", (a) => {
    const { chapter } = findChapter(Number(a.chapterId));
    return { info: chapter.info, content: chapter.content };
  });
  register("book_allow_ai", (a) => {
    const b = findBook(Number(a.id));
    b.book = { ...b.book, aiAllowed: true };
    return null;
  });
  register("book_page_transcribe", () => []);
  register("book_chapter_set_blocks", (a) => {
    const { chapter } = findChapter(Number(a.chapterId));
    return { info: chapter.info, content: chapter.content };
  });
  // Correcting a diagram changes its position in the chapter.
  register("book_figure_set_board", (a) => {
    const { chapter } = findChapter(Number(a.chapterId));
    let n = 0;
    const blocks = chapter.content.blocks.map((b) => (b.type === "diagram" && n++ === Number(a.figure) ? { ...b, fen: `${String(a.board)} w - - 0 1`, node: null } : b));
    chapter.content = { ...chapter.content, blocks };
    return { info: chapter.info, content: chapter.content };
  });
  register("book_figure_read", () => ({ board: "6k1/5ppp/8/8/8/8/5PPP/3R2K1", sound: true }));
  register("book_cover", () => null);
  // A one-pixel picture stands in for a book's own.
  register("book_image", () => "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7");
  register("book_rename", (a) => {
    const b = findBook(Number(a.id));
    b.book = { ...b.book, title: String(a.title), author: (a.author as string | null) ?? null };
    return null;
  });
  register("book_remove", (a) => {
    const i = library.findIndex((b) => b.book.id === Number(a.id));
    if (i >= 0) library.splice(i, 1);
    return null;
  });
}
