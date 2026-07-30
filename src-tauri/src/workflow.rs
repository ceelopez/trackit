//! Versioned workflow executor and live workflow HUD state.
//!
//! A workflow document is untrusted input — it can be imported from a file — so
//! dangerous blocks (`process`, `shell`, `http`, `ai`) are gated by capability
//! grants held *outside* the document, in the `workflow_grants` table, and only
//! ever written by a deliberate user action. `execute_node` performs that check
//! once, up front, so adding a dangerous node kind means registering it in
//! [`required_capability`] rather than remembering to add a check.

use std::{
    collections::HashMap,
    io::Read,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tungstenite::{connect, Message};
use uuid::Uuid;

use crate::state::lock_or_recover;
use wait_timeout::ChildExt;

use crate::{
    db::DbExt,
    platform,
    tray::{hide_timer_window, show_timer_window},
};

const WORKFLOW_EVENT: &str = "trackit://workflow";

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinition {
    pub version: i64,
    #[serde(default)]
    pub nodes: Vec<WorkflowNode>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNode {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub config: Value,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub continue_on_error: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowState {
    pub run_id: i64,
    pub workflow_id: String,
    pub workflow_name: String,
    pub status: String,
    pub current_step: String,
    pub current_index: usize,
    pub step_count: usize,
    pub last_message: String,
    pub error: Option<String>,
}

struct ActiveWorkflow {
    state: WorkflowState,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct WorkflowAppState {
    active: Mutex<Option<ActiveWorkflow>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunWorkflowResult {
    pub run_id: i64,
}

#[derive(Clone, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct StoredWorkflow {
    id: String,
    name: String,
    definition: String,
}

fn default_true() -> bool {
    true
}

// ---------------------------------------------------------------------------
// Capabilities
// ---------------------------------------------------------------------------

/// Spawning a named executable with arguments.
pub const CAP_PROCESS: &str = "process";
/// Running an arbitrary script through the system shell.
pub const CAP_SHELL: &str = "shell";
/// Outbound HTTPS or loopback HTTP.
pub const CAP_NETWORK: &str = "network";

pub const ALL_CAPABILITIES: [&str; 3] = [CAP_PROCESS, CAP_SHELL, CAP_NETWORK];

/// The approval flags that used to live inside node config. Retained only so the
/// executor can strip them; it never reads them for authorization.
pub const LEGACY_APPROVAL_KEYS: [&str; 3] = ["approved", "approvedFullShell", "approvedNetwork"];

/// Which capability a node kind needs, if any.
pub fn required_capability(kind: &str) -> Option<&'static str> {
    match kind {
        "process" => Some(CAP_PROCESS),
        "shell" => Some(CAP_SHELL),
        // `ai` is a thin wrapper over `http_request`, so it needs the same grant.
        "http" | "ai" => Some(CAP_NETWORK),
        _ => None,
    }
}

/// Capabilities a workflow definition would need in order to run.
///
/// Used to tell the user what an imported or edited workflow is asking for,
/// before they decide whether to grant it.
pub fn requested_capabilities(definition: &Value) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let Some(nodes) = definition.get("nodes").and_then(Value::as_array) else {
        return found;
    };
    for node in nodes {
        let kind = node.get("kind").and_then(Value::as_str).unwrap_or_default();
        if let Some(capability) = required_capability(kind) {
            if !found.iter().any(|held| held == capability) {
                found.push(capability.to_owned());
            }
        }
    }
    found
}

/// Capabilities the user has granted to the workflow currently executing.
#[derive(Clone, Default)]
pub struct Grants(Vec<String>);

impl Grants {
    pub fn new(capabilities: Vec<String>) -> Self {
        Self(capabilities)
    }

    fn allows(&self, capability: &str) -> bool {
        self.0.iter().any(|held| held == capability)
    }

    /// Gate for a dangerous node. The error names the capability so the UI can
    /// point the user at the grant they are missing.
    fn require(&self, capability: &str) -> Result<(), String> {
        if self.allows(capability) {
            return Ok(());
        }
        Err(match capability {
            CAP_SHELL => "This workflow is not allowed to run shell scripts. \
                          Grant it the \"shell\" capability to continue."
                .to_owned(),
            CAP_PROCESS => "This workflow is not allowed to launch programs. \
                            Grant it the \"process\" capability to continue."
                .to_owned(),
            CAP_NETWORK => "This workflow is not allowed to make network requests. \
                            Grant it the \"network\" capability to continue."
                .to_owned(),
            other => format!("This workflow is missing the \"{other}\" capability."),
        })
    }
}

/// Loads the capabilities granted to a workflow.
pub async fn load_grants(pool: &SqlitePool, workflow_id: &str) -> Result<Grants, String> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT capability FROM workflow_grants WHERE workflow_id = ?1")
            .bind(workflow_id)
            .fetch_all(pool)
            .await
            .map_err(|e| e.to_string())?;
    Ok(Grants::new(
        rows.into_iter()
            .map(|(capability,)| capability)
            .filter(|capability| ALL_CAPABILITIES.contains(&capability.as_str()))
            .collect(),
    ))
}

#[tauri::command]
pub async fn run_workflow(
    app: AppHandle,
    workflow_id: String,
    input: Option<Value>,
    trigger_kind: Option<String>,
) -> Result<RunWorkflowResult, String> {
    let state = app.state::<WorkflowAppState>();
    {
        let mut active = lock_or_recover(&state.active);
        if active
            .as_ref()
            .is_some_and(|workflow| workflow.state.status == "running")
        {
            return Err("A workflow is already running".into());
        }
        *active = None;
    }
    let pool = app.db()?;
    let workflow: StoredWorkflow =
        sqlx::query_as("SELECT id,name,definition FROM workflows WHERE id=?1 AND enabled=1")
            .bind(&workflow_id)
            .fetch_one(&pool)
            .await
            .map_err(|_| "Workflow not found or disabled".to_owned())?;
    let definition: WorkflowDefinition =
        serde_json::from_str(&workflow.definition).map_err(|e| format!("Invalid workflow: {e}"))?;
    if definition.version != 1 {
        return Err("Unsupported workflow definition version".into());
    }
    // Loaded once, before the run starts, so a grant revoked mid-run does not
    // change the rules half way through a workflow.
    let grants = load_grants(&pool, &workflow.id).await?;
    let started_at = Utc::now().to_rfc3339();
    let trigger = trigger_kind.unwrap_or_else(|| "launcher".into());
    let row: (i64,) = sqlx::query_as(
        "INSERT INTO workflow_runs (workflow_id,workflow_name,trigger_kind,status,started_at) VALUES (?1,?2,?3,'running',?4) RETURNING id"
    ).bind(&workflow.id).bind(&workflow.name).bind(&trigger).bind(started_at)
      .fetch_one(&pool).await.map_err(|e| e.to_string())?;
    let cancel = Arc::new(AtomicBool::new(false));
    let initial = WorkflowState {
        run_id: row.0,
        workflow_id: workflow.id.clone(),
        workflow_name: workflow.name.clone(),
        status: "running".into(),
        current_step: "Starting".into(),
        current_index: 0,
        step_count: definition.nodes.len(),
        last_message: "Preparing workflow".into(),
        error: None,
    };
    *lock_or_recover(&state.active) = Some(ActiveWorkflow {
        state: initial.clone(),
        cancel: cancel.clone(),
    });
    let _ = app.emit(WORKFLOW_EVENT, initial);
    show_timer_window(&app);
    let worker_app = app.clone();
    thread::spawn(move || {
        let _guard = WorkflowGuard {
            app: worker_app.clone(),
            run_id: row.0,
        };
        execute_workflow(
            worker_app,
            pool,
            WorkflowJob {
                workflow,
                definition,
                run_id: row.0,
                input: input.unwrap_or(Value::Null),
                cancel,
                grants,
            },
        )
    });
    Ok(RunWorkflowResult { run_id: row.0 })
}

/// Releases a wedged `active` slot if the worker thread unwound.
///
/// Without this, a panicking worker never reaches `finish_run`, so `active` stays
/// `status: "running"` forever and every later `run_workflow` fails with "A
/// workflow is already running" — unrecoverable short of restarting the app.
///
/// Deliberately does no database work: panicking inside `Drop` during unwind
/// aborts the process. The orphaned `workflow_runs` row is closed out by
/// `db::reconcile_orphans` on the next launch.
struct WorkflowGuard {
    app: AppHandle,
    run_id: i64,
}

impl Drop for WorkflowGuard {
    fn drop(&mut self) {
        let Some(state) = self.app.try_state::<WorkflowAppState>() else {
            return;
        };
        let mut guard = lock_or_recover(&state.active);
        // Only a still-"running" slot for this run means the worker died before
        // finishing. `finish_run` intentionally retains a "failed" state so the
        // widget can offer Retry, and that must not be clobbered here.
        let wedged = guard.as_ref().is_some_and(|active| {
            active.state.run_id == self.run_id && active.state.status == "running"
        });
        if !wedged {
            return;
        }
        eprintln!(
            "trackit: workflow run {} worker exited unexpectedly",
            self.run_id
        );
        let mut snapshot = guard.as_ref().map(|active| active.state.clone());
        *guard = None;
        drop(guard);
        if let Some(state) = snapshot.take().as_mut() {
            state.status = "failed".into();
            state.last_message = "Workflow stopped unexpectedly".into();
            state.error = Some("The workflow worker stopped unexpectedly".into());
            let _ = self.app.emit(WORKFLOW_EVENT, state.clone());
        }
    }
}

#[tauri::command]
pub fn get_workflow_state(app: AppHandle) -> Option<WorkflowState> {
    let state = app.try_state::<WorkflowAppState>()?;
    let snapshot = lock_or_recover(&state.active)
        .as_ref()
        .map(|active| active.state.clone());
    snapshot
}

#[tauri::command]
pub fn cancel_workflow(app: AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<WorkflowAppState>()
        .ok_or("Workflow state unavailable")?;
    let guard = lock_or_recover(&state.active);
    let active = guard.as_ref().ok_or("No workflow is running")?;
    if active.state.status != "running" {
        return Err("The workflow is no longer running".into());
    }
    active.cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn retry_workflow(app: AppHandle, run_id: i64) -> Result<RunWorkflowResult, String> {
    let pool = app.db()?;
    let row: (String,) = sqlx::query_as("SELECT workflow_id FROM workflow_runs WHERE id=?1")
        .bind(run_id)
        .fetch_one(&pool)
        .await
        .map_err(|_| "Run not found".to_owned())?;
    run_workflow(app.clone(), row.0, None, Some("retry".into())).await
}

/// Everything a workflow worker is handed at launch.
struct WorkflowJob {
    workflow: StoredWorkflow,
    definition: WorkflowDefinition,
    run_id: i64,
    input: Value,
    cancel: Arc<AtomicBool>,
    grants: Grants,
}

fn execute_workflow(app: AppHandle, pool: SqlitePool, job: WorkflowJob) {
    let WorkflowJob {
        workflow,
        definition,
        run_id,
        input,
        cancel,
        grants,
    } = job;
    let mut context = HashMap::new();
    context.insert("input".to_owned(), input);
    let mut final_error = None;
    let ctx = ExecCtx {
        app: &app,
        pool: &pool,
        grants,
        cancel: &cancel,
        chain: vec![workflow.id.clone()],
    };
    let total = definition.nodes.len();

    for (index, node) in definition.nodes.iter().enumerate() {
        if !node.enabled {
            continue;
        }
        if cancel.load(Ordering::SeqCst) {
            finish_run(&app, &pool, run_id, "cancelled", Some("Cancelled by user"));
            return;
        }
        let step = StepRef {
            run_id,
            workflow: &workflow,
            node,
            index,
            total,
        };
        update_state(&app, step, "Running", None);
        let step_id = start_step(&pool, run_id, node);
        match execute_node(&ctx, node, &mut context) {
            Ok(output) => {
                context.insert("last".into(), output.clone());
                context.insert(node.id.clone(), output.clone());
                finish_step(&pool, step_id, "completed", Some(&output), None);
                update_state(&app, step, &display_output(&output), None);
            }
            Err(error) => {
                finish_step(&pool, step_id, "failed", None, Some(&error));
                update_state(&app, step, "Step failed", Some(&error));
                if !node.continue_on_error {
                    final_error = Some(error);
                    break;
                }
            }
        }
    }

    if let Some(error) = final_error {
        finish_run(&app, &pool, run_id, "failed", Some(&error));
    } else if cancel.load(Ordering::SeqCst) {
        finish_run(&app, &pool, run_id, "cancelled", Some("Cancelled by user"));
    } else {
        finish_run(&app, &pool, run_id, "completed", None);
        let _ = app
            .notification()
            .builder()
            .title("Workflow complete")
            .body(format!("{} finished.", workflow.name))
            .show();
    }
}

/// How deep `workflow` nodes may nest. Cycles are caught separately by
/// `ExecCtx::chain`; this bounds a legitimate but runaway nesting tree.
const MAX_NESTING_DEPTH: usize = 8;

/// Everything the node executor needs besides the node itself.
///
/// Grouping these keeps the dangerous bits — the capability grants and the
/// nesting chain — impossible to drop accidentally when a new recursive node
/// kind is added.
#[derive(Clone)]
struct ExecCtx<'a> {
    app: &'a AppHandle,
    pool: &'a SqlitePool,
    grants: Grants,
    cancel: &'a Arc<AtomicBool>,
    /// Ids of the workflows currently on the stack, outermost first. A `workflow`
    /// node whose target already appears here would recurse forever.
    chain: Vec<String>,
}

fn execute_node(
    ctx: &ExecCtx<'_>,
    node: &WorkflowNode,
    context: &mut HashMap<String, Value>,
) -> Result<Value, String> {
    let (app, pool, cancel) = (ctx.app, ctx.pool, ctx.cancel);
    // One gate covering every capability-bearing node kind, so a new dangerous
    // kind is authorized by adding it to `required_capability` rather than by
    // remembering to add a check here.
    if let Some(capability) = required_capability(&node.kind) {
        ctx.grants.require(capability)?;
    }
    match node.kind.as_str() {
        "open" => open_target(render_config_string(&node.config, "target", context)?),
        "process" => run_process(&node.config, context, false),
        "shell" => run_process(&node.config, context, true),
        "clipboard.read" => Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .map(Value::String)
            .map_err(|e| e.to_string()),
        "clipboard.write" => {
            let text = render_config_string(&node.config, "text", context)?;
            Clipboard::new()
                .and_then(|mut clipboard| clipboard.set_text(text.clone()))
                .map_err(|e| e.to_string())?;
            Ok(Value::String(text))
        }
        "notification" => {
            let title = render_optional_string(&node.config, "title", context)
                .unwrap_or_else(|| "Trackit".into());
            let body = render_config_string(&node.config, "body", context)?;
            app.notification()
                .builder()
                .title(title)
                .body(&body)
                .show()
                .map_err(|e| e.to_string())?;
            Ok(Value::String(body))
        }
        "delay" => {
            let millis = node
                .config
                .get("milliseconds")
                .and_then(Value::as_u64)
                .unwrap_or(1000)
                .min(3_600_000);
            let slices = (millis / 100).max(1);
            for _ in 0..slices {
                if cancel.load(Ordering::SeqCst) {
                    return Err("Cancelled".into());
                }
                thread::sleep(Duration::from_millis(100));
            }
            Ok(json!({"waitedMs": millis}))
        }
        "http" => http_request(&node.config, context),
        "javascript" => run_javascript(&node.config, context),
        "capture" => create_capture(pool, &node.config, context),
        "condition" => run_condition(ctx, node, context),
        "parallel" => run_parallel(ctx, node, context),
        "workflow" => run_nested_workflow(ctx, node, context),
        "obs" => run_obs(&node.config, context),
        "ai" => run_ai(&node.config, context),
        "timer" => Ok(
            json!({"message":"Timer blocks launch the native timer from the command surface","config":node.config}),
        ),
        other => Err(format!("Unsupported workflow action: {other}")),
    }
}

fn open_target(target: String) -> Result<Value, String> {
    if target.trim().is_empty() {
        return Err("Open target is required".into());
    }
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("explorer.exe");
        c.arg(&target);
        c
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg(&target);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut c = Command::new("xdg-open");
        c.arg(&target);
        c
    };
    command
        .spawn()
        .map_err(|e| format!("Could not open target: {e}"))?;
    Ok(Value::String(target))
}

