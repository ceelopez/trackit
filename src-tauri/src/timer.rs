//! Background guided-routine engine. The worker owns phase transitions while
//! the application state exposes a snapshot to every frontend window.
//!
//! Timing is measured, never accumulated. The worker derives the remaining time
//! from a monotonic clock on each poll rather than counting `sleep` calls, so it
//! neither drifts under load nor silently freezes when the machine suspends. The
//! whole timing policy lives in the pure [`evaluate`] function.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::{self, DbExt, RoutinePhaseRow};
use crate::state::lock_or_recover;
use crate::tray::{hide_timer_window, set_tray_tooltip, show_timer_window};

const TICK_EVENT: &str = "trackit://tick";
const COMPLETED_EVENT: &str = "trackit://completed";
const CANCELLED_EVENT: &str = "trackit://cancelled";
const DB_ERROR_EVENT: &str = "trackit://db-error";
const IDLE_TOOLTIP: &str = "Trackit — Idle";

/// How long the process must be frozen before we treat it as the user being away.
/// Comfortably above any scheduler hiccup, well below any intentional pause.
const AWAY_THRESHOLD_SEC: i64 = 30;

/// Worker poll interval. Short enough that Cancel and Skip feel immediate; the
/// emitted countdown is still throttled to once per displayed second.
const TICK_SLICE: Duration = Duration::from_millis(250);

// ---------------------------------------------------------------------------
// Timing policy
// ---------------------------------------------------------------------------

/// Pairs a monotonic reading with a wall-clock one so their divergence reveals
/// suspend.
///
/// `Instant` is intended to track awake time and generally does not advance while
/// the machine is suspended; `Utc::now()` always does. Elapsed time comes from the
/// former, and the gap between them is how long the process was frozen.
///
/// Whether a suspended machine advances the monotonic clock is platform- and
/// firmware-dependent, so this degrades gracefully rather than relying on it. If
/// the monotonic clock *did* advance through a sleep, `away_sec` reads ~0 and the
/// phase simply expires on its own — we lose the "you were away" signal, but the
/// credited time is still capped at what was planned, so the dashboard cannot be
/// inflated either way. Not inflating is the property that matters.
#[derive(Clone, Copy)]
pub struct PhaseClock {
    started_mono: Instant,
    started_wall: i64,
}

impl PhaseClock {
    pub fn start() -> Self {
        Self {
            started_mono: Instant::now(),
            started_wall: Utc::now().timestamp(),
        }
    }

    /// Seconds the process spent awake since `start`.
    pub fn mono_elapsed_sec(&self) -> i64 {
        self.started_mono.elapsed().as_secs() as i64
    }

    fn wall_elapsed_sec(&self) -> i64 {
        Utc::now().timestamp() - self.started_wall
    }

    /// Roughly how long the process was suspended. Clamped at 0 so a backwards
    /// wall-clock correction (NTP, manual change) never reads as time away.
    pub fn away_sec(&self) -> i64 {
        (self.wall_elapsed_sec() - self.mono_elapsed_sec()).max(0)
    }
}

/// Why a phase stopped running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseOutcome {
    Completed,
    Skipped,
    /// The machine was suspended long enough that the user was plainly away.
    Interrupted {
        away_sec: i64,
    },
}

impl PhaseOutcome {
    pub fn db_status(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Skipped => "skipped",
            Self::Interrupted { .. } => "interrupted",
        }
    }
}

/// What the worker should do after a poll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    Running { remaining_sec: i64 },
    Done(PhaseOutcome),
    Cancelled,
}

/// User intent sampled at the top of a poll.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signals {
    pub cancel: bool,
    pub skip: bool,
}

/// The entire timing policy of the app, as a pure function.
///
/// Every input is already a plain number, which is what makes the engine
/// testable without a clock abstraction or a sleeping test. Precedence is
/// deliberate and asserted in tests: cancel beats away beats skip beats expiry.
pub(crate) fn evaluate(
    duration_sec: i64,
    mono_elapsed_sec: i64,
    away_sec: i64,
    is_break: bool,
    signals: Signals,
    away_threshold_sec: i64,
) -> Tick {
    if signals.cancel {
        return Tick::Cancelled;
    }
    if away_sec > away_threshold_sec {
        return Tick::Done(PhaseOutcome::Interrupted { away_sec });
    }
    if signals.skip && is_break {
        return Tick::Done(PhaseOutcome::Skipped);
    }
    let remaining_sec = duration_sec - mono_elapsed_sec;
    if remaining_sec <= 0 {
        return Tick::Done(PhaseOutcome::Completed);
    }
    Tick::Running { remaining_sec }
}

