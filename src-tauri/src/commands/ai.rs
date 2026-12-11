//! The OpenRouter key, model catalogue and spending.

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, State};

use super::{blocking, blocking_state, settings_changed};
use crate::ai::openrouter::{AiKeyInfo, AiModel};
use crate::ai::store::{self, AiUsageSummary};
use crate::error::{ErrorKind, Result};
use crate::secrets::{self, Secret, TokenSource};
use crate::state::AppState;

/// Which OpenRouter keys this copy of the app has.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AiKeyStatus {
    /// The user saved their own key (it is the one in use).
    pub own: bool,
    /// A key is built into the app, so AI works without any setup.
    pub built_in: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn ai_key_status(state: State<'_, AppState>) -> Result<AiKeyStatus> {
    let own = matches!(state.ai_key_source().await, Some((_, TokenSource::Own)));
    Ok(AiKeyStatus { own, built_in: secrets::built_in_openrouter_key().is_some() })
}

/// Save (or with an empty string, remove) the user's own OpenRouter key in
/// the system credential store. A new key is checked with OpenRouter first
/// and switches AI on. Removing it switches AI off, unless the app has a
/// built-in key to fall back on.
#[tauri::command]
#[specta::specta]
pub async fn ai_key_set(app: AppHandle, state: State<'_, AppState>, key: String) -> Result<()> {
    let key = key.trim().to_string();
    if !key.is_empty() {
        Secret::OpenRouterKey.validate(&key)?;
        let client = crate::ai::OpenRouter::new(state.http.clone(), key.clone());
        match client.key_info().await {
            Ok(_) => {}
            // Offline: keep the key; it is checked again on first use.
            Err(e) if e.kind() == ErrorKind::Network => log::warn!("could not verify the OpenRouter key: {e}"),
            Err(e) => return Err(e),
        }
    }
    let stored = key.clone();
    blocking(move || secrets::set(Secret::OpenRouterKey, &stored)).await?;
    state.forget_ai_key();
    let has_key = !key.is_empty() || secrets::built_in_openrouter_key().is_some();
    let settings = state.update_settings(|s| s.ai.enabled = has_key)?;
    settings_changed(&app, settings);
    Ok(())
}

/// Credits used and the limit of the user's own key. `None` with the
/// built-in key: its balance is the app's, not the user's.
#[tauri::command]
#[specta::specta]
pub async fn ai_key_info(state: State<'_, AppState>) -> Result<Option<AiKeyInfo>> {
    match state.ai_key_source().await {
        Some((_, TokenSource::Own)) => Ok(Some(state.openrouter().await?.key_info().await?)),
        _ => Ok(None),
    }
}

/// OpenRouter's models with an output modality: "text", "speech" or
/// "transcription". The catalogue is public, so this works without a key.
#[tauri::command]
#[specta::specta]
pub async fn ai_models(state: State<'_, AppState>, modality: Option<String>) -> Result<Vec<AiModel>> {
    let key = state.ai_key().await?.unwrap_or_default();
    crate::ai::OpenRouter::new(state.http.clone(), key).models(modality.as_deref()).await
}

/// Voices a text-to-speech model offers.
#[tauri::command]
#[specta::specta]
pub async fn ai_voices(state: State<'_, AppState>, model: String) -> Result<Vec<String>> {
    let key = state.ai_key().await?.unwrap_or_default();
    crate::ai::OpenRouter::new(state.http.clone(), key).voices(&model).await
}

/// What AI requests cost over the last `days` days.
#[tauri::command]
#[specta::specta]
pub async fn ai_usage(app: AppHandle, days: u32) -> Result<AiUsageSummary> {
    let since = crate::db::now_secs() - i64::from(days) * 86_400;
    blocking_state(&app, move |state| store::summary(&*state.db.get()?, since)).await
}