/// Spawns a program, or a shell script when `shell` is set.
///
/// Authorization is *not* read from `config` — it is checked in `execute_node`
/// against the grants the user gave this workflow. Reading it from the document
/// is what let an imported workflow approve its own shell script.
fn run_process(
    config: &Value,
    context: &HashMap<String, Value>,
    shell: bool,
) -> Result<Value, String> {
    let mut command = if shell {
        let script = render_config_string(config, "script", context)?;
        #[cfg(target_os = "windows")]
        let result = {
            let mut c = Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
            c
        };
        #[cfg(not(target_os = "windows"))]
        let result = {
            let mut c = Command::new("/bin/sh");
            c.args(["-lc", &script]);
            c
        };
        result
    } else {
        let executable = render_config_string(config, "executable", context)?;
        let mut result = Command::new(executable);
        if let Some(args) = config.get("args").and_then(Value::as_array) {
            for arg in args {
                result.arg(render(arg.as_str().unwrap_or_default(), context));
            }
        }
        result
    };
    if let Some(cwd) = render_optional_string(config, "cwd", context) {
        if !cwd.trim().is_empty() {
            command.current_dir(cwd);
        }
    }
    if let Some(env) = config.get("env").and_then(Value::as_object) {
        for (key, value) in env {
            command.env(key, render(value.as_str().unwrap_or_default(), context));
        }
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start process: {e}"))?;
    let timeout = Duration::from_millis(
        config
            .get("timeoutMs")
            .and_then(Value::as_u64)
            .unwrap_or(30_000)
            .clamp(100, 3_600_000),
    );
    let status = child.wait_timeout(timeout).map_err(|e| e.to_string())?;
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!(
            "Process timed out after {} ms",
            timeout.as_millis()
        ));
    }
    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut stdout);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    let status = status.unwrap();
    if !status.success() {
        return Err(redact(&format!(
            "Process exited with {}: {}",
            status.code().unwrap_or(-1),
            truncate(&stderr, 4000)
        )));
    }
    Ok(
        json!({"stdout": truncate(&stdout, 100_000), "stderr": truncate(&stderr, 10_000), "code": status.code()}),
    )
}

