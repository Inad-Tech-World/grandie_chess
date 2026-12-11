// The reader: a chapter's text beside a board. Click a move to see it, step
// through the text with the arrow keys, or have the coach read the chapter
// aloud while the board follows. Your own moves on the board are a side
// trip: "Back to the book" returns to where the text is.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ActionIcon, Alert, Button, Group, Select, Stack, Tabs, Text, Tooltip } from "@mantine/core";
import { modals } from "@mantine/modals";
import { useHotkeys } from "@mantine/hooks";
import {
  IconArrowBackUp,
  IconArrowLeft,
  IconChevronLeft,
  IconChevronRight,
  IconMicroscope,
  IconPlayerPause,
  IconPlayerPlay,
  IconPlayerTrackNext,
  IconPlayerTrackPrev,
  IconSwitchVertical,
} from "@tabler/icons-react";
import { Board, useBoardSize, type Arrow } from "../board/Board";
import { useBoardNav } from "../board/BoardNav";
import { CoachPanel } from "../coach/CoachPanel";
import { useCoachBoard } from "../coach/useCoachBoard";
import { EMPTY_FEN, LoadingBlock, LoadingInline } from "../layout/Loading";
import { openAnalysis } from "../lib/actions";
import {
  commands,
  errorKind,
  errorMessage,
  notifyError,
  unwrap,
  type BookFormat,
  type ChapterContent,
  type ChapterInfo,
  type ChapterView,
  type NodeRef,
  type RawBlock,
  type ReadChunk,
  type ReadPosition,
  type Side,
} from "../lib/api";
import { applyMove } from "../lib/applyMove";
import { playSound, soundForSan } from "../lib/sounds";
import { START_FEN } from "../lib/tree";
import { usePositionInfo } from "../lib/usePositionInfo";
import { updateCoach } from "../settings/coachSettings";
import { useCoach } from "../stores/coach";
import { useSettings } from "../stores/settings";
import { BookText } from "./BookText";
import { DiagramEditor, type DiagramDraft } from "./DiagramEditor";
import { PageView } from "./PageView";
import { useBooks } from "./store";

/** The coach's owner name for the reader (one book is read at a time). */
export const BOOKS_OWNER = "books";

const SPEEDS = ["0.75", "1", "1.25", "1.5"];
/** How many pages of a scanned chapter are with the AI model at a time. */
const SCAN_PAGES_AT_ONCE = 3;

/** A move as written in the text, and where. */
interface TextMove {
  node: NodeRef;
  at: ReadPosition;
}

/** Your own moves, tried on the board away from the book. */
interface Explore {
  fen: string;
  lastMove: string;
  sans: string[];
}

function textMoves(content: ChapterContent): TextMove[] {
  const out: TextMove[] = [];
  content.blocks.forEach((block, b) => {
    if (block.type !== "para") return;
    block.sentences.forEach((sentence, s) => {
      for (const span of sentence.spans) if (span.type === "move") out.push({ node: span.node, at: { block: b, sentence: s } });
    });
  });
  return out;
}

const sameNode = (a: NodeRef | null, b: NodeRef | null) => a !== null && b !== null && a.game === b.game && a.node === b.node;

/** The last move written at or before a place in the text: what the board
 *  shows when reading resumes there. */
function nodeBefore(moves: TextMove[], at: ReadPosition): NodeRef | null {
  let found: NodeRef | null = null;
  for (const m of moves) {
    if (m.at.block > at.block || (m.at.block === at.block && m.at.sentence > at.sentence)) break;
    found = m.node;
  }
  return found;
}

