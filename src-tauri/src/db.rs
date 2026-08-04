//! Local session history, owned directly via `sqlx`.
//!
//! The pool is created once during app setup (see `connect`) and stored in
//! `DbState` so command handlers and the timer engine can share it. Schema is
//! applied through `sqlx::migrate!` from `src-tauri/migrations`.

use chrono::{Duration, Local, NaiveDate, Utc};
use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use tauri::{AppHandle, Manager};

#[derive(Clone)]
pub struct NewPhase<'a> {
    pub phase_type: &'a str,
    pub duration_sec: i64,
}

#[derive(Clone)]
pub struct RoutinePhaseRow {
    pub id: i64,
    pub phase_index: i64,
    pub phase_type: String,
    pub planned_duration_sec: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BehaviorUsage {
    pub behavior: String,
    pub uses: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub daily_goal_min: i64,
    pub favorite_threshold: i64,
    /// AI / STT / TTS toggles + endpoints. Stored as strings in the settings
    /// table; surfaced as concrete types here for the frontend.
    pub ai_enabled: bool,
    pub ai_ollama_url: String,
    pub ai_ollama_model: String,
    pub stt_enabled: bool,
    pub stt_url: String,
    pub tts_enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentActivity {
    pub kind: String,
    pub started_at: String,
    pub status: String,
    pub duration_sec: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub today_sec: i64,
    pub month_sec: i64,
    pub today_count: i64,
    pub month_count: i64,
    pub daily_goal_min: i64,
    pub current_streak: i64,
    pub recent: Vec<RecentActivity>,
}

/// A `?Send + Sync` handle to the SQLite pool, shared across the app.
#[derive(Clone)]
pub struct Db(pub SqlitePool);

/// Convenience for commands: `app.db()?`.
pub trait DbExt {
    fn db(&self) -> Result<SqlitePool, String>;
}

impl<R: tauri::Runtime> DbExt for tauri::AppHandle<R> {
    fn db(&self) -> Result<SqlitePool, String> {
        Ok(self
            .try_state::<Db>()
            .ok_or("database not initialized")?
            .0
            .clone())
    }
}

/// Opens (creating if needed) the SQLite database and runs migrations.
/// Call once from `setup()`. The DB file lives in the OS app-config dir.
pub async fn connect(app: &AppHandle) -> Result<Db, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("app config dir: {e}"))?;
    std::fs::create_dir_all(&config_dir).map_err(|e| format!("create config dir: {e}"))?;

    let db_path = config_dir.join("trackit.db");

    // Build connect options directly from the file path rather than parsing a
    // `sqlite://` URL string, to avoid platform-specific path escaping.
    let options = SqliteConnectOptions::new()
        .filename(&db_path)
        .create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .map_err(|e| e.to_string())?;

    // Run embedded migrations (src-tauri/migrations/*.sql).
    sqlx::migrate!()
        .run(&pool)
        .await
        .map_err(|e| format!("migration: {e}"))?;

    Ok(Db(pool))
}

