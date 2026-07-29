import { writable, type Readable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

/** Snapshot of the active timer pushed from the Rust backend, or null when idle. */
export interface TimerState {
  sessionId: number;
  remainingSec: number;
  totalSec: number;
}

const { subscribe, set } = writable<TimerState | null>(null);

/**
 * Reactive view over the backend Pomodoro engine. The engine owns the truth
 * (runs on a Rust thread so closing the overlay never stops it); this store
 * only mirrors the `tick`/`completed` events so the overlay can show a live
 * countdown when reopened mid-session.
 */
export const timerStore: Readable<TimerState | null> = { subscribe };

let started = false;
let unlisteners: UnlistenFn[] = [];

/** Wire up event listeners. Safe to call multiple times; idempotent. */
export async function initTimerStore() {
  if (started) return;
  started = true;

  // Seed the store with whatever the backend already has running, so a freshly
  // opened overlay shows an active timer immediately instead of waiting a second.
  try {
    const current = await invoke<TimerState | null>("get_timer_state");
    set(current);
  } catch {
    // Command unavailable (e.g. backend still booting) — leave as null.
  }

  unlisteners.push(
    await listen<TimerState>("trackit://tick", (e) => set(e.payload)),
    await listen("trackit://completed", () => set(null)),
    await listen("trackit://cancelled", () => set(null)),
  );
}

/** Tear down listeners (e.g. on hot-reload during dev). */
export function destroyTimerStore() {
  for (const un of unlisteners) un();
  unlisteners = [];
  started = false;
  set(null);
}
