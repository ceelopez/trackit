/**
 * The only place in `src/` allowed to import `invoke`.
 *
 * Every Tauri command reachable from the frontend appears here exactly once, with
 * its argument names and return type written down. That gives three things a bare
 * `invoke("some_name")` cannot:
 *
 * - a compile error when a call passes the wrong arguments,
 * - a single place to fix when a Rust signature changes, and
 * - a boundary `scripts/check-ipc.mjs` can verify against
 *   `src-tauri/src/lib.rs`, so a renamed command fails CI instead of failing at
 *   runtime under the user's cursor.
 *
 * Conventions:
 * - `invoke<void>` for a Rust `Result<(), String>`.
 * - `invoke<T | null>` for a Rust `Option<T>`.
 * - Optional arguments are passed as `undefined`; serde reads a missing key as
 *   `None`, so they must not be stripped from the payload object.
 */

import { invoke } from "@tauri-apps/api/core";
import type {
  ActiveContext,
  AppSettings,
  BehaviorUsage,
  Capture,
  CaptureCategory,
  CreativeReview,
  Dashboard,
  ExtensionRecord,
  ImportedWorkflow,
  LauncherCommand,
  NewCapture,
  Project,
  RoutineState,
  RunWorkflowResult,
  SaveProject,
  SaveTrigger,
  SaveWorkflow,
  Theme,
  Workflow,
  WorkflowCapability,
  WorkflowState,
  WorkflowTrigger,
} from "./types";

/** False when running in a plain browser (`pnpm dev` without Tauri). */
export const isTauri = "__TAURI_INTERNALS__" in window;

