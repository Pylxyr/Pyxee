//! The system tray icon: a menu, the tooltip, and a left click that opens the flyout.

use super::{ShellState, flyout, mini, show_main};
use pyxee_core::Command;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const TRAY_ID: &str = "main";

/// The first line of the tray menu on Linux, which shows the song that is playing. The Linux tray (a
/// `StatusNotifierItem`) has no tooltip, so this is the only place the tray can say what plays.
static NOW_PLAYING: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The menu's "Always on top", ticked while the main window stays above the others.
static ON_TOP: std::sync::OnceLock<CheckMenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// Ticks "Always on top" in the menu, or not.
pub fn show_on_top(on: bool) {
    if let Some(item) = ON_TOP.get()
        && let Err(e) = item.set_checked(on)
    {
        log::debug!("could not tick the tray menu: {e}");
    }
}

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::new(app)?;
    if cfg!(target_os = "linux") {
        let now = MenuItem::with_id(app, "nowplaying", "Pyxee", false, None::<&str>)?;
        menu.append(&now)?;
        menu.append(&PredefinedMenuItem::separator(app)?)?;
        let _ = NOW_PLAYING.set(now);
    }
    let on_top = CheckMenuItem::with_id(app, "ontop", "Always on top", true, false, None::<&str>)?;
    menu.append_items(&[
        &item("show", "Open Pyxee")?,
        &PredefinedMenuItem::separator(app)?,
        &item("playpause", "Play / Pause")?,
        &item("previous", "Previous")?,
        &item("next", "Next")?,
        &PredefinedMenuItem::separator(app)?,
        &item("mini", "Mini player")?,
        &on_top,
        &PredefinedMenuItem::separator(app)?,
        &item("quit", "Quit")?,
    ])?;
    let icon = Image::from_bytes(include_bytes!("../../icons/tray-32.png"))?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon)
        .tooltip("Pyxee")
        .menu(&menu)
        // The left click opens the flyout; the menu is on the right click.
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "playpause" => super::command(app, Command::Toggle),
            "previous" => super::command(app, Command::Previous),
            "next" => super::command(app, Command::Next),
            "mini" => mini::toggle(app),
            "ontop" => super::toggle_on_top(app),
            "quit" => super::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } => {
                let app = tray.app_handle();
                if flyout_on_click(app) {
                    flyout::toggle(app, rect);
                } else {
                    flyout::hide(app);
                    show_main(app);
                }
            }
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => {
                flyout::hide(tray.app_handle());
                show_main(tray.app_handle());
            }
            _ => {}
        })
        .build(app)?;
    let _ = ON_TOP.set(on_top);
    let _ = app.state::<ShellState>(); // the tray is only useful with the shell state in place
    Ok(())
}

/// The "Open the flyout when I click the icon" setting; on by default.
fn flyout_on_click(app: &AppHandle) -> bool {
    app.state::<ShellState>()
        .settings
        .lock()
        .is_ok_and(|s| s.flyout_on_click)
}

pub fn set_tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        // The Windows tooltip is limited to 127 characters.
        let t: String = text.chars().take(120).collect();
        if let Err(e) = tray.set_tooltip(Some(t.clone())) {
            log::debug!("tray tooltip not set: {e}");
        }
        if let Some(line) = NOW_PLAYING.get() {
            // In a menu text `&` marks a shortcut letter; `&&` is a literal one.
            if let Err(e) = line.set_text(t.replace('&', "&&")) {
                log::debug!("tray menu line not set: {e}");
            }
        }
    }
}
