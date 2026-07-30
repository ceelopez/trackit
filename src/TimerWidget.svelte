<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";
  import { destroyWorkflowStore, initWorkflowStore, workflowStore } from "./lib/workflowStore";

  let routine = $derived($timerStore);
  let workflow = $derived($workflowStore);
  let progress = $derived(workflow
    ? Math.min(1, (workflow.currentIndex + (workflow.status === "completed" ? 1 : 0)) / Math.max(1, workflow.stepCount))
    : routine && !routine.isTracking ? Math.min(1, Math.max(0, (routine.phaseTotalSec - routine.remainingSec) / routine.phaseTotalSec)) : 0);
  onMount(() => { initTimerStore(); initWorkflowStore(); });
  onDestroy(() => { destroyTimerStore(); destroyWorkflowStore(); });
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const away = (seconds: number) => seconds < 60 ? `${seconds}s` : seconds < 3600 ? `${Math.round(seconds / 60)}m` : `${Math.floor(seconds / 3600)}h ${Math.round((seconds % 3600) / 60)}m`;
  const title = (value: string) => value.replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  async function hide(event: MouseEvent) { event.stopPropagation(); await invoke("hide_timer_window"); }
  async function skip(event: MouseEvent) { event.stopPropagation(); await invoke("skip_break"); }
  async function end(event: MouseEvent) {
    event.stopPropagation();
    if (workflow?.status === "running") await invoke("cancel_workflow");
    else if (routine) await invoke(routine.isTracking ? "stop_learning" : "cancel_routine");
  }
  async function retry(event: MouseEvent) {
    event.stopPropagation();
    if (workflow) await invoke("retry_workflow", { runId: workflow.runId });
  }
</script>

<div class:failed={workflow?.status === "failed"} class="widget" data-tauri-drag-region role="status" aria-label="Trackit live workflow status">
  <div class="content" data-tauri-drag-region>
    <span class="icon" data-tauri-drag-region>{workflow ? "W" : routine?.routineType === "learning" ? "L" : routine?.routineType === "timer" ? "T" : "◎"}</span>
    <div class="text" data-tauri-drag-region>
      {#if workflow}
        <strong>{workflow.workflowName}</strong>
        <span>{workflow.currentStep} · {workflow.currentIndex + 1}/{workflow.stepCount}</span>
        <small class:error-text={workflow.status === "failed"}>{workflow.error ?? workflow.lastMessage}</small>
      {:else if routine}
        <strong>{clock(routine.isTracking ? routine.elapsedSec : routine.remainingSec)}</strong>
        <span>
          {routine.isTracking ? "Learning · tracking" : `${title(routine.phaseType)} · ${routine.phaseIndex + 1}/${routine.phaseCount}`}
          {#if routine.awaySec > 0}· {away(routine.awaySec)} away{/if}
        </span>
        {#if routine.dbError}<small class="error-text" title={routine.dbError}>Not saved: {routine.dbError}</small>{/if}
      {:else}
        <strong>Trackit</strong><span>No active work</span>
      {/if}
    </div>
  </div>
  <div class="actions">
    {#if routine?.canSkipPhase && !workflow}<button onclick={skip}>Skip</button>{/if}
    {#if workflow?.status === "failed"}<button onclick={retry}>Retry</button>{/if}
    {#if workflow?.status === "running" || routine}<button onclick={end}>{routine?.isTracking ? "Stop" : "Cancel"}</button>{/if}
    <button class="close" aria-label="Hide status" onclick={hide}>×</button>
  </div>
  <div class="bar" style={`width:${progress * 100}%`}></div>
</div>

<style>
  .widget { position:relative; width:360px; height:116px; display:flex; align-items:center; overflow:hidden; border:1px solid rgba(130,174,230,.19); border-radius:16px; background:linear-gradient(145deg,rgba(13,17,26,.96),rgba(22,29,44,.95)); box-shadow:0 18px 55px rgba(0,0,0,.46); color:#e8eef9; user-select:none; }
  .widget.failed { border-color:rgba(255,120,120,.28); }.content { display:flex; min-width:0; flex:1; align-items:center; gap:11px; padding:17px; }.icon { display:grid; width:35px; height:35px; flex:0 0 auto; place-items:center; border:1px solid rgba(130,174,230,.22); border-radius:10px; background:linear-gradient(145deg,#4f6e9d,#263650); color:#e8f2ff; font-weight:850; }
  .text { min-width:0; display:grid; gap:3px; }.text strong { overflow:hidden; font-size:15px; text-overflow:ellipsis; white-space:nowrap; }.text span { color:#9aa9bf; font-size:10px; }.text small { max-width:235px; overflow:hidden; color:#78879e; font-size:9px; text-overflow:ellipsis; white-space:nowrap; }.text small.error-text { color:#ff9e9e; }
  .actions { position:absolute; top:7px; right:8px; display:flex; gap:3px; }.actions button { border:0; border-radius:5px; background:transparent; color:#91a0b7; cursor:pointer; font:9px inherit; padding:3px 5px; }.actions button:hover { background:rgba(255,255,255,.09); color:#fff; }.actions .close { font-size:17px; line-height:1; }
  .bar { position:absolute; bottom:0; left:0; height:3px; background:linear-gradient(90deg,#71b7e8,#8579e2); transition:width .35s ease; }
</style>
