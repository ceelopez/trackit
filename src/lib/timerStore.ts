import { writable, type Readable } from "svelte/store";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { ipc, isTauri } from "./ipc";
import type { RoutineState } from "./types";

export type { RoutineState };

const { subscribe, set } = writable<RoutineState | null>(null);
export const timerStore: Readable<RoutineState | null> = { subscribe };

let started = false;
let unlisteners: UnlistenFn[] = [];

export async function initTimerStore() {
  if (started) return;
  started = true;
  if (!isTauri) {
    set(null);
    return;
  }
  try {
    set(await ipc.getRoutineState());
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
