//! Grandie Chess Premium: trial and plan status, email sign-in and checkout
//! (see `crate::premium`).

use std::time::Duration;

use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::error::Result;
use crate::events::PremiumChanged;
use crate::premium::{Access, CheckoutInfo, CheckoutState, PremiumPlans, PremiumStatus};
use crate::state::AppState;

fn changed(app: &AppHandle, status: &PremiumStatus) {
    let _ = PremiumChanged(status.clone()).emit(app);
}

/// Current access, from the saved licence (no network).
#[tauri::command]
#[specta::specta]
pub fn premium_status(state: State<'_, AppState>) -> PremiumStatus {
    state.premium.status()
}

/// Check with Nekepay now (registers this computer and starts its trial on
/// first use).
#[tauri::command]
#[specta::specta]
pub async fn premium_refresh(app: AppHandle, state: State<'_, AppState>) -> Result<PremiumStatus> {
    let status = state.premium.refresh(&state.http).await?;
    changed(&app, &status);
    Ok(status)
}

#[tauri::command]
#[specta::specta]
pub async fn premium_plans(state: State<'_, AppState>) -> Result<PremiumPlans> {
    state.premium.plans(&state.http).await
}

/// Email a 6-digit sign-in code.
#[tauri::command]
#[specta::specta]
pub async fn premium_request_code(state: State<'_, AppState>, email: String) -> Result<()> {
    state.premium.request_code(&state.http, &email).await
}

#[tauri::command]
#[specta::specta]
pub async fn premium_verify_code(app: AppHandle, state: State<'_, AppState>, email: String, code: String) -> Result<PremiumStatus> {
    let status = state.premium.verify_code(&state.http, &email, &code).await?;
    changed(&app, &status);
    Ok(status)
}

#[tauri::command]
#[specta::specta]
pub async fn premium_sign_out(app: AppHandle, state: State<'_, AppState>) -> Result<PremiumStatus> {
    let status = state.premium.sign_out(&state.http).await?;
    changed(&app, &status);
    Ok(status)
}

/// Open a checkout for a plan; the UI opens its page in the browser.
#[tauri::command]
#[specta::specta]
pub async fn premium_start_checkout(state: State<'_, AppState>, plan_code: String) -> Result<CheckoutInfo> {
    state.premium.start_checkout(&state.http, &plan_code).await
}

#[tauri::command]
#[specta::specta]
pub async fn premium_checkout_status(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<CheckoutState> {
    let checkout = state.premium.checkout_status(&state.http, &id).await?;
    if let Some(status) = &checkout.premium {
        changed(&app, status);
    }
    Ok(checkout)
}

/// Keep the licence fresh: check at start-up, then every 6 hours (every
/// 5 minutes while offline or before the first contact).
pub async fn keep_fresh(app: AppHandle) {
    let state = app.state::<AppState>();
    if !state.premium.enabled() {
        return;
    }
    let mut last = state.premium.status();
    loop {
        let status = match state.premium.refresh(&state.http).await {
            Ok(status) => status,
            Err(e) => {
                log::warn!("premium check failed: {e}");
                state.premium.status()
            }
        };
        if status != last {
            changed(&app, &status);
            last = status.clone();
        }
        let wait = if status.offline || status.access == Access::Unknown { 5 * 60 } else { 6 * 60 * 60 };
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }
}
