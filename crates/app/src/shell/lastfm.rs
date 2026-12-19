//! The desktop's side of Last.fm scrobbling. The client is `pyxee_runtime::lastfm` (shared with the Android app); here
//! are what only the desktop has: the application key and secret built into this release, the browser, and the saved
//! sign-in in the Windows Credential Manager or the Linux keyring.

pub use pyxee_runtime::lastfm::{Event, Lastfm};
use std::path::PathBuf;

/// The name of the session key's entry in the vault. The uninstaller removes the same entry when "Delete app data" is
/// ticked (`installer/hooks.nsh`; a test keeps the two names alike).
const VAULT_TARGET: &str = "Pyxee Last.fm session";

/// Starts scrobbling with this build's application (`PYXEE_LASTFM_API_KEY` and `PYXEE_LASTFM_API_SECRET` when it was
/// built). See `pyxee_runtime::lastfm::init`.
pub fn init(
    session: Option<String>,
    queue_file: Option<PathBuf>,
    emit: impl Fn(Event) + Send + 'static,
) -> Result<Lastfm, String> {
    pyxee_runtime::lastfm::init(
        (
            option_env!("PYXEE_LASTFM_API_KEY"),
            option_env!("PYXEE_LASTFM_API_SECRET"),
        ),
        session,
        queue_file,
        crate::opener::open_url,
        emit,
    )
}

/// Where the session key is kept: the Windows Credential Manager or the Linux keyring (see `super::vault`), under
/// `VAULT_TARGET`. Without one there is no vault: `store` says so and the caller keeps the key in the settings file.
pub mod vault {
    use super::VAULT_TARGET;

    /// Saves the key, replacing the one that was there.
    pub fn store(key: &str) -> Result<(), String> {
        crate::shell::vault::store(VAULT_TARGET, key)
    }

    /// The saved key, if there is one.
    pub fn load() -> Option<String> {
        crate::shell::vault::load(VAULT_TARGET)
    }

    /// Forgets the key (nothing happens when there is none).
    pub fn forget() -> Result<(), String> {
        crate::shell::vault::forget(VAULT_TARGET)
    }
}

#[cfg(test)]
mod tests {
    use super::VAULT_TARGET;
    use serde_json::Value;

    #[test]
    fn the_uninstaller_removes_the_same_credential_that_signing_in_saves() {
        let hooks = include_str!("../../installer/hooks.nsh");
        let call = format!("advapi32::CredDeleteW(w \"{VAULT_TARGET}\", i 1, i 0)");
        assert!(
            hooks.contains(&call),
            "hooks.nsh must delete {VAULT_TARGET:?}"
        );
        let config: Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).expect("valid JSON");
        assert_eq!(
            config["bundle"]["windows"]["nsis"]["installerHooks"],
            "installer/hooks.nsh"
        );
    }
}
