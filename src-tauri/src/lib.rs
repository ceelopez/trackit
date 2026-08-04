//! Trackit — system-wide hotkey overlay for launching guided routines.
//!
//! Wires together: global shortcut → overlay toggle, the SQLite store (sqlx
//! migrations), the notification plugin, the tray, the background routine
//! engine, and the IPC command handlers.

mod ai;
mod commands;
mod context;
mod db;
mod platform;
mod shortcuts;
mod state;
mod timer;
mod tray;

use tauri::{Manager, WindowEvent};

/// Makes worker-thread panics visible.
///
/// Routine workers run on detached threads, so a panic there is
/// otherwise silent — the `Drop` guards clean up state but leave no trace of why.
///
/// Note that a release build on Windows is a GUI-subsystem binary with no
/// attached console, so this reaches a terminal only in development. Routing it
/// to a file would need a logging plugin.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        eprintln!("trackit: PANIC {info}");
        previous(info);
    }));
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    install_panic_hook();
    tauri::Builder::default()
        .plugin(tauri_plugin_mic_recorder::init())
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
            let database = tauri::async_runtime::block_on(async move {
                let database = db::connect(&handle).await?;
                // Close out anything left mid-flight by a crash or force-quit
                // before the engine can observe it. Best-effort: a failure here
                // leaves stale rows but the database is still perfectly usable,
                // so it must not stop the app from launching.
                match db::reconcile_orphans(&database.0).await {
                    Ok(report) if !report.is_empty() => eprintln!(
                        "trackit: reconciled {} routine(s), {} phase(s), {} session(s) left running",
                        report.routines, report.phases, report.sessions
                    ),
                    Err(error) => eprintln!("trackit: reconciliation failed: {error}"),
                    _ => {}
                }
                Ok::<_, String>(database)
            })
            .expect("failed to initialize database");
            app.manage(database);
            platform::remove_legacy_extension_files(app.handle());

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
        .manage(ai::TtsState::default())
        .invoke_handler(tauri::generate_handler![
            ai::interpret_command,
            ai::transcribe_audio,
            ai::speak,
            commands::start_focus,
            commands::start_relax,
            commands::start_meditation,
            commands::start_timer,
            commands::start_learning,
            commands::start_stopwatch,
            commands::start_gaming,
            commands::cancel_routine,
            commands::stop_tracker,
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
            platform::list_projects,
            platform::save_project,
            platform::delete_project,
            platform::open_path,
            platform::create_todo,
            platform::list_todos,
            platform::set_todo_completed,
            platform::delete_todo,
            platform::list_todo_categories,
            platform::create_todo_category,
            platform::delete_todo_category,
            platform::list_themes,
            platform::save_theme,
            platform::set_active_theme,
            platform::get_active_theme,
            platform::get_dashboard_summary,
            shortcuts::set_launcher_shortcut,
            shortcuts::get_launcher_shortcut,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
