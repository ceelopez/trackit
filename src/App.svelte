<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { commands, type Command } from "./lib/commands";
  import { initTimerStore, destroyTimerStore, timerStore } from "./lib/timerStore";

  let query = $state("");
  let selectedIndex = $state(0);

  // Substring filter (v1). Fuzzy matching is a v2 nicety.
  let filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter((c) => {
      const hay = (c.label + " " + c.keywords.join(" ")).toLowerCase();
      return hay.includes(q);
    });
  });

  // Reset selection whenever the filter changes so it never points past the end.
  $effect(() => {
    void filtered.length;
    if (selectedIndex > Math.max(0, filtered.length - 1)) {
      selectedIndex = 0;
    }
  });

  let searchEl: HTMLInputElement | undefined = $state();

  onMount(() => {
    initTimerStore();
    window.addEventListener("keydown", onGlobalKeydown);
    // Focus the input when the overlay becomes focused (it's shown/hidden by
    // the backend, so re-grab focus each time the window receives it).
    window.addEventListener("focus", focusSearch);
    focusSearch();
  });
  onDestroy(() => {
    destroyTimerStore();
    window.removeEventListener("keydown", onGlobalKeydown);
    window.removeEventListener("focus", focusSearch);
  });

  function focusSearch() {
    searchEl?.focus();
    searchEl?.select();
  }
  onDestroy(() => {
    destroyTimerStore();
    window.removeEventListener("keydown", onGlobalKeydown);
  });

  function onGlobalKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      hide();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      selectedIndex = Math.min(filtered.length - 1, selectedIndex + 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      selectedIndex = Math.max(0, selectedIndex - 1);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const cmd = filtered[selectedIndex];
      if (cmd) runCommand(cmd);
    }
  }

  async function runCommand(cmd: Command) {
    try {
      await cmd.run();
    } catch (err) {
      console.error("Command failed:", err);
    }
    await hide();
  }

  async function hide() {
    try {
      await invoke("hide_overlay");
    } catch {
      // Backend may not be ready during dev hot-reload; ignore.
    }
  }

  async function cancelActiveTimer() {
    try {
      await invoke("cancel_timer");
    } catch (err) {
      console.error("Cancel failed:", err);
    }
    await hide();
  }

  /** mm:ss for a second count. */
  function formatClock(totalSec: number): string {
    const m = Math.floor(totalSec / 60);
    const s = totalSec % 60;
    return `${m}:${s.toString().padStart(2, "0")}`;
  }

  // Surface the active timer from the store reactively.
  let active = $derived($timerStore);
</script>

<div class="overlay" role="dialog" aria-label="Trackit command bar">
  <div class="card">
    <input
      class="search"
      type="text"
      placeholder="Search commands…"
      autocomplete="off"
      spellcheck="false"
      bind:this={searchEl}
      bind:value={query}
    />

    {#if active}
      <button class="row active" type="button" onclick={cancelActiveTimer}>
        <span class="row-label">
          <span class="dot" aria-hidden="true"></span>
          Pomodoro running
        </span>
        <span class="row-meta">{formatClock(active.remainingSec)} · cancel</span>
      </button>
      <div class="divider" role="separator"></div>
    {/if}

    <ul class="list" role="listbox">
      {#each filtered as cmd, i (cmd.id)}
        <li
          class="row"
          class:selected={i === selectedIndex}
          role="option"
          aria-selected={i === selectedIndex}
        >
          <button type="button" onclick={() => runCommand(cmd)}>
            <span class="row-label">{cmd.label}</span>
          </button>
        </li>
      {:else}
        <li class="empty">No matching commands</li>
      {/each}
    </ul>

    <footer class="hint">
      <kbd>↑</kbd><kbd>↓</kbd> navigate · <kbd>Enter</kbd> run · <kbd>Esc</kbd> dismiss
    </footer>
  </div>
</div>

<style>
  .overlay {
    width: 100vw;
    height: 100vh;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 16px;
  }

  .card {
    width: 620px;
    max-width: 96vw;
    background: rgba(20, 22, 28, 0.82);
    backdrop-filter: blur(18px);
    -webkit-backdrop-filter: blur(18px);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 14px;
    box-shadow: 0 24px 70px rgba(0, 0, 0, 0.55);
    overflow: hidden;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif;
    color: #e7e9ee;
  }

  .search {
    width: 100%;
    box-sizing: border-box;
    padding: 16px 18px;
    font-size: 17px;
    background: transparent;
    border: none;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
    color: inherit;
    outline: none;
  }
  .search::placeholder {
    color: rgba(231, 233, 238, 0.4);
  }

  .divider {
    height: 1px;
    background: rgba(255, 255, 255, 0.06);
  }

  .list {
    list-style: none;
    margin: 0;
    padding: 6px;
    max-height: 320px;
    overflow-y: auto;
  }

  .row {
    width: 100%;
    background: transparent;
    border: none;
    border-radius: 8px;
    padding: 0;
    color: inherit;
    text-align: left;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    font: inherit;
  }
  .row > button {
    width: 100%;
    background: transparent;
    border: none;
    color: inherit;
    text-align: left;
    padding: 11px 12px;
    font: inherit;
    cursor: pointer;
    border-radius: 8px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .row.selected > button,
  .row > button:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .row.active {
    margin: 6px;
    padding: 11px 12px;
    background: rgba(99, 179, 237, 0.12);
    border: 1px solid rgba(99, 179, 237, 0.25);
  }

  .row-label {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    font-size: 15px;
  }
  .row-meta {
    font-size: 13px;
    color: rgba(231, 233, 238, 0.55);
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #63b3ed;
    box-shadow: 0 0 8px rgba(99, 179, 237, 0.8);
  }

  .empty {
    padding: 18px;
    text-align: center;
    color: rgba(231, 233, 238, 0.45);
    font-size: 14px;
  }

  .hint {
    padding: 10px 16px;
    font-size: 12px;
    color: rgba(231, 233, 238, 0.4);
    border-top: 1px solid rgba(255, 255, 255, 0.06);
  }
  kbd {
    background: rgba(255, 255, 255, 0.08);
    border-radius: 4px;
    padding: 1px 6px;
    margin: 0 1px;
    font-family: inherit;
    font-size: 11px;
  }
</style>
