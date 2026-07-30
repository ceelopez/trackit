import { writable, type Readable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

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

const { subscribe, set } = writable<RoutineState | null>(null);
export const timerStore: Readable<RoutineState | null> = { subscribe };

let started = false;
let unlisteners: UnlistenFn[] = [];

export async function initTimerStore() {
  if (started) return;
  started = true;
  if (!("__TAURI_INTERNALS__" in window)) {
    set(null);
    return;
  }
  try {
    set(await invoke<RoutineState | null>("get_routine_state"));
  } catch {
    set(null);
  }
  unlisteners.push(
    await listen<RoutineState>("trackit://tick", (event) => set(event.payload)),
    await listen("trackit://completed", () => set(null)),
    await listen("trackit://cancelled", () => set(null)),
  );
}

export function destroyTimerStore() {
  for (const unlisten of unlisteners) unlisten();
  unlisteners = [];
  started = false;
  set(null);
}
