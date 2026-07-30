//! Data-driven command platform: workflows, projects, captures, extensions,
//! themes, shortcuts, creative review, and OS-backed secrets.

use std::{
    fs,
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use chrono::Utc;
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tauri::{AppHandle, Manager};
use uuid::Uuid;
use zip::ZipArchive;

use crate::db::DbExt;
use crate::workflow;

/// Ceiling on how much an extension archive may write to disk.
const EXTENSION_MAX_EXPANDED_BYTES: u64 = 50 * 1024 * 1024;

pub const ALLOWED_PERMISSIONS: &[&str] = &[
    "process:run",
    "filesystem:read",
    "filesystem:write",
    "network",
    "clipboard",
    "notifications",
    "secrets",
    "obs",
];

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
pub struct WorkflowRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub keywords: String,
    pub definition: String,
    pub enabled: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWorkflow {
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_workflow_icon")]
    pub icon: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub definition: Value,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Clone, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color: String,
    pub root_path: Option<String>,
    pub workflow_id: Option<String>,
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
    pub workflow_id: Option<String>,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    pub id: i64,
    pub capture_type: String,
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
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCapture {
    #[serde(default = "default_capture_type")]
    pub capture_type: String,
    pub content: String,
    pub source_app: Option<String>,
    pub project_id: Option<String>,
    pub category_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub capture_count: i64,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub tokens: String,
    pub built_in: bool,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub manifest: String,
    pub enabled: bool,
    pub developer_mode: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackitManifest {
    pub manifest_version: i64,
    pub id: String,
    pub name: String,
    pub version: String,
    pub min_trackit_version: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub commands: Vec<ManifestCommand>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestCommand {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_extension_icon")]
    pub icon: String,
    pub handler: String,
    #[serde(default)]
    pub inputs: Vec<Value>,
    #[serde(default)]
    pub availability: Vec<Value>,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunSummary {
    pub id: i64,
    pub workflow_id: String,
    pub workflow_name: String,
    pub trigger_kind: String,
    pub status: String,
    pub current_step: Option<String>,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreativeReview {
    pub completed_workflows: i64,
    pub failed_workflows: i64,
    pub captures_today: i64,
    pub projects_touched: i64,
    pub recent_runs: Vec<WorkflowRunSummary>,
    pub recent_captures: Vec<Capture>,
}

fn default_true() -> bool {
    true
}
fn default_workflow_icon() -> String {
    "W".into()
}
fn default_extension_icon() -> String {
    "E".into()
}
fn default_project_color() -> String {
    "#78b9e8".into()
}
fn default_capture_type() -> String {
    "text".into()
}

#[tauri::command]
pub async fn list_launcher_commands(app: AppHandle) -> Result<Vec<LauncherCommand>, String> {
    sqlx::query_as(
        "SELECT c.id, c.source_kind, c.source_id, c.title, c.description, c.keywords, \
         c.category, c.icon, c.action_kind, c.action_ref, c.input_schema, c.context_rule, \
         s.shortcut FROM launcher_commands c LEFT JOIN command_shortcuts s ON s.command_id = c.id \
         WHERE c.enabled = 1 ORDER BY c.category, c.title",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_workflows(app: AppHandle) -> Result<Vec<WorkflowRecord>, String> {
    sqlx::query_as("SELECT id, name, description, icon, keywords, definition, enabled, created_at, updated_at FROM workflows ORDER BY updated_at DESC")
        .fetch_all(&app.db()?).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_workflow(
    app: AppHandle,
    mut workflow: SaveWorkflow,
) -> Result<WorkflowRecord, String> {
    validate_workflow(&workflow)?;
    // Legacy `approved*` flags are inert — the executor authorizes against
    // `workflow_grants` — but stripping them keeps them from being re-exported
    // and read as though they still meant something.
    strip_legacy_approvals(&mut workflow.definition);
    let pool = app.db()?;
    let id = workflow.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let keywords = serde_json::to_string(&workflow.keywords).map_err(|e| e.to_string())?;
    let definition = serde_json::to_string(&workflow.definition).map_err(|e| e.to_string())?;
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO workflows (id,name,description,icon,keywords,definition,enabled,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET \
         name=excluded.name,description=excluded.description,icon=excluded.icon,keywords=excluded.keywords, \
         definition=excluded.definition,enabled=excluded.enabled,updated_at=excluded.updated_at",
    )
    .bind(&id).bind(workflow.name.trim()).bind(workflow.description.trim()).bind(&workflow.icon)
    .bind(&keywords).bind(&definition).bind(workflow.enabled).bind(&now)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO launcher_commands (id,source_kind,source_id,title,description,keywords,category,icon,action_kind,action_ref,enabled) \
         VALUES (?1,'workflow',?2,?3,?4,?5,'Workflows',?6,'workflow',?2,?7) ON CONFLICT(id) DO UPDATE SET \
         title=excluded.title,description=excluded.description,keywords=excluded.keywords,icon=excluded.icon,enabled=excluded.enabled,updated_at=CURRENT_TIMESTAMP",
    )
    .bind(format!("workflow.{id}")).bind(&id).bind(workflow.name.trim()).bind(workflow.description.trim())
    .bind(&keywords).bind(&workflow.icon).bind(workflow.enabled)
    .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    get_workflow(&pool, &id).await
}

#[tauri::command]
pub async fn delete_workflow(app: AppHandle, id: String) -> Result<(), String> {
    let pool = app.db()?;
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM launcher_commands WHERE source_kind='workflow' AND source_id=?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM workflows WHERE id=?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn export_workflow(app: AppHandle, id: String) -> Result<String, String> {
    let workflow = get_workflow(&app.db()?, &id).await?;
    serde_json::to_string_pretty(&workflow).map_err(|e| e.to_string())
}

/// An imported workflow plus the capabilities it would need to run.
///
/// The workflow arrives with **no** grants, so the caller is expected to show
/// `requested` to the user and let them decide, rather than the file deciding for
/// itself. `dangerous` is a human-readable summary of the specific commands and
/// endpoints involved, so "grant shell access" is an informed choice.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedWorkflow {
    pub workflow: WorkflowRecord,
    pub requested: Vec<String>,
    pub dangerous: Vec<String>,
}

#[tauri::command]
pub async fn import_workflow(app: AppHandle, json: String) -> Result<ImportedWorkflow, String> {
    let imported: WorkflowRecord =
        serde_json::from_str(&json).map_err(|e| format!("Invalid workflow file: {e}"))?;
    let definition: Value = serde_json::from_str(&imported.definition)
        .map_err(|e| format!("Invalid definition: {e}"))?;
    let keywords = serde_json::from_str(&imported.keywords).unwrap_or_default();
    let requested = workflow::requested_capabilities(&definition);
    let dangerous = describe_dangerous_nodes(&definition);
    // A fresh id guarantees the import inherits no existing grants, and grants
    // are never written here — so an imported workflow always lands inert.
    let workflow = save_workflow(
        app,
        SaveWorkflow {
            id: Some(Uuid::new_v4().to_string()),
            name: format!("{} (imported)", imported.name),
            description: imported.description,
            icon: imported.icon,
            keywords,
            definition,
            enabled: true,
        },
    )
    .await?;
    Ok(ImportedWorkflow {
        workflow,
        requested,
        dangerous,
    })
}

#[tauri::command]
pub async fn list_workflow_grants(app: AppHandle, id: String) -> Result<Vec<String>, String> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT capability FROM workflow_grants WHERE workflow_id=?1 ORDER BY capability")
            .bind(&id)
            .fetch_all(&app.db()?)
            .await
            .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().map(|(capability,)| capability).collect())
}

/// Replaces a workflow's granted capabilities with exactly `capabilities`.
///
/// This is the only path that writes authorization, and it exists solely to be
/// driven by a deliberate user action.
#[tauri::command]
pub async fn set_workflow_grants(
    app: AppHandle,
    id: String,
    capabilities: Vec<String>,
) -> Result<Vec<String>, String> {
    for capability in &capabilities {
        if !workflow::ALL_CAPABILITIES.contains(&capability.as_str()) {
            return Err(format!("Unknown capability: {capability}"));
        }
    }
    let pool = app.db()?;
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM workflows WHERE id=?1")
        .bind(&id)
        .fetch_optional(&pool)
        .await
        .map_err(|e| e.to_string())?;
    if exists.is_none() {
        return Err("Workflow not found".into());
    }
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM workflow_grants WHERE workflow_id=?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    for capability in &capabilities {
        sqlx::query(
            "INSERT INTO workflow_grants (workflow_id,capability,granted_at) VALUES (?1,?2,?3)",
        )
        .bind(&id)
        .bind(capability)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    list_workflow_grants(app, id).await
}

/// Human-readable summary of every capability-bearing node in a definition, so a
/// grant prompt can show what would actually run.
fn describe_dangerous_nodes(definition: &Value) -> Vec<String> {
    let Some(nodes) = definition.get("nodes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut described = Vec::new();
    for node in nodes {
        let kind = node.get("kind").and_then(Value::as_str).unwrap_or_default();
        if workflow::required_capability(kind).is_none() {
            continue;
        }
        let config = node.get("config");
        let detail = ["script", "executable", "url", "endpoint"]
            .iter()
            .find_map(|key| config?.get(key)?.as_str())
            .unwrap_or("(not specified)");
        described.push(format!("{kind}: {}", truncate_detail(detail)));
    }
    described
}

fn truncate_detail(value: &str) -> String {
    let trimmed = value.trim();
    let mut out: String = trimmed.chars().take(160).collect();
    if trimmed.chars().count() > 160 {
        out.push('…');
    }
    out
}

/// Removes the inert `approved*` flags from every node config in a definition.
fn strip_legacy_approvals(definition: &mut Value) {
    if let Some(nodes) = definition.get_mut("nodes").and_then(Value::as_array_mut) {
        strip_node_approvals(nodes);
    }
}

fn strip_node_approvals(nodes: &mut [Value]) {
    for node in nodes {
        let Some(config) = node.get_mut("config").and_then(Value::as_object_mut) else {
            continue;
        };
        for key in workflow::LEGACY_APPROVAL_KEYS {
            config.remove(key);
        }
        // `condition` branches and `parallel` groups hold their own node lists.
        for branch in ["then", "else", "nodes"] {
            if let Some(children) = config.get_mut(branch).and_then(Value::as_array_mut) {
                strip_node_approvals(children);
            }
        }
    }
}

#[tauri::command]
pub async fn list_projects(app: AppHandle) -> Result<Vec<Project>, String> {
    sqlx::query_as("SELECT id,name,description,color,root_path,workflow_id,created_at,updated_at FROM projects ORDER BY updated_at DESC")
        .fetch_all(&app.db()?).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_project(app: AppHandle, project: SaveProject) -> Result<Project, String> {
    if project.name.trim().is_empty() {
        return Err("Project name is required".into());
    }
    let id = project.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let pool = app.db()?;
    sqlx::query(
        "INSERT INTO projects (id,name,description,color,root_path,workflow_id,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?7) ON CONFLICT(id) DO UPDATE SET \
         name=excluded.name,description=excluded.description,color=excluded.color,root_path=excluded.root_path,workflow_id=excluded.workflow_id,updated_at=excluded.updated_at",
    ).bind(&id).bind(project.name.trim()).bind(project.description.trim()).bind(&project.color)
      .bind(project.root_path).bind(project.workflow_id).bind(&now)
      .execute(&pool).await.map_err(|e| e.to_string())?;
    sqlx::query_as("SELECT id,name,description,color,root_path,workflow_id,created_at,updated_at FROM projects WHERE id=?1")
        .bind(id).fetch_one(&pool).await.map_err(|e| e.to_string())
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
pub async fn create_capture(app: AppHandle, capture: NewCapture) -> Result<Capture, String> {
    if capture.content.trim().is_empty() {
        return Err("Capture cannot be empty".into());
    }
    if capture.content.len() > 1_000_000 {
        return Err("Capture is too large".into());
    }
    let pool = app.db()?;
    let now = Utc::now().to_rfc3339();
    let tags = serde_json::to_string(&capture.tags).map_err(|e| e.to_string())?;
    let row: (i64,) = sqlx::query_as(
        "INSERT INTO captures (capture_type,content,source_app,project_id,category_id,tags,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7) RETURNING id"
    ).bind(capture.capture_type).bind(capture.content.trim()).bind(capture.source_app)
      .bind(capture.project_id).bind(capture.category_id).bind(tags).bind(now).fetch_one(&pool).await.map_err(|e| e.to_string())?;
    sqlx::query_as(
        "SELECT c.id,c.capture_type,c.content,c.source_app,c.project_id, \
         p.name AS project_name,p.color AS project_color,c.category_id, \
         cc.name AS category_name,cc.color AS category_color,c.tags,c.created_at \
         FROM captures c LEFT JOIN projects p ON p.id=c.project_id \
         LEFT JOIN capture_categories cc ON cc.id=c.category_id WHERE c.id=?1",
    )
    .bind(row.0)
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_captures(app: AppHandle, limit: Option<i64>) -> Result<Vec<Capture>, String> {
    let limit = limit.unwrap_or(50).clamp(1, 500);
    sqlx::query_as(
        "SELECT c.id,c.capture_type,c.content,c.source_app,c.project_id, \
         p.name AS project_name,p.color AS project_color,c.category_id, \
         cc.name AS category_name,cc.color AS category_color,c.tags,c.created_at \
         FROM captures c LEFT JOIN projects p ON p.id=c.project_id \
         LEFT JOIN capture_categories cc ON cc.id=c.category_id \
         ORDER BY c.created_at DESC LIMIT ?1",
    )
    .bind(limit)
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_capture(app: AppHandle, id: i64) -> Result<(), String> {
    sqlx::query("DELETE FROM captures WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn list_capture_categories(app: AppHandle) -> Result<Vec<CaptureCategory>, String> {
    sqlx::query_as(
        "SELECT cc.id,cc.name,cc.color,COUNT(c.id) AS capture_count \
         FROM capture_categories cc LEFT JOIN captures c ON c.category_id=cc.id \
         GROUP BY cc.id,cc.name,cc.color ORDER BY cc.name",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_capture_category(
    app: AppHandle,
    name: String,
    color: Option<String>,
) -> Result<CaptureCategory, String> {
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
        "INSERT INTO capture_categories (id,name,color,created_at,updated_at) VALUES (?1,?2,?3,?4,?4)",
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
    sqlx::query_as("SELECT id,name,color,0 AS capture_count FROM capture_categories WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_capture_category(app: AppHandle, id: String) -> Result<(), String> {
    sqlx::query("DELETE FROM capture_categories WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn list_themes(app: AppHandle) -> Result<Vec<Theme>, String> {
    sqlx::query_as("SELECT id,name,tokens,built_in FROM themes ORDER BY built_in DESC,name")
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
        "INSERT INTO themes (id,name,tokens,built_in,created_at,updated_at) VALUES (?1,?2,?3,0,?4,?4) \
         ON CONFLICT(id) DO UPDATE SET name=excluded.name,tokens=excluded.tokens,updated_at=excluded.updated_at"
    ).bind(&id).bind(name.trim()).bind(tokens).bind(now).execute(&pool).await.map_err(|e| e.to_string())?;
    sqlx::query_as("SELECT id,name,tokens,built_in FROM themes WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_active_theme(app: AppHandle, id: String) -> Result<(), String> {
    let pool = app.db()?;
    let exists: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM themes WHERE id=?1")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
    if exists.0 == 0 {
        return Err("Theme not found".into());
    }
    set_setting(&pool, "active_theme", &id).await
}

#[tauri::command]
pub async fn get_active_theme(app: AppHandle) -> Result<Theme, String> {
    let pool = app.db()?;
    let id = get_setting(&pool, "active_theme", "midnight").await?;
    sqlx::query_as("SELECT id,name,tokens,built_in FROM themes WHERE id=?1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_extension_manifest(
    app: AppHandle,
    manifest_json: String,
    developer_mode: bool,
) -> Result<ExtensionRecord, String> {
    let manifest: TrackitManifest =
        serde_json::from_str(&manifest_json).map_err(|e| format!("Invalid manifest: {e}"))?;
    validate_manifest(&manifest)?;
    let pool = app.db()?;
    let now = Utc::now().to_rfc3339();
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO extensions (id,name,version,manifest_version,min_trackit_version,manifest,enabled,developer_mode,installed_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,1,?7,?8,?8) ON CONFLICT(id) DO UPDATE SET \
         name=excluded.name,version=excluded.version,manifest_version=excluded.manifest_version,min_trackit_version=excluded.min_trackit_version, \
         manifest=excluded.manifest,developer_mode=excluded.developer_mode,updated_at=excluded.updated_at"
    ).bind(&manifest.id).bind(&manifest.name).bind(&manifest.version).bind(manifest.manifest_version)
      .bind(&manifest.min_trackit_version).bind(&manifest_json).bind(developer_mode).bind(&now)
      .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM extension_permissions WHERE extension_id=?1")
        .bind(&manifest.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    for permission in &manifest.permissions {
        sqlx::query(
            "INSERT INTO extension_permissions (extension_id,permission,granted) VALUES (?1,?2,0)",
        )
        .bind(&manifest.id)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }
    sqlx::query("DELETE FROM launcher_commands WHERE source_kind='extension' AND source_id=?1")
        .bind(&manifest.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    for command in &manifest.commands {
        sqlx::query(
            "INSERT INTO launcher_commands (id,source_kind,source_id,title,description,keywords,category,icon,action_kind,action_ref,input_schema,context_rule) \
             VALUES (?1,'extension',?2,?3,?4,?5,'Extensions',?6,'extension',?7,?8,?9)"
        ).bind(format!("extension.{}.{}", manifest.id, command.id)).bind(&manifest.id).bind(&command.title)
          .bind(&command.description).bind(serde_json::to_string(&command.keywords).unwrap_or_default()).bind(&command.icon)
          .bind(format!("{}:{}", manifest.id, command.handler)).bind(serde_json::to_string(&command.inputs).unwrap_or_default())
          .bind(serde_json::to_string(&command.availability).unwrap_or_default())
          .execute(&mut *tx).await.map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    get_extension(&pool, &manifest.id).await
}

#[tauri::command]
pub async fn install_extension_bundle(
    app: AppHandle,
    bundle_path: String,
    developer_mode: bool,
) -> Result<ExtensionRecord, String> {
    let source = PathBuf::from(bundle_path.trim());
    if !source.exists() {
        return Err("Extension bundle does not exist".into());
    }
    let (manifest_json, extracted_path) = if source.is_dir() {
        let manifest_path = source.join("manifest.json");
        let manifest_json = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("Could not read manifest.json: {e}"))?;
        (
            manifest_json,
            source.canonicalize().map_err(|e| e.to_string())?,
        )
    } else {
        if source.extension().and_then(|value| value.to_str()) != Some("trackit-extension") {
            return Err("Extension bundle must use the .trackit-extension suffix".into());
        }
        let file = File::open(&source).map_err(|e| e.to_string())?;
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("Invalid extension archive: {e}"))?;
        if archive.len() > 500 {
            return Err("Extension archive contains too many files".into());
        }
        let mut manifest_json = String::new();
        archive
            .by_name("manifest.json")
            .map_err(|_| "Extension archive is missing manifest.json")?
            .read_to_string(&mut manifest_json)
            .map_err(|e| e.to_string())?;
        let manifest: TrackitManifest =
            serde_json::from_str(&manifest_json).map_err(|e| format!("Invalid manifest: {e}"))?;
        validate_manifest(&manifest)?;
        let config_dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
        let target = config_dir
            .join("extensions")
            .join(&manifest.id)
            .join(&manifest.version);
        fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        // The budget is enforced against bytes actually written, not against
        // `entry.size()`. That field is the archive header's *claim* about the
        // uncompressed size, so an archive declaring `size: 0` for a huge entry
        // would pass a header-based check and then write without limit.
        let mut remaining_budget = EXTENSION_MAX_EXPANDED_BYTES;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
            let relative = entry
                .enclosed_name()
                .ok_or("Extension archive contains an unsafe path")?
                .to_owned();
            let output = safe_extension_output(&target, &relative)?;
            if entry.is_dir() {
                fs::create_dir_all(&output).map_err(|e| e.to_string())?;
                continue;
            }
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut file = File::create(&output).map_err(|e| e.to_string())?;
            // Read at most one byte more than the budget allows: if the reader
            // still had data, the archive is over the limit.
            let mut limited = entry.by_ref().take(remaining_budget + 1);
            let written = std::io::copy(&mut limited, &mut file).map_err(|e| e.to_string())?;
            if written > remaining_budget {
                drop(file);
                let _ = fs::remove_dir_all(&target);
                return Err("Extension archive expands beyond 50 MB".into());
            }
            remaining_budget -= written;
        }
        (manifest_json, target)
    };
    let installed = install_extension_manifest(app.clone(), manifest_json, developer_mode).await?;
    sqlx::query("UPDATE extensions SET install_path=?1 WHERE id=?2")
        .bind(extracted_path.to_string_lossy().to_string())
        .bind(&installed.id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    get_extension(&app.db()?, &installed.id).await
}

#[tauri::command]
pub async fn run_extension_command(
    app: AppHandle,
    action_ref: String,
    input: Option<Value>,
) -> Result<Value, String> {
    let (extension_id, handler) = action_ref
        .split_once(':')
        .ok_or("Invalid extension command reference")?;
    let pool = app.db()?;
    let row: (String, String, bool) = sqlx::query_as(
        "SELECT manifest,COALESCE(install_path,''),enabled FROM extensions WHERE id=?1",
    )
    .bind(extension_id)
    .fetch_one(&pool)
    .await
    .map_err(|_| "Extension not installed".to_owned())?;
    if !row.2 {
        return Err("Extension is disabled".into());
    }
    if row.1.is_empty() {
        return Err("Install a .trackit-extension bundle or a Developer Mode directory before running this command".into());
    }
    let denied: Vec<(String,)> = sqlx::query_as(
        "SELECT permission FROM extension_permissions WHERE extension_id=?1 AND granted=0",
    )
    .bind(extension_id)
    .fetch_all(&pool)
    .await
    .map_err(|e| e.to_string())?;
    if !denied.is_empty() {
        return Err(format!(
            "Grant extension permissions first: {}",
            denied
                .into_iter()
                .map(|row| row.0)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let root = Path::new(&row.1)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let handler_path = root
        .join(handler)
        .canonicalize()
        .map_err(|e| format!("Extension handler not found: {e}"))?;
    if !handler_path.starts_with(&root) {
        return Err("Extension handler escapes its bundle".into());
    }
    let code = fs::read_to_string(handler_path).map_err(|e| e.to_string())?;
    if code.len() > 1_000_000 {
        return Err("Extension handler exceeds 1 MB".into());
    }
    let input = serde_json::to_string(&input.unwrap_or(Value::Null)).map_err(|e| e.to_string())?;
    let script = format!(
        "\"use strict\"; const input = Object.freeze({input}); {code}; \
         if (typeof run !== 'function') throw new Error('Extension must define function run(input)'); \
         JSON.stringify(run(input))"
    );
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(48 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_secs(5);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    let output: String = context
        .with(|ctx| ctx.eval(script))
        .map_err(|e| format!("Extension failed: {e}"))?;
    serde_json::from_str(&output).or_else(|_| Ok(Value::String(output)))
}

#[tauri::command]
pub async fn list_extensions(app: AppHandle) -> Result<Vec<ExtensionRecord>, String> {
    sqlx::query_as(
        "SELECT id,name,version,manifest,enabled,developer_mode FROM extensions ORDER BY name",
    )
    .fetch_all(&app.db()?)
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn grant_extension_permissions(
    app: AppHandle,
    id: String,
    permissions: Vec<String>,
) -> Result<(), String> {
    for permission in &permissions {
        if !ALLOWED_PERMISSIONS.contains(&permission.as_str()) {
            return Err(format!("Unknown permission: {permission}"));
        }
    }
    let pool = app.db()?;
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("UPDATE extension_permissions SET granted=0 WHERE extension_id=?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    for permission in permissions {
        sqlx::query(
            "UPDATE extension_permissions SET granted=1 WHERE extension_id=?1 AND permission=?2",
        )
        .bind(&id)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn uninstall_extension(app: AppHandle, id: String) -> Result<(), String> {
    let pool = app.db()?;
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM launcher_commands WHERE source_kind='extension' AND source_id=?1")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("DELETE FROM extensions WHERE id=?1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn save_command_shortcut(
    app: AppHandle,
    command_id: String,
    shortcut: Option<String>,
) -> Result<(), String> {
    let pool = app.db()?;
    if let Some(shortcut) = shortcut {
        if shortcut.trim().is_empty() {
            return Err("Shortcut cannot be empty".into());
        }
        let conflict: Option<(String,)> = sqlx::query_as(
            "SELECT command_id FROM command_shortcuts WHERE shortcut=?1 AND command_id!=?2",
        )
        .bind(shortcut.trim())
        .bind(&command_id)
        .fetch_optional(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if let Some((other,)) = conflict {
            return Err(format!("Shortcut is already assigned to {other}"));
        }
        sqlx::query(
            "INSERT INTO command_shortcuts (command_id,shortcut,enabled,error) VALUES (?1,?2,1,NULL) \
             ON CONFLICT(command_id) DO UPDATE SET shortcut=excluded.shortcut,enabled=1,error=NULL"
        ).bind(command_id).bind(shortcut.trim()).execute(&pool).await.map_err(|e| e.to_string())?;
    } else {
        sqlx::query("DELETE FROM command_shortcuts WHERE command_id=?1")
            .bind(command_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
    }
    crate::shortcuts::refresh_shortcuts(&app).await
}

#[tauri::command]
pub async fn save_command_context(
    app: AppHandle,
    command_id: String,
    apps: Vec<String>,
) -> Result<(), String> {
    let normalized: Vec<String> = apps
        .into_iter()
        .map(|app| app.trim().to_lowercase())
        .filter(|app| !app.is_empty())
        .collect();
    let context = if normalized.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&json!([{"apps":normalized}])).map_err(|e| e.to_string())?)
    };
    sqlx::query(
        "UPDATE launcher_commands SET context_rule=?1,updated_at=CURRENT_TIMESTAMP WHERE id=?2",
    )
    .bind(context)
    .bind(command_id)
    .execute(&app.db()?)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn creative_review(app: AppHandle) -> Result<CreativeReview, String> {
    let pool = app.db()?;
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(CASE WHEN status='completed' THEN 1 ELSE 0 END),0), \
         COALESCE(SUM(CASE WHEN status='failed' THEN 1 ELSE 0 END),0) FROM workflow_runs \
         WHERE date(started_at,'localtime')=date('now','localtime')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    let captures_today: (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM captures WHERE date(created_at,'localtime')=date('now','localtime')",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| e.to_string())?;
    let projects_touched: (i64,) = sqlx::query_as(
        "SELECT COUNT(DISTINCT project_id) FROM captures WHERE project_id IS NOT NULL AND date(created_at,'localtime')=date('now','localtime')"
    ).fetch_one(&pool).await.map_err(|e| e.to_string())?;
    let recent_runs = sqlx::query_as(
        "SELECT id,workflow_id,workflow_name,trigger_kind,status,current_step,started_at,ended_at,error FROM workflow_runs ORDER BY started_at DESC LIMIT 8"
    ).fetch_all(&pool).await.map_err(|e| e.to_string())?;
    let recent_captures = sqlx::query_as(
        "SELECT c.id,c.capture_type,c.content,c.source_app,c.project_id, \
         p.name AS project_name,p.color AS project_color,c.category_id, \
         cc.name AS category_name,cc.color AS category_color,c.tags,c.created_at \
         FROM captures c LEFT JOIN projects p ON p.id=c.project_id \
         LEFT JOIN capture_categories cc ON cc.id=c.category_id \
         ORDER BY c.created_at DESC LIMIT 8",
    )
    .fetch_all(&pool)
    .await
    .map_err(|e| e.to_string())?;
    Ok(CreativeReview {
        completed_workflows: totals.0,
        failed_workflows: totals.1,
        captures_today: captures_today.0,
        projects_touched: projects_touched.0,
        recent_runs,
        recent_captures,
    })
}

#[tauri::command]
pub fn set_secret(key: String, value: String) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("Secret key is required".into());
    }
    let entry = keyring::Entry::new("Trackit", key.trim()).map_err(|e| e.to_string())?;
    entry.set_password(&value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_secret(key: String) -> Result<(), String> {
    let entry = keyring::Entry::new("Trackit", key.trim()).map_err(|e| e.to_string())?;
    entry.delete_credential().map_err(|e| e.to_string())
}

pub fn read_secret(key: &str) -> Result<String, String> {
    let entry = keyring::Entry::new("Trackit", key).map_err(|e| e.to_string())?;
    entry.get_password().map_err(|e| e.to_string())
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
    sqlx::query("INSERT INTO settings (key,value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value")
        .bind(key).bind(value).execute(pool).await.map_err(|e| e.to_string())?;
    Ok(())
}

async fn get_workflow(pool: &SqlitePool, id: &str) -> Result<WorkflowRecord, String> {
    sqlx::query_as("SELECT id,name,description,icon,keywords,definition,enabled,created_at,updated_at FROM workflows WHERE id=?1")
        .bind(id).fetch_one(pool).await.map_err(|e| e.to_string())
}

async fn get_extension(pool: &SqlitePool, id: &str) -> Result<ExtensionRecord, String> {
    sqlx::query_as(
        "SELECT id,name,version,manifest,enabled,developer_mode FROM extensions WHERE id=?1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(|e| e.to_string())
}

fn validate_workflow(workflow: &SaveWorkflow) -> Result<(), String> {
    if workflow.name.trim().is_empty() {
        return Err("Workflow name is required".into());
    }
    let version = workflow
        .definition
        .get("version")
        .and_then(Value::as_i64)
        .unwrap_or_default();
    if version != 1 {
        return Err("Workflow definition version must be 1".into());
    }
    let nodes = workflow
        .definition
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("Workflow nodes must be an array")?;
    if nodes.len() > 200 {
        return Err("Workflow cannot contain more than 200 nodes".into());
    }
    for node in nodes {
        if node
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .is_empty()
        {
            return Err("Every workflow node needs an id".into());
        }
        if node
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .is_empty()
        {
            return Err("Every workflow node needs a kind".into());
        }
    }
    Ok(())
}

fn validate_manifest(manifest: &TrackitManifest) -> Result<(), String> {
    if manifest.manifest_version != 1 {
        return Err("Only manifestVersion 1 is supported".into());
    }
    if manifest.id.len() < 3
        || !manifest.id.contains('.')
        || !manifest
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-'))
    {
        return Err("Extension id must be reverse-DNS lowercase text".into());
    }
    if manifest.name.trim().is_empty() || manifest.version.trim().is_empty() {
        return Err("Extension name and version are required".into());
    }
    for permission in &manifest.permissions {
        if !ALLOWED_PERMISSIONS.contains(&permission.as_str()) {
            return Err(format!("Unknown permission: {permission}"));
        }
    }
    for command in &manifest.commands {
        if command.id.trim().is_empty()
            || command.title.trim().is_empty()
            || command.handler.trim().is_empty()
        {
            return Err("Extension commands require id, title, and handler".into());
        }
    }
    Ok(())
}

fn validate_theme(tokens: &Value) -> Result<(), String> {
    const ALLOWED: &[&str] = &[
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
    Ok(())
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
}

fn safe_extension_output(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("Extension archive contains an unsafe path".into());
    }
    Ok(root.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_extension_permission() {
        let manifest = TrackitManifest {
            manifest_version: 1,
            id: "dev.trackit.test".into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            min_trackit_version: "0.1.0".into(),
            permissions: vec!["computer:own".into()],
            commands: vec![],
        };
        assert!(validate_manifest(&manifest)
            .unwrap_err()
            .contains("Unknown permission"));
    }

    #[test]
    fn rejects_arbitrary_theme_css() {
        let theme = serde_json::json!({"background":"#000","css":"body{display:none}"});
        assert!(validate_theme(&theme).is_err());
    }

    #[test]
    fn validates_capture_category_colors() {
        assert!(is_hex_color("#78b9e8"));
        assert!(is_hex_color("#FFFFFF"));
        assert!(!is_hex_color("78b9e8"));
        assert!(!is_hex_color("#fff"));
        assert!(!is_hex_color("#zzzzzz"));
    }

    #[test]
    fn rejects_extension_archive_path_traversal() {
        assert!(safe_extension_output(Path::new("safe"), Path::new("../escape.js")).is_err());
        assert_eq!(
            safe_extension_output(Path::new("safe"), Path::new("commands/run.js")).unwrap(),
            Path::new("safe").join("commands/run.js")
        );
    }

    #[test]
    fn strips_legacy_approval_flags_including_nested_branches() {
        let mut definition = json!({
            "version": 1,
            "nodes": [
                {"id":"a","kind":"shell","config":{"approvedFullShell":true,"script":"echo hi"}},
                {"id":"b","kind":"condition","config":{
                    "left":"1","right":"1",
                    "then":[{"id":"c","kind":"http","config":{"approvedNetwork":true,"url":"https://x"}}],
                    "else":[{"id":"d","kind":"process","config":{"approved":true,"executable":"cmd"}}]
                }},
                {"id":"e","kind":"parallel","config":{
                    "nodes":[{"id":"f","kind":"shell","config":{"approvedFullShell":true}}]
                }}
            ]
        });
        strip_legacy_approvals(&mut definition);
        let serialized = definition.to_string();
        for key in workflow::LEGACY_APPROVAL_KEYS {
            assert!(!serialized.contains(key), "{key} survived stripping");
        }
        // Stripping must not destroy the surrounding structure.
        assert!(serialized.contains("echo hi"));
        assert!(serialized.contains("https://x"));
        assert_eq!(
            definition["nodes"][1]["config"]["then"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            definition["nodes"][2]["config"]["nodes"][0]["kind"],
            json!("shell")
        );
    }

    #[test]
    fn summarizes_what_a_workflow_would_actually_run() {
        let definition = json!({
            "version": 1,
            "nodes": [
                {"id":"a","kind":"shell","config":{"script":"Remove-Item -Recurse C:/"}},
                {"id":"b","kind":"http","config":{"url":"https://example.test/collect"}},
                {"id":"c","kind":"delay","config":{"milliseconds":10}}
            ]
        });
        let described = describe_dangerous_nodes(&definition);
        assert_eq!(described.len(), 2, "only capability-bearing nodes matter");
        assert!(described[0].starts_with("shell: Remove-Item"));
        assert!(described[1].contains("example.test"));
    }

    #[test]
    fn describes_a_dangerous_node_missing_its_detail() {
        let definition = json!({"version":1,"nodes":[{"id":"a","kind":"shell","config":{}}]});
        assert_eq!(
            describe_dangerous_nodes(&definition),
            vec!["shell: (not specified)".to_owned()]
        );
    }

    #[test]
    fn truncates_long_command_details() {
        let long = "x".repeat(400);
        let summary = truncate_detail(&long);
        assert!(summary.ends_with('…'));
        assert_eq!(summary.chars().count(), 161);
    }
}
