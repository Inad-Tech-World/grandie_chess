# Releasing Grandie Chess

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when you push a version tag. Two jobs build in parallel and add their files to the same **draft** GitHub release:

- `release-macos`: the universal app (Apple Silicon and Intel) and DMG.
- `release-windows`: the 64-bit Windows installer (NSIS), with the official lc0 `onnx-dml` build fetched by `engine/fetch-lc0-windows.ps1`.

A `check-release` job then fails if the two jobs ended up in different drafts or if `latest.json` is missing either platform. Otherwise the `publish` job (`.github/workflows/publish-r2.yml`) puts the release on **https://downloads.ikondesoft.com/grandie-chess/**, a Cloudflare R2 bucket, and publishes the GitHub release. There is no manual step: once the workflow is green, the new version is what the website's buttons download and what installed copies update to.

Downloads and updates come from R2, not from GitHub, so they keep working with the repository private.

## One-time setup

### 1. Updater signing key (required)

The in-app updater only installs updates signed with the project's key. The key pair was generated with:

```sh
pnpm tauri signer generate --ci -w ~/.tauri/grandie-chess.key
```

- `~/.tauri/grandie-chess.key` is the **private** key. Never commit it; keep a backup somewhere safe. If it is lost, existing installs can't be updated automatically.
- The public key is in `src-tauri/tauri.conf.json` under `plugins.updater.pubkey`.

Add the private key to the repository's Actions secrets (Settings → Secrets and variables → Actions):

| Secret | Value |
|---|---|
| `TAURI_SIGNING_PRIVATE_KEY` | the contents of `~/.tauri/grandie-chess.key` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | leave empty (the key was generated without a password) |

With the GitHub CLI: `gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/grandie-chess.key`.

### 2. Apple Developer ID (optional, recommended for public releases)

Without it, builds are **ad-hoc signed**: they run, but on first launch macOS asks the user to approve the app in System Settings → Privacy & Security. With a Developer ID and notarisation, the app opens without any warning.

Once you have an Apple Developer Program membership:

1. Create a **Developer ID Application** certificate and export it from Keychain Access as a `.p12` with a password.
2. Create an **App Store Connect API key** (Users and Access → Integrations → Keys) with the Developer role, and download the `.p8` file.
3. Add these Actions secrets:

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | `base64 -i certificate.p12` output |
| `APPLE_CERTIFICATE_PASSWORD` | the `.p12` password |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_API_ISSUER` | the issuer ID shown above the keys list |
| `APPLE_API_KEY` | the key ID |
| `APPLE_API_KEY_P8` | the contents of the `.p8` file |

The release workflow detects these and switches from ad-hoc signing to Developer ID signing plus notarisation. Tauri signs the bundled `lc0` helper too, with the hardened runtime.

To sign locally instead, export the same variables (with `APPLE_API_KEY_PATH` pointing to the `.p8` file) before `pnpm tauri build`.

### 3. Windows code signing (optional, not set up yet)

Windows builds are currently **unsigned**. They install and run, but SmartScreen may show "Windows protected your PC" until the user chooses **More info → Run anyway**, and each new release starts again without SmartScreen reputation. The updater doesn't depend on code signing: it checks the Tauri signature (`.sig`) made with the key from step 1.

To remove the warning, sign with an Authenticode certificate, for example through Azure Trusted Signing or an OV/EV certificate, using Tauri's `bundle.windows.signCommand` in `src-tauri/tauri.windows.conf.json` and adding the credentials as Actions secrets.

### 4. Built-in Lichess token (required)

The opening explorer's Lichess and Masters databases only answer requests with a Lichess API token. Release builds put one into the app so users don't need their own. Add it as an Actions secret:

| Secret | Value |
|---|---|
| `LICHESS_TOKEN` | a Lichess personal API token (`lip_…`, no scopes needed) |

With the GitHub CLI: `gh secret set LICHESS_TOKEN`. The token never goes into the repository; GitHub's secret scanning reports Lichess tokens it finds. In the app it is stored lightly scrambled, which keeps it out of plain-text scans of the binary but doesn't stop a determined person from extracting it; everyone using the app shares its rate limit. If Lichess ever revokes it, the explorer asks users to add their own token, and a new one only needs the secret updated and a new release. Without the secret (or with one that isn't a `lip_…` token), the `check-version` job stops the release before anything is built.

### 5. Built-in OpenRouter key (required)

The AI coach (its own words, answers to questions, voice input, the cloud voice, and reading scanned books and picture diagrams) calls OpenRouter. Release builds put a key into the app so users never have to get one. Add it as an Actions secret:

| Secret | Value |
|---|---|
| `OPENROUTER_API_KEY` | an OpenRouter API key (`sk-or-…`) |

With the GitHub CLI: `gh secret set OPENROUTER_API_KEY`. For local builds, put the key in the untracked file `src-tauri/.openrouter-key` (then `touch src-tauri/build.rs`).

Like the Lichess token, the key never goes into the repository and is stored lightly scrambled in the app. That doesn't stop a determined person from extracting it, and everything every user does with AI is charged to it, so **give the key a credit limit at openrouter.ai** and use a key that nothing else depends on. If it is ever revoked or runs out, the coach says AI is unavailable and falls back to its built-in explanations; a user's own key (Settings → AI coach → Advanced) always takes precedence. Without the secret (or with one that isn't an `sk-or-…` key), the `check-version` job stops the release before anything is built, so a release never asks users for their own key.

### 6. Cloudflare R2 for downloads and updates (required)

Releases are served from the R2 bucket through `downloads.ikondesoft.com`. In the Cloudflare dashboard (the account that holds the `ikondesoft.com` zone):

1. **R2 → Create bucket**, named for example `grandie-releases`.
2. In the bucket, **Settings → Custom Domains → Connect domain**: `downloads.ikondesoft.com`. Cloudflare adds the DNS record and certificate. Leave the `r2.dev` public URL off: the custom domain goes through Cloudflare's cache, the `r2.dev` one is rate-limited.
3. **R2 → Manage API tokens → Create API token** with **Object Read & Write**, limited to that bucket. Note the Access Key ID, the Secret Access Key and the account ID shown with the S3 endpoint (`https://<account id>.r2.cloudflarestorage.com`).
4. Add these Actions secrets:

