import { describe, expect, it } from "vitest";
import type { PremiumStatus } from "../bindings";
import { formatUgx, formatUsd, periodLabel } from "./PlanPicker";
import { accessLabel, daysLeft, hasFeature, planLabel } from "./store";

const NOW = Date.parse("2026-12-22T12:00:00Z");

function status(patch: Partial<PremiumStatus>): PremiumStatus {
  return { enabled: true, access: "trial", plan: null, features: [], endsAt: null, email: null, offline: false, checkedAt: null, ...patch };
}

describe("premium helpers", () => {
  it("opens every feature when premium is off, otherwise only the licensed ones", () => {
    expect(hasFeature(status({ enabled: false }), "study")).toBe(true);
    expect(hasFeature(status({ features: ["books"] }), "study")).toBe(false);
    expect(hasFeature(status({ features: ["study", "books"] }), "study")).toBe(true);
  });

  it("counts whole days left, rounding up", () => {
    expect(daysLeft("2026-12-24T18:00:00Z", NOW)).toBe(3);
    expect(daysLeft("2026-12-22T13:00:00Z", NOW)).toBe(1);
    expect(daysLeft("2026-12-20T00:00:00Z", NOW)).toBe(0);
    expect(daysLeft(null, NOW)).toBeNull();
  });

  it("labels each kind of access", () => {
    expect(accessLabel(status({ endsAt: "2026-12-24T18:00:00Z" }), NOW)).toBe("Free trial · 3 days left");
    expect(accessLabel(status({ endsAt: "2026-12-22T20:00:00Z" }), NOW)).toBe("Free trial · last day");
    expect(accessLabel(status({ access: "active" }), NOW)).toBe("Premium");
    expect(accessLabel(status({ access: "active", plan: "monthly" }), NOW)).toBe("Premium · Monthly");
    expect(accessLabel(status({ access: "active", plan: "yearly" }), NOW)).toBe("Premium · Yearly");
    expect(accessLabel(status({ access: "lifetime", plan: "lifetime" }), NOW)).toBe("Premium · Ownership");
    expect(accessLabel(status({ access: "expired" }), NOW)).toBe("Premium ended");
  });

  it("formats prices and periods", () => {
    expect(formatUsd("10.0")).toBe("$10");
    expect(formatUsd("1400.0")).toBe("$1,400");
    expect(formatUsd("12.5")).toBe("$12.50");
    expect(formatUgx(36500)).toBe("UGX 36,500");
    expect(periodLabel("month")).toBe("per month");
    expect(periodLabel("lifetime")).toBe("once");
  });
});

describe("planLabel", () => {
  it("names known plans and tidies other codes", () => {
    expect(planLabel("monthly")).toBe("Monthly");
    expect(planLabel("lifetime")).toBe("Ownership");
    expect(planLabel("school_term")).toBe("School term");
  });
});
