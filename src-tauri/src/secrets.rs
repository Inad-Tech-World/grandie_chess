//! Secrets kept in the system credential store (never in settings.json): the
//! Keychain on macOS, Credential Manager on Windows. Every call blocks, so
//! commands run them on the blocking pool.

use crate::error::{Error, Result};

const SERVICE: &str = "com.grandie.chess";

/// A kind of secret: its credential-store entry and how to check a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secret {
    LichessToken,
    OpenRouterKey,
}

impl Secret {
    fn entry_name(self) -> &'static str {
        match self {
            Secret::LichessToken => "lichess-api-token",
            Secret::OpenRouterKey => "openrouter-api-key",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Secret::LichessToken => "Lichess token",
            Secret::OpenRouterKey => "OpenRouter key",
        }
    }

    /// Reject values that can't be right, with a message for the user.
    pub fn validate(self, value: &str) -> Result<()> {
        if value.contains(char::is_whitespace) {
            return Err(Error::other(format!("The {} can't contain spaces.", self.label())));
        }
        match self {
            Secret::LichessToken if !value.starts_with("lip_") || value.len() < 12 => {
                Err(Error::other("That doesn't look like a Lichess API token (they start with lip_)."))
            }
            Secret::OpenRouterKey if !value.starts_with("sk-or-") || value.len() < 20 => {
                Err(Error::other("That doesn't look like an OpenRouter key (they start with sk-or-)."))
            }
            _ => Ok(()),
        }
    }
}

fn entry(secret: Secret) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, secret.entry_name()).map_err(|e| Error::other(format!("the credential store is unavailable: {e}")))
}

pub fn get(secret: Secret) -> Result<Option<String>> {
    match entry(secret)?.get_password() {
        Ok(t) => Ok(Some(t)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(Error::other(format!("could not read the {}: {e}", secret.label()))),
    }
}

/// Store the value, or remove it when `value` is empty.
pub fn set(secret: Secret, value: &str) -> Result<()> {
    let e = entry(secret)?;
    if value.is_empty() {
        return match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(Error::other(format!("could not remove the {}: {err}", secret.label()))),
        };
    }
    secret.validate(value)?;
    e.set_password(value).map_err(|err| Error::other(format!("could not save the {}: {err}", secret.label())))
}

/// Scramble keys for the secrets built into the app (build.rs uses the same
/// ones). Scrambling stops casual scraping of the binary, not a determined
/// person.
const LICHESS_SCRAMBLE: &[u8] = b"grandie-chess:explorer";
const OPENROUTER_SCRAMBLE: &[u8] = b"grandie-chess:coach";

fn unscramble(hex: &str, scramble: &[u8], prefix: &str) -> Option<String> {
    let bytes: Option<Vec<u8>> =
        (0..hex.len()).step_by(2).map(|i| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    let plain: Vec<u8> = bytes?.iter().zip(scramble.iter().cycle()).map(|(b, k)| b ^ k).collect();
    String::from_utf8(plain).ok().filter(|t| t.starts_with(prefix))
}

/// The Lichess token built into this copy of the app, if it was built with
/// one (GRANDIE_LICHESS_TOKEN or src-tauri/.lichess-token, see build.rs).
pub fn built_in_lichess_token() -> Option<String> {
    unscramble(option_env!("GRANDIE_LICHESS_TOKEN_X")?, LICHESS_SCRAMBLE, "lip_")
}

/// The OpenRouter key built into this copy of the app, if it was built with
/// one (GRANDIE_OPENROUTER_KEY or src-tauri/.openrouter-key, see build.rs).
pub fn built_in_openrouter_key() -> Option<String> {
    unscramble(option_env!("GRANDIE_OPENROUTER_KEY_X")?, OPENROUTER_SCRAMBLE, "sk-or-")
}

/// Where a secret in use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    /// The user saved their own in Settings.
    Own,
    /// The one built into the app, shared by everyone using it.
    BuiltIn,
}

/// The user's own value if they saved one, or else the built-in one. A
/// credential store that can't be read falls back to the built-in one too.
fn own_or_built_in(own: Result<Option<String>>, built_in: Option<String>) -> Option<(String, TokenSource)> {
    match own {
        Ok(Some(t)) => return Some((t, TokenSource::Own)),
        Ok(None) => {}
        Err(e) => log::warn!("{e}; using the built-in one"),
    }
    built_in.map(|t| (t, TokenSource::BuiltIn))
}

/// The Lichess token for the opening explorer.
pub fn lichess_token() -> Option<(String, TokenSource)> {
    own_or_built_in(get(Secret::LichessToken), built_in_lichess_token())
}

/// The OpenRouter key for the AI coach.
pub fn openrouter_key() -> Option<(String, TokenSource)> {
    own_or_built_in(get(Secret::OpenRouterKey), built_in_openrouter_key())
}

/// Whether the user saved their own Lichess token.
pub fn has_own_lichess_token() -> Result<bool> {
    Ok(get(Secret::LichessToken)?.is_some())
}

/// Store the token, or remove it when `token` is empty.
pub fn set_lichess_token(token: &str) -> Result<()> {
    set(Secret::LichessToken, token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_values_without_touching_the_store() {
        assert!(Secret::LichessToken.validate("lip_abcdefghijkl").is_ok());
        assert!(Secret::LichessToken.validate("abc").is_err());
        assert!(Secret::OpenRouterKey.validate("sk-or-v1-0123456789abcdef").is_ok());
        assert!(Secret::OpenRouterKey.validate("sk-ant-0123456789abcdefgh").is_err());
        assert!(Secret::OpenRouterKey.validate("sk-or-v1-0123 456789abcdef").is_err());
    }

    #[test]
    fn unscrambles_what_the_build_script_scrambles() {
        for (secret, scramble, prefix, plain_prefix_hex) in [
            ("lip_abcdefghijklmnopqrstuvwxyz0123", LICHESS_SCRAMBLE, "lip_", "6c69705f"),
            ("sk-or-v1-0123456789abcdef0123456789abcdef", OPENROUTER_SCRAMBLE, "sk-or-", "736b2d6f722d"),
        ] {
            let hex: String = secret.bytes().zip(scramble.iter().cycle()).map(|(b, k)| format!("{:02x}", b ^ k)).collect();
            assert!(!hex.contains(plain_prefix_hex), "no plain prefix in the scrambled form");
            assert_eq!(unscramble(&hex, scramble, prefix).as_deref(), Some(secret));
        }
        assert_eq!(unscramble("zz", LICHESS_SCRAMBLE, "lip_"), None);
        assert_eq!(unscramble("00", LICHESS_SCRAMBLE, "lip_"), None);
        // A key scrambled for one use doesn't unscramble as the other.
        let hex: String = "lip_abcdefghijkl".bytes().zip(LICHESS_SCRAMBLE.iter().cycle()).map(|(b, k)| format!("{:02x}", b ^ k)).collect();
        assert_eq!(unscramble(&hex, OPENROUTER_SCRAMBLE, "sk-or-"), None);
    }

    #[test]
    fn the_users_own_secret_wins_over_the_built_in_one() {
        let built_in = || Some("built-in".to_string());
        assert_eq!(own_or_built_in(Ok(Some("mine".into())), built_in()), Some(("mine".into(), TokenSource::Own)));
        assert_eq!(own_or_built_in(Ok(None), built_in()), Some(("built-in".into(), TokenSource::BuiltIn)));
        assert_eq!(own_or_built_in(Err(Error::other("locked")), built_in()), Some(("built-in".into(), TokenSource::BuiltIn)));
        assert_eq!(own_or_built_in(Ok(None), None), None);
    }
}
