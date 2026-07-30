//! Background guided-routine engine. The worker owns phase transitions while
//! the application state exposes a snapshot to every frontend window.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::{self, DbExt, RoutinePhaseRow};
use crate::tray::{hide_timer_window, set_tray_tooltip, show_timer_window};

const TICK_EVENT: &str = "trackit://tick";
const COMPLETED_EVENT: &str = "trackit://completed";
const CANCELLED_EVENT: &str = "trackit://cancelled";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineState {
    pub routine_id: i64,
    pub routine_type: String,
    pub phase_type: String,
    pub phase_index: usize,
    pub phase_count: usize,
    pub remaining_sec: i64,
    pub phase_total_sec: i64,
    pub total_sec: i64,
    pub can_skip_phase: bool,
    pub is_tracking: bool,
    pub elapsed_sec: i64,
}

#[derive(Clone)]
pub struct RuntimePhase {
    pub id: i64,
    pub phase_type: String,
    pub duration_sec: i64,
}

impl From<RoutinePhaseRow> for RuntimePhase {
    fn from(row: RoutinePhaseRow) -> Self {
        let _ = row.phase_index;
        Self {
            id: row.id,
            phase_type: row.phase_type,
            duration_sec: row.planned_duration_sec,
        }
    }
}

pub struct ActiveRoutine {
    pub routine_id: i64,
    pub routine_type: String,
    pub phases: Vec<RuntimePhase>,
    pub current_phase: Arc<AtomicUsize>,
    pub remaining: Arc<AtomicI64>,
    pub cancel: Arc<AtomicBool>,
    pub skip: Arc<AtomicBool>,
    pub is_tracking: bool,
}

#[derive(Default)]
pub struct AppState {
    pub routine: Mutex<Option<ActiveRoutine>>,
    pub starting: AtomicBool,
}

pub fn start_routine(
    app: &AppHandle,
    routine_id: i64,
    routine_type: String,
    phases: Vec<RuntimePhase>,
) {
    let remaining = Arc::new(AtomicI64::new(phases[0].duration_sec));
    let current_phase = Arc::new(AtomicUsize::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let skip = Arc::new(AtomicBool::new(false));
    let active = ActiveRoutine {
        routine_id,
        routine_type: routine_type.clone(),
        phases: phases.clone(),
        current_phase: current_phase.clone(),
        remaining: remaining.clone(),
        cancel: cancel.clone(),
        skip: skip.clone(),
        is_tracking: false,
    };
    if let Some(state) = app.try_state::<AppState>() {
        *state.routine.lock().unwrap() = Some(active);
    }
    show_timer_window(app);
    let worker_app = app.clone();
    thread::spawn(move || {
        run_routine(
            worker_app,
            routine_id,
            routine_type,
            phases,
            current_phase,
            remaining,
            cancel,
            skip,
        )
    });
}

/// Starts an open-ended activity whose counter increases until the user stops it.
pub fn start_tracker(app: &AppHandle, routine_id: i64, routine_type: String, phase: RuntimePhase) {
    let elapsed = Arc::new(AtomicI64::new(0));
    let current_phase = Arc::new(AtomicUsize::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let active = ActiveRoutine {
        routine_id,
        routine_type: routine_type.clone(),
        phases: vec![phase.clone()],
        current_phase: current_phase.clone(),
        remaining: elapsed.clone(),
        cancel: cancel.clone(),
        skip: Arc::new(AtomicBool::new(false)),
        is_tracking: true,
    };
    if let Some(state) = app.try_state::<AppState>() {
        *state.routine.lock().unwrap() = Some(active);
    }
    show_timer_window(app);
    let worker_app = app.clone();
    thread::spawn(move || {
        run_tracker(worker_app, routine_id, routine_type, phase, elapsed, cancel)
    });
}

fn run_tracker(
    app: AppHandle,
    routine_id: i64,
    routine_type: String,
    phase: RuntimePhase,
    elapsed: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
) {
    start_phase(&app, phase.id);
    emit_tracker_state(&app, routine_id, &routine_type, &phase, 0);
    loop {
        thread::sleep(Duration::from_secs(1));
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        let seconds = elapsed.fetch_add(1, Ordering::SeqCst) + 1;
        emit_tracker_state(&app, routine_id, &routine_type, &phase, seconds);
    }
}

fn run_routine(
    app: AppHandle,
    routine_id: i64,
    routine_type: String,
    phases: Vec<RuntimePhase>,
    current_phase: Arc<AtomicUsize>,
    remaining: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
) {
    for (index, phase) in phases.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        current_phase.store(index, Ordering::SeqCst);
        remaining.store(phase.duration_sec, Ordering::SeqCst);
        skip.store(false, Ordering::SeqCst);
        start_phase(&app, phase.id);
        emit_state(
            &app,
            routine_id,
            &routine_type,
            &phases,
            index,
            phase.duration_sec,
        );

        let mut status = "completed";
        while remaining.load(Ordering::SeqCst) > 0 {
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            thread::sleep(Duration::from_secs(1));
            if cancel.load(Ordering::SeqCst) {
                return;
            }
            if skip.swap(false, Ordering::SeqCst) && is_break(&phase.phase_type) {
                status = "skipped";
                break;
            }
            let secs_left = remaining.fetch_sub(1, Ordering::SeqCst) - 1;
            emit_state(&app, routine_id, &routine_type, &phases, index, secs_left);
        }
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        finish_phase(&app, phase.id, status);

        if let Some(next) = phases.get(index + 1) {
            notify_phase_start(&app, &routine_type, &next.phase_type);
        }
    }
    finish_completed(&app, routine_id, &routine_type);
}

pub fn cancel_routine(app: &AppHandle) -> bool {
    let active = app
        .try_state::<AppState>()
        .and_then(|state| state.routine.lock().unwrap().take());
    let Some(routine) = active else {
        return false;
    };
    routine.cancel.store(true, Ordering::SeqCst);
    let index = routine.current_phase.load(Ordering::SeqCst);
    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            if let Some(phase) = routine.phases.get(index) {
                let _ = db::finish_routine_phase(&pool, phase.id, "cancelled").await;
            }
            let _ = db::finish_routine(&pool, routine.routine_id, "cancelled").await;
        });
    }
    set_tray_tooltip(app, "Trackit — Idle");
    hide_timer_window(app);
    let _ = app.emit(CANCELLED_EVENT, ());
    true
}

