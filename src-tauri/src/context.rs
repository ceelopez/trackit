//! Lightweight foreground context captured immediately before Trackit opens.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveContext {
    pub app: String,
    pub title: String,
    pub working_directory: String,
}

#[derive(Default)]
pub struct ContextState(pub Mutex<ActiveContext>);

pub fn refresh(app: &AppHandle) {
    let next = foreground_context();
    if let Some(state) = app.try_state::<ContextState>() {
        if let Ok(mut current) = state.0.lock() {
            *current = next;
        }
    }
}

#[tauri::command]
pub fn get_active_context(app: AppHandle) -> ActiveContext {
    app.try_state::<ContextState>()
        .and_then(|state| state.0.lock().ok().map(|value| value.clone()))
        .unwrap_or_default()
}

#[cfg(target_os = "windows")]
fn foreground_context() -> ActiveContext {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    };
    let title = unsafe {
        let window = GetForegroundWindow();
        let length = GetWindowTextLengthW(window);
        let mut buffer = vec![0_u16; length.max(0) as usize + 1];
        let written = GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..written.max(0) as usize])
    };
    ActiveContext {
        app: title
            .split(" - ")
            .last()
            .unwrap_or(&title)
            .trim()
            .to_lowercase(),
        title,
        working_directory: std::env::current_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

#[cfg(target_os = "macos")]
fn foreground_context() -> ActiveContext {
    let output = std::process::Command::new("osascript")
        .args(["-e", "tell application \"System Events\" to get name of first application process whose frontmost is true"])
        .output().ok();
    let app = output
        .map(|value| String::from_utf8_lossy(&value.stdout).trim().to_lowercase())
        .unwrap_or_default();
    ActiveContext {
        app: app.clone(),
        title: app,
        working_directory: std::env::current_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn foreground_context() -> ActiveContext {
    let title = std::process::Command::new("xdotool")
        .args(["getactivewindow", "getwindowname"])
        .output()
        .ok()
        .map(|value| String::from_utf8_lossy(&value.stdout).trim().to_owned())
        .unwrap_or_default();
    ActiveContext {
        app: title.to_lowercase(),
        title,
        working_directory: std::env::current_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}
