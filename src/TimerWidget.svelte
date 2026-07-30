<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { ipc } from "./lib/ipc";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";

  let routine = $derived($timerStore);
  let displayNowMs = $state(Date.now());
  let progress = $derived(routine && !routine.isTracking
    ? Math.min(1, Math.max(0, (routine.phaseTotalSec - routine.remainingSec) / routine.phaseTotalSec))
    : 0);
  $effect(() => {
    if (routine?.routineType !== "stopwatch") return;
    let frame = 0;
    const updateClock = () => {
      displayNowMs = Date.now();
      frame = window.requestAnimationFrame(updateClock);
    };
    frame = window.requestAnimationFrame(updateClock);
    return () => window.cancelAnimationFrame(frame);
  });
  onMount(() => { void initTimerStore(); });
  onDestroy(destroyTimerStore);
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const stopwatchClock = (seconds: number, sampledAtMs: number) => {
    const totalMs = Math.max(0, seconds * 1000 + displayNowMs - sampledAtMs);
    const hours = Math.floor(totalMs / 3_600_000).toString().padStart(2, "0");
    const minutes = Math.floor((totalMs % 3_600_000) / 60_000).toString().padStart(2, "0");
    const wholeSeconds = Math.floor((totalMs % 60_000) / 1000).toString().padStart(2, "0");
    const milliseconds = Math.floor(totalMs % 1000).toString().padStart(3, "0");
    return `${hours}:${minutes}:${wholeSeconds}:${milliseconds}`;
  };
  const away = (seconds: number) => seconds < 60 ? `${seconds}s` : seconds < 3600 ? `${Math.round(seconds / 60)}m` : `${Math.floor(seconds / 3600)}h ${Math.round((seconds % 3600) / 60)}m`;
  const title = (value: string) => value.replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  async function hide(event: MouseEvent) { event.stopPropagation(); await ipc.hideTimerWindow(); }
  async function skip(event: MouseEvent) { event.stopPropagation(); await ipc.skipBreak(); }
  async function end(event: MouseEvent) {
    event.stopPropagation();
    if (routine?.isTracking) await ipc.stopTracker();
    else if (routine) await ipc.cancelRoutine();
  }
</script>

<div class="widget" data-tauri-drag-region role="status" aria-label="Trackit activity status">
  <div class="content" data-tauri-drag-region>
    <span class="icon" data-tauri-drag-region>{routine?.routineType === "learning" ? "L" : routine?.routineType === "stopwatch" ? "S" : routine?.routineType === "timer" ? "T" : "◎"}</span>
    <div class="text" data-tauri-drag-region>
      {#if routine}
        <strong>{routine.routineType === "stopwatch" ? stopwatchClock(routine.elapsedSec, routine.nowMs) : clock(routine.isTracking ? routine.elapsedSec : routine.remainingSec)}</strong>
        <span>
          {routine.isTracking ? `${title(routine.routineType)} · tracking` : `${title(routine.phaseType)} · ${routine.phaseIndex + 1}/${routine.phaseCount}`}
          {#if routine.awaySec > 0}· {away(routine.awaySec)} away{/if}
        </span>
        {#if routine.dbError}<small class="error-text" title={routine.dbError}>Not saved: {routine.dbError}</small>{/if}
      {:else}
        <strong>Trackit</strong><span>No active work</span>
      {/if}
    </div>
  </div>
  <div class="actions">
    {#if routine?.canSkipPhase}<button onclick={skip}>Skip</button>{/if}
    {#if routine}<button onclick={end}>{routine.isTracking ? "Stop" : "Cancel"}</button>{/if}
    <button class="close" aria-label="Hide status" onclick={hide}>×</button>
  </div>
  <div class="bar" style={`width:${progress * 100}%`}></div>
</div>

<style>
  .widget { position:relative; width:360px; height:116px; display:flex; align-items:center; overflow:hidden; border:1px solid rgba(130,174,230,.19); border-radius:16px; background:linear-gradient(145deg,rgba(13,17,26,.96),rgba(22,29,44,.95)); box-shadow:0 18px 55px rgba(0,0,0,.46); color:#e8eef9; user-select:none; }
  .content { display:flex; min-width:0; flex:1; align-items:center; gap:11px; padding:17px; }.icon { display:grid; width:35px; height:35px; flex:0 0 auto; place-items:center; border:1px solid rgba(130,174,230,.22); border-radius:10px; background:linear-gradient(145deg,#4f6e9d,#263650); color:#e8f2ff; font-weight:850; }
  .text { min-width:0; display:grid; gap:3px; }.text strong { overflow:hidden; font-size:15px; text-overflow:ellipsis; white-space:nowrap; }.text span { color:#9aa9bf; font-size:10px; }.text small { max-width:235px; overflow:hidden; color:#78879e; font-size:9px; text-overflow:ellipsis; white-space:nowrap; }.text small.error-text { color:#ff9e9e; }
  .actions { position:absolute; top:7px; right:8px; display:flex; gap:3px; }.actions button { border:0; border-radius:5px; background:transparent; color:#91a0b7; cursor:pointer; font:9px inherit; padding:3px 5px; }.actions button:hover { background:rgba(255,255,255,.09); color:#fff; }.actions .close { font-size:17px; line-height:1; }
  .bar { position:absolute; bottom:0; left:0; height:3px; background:linear-gradient(90deg,#71b7e8,#8579e2); transition:width .35s ease; }
</style>
