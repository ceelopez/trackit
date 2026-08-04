//! IPC commands for launching and controlling guided routines.

use std::sync::atomic::Ordering;

use sqlx::SqlitePool;
use tauri::{AppHandle, State};

use crate::db::{self, DbExt, NewPhase};
use crate::state::lock_or_recover;
use crate::timer::{self, AppState, RoutineState, RuntimePhase};
use crate::tray;

const FOCUS_MINUTES: i64 = 25;
const SHORT_BREAK_MINUTES: i64 = 5;
const LONG_BREAK_MINUTES: i64 = 15;

#[tauri::command]
pub async fn start_focus(
    app: AppHandle,
    state: State<'_, AppState>,
    rounds: i64,
) -> Result<i64, String> {
    if !(2..=4).contains(&rounds) {
        return Err("Focus rounds must be between 2 and 4".into());
    }
    let mut phases = Vec::new();
    for round in 0..rounds {
        phases.push(NewPhase {
            phase_type: "focus",
            duration_sec: FOCUS_MINUTES * 60,
        });
        phases.push(NewPhase {
            phase_type: if round == rounds - 1 {
                "long_break"
            } else {
                "short_break"
            },
            duration_sec: if round == rounds - 1 {
                LONG_BREAK_MINUTES * 60
            } else {
                SHORT_BREAK_MINUTES * 60
            },
        });
    }
    start(app, state, "focus", phases).await
}

#[tauri::command]
pub async fn start_relax(
    app: AppHandle,
    state: State<'_, AppState>,
    duration_min: i64,
) -> Result<i64, String> {
    start_single(app, state, "relax", duration_min).await
}

#[tauri::command]
pub async fn start_meditation(
    app: AppHandle,
    state: State<'_, AppState>,
    duration_min: i64,
) -> Result<i64, String> {
    start_single(app, state, "meditation", duration_min).await
}

#[tauri::command]
pub async fn start_timer(
    app: AppHandle,
    state: State<'_, AppState>,
    duration_min: i64,
) -> Result<i64, String> {
    if ![15, 30, 60].contains(&duration_min) {
        return Err("Timer duration must be 15, 30, or 60 minutes".into());
    }
    start(
        app,
        state,
        "timer",
        vec![NewPhase {
            phase_type: "timer",
            duration_sec: duration_min * 60,
        }],
    )
    .await
}

#[tauri::command]
pub async fn start_learning(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    start_tracker(app, state, "learning").await
}

#[tauri::command]
pub async fn start_stopwatch(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    start_tracker(app, state, "stopwatch").await
}

#[tauri::command]
pub async fn start_gaming(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    start_tracker(app, state, "gaming").await
}

async fn start_tracker(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: &'static str,
) -> Result<i64, String> {
    if lock_or_recover(&state.routine).is_some() || state.starting.swap(true, Ordering::SeqCst) {
        return Err("A routine is already running".into());
    }
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            state.starting.store(false, Ordering::SeqCst);
            return Err(error);
        }
    };
    let inserted = db::insert_routine(
        &pool,
        kind,
        &[NewPhase {
            phase_type: kind,
            duration_sec: 0,
        }],
    )
    .await;
    let (routine_id, phases) = match inserted {
        Ok(value) => value,
        Err(error) => {
            state.starting.store(false, Ordering::SeqCst);
            return Err(error);
        }
    };
    let first = phases
        .into_iter()
        .next()
        .map(RuntimePhase::from)
        .ok_or_else(|| format!("{kind} phase missing"));
    let started = match first {
        Ok(phase) => timer::start_tracker(&app, routine_id, kind.into(), phase),
        Err(error) => Err(error),
    };
    state.starting.store(false, Ordering::SeqCst);
    abandon_on_error(&pool, routine_id, started).await?;
    Ok(routine_id)
}

/// Closes out a routine row whose engine never started.
///
/// `insert_routine` has already committed by the time the engine is handed the
/// phases, so a failure to start would otherwise leave a `'running'` row behind
/// until the next launch's reconciliation pass swept it.
async fn abandon_on_error(
    pool: &SqlitePool,
    routine_id: i64,
    started: Result<(), String>,
) -> Result<(), String> {
    let Err(error) = started else {
        return Ok(());
    };
    if let Err(cleanup) = db::finish_routine(pool, routine_id, "cancelled").await {
        eprintln!("trackit: could not abandon routine {routine_id}: {cleanup}");
    }
    Err(error)
}

