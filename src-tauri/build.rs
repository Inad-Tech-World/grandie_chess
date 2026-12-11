fn main() {
    let mut attributes = tauri_build::Attributes::new();
    // On Windows, tauri-build puts the application manifest in a resource that
    // is linked into the app binary only. Test programs then start without
    // Common Controls v6 and Windows refuses to load them
    // (STATUS_ENTRYPOINT_NOT_FOUND, for TaskDialogIndirect). Embedding the same
    // manifest with the linker instead covers the app and the tests alike.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        attributes = attributes.windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        embed_windows_manifest(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml"));
    }
    embed_secret("GRANDIE_LICHESS_TOKEN", ".lichess-token", "lip_", b"grandie-chess:explorer");
    embed_secret("GRANDIE_OPENROUTER_KEY", ".openrouter-key", "sk-or-", b"grandie-chess:coach");
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}

/// Builds in a secret the app uses when the user hasn't saved their own:
/// - the Lichess token for the opening explorer (GRANDIE_LICHESS_TOKEN, or
///   the untracked file src-tauri/.lichess-token);
/// - the OpenRouter key for the AI coach (GRANDIE_OPENROUTER_KEY, or
///   src-tauri/.openrouter-key).
///
/// Release builds get them from Actions secrets, local builds from the
/// files; neither is ever committed. Each is stored scrambled with a key
/// that src/secrets.rs shares, so the binary doesn't contain it as plain
/// text. Without one, the app asks users for their own.
fn embed_secret(env: &str, file: &str, prefix: &str, scramble: &[u8]) {
    println!("cargo:rerun-if-env-changed={env}");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    // Only watch the file if it exists: Cargo reruns the script on every
    // build for a missing one. (After creating it, `touch build.rs`.)
    if file.exists() {
        println!("cargo:rerun-if-changed={}", file.display());
    }
    let secret =
        std::env::var(env).ok().or_else(|| std::fs::read_to_string(&file).ok()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let Some(secret) = secret else { return };
    if !secret.starts_with(prefix) || secret.contains(char::is_whitespace) {
        println!("cargo:warning={env} doesn't look right (it should start with {prefix}); not built in");
        return;
    }
    let hex: String = secret.bytes().zip(scramble.iter().cycle()).map(|(b, k)| format!("{:02x}", b ^ k)).collect();
    println!("cargo:rustc-env={env}_X={hex}");
}

/// Embeds `manifest` in every program this package links (the app and its tests).
fn embed_windows_manifest(manifest: &std::path::Path) {
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}
