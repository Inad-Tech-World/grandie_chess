//! `premium.json` in the app data folder: the device and session tokens and
//! the last licence. Not in the Keychain: ad-hoc-signed builds would ask for
//! Keychain access again after every update. The tokens only work for this
//! computer, and the licence is signed, so editing the file gains nothing.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stored {
    /// Fallback device id when the machine's own id can't be read.
    pub install_id: Option<String>,
    pub device_token: Option<String>,
    pub session_token: Option<String>,
    pub email: Option<String>,
    pub license: Option<String>,
    /// From Nekepay, for showing: ISO 8601.
    pub trial_ends_at: Option<String>,
    /// Last successful check with Nekepay (unix seconds).
    pub checked_at: Option<i64>,
}

impl Stored {
    /// The saved state, or empty if there is none or it can't be read.
    pub fn load(path: &Path) -> Stored {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                log::warn!("ignoring unreadable {}: {e}", path.display());
                Stored::default()
            }),
            Err(_) => Stored::default(),
        }
    }

    /// Write atomically (temp file, then rename), readable only by the user.
    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_survives_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("premium.json");
        assert_eq!(Stored::load(&path), Stored::default());

        let stored = Stored { device_token: Some("t".into()), email: Some("a@b.c".into()), ..Default::default() };
        stored.save(&path).unwrap();
        assert_eq!(Stored::load(&path), stored);

        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Stored::load(&path), Stored::default());
    }
}