export const ipc = {
  // ── routines: src-tauri/src/commands.rs ──────────────────────────────────
  startFocus: (rounds: number) => invoke<number>("start_focus", { rounds }),
  startRelax: (durationMin: number) => invoke<number>("start_relax", { durationMin }),
  startMeditation: (durationMin: number) => invoke<number>("start_meditation", { durationMin }),
  startTimer: (durationMin: number) => invoke<number>("start_timer", { durationMin }),
  startLearning: () => invoke<number>("start_learning"),
  cancelRoutine: () => invoke<boolean>("cancel_routine"),
  stopLearning: () => invoke<void>("stop_learning"),
  skipBreak: () => invoke<void>("skip_break"),
  getRoutineState: () => invoke<RoutineState | null>("get_routine_state"),
  getBehaviorUsage: () => invoke<BehaviorUsage[]>("get_behavior_usage"),
  getDashboard: () => invoke<Dashboard>("get_dashboard"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (dailyGoalMin: number, favoriteThreshold: number) =>
    invoke<void>("save_settings", { dailyGoalMin, favoriteThreshold }),
  hideOverlay: () => invoke<void>("hide_overlay"),
  hideTimerWindow: () => invoke<void>("hide_timer_window"),

  // ── context: src-tauri/src/context.rs ────────────────────────────────────
  getActiveContext: () => invoke<ActiveContext>("get_active_context"),

  // ── launcher + workflows: src-tauri/src/platform.rs ──────────────────────
  listLauncherCommands: () => invoke<LauncherCommand[]>("list_launcher_commands"),
  listWorkflows: () => invoke<Workflow[]>("list_workflows"),
  saveWorkflow: (workflow: SaveWorkflow) => invoke<Workflow>("save_workflow", { workflow }),
  deleteWorkflow: (id: string) => invoke<void>("delete_workflow", { id }),
  exportWorkflow: (id: string) => invoke<string>("export_workflow", { id }),
  importWorkflow: (json: string) => invoke<ImportedWorkflow>("import_workflow", { json }),

  /**
   * Capability grants. `setWorkflowGrants` is the only path that writes
   * authorization for dangerous workflow blocks, and exists to be driven by a
   * deliberate user action — never inferred from a file or a default.
   */
  listWorkflowGrants: (id: string) => invoke<WorkflowCapability[]>("list_workflow_grants", { id }),
  setWorkflowGrants: (id: string, capabilities: WorkflowCapability[]) =>
    invoke<WorkflowCapability[]>("set_workflow_grants", { id, capabilities }),

  // ── projects + captures ─────────────────────────────────────────────────
  listProjects: () => invoke<Project[]>("list_projects"),
  saveProject: (project: SaveProject) => invoke<Project>("save_project", { project }),
  deleteProject: (id: string) => invoke<void>("delete_project", { id }),
  createCapture: (capture: NewCapture) => invoke<Capture>("create_capture", { capture }),
  listCaptures: (limit?: number) => invoke<Capture[]>("list_captures", { limit }),
  deleteCapture: (id: number) => invoke<void>("delete_capture", { id }),
  listCaptureCategories: () => invoke<CaptureCategory[]>("list_capture_categories"),
  createCaptureCategory: (name: string, color?: string) =>
    invoke<CaptureCategory>("create_capture_category", { name, color }),
  deleteCaptureCategory: (id: string) => invoke<void>("delete_capture_category", { id }),

  // ── themes ──────────────────────────────────────────────────────────────
  listThemes: () => invoke<Theme[]>("list_themes"),
  saveTheme: (id: string | null, name: string, tokens: unknown) =>
    invoke<Theme>("save_theme", { id, name, tokens }),
  setActiveTheme: (id: string) => invoke<void>("set_active_theme", { id }),
  getActiveTheme: () => invoke<Theme>("get_active_theme"),

  // ── extensions ──────────────────────────────────────────────────────────
  installExtensionManifest: (manifestJson: string, developerMode: boolean) =>
    invoke<ExtensionRecord>("install_extension_manifest", { manifestJson, developerMode }),
  installExtensionBundle: (bundlePath: string, developerMode: boolean) =>
    invoke<ExtensionRecord>("install_extension_bundle", { bundlePath, developerMode }),
  runExtensionCommand: (actionRef: string, input: unknown) =>
    invoke<unknown>("run_extension_command", { actionRef, input }),
  listExtensions: () => invoke<ExtensionRecord[]>("list_extensions"),
  grantExtensionPermissions: (id: string, permissions: string[]) =>
    invoke<void>("grant_extension_permissions", { id, permissions }),
  uninstallExtension: (id: string) => invoke<void>("uninstall_extension", { id }),

  // ── per-command shortcuts, context rules, secrets ───────────────────────
  saveCommandShortcut: (commandId: string, shortcut: string | null) =>
    invoke<void>("save_command_shortcut", { commandId, shortcut }),
  saveCommandContext: (commandId: string, apps: string[]) =>
    invoke<void>("save_command_context", { commandId, apps }),
  creativeReview: () => invoke<CreativeReview>("creative_review"),
  setSecret: (key: string, value: string) => invoke<void>("set_secret", { key, value }),
  deleteSecret: (key: string) => invoke<void>("delete_secret", { key }),

  // ── global shortcut: src-tauri/src/shortcuts.rs ──────────────────────────
  setLauncherShortcut: (shortcut: string) => invoke<void>("set_launcher_shortcut", { shortcut }),
  getLauncherShortcut: () => invoke<string>("get_launcher_shortcut"),

  // ── triggers: src-tauri/src/triggers.rs ─────────────────────────────────
  listWorkflowTriggers: (workflowId?: string) =>
    invoke<WorkflowTrigger[]>("list_workflow_triggers", { workflowId }),
  saveWorkflowTrigger: (trigger: SaveTrigger) =>
    invoke<WorkflowTrigger>("save_workflow_trigger", { trigger }),
  deleteWorkflowTrigger: (id: string) => invoke<void>("delete_workflow_trigger", { id }),
  runDeepLink: (url: string) => invoke<number>("run_deep_link", { url }),

  // ── workflow execution: src-tauri/src/workflow.rs ────────────────────────
  runWorkflow: (workflowId: string, input: unknown, triggerKind: string) =>
    invoke<RunWorkflowResult>("run_workflow", { workflowId, input, triggerKind }),
  getWorkflowState: () => invoke<WorkflowState | null>("get_workflow_state"),
  cancelWorkflow: () => invoke<void>("cancel_workflow"),
  retryWorkflow: (runId: number) => invoke<RunWorkflowResult>("retry_workflow", { runId }),
} as const;
