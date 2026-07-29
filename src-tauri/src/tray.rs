//! System tray: status indicator + quick actions.
//!
//! Built from core Tauri v2 APIs (the `tray-icon` feature on the `tauri`
//! crate, enabled in Cargo.toml). The tooltip reflects the timer's remaining
//! duration and is updated every tick by `timer.rs`.

use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WebviewWindow,
};

/// Stable id for our single tray icon, so we can find and update it later.
pub const TRAY_ID: &str = "trackit-tray";

/// Builds the tray icon and its menu. Call once during app setup.
pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Toggle Overlay", true, None::<&str>)?;
    let cancel = MenuItem::with_id(app, "cancel", "Cancel Timer", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Trackit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &cancel, &quit])?;

    let _tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().expect("missing icon"))
        .tooltip("Trackit — Idle")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(on_menu_event)
        .on_tray_icon_event(on_tray_icon_event)
        .build(app)?;

    Ok(())
}

fn on_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    match event.id().as_ref() {
        "toggle" => toggle_overlay(app),
        "cancel" => {
            crate::timer::cancel_timer(app);
        }
        "quit" => {
            app.exit(0);
        }
        _ => {}
    }
}

fn on_tray_icon_event(_tray: &tauri::tray::TrayIcon, event: TrayIconEvent) {
    // A single left-click also toggles the overlay, as a convenience beyond
    // the global hotkey. Menu actions stay on right-click.
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        let app = _tray.app_handle().clone();
        toggle_overlay(&app);
    }
}

/// Shows the overlay centered + focused, or hides it if already visible.
pub fn toggle_overlay(app: &AppHandle) {
    if let Some(window) = overlay_window(app) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.center();
            let _ = window.set_focus();
        }
    }
}

/// Hides the overlay window (called from the Esc handler / hide-on-blur).
pub fn hide_overlay(app: &AppHandle) {
    if let Some(window) = overlay_window(app) {
        let _ = window.hide();
    }
}

/// Updates the tray tooltip text. `timer.rs` calls this each tick.
pub fn set_tray_tooltip(app: &AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(text));
    }
}

fn overlay_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("overlay")
}
