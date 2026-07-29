//! Local session history, owned directly via `sqlx`.
//!
//! The pool is created once during app setup (see `connect`) and stored in
//! `DbState` so command handlers and the timer engine can share it. Schema is
//! applied through `sqlx::migrate!` from `src-tauri/migrations`.

use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use tauri::{AppHandle, Manager};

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

/// Inserts a freshly-started session and returns its row id.
pub async fn insert_session(
    pool: &SqlitePool,
    session_type: &str,
    duration_min: i64,
) -> Result<i64, String> {
    let start = Utc::now().to_rfc3339();
    let row: (i64,) = sqlx::query_as(
        "INSERT INTO sessions (session_type, duration_min, start_time, status) \
         VALUES (?1, ?2, ?3, ?4) RETURNING id",
    )
    .bind(session_type)
    .bind(duration_min)
    .bind(start)
    .bind("running")
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(row.0)
}

/// Marks a session completed (timer ran to zero).
pub async fn complete_session(pool: &SqlitePool, id: i64) -> Result<(), String> {
    set_terminal_status(pool, id, "completed").await
}

/// Marks a session cancelled (user stopped it early).
pub async fn cancel_session(pool: &SqlitePool, id: i64) -> Result<(), String> {
    set_terminal_status(pool, id, "cancelled").await
}

async fn set_terminal_status(pool: &SqlitePool, id: i64, status: &str) -> Result<(), String> {
    let end = Utc::now().to_rfc3339();
    sqlx::query("UPDATE sessions SET status = ?1, end_time = ?2 WHERE id = ?3")
        .bind(status)
        .bind(end)
        .bind(id)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}
