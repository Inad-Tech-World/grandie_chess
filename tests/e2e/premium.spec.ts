import { expect, test, type Page } from "@playwright/test";
import { freshApp } from "./helpers";

// Grandie Chess Premium against the mock backend (src/dev/mocks/premium.ts):
// the paywall in place of Study and Books, sign-in with an emailed code,
// paying in the browser, and the trial badge. Other specs run with premium
// off, as a build without a Nekepay key.

async function withPremium(page: Page, access: "trial" | "expired" | "unknown") {
  await page.addInitScript((a) => {
    (window as unknown as { __MOCK_PREMIUM__: string }).__MOCK_PREMIUM__ = a;
  }, access);
  await freshApp(page);
}

const nav = (page: Page) => page.locator("nav, aside");

test("after the trial, Study shows the plans, and paying unlocks it", async ({ page }) => {
  await withPremium(page, "expired");
  await expect(nav(page).getByLabel("Premium")).toHaveCount(2);

  await nav(page).getByRole("button", { name: /^Study/ }).click();
  await expect(page.getByRole("heading", { name: "Keep using Study with Premium" })).toBeVisible();
  await expect(page.getByText("Charged as UGX 43,000")).toBeVisible();
  await expect(page.getByText("Best value")).toBeVisible();

  // Choosing a plan asks to sign in first.
  await page.getByRole("button", { name: "Choose Monthly" }).click();
  await page.getByLabel("Email").fill("player@example.com");
  await page.getByRole("button", { name: "Email me a code" }).click();
  await expect(page.getByText("Enter the code we sent to")).toBeVisible();
  await page.keyboard.type("123456");

  // Signed in, the checkout opens in the browser and the app waits.
  await expect(page.getByText("Finish paying in your browser")).toBeVisible();
  await page.getByRole("button", { name: "I've paid" }).click();
  // Paid on the second check (the button again, or the 4-second poll).
  await expect(page.getByText("Payment received — thank you!")).toBeVisible({ timeout: 15_000 });

  await expect(page.getByRole("heading", { name: "Study", exact: true })).toBeVisible();
  await expect(nav(page).getByLabel("Premium")).toHaveCount(0);
});

test("a wrong sign-in code is refused", async ({ page }) => {
  await withPremium(page, "expired");
  await nav(page).getByRole("button", { name: /^Books/ }).click();
  await expect(page.getByRole("heading", { name: "Keep using Books with Premium" })).toBeVisible();
  await page.getByRole("button", { name: "Sign in to restore it" }).click();
  await page.getByLabel("Email").fill("player@example.com");
  await page.getByRole("button", { name: "Email me a code" }).click();
  await page.keyboard.type("999999");
  await expect(page.getByRole("alert")).toContainText("that code is wrong or has expired");
});

test("during the trial everything is open and the welcome screen counts the days", async ({ page }) => {
  await withPremium(page, "trial");
  await expect(page.getByRole("button", { name: /Free trial · 3 days left/ })).toBeVisible();
  await expect(nav(page).getByLabel("Premium")).toHaveCount(0);
  await nav(page).getByRole("button", { name: "Books", exact: true }).click();
  await expect(page.getByText("Your library is empty")).toBeVisible();
});

test("offline before the first check, the paywall offers to start the trial", async ({ page }) => {
  await withPremium(page, "unknown");
  await nav(page).getByRole("button", { name: /^Study/ }).click();
  await expect(page.getByRole("heading", { name: "Start your free trial" })).toBeVisible();
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("heading", { name: "Study", exact: true })).toBeVisible();
});

test("Settings shows the trial and the plans", async ({ page }) => {
  await withPremium(page, "trial");
  await nav(page).getByRole("button", { name: /^Settings/ }).click();
  await expect(page.getByText(/The free trial of Study and Books ends on/)).toBeVisible();
  await expect(page.getByText("Not signed in.")).toBeVisible();
  await page.getByRole("button", { name: "See plans" }).click();
  await expect(page.getByRole("button", { name: "Choose Yearly" })).toBeVisible();
});

test("with premium off, nothing about plans appears", async ({ page }) => {
  await freshApp(page);
  await expect(page.getByRole("button", { name: /Free trial|Premium/ })).toHaveCount(0);
  await nav(page).getByRole("button", { name: /^Settings/ }).click();
  await expect(page.getByText("Premium", { exact: true })).toHaveCount(0);
});
