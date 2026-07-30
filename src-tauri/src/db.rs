//! Local session history, owned directly via `sqlx`.
//!
//! The pool is created once during app setup (see `connect`) and stored in
//! `DbState` so command handlers and the timer engine can share it. Schema is
//! applied through `sqlx::migrate!` from `src-tauri/migrations`.

use chrono::Utc;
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