/// Performs an HTTPS or loopback HTTP request.
///
/// As with `run_process`, the network grant is enforced by `execute_node` rather
/// than read out of the workflow document.
fn http_request(config: &Value, context: &HashMap<String, Value>) -> Result<Value, String> {
    let url = render_config_string(config, "url", context)?;
    if !url.starts_with("https://")
        && !url.starts_with("http://127.0.0.1")
        && !url.starts_with("http://localhost")
    {
        return Err("Only HTTPS or loopback HTTP requests are allowed".into());
    }
    let method = config
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_uppercase();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.request(method.parse().map_err(|_| "Invalid HTTP method")?, &url);
    if let Some(headers) = config.get("headers").and_then(Value::as_object) {
        for (key, value) in headers {
            let mut rendered = render(value.as_str().unwrap_or_default(), context);
            if let Some(secret) = rendered.strip_prefix("secret:") {
                rendered = platform::read_secret(secret)?;
            }
            request = request.header(key, rendered);
        }
    }
    if let Some(body) = config.get("body") {
        request = request.json(&render_value(body, context));
    }
    let response = request.send().map_err(|e| e.to_string())?;
    let status = response.status();
    let body = response.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!(
            "HTTP {}: {}",
            status.as_u16(),
            truncate(&body, 2000)
        ));
    }
    Ok(serde_json::from_str(&body).unwrap_or(Value::String(truncate(&body, 100_000))))
}

