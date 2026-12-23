// Mock Grandie Chess Premium (Nekepay). By default premium is off, as in a
// build without a Nekepay key, so other tests see every feature unlocked.
//
// Tests set `window.__MOCK_PREMIUM__` before the app loads to switch it on:
//   "trial" | "expired" | "unknown" | "active" | "lifetime"
// The sign-in code is always 123456. A checkout is paid on the second
// status check.

import type { PremiumPlans, PremiumStatus } from "../../bindings";
import type { MockHelpers, Register } from "./index";

type Access = PremiumStatus["access"];

const PLANS: PremiumPlans = {
  productName: "Grandies Chess",
  trialDays: 3,
  usdUgxRate: "3650.0",
  plans: [
    { code: "monthly", name: "Monthly", description: "Study and Books for a month", interval: "month", priceUsd: "10.0", priceUgx: 36_500, channels: ["mobile_money", "card"] },
    { code: "yearly", name: "Yearly", description: "Twelve months for the price of ten", interval: "year", priceUsd: "100.0", priceUgx: 365_000, channels: ["mobile_money", "card"] },
    { code: "lifetime", name: "Ownership", description: "Pay once, keep it for good", interval: "lifetime", priceUsd: "1400.0", priceUgx: 4_998_000, channels: ["mobile_money", "card"] },
  ],
};

const DAY = 86_400_000;

function status(access: Access, email: string | null, plan: string | null = null): PremiumStatus {
  const unlocked = access === "trial" || access === "active" || access === "lifetime";
  const endsAt = access === "trial" ? new Date(Date.now() + 2.5 * DAY).toISOString() : access === "active" ? new Date(Date.now() + 30 * DAY).toISOString() : null;
  return {
    enabled: true,
    access,
    plan,
    features: unlocked ? ["study", "books"] : [],
    endsAt,
    email,
    offline: false,
    checkedAt: new Date().toISOString(),
  };
}

export function install(register: Register, helpers: MockHelpers) {
  const initial = (window as unknown as { __MOCK_PREMIUM__?: Access }).__MOCK_PREMIUM__;
  const off: PremiumStatus = { ...status("lifetime", null), enabled: false };
  let current: PremiumStatus = initial ? status(initial, null) : off;
  let checks = 0;

  const changed = (s: PremiumStatus) => {
    current = s;
    void helpers.emit("premium-changed", s);
    return s;
  };

  register("premium_status", () => current);
  register("premium_refresh", () => (current.enabled && current.access === "unknown" ? changed(status("trial", current.email)) : current));
  register("premium_plans", () => PLANS);
  register("premium_request_code", (a) => {
    if (!String(a.email ?? "").includes("@")) throw { kind: "other", message: "enter a valid email address" };
    return null;
  });
  register("premium_verify_code", (a) => {
    if (a.code !== "123456") throw { kind: "other", message: "that code is wrong or has expired" };
    return changed({ ...current, email: String(a.email) });
  });
  register("premium_sign_out", () => changed({ ...current, email: null }));
  register("premium_start_checkout", (a) => {
    if (!current.email) throw { kind: "other", message: "Sign in with your email first." };
    checks = 0;
    return { id: "11111111-2222-3333-4444-555555555555", url: `https://pay.example.test/checkout/${String(a.planCode)}` };
  });
  register("premium_checkout_status", () => {
    checks += 1;
    if (checks < 2) return { status: "processing", premium: null };
    return { status: "paid", premium: changed(status("active", current.email, "monthly")) };
  });
}
