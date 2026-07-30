//! Trackit — system-wide hotkey overlay for launching guided routines.
//!
//! Wires together: global shortcut → overlay toggle, the SQLite store (sqlx
//! migrations), the notification plugin, the tray, the background routine
//! engine, and the IPC command handlers.

mod commands;
mod db;
mod timer;
mod tray;

use tauri::{Manager, WindowEvent};
use tauri_plugin_global_shortcut::{Code, Modifiers, Shortcut, ShortcutState};
use tray::toggle_overlay;

/// The global hotkey that surfaces the overlay.
///
/// Per the PRD: `Cmd + Shift + Space` on macOS, `Alt + Shift + Space`
/// elsewhere. Kept in one place so it's trivial to change or make configurable.
#[cfg(target_os = "macos")]
fn overlay_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space)
}
#[cfg(not(target_os = "macos"))]
fn overlay_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            tauri_plugin_global_shortcut::Builder::new().build(),
        )
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            // Open the local SQLite DB and run migrations before anything else,
            // so the pool is ready when commands/timer need it. Block on the
            // async connect: setup runs once at launch.
            let handle = app.handle().clone();
            let database =
                tauri::async_runtime::block_on(async move { db::connect(&handle).await })
                    .expect("failed to initialize database");
            app.manage(database);

            // Build the tray (status indicator + menu). Failure here is fatal
            // because the tray is the only persistent UI surface.
            tray::build_tray(app.handle())?;

            // Register the global hotkey. Desktop-only plugin.
            //
            // Registration is best-effort: if the key is already taken (by
            // another running instance or a conflicting system shortcut), we
            // log and continue rather than aborting launch — the tray toggle
            // still works, so the app remains usable.
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                if let Err(e) = app.global_shortcut().on_shortcut(
                    overlay_shortcut(),
                    move |app, _shortcut, event| {
                        if event.state == ShortcutState::Pressed {
                            toggle_overlay(app);
                        }
                    },
                ) {
                    eprintln!("warning: could not register global hotkey (it may be in use): {e}");
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Hide the overlay when it loses focus (click-away / app switch),
            // per the PRD's "hides on blur or Esc" requirement.
            if window.label() == "overlay" {
                if let WindowEvent::Focused(false) = event {
                    let _ = window.hide();
                }
            }
        })
        .manage(timer::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::start_focus,
            commands::start_relax,
            commands::start_meditation,
            commands::cancel_routine,
            commands::skip_break,
            commands::get_routine_state,
            commands::hide_overlay,
            commands::hide_timer_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
