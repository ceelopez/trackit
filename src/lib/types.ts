/**
 * Canonical TypeScript shapes for everything that crosses the Tauri IPC boundary.
 *
 * Each group points at the Rust type it mirrors. When you change a struct on the
 * Rust side, change it here too — `scripts/check-ipc.mjs` verifies command and
 * argument names but cannot see into return types, so these pointers are the
 * trail to follow.
 *
 * Rust `Option<T>` serializes to `T | null`, and `#[serde(rename_all =
 * "camelCase")]` is what makes these field names camelCase.
 */

import type { ContextRule, InputSchema } from "../../sdk/trackit";

// ── src-tauri/src/timer.rs ──────────────────────────────────────────────────

/** `timer::RoutineState` */
export interface RoutineState {
  routineId: number;
  routineType: string;
  phaseType: string;
  phaseIndex: number;
  phaseCount: number;
  remainingSec: number;
  phaseTotalSec: number;
  totalSec: number;
  canSkipPhase: boolean;
  isTracking: boolean;
  elapsedSec: number;
  /** Seconds the machine was suspended during this phase or tracker session. */
  awaySec: number;
  /** Emission timestamp, available for interpolating between ticks. */
  nowMs: number;
  /** Set when a timer-path write to SQLite failed, so this run may not be recorded. */
  dbError: string | null;
}

/** `timer::DbErrorEvent`, payload of `trackit://db-error`. */
export interface DbErrorEvent {
  what: string;
  message: string;
}

// ── src-tauri/src/db.rs ─────────────────────────────────────────────────────

/** `db::AppSettings` */
export interface AppSettings {
  dailyGoalMin: number;
  favoriteThreshold: number;
}

/** `db::RecentActivity` */
export interface RecentActivity {
  kind: string;
  startedAt: string;
  status: string;
  durationSec: number;
}

/** `db::Dashboard` */
export interface Dashboard {
  todaySec: number;
  monthSec: number;
  todayCount: number;
  monthCount: number;
  dailyGoalMin: number;
  currentStreak: number;
  recent: RecentActivity[];
}

/** `db::BehaviorUsage` */
export interface BehaviorUsage {
  behavior: string;
  uses: number;
}

// ── src-tauri/src/context.rs ────────────────────────────────────────────────

/** `context::ActiveContext` */
export interface ActiveContext {
  app: string;
  title: string;
  workingDirectory: string;
}

// ── src-tauri/src/platform.rs ───────────────────────────────────────────────

/** `platform::LauncherCommand` */
export interface LauncherCommand {
  id: string;
  sourceKind: "builtin" | "workflow" | "extension";
  sourceId?: string;
  title: string;
  description: string;
  keywords: string;
  category: string;
  icon: string;
  actionKind: "routine" | "panel" | "workflow" | "extension";
  actionRef: string;
  inputSchema: string;
  contextRule?: string;
  shortcut?: string;
}

/**
 * One field of a launcher command's argument form.
 *
 * Distinct from the SDK's {@link InputSchema}: that describes what a *valid*
 * manifest declares, while this is the result of parsing an untrusted
 * `inputSchema` string out of the database, where any field may be absent or the
 * wrong type. `name` is the one field the renderer cannot work without.
 */
export type CommandInput = Partial<InputSchema> & { name: string };

export type { ContextRule, InputSchema };

/** `platform::WorkflowRecord` */
export interface Workflow {
  id: string;
  name: string;
  description: string;
  icon: string;
  keywords: string;
  definition: string;
  enabled: boolean;
  createdAt: string;
  updatedAt: string;
}

/** One node of a workflow definition, as stored inside `Workflow.definition`. */
export interface WorkflowNode {
  id: string;
  kind: string;
  label: string;
  config: Record<string, unknown>;
  enabled: boolean;
  continueOnError: boolean;
}

/** The parsed shape of `Workflow.definition`. */
export interface WorkflowDefinition {
  version: number;
  nodes: WorkflowNode[];
}

