//! Trackit — system-wide hotkey overlay for launching guided routines.
//!
//! Wires together: global shortcut → overlay toggle, the SQLite store (sqlx
//! migrations), the notification plugin, the tray, the background routine
//! engine, and the IPC command handlers.

mod commands;
mod context;
mod db;
mod platform;
mod shortcuts;
mod timer;
mod tray;
mod triggers;
mod workflow;

use tauri::{Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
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
            triggers::start_trigger_monitor(app.handle().clone());

            // Register the global hotkey. Desktop-only plugin.
            //
            // Registration is best-effort: if the key is already taken (by
            // another running instance or a conflicting system shortcut), we
            // log and continue rather than aborting launch — the tray toggle
            // still works, so the app remains usable.
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                if let Err(e) =
                    tauri::async_runtime::block_on(shortcuts::refresh_shortcuts(app.handle()))
                {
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
        .manage(context::ContextState::default())
        .manage(workflow::WorkflowAppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::start_focus,
            commands::start_relax,
            commands::start_meditation,
            commands::start_timer,
            commands::start_learning,
            commands::cancel_routine,
            commands::stop_learning,
            commands::skip_break,
            commands::get_routine_state,
            commands::get_behavior_usage,
            commands::get_dashboard,
            commands::get_settings,
            commands::save_settings,
            commands::hide_overlay,
            commands::hide_timer_window,
            context::get_active_context,
            platform::list_launcher_commands,
            platform::list_workflows,
            platform::save_workflow,
            platform::delete_workflow,
            platform::export_workflow,
            platform::import_workflow,
            platform::list_projects,
            platform::save_project,
            platform::delete_project,
            platform::create_capture,
            platform::list_captures,
            platform::delete_capture,
            platform::list_capture_categories,
            platform::create_capture_category,
            platform::delete_capture_category,
            platform::list_themes,
            platform::save_theme,
            platform::set_active_theme,
            platform::get_active_theme,
            platform::install_extension_manifest,
            platform::install_extension_bundle,
            platform::run_extension_command,
            platform::list_extensions,
            platform::grant_extension_permissions,
            platform::uninstall_extension,
            platform::save_command_shortcut,
            platform::save_command_context,
            platform::creative_review,
            platform::set_secret,
            platform::delete_secret,
            shortcuts::set_launcher_shortcut,
            shortcuts::get_launcher_shortcut,
            triggers::list_workflow_triggers,
            triggers::save_workflow_trigger,
            triggers::delete_workflow_trigger,
            triggers::run_deep_link,
            workflow::run_workflow,
            workflow::get_workflow_state,
            workflow::cancel_workflow,
            workflow::retry_workflow,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
