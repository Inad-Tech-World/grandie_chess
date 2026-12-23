// Shown in place of Study or Books when they're locked: what the feature
// offers, why it's locked (trial not started yet, or trial / plan ended) and
// the plans.

import { useState } from "react";
import { Alert, Button, Stack, Text, Title } from "@mantine/core";
import { IconLock, IconWifiOff } from "@tabler/icons-react";
import type { Feature } from "../bindings";
import { PlanPicker } from "./PlanPicker";
import { FEATURE_LABELS, usePremium } from "./store";

const PITCH: Record<Feature, string> = {
  study:
    "Opening courses with the coach, endgame drills against perfect defence, pattern and tactics training, style lessons and plan-finding.",
  books: "Read your chess books on the board: every diagram and line playable, with the coach beside you.",
};

export function Paywall({ feature }: { feature: Feature }) {
  const status = usePremium((s) => s.status);
  const refresh = usePremium((s) => s.refresh);
  const [checking, setChecking] = useState(false);
  const name = FEATURE_LABELS[feature];

  async function retry() {
    setChecking(true);
    await refresh(false);
    setChecking(false);
  }

  if (status.access === "unknown") {
    return (
      <div className="screen premium-paywall" style={{ maxWidth: 640 }}>
        <Stack gap="md" align="flex-start">
          <IconWifiOff size={36} stroke={1.5} />
          <Title order={2}>Start your free trial</Title>
          <Text c="dimmed">
            {name} is part of Grandie Chess Premium, free for the first 3 days on this computer. Connect to the internet once to start the
            trial.
          </Text>
          <Text size="sm" c="dimmed">
            {PITCH[feature]}
          </Text>
          <Button loading={checking} onClick={() => void retry()}>
            Try again
          </Button>
        </Stack>
      </div>
    );
  }

  return (
    <div className="screen premium-paywall" style={{ maxWidth: 960 }}>
      <Stack gap="lg">
        <Stack gap={6}>
          <IconLock size={32} stroke={1.5} />
          <Title order={2}>Keep using {name} with Premium</Title>
          <Text c="dimmed" maw={680}>
            Your free trial{status.email ? " or plan" : ""} has ended. {PITCH[feature]} Everything else in Grandie Chess stays free.
          </Text>
        </Stack>
        {status.offline && (
          <Alert variant="light" color="orange" icon={<IconWifiOff size={18} />}>
            You're offline, so we can't check for a purchase right now.{" "}
            <Button size="compact-xs" variant="subtle" loading={checking} onClick={() => void retry()}>
              Check again
            </Button>
          </Alert>
        )}
        <PlanPicker />
      </Stack>
    </div>
  );
}
