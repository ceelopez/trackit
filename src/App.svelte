<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { commands, startFocus, startMeditation, startRelax, type RoutineCommand, type RoutineKind } from "./lib/commands";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";

  let query = $state("");
  let selectedIndex = $state(0);
  let picker = $state<RoutineKind | null>(null);
  let error = $state("");
  let searchEl: HTMLInputElement | undefined = $state();
  let active = $derived($timerStore);
  let filtered = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    return !needle ? commands : commands.filter((command) =>
      `${command.label} ${command.description} ${command.keywords.join(" ")}`.toLowerCase().includes(needle),
    );
  });

  $effect(() => {
    void filtered.length;
    selectedIndex = Math.min(selectedIndex, Math.max(0, filtered.length - 1));
  });

  onMount(() => {
    initTimerStore();
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("focus", focusSearch);
    focusSearch();
  });
  onDestroy(() => {
    destroyTimerStore();
    window.removeEventListener("keydown", onKeydown);
    window.removeEventListener("focus", focusSearch);
  });

  function focusSearch() {
    if (!picker) {
      searchEl?.focus();
      searchEl?.select();
    }
  }
  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      if (picker) { picker = null; error = ""; focusSearch(); } else hide();
    } else if (!picker && event.key === "ArrowDown") {
      event.preventDefault(); selectedIndex = Math.min(filtered.length - 1, selectedIndex + 1);
    } else if (!picker && event.key === "ArrowUp") {
      event.preventDefault(); selectedIndex = Math.max(0, selectedIndex - 1);
    } else if (!picker && event.key === "Enter") {
      event.preventDefault();
      const command = filtered[selectedIndex];
      if (command) openPicker(command);
    }
  }
  function openPicker(command: RoutineCommand) { picker = command.id; error = ""; }
  async function begin(value: number) {
    if (!picker) return;
    try {
      if (picker === "focus") await startFocus(value);
      else if (picker === "relax") await startRelax(value);
      else await startMeditation(value);
      await hide();
    } catch (reason) {
      error = typeof reason === "string" ? reason : "Could not start routine.";
    }
  }
  async function cancelRoutine() { await invoke("cancel_routine"); await hide(); }
  async function hide() { try { await invoke("hide_overlay"); } catch { /* dev reload */ } }
  function formatClock(seconds: number) { return `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`; }
  function title(value: string) { return value.replace("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase()); }
</script>

<div class="overlay" role="dialog" aria-label="Trackit command bar">
  <div class="card">
    {#if picker}
      <section class="picker" aria-label={`${title(picker)} options`}>
        <button class="back" type="button" onclick={() => { picker = null; focusSearch(); }}>← All routines</button>
        {#if picker === "focus"}
          <h1>Focus routine</h1>
          <p>25-minute focus rounds with automatic breaks.</p>
          <div class="options">
            {#each [2, 3, 4] as rounds}
              <button type="button" onclick={() => begin(rounds)}>{rounds} rounds <small>{rounds * 25} min focus</small></button>
            {/each}
          </div>
        {:else}
          <h1>{title(picker)}</h1>
          <p>{picker === "relax" ? "Take a restorative, intentional break." : "Set aside a quiet moment for yourself."}</p>
          <div class="options">
            {#each picker === "relax" ? [5, 10, 15, 30] : [5, 10, 15, 20] as minutes}
              <button class:recommended={minutes === (picker === "relax" ? 15 : 10)} type="button" onclick={() => begin(minutes)}>{minutes} minutes</button>
            {/each}
          </div>
        {/if}
        {#if error}<p class="error">{error}</p>{/if}
      </section>
    {:else}
      <input class="search" type="text" placeholder="Search routines…" autocomplete="off" spellcheck="false" bind:this={searchEl} bind:value={query} />
      {#if active}
        <button class="active" type="button" onclick={cancelRoutine}>
          <span><span class="dot"></span>{title(active.routineType)} · {title(active.phaseType)}</span>
          <span>{formatClock(active.remainingSec)} · end routine</span>
        </button>
        <div class="divider" role="separator"></div>
      {/if}
      <ul class="list" role="listbox">
        {#each filtered as command, index (command.id)}
          <li class:selected={index === selectedIndex} role="option" aria-selected={index === selectedIndex}>
            <button type="button" onclick={() => openPicker(command)}><span>{command.label}<small>{command.description}</small></span><span class="chevron">›</span></button>
          </li>
        {:else}<li class="empty">No matching routines</li>{/each}
      </ul>
      <footer><kbd>↑</kbd><kbd>↓</kbd> navigate · <kbd>Enter</kbd> choose · <kbd>Esc</kbd> dismiss</footer>
    {/if}
  </div>
</div>

<style>
  .overlay { width:100vw; height:100vh; display:flex; justify-content:center; padding-top:16px; }
  .card { width:620px; max-width:96vw; background:rgba(20,22,28,.88); backdrop-filter:blur(18px); border:1px solid rgba(255,255,255,.09); border-radius:14px; box-shadow:0 24px 70px rgba(0,0,0,.55); overflow:hidden; color:#e7e9ee; }
  .search { width:100%; padding:16px 18px; background:transparent; border:0; border-bottom:1px solid rgba(255,255,255,.06); color:inherit; font:17px inherit; outline:0; }
  .search::placeholder, small, footer { color:rgba(231,233,238,.45); }
  .list { list-style:none; margin:0; padding:6px; }
  li button, .active { width:100%; display:flex; align-items:center; justify-content:space-between; gap:12px; padding:11px 12px; color:inherit; text-align:left; border:0; border-radius:8px; background:transparent; cursor:pointer; font:inherit; }
  li.selected button, li button:hover { background:rgba(255,255,255,.08); }
  li button span:first-child { display:grid; gap:3px; } small { display:block; font-size:12px; } .chevron { color:rgba(255,255,255,.45); font-size:22px; }
  .active { margin:6px; width:calc(100% - 12px); background:rgba(99,179,237,.12); border:1px solid rgba(99,179,237,.25); font-size:14px; } .active > span { display:inline-flex; align-items:center; gap:8px; }
  .dot { width:8px; height:8px; border-radius:50%; background:#63b3ed; box-shadow:0 0 8px rgba(99,179,237,.8); }.divider { height:1px; background:rgba(255,255,255,.06); }.empty { padding:18px; text-align:center; color:rgba(231,233,238,.45); }
  footer { padding:10px 16px; border-top:1px solid rgba(255,255,255,.06); font-size:12px; } kbd { padding:1px 6px; border-radius:4px; background:rgba(255,255,255,.08); font:11px inherit; }
  .picker { padding:18px; }.back { padding:0; border:0; background:none; color:#8dc8f4; cursor:pointer; font:inherit; }.picker h1 { margin:18px 0 5px; font-size:21px; }.picker p { margin:0 0 18px; color:rgba(231,233,238,.58); }.options { display:grid; grid-template-columns:repeat(2,1fr); gap:8px; }.options button { padding:14px; border:1px solid rgba(255,255,255,.1); border-radius:9px; background:rgba(255,255,255,.05); color:inherit; cursor:pointer; font:inherit; text-align:left; }.options button:hover, .options button.recommended { border-color:rgba(99,179,237,.6); background:rgba(99,179,237,.13); }.error { color:#ff9d9d !important; margin-top:14px !important; }
</style>