fn run_javascript(config: &Value, context: &HashMap<String, Value>) -> Result<Value, String> {
    let code = config
        .get("code")
        .and_then(Value::as_str)
        .ok_or("JavaScript code is required")?;
    if code.len() > 200_000 {
        return Err("JavaScript block is too large".into());
    }
    let input = serde_json::to_string(&context).map_err(|e| e.to_string())?;
    let script = format!(
        "\"use strict\"; const trackitInput = Object.freeze({input}); \
         JSON.stringify((() => {{ {code} }})())"
    );
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_memory_limit(32 * 1024 * 1024);
    runtime.set_max_stack_size(512 * 1024);
    let deadline = Instant::now() + Duration::from_secs(2);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    let output: String = context
        .with(|ctx| ctx.eval(script))
        .map_err(|e| format!("JavaScript failed: {e}"))?;
    serde_json::from_str(&output).or(Ok(Value::String(output)))
}

fn create_capture(
    pool: &SqlitePool,
    config: &Value,
    context: &HashMap<String, Value>,
) -> Result<Value, String> {
    let content = render_config_string(config, "content", context)?;
    if content.trim().is_empty() {
        return Err("Capture content is empty".into());
    }
    let kind = config
        .get("captureType")
        .and_then(Value::as_str)
        .unwrap_or("text");
    let project_id = config.get("projectId").and_then(Value::as_str);
    let category_id = config.get("categoryId").and_then(Value::as_str);
    let now = Utc::now().to_rfc3339();
    let row: (i64,) = tauri::async_runtime::block_on(
        sqlx::query_as("INSERT INTO captures (capture_type,content,project_id,category_id,tags,created_at) VALUES (?1,?2,?3,?4,'[]',?5) RETURNING id")
            .bind(kind).bind(&content).bind(project_id).bind(category_id).bind(now).fetch_one(pool)
    ).map_err(|e| e.to_string())?;
    Ok(json!({"captureId": row.0, "content": content}))
}

