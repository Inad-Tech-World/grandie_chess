//! Premium against a local HTTP server playing Nekepay: registering starts
//! the trial, signing in and paying unlock Study and Books, a stale device
//! re-registers, forged licences are refused and being offline keeps the
//! saved licence. No network needed.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use grandie_chess_lib::premium::config::Config;
use grandie_chess_lib::premium::{Access, Feature, Premium};
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type Seen = Arc<Mutex<Vec<String>>>;

/// Serve one canned (status, body) per connection, recording each request.
fn serve(listener: TcpListener, responses: Vec<(u16, String)>) -> Seen {
    let seen: Seen = Arc::default();
    let record = seen.clone();
    tokio::spawn(async move {
        for (status, body) in responses {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1 << 16];
            let mut got = 0;
            loop {
                let n = sock.read(&mut buf[got..]).await.unwrap();
                got += n;
                let text = String::from_utf8_lossy(&buf[..got]).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len: usize = text
                        .lines()
                        .find_map(|l| l.to_lowercase().strip_prefix("content-length: ").map(|v| v.trim().parse().unwrap_or(0)))
                        .unwrap_or(0);
                    if got >= end + 4 + len {
                        record.lock().unwrap().push(text);
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            sock.write_all(head.as_bytes()).await.unwrap();
            sock.write_all(body.as_bytes()).await.unwrap();
            sock.shutdown().await.ok();
        }
    });
    seen
}

struct Nekepay {
    pair: Ed25519KeyPair,
    public: [u8; 32],
}

impl Nekepay {
    fn new() -> Self {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let public = pair.public_key().as_ref().try_into().unwrap();
        Nekepay { pair, public }
    }

    fn license(&self, device: &str, st: &str) -> String {
        let now = chrono::Utc::now().timestamp();
        let payload = serde_json::json!({
            "v": 1, "prd": "grandies-chess", "dev": device, "sub": null, "st": st, "plan": if st == "active" { Some("monthly") } else { None },
            "ft": ["study", "books"], "end": now + 3 * 86_400, "exp": now + 3 * 86_400, "iat": now,
        });
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let body = engine.encode(serde_json::to_vec(&payload).unwrap());
        format!("{body}.{}", engine.encode(self.pair.sign(body.as_bytes()).as_ref()))
    }

    /// `{license, status, signed_in}` as Nekepay sends it.
    fn entitlement(&self, device: &str, st: &str, email: Option<&str>) -> serde_json::Value {
        serde_json::json!({
            "license": self.license(device, st),
            "status": { "status": st, "features": ["study", "books"], "email": email, "trial_ends_at": "2026-12-25T12:00:00Z" },
            "signed_in": email.is_some(),
        })
    }
}

fn ok(status: u16, data: serde_json::Value) -> (u16, String) {
    (status, serde_json::json!({ "status": "ok", "data": data }).to_string())
}

fn error(status: u16, code: &str, message: &str) -> (u16, String) {
    (status, serde_json::json!({ "status": "error", "error": { "code": code, "message": message } }).to_string())
}

fn merge(mut a: serde_json::Value, b: serde_json::Value) -> serde_json::Value {
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}

async fn setup(nekepay: &Nekepay) -> (TcpListener, Premium, tempfile::TempDir) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        base_url: format!("http://{}", listener.local_addr().unwrap()),
        public_key: Some(nekepay.public),
        product: "grandies-chess".into(),
        unlock_all: false,
    };
    let premium = Premium::load(dir.path().join("premium.json"), config);
    (listener, premium, dir)
}

#[tokio::test]
async fn registering_starts_the_trial_and_is_saved() {
    let nekepay = Nekepay::new();
    let (listener, premium, dir) = setup(&nekepay).await;
    let dev = premium.device_hash().to_string();
    assert!(!premium.allows(Feature::Study), "locked before the first contact");

    let seen =
        serve(listener, vec![ok(201, merge(nekepay.entitlement(&dev, "trial", None), serde_json::json!({ "device_token": "dt1" })))]);
    let status = premium.refresh(&reqwest::Client::new()).await.unwrap();

    assert_eq!(status.access, Access::Trial);
    assert!(premium.allows(Feature::Study) && premium.allows(Feature::Books));
    assert!(seen.lock().unwrap()[0].starts_with("POST /api/v1/client/grandies-chess/devices"));
    assert!(seen.lock().unwrap()[0].contains(&dev));

    // Starting again offline: the saved licence still works.
    let config = Config {
        base_url: "http://127.0.0.1:9".into(),
        public_key: Some(nekepay.public),
        product: "grandies-chess".into(),
        unlock_all: false,
    };
    let reloaded = Premium::load(dir.path().join("premium.json"), config);
    assert!(reloaded.allows(Feature::Study));
    let status = reloaded.refresh(&reqwest::Client::new()).await.unwrap();
    assert!(status.offline);
    assert_eq!(status.access, Access::Trial);
}