/** `platform::SaveWorkflow` — the *input* to `save_workflow`. */
export interface SaveWorkflow {
  /** `null` creates a new workflow; an id updates that one. */
  id: string | null;
  name: string;
  description: string;
  icon: string;
  keywords: string[];
  definition: WorkflowDefinition;
  enabled: boolean;
}

/**
 * `platform::ImportedWorkflow` — result of importing a workflow file.
 *
 * The workflow is always saved with **no** granted capabilities, whatever the
 * file claims. `requested` and `dangerous` exist so the user can be shown what it
 * wants to do before granting anything.
 */
export interface ImportedWorkflow {
  workflow: Workflow;
  /** Capability names the definition would need. */
  requested: WorkflowCapability[];
  /** Readable summary of each dangerous block, e.g. `shell: echo hi`. */
  dangerous: string[];
}

/** Mirrors `workflow::ALL_CAPABILITIES`. */
export type WorkflowCapability = "process" | "shell" | "network";

/** `platform::Project` */
export interface Project {
  id: string;
  name: string;
  description: string;
  color: string;
  rootPath?: string;
  workflowId?: string;
  createdAt: string;
  updatedAt: string;
}

/** `platform::SaveProject` — the *input* to `save_project`. */
export interface SaveProject {
  id: string | null;
  name: string;
  description: string;
  color: string;
  rootPath: string | null;
  workflowId: string | null;
}

/** `platform::Capture` */
export interface Capture {
  id: number;
  captureType: string;
  content: string;
  sourceApp?: string;
  projectId?: string;
  projectName?: string;
  projectColor?: string;
  categoryId?: string;
  categoryName?: string;
  categoryColor?: string;
  tags: string;
  createdAt: string;
}

/** `platform::NewCapture` — the *input* to `create_capture`. */
export interface NewCapture {
  captureType: string;
  content: string;
  sourceApp: string | null;
  projectId: string | null;
  categoryId: string | null;
  tags: string[];
}

/** `platform::CaptureCategory` */
export interface CaptureCategory {
  id: string;
  name: string;
  color: string;
  captureCount: number;
}

/** `platform::Theme` */
export interface Theme {
  id: string;
  name: string;
  tokens: string;
  builtIn: boolean;
}

/** `platform::ExtensionRecord` */
export interface ExtensionRecord {
  id: string;
  name: string;
  version: string;
  manifest: string;
  enabled: boolean;
  developerMode: boolean;
}

/** `platform::CreativeReview` */
export interface CreativeReview {
  completedWorkflows: number;
  failedWorkflows: number;
  capturesToday: number;
  projectsTouched: number;
  recentRuns: WorkflowRun[];
  recentCaptures: Capture[];
}

export interface WorkflowRun {
  id: number;
  workflowId: string;
  workflowName: string;
  triggerKind: string;
  status: string;
  currentStep?: string;
  startedAt: string;
  endedAt?: string;
  error?: string;
}

// ── src-tauri/src/triggers.rs ───────────────────────────────────────────────

/** `triggers::WorkflowTrigger` */
export interface WorkflowTrigger {
  id: string;
  workflowId: string;
  triggerKind: string;
  config: string;
  enabled: boolean;
  lastFired?: string;
  lastError?: string;
}

/** `triggers::SaveTrigger` — the *input* to `save_workflow_trigger`. */
export interface SaveTrigger {
  id: string | null;
  workflowId: string;
  triggerKind: string;
  config: unknown;
  enabled: boolean;
}

// ── src-tauri/src/workflow.rs ───────────────────────────────────────────────

/** `workflow::WorkflowState` */
export interface WorkflowState {
  runId: number;
  workflowId: string;
  workflowName: string;
  status: string;
  currentStep: string;
  currentIndex: number;
  stepCount: number;
  lastMessage: string;
  error: string | null;
}

/** `workflow::RunWorkflowResult` */
export interface RunWorkflowResult {
  runId: number;
}
