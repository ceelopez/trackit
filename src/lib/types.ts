/** Canonical TypeScript shapes crossing the Tauri IPC boundary. */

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
  awaySec: number;
  nowMs: number;
  dbError: string | null;
}

export interface DbErrorEvent {
  what: string;
  message: string;
}

export interface AppSettings {
  dailyGoalMin: number;
  favoriteThreshold: number;
  aiEnabled: boolean;
  aiOllamaUrl: string;
  aiOllamaModel: string;
  sttEnabled: boolean;
  sttUrl: string;
  ttsEnabled: boolean;
}

export interface RecentActivity {
  kind: string;
  startedAt: string;
  status: string;
  durationSec: number;
}

export interface Dashboard {
  todaySec: number;
  monthSec: number;
  todayCount: number;
  monthCount: number;
  dailyGoalMin: number;
  currentStreak: number;
  recent: RecentActivity[];
}

export interface BehaviorUsage {
  behavior: string;
  uses: number;
}

export interface ActiveContext {
  app: string;
  title: string;
  workingDirectory: string;
}

export interface LauncherCommand {
  id: string;
  sourceKind: "builtin";
  sourceId?: string;
  title: string;
  description: string;
  keywords: string;
  category: string;
  icon: string;
  actionKind: "routine" | "panel" | "ai";
  actionRef: string;
  inputSchema: string;
  contextRule?: string;
  shortcut?: string;
}

/** A routine plan produced by the AI interpreter. */
export interface AiPlan {
  action: string;
  arg: number | null;
  explanation: string;
}

export interface CommandInput {
  name: string;
  title?: string;
  type?: string;
  required?: boolean;
  default?: unknown;
}

export interface ContextRule {
  apps?: string[];
}

export interface Project {
  id: string;
  name: string;
  description: string;
  color: string;
  rootPath?: string;
  createdAt: string;
  updatedAt: string;
}

export interface SaveProject {
  id: string | null;
  name: string;
  description: string;
  color: string;
  rootPath: string | null;
}

export interface Todo {
  id: number;
  todoType: string;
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
  completedAt?: string;
}

export interface NewTodo {
  todoType: string;
  content: string;
  sourceApp: string | null;
  projectId: string | null;
  categoryId: string | null;
  tags: string[];
}

export interface TodoCategory {
  id: string;
  name: string;
  color: string;
  todoCount: number;
}

export interface Theme {
  id: string;
  name: string;
  tokens: string;
  builtIn: boolean;
}

export interface DashboardSummary {
  todosCreatedToday: number;
  todosCompletedToday: number;
  projectsTouched: number;
  recentTodos: Todo[];
}
