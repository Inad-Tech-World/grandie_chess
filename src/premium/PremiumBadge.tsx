// "Free trial · 2 days left", "Premium · Monthly" and so on, for the Welcome header.
// Opens Settings, where the plan is managed.

import { Badge } from "@mantine/core";
import { useApp } from "../stores/app";
import { accessLabel, usePremium } from "./store";

const COLORS = { trial: "blue", active: "teal", lifetime: "teal", expired: "orange", unknown: "gray" } as const;

export function PremiumBadge() {
  const status = usePremium((s) => s.status);
  if (!status.enabled) return null;
  return (
    <Badge
      className="home-status"
      variant="light"
      color={COLORS[status.access]}
      size="lg"
      component="button"
      style={{ cursor: "pointer" }}
      onClick={() => useApp.getState().setSection("settings")}
      aria-label={`${accessLabel(status)}. Open plan settings`}
    >
      {status.access === "expired" ? "Upgrade to Premium" : accessLabel(status)}
    </Badge>
  );
}
