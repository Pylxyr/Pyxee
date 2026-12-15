//! The desktop's view of the shared runtime state (`pyxee_runtime::state`): Tauri manages it as [`AppState`] (an `Arc`
//! of the runtime's, so `app.state::<AppState>()` reads as before), and these helpers take the app handle the commands
//! already have. Events reach the windows through [`TauriUi`].

use pyxee_core::{Effect, EngineEvent, Player};
use pyxee_runtime::dto::PlayerStateDto;
use pyxee_runtime::{Ui, UiEvent};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

pub use pyxee_runtime::state::{NOTICE_EVENT, now_ms};

/// The runtime state as Tauri manages it.
pub type AppState = Arc<pyxee_runtime::AppState>;

/// The window's backdrop as it was applied at start (Mica or none), for `window_info`.
pub struct Backdrop(pub pyxee_runtime::dto::BackdropDto);

/// See [`pyxee_runtime::publish`].
pub fn publish(app: &AppHandle, f: impl FnOnce(&mut Player) -> Vec<Effect>) {
    pyxee_runtime::publish(&app.state::<AppState>(), f);
}

/// See [`pyxee_runtime::with_library`].
pub fn with_library<T>(
    app: &AppHandle,
    f: impl FnOnce(&mut pyxee_runtime::library_service::LibraryService) -> Result<T, String>,
) -> Result<T, String> {
    pyxee_runtime::with_library(&app.state::<AppState>(), f)
}

/// The desktop UI: the main window, the flyout and the mini player, all listening on Tauri's event bus by the event's
/// name. A window whose page is asleep is skipped for state that it reads again when it wakes.
pub struct TauriUi(pub AppHandle);

impl Ui for TauriUi {
    fn emit(&self, event: UiEvent) {
        let name = event.name();
        let sent = match (&event, event.skippable_while_asleep()) {
            (UiEvent::State(s), _) => crate::shell::emit_awake(&self.0, name, s),
            (UiEvent::Position(p), _) => crate::shell::emit_awake(&self.0, name, p),
            (UiEvent::Library(l), _) => crate::shell::emit_awake(&self.0, name, l),
            (UiEvent::Notice(n), _) => crate::shell::emit_noted(&self.0, name, n),
            (UiEvent::Quality(q), _) => crate::shell::emit_noted(&self.0, name, q),
            (UiEvent::Shape(s), _) => crate::shell::emit_noted(&self.0, name, s),
            (UiEvent::Offline(o), _) => crate::shell::emit_awake(&self.0, name, o),
            (UiEvent::CoverProgress(p), _) => crate::shell::emit_noted(&self.0, name, p),
        };
        if let Err(e) = sent {
            log::warn!("could not send {name} to the window: {e}");
        }
    }

    fn on_state(&self, state: &PlayerStateDto) {
        crate::shell::on_state(&self.0, state);
    }

    fn on_engine_event(&self, event: &EngineEvent) {
        crate::shell::on_engine_event(&self.0, event);
    }

    fn chosen_output(&self) -> Option<String> {
        let shell = self.0.try_state::<crate::shell::ShellState>()?;
        let settings = shell.settings.lock().ok()?;
        settings.output_device.clone()
    }
}
