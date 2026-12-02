import { expect, test, type Page } from "@playwright/test";

// Every screen says what it is waiting for, instead of showing a blank area,
// "0 games" or a false error while the backend is slow. The slowness comes
// from src/dev/slowCore.ts: in development builds every command waits
// `window.__GRANDIE_SLOW_MS__` first.

/** Save screenshots of each loading state here, to check them by eye. */
const SHOTS = process.env.LOADING_SHOTS;

async function shot(page: Page, name: string) {
  if (!SHOTS) return;
  // Indicators fade in after a quarter of a second.
  await page.waitForTimeout(600);
  await page.screenshot({ path: `${SHOTS}/${name}.png` });
}

const sidebar = (page: Page, name: string) => page.locator("nav, aside").getByRole("button", { name, exact: true }).first();

test.beforeEach(async ({ page }) => {
  // Slow from the very first command, as on a slow machine.
  await page.addInitScript(() => {
    (window as unknown as { __GRANDIE_SLOW_MS__: number }).__GRANDIE_SLOW_MS__ = 1500;
  });
});

test("the app and each screen show what they are loading", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByText("Starting Grandie Chess…")).toBeVisible();
  await shot(page, "boot");
  await expect(sidebar(page, "Database")).toBeVisible({ timeout: 10_000 });

  await sidebar(page, "Database").click();
  await expect(page.getByRole("status", { name: "Loading games" })).toBeVisible();
  await expect(page.getByText(/^0 games/)).toHaveCount(0);
  await shot(page, "database");
  await expect(page.getByText(/ games · .* yours/)).toBeVisible({ timeout: 10_000 });

  await sidebar(page, "Progress").click();
  await expect(page.getByRole("status", { name: "Loading your progress" })).toBeVisible();
  await shot(page, "progress");

  await sidebar(page, "Engines").click();
  await expect(page.getByText("The lc0 engine binary is missing")).toHaveCount(0);
  await shot(page, "engines");

  await sidebar(page, "Masters").click();
  await expect(page.getByRole("status", { name: "Loading players" })).toBeVisible();
  await expect(page.getByRole("status", { name: "Loading the famous games" })).toBeVisible();
  await shot(page, "masters");

  await sidebar(page, "Puzzles").click();
  await expect(page.locator(".board-loading")).toContainText("Finding a puzzle…");
  await expect(page.getByLabel("Loading your rating")).toBeVisible();
  await shot(page, "puzzles");

  await page.getByRole("button", { name: "New game" }).first().click();
  await expect(page.getByText("Loading opponents…")).toBeVisible();
  await expect(page.getByLabel("Loading opponents")).toBeVisible();
  await shot(page, "new-game");
  // Once loaded, starting says what it waits for.
  const play = page.locator("main").getByRole("button", { name: "Play", exact: true });
  await expect(play).toBeEnabled({ timeout: 10_000 });
  await play.click();
  await expect(page.getByText(/Starting .*… loading its network/)).toBeVisible();
  await shot(page, "starting");
});
