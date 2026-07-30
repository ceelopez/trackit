//! Runtime-configurable global shortcuts with conflict reporting.

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::{db::DbExt, platform, tray};

pub async fn refresh_shortcuts(app: &AppHandle) -> Result<(), String> {
    let manager = app.global_shortcut();
    manager.unregister_all().map_err(|e| e.to_string())?;
    let pool = app.db()?;
    let fallback = if cfg!(target_os = "macos") {
        "Command+Shift+Space"
    } else {
        "Alt+Shift+Space"
    };
    let overlay = platform::get_setting(&pool, "launcher_shortcut", fallback).await?;
    manager
        .on_shortcut(overlay.as_str(), move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                crate::context::refresh(app);
                tray::toggle_overlay(app);
            }
        })
        .map_err(|e| format!("Launcher shortcut {overlay} is unavailable: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn set_launcher_shortcut(app: AppHandle, shortcut: String) -> Result<(), String> {
    if shortcut.trim().is_empty() {
        return Err("Launcher shortcut is required".into());
    }
    let pool = app.db()?;
    let previous = platform::get_setting(&pool, "launcher_shortcut", "").await?;
    platform::set_setting(&pool, "launcher_shortcut", shortcut.trim()).await?;
    if let Err(error) = refresh_shortcuts(&app).await {
        platform::set_setting(&pool, "launcher_shortcut", &previous).await?;
        let _ = refresh_shortcuts(&app).await;
        return Err(error);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_launcher_shortcut(app: AppHandle) -> Result<String, String> {
    let fallback = if cfg!(target_os = "macos") {
        "Command+Shift+Space"
    } else {
        "Alt+Shift+Space"
    };
    platform::get_setting(&app.db()?, "launcher_shortcut", fallback).await
}