/// Which statuses the tray/global "End" action should record, based on whether
/// the active item is an open-ended tracker or a timed routine.
///
/// A tracker has no planned end, so stopping it *is* completing it. Ending a
/// timed routine early is a cancellation.
pub(crate) fn end_status(is_tracking: bool) -> (&'static str, &'static str) {
    if is_tracking {
        ("completed", "completed")
    } else {
        ("cancelled", "cancelled")
    }
}

// ---------------------------------------------------------------------------
// Shapes
// ---------------------------------------------------------------------------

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
    /// Seconds the machine was suspended during this phase or tracker session.
    pub away_sec: i64,
    /// Emission timestamp, so a client can interpolate between ticks if it wants to.
    pub now_ms: i64,
    /// Set when a timer-path write to SQLite failed, so the UI can say so
    /// instead of silently recording nothing.
    pub db_error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbErrorEvent {
    pub what: String,
    pub message: String,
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

/// A non-empty phase sequence.
///
/// Constructing this is the only way to reach the engine, which is what makes
/// "first phase" and "some phase is current" true by construction rather than by
/// unchecked indexing.
#[derive(Clone)]
pub struct SessionPlan {
    phases: Vec<RuntimePhase>,
}

impl SessionPlan {
    pub fn new(phases: Vec<RuntimePhase>) -> Result<Self, String> {
        if phases.is_empty() {
            return Err("A routine needs at least one phase".into());
        }
        Ok(Self { phases })
    }

    pub fn phases(&self) -> &[RuntimePhase] {
        &self.phases
    }

    pub fn first(&self) -> &RuntimePhase {
        &self.phases[0]
    }

    /// The current phase, clamped. An out-of-range index means bookkeeping drifted,
    /// which should not be able to crash a snapshot read.
    pub fn phase_at(&self, index: usize) -> &RuntimePhase {
        let last = self.phases.len() - 1;
        &self.phases[index.min(last)]
    }

    pub fn len(&self) -> usize {
        self.phases.len()
    }

    pub fn total_sec(&self) -> i64 {
        self.phases.iter().map(|phase| phase.duration_sec).sum()
    }
}

pub struct ActiveRoutine {
    pub routine_id: i64,
    pub routine_type: String,
    pub plan: SessionPlan,
    pub current_phase: Arc<AtomicUsize>,
    /// Published snapshot of the countdown (or the count-up, when tracking).
    /// The monotonic clock is the source of truth; the worker publishes here so
    /// `get_routine_state` can answer without consulting the worker.
    pub remaining: Arc<AtomicI64>,
    pub away: Arc<AtomicI64>,
    pub cancel: Arc<AtomicBool>,
    pub skip: Arc<AtomicBool>,
    pub is_tracking: bool,
}

#[derive(Default)]
pub struct AppState {
    pub routine: Mutex<Option<ActiveRoutine>>,
    pub starting: AtomicBool,
    /// Latched most recent timer-path persistence failure, surfaced on every
    /// subsequent state snapshot so a failure persists in the UI rather than
    /// flashing past in a single event.
    pub last_db_error: Mutex<Option<String>>,
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

/// Cleanup that must happen even if the worker thread panics.
///
/// Deliberately does no database work: a panic inside `Drop` during unwind
/// aborts the process. Rows left `'running'` by a panicking worker are closed
/// out by `db::reconcile_orphans` on the next launch instead.
struct RoutineGuard {
    app: AppHandle,
    routine_id: i64,
}

impl Drop for RoutineGuard {
    fn drop(&mut self) {
        // A normal exit already cleared the state, so this only does anything
        // when the worker unwound unexpectedly.
        if !clear_state(&self.app, self.routine_id) {
            return;
        }
        eprintln!(
            "trackit: routine {} worker exited unexpectedly",
            self.routine_id
        );
        set_tray_tooltip(&self.app, IDLE_TOOLTIP);
        hide_timer_window(&self.app);
        let _ = self.app.emit(CANCELLED_EVENT, ());
    }
}

pub fn start_routine(
    app: &AppHandle,
    routine_id: i64,
    routine_type: String,
    phases: Vec<RuntimePhase>,
) -> Result<(), String> {
    let plan = SessionPlan::new(phases)?;
    let remaining = Arc::new(AtomicI64::new(plan.first().duration_sec));
    let current_phase = Arc::new(AtomicUsize::new(0));
    let away = Arc::new(AtomicI64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let skip = Arc::new(AtomicBool::new(false));
    let context = RoutineCtx {
        routine_id,
        routine_type: routine_type.clone(),
        plan: plan.clone(),
        current_phase: current_phase.clone(),
        remaining: remaining.clone(),
        away: away.clone(),
        cancel: cancel.clone(),
        skip: skip.clone(),
        is_tracking: false,
    };
    let state = app
        .try_state::<AppState>()
        .ok_or("routine state not initialized")?;
    *lock_or_recover(&state.routine) = Some(ActiveRoutine {
        routine_id,
        routine_type,
        plan,
        current_phase,
        remaining,
        away,
        cancel,
        skip,
        is_tracking: false,
    });
    show_timer_window(app);
    let worker_app = app.clone();
    thread::spawn(move || run_routine(worker_app, context));
    Ok(())
}

/// Starts an open-ended activity whose counter increases until the user stops it.
pub fn start_tracker(
    app: &AppHandle,
    routine_id: i64,
    routine_type: String,
    phase: RuntimePhase,
) -> Result<(), String> {
    let plan = SessionPlan::new(vec![phase])?;
    let elapsed = Arc::new(AtomicI64::new(0));
    let away = Arc::new(AtomicI64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let current_phase = Arc::new(AtomicUsize::new(0));
    let skip = Arc::new(AtomicBool::new(false));
    let context = RoutineCtx {
        routine_id,
        routine_type: routine_type.clone(),
        plan: plan.clone(),
        current_phase: current_phase.clone(),
        remaining: elapsed.clone(),
        away: away.clone(),
        cancel: cancel.clone(),
        skip: skip.clone(),
        is_tracking: true,
    };
    let state = app
        .try_state::<AppState>()
        .ok_or("routine state not initialized")?;
    *lock_or_recover(&state.routine) = Some(ActiveRoutine {
        routine_id,
        routine_type,
        plan,
        current_phase,
        remaining: elapsed,
        away,
        cancel,
        skip,
        is_tracking: true,
    });
    show_timer_window(app);
    let worker_app = app.clone();
    thread::spawn(move || run_tracker(worker_app, context));
    Ok(())
}

/// Everything a worker needs; mirrors the shared handles in `ActiveRoutine`.
struct RoutineCtx {
    routine_id: i64,
    routine_type: String,
    plan: SessionPlan,
    current_phase: Arc<AtomicUsize>,
    remaining: Arc<AtomicI64>,
    away: Arc<AtomicI64>,
    cancel: Arc<AtomicBool>,
    skip: Arc<AtomicBool>,
    is_tracking: bool,
}

fn run_routine(app: AppHandle, ctx: RoutineCtx) {
    let _guard = RoutineGuard {
        app: app.clone(),
        routine_id: ctx.routine_id,
    };
    for index in 0..ctx.plan.len() {
        let phase = ctx.plan.phase_at(index).clone();
        if ctx.cancel.load(Ordering::SeqCst) {
            return;
        }
        ctx.current_phase.store(index, Ordering::SeqCst);
        ctx.remaining.store(phase.duration_sec, Ordering::SeqCst);
        ctx.skip.store(false, Ordering::SeqCst);

        let clock = PhaseClock::start();
        start_phase(&app, phase.id);
        emit_state(&app, &ctx, index, phase.duration_sec, 0);

        let Some(outcome) = run_phase(&app, &ctx, index, &phase, clock) else {
            return; // cancelled; whoever cancelled owns the bookkeeping
        };
        let credited = clock.mono_elapsed_sec().min(phase.duration_sec);
        finish_phase(&app, phase.id, outcome.db_status(), credited);

        if let PhaseOutcome::Interrupted { away_sec } = outcome {
            finish_interrupted(&app, &ctx, index, away_sec);
            return;
        }
        if let Some(next) = ctx.plan.phases().get(index + 1) {
            notify_phase_start(&app, &ctx.routine_type, &next.phase_type);
        }
    }
    finish_completed(&app, ctx.routine_id, &ctx.routine_type);
}

/// Runs one phase to its conclusion. `None` means cancelled.
fn run_phase(
    app: &AppHandle,
    ctx: &RoutineCtx,
    index: usize,
    phase: &RuntimePhase,
    clock: PhaseClock,
) -> Option<PhaseOutcome> {
    let breakish = is_break(&phase.phase_type);
    let mut shown_sec = -1_i64;
    let mut shown_minute = -1_i64;
    loop {
        // Sampled at the top so a Skip pressed in the final moments of a break
        // is honoured rather than swallowed by the poll that follows it.
        let signals = Signals {
            cancel: ctx.cancel.load(Ordering::SeqCst),
            skip: ctx.skip.swap(false, Ordering::SeqCst),
        };
        let away = clock.away_sec();
        match evaluate(
            phase.duration_sec,
            clock.mono_elapsed_sec(),
            away,
            breakish,
            signals,
            AWAY_THRESHOLD_SEC,
        ) {
            Tick::Cancelled => return None,
            Tick::Done(outcome) => return Some(outcome),
            Tick::Running { remaining_sec } => {
                if remaining_sec != shown_sec {
                    shown_sec = remaining_sec;
                    ctx.remaining.store(remaining_sec, Ordering::SeqCst);
                    ctx.away.store(away, Ordering::SeqCst);
                    // The tray tooltip is an OS call; a minute's granularity is
                    // all it displays, so only rewrite it when that changes.
                    let minute = remaining_sec / 60;
                    let refresh_tray = minute != shown_minute;
                    shown_minute = minute;
                    emit_tick(app, ctx, index, remaining_sec, away, refresh_tray);
                }
                thread::sleep(TICK_SLICE);
            }
        }
    }
}

fn run_tracker(app: AppHandle, ctx: RoutineCtx) {
    let _guard = RoutineGuard {
        app: app.clone(),
        routine_id: ctx.routine_id,
    };
    let phase = ctx.plan.first().clone();
    let clock = PhaseClock::start();
    start_phase(&app, phase.id);
    emit_state(&app, &ctx, 0, 0, 0);

    let mut shown_sec = -1_i64;
    let mut shown_minute = -1_i64;
    loop {
        if ctx.cancel.load(Ordering::SeqCst) {
            return;
        }
        // An open-ended tracker is not ended by suspend — there is no planned
        // duration to blow through. The gap is simply not credited, which
        // `mono_elapsed_sec` gives us for free.
        let elapsed = clock.mono_elapsed_sec();
        let away = clock.away_sec();
        if elapsed != shown_sec {
            shown_sec = elapsed;
            ctx.remaining.store(elapsed, Ordering::SeqCst);
            ctx.away.store(away, Ordering::SeqCst);
            let minute = elapsed / 60;
            let refresh_tray = minute != shown_minute;
            shown_minute = minute;
            emit_tick(&app, &ctx, 0, elapsed, away, refresh_tray);
        }
        thread::sleep(TICK_SLICE);
    }
}

/// The SQLite writes still owed after an activity has been detached.
pub struct FinishTask {
    routine_id: i64,
    phase_id: i64,
    routine_status: &'static str,
    phase_status: &'static str,
    credited_sec: i64,
}

/// Ends the active activity **without touching the database**.
///
/// Split from persistence because the callers are latency-sensitive: sync Tauri
/// commands and tray menu handlers both run on the main thread, so doing a SQLite
/// write inline froze the UI. Detaching first also makes the interaction feel
/// instant and makes a double-click idempotent — the second call sees `None`.
///
/// `expect_tracker` asserts what the caller believes is running: `Some(true)` for
/// an open-ended tracker, `Some(false)` for a timed routine, `None` to accept
/// either. A mismatch restores the activity rather than discarding it.
pub fn detach_active(
    app: &AppHandle,
    expect_tracker: Option<bool>,
) -> Result<Option<FinishTask>, String> {
    let Some(routine) = take_active(app) else {
        return Ok(None);
    };
    if let Some(expected) = expect_tracker {
        if routine.is_tracking != expected {
            restore_active(app, routine);
            return Err(if expected {
                "The active routine is not an open-ended activity".into()
            } else {
                "An open-ended activity is running; stop it instead".into()
            });
        }
    }
    routine.cancel.store(true, Ordering::SeqCst);
    // A tracker has no planned end, so stopping it *is* completing it; ending a
    // timed routine early is a cancellation.
    let (routine_status, phase_status) = end_status(routine.is_tracking);
    let index = routine.current_phase.load(Ordering::SeqCst);
    let phase = routine.plan.phase_at(index);
    let task = FinishTask {
        routine_id: routine.routine_id,
        phase_id: phase.id,
        routine_status,
        phase_status,
        credited_sec: elapsed_credit(&routine, phase),
    };
    set_tray_tooltip(app, IDLE_TOOLTIP);
    hide_timer_window(app);
    let _ = app.emit(
        if routine.is_tracking {
            COMPLETED_EVENT
        } else {
            CANCELLED_EVENT
        },
        (),
    );
    Ok(Some(task))
}

/// Writes out what `detach_active` returned. Failures are surfaced through
/// `record` rather than propagated: the activity has already ended either way.
pub async fn persist_finish(app: &AppHandle, task: FinishTask) {
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            record(app, "closing out the routine", Err(error));
            return;
        }
    };
    record(
        app,
        "saving the phase result",
        db::finish_routine_phase(&pool, task.phase_id, task.phase_status, task.credited_sec).await,
    );
    record(
        app,
        "saving the routine result",
        db::finish_routine(&pool, task.routine_id, task.routine_status).await,
    );
}

/// Ends whatever is active from a context that cannot await — the tray menu.
/// Detaches synchronously, then persists on the async runtime.
pub fn end_active(app: &AppHandle) {
    match detach_active(app, None) {
        Ok(Some(task)) => {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move { persist_finish(&handle, task).await });
        }
        Ok(None) => {}
        Err(error) => eprintln!("trackit: could not end the active routine: {error}"),
    }
}

pub fn skip_break(app: &AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<AppState>()
        .ok_or("routine state not initialized")?;
    let guard = lock_or_recover(&state.routine);
    let routine = guard.as_ref().ok_or("No routine is running")?;
    let index = routine.current_phase.load(Ordering::SeqCst);
    let phase = routine.plan.phase_at(index);
    if !is_break(&phase.phase_type) {
        return Err("Only breaks can be skipped".into());
    }
    routine.skip.store(true, Ordering::SeqCst);
    Ok(())
}

pub fn get_routine_state(app: &AppHandle) -> Option<RoutineState> {
    let state = app.try_state::<AppState>()?;
    let guard = lock_or_recover(&state.routine);
    let routine = guard.as_ref()?;
    let published = routine.remaining.load(Ordering::SeqCst);
    let away = routine.away.load(Ordering::SeqCst);
    let mut snapshot = if routine.is_tracking {
        tracker_state(
            routine.routine_id,
            &routine.routine_type,
            routine.plan.first(),
            published,
            away,
        )
    } else {
        state_for(
            routine.routine_id,
            &routine.routine_type,
            &routine.plan,
            routine.current_phase.load(Ordering::SeqCst),
            published,
            away,
        )
    };
    snapshot.db_error = lock_or_recover(&state.last_db_error).clone();
    Some(snapshot)
}

// ---------------------------------------------------------------------------
// State plumbing
// ---------------------------------------------------------------------------

fn take_active(app: &AppHandle) -> Option<ActiveRoutine> {
    let state = app.try_state::<AppState>()?;
    // Bound rather than returned directly so the guard is dropped before `state`.
    let taken = lock_or_recover(&state.routine).take();
    taken
}

fn restore_active(app: &AppHandle, routine: ActiveRoutine) {
    if let Some(state) = app.try_state::<AppState>() {
        *lock_or_recover(&state.routine) = Some(routine);
    }
}

/// Awake seconds to credit an ended phase, capped at what was planned.
fn elapsed_credit(routine: &ActiveRoutine, phase: &RuntimePhase) -> i64 {
    if routine.is_tracking {
        return routine.remaining.load(Ordering::SeqCst).max(0);
    }
    let remaining = routine.remaining.load(Ordering::SeqCst);
    (phase.duration_sec - remaining).clamp(0, phase.duration_sec)
}

/// Clears the active routine if it is still the one identified by `routine_id`.
/// Returns whether it actually cleared, which is how `RoutineGuard` distinguishes
/// a panic from an orderly exit.
fn clear_state(app: &AppHandle, routine_id: i64) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let mut guard = lock_or_recover(&state.routine);
    if guard
        .as_ref()
        .is_some_and(|routine| routine.routine_id == routine_id)
    {
        *guard = None;
        return true;
    }
    false
}

