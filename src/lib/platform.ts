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

export interface WorkflowNode {
  id: string;
  kind: string;
  label: string;
  config: Record<string, unknown>;
  enabled: boolean;
  continueOnError: boolean;
}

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

/**
 * Result of importing a workflow file.
 *
 * The workflow is saved with **no** granted capabilities regardless of what the
 * file contains — `requested` and `dangerous` exist so the user can be shown
 * what it wants to do before granting anything.
 */
export interface ImportedWorkflow {
  workflow: Workflow;
  /** Capability names the definition would need: "process", "shell", "network". */
  requested: string[];
  /** Human-readable summary of each dangerous block, e.g. `shell: echo hi`. */
  dangerous: string[];
}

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

export interface CaptureCategory {
  id: string;
  name: string;
  color: string;
  captureCount: number;
}

export interface Theme {
  id: string;
  name: string;
  tokens: string;
  builtIn: boolean;
}

export interface ExtensionRecord {
  id: string;
  name: string;
  version: string;
  manifest: string;
  enabled: boolean;
  developerMode: boolean;
}

export interface CreativeReview {
  completedWorkflows: number;
  failedWorkflows: number;
  capturesToday: number;
  projectsTouched: number;
  recentRuns: Array<{
    id: number;
    workflowId: string;
    workflowName: string;
    triggerKind: string;
    status: string;
    currentStep?: string;
    startedAt: string;
    endedAt?: string;
    error?: string;
  }>;
  recentCaptures: Capture[];
}

export function parseJson<T>(value: string, fallback: T): T {
  try { return JSON.parse(value) as T; } catch { return fallback; }
}

export function fuzzyScore(command: LauncherCommand, query: string): number {
  const needle = query.trim().toLowerCase();
  if (!needle) return 1;
  const keywords = parseJson<string[]>(command.keywords, []).join(" ");
  const haystack = `${command.title} ${command.description} ${keywords} ${command.category}`.toLowerCase();
  const direct = haystack.indexOf(needle);
  if (direct >= 0) return 1_000 - direct * 2 - haystack.length / 100;
  let cursor = 0;
  let gaps = 0;
  for (const char of needle) {
    const found = haystack.indexOf(char, cursor);
    if (found < 0) return -1;
    gaps += found - cursor;
    cursor = found + 1;
  }
  return 500 - gaps - haystack.length / 100;
}
