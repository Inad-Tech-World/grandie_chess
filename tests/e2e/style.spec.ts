import { expect, test } from "@playwright/test";
import { dragMove, freshApp } from "./helpers";

test.beforeEach(async ({ page }) => {
  await freshApp(page);
  await page.getByRole("button", { name: "Study" }).click();
  await page.getByRole("button", { name: "Positional play" }).click();
  await expect(page.getByRole("heading", { name: "Positional play" })).toBeVisible();
});

test("a positional lesson is watched, then its plan is carried out", async ({ page }) => {
  await page.getByText("1. Outposts and weak squares").click();
  await expect(page.getByRole("heading", { name: "Outposts and weak squares" })).toBeVisible();
  await page.getByRole("button", { name: "Watch", exact: true }).click();
  await expect(page.getByRole("heading", { name: "The hole on d5" })).toBeVisible();
  await expect(page.getByText("Now carry out the plan yourself")).toBeVisible({ timeout: 10_000 });

  await page.getByRole("button", { name: "Practise the plan" }).click();
  await expect(page.getByText("watched")).toBeVisible();
  await page.getByRole("button", { name: "Practise", exact: true }).click();
  await expect(page.getByLabel("Goal")).toContainText("Get a knight to d5 within 6 moves");
  await dragMove(page, "c3", "d5");
  await expect(page.getByText("Plan carried out, and your position is still good!")).toBeVisible();
});

test("find the plan scores a master's move and explains it", async ({ page }) => {
  await page.getByRole("button", { name: "Find the plan" }).click();
  await expect(page.getByText("Karpov to move")).toBeVisible();
  await expect(page.getByText(/Positions come from Capablanca, Karpov/)).toBeVisible();
  await dragMove(page, "c3", "d5");
  await expect(page.getByText("Exactly Karpov's move: Nd5. +3")).toBeVisible();
  await expect(page.getByLabel("Score")).toHaveText("3 of 3 points");
  await page.getByRole("button", { name: "Next position" }).click();
  await expect(page.getByText("Position 2 of 10")).toBeVisible();
});

test("positional openings and a game from a structure with the plan button", async ({ page }) => {
  await page.getByRole("button", { name: "Positional openings" }).click();
  await expect(page.locator(".study-opening").filter({ hasText: "Caro-Kann Defence" })).toBeVisible();
  await expect(page.locator(".study-opening").filter({ hasText: "King's Gambit" })).toHaveCount(0);
  await page.locator("label").filter({ hasText: /^All$/ }).click();
  await expect(page.locator(".study-opening").filter({ hasText: "King's Gambit" })).toBeVisible();
  await page.getByLabel("Search openings").fill("gambit");
  await expect(page.locator(".study-opening")).toHaveCount(1);

  await page.locator("main").getByRole("button", { name: "Study", exact: true }).click();
  await page.getByRole("button", { name: "Positional play" }).click();
  await page.getByRole("button", { name: "Choose a structure" }).click();
  const dialog = page.getByRole("dialog", { name: "Play a positional game" });
  await expect(dialog.getByText("Play the minority attack with the b-pawn.")).toBeVisible();
  await dialog.getByRole("button", { name: "Play", exact: true }).click();
  await expect(page.getByRole("tab", { name: /^Carlsbad structure vs / })).toBeVisible();
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await expect(page.getByText("The c-file is open: a rook belongs there.", { exact: true })).toBeVisible({ timeout: 10_000 });
});
