//! System tray: status indicator + quick actions.
//!
//! Built from core Tauri v2 APIs (the `tray-icon` feature on the `tauri`
//! crate, enabled in Cargo.toml). The tooltip reflects the timer's remaining
//! duration and is updated every tick by `timer.rs`.

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, LogicalSize, Manager, PhysicalPosition, WebviewWindow,
};

/// Stable id for our single tray icon, so we can find and update it later.
pub const TRAY_ID: &str = "trackit-tray";

/// Margin from the screen edge when positioning the timer widget.
const WIDGET_MARGIN: i32 = 24;

/// Builds the tray icon and its menu. Call once during app setup.
pub fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle = MenuItem::with_id(app, "toggle", "Toggle Overlay", true, None::<&str>)?;
    let show_timer = MenuItem::with_id(app, "show-timer", "Show Timer", true, None::<&str>)?;
    let cancel = MenuItem::with_id(app, "cancel", "End Routine", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Trackit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle, &show_timer, &sep, &cancel, &quit])?;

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
        "show-timer" => show_timer_window(app),
        // `end_active`, not `cancel_routine`: an open-ended learning tracker has
        // no planned end, so stopping it from here records it as completed rather
        // than throwing the session away as cancelled.
        "cancel" => {
            crate::timer::end_active(app);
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

// --- timer widget window -------------------------------------------------

/// Shows the small timer widget, positioning it at the bottom-right of the
/// monitor it's on. Called when a Pomodoro starts and from the tray menu.
pub fn show_timer_window(app: &AppHandle) {
    if let Some(window) = timer_window(app) {
        let _ = position_bottom_right(&window);
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Hides the timer widget without stopping the countdown (the × button).
pub fn hide_timer_window(app: &AppHandle) {
    if let Some(window) = timer_window(app) {
        let _ = window.hide();
    }
}

/// Moves the window to the bottom-right corner of its current monitor, leaving
/// a margin from the screen edge. Uses physical pixels so it's DPI-correct.
fn position_bottom_right(window: &WebviewWindow) -> tauri::Result<()> {
    let monitor = window
        .current_monitor()?
        .ok_or_else(|| tauri::Error::from(std::io::Error::other("no monitor")))?;
    let monitor_size = monitor.size();
    let monitor_pos = monitor.position();

    // outer_size() returns physical pixels. Fall back to converting the 360×116
    // logical config size if the OS hasn't realized them yet.
    let (win_w, win_h) = match window.outer_size() {
        Ok(s) => (s.width as i32, s.height as i32),
        Err(_) => {
            let scale = window.scale_factor().unwrap_or(1.0);
            let LogicalSize { width, height } = LogicalSize::new(360.0, 116.0);
            ((width * scale) as i32, (height * scale) as i32)
        }
    };

    let x = monitor_pos.x + monitor_size.width as i32 - win_w - WIDGET_MARGIN;
    let y = monitor_pos.y + monitor_size.height as i32 - win_h - WIDGET_MARGIN;
    window.set_position(PhysicalPosition::new(x, y))
}

fn overlay_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("overlay")
}

fn timer_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("timer")
}
