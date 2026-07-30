import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { writable, type Readable } from "svelte/store";

export interface WorkflowState {
  runId: number;
  workflowId: string;
  workflowName: string;
  status: "running" | "completed" | "failed" | "cancelled";
  currentStep: string;
  currentIndex: number;
  stepCount: number;
  lastMessage: string;
  error?: string;
}

const { subscribe, set } = writable<WorkflowState | null>(null);
export const workflowStore: Readable<WorkflowState | null> = { subscribe };
let started = false;
let unlisten: UnlistenFn | undefined;

export async function initWorkflowStore() {
  if (started) return;
  started = true;
  if (!("__TAURI_INTERNALS__" in window)) {
    set(null);
    return;
  }
  try {
    set(await invoke<WorkflowState | null>("get_workflow_state"));
  } catch {
    set(null);
  }
  unlisten = await listen<WorkflowState>("trackit://workflow", (event) => {
    set(event.payload);
    if (event.payload.status !== "running") {
      window.setTimeout(() => set(null), event.payload.status === "failed" ? 8_000 : 2_500);
    }
  });
}

export function destroyWorkflowStore() {
  unlisten?.();
  unlisten = undefined;
  started = false;
  set(null);
}
