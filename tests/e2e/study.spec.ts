import { expect, test } from "@playwright/test";
import { dragMove, freshApp } from "./helpers";

test.beforeEach(async ({ page }) => {
  await freshApp(page);
  await page.getByRole("button", { name: "Study" }).click();
});

test("an opening course is built, a lesson learned and then tested", async ({ page }) => {
  await expect(page.getByRole("heading", { name: "Study" })).toBeVisible();
  await page.getByRole("button", { name: "Choose an opening" }).click();
  // Building the Caro-Kann course, with progress.
  await page.locator(".study-opening").filter({ hasText: "Caro-Kann Defence" }).getByRole("button", { name: "Build the course" }).click();
  await expect(page.getByRole("heading", { name: "Caro-Kann Defence" })).toBeVisible({ timeout: 10_000 });
  const lessons = page.getByRole("list", { name: "Lessons" });
  await expect(lessons.getByRole("listitem")).toHaveCount(2);
  await expect(lessons).toContainText("In about 28% of your games");

  // Lesson 1: White's 2.d4 is played and explained; then it's our move.
  await page.getByRole("button", { name: "Lesson 1", exact: true }).click();
  await expect(page.getByLabel("Lesson transcript")).toContainText("White plays d4");
  await expect(page.getByText(/^Your move \(Black\)/)).toBeVisible();
  // A wrong move is explained and must be tried again.
  await dragMove(page, "g8", "f6");
  await expect(page.getByText(/Try again/)).toBeVisible();
  await expect(page.getByLabel("Lesson transcript")).toContainText("Not this one");
  // The coach shows why on the board first, and a move made meanwhile is
  // ignored: on a slow machine, play it again until the lesson takes it.
  const transcript = page.getByLabel("Lesson transcript");
  await expect(async () => {
    if (!(await transcript.innerText()).includes("d5 is today's main move")) {
      await expect(page.locator(".board-box")).not.toHaveAttribute("data-coaching", "true");
      await dragMove(page, "d7", "d5");
    }
    await expect(transcript).toContainText("d5 is today's main move", { timeout: 2_000 });
  }).toPass({ timeout: 20_000 });
  await expect(page.getByText(/^Your move \(Black\)/)).toBeVisible();
  // A hint: first the piece, then the arrow.
  await page.getByRole("button", { name: "Hint" }).click();
  await expect(page.getByRole("button", { name: "Show the move" })).toBeVisible();
  await dragMove(page, "c8", "f5");
  await expect(page.getByText(/Lesson learned with 1 mistake\. 2 positions added to your test\./)).toBeVisible();

  // The test: the line is replayed and the position asked.
  await page.getByRole("button", { name: "Test yourself" }).click();
  await expect(page.getByText(/your move/i)).toBeVisible({ timeout: 10_000 });
  await dragMove(page, "d7", "d5");
  await expect(page.getByText("Correct!")).toBeVisible();
});

test("an endgame is played towards its goal, with stars", async ({ page }) => {
  await page.getByRole("button", { name: "Endgames" }).click();
  await page.getByRole("button", { name: /Endgame: Queen and king/ }).click();
  await expect(page.getByLabel("Goal")).toContainText("Mate in one move.");
  // Stalemate lets the win slip.
  await dragMove(page, "d7", "c7");
  await expect(page.getByText(/the win slipped away/)).toBeVisible();
  await page.getByRole("button", { name: "Try that move again" }).click();
  await dragMove(page, "d7", "a7");
  await expect(page.getByText("Checkmate!")).toBeVisible();
  await expect(page.getByLabel("3 stars")).toBeVisible();
});

test("a pattern lesson shows an example, then timed puzzles to solve", async ({ page }) => {
  await page.getByRole("button", { name: "Train patterns" }).click();
  await expect(page.getByRole("heading", { name: "Patterns", exact: true })).toBeVisible();
  await page.locator(".study-opening").filter({ hasText: "Forks" }).getByRole("button", { name: "Start the lesson" }).click();
  // The coach's example plays, then the first puzzle is set up.
  await expect(page.getByText(/Find the best move for Black/)).toBeVisible({ timeout: 10_000 });
  await dragMove(page, "f8", "d8");
  // The opponent's reply (Qxd8+) lands before the last move.
  await expect(page.locator(".board-box")).toHaveAttribute("data-fen", /^3Q2k1/);
  await dragMove(page, "f6", "d8");
  await expect(page.getByText(/^Solved in [\d.]+ s!$/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Next puzzle" })).toBeVisible();
  // The lesson's pattern: what to look for.
  await expect(page.getByText("What to look for")).toBeVisible();
});
