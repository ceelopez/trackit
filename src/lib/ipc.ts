/** Typed boundary for every Tauri command used by the frontend. */

import { invoke } from "@tauri-apps/api/core";
import type {
  ActiveContext,
  AiPlan,
  AppSettings,
  BehaviorUsage,
  Dashboard,
  DashboardSummary,
  LauncherCommand,
  NewTodo,
  Project,
  RoutineState,
  SaveProject,
  Theme,
  Todo,
  TodoCategory,
} from "./types";

export const isTauri = "__TAURI_INTERNALS__" in window;

export const ipc = {
  startFocus: (rounds: number) => invoke<number>("start_focus", { rounds }),
  startRelax: (durationMin: number) => invoke<number>("start_relax", { durationMin }),
  startMeditation: (durationMin: number) => invoke<number>("start_meditation", { durationMin }),
  startTimer: (durationMin: number) => invoke<number>("start_timer", { durationMin }),
  startLearning: () => invoke<number>("start_learning"),
  startStopwatch: () => invoke<number>("start_stopwatch"),
  startGaming: () => invoke<number>("start_gaming"),
  cancelRoutine: () => invoke<boolean>("cancel_routine"),
  stopTracker: () => invoke<void>("stop_tracker"),
  skipBreak: () => invoke<void>("skip_break"),
  getRoutineState: () => invoke<RoutineState | null>("get_routine_state"),
  getBehaviorUsage: () => invoke<BehaviorUsage[]>("get_behavior_usage"),
  getDashboard: () => invoke<Dashboard>("get_dashboard"),
  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (s: AppSettings) =>
    invoke<void>("save_settings", {
      dailyGoalMin: s.dailyGoalMin,
      favoriteThreshold: s.favoriteThreshold,
      aiEnabled: s.aiEnabled,
      aiOllamaUrl: s.aiOllamaUrl,
      aiOllamaModel: s.aiOllamaModel,
      sttEnabled: s.sttEnabled,
      sttUrl: s.sttUrl,
      ttsEnabled: s.ttsEnabled,
    }),
  hideOverlay: () => invoke<void>("hide_overlay"),
  hideTimerWindow: () => invoke<void>("hide_timer_window"),

  getActiveContext: () => invoke<ActiveContext>("get_active_context"),
  listLauncherCommands: () => invoke<LauncherCommand[]>("list_launcher_commands"),

  listProjects: () => invoke<Project[]>("list_projects"),
  saveProject: (project: SaveProject) => invoke<Project>("save_project", { project }),
  deleteProject: (id: string) => invoke<void>("delete_project", { id }),
  openPath: (path: string) => invoke<void>("open_path", { path }),

  createTodo: (todo: NewTodo) => invoke<Todo>("create_todo", { todo }),
  listTodos: (limit?: number, includeCompleted?: boolean) =>
    invoke<Todo[]>("list_todos", { limit, includeCompleted }),
  setTodoCompleted: (id: number, completed: boolean) =>
    invoke<Todo>("set_todo_completed", { id, completed }),
  deleteTodo: (id: number) => invoke<void>("delete_todo", { id }),
  listTodoCategories: () => invoke<TodoCategory[]>("list_todo_categories"),
  createTodoCategory: (name: string, color?: string) =>
    invoke<TodoCategory>("create_todo_category", { name, color }),
  deleteTodoCategory: (id: string) => invoke<void>("delete_todo_category", { id }),

  listThemes: () => invoke<Theme[]>("list_themes"),
  saveTheme: (id: string | null, name: string, tokens: unknown) =>
    invoke<Theme>("save_theme", { id, name, tokens }),
  setActiveTheme: (id: string) => invoke<void>("set_active_theme", { id }),
  getActiveTheme: () => invoke<Theme>("get_active_theme"),

  getDashboardSummary: () => invoke<DashboardSummary>("get_dashboard_summary"),
  setLauncherShortcut: (shortcut: string) => invoke<void>("set_launcher_shortcut", { shortcut }),
  getLauncherShortcut: () => invoke<string>("get_launcher_shortcut"),

  // --- AI / STT / TTS -----------------------------------------------------
  interpretCommand: (text: string) => invoke<AiPlan>("interpret_command", { text }),
  transcribeAudio: (audioPath: string) => invoke<string>("transcribe_audio", { audioPath }),
  speak: (text: string) => invoke<void>("speak", { text }),
} as const;
