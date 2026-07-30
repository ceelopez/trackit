//! Local schedule, watched-folder, and deep-link workflow triggers.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    thread,
    time::{Duration, SystemTime},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::AppHandle;
use url::Url;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::{db::DbExt, workflow};

#[derive(Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowTrigger {
    pub id: String,
    pub workflow_id: String,
    pub trigger_kind: String,
    pub config: String,
    pub enabled: bool,
    pub last_fired: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTrigger {
    pub id: Option<String>,
    pub workflow_id: String,
    pub trigger_kind: String,
    pub config: Value,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

#[tauri::command]
pub async fn list_workflow_triggers(
    app: AppHandle,
    workflow_id: Option<String>,
) -> Result<Vec<WorkflowTrigger>, String> {
    let pool = app.db()?;
    if let Some(workflow_id) = workflow_id {
        sqlx::query_as("SELECT id,workflow_id,trigger_kind,config,enabled,last_fired,last_error FROM workflow_triggers WHERE workflow_id=?1 ORDER BY created_at")
            .bind(workflow_id).fetch_all(&pool).await.map_err(|e| e.to_string())
    } else {
        sqlx::query_as("SELECT id,workflow_id,trigger_kind,config,enabled,last_fired,last_error FROM workflow_triggers ORDER BY created_at")
            .fetch_all(&pool).await.map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn save_workflow_trigger(
    app: AppHandle,
    trigger: SaveTrigger,
) -> Result<WorkflowTrigger, String> {
    validate_trigger(&trigger)?;
    let pool = app.db()?;
    let exists: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM workflows WHERE id=?1")
        .bind(&trigger.workflow_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
    if exists.0 == 0 {
        return Err("Workflow not found".into());
    }
    let id = trigger.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let now = Utc::now().to_rfc3339();
    let config = serde_json::to_string(&trigger.config).map_err(|e| e.to_string())?;
    sqlx::query(
        "INSERT INTO workflow_triggers (id,workflow_id,trigger_kind,config,enabled,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?6) ON CONFLICT(id) DO UPDATE SET \
         workflow_id=excluded.workflow_id,trigger_kind=excluded.trigger_kind,config=excluded.config,enabled=excluded.enabled,updated_at=excluded.updated_at"
    ).bind(&id).bind(trigger.workflow_id).bind(trigger.trigger_kind).bind(config).bind(trigger.enabled).bind(now)
      .execute(&pool).await.map_err(|e| e.to_string())?;
    sqlx::query_as("SELECT id,workflow_id,trigger_kind,config,enabled,last_fired,last_error FROM workflow_triggers WHERE id=?1")
        .bind(id).fetch_one(&pool).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_workflow_trigger(app: AppHandle, id: String) -> Result<(), String> {
    sqlx::query("DELETE FROM workflow_triggers WHERE id=?1")
        .bind(id)
        .execute(&app.db()?)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn run_deep_link(app: AppHandle, url: String) -> Result<i64, String> {
    let parsed = Url::parse(&url).map_err(|_| "Invalid Trackit deep link")?;
    if parsed.scheme() != "trackit" || parsed.host_str() != Some("workflow") {
        return Err("Deep link must use trackit://workflow/<workflow-id>".into());
    }
    let workflow_id = parsed
        .path_segments()
        .and_then(|mut parts| parts.next())
        .filter(|id| !id.is_empty())
        .ok_or("Deep link is missing a workflow id")?
        .to_owned();
    let input = parsed
        .query_pairs()
        .find(|(key, _)| key == "input")
        .and_then(|(_, value)| serde_json::from_str::<Value>(&value).ok());
    workflow::run_workflow(app, workflow_id, input, Some("deep-link".into()))
        .await
        .map(|result| result.run_id)
}

pub fn start_trigger_monitor(app: AppHandle) {
    thread::spawn(move || {
        let mut seen_paths: HashMap<String, SystemTime> = HashMap::new();
        loop {
            thread::sleep(Duration::from_secs(5));
            let Ok(pool) = app.db() else {
                continue;
            };
            let rows: Vec<WorkflowTrigger> = tauri::async_runtime::block_on(
                sqlx::query_as("SELECT id,workflow_id,trigger_kind,config,enabled,last_fired,last_error FROM workflow_triggers WHERE enabled=1")
                    .fetch_all(&pool)
            ).unwrap_or_default();
            for trigger in rows {
                let config: Value = serde_json::from_str(&trigger.config).unwrap_or(Value::Null);
                let input = match should_fire(&trigger, &config, &mut seen_paths) {
                    Ok(Some(input)) => input,
                    Ok(None) => continue,
                    Err(error) => {
                        record_result(&pool, &trigger.id, None, Some(&error));
                        continue;
                    }
                };
                let result = tauri::async_runtime::block_on(workflow::run_workflow(
                    app.clone(),
                    trigger.workflow_id.clone(),
                    Some(input),
                    Some(trigger.trigger_kind.clone()),
                ));
                match result {
                    Ok(_) => {
                        record_result(&pool, &trigger.id, Some(&Utc::now().to_rfc3339()), None)
                    }
                    Err(error) if error.contains("already running") => { /* try again on the next cycle */
                    }
                    Err(error) => record_result(&pool, &trigger.id, None, Some(&error)),
                }
            }
        }
    });
}

fn should_fire(
    trigger: &WorkflowTrigger,
    config: &Value,
    seen_paths: &mut HashMap<String, SystemTime>,
) -> Result<Option<Value>, String> {
    match trigger.trigger_kind.as_str() {
        "schedule" => {
            let seconds = config
                .get("intervalSeconds")
                .and_then(Value::as_i64)
                .unwrap_or(300)
                .clamp(60, 86_400);
            let due = trigger
                .last_fired
                .as_deref()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|last| {
                    Utc::now()
                        .signed_duration_since(last.with_timezone(&Utc))
                        .num_seconds()
                        >= seconds
                })
                .unwrap_or(true);
            Ok(due.then(|| json!({"trigger":"schedule","firedAt":Utc::now().to_rfc3339()})))
        }
        "watch" => {
            let path = config
                .get("path")
                .and_then(Value::as_str)
                .ok_or("Watched-folder trigger requires a path")?;
            let newest = newest_modified(Path::new(path))?;
            let previous = seen_paths.insert(trigger.id.clone(), newest);
            let should_fire = previous.is_some_and(|previous| newest > previous);
            Ok(should_fire.then(|| json!({"trigger":"watch","path":path})))
        }
        "deep-link" | "launcher" | "shortcut" => Ok(None),
        other => Err(format!("Unsupported trigger kind: {other}")),
    }
}

fn newest_modified(path: &Path) -> Result<SystemTime, String> {
    if !path.exists() {
        return Err("Watched path does not exist".into());
    }
    if path.is_file() {
        return fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .map_err(|e| e.to_string());
    }
    let mut newest = SystemTime::UNIX_EPOCH;
    for entry in WalkDir::new(path)
        .max_depth(5)
        .into_iter()
        .filter_map(Result::ok)
        .take(10_000)
    {
        if let Ok(metadata) = entry.metadata() {
            if let Ok(modified) = metadata.modified() {
                if modified > newest {
                    newest = modified;
                }
            }
        }
    }
    Ok(newest)
}

fn record_result(pool: &sqlx::SqlitePool, id: &str, fired: Option<&str>, error: Option<&str>) {
    let _ = tauri::async_runtime::block_on(
        sqlx::query("UPDATE workflow_triggers SET last_fired=COALESCE(?1,last_fired),last_error=?2 WHERE id=?3")
            .bind(fired).bind(error).bind(id).execute(pool)
    );
}

fn validate_trigger(trigger: &SaveTrigger) -> Result<(), String> {
    match trigger.trigger_kind.as_str() {
        "schedule" => {
            let seconds = trigger
                .config
                .get("intervalSeconds")
                .and_then(Value::as_i64)
                .ok_or("Schedule requires intervalSeconds")?;
            if !(60..=86_400).contains(&seconds) {
                return Err("Schedule interval must be between 60 seconds and 24 hours".into());
            }
        }
        "watch" => {
            if trigger
                .config
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .is_empty()
            {
                return Err("Watched-folder trigger requires a path".into());
            }
        }
        "deep-link" | "launcher" | "shortcut" => {}
        _ => {
            return Err(
                "Trigger kind must be schedule, watch, deep-link, launcher, or shortcut".into(),
            )
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_rejects_sub_minute_polling() {
        let trigger = SaveTrigger {
            id: None,
            workflow_id: "test".into(),
            trigger_kind: "schedule".into(),
            config: json!({"intervalSeconds":5}),
            enabled: true,
        };
        assert!(validate_trigger(&trigger).is_err());
    }

    #[test]
    fn deep_link_requires_trackit_workflow_route() {
        let parsed = Url::parse("trackit://workflow/abc").unwrap();
        assert_eq!(parsed.host_str(), Some("workflow"));
        assert_eq!(parsed.path(), "/abc");
    }
}
