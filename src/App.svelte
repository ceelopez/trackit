<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { ipc, isTauri } from "./lib/ipc";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";
  import { applyTheme, fuzzyScore, parseJson } from "./lib/platform";
  import CommandIcon from "./lib/CommandIcon.svelte";
  import TodoPanel from "./panels/TodoPanel.svelte";
  import type {
    ActiveContext, AiPlan, AppSettings, CommandInput, Dashboard, DashboardSummary,
    LauncherCommand, Project, Theme, Todo,
  } from "./lib/types";
  import { startRecording, stopRecording } from "tauri-plugin-mic-recorder-api";

  /** Which full-screen panel the overlay is showing, if any. Pure UI, not an IPC payload. */
  type Panel = "dashboard" | "settings" | "todos" | "projects";
  interface RoutineOption { value: number; primary: string; secondary: string; }

  const PANELS: readonly Panel[] = ["dashboard", "settings", "todos", "projects"];
  const isPanel = (value: string): value is Panel => (PANELS as readonly string[]).includes(value);

  let query = $state("");
  let commands = $state<LauncherCommand[]>([]);
  let selectedIndex = $state(0);
  let panel = $state<Panel | null>(null);
  let picker = $state<string | null>(null);
  let pendingCommand = $state<LauncherCommand | null>(null);
  let commandArgs = $state<Record<string, unknown>>({});
  let error = $state("");
  let notice = $state("");
  let searchEl = $state<HTMLInputElement>();
  let pickerEl = $state<HTMLDivElement>();
  let settings = $state<AppSettings>({
    dailyGoalMin: 60, favoriteThreshold: 3,
    aiEnabled: false, aiOllamaUrl: "http://localhost:11434", aiOllamaModel: "qwen2.5:7b",
    sttEnabled: false, sttUrl: "http://localhost:8000/v1",
    ttsEnabled: false,
  });
  let dashboard = $state<Dashboard | null>(null);
  let dashboardSummary = $state<DashboardSummary | null>(null);
  let projects = $state<Project[]>([]);
  let todos = $state<Todo[]>([]);
  let themes = $state<Theme[]>([]);
  let activeTheme = $state<Theme | null>(null);
  let projectName = $state("");
  let projectPath = $state("");
  let launcherShortcut = $state("");
  let activeContext = $state<ActiveContext>({ app: "", title: "", workingDirectory: "" });
  // Voice/AI affordance state. `voiceState` drives the search-bar indicator.
  let voiceState = $state<"idle" | "listening" | "transcribing" | "thinking">("idle");
  let routine = $derived($timerStore);
  let filtered = $derived.by(() => commands
    .filter((command) => commandAvailable(command, activeContext))
    .map((command) => ({ command, score: fuzzyScore(command, query) }))
    .filter(({ score }) => score >= 0)
    .sort((left, right) => {
      const pinned = Number(right.command.id === "system.dashboard") - Number(left.command.id === "system.dashboard");
      if (pinned) return pinned;
      return query.trim()
        ? right.score - left.score || left.command.title.localeCompare(right.command.title)
        : left.command.category.localeCompare(right.command.category) || left.command.title.localeCompare(right.command.title);
    })
    .map(({ command }) => command));
  let pickerOptions = $derived.by<RoutineOption[]>(() => {
    if (picker === "focus") return [2, 3, 4].map((value) => ({ value, primary: `${value} rounds`, secondary: `${value * 25} min focus` }));
    if (picker === "timer") return [15, 30, 60].map((value) => ({ value, primary: `${value} minutes`, secondary: "Start countdown" }));
    const values = picker === "relax" ? [5, 10, 15, 30] : [5, 10, 15, 20];
    return values.map((value) => ({ value, primary: `${value} minutes`, secondary: "Start routine" }));
  });
  /** How many rows the arrow keys can move through in whichever list is showing. */
  let activeListLength = $derived(picker ? pickerOptions.length : filtered.length);
  // Both lists shrink as you type or switch views, so the highlight has to be
  // pulled back into range or Enter fires on a row that is no longer there.
  $effect(() => {
    if (selectedIndex > activeListLength - 1) selectedIndex = Math.max(0, activeListLength - 1);
  });
  // Keep keyboard navigation spatially coherent. aria-activedescendant moves
  // the accessible highlight, but browsers do not automatically scroll that
  // descendant into view because focus remains on the search field.
  $effect(() => {
    const selectedId = picker
      ? pickerOptions[selectedIndex] && `duration-${pickerOptions[selectedIndex].value}`
      : filtered[selectedIndex] && `command-${filtered[selectedIndex].id}`;
    if (!selectedId) return;
    const frame = window.requestAnimationFrame(() => {
      document.getElementById(selectedId)?.scrollIntoView({ block: "nearest" });
    });
    return () => window.cancelAnimationFrame(frame);
  });

  onMount(async () => {
    initTimerStore();
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("focus", refreshLauncher);
    await refreshLauncher();
    await applyActiveTheme();
  });
  onDestroy(() => {
    destroyTimerStore();
    window.removeEventListener("keydown", onKeydown);
    window.removeEventListener("focus", refreshLauncher);
  });

  function commandAvailable(command: LauncherCommand, context: ActiveContext) {
    const rules = parseJson<Array<{ apps?: string[] }>>(command.contextRule ?? "[]", []);
    if (!rules.length || !context.app) return true;
    const app = `${context.app} ${context.title}`.toLowerCase();
    return rules.some((rule) => !rule.apps?.length || rule.apps.some((name) => app.includes(name.toLowerCase())));
  }
  async function refreshLauncher() {
    try {
      [commands, activeContext, todos] = await Promise.all([
        ipc.listLauncherCommands(),
        ipc.getActiveContext(),
        ipc.listTodos(500, true),
      ]);
      selectedIndex = 0;
      focusSearch();
    } catch (reason) {
      if (!("__TAURI_INTERNALS__" in window)) {
        commands = [
          { id:"system.todos",sourceKind:"builtin",title:"Todo list",description:"Capture and complete tasks",keywords:'["todo","task"]',category:"Create",icon:"✓",actionKind:"panel",actionRef:"todos",inputSchema:"" },
          { id:"preview.project",sourceKind:"builtin",title:"Project modes",description:"Launch a complete creative context",keywords:'["project","workspace"]',category:"System",icon:"P",actionKind:"panel",actionRef:"projects",inputSchema:"" },
          { id:"preview.focus",sourceKind:"builtin",title:"Focus routine",description:"High-leverage focus blocks with breaks",keywords:'["focus","work"]',category:"Execution",icon:"◎",actionKind:"routine",actionRef:"focus",inputSchema:"" },
          { id:"builtin.timer",sourceKind:"builtin",title:"Timer",description:"A simple countdown for anything",keywords:'["timer","countdown","alarm"]',category:"Tools",icon:"T",actionKind:"routine",actionRef:"timer",inputSchema:"" },
          { id:"builtin.stopwatch",sourceKind:"builtin",title:"Stopwatch",description:"Track elapsed time without setting a duration",keywords:'["stopwatch","elapsed","count up"]',category:"Tools",icon:"S",actionKind:"routine",actionRef:"stopwatch",inputSchema:"" },
          { id:"builtin.gaming",sourceKind:"builtin",title:"Gaming",description:"Track how long you have been gaming",keywords:'["gaming","game","play"]',category:"Capacity",icon:"G",actionKind:"routine",actionRef:"gaming",inputSchema:"" },
          { id:"system.dashboard",sourceKind:"builtin",title:"Dashboard",description:"Review focus, tasks, and projects",keywords:'["dashboard"]',category:"Insights",icon:"D",actionKind:"panel",actionRef:"dashboard",inputSchema:"" },
        ];
        todos = [
          { id: 1, todoType: "todo", content: "Shape the next video outline", projectName: "YouTube", projectColor: "#d49be8", tags: "[]", createdAt: new Date().toISOString() },
          { id: 2, todoType: "todo", content: "Review the launcher interaction", categoryName: "Next actions", categoryColor: "#78d6aa", tags: "[]", createdAt: new Date().toISOString() },
        ];
        error = "";
      } else error = message(reason, "Could not load commands.");
    }
  }
  /**
   * Returns focus to the search field and selects any leftover query.
   *
   * Deferred a tick because the input may not be mounted yet when a panel is
   * closing. Selecting rather than only focusing means the next keystroke
   * replaces a stale query instead of appending to it.
   */
  function focusSearch() {
    window.setTimeout(() => {
      searchEl?.focus();
      searchEl?.select();
    }, 0);
  }
  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      if (pendingCommand) pendingCommand = null;
      else if (picker) picker = null;
      else if (panel) closePanel();
      else hide();
      return;
    }
    // A panel owns its own inputs, but the duration picker is a list like the
    // launcher and navigates the same way — it renders a "↵" hint on every row.
    if (panel) return;
    if (event.key === "ArrowDown") { event.preventDefault(); selectedIndex = Math.min(activeListLength - 1, selectedIndex + 1); }
    if (event.key === "ArrowUp") { event.preventDefault(); selectedIndex = Math.max(0, selectedIndex - 1); }
    // Ctrl/Cmd+Enter sends the typed query to the AI interpreter instead of
    // running the highlighted list row.
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter" && query.trim()) {
      event.preventDefault();
      void runInterpreter(query.trim());
      return;
    }
    if (event.key === "Enter") {
      const chosen = picker ? pickerOptions[selectedIndex] : filtered[selectedIndex];
      if (!chosen) return;
      event.preventDefault();
      if (picker) void beginRoutine((chosen as RoutineOption).value);
      else void runCommand(chosen as LauncherCommand);
    }
  }
  async function runCommand(command: LauncherCommand, input: Record<string, unknown> | null = null, skipPrompt = false) {
    error = "";
    try {
      const inputs = parseJson<CommandInput[]>(command.inputSchema, []);
      if (!skipPrompt && inputs.length) {
        pendingCommand = command;
        commandArgs = Object.fromEntries(inputs.map((field) => [field.name, field.default ?? (field.type === "boolean" ? false : "")]));
        return;
      }
      if (command.actionKind === "panel") {
        // `actionRef` is a free-form database column, so validate rather than
        // cast: an unrecognised value used to render a blank overlay silently.
        if (!isPanel(command.actionRef)) throw new Error(`Unknown panel: ${command.actionRef}`);
        await openPanel(command.actionRef);
        return;
      }
      if (command.actionRef === "learning") { await ipc.startLearning(); await hide(); return; }
      if (command.actionRef === "stopwatch") { await ipc.startStopwatch(); await hide(); return; }
      if (command.actionRef === "gaming") { await ipc.startGaming(); await hide(); return; }
      picker = command.actionRef;
      selectedIndex = 0;
      // Move focus onto the duration list so its highlighted option is announced.
      window.setTimeout(() => pickerEl?.focus(), 0);
    } catch (reason) { error = message(reason, "Could not run command."); }
  }
  async function submitCommandInputs() {
    if (!pendingCommand) return;
    const command = pendingCommand;
    pendingCommand = null;
    await runCommand(command, commandArgs, true);
  }
  async function beginRoutine(value: number) {
    try {
      if (picker === "focus") await ipc.startFocus(value);
      else if (picker === "relax") await ipc.startRelax(value);
      else if (picker === "meditation") await ipc.startMeditation(value);
      else await ipc.startTimer(value);
      await hide();
    } catch (reason) { error = message(reason, "Could not start routine."); }
  }
  async function openPanel(next: Panel) {
    panel = next; picker = null; query = ""; error = ""; notice = "";
    if (!isTauri) return;
    if (next === "dashboard") {
      [dashboard, dashboardSummary] = await Promise.all([
        ipc.getDashboard(), ipc.getDashboardSummary(),
      ]);
    }
    // TodoPanel loads its own data on mount.
    if (next === "projects") await loadProjects();
    if (next === "settings") {
      [settings, themes, activeTheme, launcherShortcut] = await Promise.all([
        ipc.getSettings(), ipc.listThemes(), ipc.getActiveTheme(), ipc.getLauncherShortcut(),
      ]);
    }
  }
  function closePanel() {
    panel = null; error = ""; notice = "";
    // Restore focus directly rather than relying on refreshLauncher's own call,
    // which only lands if that invoke resolves.
    focusSearch();
    void refreshLauncher();
  }
  async function loadProjects() { projects = await ipc.listProjects(); }
  async function saveProject() {
    try {
      await ipc.saveProject({
        id: null, name: projectName, description: "", color: "#78b9e8",
        rootPath: projectPath || null,
      });
      projectName = ""; projectPath = ""; notice = "Project created."; await loadProjects();
    } catch (reason) { error = message(reason, "Could not save project."); }
  }
  async function launchProject(project: Project) {
    if (!project.rootPath) { error = "Add a root folder or project file first."; return; }
    try { await ipc.openPath(project.rootPath); await hide(); }
    catch (reason) { error = message(reason, "Could not open project."); }
  }
  async function removeProject(id: string) { await ipc.deleteProject(id); await loadProjects(); }
  async function refreshTodos() {
    if (isTauri) todos = await ipc.listTodos(500, true);
  }
  async function toggleTodo(todo: Todo) {
    try {
      await ipc.setTodoCompleted(todo.id, !todo.completedAt);
      await refreshTodos();
    } catch (reason) { error = message(reason, "Could not update todo."); }
  }
  async function saveSettings() {
    try {
      await ipc.saveSettings(settings);
      await ipc.setLauncherShortcut(launcherShortcut);
      notice = "Settings and launcher shortcut saved.";
    }
    catch (reason) { error = message(reason, "Could not save settings."); }
  }
  async function selectTheme(theme: Theme) {
    await ipc.setActiveTheme(theme.id); activeTheme = theme; applyTheme(theme); notice = `${theme.name} applied.`;
  }
  async function applyActiveTheme() {
    try { const theme = await ipc.getActiveTheme(); activeTheme = theme; applyTheme(theme); } catch { /* first migration may still be starting */ }
  }
  async function stopActive() {
    if (routine?.isTracking) await ipc.stopTracker();
    else if (routine) await ipc.cancelRoutine();
  }
  async function hide() { try { await ipc.hideOverlay(); } catch { /* browser preview */ } }
  // --- Voice input + AI interpretation ------------------------------------
  /** Click the mic to start/stop recording. On stop → transcribe → fill query. */
  async function toggleVoice() {
    if (voiceState === "listening") { await finishRecording(); return; }
    if (voiceState !== "idle") return; // transcribing/thinking — ignore
    error = "";
    try {
      voiceState = "listening";
      await startRecording();
    } catch (reason) {
      voiceState = "idle";
      error = message(reason, "Could not start recording. Is STT enabled in Settings?");
    }
  }
  /** Stops the recording, sends it to the STT server, and fills the search box. */
  async function finishRecording() {
    let path: string;
    try { path = await stopRecording(); } catch (reason) { voiceState = "idle"; error = message(reason, "Recording failed."); return; }
    voiceState = "transcribing";
    try {
      const text = await ipc.transcribeAudio(path);
      query = text;
      selectedIndex = 0;
      // With a transcription in hand, run it straight through the interpreter.
      if (text.trim()) await runInterpreter(text);
    } catch (reason) {
      error = message(reason, "Could not transcribe. Is the Parakeet server running?");
    } finally { voiceState = "idle"; focusSearch(); }
  }
  /** Sends free text (typed via ⌘/Ctrl+Enter or transcribed) to the LLM. */
  async function runInterpreter(text: string) {
    voiceState = "thinking";
    error = "";
    try {
      const plan = await ipc.interpretCommand(text);
      await runAiPlan(plan);
    } catch (reason) {
      error = message(reason, "Could not interpret. Is Ollama running and AI enabled?");
    } finally { voiceState = "idle"; }
  }
  /** Maps an AI plan onto the existing routine starters. */
  async function runAiPlan(plan: AiPlan) {
    const arg = plan.arg ?? 0;
    try {
      switch (plan.action) {
        case "focus": await ipc.startFocus(Math.min(4, Math.max(2, arg || 3))); break;
        case "relax": await ipc.startRelax(arg || 15); break;
        case "meditation": await ipc.startMeditation(arg || 10); break;
        case "timer": await ipc.startTimer(arg || 30); break;
        case "learning": await ipc.startLearning(); break;
        case "stopwatch": await ipc.startStopwatch(); break;
        case "gaming": await ipc.startGaming(); break;
        case "cancel": await ipc.cancelRoutine(); break;
        default: throw new Error(`AI returned unknown action: ${plan.action}`);
      }
      await hide();
    } catch (reason) { error = message(reason, "Could not run the AI plan."); }
  }
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const longClock = (seconds: number) => `${Math.floor(seconds / 3600).toString().padStart(2, "0")}:${Math.floor((seconds % 3600) / 60).toString().padStart(2, "0")}:${(seconds % 60).toString().padStart(2, "0")}`;
  const title = (value: string) => value.replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  const duration = (seconds: number) => { const min = Math.round(seconds / 60); return min >= 60 ? `${Math.floor(min / 60)}h ${min % 60}m` : `${min}m`; };
  const message = (reason: unknown, fallback: string) => typeof reason === "string" ? reason : reason instanceof Error ? reason.message : fallback;
  // Panels report outcomes through these rather than writing shared state, so
  // App stays the single owner of the notice and error lines it renders.
  const onNotice = (text: string) => { notice = text; error = ""; };
  const setError = (reason: unknown, fallback: string) => { error = message(reason, fallback); };
