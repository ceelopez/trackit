//! Tauri commands invoked from the frontend.
//!
//! These are the IPC boundary: the overlay calls `start_pomodoro`,
//! `cancel_timer`, `get_timer_state`, and `hide_overlay`. Everything else
//! (the countdown thread, DB writes, notifications) happens behind them.

use tauri::{AppHandle, State};

use crate::db::{self, DbExt};
use crate::timer::{self, AppState, TimerState};
use crate::tray;

/// Starts a Pomodoro session of `duration_min` minutes. Inserts a `running`
/// session row, launches the background countdown, and returns its id.
#[tauri::command]
pub async fn start_pomodoro(
    app: AppHandle,
    state: State<'_, AppState>,
    duration_min: i64,
) -> Result<i64, String> {
    if duration_min <= 0 {
        return Err("duration_min must be positive".into());
    }

    // Disallow starting while one is already running — the MVP has a single
    // engine slot. The frontend also surfaces this via the active-timer row.
    {
        let guard = state.timer.lock().unwrap();
        if guard.is_some() {
            return Err("A timer is already running".into());
        }
    }

    let pool = app.db()?;
    let session_id = db::insert_session(&pool, "pomodoro", duration_min).await?;
    let duration_sec = duration_min * 60;
    timer::start_timer(&app, session_id, duration_sec);
    Ok(session_id)
}

/// Cancels the running timer (if any). Returns true when something was stopped.
#[tauri::command]
pub fn cancel_timer(app: AppHandle) -> bool {
    timer::cancel_timer(&app)
}

/// Snapshot of the active timer, for the overlay to show on reopen.
#[tauri::command]
pub fn get_timer_state(app: AppHandle) -> Option<TimerState> {
    timer::get_timer_state(&app)
}

/// Hides the overlay window (Esc / click-away / post-run dismissal).
#[tauri::command]
pub fn hide_overlay(app: AppHandle) {
    tray::hide_overlay(&app);
}