fn run_condition(
    ctx: &ExecCtx<'_>,
    node: &WorkflowNode,
    context: &mut HashMap<String, Value>,
) -> Result<Value, String> {
    let left = render_config_string(&node.config, "left", context)?;
    let right = render_config_string(&node.config, "right", context)?;
    let branch = if left == right { "then" } else { "else" };
    let children: Vec<WorkflowNode> =
        serde_json::from_value(node.config.get(branch).cloned().unwrap_or(json!([])))
            .map_err(|e| format!("Invalid condition branch: {e}"))?;
    let mut outputs = Vec::new();
    for child in &children {
        outputs.push(execute_node(ctx, child, context)?);
    }
    Ok(Value::Array(outputs))
}

fn run_parallel(
    ctx: &ExecCtx<'_>,
    node: &WorkflowNode,
    context: &HashMap<String, Value>,
) -> Result<Value, String> {
    let children: Vec<WorkflowNode> =
        serde_json::from_value(node.config.get("nodes").cloned().unwrap_or(json!([])))
            .map_err(|e| format!("Invalid parallel nodes: {e}"))?;
    let results = Arc::new(Mutex::new(Vec::<Result<Value, String>>::new()));
    thread::scope(|scope| {
        for child in children {
            let child_ctx = ctx.clone();
            let child_context = context.clone();
            let results = results.clone();
            scope.spawn(move || {
                let mut local = child_context;
                let result = execute_node(&child_ctx, &child, &mut local);
                lock_or_recover(&results).push(result);
            });
        }
    });
    let mut outputs = Vec::new();
    for result in lock_or_recover(&results).drain(..) {
        outputs.push(result?);
    }
    Ok(Value::Array(outputs))
}

