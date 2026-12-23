//! HTTP calls to Nekepay's app API (`/api/v1/client/<product>/...`).
//!
//! Every response is an envelope: `{"status":"ok","data":{...}}` or
//! `{"status":"error","error":{"code":"...","message":"..."}}`.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// Nekepay answered with an error, e.g. `invalid_code`.
    #[error("{message}")]
    Api { status: u16, code: String, message: String },
    /// Nekepay couldn't be reached.
    #[error("couldn't reach the payment server: {0}")]
    Network(#[from] reqwest::Error),
    #[error("unexpected answer from the payment server: {0}")]
    Data(String),
}

impl ClientError {
    pub fn code(&self) -> Option<&str> {
        match self {
            ClientError::Api { code, .. } => Some(code),
            _ => None,
        }
    }
}

type Result<T> = std::result::Result<T, ClientError>;

/// Access as Nekepay reports it, for showing in the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatus {
    pub status: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub access_ends_at: Option<String>,
    #[serde(default)]
    pub trial_ends_at: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LicenseResponse {
    pub license: String,
    pub status: ServerStatus,
    #[serde(default)]
    pub signed_in: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Registered {
    pub device_token: String,
    #[serde(flatten)]
    pub license: LicenseResponse,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SignedIn {
    pub session_token: String,
    pub email: String,
    #[serde(flatten)]
    pub license: LicenseResponse,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProductInfo {
    pub name: String,
    pub trial_days: u32,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlanInfo {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub interval: String,
    pub price_usd: String,
    pub price_ugx: u64,
    #[serde(default)]
    pub channels: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlansResponse {
    pub product: ProductInfo,
    pub usd_ugx_rate: String,
    pub plans: Vec<PlanInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CheckoutResponse {
    pub id: String,
    pub url: String,
    pub status: String,
    #[serde(default)]
    pub entitlement: Option<LicenseResponse>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    status: String,
    data: Option<T>,
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct ApiError {
    code: String,
    message: String,
}

#[derive(Clone)]
pub struct Nekepay {
    http: reqwest::Client,
    base: String,
    product: String,
}

impl Nekepay {
    pub fn new(http: reqwest::Client, base: impl Into<String>, product: impl Into<String>) -> Self {
        Nekepay { http, base: base.into(), product: product.into() }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v1/client/{}/{path}", self.base, self.product)
    }

    fn with_auth(request: reqwest::RequestBuilder, device_token: &str, session: Option<&str>) -> reqwest::RequestBuilder {
        let request = request.header("Authorization", format!("Device {device_token}")).header("X-App-Version", env!("CARGO_PKG_VERSION"));
        match session {
            Some(s) => request.header("X-Session", s),
            None => request,
        }
    }

    pub async fn register(&self, device_id: &str) -> Result<Registered> {
        let body = serde_json::json!({
            "device_id": device_id,
            "platform": std::env::consts::OS,
            "app_version": env!("CARGO_PKG_VERSION"),
        });
        read(self.http.post(self.url("devices")).json(&body).send().await?).await
    }

    pub async fn license(&self, device_token: &str, session: Option<&str>) -> Result<LicenseResponse> {
        read(Self::with_auth(self.http.get(self.url("license")), device_token, session).send().await?).await
    }

    pub async fn plans(&self) -> Result<PlansResponse> {
        read(self.http.get(self.url("plans")).send().await?).await
    }

    pub async fn request_code(&self, device_token: &str, email: &str) -> Result<()> {
        let request = Self::with_auth(self.http.post(self.url("auth/code")), device_token, None);
        read::<serde_json::Value>(request.json(&serde_json::json!({ "email": email })).send().await?).await.map(|_| ())
    }

    pub async fn verify_code(&self, device_token: &str, email: &str, code: &str) -> Result<SignedIn> {
        let request = Self::with_auth(self.http.post(self.url("auth/verify")), device_token, None);
        read(request.json(&serde_json::json!({ "email": email, "code": code })).send().await?).await
    }

    pub async fn sign_out(&self, device_token: &str, session: Option<&str>) -> Result<LicenseResponse> {
        read(Self::with_auth(self.http.delete(self.url("auth/session")), device_token, session).send().await?).await
    }

    pub async fn open_checkout(&self, device_token: &str, session: &str, plan_code: &str) -> Result<CheckoutResponse> {
        let request = Self::with_auth(self.http.post(self.url("checkouts")), device_token, Some(session));
        read(request.json(&serde_json::json!({ "plan_code": plan_code })).send().await?).await
    }

    pub async fn checkout(&self, device_token: &str, session: &str, id: &str) -> Result<CheckoutResponse> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(ClientError::Data(format!("not a checkout id: {id:?}")));
        }
        let path = format!("checkouts/{id}");
        read(Self::with_auth(self.http.get(self.url(&path)), device_token, Some(session)).send().await?).await
    }
}

async fn read<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let status = response.status().as_u16();
    let bytes = response.bytes().await?;
    let envelope: Envelope<T> = serde_json::from_slice(&bytes).map_err(|e| ClientError::Data(format!("HTTP {status}: {e}")))?;
    match (envelope.status.as_str(), envelope.data, envelope.error) {
        ("ok", Some(data), _) => Ok(data),
        (_, _, Some(error)) => Err(ClientError::Api { status, code: error.code, message: error.message }),
        _ => Err(ClientError::Data(format!("HTTP {status} without data"))),
    }
}