/// Stops an open-ended activity and records it as completed rather than cancelled.
pub fn stop_tracker(app: &AppHandle) -> Result<(), String> {
    let active = app
        .try_state::<AppState>()
        .and_then(|state| state.routine.lock().unwrap().take());
    let routine = active.ok_or("No activity is running")?;
    if !routine.is_tracking {
        return Err("The active routine is not a tracker".into());
    }
    routine.cancel.store(true, Ordering::SeqCst);
    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            let _ = db::finish_routine_phase(&pool, routine.phases[0].id, "completed").await;
            let _ = db::finish_routine(&pool, routine.routine_id, "completed").await;
        });
    }
    set_tray_tooltip(app, "Trackit — Idle");
    hide_timer_window(app);
    let _ = app.emit(COMPLETED_EVENT, ());
    Ok(())
}

pub fn skip_break(app: &AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<AppState>()
        .ok_or("routine state not initialized")?;
    let guard = state.routine.lock().unwrap();
    let routine = guard.as_ref().ok_or("No routine is running")?;
    let index = routine.current_phase.load(Ordering::SeqCst);
    let phase = routine.phases.get(index).ok_or("No active phase")?;
    if !is_break(&phase.phase_type) {
        return Err("Only breaks can be skipped".into());
    }
    routine.skip.store(true, Ordering::SeqCst);
    Ok(())
}

pub fn get_routine_state(app: &AppHandle) -> Option<RoutineState> {
    let state = app.try_state::<AppState>()?;
    let guard = state.routine.lock().unwrap();
    let routine = guard.as_ref()?;
    let index = routine.current_phase.load(Ordering::SeqCst);
    if routine.is_tracking {
        Some(tracker_state(
            routine.routine_id,
            &routine.routine_type,
            &routine.phases[0],
            routine.remaining.load(Ordering::SeqCst),
        ))
    } else {
        Some(state_for(
            routine.routine_id,
            &routine.routine_type,
            &routine.phases,
            index,
            routine.remaining.load(Ordering::SeqCst),
        ))
    }
}