#[tokio::test]
async fn signing_in_and_paying_unlocks_premium() {
    let nekepay = Nekepay::new();
    let (listener, premium, _dir) = setup(&nekepay).await;
    let dev = premium.device_hash().to_string();
    let checkout_id = "0f8b3a52-1c2d-4e5f-8a9b-0c1d2e3f4a5b";

    let seen = serve(
        listener,
        vec![
            ok(201, merge(nekepay.entitlement(&dev, "expired", None), serde_json::json!({ "device_token": "dt1" }))),
            ok(202, serde_json::json!({ "email": "a@example.com", "expires_in": 600 })),
            ok(
                200,
                merge(
                    nekepay.entitlement(&dev, "expired", Some("a@example.com")),
                    serde_json::json!({ "session_token": "s1", "email": "a@example.com" }),
                ),
            ),
            ok(201, serde_json::json!({ "id": checkout_id, "url": "http://pay.test/checkout/tok", "status": "open" })),
            ok(
                200,
                serde_json::json!({ "id": checkout_id, "url": "http://pay.test/checkout/tok", "status": "paid",
                                       "entitlement": nekepay.entitlement(&dev, "active", Some("a@example.com")) }),
            ),
        ],
    );
    let http = reqwest::Client::new();

    premium.request_code(&http, "a@example.com").await.unwrap();
    let status = premium.verify_code(&http, "a@example.com", "123456").await.unwrap();
    assert_eq!(status.email.as_deref(), Some("a@example.com"));
    assert!(!premium.allows(Feature::Study));

    let checkout = premium.start_checkout(&http, "monthly").await.unwrap();
    assert_eq!(checkout.url, "http://pay.test/checkout/tok");
    let state = premium.checkout_status(&http, &checkout.id).await.unwrap();
    assert_eq!(state.status, "paid");
    let status = state.premium.unwrap();
    assert_eq!((status.access, status.plan.as_deref()), (Access::Active, Some("monthly")));
    assert!(premium.allows(Feature::Study));

    let requests = seen.lock().unwrap();
    assert!(requests[1].to_lowercase().contains("authorization: device dt1"));
    assert!(requests[2].contains("\"code\":\"123456\""));
    assert!(requests[3].to_lowercase().contains("x-session: s1"));
    assert!(requests[4].starts_with(&format!("GET /api/v1/client/grandies-chess/checkouts/{checkout_id}")));
}

#[tokio::test]
async fn a_stale_device_registers_again() {
    let nekepay = Nekepay::new();
    let (listener, premium, _dir) = setup(&nekepay).await;
    let dev = premium.device_hash().to_string();
    let seen = serve(
        listener,
        vec![
            ok(201, merge(nekepay.entitlement(&dev, "trial", None), serde_json::json!({ "device_token": "dt1" }))),
            error(401, "unknown_device", "register this device first (POST devices)"),
            ok(201, merge(nekepay.entitlement(&dev, "trial", None), serde_json::json!({ "device_token": "dt2" }))),
        ],
    );
    let http = reqwest::Client::new();
    premium.refresh(&http).await.unwrap();
    let status = premium.refresh(&http).await.unwrap();

    assert_eq!(status.access, Access::Trial);
    let requests = seen.lock().unwrap();
    assert!(requests[1].starts_with("GET /api/v1/client/grandies-chess/license"));
    assert!(requests[2].starts_with("POST /api/v1/client/grandies-chess/devices"));
}

#[tokio::test]
async fn a_licence_signed_by_anyone_else_is_refused() {
    let nekepay = Nekepay::new();
    let impostor = Nekepay::new();
    let (listener, premium, _dir) = setup(&nekepay).await;
    let dev = premium.device_hash().to_string();
    serve(listener, vec![ok(201, merge(impostor.entitlement(&dev, "lifetime", None), serde_json::json!({ "device_token": "dt1" })))]);

    assert!(premium.refresh(&reqwest::Client::new()).await.is_err());
    assert!(!premium.allows(Feature::Study));
}

#[tokio::test]
async fn a_wrong_code_reports_nekepays_message() {
    let nekepay = Nekepay::new();
    let (listener, premium, _dir) = setup(&nekepay).await;
    let dev = premium.device_hash().to_string();
    serve(
        listener,
        vec![
            ok(201, merge(nekepay.entitlement(&dev, "trial", None), serde_json::json!({ "device_token": "dt1" }))),
            error(422, "invalid_code", "that code is wrong or has expired"),
        ],
    );
    let err = premium.verify_code(&reqwest::Client::new(), "a@example.com", "000000").await.unwrap_err();
    assert_eq!(err.to_string(), "that code is wrong or has expired");
}