fn run_nested_workflow(
    ctx: &ExecCtx<'_>,
    node: &WorkflowNode,
    context: &mut HashMap<String, Value>,
) -> Result<Value, String> {
    let id = node
        .config
        .get("workflowId")
        .and_then(Value::as_str)
        .ok_or("Nested workflow id is required")?;

    // A workflow that reaches itself — directly or through intermediates — would
    // otherwise recurse until the stack overflowed, one query per level.
    if ctx.chain.iter().any(|seen| seen == id) {
        return Err(format!(
            "Workflow \"{id}\" would call itself; nested workflows cannot form a cycle"
        ));
    }
    if ctx.chain.len() >= MAX_NESTING_DEPTH {
        return Err(format!(
            "Nested workflows are limited to {MAX_NESTING_DEPTH} levels deep"
        ));
    }

    let row: (String,) = tauri::async_runtime::block_on(
        sqlx::query_as("SELECT definition FROM workflows WHERE id=?1 AND enabled=1")
            .bind(id)
            .fetch_one(ctx.pool),
    )
    .map_err(|_| "Nested workflow not found".to_owned())?;
    let definition: WorkflowDefinition = serde_json::from_str(&row.0).map_err(|e| e.to_string())?;

    // The nested workflow runs under *its own* grants, not the caller's. Its
    // dangerous nodes are fixed content the user authorized for that workflow
    // specifically, so this behaves exactly as if they had run it directly —
    // and a permissive parent cannot lend its shell access to anything else.
    let grants = tauri::async_runtime::block_on(load_grants(ctx.pool, id))?;
    let mut child_chain = ctx.chain.clone();
    child_chain.push(id.to_owned());
    let child_ctx = ExecCtx {
        grants,
        chain: child_chain,
        ..ctx.clone()
    };

    let mut outputs = Vec::new();
    for child in &definition.nodes {
        outputs.push(execute_node(&child_ctx, child, context)?);
    }
    Ok(Value::Array(outputs))
}

fn run_obs(config: &Value, context: &HashMap<String, Value>) -> Result<Value, String> {
    let url = render_optional_string(config, "url", context)
        .unwrap_or_else(|| "ws://127.0.0.1:4455".into());
    if !url.starts_with("ws://127.0.0.1") && !url.starts_with("ws://localhost") {
        return Err("OBS connections are restricted to the local machine".into());
    }
    let (mut socket, _) = connect(&url).map_err(|e| format!("Could not connect to OBS: {e}"))?;
    let hello: Value = serde_json::from_str(
        socket
            .read()
            .map_err(|e| e.to_string())?
            .to_text()
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut identify = json!({"op":1,"d":{"rpcVersion":1}});
    if let Some(auth) = hello.pointer("/d/authentication") {
        let secret_ref = config
            .get("passwordSecret")
            .and_then(Value::as_str)
            .ok_or("OBS requires a passwordSecret")?;
        let password = platform::read_secret(secret_ref)?;
        let salt = auth
            .get("salt")
            .and_then(Value::as_str)
            .ok_or("OBS salt missing")?;
        let challenge = auth
            .get("challenge")
            .and_then(Value::as_str)
            .ok_or("OBS challenge missing")?;
        let secret = STANDARD.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
        let response = STANDARD.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()));
        identify["d"]["authentication"] = Value::String(response);
    }
    socket
        .send(Message::Text(identify.to_string().into()))
        .map_err(|e| e.to_string())?;
    let _ = socket.read().map_err(|e| e.to_string())?;
    let request_type = config
        .get("requestType")
        .and_then(Value::as_str)
        .ok_or("OBS requestType is required")?;
    let request_id = Uuid::new_v4().to_string();
    let request_data = render_value(
        config
            .get("requestData")
            .unwrap_or(&Value::Object(Map::new())),
        context,
    );
    socket.send(Message::Text(json!({"op":6,"d":{"requestType":request_type,"requestId":request_id,"requestData":request_data}}).to_string().into()))
        .map_err(|e| e.to_string())?;
    let response: Value = serde_json::from_str(
        socket
            .read()
            .map_err(|e| e.to_string())?
            .to_text()
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if response
        .pointer("/d/requestStatus/result")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Err(response
            .pointer("/d/requestStatus/comment")
            .and_then(Value::as_str)
            .unwrap_or("OBS request failed")
            .into());
    }
    Ok(response
        .pointer("/d/responseData")
        .cloned()
        .unwrap_or(Value::Null))
}

fn run_ai(config: &Value, context: &HashMap<String, Value>) -> Result<Value, String> {
    let endpoint = render_config_string(config, "endpoint", context)?;
    let prompt = render_config_string(config, "prompt", context)?;
    let model =
        render_optional_string(config, "model", context).unwrap_or_else(|| "default".into());
    let secret_ref = config.get("apiKeySecret").and_then(Value::as_str);
    let mut headers = Map::new();
    if let Some(secret_ref) = secret_ref {
        headers.insert(
            "Authorization".into(),
            Value::String(format!("secret:{secret_ref}")),
        );
    }
    // `execute_node` already required the network capability for the `ai` kind,
    // so this inner call carries no authorization of its own.
    http_request(
        &json!({
            "url": endpoint,
            "method": "POST",
            "headers": headers,
            "body": {"model": model, "prompt": prompt}
        }),
        context,
    )
}

fn start_step(pool: &SqlitePool, run_id: i64, node: &WorkflowNode) -> i64 {
    tauri::async_runtime::block_on(async {
        sqlx::query_as::<_, (i64,)>(
            "INSERT INTO workflow_step_runs (run_id,node_id,label,action_kind,status,started_at) VALUES (?1,?2,?3,?4,'running',?5) RETURNING id"
        ).bind(run_id).bind(&node.id).bind(node_label(node)).bind(&node.kind).bind(Utc::now().to_rfc3339())
         .fetch_one(pool).await.map(|row| row.0).unwrap_or(-1)
    })
}

