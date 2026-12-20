import { expect, test } from "@playwright/test";
import { dragMove, freshApp } from "./helpers";

test.beforeEach(async ({ page }) => freshApp(page));

test("a fresh profile gets a welcome screen with honest empty states", async ({ page }) => {
  const home = page.getByLabel("Welcome", { exact: true });
  await expect(home.getByRole("heading", { name: "Grandie Chess" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Welcome" })).toHaveAttribute("aria-selected", "true");
  await expect(home.getByText("Daily puzzle set")).toBeVisible();
  await expect(home.getByRole("button", { name: "Get the puzzles" })).toBeVisible();
  await expect(home.getByText("Not rated yet")).toBeVisible();
  await expect(home.getByText("0 days")).toBeVisible();
  await expect(home.getByText("Openings due for review")).toBeVisible();
  await expect(home.getByRole("button", { name: "Choose an opening" })).toBeVisible();
  for (const track of ["Opening repertoire", "Pattern training", "Endgame drills", "Studies & PGN books"]) {
    await expect(home.getByText(track, { exact: true })).toBeVisible();
  }
  // A track opens its screen.
  await home.getByRole("button", { name: /Launch drill/ }).click();
  await expect(page.getByRole("heading", { name: "Endgames" })).toBeVisible();
  // With no board open, the Welcome tab leads back.
  await page.getByRole("tab", { name: "Welcome" }).click();
  await expect(home.getByRole("heading", { name: "Grandie Chess" })).toBeVisible();
});

test("the daily set is solved from the welcome screen, one puzzle after another", async ({ page }) => {
  await page.getByLabel("Welcome", { exact: true }).getByRole("button", { name: "Get the puzzles" }).click();
  await page.getByRole("button", { name: "Recommended" }).click();
  await expect(page.getByLabel("Puzzle rating")).toHaveText("1500");

  await page.getByRole("tab", { name: "Welcome" }).click();
  const home = page.getByLabel("Welcome", { exact: true });
  await expect(home.getByText("5 left")).toBeVisible();
  await expect(home.getByRole("heading", { name: "Fork & Pin" })).toBeVisible();
  await home.getByRole("button", { name: "Solve daily puzzles" }).click();

  await expect(page.getByText("Today's set")).toBeVisible();
  await expect(page.getByText("1 of 5")).toBeVisible();
  await expect(page.getByText("Find the best move for black")).toBeVisible();
  await dragMove(page, "f8", "d8");
  await expect(page.getByLabel("Moves found")).toHaveText("1 / 2 moves");
  await dragMove(page, "f6", "d8");
  await expect(page.getByText("Solved!")).toBeVisible();
  await expect(page.getByRole("radio", { name: "Today (4 left)" })).toBeAttached();
  await page.getByRole("button", { name: "Next puzzle" }).click();
  await expect(page.getByText("2 of 5")).toBeVisible();

  await page.getByRole("tab", { name: "Welcome" }).click();
  await expect(home.getByText("4 left")).toBeVisible();
  await expect(home.getByText("+12 this week")).toBeVisible();
  await expect(home.getByText("1 day", { exact: true })).toBeVisible();
});
