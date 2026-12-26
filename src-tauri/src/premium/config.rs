//! Where Nekepay is and how to check its licences. Both values are public;
//! only Nekepay holds the private key that signs licences.

use base64::Engine as _;

/// This product's slug in Nekepay.
pub const PRODUCT: &str = "grandies-chess";

/// Nekepay's address. Builds can point elsewhere with GRANDIE_NEKEPAY_URL.
const BASE_URL: &str = match option_env!("GRANDIE_NEKEPAY_URL") {
    Some(url) => url,
    None => "https://nekepay.ikondesoft.com",
};

/// Nekepay's licence-signing public key (base64url, 32 bytes): what
/// `bin/rails nekepay:keys:public` prints on the production server. Builds
/// can set it with GRANDIE_NEKEPAY_PUBKEY.
///
/// Empty means premium is off in this build: every feature is free, as it
/// was before Nekepay. Gating starts once a key is set.
///
/// The key below is the production key, made on 2026-12-26.
const PUBLIC_KEY: &str = match option_env!("GRANDIE_NEKEPAY_PUBKEY") {
    Some(key) => key,
    None => "J708eROZuow3RGXZfcdTiyxpuI0SPEtjnR7ahsFXzeY",
};

#[derive(Debug, Clone)]
pub struct Config {
    pub base_url: String,
    /// `None`: premium is off in this build.
    pub public_key: Option<[u8; 32]>,
    pub product: String,
    /// Debug builds only (GRANDIE_PREMIUM=1): every feature unlocked.
    pub unlock_all: bool,
}

impl Config {
    /// The built-in values. Debug builds can override them at run time with
    /// the same environment variables, plus GRANDIE_PREMIUM=1.
    pub fn from_env() -> Config {
        let runtime = |name: &str| std::env::var(name).ok().filter(|v| cfg!(debug_assertions) && !v.trim().is_empty());
        let base_url = runtime("GRANDIE_NEKEPAY_URL").unwrap_or_else(|| BASE_URL.to_string());
        let key = runtime("GRANDIE_NEKEPAY_PUBKEY").unwrap_or_else(|| PUBLIC_KEY.to_string());
        let config = Config {
            base_url: base_url.trim_end_matches('/').to_string(),
            public_key: decode_key(&key),
            product: PRODUCT.to_string(),
            unlock_all: runtime("GRANDIE_PREMIUM").as_deref() == Some("1"),
        };
        if !key.trim().is_empty() && config.public_key.is_none() {
            log::error!("the Nekepay public key isn't 32 bytes of base64url; premium is off");
        }
        config
    }

    pub fn enabled(&self) -> bool {
        self.public_key.is_some()
    }
}

/// A base64url (no padding) Ed25519 public key.
pub fn decode_key(text: &str) -> Option<[u8; 32]> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text.trim()).ok()?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_only_32_byte_keys() {
        assert!(decode_key("3WWaBSfnPWSfF7IPRP5nh_O50aEYzz-Voc5nNX0RMiM").is_some());
        assert!(decode_key("").is_none());
        assert!(decode_key("c2hvcnQ").is_none());
        assert!(decode_key("not base64!").is_none());
    }
}
