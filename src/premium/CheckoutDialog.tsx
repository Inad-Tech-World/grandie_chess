// While the customer pays in the browser: checks the checkout every few
// seconds and unlocks the app as soon as it's paid.
//
// The "payment received" message is an app-wide notification, not part of
// this dialog: unlocking replaces the paywall that holds the dialog.

import { useCallback, useEffect, useRef, useState } from "react";
import { Button, Group, Loader, Modal, Stack, Text } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { openUrl } from "@tauri-apps/plugin-opener";
import { commands, type CheckoutInfo } from "../bindings";
import { errorMessage } from "../lib/api";
import { usePremium } from "./store";

const POLL_MS = 4000;

export function CheckoutDialog({ checkout, onClose }: { checkout: CheckoutInfo | null; onClose: () => void }) {
  const [status, setStatus] = useState("open");
  const [error, setError] = useState<string | null>(null);
  const [checking, setChecking] = useState(false);
  const busy = useRef(false);

  const check = useCallback(async () => {
    if (!checkout || busy.current) return;
    busy.current = true;
    setChecking(true);
    const r = await commands.premiumCheckoutStatus(checkout.id);
    busy.current = false;
    setChecking(false);
    if (r.status !== "ok") {
      setError(errorMessage(r.error));
      return;
    }
    setError(null);
    setStatus(r.data.status);
    if (r.data.status === "paid") {
      notifications.show({
        color: "teal",
        title: "Payment received — thank you!",
        message: "Study and Books are unlocked. We've emailed you a receipt.",
        autoClose: 8000,
      });
      onClose();
    }
    if (r.data.premium) usePremium.getState().set(r.data.premium);
  }, [checkout, onClose]);

  useEffect(() => {
    setStatus("open");
    setError(null);
  }, [checkout]);

  useEffect(() => {
    if (!checkout || status === "expired") return;
    const timer = setInterval(() => void check(), POLL_MS);
    return () => clearInterval(timer);
  }, [checkout, status, check]);

  return (
    <Modal opened={!!checkout} onClose={onClose} title="Finish paying in your browser" centered radius="lg" closeOnClickOutside={false}>
      {status === "expired" ? (
        <Stack>
          <Text size="sm">This checkout has expired. Close this and choose a plan again.</Text>
          <Button onClick={onClose}>Close</Button>
        </Stack>
      ) : (
        <Stack>
          <Group gap="sm" wrap="nowrap" align="flex-start">
            <Loader size="sm" mt={2} />
            <Text size="sm">
              The payment page is open in your browser. Pay with Mobile Money or a card there — this window updates by itself when the payment
              goes through.
            </Text>
          </Group>
          {status === "failed" && (
            <Text size="sm" c="orange">
              The last payment didn't go through and you haven't been charged. You can try again on the payment page.
            </Text>
          )}
          {error && (
            <Text size="sm" c="red" role="alert">
              {error}
            </Text>
          )}
          <Group justify="space-between" mt="xs">
            <Button variant="subtle" onClick={onClose}>
              Cancel
            </Button>
            <Group gap="xs">
              <Button variant="default" onClick={() => checkout && void openUrl(checkout.url)}>
                Open payment page
              </Button>
              <Button loading={checking} onClick={() => void check()}>
                I've paid
              </Button>
            </Group>
          </Group>
        </Stack>
      )}
    </Modal>
  );
}