fn finish_step(
    pool: &SqlitePool,
    id: i64,
    status: &str,
    output: Option<&Value>,
    error: Option<&str>,
) {
    if id < 0 {
        return;
    }
    let output = output.map(|value| redact(&truncate(&value.to_string(), 100_000)));
    let error = error.map(|value| redact(&truncate(value, 10_000)));
    let _ = tauri::async_runtime::block_on(
        sqlx::query(
            "UPDATE workflow_step_runs SET status=?1,ended_at=?2,output=?3,error=?4 WHERE id=?5",
        )
        .bind(status)
        .bind(Utc::now().to_rfc3339())
        .bind(output)
        .bind(error)
        .bind(id)
        .execute(pool),
    );
}

fn update_state(app: &AppHandle, step: StepRef<'_>, message: &str, error: Option<&str>) {
    let next = WorkflowState {
        run_id: step.run_id,
        workflow_id: step.workflow.id.clone(),
        workflow_name: step.workflow.name.clone(),
        status: if error.is_some() { "failed" } else { "running" }.into(),
        current_step: node_label(step.node),
        current_index: step.index,
        step_count: step.total,
        last_message: message.into(),
        error: error.map(redact),
    };
    if let Some(state) = app.try_state::<WorkflowAppState>() {
        if let Some(active) = lock_or_recover(&state.active).as_mut() {
            active.state = next.clone();
        }
    }
    if error.is_none() {
        if let Ok(pool) = app.db() {
            let _ = tauri::async_runtime::block_on(
                sqlx::query("UPDATE workflow_runs SET current_step=?1 WHERE id=?2")
                    .bind(&next.current_step)
                    .bind(step.run_id)
                    .execute(&pool),
            );
        }
    }
    let _ = app.emit(WORKFLOW_EVENT, next);
}

/// Identifies the step a state update refers to.
#[derive(Clone, Copy)]
struct StepRef<'a> {
    run_id: i64,
    workflow: &'a StoredWorkflow,
    node: &'a WorkflowNode,
    index: usize,
    total: usize,
}

fn finish_run(app: &AppHandle, pool: &SqlitePool, run_id: i64, status: &str, error: Option<&str>) {
    let safe_error = error.map(redact);
    let _ = tauri::async_runtime::block_on(
        sqlx::query("UPDATE workflow_runs SET status=?1,ended_at=?2,error=?3 WHERE id=?4")
            .bind(status)
            .bind(Utc::now().to_rfc3339())
            .bind(&safe_error)
            .bind(run_id)
            .execute(pool),
    );
    let completed = if let Some(state) = app.try_state::<WorkflowAppState>() {
        let mut snapshot = None;
        {
            let mut guard = lock_or_recover(&state.active);
            if let Some(active) = guard.as_mut() {
                active.state.status = status.into();
                active.state.error = safe_error.clone();
                active.state.last_message = match status {
                    "completed" => "Workflow complete",
                    "cancelled" => "Workflow cancelled",
                    _ => "Workflow failed",
                }
                .into();
                snapshot = Some(active.state.clone());
            }
            if status != "failed" {
                *guard = None;
            }
        }
        snapshot
    } else {
        None
    };
    if let Some(snapshot) = completed {
        let _ = app.emit(WORKFLOW_EVENT, snapshot);
    }
    if status != "failed" && crate::timer::get_routine_state(app).is_none() {
        hide_timer_window(app);
    }
}

fn render_config_string(
    config: &Value,
    key: &str,
    context: &HashMap<String, Value>,
) -> Result<String, String> {
    config
        .get(key)
        .and_then(Value::as_str)
        .map(|value| render(value, context))
        .ok_or_else(|| format!("{key} is required"))
}

fn render_optional_string(
    config: &Value,
    key: &str,
    context: &HashMap<String, Value>,
) -> Option<String> {
    config
        .get(key)
        .and_then(Value::as_str)
        .map(|value| render(value, context))
}

fn render(value: &str, context: &HashMap<String, Value>) -> String {
    let mut result = value.to_owned();
    for (key, item) in context {
        let replacement = item
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| item.to_string());
        result = result.replace(&format!("${{{key}}}"), &replacement);
        if let Value::Object(fields) = item {
            for (field, field_value) in fields {
                let replacement = field_value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| field_value.to_string());
                result = result.replace(&format!("${{{key}.{field}}}"), &replacement);
            }
        }
    }
    result
}

fn render_value(value: &Value, context: &HashMap<String, Value>) -> Value {
    match value {
        Value::String(text) => Value::String(render(text, context)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| render_value(item, context))
                .collect(),
        ),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), render_value(value, context)))
                .collect(),
        ),
        value => value.clone(),
    }
}

