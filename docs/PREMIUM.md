# Grandie Chess Premium

Study and Books need a free trial or a paid plan. Everything else stays free. Plans are sold through Nekepay, our payment server (separate repository), which takes Mobile Money and cards.

## How it works

- **Trial.** On first launch the app registers the computer with Nekepay, which starts a 3-day trial. The computer is identified by a SHA-256 of its own id (IOPlatformUUID on macOS, MachineGuid on Windows), so reinstalling doesn't restart the trial.
- **Paying.** The user signs in with their email and a 6-digit code, chooses a plan, and the app opens Nekepay's checkout page in the browser. The app polls until the payment goes through, then unlocks.
- **Prices** come from Nekepay (`premium_plans`), so they change without an app update.
- **Offline.** Nekepay signs a licence with Ed25519 and the app checks it with the public key built into it, so it works offline until the licence's expiry. The licence covers the end of the paid period plus 3 days; for Ownership, a year that's renewed whenever the app is online.
- **Other computers.** Signing in with the same email on another computer restores the purchase, up to 3 computers per account.
- **Monthly and yearly plans don't renew by themselves.** Each payment adds time, and Nekepay emails before it runs out.

## Code

| Where | What |
|---|---|
| `src-tauri/src/premium/` | Config, device id, licence check, Nekepay client, `premium.json` store, and the `Premium` state |
| `src-tauri/src/commands/premium.rs` | `premium_*` commands, and the refresh at start-up and every 6 hours |
| `src-tauri/src/lib.rs` (`invoke_handler`) | Refuses every `study_*`, `pattern*_`, `woodpecker_*`, `flash_*`, `structure_*` and `book*_` command when the licence doesn't allow it (`ErrorKind::PremiumRequired`) |
| `src/premium/` | Store, `PremiumGate` (wraps Study and Books in `Shell.tsx`), paywall, plan picker, sign-in and checkout dialogs, badge, Settings card |
| `src/dev/mocks/premium.ts` | The mock for browser tests: off by default; set `window.__MOCK_PREMIUM__` to switch it on |

`premium.json` in the app data folder holds the device token, session token and last licence. It isn't in the Keychain, because ad-hoc-signed builds would ask for Keychain access after every update. The tokens only work for that computer, and the licence is signed, so copying or editing the file gains nothing.

## Before a release

Premium is **off** until a build has Nekepay's public key: every feature is free, as before. To switch it on:

1. Deploy Nekepay (its `docs/deploy-contabo.md`) and run `bin/rails nekepay:keys:public` on it.
2. In `src-tauri/src/premium/config.rs`, set `PUBLIC_KEY` to that key, and check `BASE_URL` (`https://nekepay.ikondesoft.com`). Or build with the environment variables `GRANDIE_NEKEPAY_PUBKEY` and `GRANDIE_NEKEPAY_URL`.
3. Build and release as usual.

Grandie Chess is GPL-3.0, and every release ships its source. Anyone can rebuild it without the check, so Premium stops casual use, not a determined person.

## Developing

Against a local Nekepay (debug builds only):

```sh
GRANDIE_NEKEPAY_URL=http://localhost:3000 GRANDIE_NEKEPAY_PUBKEY=<bin/rails nekepay:keys:public> pnpm tauri dev
```

`GRANDIE_PREMIUM=1` unlocks everything without Nekepay. Nekepay's checkout pages have a **Simulate success** button in development.

Tests: `cargo test premium` (unit), `cargo test --test premium_local` (client against a local server), `pnpm test` (store helpers) and `pnpm e2e tests/e2e/premium.spec.ts` (paywall, sign-in, paying, trial badge).