| Secret | Value |
|---|---|
| `R2_ACCOUNT_ID` | the Cloudflare account ID |
| `R2_BUCKET` | the bucket's name |
| `R2_ACCESS_KEY_ID` | the token's Access Key ID |
| `R2_SECRET_ACCESS_KEY` | the token's Secret Access Key |

Without them, the `check-version` job stops the release before anything is built.

The bucket holds, under `grandie-chess/`:

| Path | What it is | Cached by Cloudflare for |
|---|---|---|
| `latest.json` | the update manifest the app reads, pointing into the version's folder | 5 minutes |
| `latest/Grandie-Chess.dmg`, `latest/Grandie-Chess-Setup.exe` | the website's download buttons | 5 minutes |
| `v<version>/…` | every file of that release, and its `latest.json` | 1 hour |

Publishing an older tag again uploads its folder only; it never moves `latest` back.

## Making a release

With everything committed and pushed on `main`, one command does steps 1 and 2:

```sh
pnpm release 0.4.3
```

It sets the version in all three files and `Cargo.lock`, commits "Release 0.4.3", tags `v0.4.3` and pushes. It refuses a version that is already tagged. Then step 3 happens on its own. By hand, the steps are:

1. Set the new version in `package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`. All three must match, and the tag must be `v` plus that version. Installed copies compare their own version with `latest.json`, so a release that still carries the old version number is never offered to them. The workflow's `check-version` job stops a mismatched tag before anything is built.
2. Refresh the lockfile, commit, then tag and push (here for 0.4.0):

   ```sh
   (cd src-tauri && cargo metadata --format-version 1 > /dev/null)
   git commit -am "Release 0.4.0"
   git tag v0.4.0
   git push origin main v0.4.0
   ```

   Pushed a tag before bumping the version, or need to rebuild a release that failed before it was published? Move the tag to the right commit. The workflow replaces any draft an earlier run left for that tag, and refuses a tag whose release is already published:

   ```sh
   git push origin :refs/tags/v0.4.0
   git tag -f v0.4.0
   git push origin main v0.4.0
   ```

