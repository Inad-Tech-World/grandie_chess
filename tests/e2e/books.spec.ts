import { expect, test, type Page } from "@playwright/test";
import { freshApp } from "./helpers";

// The book library and reader, against the mock backend: adding a book,
// opening a chapter, clicking a move, stepping with the keys, and having
// the chapter read aloud while the board follows.

const START = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const board = (page: Page) => page.locator(".board-box").first();
const placement = (fen: string) => fen.split(" ")[0];

async function addSampleBook(page: Page, file = "/books/opening-ideas.pgn") {
  await page.locator("nav, aside").getByRole("button", { name: "Books", exact: true }).click();
  await expect(page.getByText("Your library is empty")).toBeVisible();
  await page.evaluate((f) => {
    (window as unknown as { __MOCK_OPEN_FILES__: string[] }).__MOCK_OPEN_FILES__ = [f];
  }, file);
  await page.getByRole("button", { name: "Add a book", exact: true }).click();
  // One book added: it opens on its chapters.
  await expect(page.getByRole("heading", { name: "Opening Ideas" })).toBeVisible();
}

test.beforeEach(async ({ page }) => {
  await freshApp(page);
});

test("a book is added to the library and lists its chapters", async ({ page }) => {
  await addSampleBook(page);
  await expect(page.getByText("Added Opening Ideas")).toBeVisible();
  const chapters = page.getByRole("list", { name: "Chapters" });
  await expect(chapters.getByRole("listitem")).toHaveCount(2);
  await expect(chapters).toContainText("The Italian Game");
  await expect(chapters).toContainText("8 moves on the board · 1 diagram");

  // It is in the library, and the same file isn't added twice.
  await page.getByRole("button", { name: "Library" }).click();
  await expect(page.getByRole("button", { name: "Open Opening Ideas" })).toBeVisible();
  await page.evaluate(() => {
    (window as unknown as { __MOCK_OPEN_FILES__: string[] }).__MOCK_OPEN_FILES__ = ["/elsewhere/opening-ideas.pgn"];
  });
  await page.getByRole("button", { name: "Add a book", exact: true }).click();
  await expect(page.getByText("Opening Ideas is already in your library")).toBeVisible();
  await page.getByRole("button", { name: "Library" }).click();
  await expect(page.getByRole("button", { name: /^Open / })).toHaveCount(1);
});

test("clicking a move in the text shows it on the board, and the keys step through", async ({ page }) => {
  await addSampleBook(page);
  await page.getByRole("button", { name: "Start reading" }).click();
  const text = page.getByLabel("Book text");
  await expect(text.getByRole("heading", { name: "The Italian Game" })).toBeVisible();
  await expect(board(page)).toHaveAttribute("data-fen", START);

  await text.getByRole("button", { name: "3.Bc4" }).click();
  await expect(board(page)).toHaveAttribute("data-fen", /^r1bqkbnr\/pppp1ppp\/2n5\/4p3\/2B1P3\/5N2\//);
  await expect(text.getByRole("button", { name: "3.Bc4" })).toHaveAttribute("data-active", "true");

  // Back one move, then forward two: the side line comes after the game's move.
  await page.keyboard.press("ArrowLeft");
  await expect(text.getByRole("button", { name: "Nc6" })).toHaveAttribute("data-active", "true");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(text.getByRole("button", { name: "3...Bc5" })).toHaveAttribute("data-active", "true");
  await page.keyboard.press("ArrowRight");
  await expect(text.getByRole("button", { name: "3...Nf6" })).toHaveAttribute("data-active", "true");
  await expect(board(page)).toHaveAttribute("data-fen", /^r1bqkb1r\/pppp1ppp\/2n2n2\//);

  // A diagram sets the board too.
  await text.getByRole("button", { name: "Show this diagram on the board" }).click();
  await expect(board(page)).toHaveAttribute("data-fen", /^r1bqk1nr\/pppp1ppp\/2n5\/2b1p3\//);
});

test("reading aloud moves the board with the text and finishes the chapter", async ({ page }) => {
  await addSampleBook(page);
  await page.getByRole("button", { name: "Start reading" }).click();
  const text = page.getByLabel("Book text");
  await expect(text.getByRole("heading", { name: "The Italian Game" })).toBeVisible();

  await page.getByRole("button", { name: "Read aloud" }).click();
  // The reading reaches the end (the mock voice is instant) and the board
  // is on the last position the text showed: the diagram after 3...Bc5.
  await expect(page.getByRole("button", { name: "Read aloud" })).toBeVisible({ timeout: 15_000 });
  const fen = await board(page).getAttribute("data-fen");
  expect(placement(fen ?? "")).toBe("r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R");
  // The last sentence is where the reader is left.
  await expect(text.locator(".book-sentence[data-current]").last()).toContainText("Both sides have developed");

  // The chapter counts as read.
  await page.getByRole("button", { name: "Chapters" }).click();
  await expect(page.getByRole("list", { name: "Chapters" }).getByLabel("Read")).toHaveCount(1);
  await expect(page.getByText("2 chapters · 1 read")).toBeVisible();
});

test("your own move is a side trip, and the coach tab stays with the position", async ({ page }) => {
  await addSampleBook(page);
  await page.getByRole("button", { name: "Start reading" }).click();
  const text = page.getByLabel("Book text");
  await text.getByRole("button", { name: "1.e4" }).click();
  // Not the book's reply (1...e5): a line of your own.
  const { dragMove } = await import("./helpers");
  await dragMove(page, "c7", "c5");
  await expect(page.getByRole("status").filter({ hasText: "Your line: c5" })).toBeVisible();
  await expect(board(page)).toHaveAttribute("data-fen", /^rnbqkbnr\/pp1ppppp\/8\/2p5\/4P3\//);
  await page.getByRole("button", { name: "Back to the book" }).click();
  await expect(board(page)).toHaveAttribute("data-fen", /^rnbqkbnr\/pppppppp\/8\/8\/4P3\//);
  // The book's own move just moves on in the book.
  await dragMove(page, "e7", "e5");
  await expect(text.getByRole("button", { name: "e5", exact: true })).toHaveAttribute("data-active", "true");

  await page.getByRole("tab", { name: "Coach" }).click();
  await expect(page.getByLabel("Ask the coach")).toBeVisible();
});

test("a diagram can be put right on a board", async ({ page }) => {
  // (A PDF or EPUB: a PGN book's diagrams come from its games.)
  await addSampleBook(page, "/books/opening-ideas.epub");
  await page.getByRole("button", { name: "Start reading" }).click();
  const text = page.getByLabel("Book text");
  await text.getByRole("button", { name: "Correct…" }).click();
  const editor = page.getByRole("dialog", { name: "Set the diagram's position" });
  await expect(editor).toBeVisible();
  await expect(editor.getByText("The moves after the diagram are placed from this position.")).toBeVisible();
  await editor.getByRole("button", { name: "Use this position" }).click();
  await expect(editor).toBeHidden();
  // The diagram keeps showing a board.
  await expect(text.getByRole("img", { name: /^Diagram,/ })).toBeVisible();
});

