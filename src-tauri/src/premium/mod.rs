//! Grandie Chess Premium: Study and Books need a free trial or a paid plan,
//! sold through Nekepay (our payment server).
//!
//! * A new computer registers with Nekepay and gets a 3-day trial, tied to
//!   the computer, so reinstalling doesn't restart it.
//! * Nekepay signs a licence (Ed25519) that is checked here offline, so the
//!   app keeps working without internet until the licence's expiry.
//! * Paying needs an account: email plus a 6-digit code, which also restores
//!   a purchase on another computer.
//! * Commands of locked features are refused centrally, in the invoke
//!   handler (see `lib.rs`), with [`crate::error::Error::PremiumRequired`].
//!
//! A build without a Nekepay public key has premium switched off: everything
//! is free, as before.

pub mod client;
pub mod config;
pub mod device;
pub mod license;
pub mod store;

use std::path::PathBuf;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use specta::Type;

use self::client::{ClientError, LicenseResponse, Nekepay};
use self::config::Config;
use self::license::LicensePayload;
use self::store::Stored;
use crate::error::{Error, Result};

/// A feature that needs a trial or a paid plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Feature {
    Study,
    Books,
}

impl Feature {
    pub const ALL: [Feature; 2] = [Feature::Study, Feature::Books];

    /// The key Nekepay uses for it.
    pub fn key(self) -> &'static str {
        match self {
            Feature::Study => "study",
            Feature::Books => "books",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Feature::Study => "Study",
            Feature::Books => "Books",
        }
    }
}

/// The premium feature a command belongs to, if any. Every command of the
/// Study screen (openings, endgames, patterns, style, plans) and the Books
/// screen starts with one of these prefixes.
pub fn feature_for_command(command: &str) -> Option<Feature> {
    const STUDY: [&str; 6] = ["study_", "patterns_", "pattern_", "woodpecker_", "flash_", "structure_"];
    const BOOKS: [&str; 2] = ["book_", "books_"];
    if STUDY.iter().any(|p| command.starts_with(p)) {
        Some(Feature::Study)
    } else if BOOKS.iter().any(|p| command.starts_with(p)) {
        Some(Feature::Books)
    } else {
        None
    }
}

