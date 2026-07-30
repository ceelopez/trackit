import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { writable, type Readable } from "svelte/store";
import { ipc, isTauri } from "./ipc";
import type { WorkflowState } from "./types";

export type { WorkflowState };

const { subscribe, set } = writable<WorkflowState | null>(null);
export const workflowStore: Readable<WorkflowState | null> = { subscribe };
let started = false;
let unlisten: UnlistenFn | undefined;
/** Handle for the pending clear, so teardown can cancel it. */
let clearTimer: number | undefined;

export async function initWorkflowStore() {
  if (started) return;
  started = true;
  if (!isTauri) {
    set(null);
    return;
  }
  try {
    set(await ipc.getWorkflowState());
  } catch {
    set(null);
  }
  unlisten = await listen<WorkflowState>("trackit://workflow", (event) => {
    set(event.payload);
    if (event.payload.status === "running") return;
    // Leave a finished run on screen briefly — longer when it failed, so there
    // is time to read the error and hit Retry.
    if (clearTimer !== undefined) window.clearTimeout(clearTimer);
    clearTimer = window.setTimeout(
      () => {
        clearTimer = undefined;
        set(null);
      },
      event.payload.status === "failed" ? 8_000 : 2_500,
    );
  });
}

export function destroyWorkflowStore() {
  unlisten?.();
  unlisten = undefined;
  // Without this the pending clear survives teardown and calls `set(null)` on a
  // store the next mount has already repopulated.
  if (clearTimer !== undefined) window.clearTimeout(clearTimer);
  clearTimer = undefined;
  started = false;
  set(null);
}
