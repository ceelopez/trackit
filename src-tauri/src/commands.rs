//! IPC commands for launching and controlling guided routines.

use std::sync::atomic::Ordering;

use tauri::{AppHandle, State};

use crate::db::{self, DbExt, NewPhase};
use crate::timer::{self, AppState, RoutineState, RuntimePhase};
use crate::tray;

const FOCUS_MINUTES: i64 = 25;
const SHORT_BREAK_MINUTES: i64 = 5;
const LONG_BREAK_MINUTES: i64 = 15;

#[tauri::command]
pub async fn start_focus(app: AppHandle, state: State<'_, AppState>, rounds: i64) -> Result<i64, String> {
    if !(2..=4).contains(&rounds) { return Err("Focus rounds must be between 2 and 4".into()); }
    let mut phases = Vec::new();
    for round in 0..rounds {
        phases.push(NewPhase { phase_type: "focus", duration_sec: FOCUS_MINUTES * 60 });
        phases.push(NewPhase {
            phase_type: if round == rounds - 1 { "long_break" } else { "short_break" },
            duration_sec: if round == rounds - 1 { LONG_BREAK_MINUTES * 60 } else { SHORT_BREAK_MINUTES * 60 },
        });
    }
    start(app, state, "focus", phases).await
}

#[tauri::command]
pub async fn start_relax(app: AppHandle, state: State<'_, AppState>, duration_min: i64) -> Result<i64, String> {
    start_single(app, state, "relax", duration_min).await
}

#[tauri::command]
pub async fn start_meditation(app: AppHandle, state: State<'_, AppState>, duration_min: i64) -> Result<i64, String> {
    start_single(app, state, "meditation", duration_min).await
}

async fn start_single(app: AppHandle, state: State<'_, AppState>, kind: &'static str, duration_min: i64) -> Result<i64, String> {
    if !(5..=120).contains(&duration_min) { return Err("Duration must be between 5 and 120 minutes".into()); }
    start(app, state, kind, vec![NewPhase { phase_type: kind, duration_sec: duration_min * 60 }]).await
}

async fn start(app: AppHandle, state: State<'_, AppState>, kind: &str, phases: Vec<NewPhase<'_>>) -> Result<i64, String> {
    if state.routine.lock().unwrap().is_some() || state.starting.swap(true, Ordering::SeqCst) {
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
    timer::start_routine(&app, routine_id, kind.to_owned(), stored_phases.into_iter().map(RuntimePhase::from).collect());
    state.starting.store(false, Ordering::SeqCst);
    Ok(routine_id)
}

#[tauri::command]
pub fn cancel_routine(app: AppHandle) -> bool { timer::cancel_routine(&app) }

#[tauri::command]
pub fn skip_break(app: AppHandle) -> Result<(), String> { timer::skip_break(&app) }

#[tauri::command]
pub fn get_routine_state(app: AppHandle) -> Option<RoutineState> { timer::get_routine_state(&app) }

#[tauri::command]
pub fn hide_overlay(app: AppHandle) { tray::hide_overlay(&app); }

#[tauri::command]
pub fn hide_timer_window(app: AppHandle) { tray::hide_timer_window(&app); }