/// What the user has right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Trial,
    Active,
    Lifetime,
    Expired,
    /// Never reached Nekepay yet, so the trial hasn't started.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PremiumStatus {
    /// Premium is switched on in this build. When false everything is free
    /// and the app shows nothing about plans.
    pub enabled: bool,
    pub access: Access,
    /// The paid plan's code (monthly, yearly, lifetime).
    pub plan: Option<String>,
    /// Features usable right now.
    pub features: Vec<Feature>,
    /// When the trial or paid period ends (ISO 8601); none for lifetime.
    pub ends_at: Option<String>,
    /// The signed-in email, if signed in.
    pub email: Option<String>,
    /// The last check with Nekepay failed; this is the saved licence.
    pub offline: bool,
    /// Last successful check with Nekepay (ISO 8601).
    pub checked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PremiumPlans {
    pub product_name: String,
    pub trial_days: u32,
    /// UGX per US dollar used for `price_ugx`.
    pub usd_ugx_rate: String,
    pub plans: Vec<PremiumPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PremiumPlan {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    /// month, year or lifetime.
    pub interval: String,
    /// e.g. "10.0".
    pub price_usd: String,
    pub price_ugx: u32,
    /// Payment methods this plan can be paid with: mobile_money, card.
    pub channels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutInfo {
    pub id: String,
    /// The checkout page, to open in the browser.
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutState {
    /// open, processing, paid, failed or expired.
    pub status: String,
    /// The new status once paid.
    pub premium: Option<PremiumStatus>,
}

struct Inner {
    stored: Stored,
    license: Option<LicensePayload>,
    offline: bool,
}

pub struct Premium {
    config: Config,
    file: PathBuf,
    device_hash: String,
    inner: RwLock<Inner>,
    /// One conversation with Nekepay at a time.
    busy: tokio::sync::Mutex<()>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn iso(seconds: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

fn to_error(e: ClientError) -> Error {
    match e {
        ClientError::Network(e) => Error::Http(e),
        ClientError::Api { message, .. } => Error::Other(message),
        ClientError::Data(message) => Error::other(message),
    }
}

impl Premium {
    /// Load the saved state from `file` (`premium.json`).
    pub fn load(file: PathBuf, config: Config) -> Premium {
        let mut stored = Stored::load(&file);
        let mut device_hash = String::new();
        if config.enabled() {
            let machine = device::machine_id().unwrap_or_else(|| {
                log::warn!("couldn't read this computer's id; using an id for this install");
                stored.install_id.get_or_insert_with(|| hex::encode(rand::random::<[u8; 16]>())).clone()
            });
            device_hash = device::device_hash(&config.product, &machine);
            if stored.install_id.is_some() {
                if let Err(e) = stored.save(&file) {
                    log::warn!("couldn't save {}: {e}", file.display());
                }
            }
        }
        let license = match (&config.public_key, &stored.license) {
            (Some(key), Some(token)) => {
                license::verify(token, key, &config.product, &device_hash).map_err(|e| log::warn!("ignoring the saved licence: {e}")).ok()
            }
            _ => None,
        };
        Premium { config, file, device_hash, inner: RwLock::new(Inner { stored, license, offline: false }), busy: Default::default() }
    }

    /// The hashed id this computer is known by in Nekepay.
    pub fn device_hash(&self) -> &str {
        &self.device_hash
    }

    pub fn enabled(&self) -> bool {
        self.config.enabled()
    }

    fn unlocked(&self) -> bool {
        !self.config.enabled() || self.config.unlock_all
    }

    /// May `feature` be used right now? Checks the saved licence only, so it
    /// is fast and works offline.
    pub fn allows(&self, feature: Feature) -> bool {
        self.unlocked() || self.inner.read().unwrap().license.as_ref().is_some_and(|l| l.allows(feature.key(), now()))
    }

    pub fn status(&self) -> PremiumStatus {
        let inner = self.inner.read().unwrap();
        let email = inner.stored.session_token.as_ref().and(inner.stored.email.clone());
        let checked_at = inner.stored.checked_at.and_then(iso);
        let mut status = PremiumStatus {
            enabled: self.config.enabled(),
            access: Access::Unknown,
            plan: None,
            features: vec![],
            ends_at: None,
            email,
            offline: inner.offline,
            checked_at,
        };
        if self.unlocked() {
            status.access = Access::Lifetime;
            status.features = Feature::ALL.to_vec();
            return status;
        }
        if let Some(license) = &inner.license {
            let now = now();
            status.access = if !license.current(now) {
                Access::Expired
            } else {
                match license.st.as_str() {
                    "trial" => Access::Trial,
                    "active" => Access::Active,
                    "lifetime" => Access::Lifetime,
                    _ => Access::Expired,
                }
            };
            status.features = Feature::ALL.into_iter().filter(|f| license.allows(f.key(), now)).collect();
            if status.access != Access::Expired {
                status.plan = license.plan.clone();
                status.ends_at = license.end.and_then(iso);
            }
        }
        status
    }

    fn api(&self, http: &reqwest::Client) -> Nekepay {
        Nekepay::new(http.clone(), &self.config.base_url, &self.config.product)
    }

    fn tokens(&self) -> (Option<String>, Option<String>) {
        let inner = self.inner.read().unwrap();
        (inner.stored.device_token.clone(), inner.stored.session_token.clone())
    }

    fn require_enabled(&self) -> Result<()> {
        if self.config.enabled() {
            Ok(())
        } else {
            Err(Error::other("Premium isn't switched on in this build of Grandie Chess."))
        }
    }

    /// Take a response's licence: check it, then save it with `edit`'s
    /// changes. A response that says the device isn't signed in drops the
    /// saved session.
    async fn apply(&self, response: &LicenseResponse, edit: impl FnOnce(&mut Stored)) -> Result<()> {
        let key = self.config.public_key.as_ref().ok_or_else(|| Error::other("premium is off"))?;
        let license = license::verify(&response.license, key, &self.config.product, &self.device_hash)
            .map_err(|e| Error::other(format!("The payment server sent a licence that doesn't check out ({e}).")))?;
        let stored = {
            let mut inner = self.inner.write().unwrap();
            edit(&mut inner.stored);
            if response.signed_in {
                if let Some(email) = &response.status.email {
                    inner.stored.email = Some(email.clone());
                }
            } else {
                inner.stored.session_token = None;
                inner.stored.email = None;
            }
            inner.stored.license = Some(response.license.clone());
            inner.stored.trial_ends_at = response.status.trial_ends_at.clone();
            inner.stored.checked_at = Some(now());
            inner.license = Some(license);
            inner.offline = false;
            inner.stored.clone()
        };
        let file = self.file.clone();
        crate::commands::blocking(move || stored.save(&file)).await
    }

    /// Register this computer (again): a new device token, signed out.
    async fn register(&self, api: &Nekepay) -> Result<String> {
        let registered = api.register(&self.device_hash).await.map_err(to_error)?;
        let token = registered.device_token.clone();
        self.apply(&registered.license, |s| {
            s.device_token = Some(registered.device_token);
            s.session_token = None;
            s.email = None;
        })
        .await?;
        Ok(token)
    }

    async fn device_token(&self, api: &Nekepay) -> Result<String> {
        match self.tokens().0 {
            Some(token) => Ok(token),
            None => self.register(api).await,
        }
    }

    /// Ask Nekepay for the current licence (registering on first use). A
    /// network failure isn't an error: the saved licence stays in force and
    /// the status says `offline`.
    pub async fn refresh(&self, http: &reqwest::Client) -> Result<PremiumStatus> {
        if self.unlocked() {
            return Ok(self.status());
        }
        let _one = self.busy.lock().await;
        let api = self.api(http);
        let result = match self.tokens() {
            (Some(token), session) => match api.license(&token, session.as_deref()).await {
                Ok(response) => self.apply(&response, |_| {}).await,
                Err(e) if e.code() == Some("unknown_device") => self.register(&api).await.map(|_| ()),
                Err(e) => Err(to_error(e)),
            },
            (None, _) => self.register(&api).await.map(|_| ()),
        };
        match result {
            Ok(()) => Ok(self.status()),
            Err(Error::Http(e)) => {
                log::info!("couldn't reach Nekepay: {e}");
                self.inner.write().unwrap().offline = true;
                Ok(self.status())
            }
            Err(e) => {
                self.inner.write().unwrap().offline = true;
                Err(e)
            }
        }
    }

    /// Email a sign-in code.
    pub async fn request_code(&self, http: &reqwest::Client, email: &str) -> Result<()> {
        self.require_enabled()?;
        let _one = self.busy.lock().await;
        let api = self.api(http);
        let token = self.device_token(&api).await?;
        match api.request_code(&token, email.trim()).await {
            Err(e) if e.code() == Some("unknown_device") => {
                let token = self.register(&api).await?;
                api.request_code(&token, email.trim()).await.map_err(to_error)
            }
            other => other.map_err(to_error),
        }
    }

    /// Sign in with the emailed code.
    pub async fn verify_code(&self, http: &reqwest::Client, email: &str, code: &str) -> Result<PremiumStatus> {
        self.require_enabled()?;
        let _one = self.busy.lock().await;
        let api = self.api(http);
        let token = self.device_token(&api).await?;
        let signed_in = api.verify_code(&token, email.trim(), code.trim()).await.map_err(to_error)?;
        let (session, email) = (signed_in.session_token.clone(), signed_in.email.clone());
        self.apply(&signed_in.license, |s| {
            s.session_token = Some(session);
            s.email = Some(email);
        })
        .await?;
        Ok(self.status())
    }

    pub async fn sign_out(&self, http: &reqwest::Client) -> Result<PremiumStatus> {
        self.require_enabled()?;
        let _one = self.busy.lock().await;
        let api = self.api(http);
        let (Some(token), session) = self.tokens() else { return Ok(self.status()) };
        match api.sign_out(&token, session.as_deref()).await {
            Ok(response) => self.apply(&response, |_| {}).await?,
            Err(e) if e.code() == Some("unknown_device") => {
                self.register(&api).await?;
            }
            Err(e) => return Err(to_error(e)),
        }
        Ok(self.status())
    }

    /// The plans on sale, with today's prices.
    pub async fn plans(&self, http: &reqwest::Client) -> Result<PremiumPlans> {
        self.require_enabled()?;
        let plans = self.api(http).plans().await.map_err(to_error)?;
        Ok(PremiumPlans {
            product_name: plans.product.name,
            trial_days: plans.product.trial_days,
            usd_ugx_rate: plans.usd_ugx_rate,
            plans: plans
                .plans
                .into_iter()
                .map(|p| PremiumPlan {
                    code: p.code,
                    name: p.name,
                    description: p.description,
                    interval: p.interval,
                    price_usd: p.price_usd,
                    price_ugx: u32::try_from(p.price_ugx).unwrap_or(u32::MAX),
                    channels: p.channels,
                })
                .collect(),
        })
    }

    fn session(&self) -> Result<(String, String)> {
        match self.tokens() {
            (Some(token), Some(session)) => Ok((token, session)),
            _ => Err(Error::other("Sign in with your email first.")),
        }
    }

    /// A signed-in device's session expired on the server: drop it here.
    fn forget_session(&self, e: &ClientError) {
        if e.code() == Some("sign_in_required") || e.code() == Some("unknown_device") {
            let mut inner = self.inner.write().unwrap();
            inner.stored.session_token = None;
            inner.stored.email = None;
        }
    }

    /// Open a checkout for a plan; the app opens its page in the browser.
    pub async fn start_checkout(&self, http: &reqwest::Client, plan_code: &str) -> Result<CheckoutInfo> {
        self.require_enabled()?;
        let (token, session) = self.session()?;
        match self.api(http).open_checkout(&token, &session, plan_code).await {
            Ok(checkout) => Ok(CheckoutInfo { id: checkout.id, url: checkout.url }),
            Err(e) => {
                self.forget_session(&e);
                Err(to_error(e))
            }
        }
    }

    /// Where a checkout stands; once paid, the new licence is saved.
    pub async fn checkout_status(&self, http: &reqwest::Client, id: &str) -> Result<CheckoutState> {
        self.require_enabled()?;
        let (token, session) = self.session()?;
        let checkout = match self.api(http).checkout(&token, &session, id).await {
            Ok(checkout) => checkout,
            Err(e) => {
                self.forget_session(&e);
                return Err(to_error(e));
            }
        };
        let premium = match &checkout.entitlement {
            Some(entitlement) => {
                self.apply(entitlement, |_| {}).await?;
                Some(self.status())
            }
            None => None,
        };
        Ok(CheckoutState { status: checkout.status, premium })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_commands_to_features() {
        for c in ["study_course", "patterns_home", "pattern_puzzle", "woodpecker_next", "flash_next", "structure_question"] {
            assert_eq!(feature_for_command(c), Some(Feature::Study), "{c}");
        }
        for c in ["books_list", "book_read"] {
            assert_eq!(feature_for_command(c), Some(Feature::Books), "{c}");
        }
        for c in ["home_overview", "premium_status", "puzzle_next", "repertoire_due", "plugin:opener|open_url", "masters_profile"] {
            assert_eq!(feature_for_command(c), None, "{c}");
        }
    }

    fn config(public_key: Option<[u8; 32]>) -> Config {
        Config { base_url: "http://127.0.0.1:9".into(), public_key, product: "grandies-chess".into(), unlock_all: false }
    }

    #[test]
    fn off_without_a_public_key() {
        let dir = tempfile::tempdir().unwrap();
        let premium = Premium::load(dir.path().join("premium.json"), config(None));
        assert!(premium.allows(Feature::Study));
        let status = premium.status();
        assert!(!status.enabled);
        assert_eq!(status.features, Feature::ALL.to_vec());
    }

    #[test]
    fn locked_until_the_first_licence() {
        let dir = tempfile::tempdir().unwrap();
        let (_pair, public) = license::tests::signer();
        let premium = Premium::load(dir.path().join("premium.json"), config(Some(public)));
        assert!(!premium.allows(Feature::Study));
        assert_eq!(premium.status().access, Access::Unknown);
    }

    #[test]
    fn a_saved_licence_works_offline_until_it_expires() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("premium.json");
        let (pair, public) = license::tests::signer();
        let hash = Premium::load(file.clone(), config(Some(public))).device_hash().to_string();

        let mut payload = license::tests::payload("active", now() + 3600);
        payload["dev"] = hash.clone().into();
        payload["plan"] = "monthly".into();
        Stored { license: Some(license::tests::sign(&pair, &payload)), ..Default::default() }.save(&file).unwrap();
        let premium = Premium::load(file.clone(), config(Some(public)));
        assert!(premium.allows(Feature::Books));
        let status = premium.status();
        assert_eq!((status.access, status.plan.as_deref()), (Access::Active, Some("monthly")));

        payload["exp"] = (now() - 1).into();
        Stored { license: Some(license::tests::sign(&pair, &payload)), ..Default::default() }.save(&file).unwrap();
        let premium = Premium::load(file, config(Some(public)));
        assert!(!premium.allows(Feature::Books));
        assert_eq!(premium.status().access, Access::Expired);
    }

    #[test]
    fn a_licence_copied_from_another_computer_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("premium.json");
        let (pair, public) = license::tests::signer();
        let mut payload = license::tests::payload("lifetime", now() + 3600);
        payload["dev"] = "someone-elses-computer".into();
        Stored { license: Some(license::tests::sign(&pair, &payload)), ..Default::default() }.save(&file).unwrap();

        let premium = Premium::load(file, config(Some(public)));
        assert!(!premium.allows(Feature::Study));
    }

    #[test]
    fn unlock_all_opens_everything() {
        let dir = tempfile::tempdir().unwrap();
        let (_pair, public) = license::tests::signer();
        let premium = Premium::load(dir.path().join("premium.json"), Config { unlock_all: true, ..config(Some(public)) });
        assert!(premium.allows(Feature::Study));
        assert_eq!(premium.status().access, Access::Lifetime);
    }
}
