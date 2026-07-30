<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";

  let active = $derived($timerStore);
  let progress = $derived(active ? Math.min(1, Math.max(0, (active.phaseTotalSec - active.remainingSec) / active.phaseTotalSec)) : 0);
  onMount(() => initTimerStore());
  onDestroy(() => destroyTimerStore());
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const title = (value: string) => value.replace("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  async function hide(event: MouseEvent) { event.stopPropagation(); await invoke("hide_timer_window"); }
  async function skip(event: MouseEvent) { event.stopPropagation(); await invoke("skip_break"); }
  async function end(event: MouseEvent) { event.stopPropagation(); await invoke("cancel_routine"); }
</script>

<div class="widget" data-tauri-drag-region role="status" aria-label="Trackit routine timer">
  <div class="content" data-tauri-drag-region>
    <span class="icon" data-tauri-drag-region aria-hidden="true">{active?.routineType === "meditation" ? "◌" : active?.routineType === "relax" ? "☀" : "◉"}</span>
    <div class="text" data-tauri-drag-region>
      <div class="clock">{active ? clock(active.remainingSec) : "--:--"}</div>
      <div class="label">{active ? `${title(active.phaseType)} · ${active.phaseIndex + 1}/${active.phaseCount}` : "No active routine"}</div>
    </div>
  </div>
  <div class="actions">
    {#if active?.canSkipPhase}<button type="button" onclick={skip}>Skip</button>{/if}
    <button type="button" onclick={end}>End</button>
    <button class="close" type="button" aria-label="Hide timer" onclick={hide}>×</button>
  </div>
  <div class="bar" style={`width: ${progress * 100}%`}></div>
</div>

<style>
  .widget { position:relative; width:244px; height:88px; display:flex; align-items:center; overflow:hidden; border:1px solid rgba(255,255,255,.1); border-radius:14px; background:rgba(20,22,28,.88); box-shadow:0 12px 40px rgba(0,0,0,.5); color:#e7e9ee; user-select:none; }
  .content { display:flex; flex:1; align-items:center; gap:10px; padding-left:14px; }.icon { font-size:25px; }.clock { font-size:26px; font-weight:650; font-variant-numeric:tabular-nums; }.label { margin-top:1px; color:rgba(231,233,238,.55); font-size:11px; }
  .actions { position:absolute; top:6px; right:7px; display:flex; align-items:center; gap:3px; }.actions button { border:0; border-radius:5px; background:transparent; color:rgba(231,233,238,.62); cursor:pointer; font:11px inherit; padding:3px 4px; }.actions button:hover { background:rgba(255,255,255,.12); color:#fff; }.actions .close { font-size:18px; line-height:1; padding:1px 4px; }
  .bar { position:absolute; bottom:0; left:0; height:3px; background:linear-gradient(90deg,#63b3ed,#4299e1); transition:width .4s ease; }
</style>
