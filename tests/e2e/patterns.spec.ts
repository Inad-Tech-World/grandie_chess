import { expect, test, type Page } from "@playwright/test";
import { dragMove, freshApp } from "./helpers";

test.beforeEach(async ({ page }) => {
  await freshApp(page);
  await page.getByRole("button", { name: "Study" }).click();
});

/** Click a square of the board (white at the bottom). */
async function clickSquare(page: Page, square: string) {
  const box = (await page.locator("cg-board").first().boundingBox())!;
  const sq = box.width / 8;
  const file = square.charCodeAt(0) - 97;
  const rank = Number(square[1]) - 1;
  await page.mouse.click(box.x + (file + 0.5) * sq, box.y + (7 - rank + 0.5) * sq);
}

/** The mock puzzle: ...Rd8, Qxd8+, ...Bxd8. */
async function solveMockPuzzle(page: Page) {
  await expect(page.getByText(/Find the best move for Black/)).toBeVisible({ timeout: 10_000 });
  await dragMove(page, "f8", "d8");
  await expect(page.locator(".board-box")).toHaveAttribute("data-fen", /^3Q2k1/);
  await dragMove(page, "f6", "d8");
}

test("the Patterns card replaces Middlegame, with families and mastery", async ({ page }) => {
  await expect(page.getByText("Middlegame", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Train patterns" }).click();
  await expect(page.getByRole("heading", { name: "Patterns", exact: true })).toBeVisible();
  const forks = page.locator(".study-opening").filter({ hasText: "Forks" });
  await expect(forks).toContainText("New");
  await expect(forks).toContainText("median 14 s");
  await page.locator("label").filter({ hasText: /^Mates$/ }).click();
  await expect(page.locator(".study-opening").filter({ hasText: "Back-rank mates" })).toBeVisible();
  await page.locator("label").filter({ hasText: /^Pawn structures$/ }).click();
  await expect(page.locator(".study-opening").filter({ hasText: "Carlsbad structure" }).getByRole("button", { name: "Learn and spot it" })).toBeVisible();
});

/** Coach scripts take their real time (to be skipped mid-way). */
async function realTimeCoach(page: Page) {
  await page.evaluate(() => ((window as unknown as { __GRANDIE_COACH_FAST__: boolean }).__GRANDIE_COACH_FAST__ = false));
}

test("skipping the coach's example goes straight to the first puzzle", async ({ page }) => {
  await realTimeCoach(page);
  await page.getByRole("button", { name: "Train patterns" }).click();
  await page.locator(".study-opening").filter({ hasText: "Forks" }).getByRole("button", { name: "Start the lesson" }).click();
  await page.getByRole("button", { name: "Skip the example" }).click();
  await expect(page.getByText(/Find the best move for Black/)).toBeVisible({ timeout: 10_000 });
});

test("skipping a structure's explanation goes straight to the questions", async ({ page }) => {
  await realTimeCoach(page);
  await page.getByRole("button", { name: "Train patterns" }).click();
  await page.locator("label").filter({ hasText: /^Pawn structures$/ }).click();
  await page.locator(".study-opening").filter({ hasText: "Carlsbad structure" }).getByRole("button", { name: "Learn and spot it" }).click();
  await page.getByRole("button", { name: "Skip the explanation" }).click();
  await expect(page.getByText("Which structure is this?")).toBeVisible({ timeout: 10_000 });
});

test("missed puzzles come back in the review", async ({ page }) => {
  await page.getByRole("button", { name: "Review 2" }).click();
  await expect(page.getByRole("heading", { name: "Missed-pattern review" })).toBeVisible();
  await solveMockPuzzle(page);
  await expect(page.getByText(/^Solved in/)).toBeVisible();
  // Once solved, the puzzle's pattern is named.
  await expect(page.getByText("What to look for")).toBeVisible();
  await page.getByRole("button", { name: "Next puzzle" }).click();
  await solveMockPuzzle(page);
  await page.getByRole("button", { name: "Finish" }).click();
  await expect(page.getByText("Review done: 2 of 2 solved.")).toBeVisible();
});

test("a Woodpecker set is built and its first cycle started and resumed", async ({ page }) => {
  await page.getByRole("button", { name: "Train patterns" }).click();
  await page.getByRole("button", { name: "Build a set" }).click();
  await expect(page.getByRole("heading", { name: "Woodpecker" })).toBeVisible();
  await page.locator("label").filter({ hasText: /^50$/ }).click();
  await page.getByRole("button", { name: "Build the set" }).click();
  await page.getByRole("button", { name: "Start cycle 1" }).click();
  await solveMockPuzzle(page);
  await expect(page.getByText("1 of 50 · 1 solved")).toBeVisible();
  // The next puzzle comes by itself.
  await expect(page.getByText(/Find the best move for Black/)).toBeVisible({ timeout: 10_000 });
  await page.getByRole("button", { name: "Pause" }).click();
  await page.getByRole("button", { name: "Sets" }).click();
  await expect(page.getByRole("button", { name: "Resume" })).toBeVisible();
});

test("flash memory: a position is shown, rebuilt and scored", async ({ page }) => {
  await page.getByRole("button", { name: "Train patterns" }).click();
  await page.getByRole("button", { name: "Flash memory" }).click();
  await page.getByRole("button", { name: "Start" }).click();
  await expect(page.getByText(/Remember the position: 3 pieces/)).toBeVisible();
  await page.getByRole("button", { name: "I've got it" }).click();
  // Rebuild 8/5k2/8/3K4/8/8/4R3/8 from the palette.
  await page.getByRole("button", { name: "Place black king" }).click();
  await clickSquare(page, "f7");
  await page.getByRole("button", { name: "Place white king" }).click();
  await clickSquare(page, "d5");
  await page.getByRole("button", { name: "Place white rook" }).click();
  await clickSquare(page, "e2");
  await page.getByRole("button", { name: "Check" }).click();
  await expect(page.getByText(/3 of 3 pieces right \(100%\)/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Next position" })).toBeVisible();
});

test("structure spotting: name the structure, then its plan", async ({ page }) => {
  await page.getByRole("button", { name: "Train patterns" }).click();
  await page.getByRole("button", { name: "Spot structures" }).click();
  await expect(page.getByText("Which structure is this?")).toBeVisible();
  await page.getByRole("button", { name: "Carlsbad structure" }).click();
  await expect(page.getByText("The plan for White?")).toBeVisible();
  await page.getByRole("button", { name: /minority attack/ }).click();
  await expect(page.getByText("1 named · 1 plans right")).toBeVisible();
  await expect(page.getByRole("button", { name: "Next position" })).toBeVisible();
});