async fn start_single(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: &'static str,
    duration_min: i64,
) -> Result<i64, String> {
    if !(5..=120).contains(&duration_min) {
        return Err("Duration must be between 5 and 120 minutes".into());
    }
    start(
        app,
        state,
        kind,
        vec![NewPhase {
            phase_type: kind,
            duration_sec: duration_min * 60,
        }],
    )
    .await
}

async fn start(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: &str,
    phases: Vec<NewPhase<'_>>,
) -> Result<i64, String> {
    if lock_or_recover(&state.routine).is_some() || state.starting.swap(true, Ordering::SeqCst) {
        return Err("A routine is already running".into());
    }
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            state.starting.store(false, Ordering::SeqCst);
            return Err(error);
        }
    };
    let inserted = db::insert_routine(&pool, kind, &phases).await;
    let (routine_id, stored_phases) = match inserted {
        Ok(value) => value,
        Err(error) => {
            state.starting.store(false, Ordering::SeqCst);
            return Err(error);
        }
    };
    let started = timer::start_routine(
        &app,
        routine_id,
        kind.to_owned(),
        stored_phases.into_iter().map(RuntimePhase::from).collect(),
    );
    state.starting.store(false, Ordering::SeqCst);
    abandon_on_error(&pool, routine_id, started).await?;
    Ok(routine_id)
}

/// Ends a timed routine early. `false` means nothing was running.
///
/// `async` on purpose: a sync Tauri command runs on the main thread, so the
/// SQLite write this performs would block the UI. `detach_active` ends the
/// routine immediately and the write happens after.
#[tauri::command]
pub async fn cancel_routine(app: AppHandle) -> Result<bool, String> {
    let Some(task) = timer::detach_active(&app, Some(false))? else {
        return Ok(false);
    };
    timer::persist_finish(&app, task).await;
    Ok(true)
}

/// Stops an open-ended activity, recording it as completed.
#[tauri::command]
pub async fn stop_tracker(app: AppHandle) -> Result<(), String> {
    let task = timer::detach_active(&app, Some(true))?.ok_or("No activity is running")?;
    timer::persist_finish(&app, task).await;
    Ok(())
}

/// Stays synchronous: this only flips an atomic flag, with no database work.
#[tauri::command]
pub fn skip_break(app: AppHandle) -> Result<(), String> {
    timer::skip_break(&app)
}

#[tauri::command]
pub fn get_routine_state(app: AppHandle) -> Option<RoutineState> {
    timer::get_routine_state(&app)
}

#[tauri::command]
pub async fn get_behavior_usage(app: AppHandle) -> Result<Vec<db::BehaviorUsage>, String> {
    db::behavior_usage(&app.db()?).await
}

#[tauri::command]
pub async fn get_dashboard(app: AppHandle) -> Result<db::Dashboard, String> {
    db::dashboard(&app.db()?).await
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Result<db::AppSettings, String> {
    db::app_settings(&app.db()?).await
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    daily_goal_min: i64,
    favorite_threshold: i64,
    ai_enabled: bool,
    ai_ollama_url: String,
    ai_ollama_model: String,
    stt_enabled: bool,
    stt_url: String,
    tts_enabled: bool,
) -> Result<(), String> {
    if ![30, 60, 90, 120].contains(&daily_goal_min) || !(1..=10).contains(&favorite_threshold) {
        return Err("Invalid settings values".into());
    }
    db::save_settings(
        &app.db()?,
        daily_goal_min,
        favorite_threshold,
        ai_enabled,
        &ai_ollama_url,
        &ai_ollama_model,
        stt_enabled,
        &stt_url,
        tts_enabled,
    )
    .await
}

#[tauri::command]
pub fn hide_overlay(app: AppHandle) {
    tray::hide_overlay(&app);
}

#[tauri::command]
pub fn hide_timer_window(app: AppHandle) {
    tray::hide_timer_window(&app);
}
