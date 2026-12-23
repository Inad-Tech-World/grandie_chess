// Sign in with an email and a 6-digit code (no password). Needed to pay, and
// to restore a purchase on another computer.

import { useEffect, useState } from "react";
import { Anchor, Button, Group, Modal, PinInput, Stack, Text, TextInput } from "@mantine/core";
import { commands, type PremiumStatus } from "../bindings";
import { errorMessage } from "../lib/api";
import { usePremium } from "./store";

const EMAIL = /^[^@\s]+@[^@\s]+\.[^@\s]+$/;

export function SignInDialog({
  opened,
  onClose,
  onSignedIn,
}: {
  opened: boolean;
  onClose: () => void;
  onSignedIn?: (status: PremiumStatus) => void;
}) {
  const [step, setStep] = useState<"email" | "code">("email");
  const [email, setEmail] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!opened) return;
    setStep("email");
    setCode("");
    setError(null);
  }, [opened]);

  async function sendCode() {
    const value = email.trim();
    if (!EMAIL.test(value)) {
      setError("Enter a valid email address.");
      return;
    }
    setBusy(true);
    setError(null);
    const r = await commands.premiumRequestCode(value);
    setBusy(false);
    if (r.status === "ok") {
      setStep("code");
      setCode("");
    } else {
      setError(errorMessage(r.error));
    }
  }

  async function verify(value = code) {
    if (value.length !== 6) return;
    setBusy(true);
    setError(null);
    const r = await commands.premiumVerifyCode(email.trim(), value);
    setBusy(false);
    if (r.status === "ok") {
      usePremium.getState().set(r.data);
      onSignedIn?.(r.data);
      onClose();
    } else {
      setError(errorMessage(r.error));
      setCode("");
    }
  }

  return (
    <Modal opened={opened} onClose={onClose} title="Sign in" centered radius="lg">
      {step === "email" ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void sendCode();
          }}
        >
          <Stack>
            <Text size="sm" c="dimmed">
              We'll email you a 6-digit code — there's no password. Use the same email on every computer to keep your plan.
            </Text>
            <TextInput
              label="Email"
              type="email"
              autoComplete="email"
              data-autofocus
              value={email}
              onChange={(e) => setEmail(e.currentTarget.value)}
              error={error}
            />
            <Button type="submit" loading={busy}>
              Email me a code
            </Button>
          </Stack>
        </form>
      ) : (
        <Stack>
          <Text size="sm">
            Enter the code we sent to <b>{email.trim()}</b>. It works for 10 minutes.
          </Text>
          <Group justify="center">
            <PinInput
              length={6}
              type="number"
              oneTimeCode
              autoFocus
              value={code}
              onChange={setCode}
              onComplete={(v) => void verify(v)}
              error={!!error}
              aria-label="Sign-in code"
            />
          </Group>
          {error && (
            <Text size="sm" c="red" role="alert">
              {error}
            </Text>
          )}
          <Button loading={busy} disabled={code.length !== 6} onClick={() => void verify()}>
            Sign in
          </Button>
          <Group justify="space-between">
            <Anchor component="button" size="sm" onClick={() => setStep("email")}>
              Use another email
            </Anchor>
            <Anchor component="button" size="sm" onClick={() => void sendCode()} disabled={busy}>
              Send a new code
            </Anchor>
          </Group>
        </Stack>
      )}
    </Modal>
  );
}
