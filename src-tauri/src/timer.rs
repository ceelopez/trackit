//! Background Pomodoro engine.
//!
//! The countdown lives on a dedicated OS thread (not the UI), so dismissing
//! the overlay never stops the timer. The thread emits `tick` events each
//! second for the overlay and tray to render, and finalizes the session
//! (DB write + native notification) when it reaches zero. Cancellation is
//! signaled via an `AtomicBool` so it takes effect on the next loop tick.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::{self, DbExt};
use crate::tray::set_tray_tooltip;

/// Payload broadcast to the frontend on every tick.
///
/// Serialized as camelCase to match the TS interface (`remainingSec`, etc.) —
/// without `rename_all` the field names come through as snake_case and the
/// overlay renders `NaN:NaN`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerState {
    pub session_id: i64,
    pub remaining_sec: i64,
    pub total_sec: i64,
}

/// The active countdown. Held behind `AppState`'s mutex; `remaining` and
/// `cancel` are shared with the worker thread.
pub struct ActiveTimer {
    pub session_id: i64,
    pub total_sec: i64,
    pub remaining: Arc<AtomicI64>,
    pub cancel: Arc<AtomicBool>,
}

/// App-managed state: the currently running timer, if any.
#[derive(Default)]
pub struct AppState {
    pub timer: Mutex<Option<ActiveTimer>>,
}

const TICK_EVENT: &str = "trackit://tick";
const COMPLETED_EVENT: &str = "trackit://completed";
const CANCELLED_EVENT: &str = "trackit://cancelled";

/// Starts a countdown for `duration_sec`, logging it against `session_id`.
/// Replaces (and silently discards) any prior timer — the caller decides
/// whether to allow concurrent starts.
pub fn start_timer(app: &AppHandle, session_id: i64, duration_sec: i64) {
    let remaining = Arc::new(AtomicI64::new(duration_sec));
    let cancel = Arc::new(AtomicBool::new(false));

    let timer = ActiveTimer {
        session_id,
        total_sec: duration_sec,
        remaining: remaining.clone(),
        cancel: cancel.clone(),
    };

    if let Some(state) = app.try_state::<AppState>() {
        *state.timer.lock().unwrap() = Some(timer);
    }

    let app = app.clone();
    thread::spawn(move || run_countdown(app, session_id, duration_sec, remaining, cancel));
}

fn run_countdown(
    app: AppHandle,
    session_id: i64,
    total_sec: i64,
    remaining: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
) {
    loop {
        // Honor a cancellation that arrived before/during the sleep.
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        thread::sleep(Duration::from_secs(1));
        if cancel.load(Ordering::SeqCst) {
            return;
        }

        // fetch_sub returns the previous value; the new value is one less.
        let secs_left = remaining.fetch_sub(1, Ordering::SeqCst) - 1;

        let _ = app.emit(
            TICK_EVENT,
            TimerState {
                session_id,
                remaining_sec: secs_left,
                total_sec,
            },
        );
        set_tray_tooltip(&app, &format!("Trackit — {} left", format_clock(secs_left)));

        if secs_left <= 0 {
            // Re-check cancel before committing completion, to avoid racing a
            // concurrent cancel() that may have already written the session.
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            finish_completed(&app, session_id);
            return;
        }
    }
}

/// Fires the completion side-effects: DB update, native notification, events.
fn finish_completed(app: &AppHandle, session_id: i64) {
    let pool = match app.db() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("complete_session: {e}");
            return;
        }
    };
    tauri::async_runtime::block_on(async {
        let _ = db::complete_session(&pool, session_id).await;
    });

    clear_state(app, session_id);
    set_tray_tooltip(app, "Trackit — Idle");

    let _ = app.emit(COMPLETED_EVENT, ());

    // Native OS notification.
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("Pomodoro complete")
        .body("Your 25-minute focus session finished. Nice work.")
        .show();
}

/// Cancels the running timer (if any): signals the thread, logs the session
/// as cancelled, clears state, and refreshes the tray. Returns true if a
/// timer was actually running.
pub fn cancel_timer(app: &AppHandle) -> bool {
    let taken = app
        .try_state::<AppState>()
        .and_then(|state| state.timer.lock().unwrap().take());

    let Some(timer) = taken else {
        return false;
    };

    // Tell the worker thread to stop without finalizing.
    timer.cancel.store(true, Ordering::SeqCst);

    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            let _ = db::cancel_session(&pool, timer.session_id).await;
        });
    }

    set_tray_tooltip(app, "Trackit — Idle");
    let _ = app.emit(CANCELLED_EVENT, ());
    true
}

/// Snapshot of the running timer, for the overlay to show on reopen.
pub fn get_timer_state(app: &AppHandle) -> Option<TimerState> {
    let state = app.try_state::<AppState>()?;
    let guard = state.timer.lock().unwrap();
    guard.as_ref().map(|t| TimerState {
        session_id: t.session_id,
        remaining_sec: t.remaining.load(Ordering::SeqCst),
        total_sec: t.total_sec,
    })
}

/// Removes the active timer from state if it still matches `session_id`.
/// Used by the completion path so the worker thread can clean up its own entry.
fn clear_state(app: &AppHandle, session_id: i64) {
    if let Some(state) = app.try_state::<AppState>() {
        let mut guard = state.timer.lock().unwrap();
        if guard.as_ref().is_some_and(|t| t.session_id == session_id) {
            *guard = None;
        }
    }
}

/// `m:ss` for a second count.
fn format_clock(total_sec: i64) -> String {
    let m = total_sec / 60;
    let s = total_sec % 60;
    format!("{}:{:02}", m, s)
}
