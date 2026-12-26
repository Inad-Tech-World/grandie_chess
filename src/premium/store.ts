// Grandie Chess Premium: what the user may use (trial, paid plan, or
// nothing yet), kept in step with the backend's `PremiumChanged` event.

import { create } from "zustand";
import { commands, type Feature, type PremiumStatus } from "../bindings";
import { notifyError } from "../lib/api";

/** Before the backend answers. Badges and locks stay hidden until then, and
 *  PremiumGate waits for `loaded`, so nothing is unlocked early. */
const INITIAL: PremiumStatus = {
  enabled: false,
  access: "unknown",
  plan: null,
  features: [],
  endsAt: null,
  email: null,
  offline: false,
  checkedAt: null,
};

interface PremiumStore {
  status: PremiumStatus;
  loaded: boolean;
  /** The saved licence, no network. */
  load: () => Promise<void>;
  /** Check with Nekepay now; returns the new status (undefined on failure). */
  refresh: (quiet?: boolean) => Promise<PremiumStatus | undefined>;
  set: (status: PremiumStatus) => void;
}

export const usePremium = create<PremiumStore>()((set) => ({
  status: INITIAL,
  loaded: false,
  load: async () => {
    try {
      set({ status: await commands.premiumStatus(), loaded: true });
    } catch (e) {
      set({ loaded: true });
      notifyError("Couldn't read your plan", e);
    }
  },
  refresh: async (quiet = true) => {
    const r = await commands.premiumRefresh();
    if (r.status === "ok") {
      set({ status: r.data, loaded: true });
      return r.data;
    }
    if (!quiet) notifyError("Couldn't check your plan", r.error);
    return undefined;
  },
  set: (status) => set({ status, loaded: true }),
}));

/** May `feature` be used? Always yes in builds without premium. */
export function hasFeature(status: PremiumStatus, feature: Feature): boolean {
  return !status.enabled || status.features.includes(feature);
}

export function useFeature(feature: Feature): boolean {
  return usePremium((s) => hasFeature(s.status, feature));
}

/** Whole days left until `endsAt` (rounded up), or null. */
export function daysLeft(endsAt: string | null, now = Date.now()): number | null {
  if (!endsAt) return null;
  const ms = Date.parse(endsAt) - now;
  if (Number.isNaN(ms)) return null;
  return Math.max(0, Math.ceil(ms / 86_400_000));
}

export function formatDate(iso: string | null): string {
  if (!iso) return "";
  return new Date(iso).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" });
}

/** The plan a licence was issued for, by its Nekepay code: "monthly" → "Monthly". */
export function planLabel(code: string): string {
  const known: Record<string, string> = { monthly: "Monthly", yearly: "Yearly", lifetime: "Ownership" };
  return known[code] ?? code.replace(/[-_]/g, " ").replace(/^\w/, (c) => c.toUpperCase());
}

/** A short label for the user's access, e.g. "Free trial · 2 days left". */
export function accessLabel(status: PremiumStatus, now = Date.now()): string {
  switch (status.access) {
    case "trial": {
      const days = daysLeft(status.endsAt, now);
      return days === null ? "Free trial" : days <= 1 ? "Free trial · last day" : `Free trial · ${days} days left`;
    }
    case "active":
      return status.plan ? `Premium · ${planLabel(status.plan)}` : "Premium";
    case "lifetime":
      return "Premium · Ownership";
    case "expired":
      return "Premium ended";
    case "unknown":
      return "Free trial not started";
  }
}

export const FEATURE_LABELS: Record<Feature, string> = { study: "Study", books: "Books" };
