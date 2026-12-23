//! Licences: JSON signed by Nekepay with Ed25519, checked here offline.
//!
//! Format: base64url(json) "." base64url(signature over the first part).

use base64::Engine as _;
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicensePayload {
    pub v: u32,
    /// Product slug.
    pub prd: String,
    /// The device hash this licence was issued to.
    pub dev: String,
    /// Customer id, when signed in.
    #[serde(default)]
    pub sub: Option<String>,
    /// trial, active, lifetime or expired.
    pub st: String,
    #[serde(default)]
    pub plan: Option<String>,
    /// Feature keys this licence unlocks.
    #[serde(default)]
    pub ft: Vec<String>,
    /// When the trial or paid period ends (unix seconds); none for lifetime.
    #[serde(default)]
    pub end: Option<i64>,
    /// When this token stops being valid (unix seconds).
    pub exp: i64,
    pub iat: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LicenseError {
    #[error("the licence is malformed")]
    Malformed,
    #[error("the licence signature doesn't match")]
    BadSignature,
    #[error("the licence is for another product")]
    WrongProduct,
    #[error("the licence is for another computer")]
    WrongDevice,
}

/// Check a licence's signature and that it was issued for this product and
/// computer. Expiry is checked when it's used ([`LicensePayload::allows`]).
pub fn verify(token: &str, public_key: &[u8; 32], product: &str, device_hash: &str) -> Result<LicensePayload, LicenseError> {
    let (body, signature) = token.split_once('.').ok_or(LicenseError::Malformed)?;
    let decode = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(s).map_err(|_| LicenseError::Malformed);
    let signature = decode(signature)?;
    UnparsedPublicKey::new(&ED25519, public_key).verify(body.as_bytes(), &signature).map_err(|_| LicenseError::BadSignature)?;
    let payload: LicensePayload = serde_json::from_slice(&decode(body)?).map_err(|_| LicenseError::Malformed)?;
    if payload.prd != product {
        return Err(LicenseError::WrongProduct);
    }
    if payload.dev != device_hash {
        return Err(LicenseError::WrongDevice);
    }
    Ok(payload)
}

impl LicensePayload {
    pub fn current(&self, now: i64) -> bool {
        self.exp > now
    }

    pub fn allows(&self, feature: &str, now: i64) -> bool {
        self.current(now) && self.st != "expired" && self.ft.iter().any(|f| f == feature)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    /// A key pair and a signer, as Nekepay would sign.
    pub(crate) fn signer() -> (Ed25519KeyPair, [u8; 32]) {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let public: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
        (pair, public)
    }

    pub(crate) fn sign(pair: &Ed25519KeyPair, payload: &serde_json::Value) -> String {
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let body = engine.encode(serde_json::to_vec(payload).unwrap());
        let signature = engine.encode(pair.sign(body.as_bytes()).as_ref());
        format!("{body}.{signature}")
    }

    pub(crate) fn payload(st: &str, exp: i64) -> serde_json::Value {
        serde_json::json!({"v": 1, "prd": "grandies-chess", "dev": "dev1", "sub": null, "st": st,
                           "plan": null, "ft": ["study", "books"], "end": exp, "exp": exp, "iat": 0})
    }

    #[test]
    fn accepts_a_signed_licence_for_this_device() {
        let (pair, public) = signer();
        let license = verify(&sign(&pair, &payload("trial", 100)), &public, "grandies-chess", "dev1").unwrap();
        assert_eq!(license.st, "trial");
        assert!(license.allows("study", 99));
        assert!(!license.allows("study", 100), "expired at exp");
        assert!(!license.allows("masters", 50), "not a feature it grants");
    }

    #[test]
    fn rejects_tampering_other_keys_products_and_devices() {
        let (pair, public) = signer();
        let token = sign(&pair, &payload("trial", 100));
        let (_, other_public) = signer();
        assert_eq!(verify(&token, &other_public, "grandies-chess", "dev1"), Err(LicenseError::BadSignature));

        let (body, sig) = token.split_once('.').unwrap();
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut json: serde_json::Value = serde_json::from_slice(&engine.decode(body).unwrap()).unwrap();
        json["st"] = "lifetime".into();
        let forged = format!("{}.{sig}", engine.encode(serde_json::to_vec(&json).unwrap()));
        assert_eq!(verify(&forged, &public, "grandies-chess", "dev1"), Err(LicenseError::BadSignature));

        assert_eq!(verify(&token, &public, "other", "dev1"), Err(LicenseError::WrongProduct));
        assert_eq!(verify(&token, &public, "grandies-chess", "dev2"), Err(LicenseError::WrongDevice));
        assert_eq!(verify("nonsense", &public, "grandies-chess", "dev1"), Err(LicenseError::Malformed));
    }

    #[test]
    fn expired_status_grants_nothing() {
        let (pair, public) = signer();
        let license = verify(&sign(&pair, &payload("expired", 100)), &public, "grandies-chess", "dev1").unwrap();
        assert!(!license.allows("study", 10));
    }
}
