// The plans on sale (prices come from Nekepay, so they can change without an
// app update), and the flow behind "Choose": sign in if needed, open the
// checkout page in the browser, then wait for the payment.

import { useCallback, useEffect, useState } from "react";
import { Anchor, Badge, Button, Card, Group, SimpleGrid, Skeleton, Stack, Text } from "@mantine/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands, type CheckoutInfo, type PremiumPlan, type PremiumPlans } from "../bindings";
import { errorMessage, notifyError } from "../lib/api";
import { CheckoutDialog } from "./CheckoutDialog";
import { SignInDialog } from "./SignInDialog";
import { usePremium } from "./store";

export function formatUsd(price: string): string {
  const n = Number(price);
  return Number.isInteger(n) ? `$${n.toLocaleString("en-US")}` : `$${n.toFixed(2)}`;
}

export function formatUgx(amount: number): string {
  return `UGX ${amount.toLocaleString("en-US")}`;
}

export function periodLabel(interval: string): string {
  return interval === "month" ? "per month" : interval === "year" ? "per year" : "once";
}

function PlanCard({ plan, best, busy, onChoose }: { plan: PremiumPlan; best: boolean; busy: boolean; onChoose: () => void }) {
  const payable = plan.channels.length > 0;
  return (
    <Card withBorder radius="lg" padding="lg" className="premium-plan" data-best={best || undefined}>
      <Group justify="space-between" align="flex-start" mb={4}>
        <Text fw={600}>{plan.name}</Text>
        {best && (
          <Badge variant="light" color="teal" size="sm">
            Best value
          </Badge>
        )}
      </Group>
      <Group gap={6} align="baseline">
        <Text fz={28} fw={700} lh={1.1}>
          {formatUsd(plan.priceUsd)}
        </Text>
        <Text size="sm" c="dimmed">
          {periodLabel(plan.interval)}
        </Text>
      </Group>
      <Text size="xs" c="dimmed" mb="sm">
        Charged as {formatUgx(plan.priceUgx)}
      </Text>
      {plan.description && (
        <Text size="sm" c="dimmed" mb="md" style={{ flex: 1 }}>
          {plan.description}
        </Text>
      )}
      {payable ? (
        <Button fullWidth mt="auto" variant={best ? "filled" : "light"} loading={busy} onClick={onChoose}>
          Choose {plan.name}
        </Button>
      ) : (
        <Text size="xs" c="orange" mt="auto">
          Too large for a single Mobile Money or card payment right now.
        </Text>
      )}
      <Text size="xs" c="dimmed" mt="xs">
        {plan.channels.includes("card") && plan.channels.includes("mobile_money")
          ? "Mobile Money or Visa/Mastercard"
          : plan.channels.includes("mobile_money")
            ? "Mobile Money"
            : plan.channels.includes("card")
              ? "Visa/Mastercard"
              : ""}
      </Text>
    </Card>
  );
}

export function PlanPicker() {
  const status = usePremium((s) => s.status);
  const [plans, setPlans] = useState<PremiumPlans | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [signIn, setSignIn] = useState(false);
  const [pending, setPending] = useState<string | null>(null);
  const [busyPlan, setBusyPlan] = useState<string | null>(null);
  const [checkout, setCheckout] = useState<CheckoutInfo | null>(null);
  const closeCheckout = useCallback(() => setCheckout(null), []);

  async function loadPlans() {
    setError(null);
    const r = await commands.premiumPlans();
    if (r.status === "ok") setPlans(r.data);
    else setError(errorMessage(r.error));
  }

  useEffect(() => {
    void loadPlans();
  }, []);

  async function startCheckout(code: string) {
    setBusyPlan(code);
    const r = await commands.premiumStartCheckout(code);
    setBusyPlan(null);
    if (r.status !== "ok") {
      notifyError("Couldn't open the checkout", r.error);
      // E.g. the session ended on the server: show the signed-out state.
      void usePremium.getState().refresh();
      return;
    }
    setCheckout(r.data);
    await openUrl(r.data.url);
  }

  function choose(code: string) {
    if (status.email) {
      void startCheckout(code);
    } else {
      setPending(code);
      setSignIn(true);
    }
  }

  // The best value is the yearly plan, when there's also a monthly one.
  const best = plans?.plans.some((p) => p.interval === "month") ? plans.plans.find((p) => p.interval === "year")?.code : undefined;

  return (
    <Stack gap="md">
      {error ? (
        <Card withBorder radius="lg" padding="lg">
          <Text size="sm" mb="sm">
            Couldn't load the plans: {error}
          </Text>
          <Button size="xs" variant="light" onClick={() => void loadPlans()}>
            Try again
          </Button>
        </Card>
      ) : !plans ? (
        <SimpleGrid cols={{ base: 1, sm: 3 }}>
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} h={220} radius="lg" />
          ))}
        </SimpleGrid>
      ) : (
        <SimpleGrid cols={{ base: 1, sm: Math.min(plans.plans.length, 3) }}>
          {plans.plans.map((plan) => (
            <PlanCard key={plan.code} plan={plan} best={plan.code === best} busy={busyPlan === plan.code} onChoose={() => choose(plan.code)} />
          ))}
        </SimpleGrid>
      )}

      <Text size="sm" c="dimmed">
        {status.email ? (
          <>
            Signed in as <b>{status.email}</b>.
          </>
        ) : (
          <>
            Already paid on another computer?{" "}
            <Anchor component="button" size="sm" onClick={() => setSignIn(true)}>
              Sign in to restore it
            </Anchor>
            .
          </>
        )}{" "}
        Monthly and yearly plans don't renew by themselves; we'll email you before they end.
      </Text>

      <SignInDialog
        opened={signIn}
        onClose={() => {
          setSignIn(false);
          setPending(null);
        }}
        onSignedIn={(s) => {
          // Go on to pay for the chosen plan, unless signing in showed the
          // account already owns Premium for good (bought on another computer).
          const code = pending;
          setPending(null);
          if (code && s.access !== "lifetime") void startCheckout(code);
        }}
      />
      <CheckoutDialog checkout={checkout} onClose={closeCheckout} />
    </Stack>
  );
}