fn emit_state(
    app: &AppHandle,
    routine_id: i64,
    routine_type: &str,
    phases: &[RuntimePhase],
    index: usize,
    remaining: i64,
) {
    let state = state_for(routine_id, routine_type, phases, index, remaining);
    let _ = app.emit(TICK_EVENT, state.clone());
    set_tray_tooltip(
        app,
        &format!(
            "Trackit — {}: {} left",
            display_name(&state.phase_type),
            format_clock(remaining)
        ),
    );
}

fn state_for(
    routine_id: i64,
    routine_type: &str,
    phases: &[RuntimePhase],
    index: usize,
    remaining: i64,
) -> RoutineState {
    let phase = &phases[index];
    RoutineState {
        routine_id,
        routine_type: routine_type.to_owned(),
        phase_type: phase.phase_type.clone(),
        phase_index: index,
        phase_count: phases.len(),
        remaining_sec: remaining.max(0),
        phase_total_sec: phase.duration_sec,
        total_sec: phases.iter().map(|p| p.duration_sec).sum(),
        can_skip_phase: is_break(&phase.phase_type),
        is_tracking: false,
        elapsed_sec: (phase.duration_sec - remaining).max(0),
    }
}

fn emit_tracker_state(
    app: &AppHandle,
    routine_id: i64,
    routine_type: &str,
    phase: &RuntimePhase,
    elapsed: i64,
) {
    let state = tracker_state(routine_id, routine_type, phase, elapsed);
    let _ = app.emit(TICK_EVENT, state.clone());
    set_tray_tooltip(
        app,
        &format!("Trackit — Learning: {} elapsed", format_clock(elapsed)),
    );
}

fn tracker_state(
    routine_id: i64,
    routine_type: &str,
    phase: &RuntimePhase,
    elapsed: i64,
) -> RoutineState {
    RoutineState {
        routine_id,
        routine_type: routine_type.to_owned(),
        phase_type: phase.phase_type.clone(),
        phase_index: 0,
        phase_count: 1,
        remaining_sec: 0,
        phase_total_sec: 0,
        total_sec: 0,
        can_skip_phase: false,
        is_tracking: true,
        elapsed_sec: elapsed,
    }
}

fn finish_completed(app: &AppHandle, routine_id: i64, routine_type: &str) {
    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            let _ = db::finish_routine(&pool, routine_id, "completed").await;
        });
    }
    clear_state(app, routine_id);
    set_tray_tooltip(app, "Trackit — Idle");
    hide_timer_window(app);
    let _ = app.emit(COMPLETED_EVENT, ());
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("Routine complete")
        .body(format!(
            "Your {} routine finished.",
            display_name(routine_type)
        ))
        .show();
}

fn notify_phase_start(app: &AppHandle, routine_type: &str, phase_type: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title(format!("{} routine", display_name(routine_type)))
        .body(format!("{} starts now.", display_name(phase_type)))
        .show();
}

fn start_phase(app: &AppHandle, phase_id: i64) {
    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            let _ = db::start_routine_phase(&pool, phase_id).await;
        });
    }
}

fn finish_phase(app: &AppHandle, phase_id: i64, status: &str) {
    if let Ok(pool) = app.db() {
        tauri::async_runtime::block_on(async {
            let _ = db::finish_routine_phase(&pool, phase_id, status).await;
        });
    }
}

fn clear_state(app: &AppHandle, routine_id: i64) {
    if let Some(state) = app.try_state::<AppState>() {
        let mut guard = state.routine.lock().unwrap();
        if guard.as_ref().is_some_and(|r| r.routine_id == routine_id) {
            *guard = None;
        }
    }
}

fn is_break(phase_type: &str) -> bool {
    matches!(phase_type, "short_break" | "long_break")
}
pub fn display_name(value: &str) -> &str {
    match value {
        "short_break" => "Short break",
        "long_break" => "Long break",
        "focus" => "Focus",
        "relax" => "Relax",
        "meditation" => "Meditation",
        "timer" => "Timer",
        _ => value,
    }
}
fn format_clock(total_sec: i64) -> String {
    format!("{}:{:02}", total_sec / 60, total_sec % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifies_only_break_phases_as_skippable() {
        assert!(is_break("short_break"));
        assert!(is_break("long_break"));
        assert!(!is_break("focus"));
    }
}
