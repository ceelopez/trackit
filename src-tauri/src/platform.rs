//! Local-first command platform for projects, todos, themes, and dashboard data.

use std::{fs, path::Path, process::Command};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::db::DbExt;

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct LauncherCommand {
    pub id: String,
    pub source_kind: String,
    pub source_id: Option<String>,
    pub title: String,
    pub description: String,
    pub keywords: String,
    pub category: String,
    pub icon: String,
    pub action_kind: String,
    pub action_ref: String,
    pub input_schema: String,
    pub context_rule: Option<String>,
    pub shortcut: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub root_path: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProject {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_project_color")]
    pub color: String,
    pub root_path: Option<String>,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    pub id: i64,
    pub todo_type: String,
    pub content: String,
    pub source_app: Option<String>,
    pub project_id: Option<String>,
    pub project_name: Option<String>,
    pub project_color: Option<String>,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub category_color: Option<String>,
    pub tags: String,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTodo {
    #[serde(default = "default_todo_type")]
    pub todo_type: String,
    pub content: String,
    pub source_app: Option<String>,
    pub project_id: Option<String>,
    pub category_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TodoCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub todo_count: i64,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub tokens: String,
    pub built_in: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSummary {
    pub todos_created_today: i64,
    pub todos_completed_today: i64,
    pub projects_touched: i64,
    pub recent_todos: Vec<Todo>,
}

fn default_project_color() -> String {
    "#78b9e8".into()
}

fn default_todo_type() -> String {
    "todo".into()
}

/// Removes only Trackit's extracted extension copies. Developer-mode source
/// directories live outside Trackit's config folder and are never touched.
pub fn remove_legacy_extension_files(app: &AppHandle) {
    let Ok(config_dir) = app.path().app_config_dir() else {
        return;
    };
    let target = config_dir.join("extensions");
    if target.is_dir() {
        if let Err(error) = fs::remove_dir_all(&target) {
            eprintln!("warning: could not remove legacy extension files: {error}");
        }
    }
}

#[tauri::command]
pub async fn list_launcher_commands(app: AppHandle) -> Result<Vec<LauncherCommand>, String> {
    sqlx::query_as(
        "SELECT id,source_kind,source_id,title,description,keywords,category,icon, \
         action_kind,action_ref,input_schema,context_rule,NULL AS shortcut \
         FROM launcher_commands WHERE enabled=1 AND source_kind='builtin' \
         ORDER BY CASE WHEN id='system.dashboard' THEN 0 ELSE 1 END,category,title",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_projects(app: AppHandle) -> Result<Vec<Project>, String> {
    sqlx::query_as(
        "SELECT id,name,description,color,root_path,created_at,updated_at \
         FROM projects ORDER BY updated_at DESC",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_project(app: AppHandle, project: SaveProject) -> Result<Project, String> {
    let name = project.name.trim();
    if name.is_empty() {
        return Err("Project name is required".into());
    }
    if name.chars().count() > 80 {
        return Err("Project name must be 80 characters or fewer".into());
    }
    if !is_hex_color(&project.color) {
        return Err("Project color must use #RRGGBB format".into());
    }
    let id = project.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let pool = app.db()?;
    sqlx::query(
        "INSERT INTO projects (id,name,description,color,root_path,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?6) ON CONFLICT(id) DO UPDATE SET \
         name=excluded.name,description=excluded.description,color=excluded.color, \
         root_path=excluded.root_path,updated_at=excluded.updated_at",
    )
    .bind(&id)
    .bind(name)
    .bind(project.description.trim())
    .bind(&project.color)
    .bind(project.root_path)
    .bind(now)
    .execute(&pool)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query_as(
        "SELECT id,name,description,color,root_path,created_at,updated_at \
         FROM projects WHERE id=?1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_project(app: AppHandle, id: String) -> Result<(), String> {
    sqlx::query("DELETE FROM projects WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    let target = path.trim();
    if target.is_empty() {
        return Err("Choose a project path first".into());
    }
    if !Path::new(target).exists() {
        return Err("The project path no longer exists".into());
    }
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("explorer.exe");
        command.arg(target);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(target);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(target);
        command
    };
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open project path: {e}"))
}

#[tauri::command]
pub async fn create_todo(app: AppHandle, todo: NewTodo) -> Result<Todo, String> {
    if todo.content.trim().is_empty() {
        return Err("Todo cannot be empty".into());
    }
    if todo.content.len() > 1_000_000 {
        return Err("Todo is too large".into());
    }
    let pool = app.db()?;
    let tags = serde_json::to_string(&todo.tags).map_err(|e| e.to_string())?;
    let row: (i64,) = sqlx::query_as(
        "INSERT INTO todos \
         (todo_type,content,source_app,project_id,category_id,tags,created_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7) RETURNING id",
    )
    .bind(todo.todo_type)
    .bind(todo.content.trim())
    .bind(todo.source_app)
    .bind(todo.project_id)
    .bind(todo.category_id)
    .bind(tags)
    .bind(Utc::now().to_rfc3339())
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    todo_by_id(&pool, row.0).await
}

async fn todo_by_id(pool: &sqlx::SqlitePool, id: i64) -> Result<Todo, String> {
    sqlx::query_as(
        "SELECT t.id,t.todo_type,t.content,t.source_app,t.project_id, \
         p.name AS project_name,p.color AS project_color,t.category_id, \
         tc.name AS category_name,tc.color AS category_color,t.tags,t.created_at,t.completed_at \
         FROM todos t LEFT JOIN projects p ON p.id=t.project_id \
         LEFT JOIN todo_categories tc ON tc.id=t.category_id WHERE t.id=?1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_todos(
    app: AppHandle,
    limit: Option<i64>,
    include_completed: Option<bool>,
) -> Result<Vec<Todo>, String> {
    sqlx::query_as(
        "SELECT t.id,t.todo_type,t.content,t.source_app,t.project_id, \
         p.name AS project_name,p.color AS project_color,t.category_id, \
         tc.name AS category_name,tc.color AS category_color,t.tags,t.created_at,t.completed_at \
         FROM todos t LEFT JOIN projects p ON p.id=t.project_id \
         LEFT JOIN todo_categories tc ON tc.id=t.category_id \
         WHERE (?2=1 OR t.completed_at IS NULL) \
         ORDER BY t.completed_at IS NOT NULL,t.created_at DESC LIMIT ?1",
    )
    .bind(limit.unwrap_or(50).clamp(1, 500))
    .bind(include_completed.unwrap_or(false))
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_todo_completed(app: AppHandle, id: i64, completed: bool) -> Result<Todo, String> {
    sqlx::query("UPDATE todos SET completed_at=?1 WHERE id=?2")
        .bind(completed.then(|| Utc::now().to_rfc3339()))
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    todo_by_id(&app.db()?, id).await
}

#[tauri::command]
pub async fn delete_todo(app: AppHandle, id: i64) -> Result<(), String> {
    sqlx::query("DELETE FROM todos WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn list_todo_categories(app: AppHandle) -> Result<Vec<TodoCategory>, String> {
    sqlx::query_as(
        "SELECT tc.id,tc.name,tc.color,COUNT(t.id) AS todo_count \
         FROM todo_categories tc LEFT JOIN todos t ON t.category_id=tc.id \
         GROUP BY tc.id,tc.name,tc.color ORDER BY tc.name",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_todo_category(
    app: AppHandle,
    name: String,
    color: Option<String>,
) -> Result<TodoCategory, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Category name is required".into());
    }
    if name.chars().count() > 40 {
        return Err("Category name must be 40 characters or fewer".into());
    }
    let color = color.unwrap_or_else(default_project_color);
    if !is_hex_color(&color) {
        return Err("Category color must use #RRGGBB format".into());
    }
    let pool = app.db()?;
    let id = Uuid::new_v4().to_string();
    let now = Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO todo_categories (id,name,color,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?4)",
    )
    .bind(&id)
    .bind(name)
    .bind(&color)
    .bind(now)
    .execute(&pool)
    .await
    .map_err(|error| {
        if error.to_string().contains("UNIQUE constraint failed") {
            "A category with that name already exists".to_string()
        } else {
            error.to_string()
        }
    })?;
    sqlx::query_as("SELECT id,name,color,0 AS todo_count FROM todo_categories WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_todo_category(app: AppHandle, id: String) -> Result<(), String> {
    sqlx::query("DELETE FROM todo_categories WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn list_themes(app: AppHandle) -> Result<Vec<Theme>, String> {
    sqlx::query_as(
        "SELECT id,name,tokens,built_in FROM themes ORDER BY built_in DESC, \
         CASE id WHEN 'nord' THEN 0 WHEN 'catppuccin-mocha' THEN 1 \
         WHEN 'cyberpunk-pink' THEN 2 WHEN 'light-graphite' THEN 3 ELSE 4 END, name",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_theme(
    app: AppHandle,
    id: Option<String>,
    name: String,
    tokens: Value,
) -> Result<Theme, String> {
    validate_theme(&tokens)?;
    let id = id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let tokens = serde_json::to_string(&tokens).map_err(|e| e.to_string())?;
    let pool = app.db()?;
    sqlx::query(
        "INSERT INTO themes (id,name,tokens,built_in,created_at,updated_at) \
         VALUES (?1,?2,?3,0,?4,?4) ON CONFLICT(id) DO UPDATE SET \
         name=excluded.name,tokens=excluded.tokens,updated_at=excluded.updated_at",
    )
    .bind(&id)
    .bind(name.trim())
    .bind(tokens)
    .bind(now)
    .execute(&pool)
    .await
    .map_err(|e| e.to_string())?;
    sqlx::query_as("SELECT id,name,tokens,built_in FROM themes WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_active_theme(app: AppHandle, id: String) -> Result<(), String> {
    let pool = app.db()?;
    let theme: Option<Theme> =
        sqlx::query_as("SELECT id,name,tokens,built_in FROM themes WHERE id=?1")
            .bind(&id)
            .fetch_optional(&pool)
            .await
            .map_err(|e| e.to_string())?;
    let theme = theme.ok_or("Theme not found")?;
    set_setting(&pool, "active_theme", &id).await?;
    app.emit("trackit://theme-changed", theme)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_active_theme(app: AppHandle) -> Result<Theme, String> {
    let pool = app.db()?;
    let id = get_setting(&pool, "active_theme", "nord").await?;
    sqlx::query_as("SELECT id,name,tokens,built_in FROM themes WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_dashboard_summary(app: AppHandle) -> Result<DashboardSummary, String> {
    let pool = app.db()?;
    let todos_created_today: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM todos \
         WHERE date(created_at,'localtime')=date('now','localtime')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    let todos_completed_today: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM todos \
         WHERE completed_at IS NOT NULL \
         AND date(completed_at,'localtime')=date('now','localtime')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    let projects_touched: (i64,) = sqlx::query_as(
        "SELECT COUNT(DISTINCT project_id) FROM todos \
         WHERE project_id IS NOT NULL \
         AND date(created_at,'localtime')=date('now','localtime')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    let recent_todos = sqlx::query_as(
        "SELECT t.id,t.todo_type,t.content,t.source_app,t.project_id, \
         p.name AS project_name,p.color AS project_color,t.category_id, \
         tc.name AS category_name,tc.color AS category_color,t.tags,t.created_at,t.completed_at \
         FROM todos t LEFT JOIN projects p ON p.id=t.project_id \
         LEFT JOIN todo_categories tc ON tc.id=t.category_id \
         ORDER BY t.created_at DESC LIMIT 8",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(DashboardSummary {
        todos_created_today: todos_created_today.0,
        todos_completed_today: todos_completed_today.0,
        projects_touched: projects_touched.0,
        recent_todos,
    })
}

pub async fn get_setting(pool: &SqlitePool, key: &str, fallback: &str) -> Result<String, String> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key=?1")
        .bind(key)
        .fetch_optional(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(row
        .map(|value| value.0)
        .unwrap_or_else(|| fallback.to_owned()))
}

pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO settings (key,value) VALUES (?1,?2) \
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn validate_theme(tokens: &Value) -> Result<(), String> {
    const ALLOWED: &[&str] = &[
        "colorScheme",
        "background",
        "surface",
        "surfaceHover",
        "text",
        "muted",
        "accent",
        "accentSoft",
        "radius",
        "font",
    ];
    let object = tokens.as_object().ok_or("Theme tokens must be an object")?;
    if object.keys().any(|key| !ALLOWED.contains(&key.as_str())) {
        return Err("Theme contains an unsupported token".into());
    }
    if object.values().any(|value| !value.is_string()) {
        return Err("Theme token values must be strings".into());
    }
    if let Some(scheme) = object.get("colorScheme").and_then(Value::as_str) {
        if !matches!(scheme, "dark" | "light") {
            return Err("Theme color scheme must be dark or light".into());
        }
    }
    Ok(())
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_arbitrary_theme_css() {
        let theme = serde_json::json!({"background":"#000","css":"body{display:none}"});
        assert!(validate_theme(&theme).is_err());
        let invalid_scheme = serde_json::json!({"colorScheme":"neon"});
        assert!(validate_theme(&invalid_scheme).is_err());
    }

    #[test]
    fn validates_todo_and_project_colors() {
        assert!(is_hex_color("#78b9e8"));
        assert!(is_hex_color("#FFFFFF"));
        assert!(!is_hex_color("78b9e8"));
        assert!(!is_hex_color("#fff"));
        assert!(!is_hex_color("#zzzzzz"));
    }
}