/// Logs, latches, and announces a timer-path persistence failure.
///
/// Timer writes are best-effort — a failed write must not abort a running
/// routine — but they must never be silent. Before this funnel existed a routine
/// could run to completion and record nothing at all.
fn record(app: &AppHandle, what: &str, result: Result<(), String>) {
    let Err(message) = result else {
        return;
    };
    eprintln!("trackit: {what} failed: {message}");
    if let Some(state) = app.try_state::<AppState>() {
        *lock_or_recover(&state.last_db_error) = Some(format!("{what}: {message}"));
    }
    let _ = app.emit(
        DB_ERROR_EVENT,
        DbErrorEvent {
            what: what.to_owned(),
            message,
        },
    );
}

fn start_phase(app: &AppHandle, phase_id: i64) {
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            record(app, "starting the phase", Err(error));
            return;
        }
    };
    tauri::async_runtime::block_on(async {
        record(
            app,
            "starting the phase",
            db::start_routine_phase(&pool, phase_id).await,
        );
    });
}

fn finish_phase(app: &AppHandle, phase_id: i64, status: &str, credited_sec: i64) {
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            record(app, "saving the phase result", Err(error));
            return;
        }
    };
    tauri::async_runtime::block_on(async {
        record(
            app,
            "saving the phase result",
            db::finish_routine_phase(&pool, phase_id, status, credited_sec).await,
        );
    });
}

