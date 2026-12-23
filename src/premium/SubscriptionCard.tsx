// Settings → Premium: the current plan, sign-in, and the plans.

import { useState } from "react";
import { Button, Card, Group, Modal, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { commands } from "../bindings";
import { notifyError } from "../lib/api";
import { PlanPicker } from "./PlanPicker";
import { SignInDialog } from "./SignInDialog";
import { accessLabel, formatDate, usePremium } from "./store";

export function SubscriptionCard() {
  const status = usePremium((s) => s.status);
  const refresh = usePremium((s) => s.refresh);
  const [plansOpen, setPlansOpen] = useState(false);
  const [signIn, setSignIn] = useState(false);
  const [busy, setBusy] = useState(false);
  if (!status.enabled) return null;

  const until =
    status.access === "trial"
      ? `The free trial of Study and Books ends on ${formatDate(status.endsAt)}.`
      : status.access === "active"
        ? `Study and Books are yours until ${formatDate(status.endsAt)}. Plans don't renew by themselves; buying more time adds on after that date.`
        : status.access === "lifetime"
          ? "You own Study and Books for good."
          : status.access === "expired"
            ? "Study and Books are locked. Everything else stays free."
            : "Connect to the internet once to start your 3-day free trial.";

  async function signOut() {
    setBusy(true);
    const r = await commands.premiumSignOut();
    setBusy(false);
    if (r.status === "ok") {
      usePremium.getState().set(r.data);
      notifications.show({ message: "Signed out on this computer." });
    } else notifyError("Couldn't sign out", r.error);
  }

  async function check() {
    setBusy(true);
    await refresh(false);
    setBusy(false);
  }

  return (
    <Card withBorder radius="lg" padding="lg">
      <Group justify="space-between" mb="xs">
        <Text fw={600}>Premium</Text>
        <Text size="sm" fw={500}>
          {accessLabel(status)}
        </Text>
      </Group>
      <Text size="sm" c="dimmed">
        {until}
      </Text>
      <Text size="sm" c="dimmed" mt={4}>
        {status.email ? `Signed in as ${status.email}.` : "Not signed in."}
        {status.offline ? " Offline: showing the plan saved on this computer." : ""}
      </Text>
      <Group mt="md" gap="xs">
        {status.access !== "lifetime" && (
          <Button size="xs" onClick={() => setPlansOpen(true)}>
            {status.access === "active" ? "Add more time or upgrade" : "See plans"}
          </Button>
        )}
        {status.email ? (
          <Button size="xs" variant="default" loading={busy} onClick={() => void signOut()}>
            Sign out
          </Button>
        ) : (
          <Button size="xs" variant="default" onClick={() => setSignIn(true)}>
            Sign in
          </Button>
        )}
        <Button size="xs" variant="subtle" loading={busy} onClick={() => void check()}>
          Check now
        </Button>
      </Group>
      <Modal opened={plansOpen} onClose={() => setPlansOpen(false)} title="Grandie Chess Premium" size="xl" centered radius="lg">
        <PlanPicker />
      </Modal>
      <SignInDialog opened={signIn} onClose={() => setSignIn(false)} />
    </Card>
  );
}
