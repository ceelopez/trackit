/**
 * Which workflow blocks need permission, and how to describe that to the user.
 *
 * Mirrors `workflow::required_capability` in `src-tauri/src/workflow.rs`. The
 * backend is authoritative and re-checks every node before running it — this only
 * decides which checkboxes the grant UI offers, so drifting out of sync here
 * shows the wrong prompt rather than letting anything through.
 */

import type { WorkflowCapability } from "./types";

export const CAPABILITY_BY_KIND: Record<string, WorkflowCapability> = {
  process: "process",
  shell: "shell",
  http: "network",
  // `ai` is a wrapper over the HTTP block, so it needs the same grant.
  ai: "network",
};

export const CAPABILITY_COPY: Record<WorkflowCapability, string> = {
  process: "Launch programs on your computer",
  shell: "Run shell scripts with your full account access",
  network: "Send and receive data over the network",
};
