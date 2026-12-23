// Wraps a premium screen: shows it when the licence allows the feature,
// otherwise the paywall. Gating here, where the screen is drawn, also covers
// screens restored from saved tabs and every link into them.

import type { ReactNode } from "react";
import type { Feature } from "../bindings";
import { LoadingBlock } from "../layout/Loading";
import { Paywall } from "./Paywall";
import { hasFeature, usePremium } from "./store";

export function PremiumGate({ feature, children }: { feature: Feature; children: ReactNode }) {
  const status = usePremium((s) => s.status);
  const loaded = usePremium((s) => s.loaded);
  if (!loaded) return <LoadingBlock label="Checking your plan…" />;
  return hasFeature(status, feature) ? children : <Paywall feature={feature} />;
}