fn finish_routine_only(app: &AppHandle, routine_id: i64, status: &str) {
    let pool = match app.db() {
        Ok(pool) => pool,
        Err(error) => {
            record(app, "saving the routine result", Err(error));
            return;
        }
    };
    tauri::async_runtime::block_on(async {
        record(
            app,
            "saving the routine result",
            db::finish_routine(&pool, routine_id, status).await,
        );
    });
}

// ---------------------------------------------------------------------------
// Terminal transitions
// ---------------------------------------------------------------------------

fn finish_completed(app: &AppHandle, routine_id: i64, routine_type: &str) {
    finish_routine_only(app, routine_id, "completed");
    clear_state(app, routine_id);
    set_tray_tooltip(app, IDLE_TOOLTIP);
    hide_timer_window(app);
    let _ = app.emit(COMPLETED_EVENT, ());
    let spoken = format!("{} complete", display_name(routine_type));
    crate::ai::speak_if_enabled(app, &spoken);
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

/// Ends a routine that the machine slept through.
///
/// Resuming mid-phase would leave the remaining phases and their notifications
/// unrelated to real time, and auto-completing would credit the sleep as focus.
/// Ending it honestly — with only the awake seconds credited — is the one option
/// that keeps the dashboard truthful, and restarting is a single click.
fn finish_interrupted(app: &AppHandle, ctx: &RoutineCtx, index: usize, away_sec: i64) {
    finish_routine_only(app, ctx.routine_id, "interrupted");
    clear_state(app, ctx.routine_id);
    set_tray_tooltip(app, IDLE_TOOLTIP);
    hide_timer_window(app);
    let _ = app.emit(CANCELLED_EVENT, ());
    let phase = ctx.plan.phase_at(index);
    crate::ai::speak_if_enabled(app, "Routine interrupted");
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title("Routine interrupted")
        .body(format!(
            "Your {} routine ended because this device was asleep for {}.",
            display_name(&phase.phase_type),
            format_duration(away_sec)
        ))
        .show();
}

fn notify_phase_start(app: &AppHandle, routine_type: &str, phase_type: &str) {
    let spoken = format!("{} starts now", display_name(phase_type));
    crate::ai::speak_if_enabled(app, &spoken);
    use tauri_plugin_notification::NotificationExt;
    let _ = app
        .notification()
        .builder()
        .title(format!("{} routine", display_name(routine_type)))
        .body(format!("{} starts now.", display_name(phase_type)))
        .show();
}

// ---------------------------------------------------------------------------
// Emission
// ---------------------------------------------------------------------------

fn emit_state(app: &AppHandle, ctx: &RoutineCtx, index: usize, value: i64, away: i64) {
    emit_tick(app, ctx, index, value, away, true);
}

fn emit_tick(
    app: &AppHandle,
    ctx: &RoutineCtx,
    index: usize,
    value: i64,
    away: i64,
    refresh_tray: bool,
) {
    let tracking = ctx.is_tracking;
    let mut state = if tracking {
        tracker_state(
            ctx.routine_id,
            &ctx.routine_type,
            ctx.plan.first(),
            value,
            away,
        )
    } else {
        state_for(
            ctx.routine_id,
            &ctx.routine_type,
            &ctx.plan,
            index,
            value,
            away,
        )
    };
    if let Some(app_state) = app.try_state::<AppState>() {
        state.db_error = lock_or_recover(&app_state.last_db_error).clone();
    }
    let tooltip = if tracking {
        format!(
            "Trackit — {}: {} elapsed",
            display_name(&ctx.routine_type),
            format_clock(value)
        )
    } else {
        format!(
            "Trackit — {}: {} left",
            display_name(&state.phase_type),
            format_clock(value)
        )
    };
    let _ = app.emit(TICK_EVENT, state);
    if refresh_tray {
        set_tray_tooltip(app, &tooltip);
    }
}

fn state_for(
    routine_id: i64,
    routine_type: &str,
    plan: &SessionPlan,
    index: usize,
    remaining: i64,
    away_sec: i64,
) -> RoutineState {
    let phase = plan.phase_at(index);
    RoutineState {
        routine_id,
        routine_type: routine_type.to_owned(),
        phase_type: phase.phase_type.clone(),
        phase_index: index.min(plan.len() - 1),
        phase_count: plan.len(),
        remaining_sec: remaining.max(0),
        phase_total_sec: phase.duration_sec,
        total_sec: plan.total_sec(),
        can_skip_phase: is_break(&phase.phase_type),
        is_tracking: false,
        elapsed_sec: (phase.duration_sec - remaining).max(0),
        away_sec,
        now_ms: Utc::now().timestamp_millis(),
        db_error: None,
    }
}

fn tracker_state(
    routine_id: i64,
    routine_type: &str,
    phase: &RuntimePhase,
    elapsed: i64,
    away_sec: i64,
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
        away_sec,
        now_ms: Utc::now().timestamp_millis(),
        db_error: None,
    }
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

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
        "learning" => "Learning",
        "stopwatch" => "Stopwatch",
        "gaming" => "Gaming",
        _ => value,
    }
}