export function Reader({ bookId, chapterId }: { bookId: number; chapterId: number }) {
  const { openBook, openChapter } = useBooks();
  const settings = useSettings((s) => s.settings);
  const { ref, size } = useBoardSize(110, 0);
  const coachBoard = useCoachBoard(BOOKS_OWNER);

  const [view, setView] = useState<ChapterView | null>(null);
  const [chapters, setChapters] = useState<ChapterInfo[]>([]);
  const [bookTitle, setBookTitle] = useState("");
  const [format, setFormat] = useState<BookFormat | null>(null);
  /** Taking the chapter's text out of the PDF: pages done, of how many. */
  const [preparing, setPreparing] = useState<{ done: number; total: number } | null>(null);
  /** The page shown in the "Page" tab. */
  const [pageShown, setPageShown] = useState<number | null>(null);
  const [aiAllowed, setAiAllowed] = useState(false);
  /** A scanned chapter: the pages an AI model has to type out. */
  const [scan, setScan] = useState<{ pages: number[]; done: number; running: boolean; error: string | null; failed: number[] } | null>(null);
  /** A diagram being put right on the board editor. */
  const [draft, setDraft] = useState<DiagramDraft | null>(null);
  const [savingDraft, setSavingDraft] = useState(false);
  const [readingFigure, setReadingFigure] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [cursor, setCursor] = useState<ReadPosition>({ block: 0, sentence: 0 });
  const [node, setNode] = useState<NodeRef | null>(null);
  /** A diagram's position that isn't a move of a game. */
  const [shownFen, setShownFen] = useState<string | null>(null);
  const [explore, setExplore] = useState<Explore | null>(null);
  /** A move the text talks about, shown as an arrow on its position. */
  const [peek, setPeek] = useState<{ fen: string; uci: string } | null>(null);
  const [orientation, setOrientation] = useState<Side>("white");
  const [tab, setTab] = useState<string | null>("book");
  /** The user asked for reading aloud (it may be between two stretches). */
  const [wantReading, setWantReading] = useState(false);

  const content = view?.content ?? null;
  const moves = useMemo(() => (content ? textMoves(content) : []), [content]);

  // ---- loading ----
  useEffect(() => {
    let live = true;
    useCoach.getState().stop();
    setView(null);
    setError(null);
    setExplore(null);
    setShownFen(null);
    setWantReading(false);
    setPreparing(null);
    setPageShown(null);
    setScan(null);
    setDraft(null);
    const show = (chapter: ChapterView) => {
      setView(chapter);
      const at = chapter.info.done ? { block: 0, sentence: 0 } : chapter.info.position;
      setCursor(at);
      setNode(chapter.content ? nodeBefore(textMoves(chapter.content), at) : null);
    };
    void Promise.all([commands.bookChapter(chapterId), commands.bookGet(bookId)]).then(async ([chapter, book]) => {
      if (!live) return;
      if (chapter.status === "error") return setError(errorMessage(chapter.error));
      show(chapter.data);
      if (book.status !== "ok") return;
      setChapters(book.data.chapters);
      setBookTitle(book.data.book.title);
      setFormat(book.data.book.format);
      setAiAllowed(book.data.book.aiAllowed);
      // A PDF chapter opened for the first time: its pages are read now.
      if (book.data.book.format === "pdf" && !chapter.data.content && chapter.data.info.state === "waiting") {
        try {
          setPreparing({ done: 0, total: 1 });
          const { extractChapter } = await import("./pdf");
          const { extract, images } = await extractChapter(bookId, chapter.data.info, (done, total) => live && setPreparing({ done, total }));
          if (!live) return;
          // Pages that are pictures of pages (a scan) have no text to take
          // out: an AI model has to read them, which the user is asked about.
          const scanned = extract.pages.filter((p) => p.items.length < 8 && p.images.some((r) => r.w > p.w * 0.85 && r.h > p.h * 0.85));
          if (extract.pages.length > 0 && scanned.length * 2 >= extract.pages.length) {
            setScan({ pages: extract.pages.map((p) => p.n), done: 0, running: false, error: null, failed: [] });
            return;
          }
          show(await unwrap(commands.bookChapterExtract(chapterId, extract, images)));
        } catch (e) {
          if (live) setError(errorMessage(e));
        } finally {
          if (live) setPreparing(null);
        }
      }
    });
    return () => {
      live = false;
    };
  }, [bookId, chapterId]);

  // The "Page" tab follows the text: the page the current paragraph is on.
  const cursorPage = view?.content?.blocks[cursor.block]?.page ?? view?.info.pageFrom ?? null;
  useEffect(() => {
    if (cursorPage) setPageShown(cursorPage);
  }, [cursorPage]);

  // ---- the board ----
  const tree = node && content ? content.games[node.game]?.tree : null;
  const bookNode = tree && node ? tree.nodes[node.node] : null;
  // An empty board means "loading" everywhere in the app; a chapter that is
  // there but has no game (plain text, or a scan not read yet) shows the
  // starting position.
  const bookFen = bookNode?.fen ?? shownFen ?? content?.games[0]?.tree.nodes[0].fen ?? (content || scan ? START_FEN : EMPTY_FEN);
  const coaching = coachBoard.active;
  const fen = coachBoard.fen ?? explore?.fen ?? peek?.fen ?? bookFen;
  const lastMove = coaching ? coachBoard.lastMove : explore ? explore.lastMove : peek ? null : (bookNode?.uci ?? null);

  // Moves the current sentence talks about are arrows on the board, when
  // the board shows the position they are about.
  const mentionArrows = useMemo<Arrow[]>(() => {
    if (peek) return [{ uci: peek.uci, brush: "yellow" }];
    const block = content?.blocks[cursor.block];
    if (!block || block.type !== "para" || explore) return [];
    const samePosition = (a: string, b: string) => a.split(" ").slice(0, 2).join(" ") === b.split(" ").slice(0, 2).join(" ");
    const spans = block.sentences[cursor.sentence]?.spans ?? [];
    return spans.flatMap((s) => (s.type === "mention" && samePosition(s.fen, fen) ? [{ uci: s.uci, brush: "yellow" as const }] : []));
  }, [content, cursor, explore, peek, fen]);
  const info = usePositionInfo(fen === EMPTY_FEN ? undefined : fen);

  // ---- following the reading ----
  const reading = useCoach((s) => (s.owner === BOOKS_OWNER ? s.reading : null));
  const readNode = useCoach((s) => (s.owner === BOOKS_OWNER ? s.readNode : null));
  const readFen = useCoach((s) => (s.owner === BOOKS_OWNER ? s.readFen : null));
  const status = useCoach((s) => (s.owner === BOOKS_OWNER ? s.status : "idle"));
  const scriptId = useCoach((s) => (s.owner === BOOKS_OWNER ? (s.script?.id ?? null) : null));
  const isReading = wantReading && reading !== null;

  // The reader keeps its own place in step with the voice, so when reading
  // stops the text and the board are where it was.
  useEffect(() => {
    if (reading) setCursor(reading);
  }, [reading]);
  useEffect(() => {
    if (!reading) return;
    if (readNode) {
      setNode(readNode);
      setShownFen(null);
    } else if (readFen) {
      setNode(null);
      setShownFen(readFen);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a cue (a new node or position) moves the reader
  }, [readNode, readFen]);

  // ---- reading aloud ----
  const session = useRef(0);
  /** Fetching the first stretch: nothing is playing yet, but reading is on. */
  const starting = useRef(false);
  const stretches = useRef(new Map<string, { chunk: ReadChunk; nextAsked: boolean }>());
  const nodeRef = useRef(node);
  nodeRef.current = node;

  const stopReading = useCallback(() => {
    session.current++;
    stretches.current.clear();
    setWantReading(false);
    const coach = useCoach.getState();
    if (coach.owner === BOOKS_OWNER && coach.script?.steps.some((s) => s.type === "read")) coach.stop();
  }, []);

  // ---- asking before anything goes to the AI service ----
  /** Parts of a book go to the AI service only once the user has agreed
   *  to it for that book. Resolves true when they have. */
  const agreeToAi = useCallback(
    (ask: { title: string; text: string; confirm: string }): Promise<boolean> => {
      if (aiAllowed) return Promise.resolve(true);
      return new Promise((resolve) => {
        modals.openConfirmModal({
          title: ask.title,
          children: <Text size="sm">{ask.text} You're asked once for each book.</Text>,
          labels: { confirm: ask.confirm, cancel: "Not now" },
          onCancel: () => resolve(false),
          onClose: () => resolve(false),
          onConfirm: () => {
            void commands.bookAllowAi(bookId).then((r) => {
              if (r.status === "ok") setAiAllowed(true);
              else notifyError("That couldn't be saved", r.error);
              resolve(r.status === "ok");
            });
          },
        });
      });
    },
    [aiAllowed, bookId],
  );
  const agreeToPictures = useCallback(
    (why: string) =>
      agreeToAi({
        title: "Read this book with AI?",
        text: `${why} For that, pictures of the book's pages or diagrams are sent to an AI service (through OpenRouter), which reads them. Nothing else of the book leaves this computer.`,
        confirm: "Read with AI",
      }),
    [agreeToAi],
  );

  const startReading = useCallback(
    async (from: ReadPosition) => {
      // A natural voice is made online, from the sentences it is to say.
      if (
        useSettings.getState().settings.coach.voiceOutput === "cloud" &&
        !(await agreeToAi({
          title: "Read aloud with the natural voice?",
          text: "The natural voice is made by an online service, so the sentences read aloud are sent to it (through OpenRouter). To keep the book on this computer, choose one of the computer's own voices in Settings.",
          confirm: "Read aloud",
        }))
      ) {
        return;
      }
      const mine = ++session.current;
      stretches.current.clear();
      setExplore(null);
      setPeek(null);
      starting.current = true;
      setWantReading(true);
      try {
        const chunk = await unwrap(commands.bookRead(chapterId, from, nodeRef.current));
        if (mine !== session.current) return;
        stretches.current.set(chunk.script.id, { chunk, nextAsked: false });
        useCoach.getState().play(chunk.script, BOOKS_OWNER);
      } catch (e) {
        if (mine !== session.current) return;
        setWantReading(false);
        notifyError("Reading couldn't start", e);
      } finally {
        if (mine === session.current) starting.current = false;
      }
    },
    [chapterId, agreeToAi],
  );

  // When a stretch starts playing, line the next one up behind it, so the
  // reading goes on without a gap.
  useEffect(() => {
    const stretch = scriptId ? stretches.current.get(scriptId) : undefined;
    if (!stretch || stretch.nextAsked || !stretch.chunk.next) return;
    stretch.nextAsked = true;
    const mine = session.current;
    void commands.bookRead(chapterId, stretch.chunk.next, stretch.chunk.board).then((r) => {
      if (mine !== session.current || r.status !== "ok") return;
      stretches.current.set(r.data.script.id, { chunk: r.data, nextAsked: false });
      useCoach.getState().enqueue(r.data.script, BOOKS_OWNER);
    });
  }, [scriptId, chapterId]);

  // The last stretch ended: the chapter has been read.
  useEffect(() => {
    if (!wantReading || status !== "done") return;
    const stretch = scriptId ? stretches.current.get(scriptId) : undefined;
    if (stretch && !stretch.chunk.next) {
      setWantReading(false);
      void commands.bookSetPosition(chapterId, { block: 0, sentence: 0 }, true);
    }
  }, [status, scriptId, wantReading, chapterId]);

  // Something else stopped the coach: reading is over.
  useEffect(() => {
    if (wantReading && status === "idle" && !starting.current) setWantReading(false);
  }, [status, wantReading]);

  useEffect(() => () => stopReading(), [chapterId, stopReading]);

  // Remember the place (not on every sentence: a moment after it settles).
  useEffect(() => {
    if (!content) return;
    const t = setTimeout(() => void commands.bookSetPosition(chapterId, cursor, false), 800);
    return () => clearTimeout(t);
  }, [cursor, chapterId, content]);

  // Reading a scan takes minutes, and the reader may have moved to another
  // chapter (or closed) before a page comes back: this says which chapter
  // is on screen now.
  const shownChapter = useRef<number | null>(chapterId);
  useEffect(() => {
    shownChapter.current = chapterId;
    return () => {
      shownChapter.current = null;
    };
  }, [chapterId]);

  /** Have the scanned chapter's pages typed out, a few at a time. Pages read
   *  before aren't read again, so this can be stopped (by leaving the
   *  chapter) and continued. A page that can't be read doesn't stop the
   *  others: at the end the reader can try those again, or (`without`) read
   *  on with a note in their place. */
  const readScan = useCallback(
    async (without = false) => {
      if (!scan || scan.running) return;
      if (!(await agreeToPictures("This chapter is scanned: its pages are pictures, not text."))) return;
      const pages = scan.pages;
      const here = () => shownChapter.current === chapterId;
      setScan({ pages, done: 0, running: true, error: null, failed: [] });
      try {
        const { pageImage } = await import("./pdf");
        const read = new Map<number, RawBlock[]>();
        const failed: number[] = [];
        let next = 0;
        let stopped: unknown = null;
        const worker = async () => {
          while (next < pages.length && stopped === null && here()) {
            const n = pages[next++];
            try {
              const picture = await pageImage(bookId, n, 1000);
              if (!here()) return;
              read.set(n, await unwrap(commands.bookPageTranscribe(bookId, n, picture.slice(picture.indexOf(",") + 1))));
            } catch (e) {
              // Only a page the models couldn't read is passed over. No
              // network, no credit, or page after page failing: stop.
              if (errorKind(e) !== "ai" || failed.length >= 3) {
                stopped = e;
                return;
              }
              failed.push(n);
            }
            if (here()) setScan({ pages, done: read.size + failed.length, running: true, error: null, failed: [...failed] });
          }
        };
        await Promise.all(Array.from({ length: SCAN_PAGES_AT_ONCE }, worker));
        if (!here()) return;
        if (stopped !== null) throw stopped;
        failed.sort((a, b) => a - b);
        if (failed.length > 0 && !without) {
          const which = failed.length === 1 ? `Page ${failed[0]}` : `Pages ${failed.slice(0, -1).join(", ")} and ${failed[failed.length - 1]}`;
          setScan({ pages, done: pages.length, running: false, error: `${which} couldn't be read. The rest of the chapter is ready.`, failed });
          return;
        }
        const note = (n: number): RawBlock[] => [
          { type: "para", runs: [{ text: `[Page ${n} couldn't be read. The Page tab shows it as printed.]`, italic: true }], page: n },
        ];
        const chapter = await unwrap(commands.bookChapterSetBlocks(chapterId, pages.flatMap((n) => read.get(n) ?? note(n))));
        if (!here()) return;
        setScan(null);
        setView(chapter);
        setCursor({ block: 0, sentence: 0 });
        setNode(null);
      } catch (e) {
        if (here()) setScan((s) => (s ? { ...s, running: false, error: errorMessage(e), failed: [] } : s));
      }
    },
    [scan, agreeToPictures, bookId, chapterId],
  );

  // ---- diagrams ----
  const fixDiagram = useCallback(
    (figure: number, block: number) => {
      const b = content?.blocks[block];
      if (!b || b.type !== "diagram") return;
      stopReading();
      setDraft({ figure, board: b.fen?.split(" ")[0] ?? "", image: b.image, note: null });
    },
    [content, stopReading],
  );

  const readDiagram = useCallback(
    async (figure: number, block: number) => {
      const b = content?.blocks[block];
      if (!b || b.type !== "diagram" || readingFigure !== null) return;
      if (!(await agreeToPictures("This diagram is a picture, so the app can't tell which piece stands where."))) return;
      setReadingFigure(figure);
      const r = await commands.bookFigureRead(chapterId, figure);
      setReadingFigure(null);
      if (r.status === "error") {
        notifyError("The diagram couldn't be read", r.error);
        setDraft({ figure, board: "", image: b.image, note: "The AI couldn't read this diagram. You can set the position up yourself." });
        return;
      }
      setDraft({
        figure,
        board: r.data.board,
        image: b.image,
        note: r.data.sound
          ? "This is how the AI read the diagram. Check it against the book's picture, and correct any piece that is wrong."
          : "The AI's reading has a mistake in it (a piece missing, or two on one square). Correct it against the book's picture.",
      });
    },
    [content, readingFigure, agreeToPictures, chapterId],
  );

  async function saveDraft(board: string) {
    if (!draft) return;
    setSavingDraft(true);
    const r = await commands.bookFigureSetBoard(chapterId, draft.figure, board);
    setSavingDraft(false);
    if (r.status === "error") return notifyError("The position wasn't saved", r.error);
    // The chapter was prepared again from the new position: its moves may
    // now be on the board. Stay where the reader was.
    setView(r.data);
    setNode(null);
    setDraft(null);
  }

  // ---- moving through the text ----
  const goTo = useCallback(
    (target: NodeRef | null, at: ReadPosition, sound = true) => {
      setExplore(null);
      setPeek(null);
      setShownFen(null);
      setNode(target);
      setCursor(at);
      if (sound && target && content) {
        const san = content.games[target.game]?.tree.nodes[target.node]?.san;
        if (san) playSound(soundForSan(san));
      }
    },
    [content],
  );

  const selectMove = useCallback(
    (target: NodeRef, at: ReadPosition) => {
      if (wantReading) {
        // Carry on reading from the sentence that was clicked.
        nodeRef.current = target;
        setNode(target);
        void startReading(at);
      } else goTo(target, at);
    },
    [wantReading, startReading, goTo],
  );

  const selectSentence = useCallback(
    (at: ReadPosition) => {
      setPeek(null);
      if (wantReading) void startReading(at);
      else setCursor(at);
    },
    [wantReading, startReading],
  );

  const selectMention = useCallback(
    (mentionFen: string, uci: string, at: ReadPosition) => {
      stopReading();
      setExplore(null);
      setCursor(at);
      setPeek({ fen: mentionFen, uci });
    },
    [stopReading],
  );

  const selectDiagram = useCallback(
    (block: number) => {
      const b = content?.blocks[block];
      if (!b || b.type !== "diagram") return;
      stopReading();
      setExplore(null);
      setPeek(null);
      setCursor({ block, sentence: 0 });
      if (b.node) {
        setNode(b.node);
        setShownFen(null);
      } else if (b.fen) {
        setNode(null);
        setShownFen(b.fen);
      }
    },
    [content, stopReading],
  );

  const step = useCallback(
    (delta: number) => {
      if (!moves.length) return;
      stopReading();
      if (explore || peek) {
        setExplore(null);
        setPeek(null);
        return;
      }
      const i = moves.findIndex((m) => sameNode(m.node, node));
      let to: number;
      if (i >= 0) to = i + delta;
      else {
        // Not on one of the text's moves (at a diagram, or before the first
        // move): go by the place in the text.
        const after = moves.findIndex((m) => m.at.block > cursor.block || (m.at.block === cursor.block && m.at.sentence >= cursor.sentence));
        const firstAfter = after < 0 ? moves.length : after;
        to = delta > 0 ? firstAfter : firstAfter - 1;
      }
      if (to < 0) return goTo(null, { block: 0, sentence: 0 }, false);
      if (to >= moves.length) return;
      goTo(moves[to].node, moves[to].at);
    },
    [moves, node, cursor, explore, peek, goTo, stopReading],
  );

  const nav = {
    start: () => {
      stopReading();
      goTo(null, { block: 0, sentence: 0 }, false);
    },
    back: () => step(-1),
    forward: () => step(1),
    end: () => {
      stopReading();
      const last = moves[moves.length - 1];
      if (last) goTo(last.node, last.at);
    },
    flip: () => setOrientation((o) => (o === "white" ? "black" : "white")),
  };
  useBoardNav(nav);
  useHotkeys([["space", () => (wantReading ? stopReading() : void startReading(cursor))]]);

  // ---- your own moves ----
  async function play(uci: string): Promise<boolean> {
    if (coaching) return false;
    // The book's own next move just moves on in the book.
    if (!explore && tree && bookNode) {
      const next = bookNode.children.map((id) => tree.nodes[id]).find((n) => n.uci === uci);
      const written = next && moves.find((m) => m.node.game === node!.game && m.node.node === next.id);
      if (written) {
        goTo(written.node, written.at);
        return true;
      }
    }
    try {
      const applied = await applyMove(fen, uci);
      stopReading();
      setPeek(null);
      setExplore({ fen: applied.position.fen, lastMove: uci, sans: [...(explore?.sans ?? []), applied.san] });
      return true;
    } catch {
      return false;
    }
  }

  // ---- chapters ----
  const index = chapters.findIndex((c) => c.id === chapterId);
  const previous = index > 0 ? chapters[index - 1] : null;
  const next = index >= 0 && index + 1 < chapters.length ? chapters[index + 1] : null;
  const title = view?.info.title ?? "";

  const recentMoves = useMemo(() => {
    if (!tree || !node) return explore?.sans ?? [];
    const sans: string[] = [];
    for (let n: number | null = node.node; n !== null && n !== 0; n = tree.nodes[n].parent) sans.unshift(tree.nodes[n].san ?? "");
    return [...sans.slice(-12), ...(explore?.sans ?? [])];
  }, [tree, node, explore]);

  /** The paragraph the reader is on, for questions to the coach. */
  const passage = useMemo(() => {
    const block = content?.blocks[cursor.block];
    if (!block) return null;
    if (block.type === "heading") return block.text;
    if (block.type === "para") return block.sentences.map((s) => s.spans.map((span) => span.text).join("")).join("");
    return block.caption ?? null;
  }, [content, cursor.block]);

  if (error) {
    return (
      <div className="screen">
        <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => openBook(bookId)}>
          Chapters
        </Button>
        <Alert color="red" mt="md" title="This chapter couldn't be opened">
          {error}
        </Alert>
      </div>
    );
  }

  return (
    <div className="book-reader">
      <div className="book-board-column" ref={ref}>
        <Board
          fen={fen}
          orientation={orientation}
          turn={info?.turn ?? "white"}
          dests={coaching || !content ? {} : info?.dests}
          movableColor={coaching || !content ? undefined : info?.turn}
          lastMove={lastMove}
          check={coaching ? false : info?.check}
          arrows={coaching ? [...coachBoard.arrows, ...mentionArrows] : mentionArrows}
          circles={coaching ? coachBoard.circles : []}
          coaching={coaching && !isReading}
          loading={!view ? "Opening the chapter…" : preparing ? "Reading the chapter's pages…" : null}
          coordinates={settings.showCoordinates}
          animationMs={settings.animationMs}
          size={size}
          onMove={play}
        />
        <Group gap={6} mt={10} justify="center" wrap="nowrap" className="book-controls">
          <Tooltip label="Previous move (←)">
            <ActionIcon variant="default" size="lg" aria-label="Previous move" onClick={nav.back} disabled={!content}>
              <IconChevronLeft size={18} />
            </ActionIcon>
          </Tooltip>
          <Button
            leftSection={wantReading ? <IconPlayerPause size={16} /> : <IconPlayerPlay size={16} />}
            color={wantReading ? "gray" : "teal"}
            variant={wantReading ? "default" : "filled"}
            onClick={() => (wantReading ? stopReading() : void startReading(cursor))}
            disabled={!content || content.blocks.length === 0}
            aria-pressed={wantReading}
          >
            {wantReading ? "Pause" : "Read aloud"}
          </Button>
          <Tooltip label="Next move (→)">
            <ActionIcon variant="default" size="lg" aria-label="Next move" onClick={nav.forward} disabled={!content}>
              <IconChevronRight size={18} />
            </ActionIcon>
          </Tooltip>
          <Select
            aria-label="Reading speed"
            size="xs"
            w={84}
            data={SPEEDS.map((v) => ({ value: v, label: `${v}×` }))}
            value={SPEEDS.includes(String(settings.coach.speechRate ?? 1)) ? String(settings.coach.speechRate ?? 1) : null}
            placeholder={`${settings.coach.speechRate ?? 1}×`}
            allowDeselect={false}
            onChange={(v) => {
              if (!v) return;
              void updateCoach({ speechRate: Number(v) }).then(() => {
                // The new speed takes effect from the current sentence.
                if (wantReading) void startReading(cursor);
              });
            }}
          />
          <Tooltip label="Flip the board (F)">
            <ActionIcon variant="subtle" color="gray" size="lg" aria-label="Flip the board" onClick={nav.flip}>
              <IconSwitchVertical size={18} />
            </ActionIcon>
          </Tooltip>
          <Tooltip label="Open this game on an analysis board">
            <ActionIcon
              variant="subtle"
              color="gray"
              size="lg"
              aria-label="Open in analysis"
              disabled={!tree}
              onClick={() => {
                if (!tree || !node) return;
                stopReading();
                openAnalysis(tree, title, node.node);
              }}
            >
              <IconMicroscope size={18} />
            </ActionIcon>
          </Tooltip>
        </Group>
        {explore && (
          <Group gap={8} mt={8} justify="center" wrap="nowrap" role="status">
            <Text size="sm" c="dimmed" lineClamp={1}>
              Your line: {explore.sans.join(" ")}
            </Text>
            <Button size="compact-sm" variant="light" leftSection={<IconArrowBackUp size={14} />} onClick={() => setExplore(null)}>
              Back to the book
            </Button>
          </Group>
        )}
      </div>

      <div className="book-side">
        <Group justify="space-between" wrap="nowrap" gap={8}>
          <Button variant="subtle" size="xs" leftSection={<IconArrowLeft size={14} />} onClick={() => openBook(bookId)}>
            Chapters
          </Button>
          <Group gap={4} wrap="nowrap">
            <Tooltip label={previous ? previous.title : "This is the first chapter"}>
              <ActionIcon variant="subtle" color="gray" aria-label="Previous chapter" disabled={!previous} onClick={() => previous && openChapter(bookId, previous.id)}>
                <IconPlayerTrackPrev size={16} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={next ? next.title : "This is the last chapter"}>
              <ActionIcon variant="subtle" color="gray" aria-label="Next chapter" disabled={!next} onClick={() => next && openChapter(bookId, next.id)}>
                <IconPlayerTrackNext size={16} />
              </ActionIcon>
            </Tooltip>
          </Group>
        </Group>
        <div>
          <Text fw={700} size="lg" lineClamp={2}>
            {title || " "}
          </Text>
          <Text size="xs" c="dimmed" lineClamp={1}>
            {bookTitle}
            {index >= 0 ? ` · chapter ${index + 1} of ${chapters.length}` : ""}
          </Text>
        </div>

        <Tabs
          value={tab}
          onChange={(t) => {
            // A question and the reading would talk over each other.
            if (t === "coach") stopReading();
            setTab(t);
          }}
          className="book-tabs"
          keepMounted
        >
          <Tabs.List>
            <Tabs.Tab value="book">Book</Tabs.Tab>
            <Tabs.Tab value="coach">Coach</Tabs.Tab>
            {format === "pdf" && <Tabs.Tab value="page">Page</Tabs.Tab>}
          </Tabs.List>
          <Tabs.Panel value="book" className="book-tab-panel">
            {!view ? (
              <LoadingBlock label="Opening the chapter…" />
            ) : preparing ? (
              <LoadingBlock
                label={
                  preparing.total > 1
                    ? `Reading the chapter's pages… ${preparing.done} of ${preparing.total}`
                    : "Reading the chapter's pages… This is done once; next time it opens at once."
                }
              />
            ) : scan ? (
              <Stack gap="sm" mt="md" maw={520}>
                <Text fw={600}>This chapter is scanned</Text>
                <Text size="sm" c="dimmed">
                  Its {scan.pages.length} page{scan.pages.length === 1 ? " is a picture" : "s are pictures"}, not text. An AI model can type {scan.pages.length === 1 ? "it" : "them"} out,
                  usually a minute or two for a chapter; that is done once and kept. Text read this way is usually right, but moves and diagrams can contain mistakes: moves
                  that don't fit the position are left off the board, and any diagram can be corrected.
                </Text>
                {scan.running ? (
                  <LoadingInline label={`Reading the pages with AI… ${scan.done} of ${scan.pages.length} done`} />
                ) : (
                  <Group>
                    <Button onClick={() => void readScan()}>
                      {scan.failed.length > 0 ? "Try again" : scan.done > 0 || scan.error ? "Continue reading with AI" : "Read this chapter with AI"}
                    </Button>
                    {scan.failed.length > 0 && (
                      <Button variant="default" onClick={() => void readScan(true)}>
                        Read on without {scan.failed.length === 1 ? "it" : "them"}
                      </Button>
                    )}
                  </Group>
                )}
                {scan.error && (
                  <Text size="sm" c="red" role="alert">
                    {scan.error}
                  </Text>
                )}
              </Stack>
            ) : !content ? (
              <Text size="sm" c="dimmed" mt="md">
                {view.info.state === "failed" ? (view.info.error ?? "This chapter couldn't be read.") : "This chapter's text isn't ready yet."}
              </Text>
            ) : content.blocks.length === 0 ? (
              <Text size="sm" c="dimmed" mt="md">
                This chapter is empty.
              </Text>
            ) : (
              <BookText
                bookId={bookId}
                content={content}
                cursor={cursor}
                reading={isReading}
                node={explore || peek ? null : node}
                onMove={selectMove}
                onMention={selectMention}
                onSentence={selectSentence}
                onDiagram={selectDiagram}
                onFixDiagram={format === "pgn" ? undefined : fixDiagram}
                onReadDiagram={format === "pgn" ? undefined : (figure, block) => void readDiagram(figure, block)}
              />
            )}
          </Tabs.Panel>
          {format === "pdf" && (
            <Tabs.Panel value="page" className="book-tab-panel">
              {tab === "page" && pageShown !== null && <PageView bookId={bookId} page={pageShown} onPage={setPageShown} />}
            </Tabs.Panel>
          )}
          <Tabs.Panel value="coach" className="book-tab-panel">
            <Text size="xs" c="dimmed" mb={6}>
              Ask about the position on the board or the passage you're reading. The coach answers in its own words and checks them with the engine; this isn't
              the book's text.
            </Text>
            <CoachPanel
              owner={BOOKS_OWNER}
              context={() => ({ fen, recentMoves, game: bookTitle ? `${bookTitle}: ${title}` : title, player: null, passage })}
              fen={() => (useCoach.getState().fen ? null : fen === EMPTY_FEN ? null : fen)}
              onVoiceMove={(uci) => void play(uci)}
              placeholder="Ask about this position or passage…"
            />
          </Tabs.Panel>
        </Tabs>
      </div>
      <DiagramEditor bookId={bookId} draft={draft} saving={savingDraft} onSave={(board) => void saveDraft(board)} onClose={() => setDraft(null)} />
    </div>
  );
}
