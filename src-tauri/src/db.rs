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

pub async fn finish_routine_phase(pool: &SqlitePool, id: i64, status: &str) -> Result<(), String> {
    let end = Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE routine_phases SET status = ?1, end_time = ?2, \
         actual_duration_sec = CASE WHEN start_time IS NULL THEN 0 ELSE CAST((julianday(?2) - julianday(start_time)) * 86400 AS INTEGER) END \
         WHERE id = ?3",
    )
        .bind(status)
        .bind(end)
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
    })
}

pub async fn save_settings(
    pool: &SqlitePool,
    daily_goal_min: i64,
    favorite_threshold: i64,
) -> Result<(), String> {
    for (key, value) in [
        ("daily_goal_min", daily_goal_min),
        ("favorite_threshold", favorite_threshold),
    ] {
        sqlx::query("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(key)
            .bind(value.to_string())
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

    #[test]
    fn migrations_create_command_platform_without_losing_legacy_tables() {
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
                "SELECT name FROM sqlite_master WHERE type='table' AND name IN ('sessions','routines','launcher_commands','workflows','workflow_triggers','captures','capture_categories') ORDER BY name"
            ).fetch_all(&pool).await.unwrap();
            assert_eq!(tables.len(), 7);
            let categories: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM capture_categories")
                .fetch_one(&pool)
                .await
                .unwrap();
            assert!(categories.0 >= 3);
            let builtins: (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM launcher_commands WHERE source_kind='builtin'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(builtins.0 >= 10);
            pool.close().await;
        });
        let _ = std::fs::remove_file(path);
    }
}