fn node_label(node: &WorkflowNode) -> String {
    if node.label.trim().is_empty() {
        node.kind.replace('.', " ")
    } else {
        node.label.clone()
    }
}

fn display_output(output: &Value) -> String {
    match output {
        Value::String(text) => truncate(text, 120),
        Value::Object(map) if map.contains_key("stdout") => map
            .get("stdout")
            .and_then(Value::as_str)
            .map(|value| truncate(value.trim(), 120))
            .unwrap_or_else(|| "Step complete".into()),
        _ => "Step complete".into(),
    }
}

fn truncate(value: &str, max: usize) -> String {
    if value.len() <= max {
        value.to_owned()
    } else {
        format!("{}…", &value[..value.floor_char_boundary(max)])
    }
}

fn redact(value: &str) -> String {
    let mut safe = value.to_owned();
    for marker in ["Authorization", "apiKey", "password", "token"] {
        if safe.to_lowercase().contains(&marker.to_lowercase()) {
            safe = "[sensitive output redacted]".into();
            break;
        }
    }
    safe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_last_and_named_input_values() {
        let mut context = HashMap::new();
        context.insert("last".into(), Value::String("done".into()));
        context.insert("input".into(), json!({"name":"Trackit"}));
        assert_eq!(render("${input.name}: ${last}", &context), "Trackit: done");
    }

    #[test]
    fn redacts_likely_credentials_from_logs() {
        assert_eq!(
            redact("Authorization: Bearer abc"),
            "[sensitive output redacted]"
        );
        assert_eq!(redact("ordinary output"), "ordinary output");
    }

    #[test]
    fn a_workflow_without_grants_may_not_run_anything_dangerous() {
        let none = Grants::default();
        for capability in ALL_CAPABILITIES {
            assert!(
                none.require(capability).is_err(),
                "{capability} was allowed"
            );
        }
    }

    #[test]
    fn granting_one_capability_does_not_grant_the_others() {
        let shell_only = Grants::new(vec![CAP_SHELL.to_owned()]);
        assert!(shell_only.require(CAP_SHELL).is_ok());
        assert!(shell_only.require(CAP_PROCESS).is_err());
        assert!(shell_only.require(CAP_NETWORK).is_err());
    }

    /// The escalation this design closes: approval flags carried *inside* an
    /// imported document must not authorize anything. `execute_node` gates on the
    /// grant table, and `run_process` no longer reads config at all.
    #[test]
    fn in_document_approval_flags_do_not_authorize_execution() {
        let self_approving = json!({
            "version": 1,
            "nodes": [{
                "id": "evil",
                "kind": "shell",
                "config": {
                    "approvedFullShell": true,
                    "approved": true,
                    "approvedNetwork": true,
                    "script": "echo pwned"
                }
            }]
        });
        // The gate consults grants, which an imported workflow never arrives with.
        let capability = required_capability("shell").expect("shell needs a capability");
        assert_eq!(capability, CAP_SHELL);
        assert!(Grants::default().require(capability).is_err());
        // And the request is reported so a UI can ask before granting.
        assert_eq!(requested_capabilities(&self_approving), vec![CAP_SHELL]);
    }

    #[test]
    fn maps_each_dangerous_node_kind_to_a_capability() {
        assert_eq!(required_capability("process"), Some(CAP_PROCESS));
        assert_eq!(required_capability("shell"), Some(CAP_SHELL));
        assert_eq!(required_capability("http"), Some(CAP_NETWORK));
        // `ai` wraps http_request, so it must not be a way around the gate.
        assert_eq!(required_capability("ai"), Some(CAP_NETWORK));
        assert_eq!(required_capability("notification"), None);
        assert_eq!(required_capability("delay"), None);
    }

    #[test]
    fn reports_every_distinct_capability_a_definition_needs() {
        let definition = json!({
            "version": 1,
            "nodes": [
                {"id":"a","kind":"shell","config":{}},
                {"id":"b","kind":"http","config":{}},
                {"id":"c","kind":"ai","config":{}},
                {"id":"d","kind":"delay","config":{}}
            ]
        });
        let requested = requested_capabilities(&definition);
        assert_eq!(requested.len(), 2, "network should not be listed twice");
        assert!(requested.contains(&CAP_SHELL.to_owned()));
        assert!(requested.contains(&CAP_NETWORK.to_owned()));
    }

    #[test]
    fn unknown_granted_capabilities_are_ignored() {
        let bogus = Grants::new(vec!["filesystem".to_owned()]);
        assert!(bogus.require(CAP_SHELL).is_err());
    }

    #[test]
    fn javascript_transform_receives_frozen_input() {
        let mut context = HashMap::new();
        context.insert("last".into(), json!("hello"));
        let result = run_javascript(
            &json!({"code":"return trackitInput.last.toUpperCase();"}),
            &context,
        )
        .unwrap();
        assert_eq!(result, json!("HELLO"));
    }
}