fn format_clock(total_sec: i64) -> String {
    format!("{}:{:02}", total_sec / 60, total_sec % 60)
}

fn format_duration(total_sec: i64) -> String {
    let minutes = total_sec / 60;
    match minutes {
        0 => format!("{total_sec}s"),
        1..=59 => format!("{minutes}m"),
        _ => format!("{}h {}m", minutes / 60, minutes % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOCUS: i64 = 25 * 60;

    fn phase(phase_type: &str, duration_sec: i64) -> RuntimePhase {
        RuntimePhase {
            id: 1,
            phase_type: phase_type.to_owned(),
            duration_sec,
        }
    }

    fn tick(duration: i64, elapsed: i64, away: i64, is_break: bool, signals: Signals) -> Tick {
        evaluate(
            duration,
            elapsed,
            away,
            is_break,
            signals,
            AWAY_THRESHOLD_SEC,
        )
    }

    #[test]
    fn identifies_only_break_phases_as_skippable() {
        assert!(is_break("short_break"));
        assert!(is_break("long_break"));
        assert!(!is_break("focus"));
    }

    #[test]
    fn counts_down_from_measured_elapsed_time() {
        assert_eq!(
            tick(FOCUS, 0, 0, false, Signals::default()),
            Tick::Running {
                remaining_sec: FOCUS
            }
        );
        assert_eq!(
            tick(FOCUS, 600, 0, false, Signals::default()),
            Tick::Running {
                remaining_sec: FOCUS - 600
            }
        );
    }

    #[test]
    fn completes_exactly_at_and_past_the_planned_duration() {
        assert_eq!(
            tick(FOCUS, FOCUS, 0, false, Signals::default()),
            Tick::Done(PhaseOutcome::Completed)
        );
        // A long poll can overshoot; that must not produce a negative countdown.
        assert_eq!(
            tick(FOCUS, FOCUS + 7, 0, false, Signals::default()),
            Tick::Done(PhaseOutcome::Completed)
        );
    }

    #[test]
    fn cancellation_outranks_every_other_signal() {
        let everything = Signals {
            cancel: true,
            skip: true,
        };
        assert_eq!(tick(FOCUS, FOCUS, 9_999, true, everything), Tick::Cancelled);
    }

    #[test]
    fn being_away_outranks_skip_and_expiry() {
        let skipping = Signals {
            cancel: false,
            skip: true,
        };
        assert_eq!(
            tick(FOCUS, FOCUS, 600, true, skipping),
            Tick::Done(PhaseOutcome::Interrupted { away_sec: 600 })
        );
    }

    #[test]
    fn only_breaks_respond_to_skip() {
        let skipping = Signals {
            cancel: false,
            skip: true,
        };
        assert_eq!(
            tick(300, 10, 0, true, skipping),
            Tick::Done(PhaseOutcome::Skipped)
        );
        assert_eq!(
            tick(FOCUS, 10, 0, false, skipping),
            Tick::Running {
                remaining_sec: FOCUS - 10
            }
        );
    }

    #[test]
    fn away_threshold_boundary_is_inclusive_of_running() {
        assert_eq!(
            tick(FOCUS, 10, AWAY_THRESHOLD_SEC, false, Signals::default()),
            Tick::Running {
                remaining_sec: FOCUS - 10
            }
        );
        assert_eq!(
            tick(FOCUS, 10, AWAY_THRESHOLD_SEC + 1, false, Signals::default()),
            Tick::Done(PhaseOutcome::Interrupted {
                away_sec: AWAY_THRESHOLD_SEC + 1
            })
        );
    }

    /// The regression this whole redesign exists for: sleeping through a focus
    /// phase must not be credited as having completed it.
    #[test]
    fn sleeping_through_a_focus_phase_interrupts_rather_than_completes() {
        // Awake for 5 minutes, then the lid closed for 40.
        let outcome = tick(FOCUS, 300, 40 * 60, false, Signals::default());
        assert_eq!(
            outcome,
            Tick::Done(PhaseOutcome::Interrupted { away_sec: 2_400 })
        );
        assert_eq!(
            PhaseOutcome::Interrupted { away_sec: 2_400 }.db_status(),
            "interrupted"
        );
    }

    #[test]
    fn a_backwards_wall_clock_never_reads_as_time_away() {
        let clock = PhaseClock {
            started_mono: Instant::now(),
            // Wall clock claims we started in the future.
            started_wall: Utc::now().timestamp() + 3_600,
        };
        assert_eq!(clock.away_sec(), 0);
    }

    #[test]
    fn rejects_an_empty_phase_plan() {
        assert!(SessionPlan::new(Vec::new()).is_err());
        assert!(SessionPlan::new(vec![phase("focus", FOCUS)]).is_ok());
    }

    #[test]
    fn clamps_an_out_of_range_phase_index() {
        let plan =
            SessionPlan::new(vec![phase("focus", FOCUS), phase("short_break", 300)]).unwrap();
        assert_eq!(plan.phase_at(99).phase_type, "short_break");
        let snapshot = state_for(1, "focus", &plan, 99, 0, 0);
        assert_eq!(snapshot.phase_index, 1);
        assert_eq!(snapshot.phase_count, 2);
        assert_eq!(snapshot.total_sec, FOCUS + 300);
    }

    #[test]
    fn ending_a_tracker_completes_it_while_ending_a_routine_cancels_it() {
        assert_eq!(end_status(true), ("completed", "completed"));
        assert_eq!(end_status(false), ("cancelled", "cancelled"));
        assert_eq!(display_name("stopwatch"), "Stopwatch");
        assert_eq!(display_name("gaming"), "Gaming");
    }

    /// Drives a two-round focus plan through `evaluate` and asserts the sequence
    /// of phase outcomes, covering transitions without spawning a thread.
    #[test]
    fn walks_a_two_round_plan_completing_focus_and_skipping_one_break() {
        let plan = SessionPlan::new(vec![
            phase("focus", FOCUS),
            phase("short_break", 300),
            phase("focus", FOCUS),
            phase("long_break", 900),
        ])
        .unwrap();
        // Per phase: elapsed seconds and whether the user pressed Skip.
        let script = [(FOCUS, false), (12, true), (FOCUS, false), (900, false)];
        let outcomes: Vec<PhaseOutcome> = plan
            .phases()
            .iter()
            .zip(script)
            .map(|(phase, (elapsed, skip))| {
                match tick(
                    phase.duration_sec,
                    elapsed,
                    0,
                    is_break(&phase.phase_type),
                    Signals {
                        cancel: false,
                        skip,
                    },
                ) {
                    Tick::Done(outcome) => outcome,
                    other => panic!("expected the phase to finish, got {other:?}"),
                }
            })
            .collect();
        assert_eq!(
            outcomes,
            vec![
                PhaseOutcome::Completed,
                PhaseOutcome::Skipped,
                PhaseOutcome::Completed,
                PhaseOutcome::Completed,
            ]
        );
    }

    #[test]
    fn formats_away_durations_for_humans() {
        assert_eq!(format_duration(45), "45s");
        assert_eq!(format_duration(40 * 60), "40m");
        assert_eq!(format_duration(3 * 3600 + 25 * 60), "3h 25m");
    }
}