3. The **Release** workflow builds universal lc0, the macOS app and the DMG, and the Windows installer, signs the update bundles, and adds them to one draft release (created first, by the `create-release` job) with:
   - `Grandie.Chess_<version>_universal.dmg` for new installs on macOS
   - `Grandie-Chess.dmg`, the same DMG under a fixed name for the download link
   - `Grandie.Chess_universal.app.tar.gz` and its `.sig` for the macOS updater
   - `Grandie.Chess_<version>_x64-setup.exe` and its `.sig`, the Windows installer, also used by the Windows updater
   - `Grandie-Chess-Setup.exe`, the same installer under a fixed name for the download link
   - `latest.json`, the update manifest for both platforms
   The `publish` job then uploads them to R2, with `latest.json`'s links rewritten to point there, publishes the GitHub release, and checks every public link. Installed copies find the update through
   `https://downloads.ikondesoft.com/grandie-chess/latest.json`
   and offer to install it. Copies older than 0.6.1 still look at GitHub's `releases/latest/download/latest.json`, which works only while the repository is public.

To put an existing release on R2 again (or one that was built before R2), open **Actions → Publish to R2 → Run workflow** and enter its tag.

## Download links

Share these links; they always serve the newest release:

```
https://downloads.ikondesoft.com/grandie-chess/latest/Grandie-Chess.dmg
https://downloads.ikondesoft.com/grandie-chess/latest/Grandie-Chess-Setup.exe
```

A specific version is under its own folder, for example `https://downloads.ikondesoft.com/grandie-chess/v0.6.1/Grandie.Chess_0.6.1_universal.dmg`.

## Building a release locally

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
engine/build-lc0.sh --universal
CI=true TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/grandie-chess.key)" TAURI_SIGNING_PRIVATE_KEY_PASSWORD="" \
  pnpm tauri build --target universal-apple-darwin
```

The DMG is written to `src-tauri/target/universal-apple-darwin/release/bundle/dmg/`. `CI=true` skips arranging the DMG window through Finder, which fails in sessions that can't control Finder (SSH, automation tools).

On Windows (PowerShell):

```powershell
powershell -ExecutionPolicy Bypass -File engine\fetch-lc0-windows.ps1
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content -Raw $HOME\.tauri\grandie-chess.key
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
pnpm tauri build
```

The installer is written to `src-tauri\target\release\bundle\nsis\`. It installs per user (no administrator rights) into `%LOCALAPPDATA%\Grandie Chess`; the app's data lives in `%APPDATA%\com.grandie.chess`.

## Pinned downloads

- **Stockfish** is pinned in `src-tauri/src/engine/install.rs` (`STOCKFISH_VERSION`, the release URL and each asset's size and SHA-256). To move to a new release, take the sizes and `sha256:` digests from `https://api.github.com/repos/official-stockfish/Stockfish/releases/tags/sf_<N>` and update all of them together; the `pins_a_checksummed_asset_for_this_platform` test checks the shape.
- **The masters catalogue** (`src-tauri/resources/masters/players.json`) is regenerated with `python3 scripts/masters-catalog.py`. The legends pack is rebuilt with `scripts/build-legends.py DIR` from a folder of PGN Mentor player files; the `legends_import_once_and_are_all_legal` test checks every game.

## Microphone (macOS)

Voice input records the microphone, so the app needs `NSMicrophoneUsageDescription` (in `src-tauri/Info.plist`, merged by Tauri) and, because the hardened runtime is on, the `com.apple.security.device.audio-input` entitlement (`src-tauri/Entitlements.plist`, referenced from `bundle.macOS.entitlements`). Without the entitlement macOS silently denies the microphone in signed builds.

## Distribution notes

- Grandie Chess is GPL-3.0-or-later; every release must make the matching source available. The GitHub tag does that. The Windows build bundles the official lc0 v0.32.1 binary rather than one built here; its source is the `engine/lc0` submodule, which is pinned to the same tag. When you update the submodule, update the version and hashes in `engine/fetch-lc0-windows.ps1` to match.
- The Windows build also bundles Microsoft's DirectML (`DirectML.dll`), whose licence allows redistributing it in Windows applications but which is not open source. Upstream lc0 ships an `install.cmd` that downloads it instead of including it. If you'd rather not distribute it, drop it from `engine/fetch-lc0-windows.ps1`: lc0 then uses the DirectML in Windows, which is often too old for the `onnx-dml` backend, and the benchmark falls back to the CPU.
- Don't publish to the Mac App Store: its terms conflict with the GPL (lc0, chessground and shakmaty are GPL).