</script>

<div class="overlay" role="dialog" aria-modal="true" aria-label="Trackit command center">
  <section class:has-todo-companion={!panel && !picker && !pendingCommand && todos.length > 0} class="card">
    {#if panel}
      <header class="panel-nav">
        <button class="ghost" type="button" onclick={closePanel}>← Command center</button>
        <span>Trackit</span>
      </header>

      {#if panel === "todos"}
        <TodoPanel {onNotice} onError={setError} onChanged={refreshTodos} />

      {:else if panel === "projects"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">PROJECTS</p><h1>Project launcher</h1><p>Keep important folders and project files one shortcut away.</p></div><span class="panel-icon">P</span></div>
          <div class="project-form"><input bind:value={projectName} placeholder="Project name" /><input bind:value={projectPath} placeholder="Root folder or project file" /><button class="primary" onclick={saveProject}>Add project</button></div>
          <div class="project-grid">{#each projects as project}<article style={`--project:${project.color}`}><span class="project-dot"></span><div><h3>{project.name}</h3><p>{project.description || project.rootPath || "No path configured"}</p></div><div class="button-row"><button class="secondary" onclick={() => launchProject(project)} disabled={!project.rootPath}>Open</button><button type="button" class="icon-button" aria-label={`Delete project ${project.name}`} onclick={() => removeProject(project.id)}><span aria-hidden="true">×</span></button></div></article>{:else}<p class="empty">No projects yet.</p>{/each}</div>
        </div>

      {:else if panel === "dashboard"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">TODAY</p><h1>Dashboard</h1><p>Your focus, tasks, and projects at a glance.</p></div><span class="streak">{dashboard?.currentStreak ?? 0}<small>day rhythm</small></span></div>
          <div class="stat-grid">
            <div><small>Focused today</small><strong>{duration(dashboard?.todaySec ?? 0)}</strong><em>{dashboard?.todayCount ?? 0} sessions</em></div>
            <div><small>Todos completed</small><strong>{dashboardSummary?.todosCompletedToday ?? 0}</strong><em>{dashboardSummary?.todosCreatedToday ?? 0} added today</em></div>
            <div><small>Projects touched</small><strong>{dashboardSummary?.projectsTouched ?? 0}</strong><em>through tasks</em></div>
          </div>
          <div class="goal"><span style={`width:${Math.min(100, ((dashboard?.todaySec ?? 0) / ((dashboard?.dailyGoalMin ?? 60) * 60)) * 100)}%`}></span></div>
          <div class="review-columns">
            <section><h2>Recent focus</h2>{#each dashboard?.recent ?? [] as activity}<article class="receipt"><span class:success={activity.status === "completed"}></span><div><strong>{title(activity.kind)}</strong><small>{activity.status} · {duration(activity.durationSec)}</small></div><time>{new Date(activity.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time></article>{:else}<p class="empty">No focus activity yet.</p>{/each}</section>
            <section><h2>Recent todos</h2>{#each dashboardSummary?.recentTodos ?? [] as todo}<article class:done={Boolean(todo.completedAt)} class="idea"><p>{todo.content}</p><small>{todo.completedAt ? "Completed" : "Open"} · {new Date(todo.createdAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small></article>{:else}<p class="empty">Add a todo to begin.</p>{/each}</section>
          </div>
        </div>

      {:else if panel === "settings"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">PERSONALIZE</p><h1>Make Trackit yours</h1></div><span class="panel-icon">S</span></div>
          <div class="setting"><div><strong>Daily creative goal</strong><small>Used only in your private review.</small></div><select bind:value={settings.dailyGoalMin}>{#each [30,60,90,120] as value}<option value={value}>{value} minutes</option>{/each}</select></div>
          <div class="setting"><div><strong>Favorite threshold</strong><small>Promote commands after repeated use.</small></div><select bind:value={settings.favoriteThreshold}>{#each [1,2,3,5,10] as value}<option value={value}>{value} launches</option>{/each}</select></div>
          <div class="setting"><div><strong>Command center shortcut</strong><small>Re-registers immediately and reports OS conflicts.</small></div><input class="shortcut-input" bind:value={launcherShortcut} placeholder="Alt+Shift+Space" /></div>
          <h2>Theme</h2><div class="theme-grid">{#each themes as theme}<button class:active-theme={activeTheme?.id === theme.id} onclick={() => selectTheme(theme)} style={`--swatch:${parseJson<Record<string,string>>(theme.tokens, {}).accent ?? "#78b9e8"};--theme-bg:${parseJson<Record<string,string>>(theme.tokens, {}).surface ?? "#151b29"}`}><span></span><strong>{theme.name}</strong><small>{theme.builtIn ? "Built in" : "Custom"}</small></button>{/each}</div>
          <h2>Voice &amp; AI</h2>
          <p class="setting-help">Optional, all off by default. Each runs over a local server you start yourself.</p>
          <div class="setting"><div><strong>AI command interpreter</strong><small>Map natural language to routines via a local Ollama model. Triggered by Ctrl/Cmd+Enter.</small></div><input type="checkbox" bind:checked={settings.aiEnabled} /></div>
          <div class="setting"><div><small>Ollama URL</small></div><input bind:value={settings.aiOllamaUrl} placeholder="http://localhost:11434" /></div>
          <div class="setting"><div><small>Model</small></div><input bind:value={settings.aiOllamaModel} placeholder="qwen2.5:7b" /></div>
          <div class="setting"><div><strong>Speech-to-text</strong><small>Transcribe voice via an OpenAI-compatible endpoint (e.g. a local Parakeet server).</small></div><input type="checkbox" bind:checked={settings.sttEnabled} /></div>
          <div class="setting"><div><small>STT endpoint</small></div><input bind:value={settings.sttUrl} placeholder="http://localhost:8000/v1" /></div>
          <div class="setting"><div><strong>Text-to-speech</strong><small>Speak routine phase transitions and completion using your OS voice.</small></div><input type="checkbox" bind:checked={settings.ttsEnabled} /></div>
          <div class="button-row settings-actions"><button class="primary" onclick={saveSettings}>Save settings</button></div>
        </div>
      {/if}
      {#if notice}<p class="notice">{notice}</p>{/if}
      {#if error}<p class="error">{error}</p>{/if}

    {:else if pendingCommand}
      <div class="picker argument-form">
        <button class="ghost" onclick={() => pendingCommand = null}>← Commands</button>
        <div class="panel-title"><div><p class="eyebrow">COMMAND INPUT</p><h1>{pendingCommand.title}</h1><p>{pendingCommand.description}</p></div><span class="panel-icon">{pendingCommand.icon}</span></div>
        <div class="input-stack">
          {#each parseJson<CommandInput[]>(pendingCommand.inputSchema, []) as field}
            <label><span>{field.title ?? field.name}{field.required ? " *" : ""}</span>
              {#if field.type === "boolean"}
                <input type="checkbox" checked={Boolean(commandArgs[field.name])} onchange={(event) => commandArgs = { ...commandArgs, [field.name]: event.currentTarget.checked }} />
              {:else}
                <input type={field.type === "password" ? "password" : field.type === "number" ? "number" : "text"} value={String(commandArgs[field.name] ?? "")} oninput={(event) => commandArgs = { ...commandArgs, [field.name]: field.type === "number" ? Number(event.currentTarget.value) : event.currentTarget.value }} />
              {/if}
            </label>
          {/each}
        </div>
        <button class="primary" onclick={submitCommandInputs}>Run command</button>
        {#if error}<p class="error">{error}</p>{/if}
      </div>

    {:else if picker}
      <div class="picker">
        <button class="ghost" onclick={() => picker = null}>← Commands</button>
        <div class="panel-title"><div><p class="eyebrow">ROUTINE</p><h1>{title(picker)}</h1><p>Choose a duration, then get back to the work.</p></div><span class="panel-icon">{picker.charAt(0).toUpperCase()}</span></div>
        <!-- Focusable because it owns aria-activedescendant: unlike the launcher
             there is no search field here, so the list itself takes focus and a
             screen reader announces the highlighted duration. -->
        <div
          class="option-list"
          bind:this={pickerEl}
          role="listbox"
          tabindex="0"
          aria-label="Routine duration"
          aria-activedescendant={pickerOptions[selectedIndex] ? `duration-${pickerOptions[selectedIndex].value}` : undefined}
        >
          {#each pickerOptions as option, index}
            <button
              type="button"
              id={`duration-${option.value}`}
              class:selected={selectedIndex === index}
              role="option"
              aria-selected={selectedIndex === index}
              onclick={() => beginRoutine(option.value)}
            >
              <strong>{option.primary}</strong><small>{option.secondary}</small>
              <span aria-hidden="true">↵</span>
            </button>
          {/each}
        </div>
        {#if error}<p class="error">{error}</p>{/if}
      </div>

    {:else}
      <header class="search-bar">
        <span class="mark" aria-hidden="true">T</span>
        <!-- Wired as a combobox so a screen reader announces the highlighted row
             as the arrow keys move through the list below. -->
        <input
          bind:this={searchEl}
          bind:value={query}
          oninput={() => selectedIndex = 0}
          placeholder="What do you want to make happen?"
          aria-label="Search commands"
          role="combobox"
          aria-expanded="true"
          aria-controls="command-list"
          aria-activedescendant={filtered[selectedIndex] ? `command-${filtered[selectedIndex].id}` : undefined}
          autocomplete="off"
          spellcheck="false"
        />
        <kbd>Esc</kbd>
        <button
          type="button"
          class="mic"
          class:busy={voiceState !== "idle"}
          class:listening={voiceState === "listening"}
          aria-label={voiceState === "listening" ? "Stop recording" : "Voice input"}
          title={voiceState === "listening" ? "Stop recording" : voiceState === "transcribing" ? "Transcribing…" : voiceState === "thinking" ? "Thinking…" : "Voice input (Ctrl+Enter interprets typed text)"}
          onclick={toggleVoice}
        >
          {#if voiceState === "listening"}■{:else if voiceState === "transcribing"}⋯{:else if voiceState === "thinking"}?{:else}🎤{/if}
        </button>
      </header>
      {#if routine}
        <button class="active-work" onclick={stopActive}>
          <span class="pulse"></span>
          <span><strong>{title(routine.routineType)}</strong><small>{title(routine.phaseType)}</small></span>
          <span>{routine.routineType === "gaming" ? longClock(routine.elapsedSec) : clock(routine.isTracking ? routine.elapsedSec : routine.remainingSec)} · stop</span>
        </button>
      {/if}
      <div class="launcher-content">
        <div class="command-list" id="command-list" role="listbox" aria-label="Commands">
          {#each filtered as command, index (command.id)}
            {#if index === 0 || command.category !== filtered[index - 1]?.category}<div class="group-label">{command.category}</div>{/if}
            <!-- No onmouseenter: moving the mouse used to overwrite the keyboard
                 highlight, so an arrow-key selection jumped under the cursor. -->
            <button type="button" id={`command-${command.id}`} class:selected={selectedIndex === index} role="option" aria-selected={selectedIndex === index} onclick={() => runCommand(command)}>
              <CommandIcon action={command.actionRef} fallback={command.icon || command.title} />
              <span class="command-copy"><strong>{command.title}</strong><small>{command.description}</small></span>
              {#if command.shortcut}<kbd>{command.shortcut}</kbd>{:else}<span class="source">{command.sourceKind === "builtin" ? "" : command.sourceKind}</span>{/if}
            </button>
          {:else}<p class="empty">No command matches “{query}”.</p>{/each}
        </div>
        {#if todos.length}
          <aside class="todo-companion" aria-label="Todo list">
            <div class="todo-companion-title"><div><p class="eyebrow">TODOS</p><h2>{todos.filter((todo) => !todo.completedAt).length} open</h2></div><button class="ghost" type="button" onclick={() => openPanel("todos")}>View all</button></div>
            <div class="todo-companion-list">
              {#each todos as todo (todo.id)}
                <button class:completed={Boolean(todo.completedAt)} type="button" aria-pressed={Boolean(todo.completedAt)} onclick={() => toggleTodo(todo)}>
                  <i>{todo.completedAt ? "✓" : ""}</i>
                  <span><strong>{todo.content}</strong><small>{todo.projectName ?? todo.categoryName ?? "Inbox"}</small></span>
                </button>
              {/each}
            </div>
          </aside>
        {/if}
      </div>
      {#if error}<p class="error">{error}</p>{/if}
      <footer><span><kbd>↑</kbd><kbd>↓</kbd> Navigate</span><span><kbd>↵</kbd> Run</span><span>{activeContext.app ? `${activeContext.app} · ` : ""}{commands.length} commands · local-first</span></footer>
    {/if}
  </section>
</div>