/// Creates a routine and all of its phases before the background engine starts.
pub async fn insert_routine(
    pool: &SqlitePool,
    routine_type: &str,
    phases: &[NewPhase<'_>],
) -> Result<(i64, Vec<RoutinePhaseRow>), String> {
    let total: i64 = phases.iter().map(|phase| phase.duration_sec).sum();
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    let routine: (i64,) = sqlx::query_as(
        "INSERT INTO routines (routine_type, planned_duration_sec, start_time, status) \
         VALUES (?1, ?2, ?3, 'running') RETURNING id",
    )
    .bind(routine_type)
    .bind(total)
    .bind(&now)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    let mut rows = Vec::with_capacity(phases.len());
    for (index, phase) in phases.iter().enumerate() {
        let row: (i64,) = sqlx::query_as(
            "INSERT INTO routine_phases (routine_id, phase_index, phase_type, planned_duration_sec, status) \
             VALUES (?1, ?2, ?3, ?4, 'pending') RETURNING id",
        )
        .bind(routine.0)
        .bind(index as i64)
        .bind(phase.phase_type)
        .bind(phase.duration_sec)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        rows.push(RoutinePhaseRow {
            id: row.0,
            phase_index: index as i64,
            phase_type: phase.phase_type.to_owned(),
            planned_duration_sec: phase.duration_sec,
        });
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok((routine.0, rows))
}

pub async fn start_routine_phase(pool: &SqlitePool, id: i64) -> Result<(), String> {
    sqlx::query("UPDATE routine_phases SET status = 'running', start_time = ?1 WHERE id = ?2")
        .bind(Utc::now().to_rfc3339())
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Closes out a phase, crediting exactly `actual_duration_sec`.
///
/// The caller passes the credited time rather than letting SQL derive it from
/// `julianday(end) - julianday(start_time)`. That derivation measured *wall*
/// time, so suspending the machine mid-phase credited the sleep as focus and
/// inflated the dashboard, period totals, and streak. The timer engine measures
/// awake time on a monotonic clock (see `timer::PhaseClock`) and reports it here.
pub async fn finish_routine_phase(
    pool: &SqlitePool,
    id: i64,
    status: &str,
    actual_duration_sec: i64,
) -> Result<(), String> {
    sqlx::query(
        "UPDATE routine_phases SET status = ?1, end_time = ?2, actual_duration_sec = ?3 \
         WHERE id = ?4",
    )
    .bind(status)
    .bind(Utc::now().to_rfc3339())
    .bind(actual_duration_sec.max(0))
    .bind(id)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub async fn finish_routine(pool: &SqlitePool, id: i64, status: &str) -> Result<(), String> {
    sqlx::query("UPDATE routines SET status = ?1, end_time = ?2 WHERE id = ?3")
        .bind(status)
        .bind(Utc::now().to_rfc3339())
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// How many rows a `reconcile_orphans` pass closed out.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub routines: u64,
    pub phases: u64,
    pub sessions: u64,
}

impl ReconcileReport {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Closes out rows left mid-flight by a crash, force-quit, or power loss.
///
/// Without this, a killed process leaves `status = 'running'` rows forever: they
/// are excluded from every dashboard query (which all filter `status != 'running'`)
/// and, for routines, they make the in-memory start guard disagree with the DB.
///
/// Interrupted work is credited **zero** seconds. The alternative — deriving
/// elapsed time from `start_time` — would award a crash three days ago with three
/// days of focus. Losing a few real minutes is the safe direction to err.
///
/// Idempotent: runs on every launch, and a second pass reports nothing.
pub async fn reconcile_orphans(pool: &SqlitePool) -> Result<ReconcileReport, String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    // Phases first: routines are the parent, and crediting 0 here is what keeps
    // the interrupted routine out of the totals.
    let phases = sqlx::query(
        "UPDATE routine_phases SET status = 'interrupted', \
         end_time = COALESCE(end_time, start_time), \
         actual_duration_sec = COALESCE(actual_duration_sec, 0) \
         WHERE status = 'running'",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?
    .rows_affected();

    let routines = sqlx::query(
        "UPDATE routines SET status = 'interrupted', \
         end_time = COALESCE(end_time, start_time) WHERE status = 'running'",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?
    .rows_affected();

    // The legacy Pomodoro table is still read by dashboard/streak queries.
    let sessions = sqlx::query(
        "UPDATE sessions SET status = 'interrupted', \
         end_time = COALESCE(end_time, start_time) WHERE status = 'running'",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?
    .rows_affected();

    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(ReconcileReport {
        routines,
        phases,
        sessions,
    })
}

/// Counts launches across new routines and the legacy Pomodoro sessions table.
pub async fn behavior_usage(pool: &SqlitePool) -> Result<Vec<BehaviorUsage>, String> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT behavior, SUM(uses) FROM ( \
           SELECT routine_type AS behavior, COUNT(*) AS uses FROM routines GROUP BY routine_type \
           UNION ALL \
           SELECT CASE WHEN session_type = 'pomodoro' THEN 'focus' ELSE session_type END AS behavior, COUNT(*) AS uses FROM sessions GROUP BY session_type \
         ) GROUP BY behavior",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(rows
        .into_iter()
        .map(|(behavior, uses)| BehaviorUsage { behavior, uses })
        .collect())
}

pub async fn app_settings(pool: &SqlitePool) -> Result<AppSettings, String> {
    Ok(AppSettings {
        daily_goal_min: setting_i64(pool, "daily_goal_min", 60).await?,
        favorite_threshold: setting_i64(pool, "favorite_threshold", 3).await?,
        ai_enabled: setting_bool(pool, "ai_enabled").await,
        ai_ollama_url: setting_str(pool, "ai_ollama_url", "http://localhost:11434").await?,
        ai_ollama_model: setting_str(pool, "ai_ollama_model", "qwen2.5:7b").await?,
        stt_enabled: setting_bool(pool, "stt_enabled").await,
        stt_url: setting_str(pool, "stt_url", "http://localhost:8000/v1").await?,
        tts_enabled: setting_bool(pool, "tts_enabled").await,
    })
}

pub async fn save_settings(
    pool: &SqlitePool,
    daily_goal_min: i64,
    favorite_threshold: i64,
    ai_enabled: bool,
    ai_ollama_url: &str,
    ai_ollama_model: &str,
    stt_enabled: bool,
    stt_url: &str,
    tts_enabled: bool,
) -> Result<(), String> {
    for (key, value) in [
        ("daily_goal_min", daily_goal_min.to_string()),
        ("favorite_threshold", favorite_threshold.to_string()),
        ("ai_enabled", ai_enabled.to_string()),
        ("ai_ollama_url", ai_ollama_url.to_string()),
        ("ai_ollama_model", ai_ollama_model.to_string()),
        ("stt_enabled", stt_enabled.to_string()),
        ("stt_url", stt_url.to_string()),
        ("tts_enabled", tts_enabled.to_string()),
    ] {
        sqlx::query("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(key)
            .bind(value)
            .execute(pool)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

async fn setting_i64(pool: &SqlitePool, key: &str, default: i64) -> Result<i64, String> {
    let value: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(value
        .and_then(|(value,)| value.parse().ok())
        .unwrap_or(default))
}

async fn setting_str(pool: &SqlitePool, key: &str, default: &str) -> Result<String, String> {
    let value: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(value.map(|(v,)| v).unwrap_or_else(|| default.to_owned()))
}

/// Reads a setting as a bool. Anything other than literal "true" is false.
async fn setting_bool(pool: &SqlitePool, key: &str) -> bool {
    setting_str(pool, key, "false").await.unwrap_or_default() == "true"
}

pub async fn dashboard(pool: &SqlitePool) -> Result<Dashboard, String> {
    let settings = app_settings(pool).await?;
    let (today_sec, today_count) = period_totals(
        pool,
        "date(start_time, 'localtime') = date('now', 'localtime')",
    )
    .await?;
    let (month_sec, month_count) = period_totals(
        pool,
        "strftime('%Y-%m', start_time, 'localtime') = strftime('%Y-%m', 'now', 'localtime')",
    )
    .await?;
    let recent_rows: Vec<(String, String, String, i64)> = sqlx::query_as(
        "SELECT kind, started_at, status, duration_sec FROM ( \
           SELECT routine_type AS kind, start_time AS started_at, status, COALESCE((SELECT SUM(actual_duration_sec) FROM routine_phases WHERE routine_id = routines.id), 0) AS duration_sec FROM routines WHERE status != 'running' \
           UNION ALL \
           SELECT CASE WHEN session_type = 'pomodoro' THEN 'focus' ELSE session_type END, start_time, status, duration_min * 60 FROM sessions WHERE status != 'running' \
         ) ORDER BY started_at DESC LIMIT 6",
    ).fetch_all(pool).await.map_err(|e| e.to_string())?;
    Ok(Dashboard {
        today_sec,
        month_sec,
        today_count,
        month_count,
        daily_goal_min: settings.daily_goal_min,
        current_streak: current_streak(pool, settings.daily_goal_min * 60).await?,
        recent: recent_rows
            .into_iter()
            .map(|(kind, started_at, status, duration_sec)| RecentActivity {
                kind,
                started_at,
                status,
                duration_sec,
            })
            .collect(),
    })
}

async fn period_totals(pool: &SqlitePool, predicate: &str) -> Result<(i64, i64), String> {
    let query = format!(
        "SELECT COALESCE(SUM(duration_sec), 0), COALESCE(SUM(item_count), 0) FROM ( \
           SELECT COALESCE(SUM(actual_duration_sec), 0) AS duration_sec, COUNT(DISTINCT routine_id) AS item_count FROM routine_phases WHERE status != 'running' AND routine_id IN (SELECT id FROM routines WHERE {predicate}) \
           UNION ALL \
           SELECT COALESCE(SUM(duration_min * 60), 0), COUNT(*) FROM sessions WHERE status != 'running' AND {predicate} \
         )"
    );
    sqlx::query_as(&query)
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())
}

async fn current_streak(pool: &SqlitePool, daily_goal_sec: i64) -> Result<i64, String> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT day, SUM(duration_sec) FROM ( \
           SELECT date(r.start_time, 'localtime') AS day, COALESCE(SUM(p.actual_duration_sec), 0) AS duration_sec FROM routines r JOIN routine_phases p ON p.routine_id = r.id WHERE r.status != 'running' GROUP BY r.id \
           UNION ALL \
           SELECT date(start_time, 'localtime'), duration_min * 60 FROM sessions WHERE status != 'running' \
         ) GROUP BY day",
    ).fetch_all(pool).await.map_err(|e| e.to_string())?;
    let totals: std::collections::HashMap<NaiveDate, i64> = rows
        .into_iter()
        .filter_map(|(day, seconds)| {
            NaiveDate::parse_from_str(&day, "%Y-%m-%d")
                .ok()
                .map(|day| (day, seconds))
        })
        .collect();
    let mut date = Local::now().date_naive();
    let mut streak = 0;
    while totals.get(&date).copied().unwrap_or_default() >= daily_goal_sec {
        streak += 1;
        date -= Duration::days(1);
    }
    Ok(streak)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh migrated database per test.
    ///
    /// `max_connections(1)` is mandatory with `in_memory`: each new connection
    /// would otherwise open its own empty database and see none of the schema.
    async fn test_pool() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().in_memory(true))
            .await
            .expect("in-memory pool");
        sqlx::migrate!().run(&pool).await.expect("migrations");
        pool
    }

    async fn phase_row(pool: &SqlitePool, id: i64) -> (String, Option<i64>, Option<String>) {
        sqlx::query_as(
            "SELECT status, actual_duration_sec, end_time FROM routine_phases WHERE id = ?1",
        )
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("phase row")
    }

    #[test]
    fn credits_exactly_the_reported_duration_not_the_wall_clock_span() {
        tauri::async_runtime::block_on(async {
            let pool = test_pool().await;
            let (_, phases) = insert_routine(
                &pool,
                "focus",
                &[NewPhase {
                    phase_type: "focus",
                    duration_sec: 1_500,
                }],
            )
            .await
            .unwrap();
            let phase_id = phases[0].id;

            // Backdate the start by an hour: the old implementation derived the
            // credit from julianday(end) - julianday(start) and would bill all
            // 3600 seconds, which is how suspending the machine inflated focus time.
            sqlx::query("UPDATE routine_phases SET start_time = ?1 WHERE id = ?2")
                .bind((Utc::now() - Duration::hours(1)).to_rfc3339())
                .bind(phase_id)
                .execute(&pool)
                .await
                .unwrap();

            finish_routine_phase(&pool, phase_id, "completed", 900)
                .await
                .unwrap();
            let (status, credited, end_time) = phase_row(&pool, phase_id).await;
            assert_eq!(status, "completed");
            assert_eq!(credited, Some(900));
            assert!(end_time.is_some());
            pool.close().await;
        });
    }

    #[test]
    fn never_credits_a_negative_duration() {
        tauri::async_runtime::block_on(async {
            let pool = test_pool().await;
            let (_, phases) = insert_routine(
                &pool,
                "timer",
                &[NewPhase {
                    phase_type: "timer",
                    duration_sec: 60,
                }],
            )
            .await
            .unwrap();
            finish_routine_phase(&pool, phases[0].id, "cancelled", -5)
                .await
                .unwrap();
            assert_eq!(phase_row(&pool, phases[0].id).await.1, Some(0));
            pool.close().await;
        });
    }

    #[test]
    fn reconciles_routines_phases_and_sessions_left_running() {
        tauri::async_runtime::block_on(async {
            let pool = test_pool().await;
            let (routine_id, phases) = insert_routine(
                &pool,
                "focus",
                &[
                    NewPhase {
                        phase_type: "focus",
                        duration_sec: 1_500,
                    },
                    NewPhase {
                        phase_type: "short_break",
                        duration_sec: 300,
                    },
                ],
            )
            .await
            .unwrap();
            // Simulate a crash: phase one running, nothing closed out.
            start_routine_phase(&pool, phases[0].id).await.unwrap();
            sqlx::query(
                "INSERT INTO sessions (session_type, duration_min, start_time, status) \
                 VALUES ('pomodoro', 25, ?1, 'running')",
            )
            .bind(Utc::now().to_rfc3339())
            .execute(&pool)
            .await
            .unwrap();

            let report = reconcile_orphans(&pool).await.unwrap();
            assert_eq!(report.routines, 1);
            assert_eq!(report.phases, 1);
            assert_eq!(report.sessions, 1);

            let (status, credited, end_time) = phase_row(&pool, phases[0].id).await;
            assert_eq!(status, "interrupted");
            assert_eq!(credited, Some(0), "interrupted work must credit nothing");
            assert!(end_time.is_some());
            let routine: (String,) = sqlx::query_as("SELECT status FROM routines WHERE id = ?1")
                .bind(routine_id)
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(routine.0, "interrupted");
            pool.close().await;
        });
    }

    #[test]
    fn reconciliation_is_idempotent() {
        tauri::async_runtime::block_on(async {
            let pool = test_pool().await;
            let (_, phases) = insert_routine(
                &pool,
                "focus",
                &[NewPhase {
                    phase_type: "focus",
                    duration_sec: 1_500,
                }],
            )
            .await
            .unwrap();
            start_routine_phase(&pool, phases[0].id).await.unwrap();

            assert!(!reconcile_orphans(&pool).await.unwrap().is_empty());
            // It runs on every launch, so a second pass must be a no-op.
            assert!(reconcile_orphans(&pool).await.unwrap().is_empty());
            pool.close().await;
        });
    }

    /// The metric this whole redesign protects: an interrupted routine must
    /// contribute only its credited awake seconds to the dashboard.
    #[test]
    fn dashboard_credits_only_awake_seconds_of_an_interrupted_routine() {
        tauri::async_runtime::block_on(async {
            let pool = test_pool().await;
            let (routine_id, phases) = insert_routine(
                &pool,
                "focus",
                &[NewPhase {
                    phase_type: "focus",
                    duration_sec: 1_500,
                }],
            )
            .await
            .unwrap();
            start_routine_phase(&pool, phases[0].id).await.unwrap();
            // Awake for 10 minutes, then the machine slept through the rest.
            finish_routine_phase(&pool, phases[0].id, "interrupted", 600)
                .await
                .unwrap();
            finish_routine(&pool, routine_id, "interrupted")
                .await
                .unwrap();

            let dashboard = dashboard(&pool).await.unwrap();
            assert_eq!(dashboard.today_sec, 600);
            assert_eq!(dashboard.today_count, 1);
            assert_eq!(dashboard.recent.len(), 1);
            assert_eq!(dashboard.recent[0].status, "interrupted");
            assert_eq!(dashboard.recent[0].duration_sec, 600);
            pool.close().await;
        });
    }

    #[test]
    fn capture_to_todo_migration_preserves_existing_ideas() {
        tauri::async_runtime::block_on(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(
                    SqliteConnectOptions::new()
                        .filename(":memory:")
                        .create_if_missing(true),
                )
                .await
                .unwrap();
            sqlx::raw_sql(
                "CREATE TABLE capture_categories (
                   id TEXT PRIMARY KEY,name TEXT NOT NULL,color TEXT NOT NULL,
                   created_at TEXT NOT NULL,updated_at TEXT NOT NULL
                 );
                 CREATE TABLE captures (
                   id INTEGER PRIMARY KEY AUTOINCREMENT,capture_type TEXT NOT NULL,
                   content TEXT NOT NULL,source_app TEXT,project_id TEXT,category_id TEXT,
                   tags TEXT NOT NULL DEFAULT '[]',created_at TEXT NOT NULL
                 );
                 CREATE INDEX idx_captures_created_at ON captures(created_at DESC);
                 CREATE INDEX idx_captures_category_id ON captures(category_id);
                 CREATE TABLE launcher_commands (
                   id TEXT PRIMARY KEY,title TEXT NOT NULL,description TEXT NOT NULL,
                   keywords TEXT NOT NULL,category TEXT NOT NULL,icon TEXT NOT NULL,
                   action_ref TEXT NOT NULL,updated_at TEXT
                 );
                 INSERT INTO capture_categories VALUES
                   ('ideas','Ideas','#78b9e8','now','now');
                 INSERT INTO captures
                   (capture_type,content,category_id,tags,created_at)
                   VALUES ('text','Keep this idea','ideas','[]','now');
                 INSERT INTO launcher_commands VALUES
                   ('system.capture','Quick capture','','[]','Create','+','capture','now');
                 INSERT INTO launcher_commands VALUES
                   ('system.dashboard','Creative review','','[]','Insights','D','dashboard','now');",
            )
            .execute(&pool)
            .await
            .unwrap();

            sqlx::raw_sql(include_str!(
                "../migrations/20260730000008_convert_captures_to_todos.sql"
            ))
            .execute(&pool)
            .await
            .unwrap();

            let todo: (String, String, Option<String>) =
                sqlx::query_as("SELECT content,todo_type,completed_at FROM todos")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(todo.0, "Keep this idea");
            assert_eq!(todo.1, "text");
            assert!(todo.2.is_none());
            let category: (String,) = sqlx::query_as("SELECT name FROM todo_categories")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert_eq!(category.0, "Ideas");
            pool.close().await;
        });
    }

    #[test]
    fn migrations_remove_workflows_without_losing_core_data_tables() {
        let path =
            std::env::temp_dir().join(format!("trackit-migration-{}.db", uuid::Uuid::new_v4()));
        tauri::async_runtime::block_on(async {
            let pool = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(
                    SqliteConnectOptions::new()
                        .filename(&path)
                        .create_if_missing(true),
                )
                .await
                .unwrap();
            sqlx::migrate!().run(&pool).await.unwrap();
            let tables: Vec<(String,)> = sqlx::query_as(
                "SELECT name FROM sqlite_master WHERE type='table' AND name IN ('sessions','routines','launcher_commands','workflows','workflow_triggers','todos','todo_categories') ORDER BY name"
            ).fetch_all(&pool).await.unwrap();
            assert_eq!(tables.len(), 5);
            let removed: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' \
                 AND name IN ('workflows','workflow_runs','workflow_step_runs', \
                 'workflow_triggers','workflow_grants','extensions','extension_permissions')",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(removed.0, 0);
            let categories: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM todo_categories")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert!(categories.0 >= 3);
            let completed_column: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM pragma_table_info('todos') WHERE name='completed_at'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(completed_column.0, 1);
            let todo_command: (String, String) = sqlx::query_as(
                "SELECT title,action_ref FROM launcher_commands WHERE id='system.todos'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(todo_command, ("Todo list".into(), "todos".into()));
            let dashboard_command: (String,) =
                sqlx::query_as("SELECT title FROM launcher_commands WHERE id='system.dashboard'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(dashboard_command.0, "Dashboard");
            let stopwatch_command: (String, String, String) = sqlx::query_as(
                "SELECT title,action_ref,category FROM launcher_commands WHERE id='builtin.stopwatch'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                stopwatch_command,
                ("Stopwatch".into(), "stopwatch".into(), "Tools".into())
            );
            let timer_category: (String,) =
                sqlx::query_as("SELECT category FROM launcher_commands WHERE id='builtin.timer'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(timer_category.0, "Tools");
            let gaming_command: (String, String, String) = sqlx::query_as(
                "SELECT title,action_ref,category FROM launcher_commands WHERE id='builtin.gaming'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert_eq!(
                gaming_command,
                ("Gaming".into(), "gaming".into(), "Capacity".into())
            );
            let built_in_themes: Vec<(String, String)> =
                sqlx::query_as("SELECT id,name FROM themes WHERE built_in=1 ORDER BY id")
                    .fetch_all(&pool)
                    .await
                    .unwrap();
            assert_eq!(
                built_in_themes,
                vec![
                    ("catppuccin-mocha".into(), "Catppuccin Mocha".into()),
                    ("cyberpunk-pink".into(), "Cyberpunk Pink".into()),
                    ("light-graphite".into(), "Light Graphite".into()),
                    ("nord".into(), "Nord".into()),
                ]
            );
            let active_theme: (String,) =
                sqlx::query_as("SELECT value FROM settings WHERE key='active_theme'")
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(active_theme.0, "nord");
            let builtins: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM launcher_commands WHERE source_kind='builtin'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(builtins.0 >= 11);
            pool.close().await;
        });
        let _ = std::fs::remove_file(path);
    }
}
