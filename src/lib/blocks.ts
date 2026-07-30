/**
 * The palette of workflow action blocks, and the starter recipes built from them.
 *
 * Node `kind` values must match the arms of `execute_node` in
 * `src-tauri/src/workflow.rs`. Config shapes are the defaults a new block starts
 * with — the executor treats config as free-form JSON, so these are conveniences
 * rather than a schema.
 *
 * Note there are no `approved`/`approvedFullShell`/`approvedNetwork` keys here.
 * Authorization for dangerous blocks lives in the `workflow_grants` table, granted
 * per workflow by an explicit user action; a flag inside the document would let an
 * imported file approve itself.
 */

import type { WorkflowNode } from "./types";

export interface BlockTemplate {
  kind: string;
  label: string;
  icon: string;
  config: Record<string, unknown>;
}

export const BLOCKS: readonly BlockTemplate[] = [
  { kind: "open", label: "Open app, file, or URL", icon: "↗", config: { target: "" } },
  { kind: "process", label: "Run executable", icon: "›_", config: { executable: "", args: [], cwd: "", timeoutMs: 30000 } },
  { kind: "shell", label: "Run shell script", icon: "$", config: { script: "", cwd: "", timeoutMs: 30000 } },
  { kind: "clipboard.read", label: "Read clipboard", icon: "C", config: {} },
  { kind: "clipboard.write", label: "Write clipboard", icon: "C", config: { text: "${last}" } },
  { kind: "notification", label: "Show notification", icon: "N", config: { title: "Trackit", body: "${last}" } },
  { kind: "capture", label: "Save to capture inbox", icon: "+", config: { captureType: "text", content: "${last}" } },
  { kind: "delay", label: "Wait", icon: "…", config: { milliseconds: 1000 } },
  { kind: "http", label: "HTTP request / webhook", icon: "H", config: { url: "https://", method: "GET", headers: {} } },
  { kind: "javascript", label: "Transform with JavaScript", icon: "JS", config: { code: "return trackitInput.last;" } },
  { kind: "condition", label: "Condition", icon: "?", config: { left: "${last}", right: "", then: [], else: [] } },
  { kind: "parallel", label: "Parallel group", icon: "∥", config: { nodes: [] } },
  { kind: "workflow", label: "Run another workflow", icon: "W", config: { workflowId: "" } },
  { kind: "obs", label: "Control OBS", icon: "O", config: { url: "ws://127.0.0.1:4455", requestType: "StartRecord", requestData: {} } },
  { kind: "ai", label: "AI transformation", icon: "AI", config: { endpoint: "http://localhost:11434/api/generate", model: "", prompt: "${last}" } },
];

export function makeNode(kind: string, label: string, config: Record<string, unknown>): WorkflowNode {
  return { id: crypto.randomUUID(), kind, label, config, enabled: true, continueOnError: false };
}

export interface Recipe {
  name: string;
  description: string;
  icon: string;
  /** A function, so each use gets fresh node ids rather than sharing them. */
  nodes: () => WorkflowNode[];
}

export const STARTER_RECIPES: readonly Recipe[] = [
  {
    name: "YouTube edit mode",
    description: "Open a project folder, editing app, references, and begin a focused session.",
    icon: "Y",
    nodes: () => [
      makeNode("open", "Open project folder", { target: "Choose your project folder" }),
      makeNode("open", "Open editing app", { target: "Choose your editing app" }),
      makeNode("open", "Open references", { target: "https://studio.youtube.com" }),
      makeNode("notification", "Ready to create", { title: "YouTube edit mode", body: "Your creative setup is ready." }),
    ],
  },
  {
    name: "Developer workspace",
    description: "Open a repository and start its development command.",
    icon: "D",
    nodes: () => [
      makeNode("open", "Open repository", { target: "Choose your repository folder" }),
      makeNode("process", "Start development server", { executable: "pnpm", args: ["dev"], cwd: "Choose your repository folder", timeoutMs: 30000 }),
    ],
  },
  {
    name: "Capture clipboard",
    description: "Turn whatever is on the clipboard into a timestamped creative capture.",
    icon: "+",
    nodes: () => [
      makeNode("clipboard.read", "Read clipboard", {}),
      makeNode("capture", "Save idea", { captureType: "text", content: "${last}" }),
    ],
  },
  {
    name: "OBS recording",
    description: "Start recording in OBS and confirm that the session is live.",
    icon: "O",
    nodes: () => [
      makeNode("obs", "Start OBS recording", { url: "ws://127.0.0.1:4455", requestType: "StartRecord", requestData: {} }),
      makeNode("notification", "Recording started", { title: "Trackit", body: "OBS recording started." }),
    ],
  },
];
