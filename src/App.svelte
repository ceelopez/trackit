<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { ipc, isTauri } from "./lib/ipc";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";
  import { destroyWorkflowStore, initWorkflowStore, workflowStore } from "./lib/workflowStore";
  import { fuzzyScore, parseJson } from "./lib/platform";
  import { makeNode } from "./lib/blocks";
  import CapturePanel from "./panels/CapturePanel.svelte";
  import WorkflowStudio from "./panels/WorkflowStudio.svelte";
  import type {
    ActiveContext, AppSettings, Capture, CommandInput, CreativeReview, Dashboard,
    ExtensionRecord, LauncherCommand, Project, Theme, Workflow,
  } from "./lib/types";

  /** Which full-screen panel the overlay is showing, if any. Pure UI, not an IPC payload. */
  type Panel = "dashboard" | "settings" | "capture" | "workflows" | "projects" | "extensions";
  interface RoutineOption { value: number; primary: string; secondary: string; }

  const PANELS: readonly Panel[] = ["dashboard", "settings", "capture", "workflows", "projects", "extensions"];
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
  let settings = $state<AppSettings>({ dailyGoalMin: 60, favoriteThreshold: 3 });
  let dashboard = $state<Dashboard | null>(null);
  let review = $state<CreativeReview | null>(null);
  let workflows = $state<Workflow[]>([]);
  let projects = $state<Project[]>([]);
  let captures = $state<Capture[]>([]);
  let themes = $state<Theme[]>([]);
  let extensions = $state<ExtensionRecord[]>([]);
  let activeTheme = $state<Theme | null>(null);
  let projectName = $state("");
  let projectPath = $state("");
  let projectWorkflow = $state("");
  let manifestJson = $state("");
  let extensionPath = $state("");
  let developerMode = $state(false);
  let launcherShortcut = $state("");
  let secretName = $state("");
  let secretValue = $state("");
  let unlistenShortcut: UnlistenFn | undefined;
  let activeContext = $state<ActiveContext>({ app: "", title: "", workingDirectory: "" });
  const manifestPlaceholder = '{"manifestVersion":1,"id":"dev.yourname.tool","name":"My Tool","version":"1.0.0","minTrackitVersion":"0.1.0","permissions":[],"commands":[]}';
  let routine = $derived($timerStore);
  let workflowRun = $derived($workflowStore);
  let filtered = $derived.by(() => commands
    .filter((command) => commandAvailable(command, activeContext))
    .map((command) => ({ command, score: fuzzyScore(command, query) }))
    .filter(({ score }) => score >= 0)
    .sort((left, right) => query.trim()
      ? right.score - left.score || left.command.title.localeCompare(right.command.title)
      : left.command.category.localeCompare(right.command.category) || left.command.title.localeCompare(right.command.title))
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

  onMount(async () => {
    initTimerStore();
    initWorkflowStore();
    window.addEventListener("keydown", onKeydown);
    window.addEventListener("focus", refreshLauncher);
    await refreshLauncher();
    await applyActiveTheme();
    if ("__TAURI_INTERNALS__" in window) {
      unlistenShortcut = await listen<string>("trackit://shortcut-command", async (event) => {
        const command = commands.find((item) => item.id === event.payload);
        if (command) await runCommand(command);
      });
    }
  });
  onDestroy(() => {
    destroyTimerStore();
    destroyWorkflowStore();
    window.removeEventListener("keydown", onKeydown);
    window.removeEventListener("focus", refreshLauncher);
    unlistenShortcut?.();
  });

  function commandAvailable(command: LauncherCommand, context: ActiveContext) {
    const rules = parseJson<Array<{ apps?: string[] }>>(command.contextRule ?? "[]", []);
    if (!rules.length || !context.app) return true;
    const app = `${context.app} ${context.title}`.toLowerCase();
    return rules.some((rule) => !rule.apps?.length || rule.apps.some((name) => app.includes(name.toLowerCase())));
  }
  async function refreshLauncher() {
    try {
      [commands, activeContext] = await Promise.all([
        ipc.listLauncherCommands(),
        ipc.getActiveContext(),
      ]);
      selectedIndex = 0;
      focusSearch();
    } catch (reason) {
      if (!("__TAURI_INTERNALS__" in window)) {
        commands = [
          { id:"preview.capture",sourceKind:"builtin",title:"Quick capture",description:"Save an idea without leaving your work",keywords:'["note","idea"]',category:"Create",icon:"+",actionKind:"panel",actionRef:"capture",inputSchema:"" },
          { id:"preview.workflow",sourceKind:"builtin",title:"Workflow studio",description:"Build and manage automations",keywords:'["automation","script"]',category:"System",icon:"W",actionKind:"panel",actionRef:"workflows",inputSchema:"" },
          { id:"preview.project",sourceKind:"builtin",title:"Project modes",description:"Launch a complete creative context",keywords:'["project","workspace"]',category:"System",icon:"P",actionKind:"panel",actionRef:"projects",inputSchema:"" },
          { id:"preview.focus",sourceKind:"builtin",title:"Focus routine",description:"High-leverage focus blocks with breaks",keywords:'["focus","work"]',category:"Execution",icon:"◎",actionKind:"routine",actionRef:"focus",inputSchema:"" },
          { id:"preview.review",sourceKind:"builtin",title:"Creative review",description:"Review activity, output, and captured ideas",keywords:'["dashboard"]',category:"Insights",icon:"D",actionKind:"panel",actionRef:"dashboard",inputSchema:"" },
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
      if (command.actionKind === "workflow") {
        await ipc.runWorkflow(command.actionRef, input, "launcher");
        await hide();
        return;
      }
      if (command.actionKind === "extension") {
        await ipc.runExtensionCommand(command.actionRef, input);
        await hide();
        return;
      }
      if (command.actionRef === "learning") { await ipc.startLearning(); await hide(); return; }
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
      [dashboard, review, captures] = await Promise.all([
        ipc.getDashboard(), ipc.creativeReview(), ipc.listCaptures(8),
      ]);
    }
    // CapturePanel and WorkflowStudio load their own data on mount.
    if (next === "projects") { await Promise.all([loadProjects(), loadWorkflows()]); }
    if (next === "settings") {
      [settings, themes, activeTheme, extensions, launcherShortcut] = await Promise.all([
        ipc.getSettings(), ipc.listThemes(), ipc.getActiveTheme(), ipc.listExtensions(), ipc.getLauncherShortcut(),
      ]);
    }
    if (next === "extensions") extensions = await ipc.listExtensions();
  }
  function closePanel() {
    panel = null; error = ""; notice = "";
    // Restore focus directly rather than relying on refreshLauncher's own call,
    // which only lands if that invoke resolves.
    focusSearch();
    void refreshLauncher();
  }
  async function loadWorkflows() { workflows = await ipc.listWorkflows(); }
  async function loadProjects() { projects = await ipc.listProjects(); }
  async function runWorkflow(id: string) {
    try { await ipc.runWorkflow(id, null, "studio"); await hide(); }
    catch (reason) { error = message(reason, "Could not run workflow."); }
  }
  async function saveProject() {
    try {
      await ipc.saveProject({
        id: null, name: projectName, description: "", color: "#78b9e8",
        rootPath: projectPath || null, workflowId: projectWorkflow || null,
      });
      projectName = ""; projectPath = ""; projectWorkflow = ""; notice = "Project mode created."; await loadProjects();
    } catch (reason) { error = message(reason, "Could not save project."); }
  }
  async function launchProject(project: Project) {
    if (project.workflowId) { await runWorkflow(project.workflowId); return; }
    if (project.rootPath) {
      const saved = await ipc.saveWorkflow({
        id: null, name: `${project.name} mode`, description: `Open ${project.name}`, icon: "P", keywords: ["project"],
        definition: { version: 1, nodes: [makeNode("open", "Open project", { target: project.rootPath })] }, enabled: true,
      });
      await ipc.saveProject({ ...project, rootPath: project.rootPath ?? null, workflowId: saved.id });
      await runWorkflow(saved.id);
    }
  }
  async function removeProject(id: string) { await ipc.deleteProject(id); await loadProjects(); }
  async function saveSettings() {
    try {
      await ipc.saveSettings(settings.dailyGoalMin, settings.favoriteThreshold);
      await ipc.setLauncherShortcut(launcherShortcut);
      notice = "Settings and launcher shortcut saved.";
    }
    catch (reason) { error = message(reason, "Could not save settings."); }
  }
  async function saveSecret() {
    try {
      await ipc.setSecret(secretName, secretValue);
      secretValue = ""; notice = `Secret “${secretName}” stored in the operating-system credential vault.`;
    } catch (reason) { error = message(reason, "Could not store secret."); }
  }
  async function selectTheme(theme: Theme) {
    await ipc.setActiveTheme(theme.id); activeTheme = theme; applyTheme(theme); notice = `${theme.name} applied.`;
  }
  async function applyActiveTheme() {
    try { const theme = await ipc.getActiveTheme(); activeTheme = theme; applyTheme(theme); } catch { /* first migration may still be starting */ }
  }
  function applyTheme(theme: Theme) {
    const tokens = parseJson<Record<string, string>>(theme.tokens, {});
    const root = document.documentElement;
    for (const [key, value] of Object.entries(tokens)) root.style.setProperty(`--${key.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`, value);
  }
  async function installManifest() {
    try {
      await ipc.installExtensionManifest(manifestJson, developerMode);
      extensions = await ipc.listExtensions(); manifestJson = ""; notice = "Extension manifest installed. Review and grant its permissions before use.";
      await refreshLauncher();
    } catch (reason) { error = message(reason, "Could not install extension."); }
  }
  async function installBundle() {
    try {
      await ipc.installExtensionBundle(extensionPath, developerMode);
      extensions = await ipc.listExtensions(); extensionPath = ""; notice = "Extension bundle installed. Review and grant its declared permissions.";
      await refreshLauncher();
    } catch (reason) { error = message(reason, "Could not install extension bundle."); }
  }
  async function grantAll(extension: ExtensionRecord) {
    const manifest = parseJson<{ permissions?: string[] }>(extension.manifest, {});
    await ipc.grantExtensionPermissions(extension.id, manifest.permissions ?? []);
    notice = `Permissions granted to ${extension.name}.`;
  }
  async function removeExtension(id: string) { await ipc.uninstallExtension(id); extensions = await ipc.listExtensions(); await refreshLauncher(); }
  async function stopActive() {
    if (workflowRun?.status === "running") await ipc.cancelWorkflow();
    else if (routine?.isTracking) await ipc.stopLearning();
    else if (routine) await ipc.cancelRoutine();
  }
  async function hide() { try { await ipc.hideOverlay(); } catch { /* browser preview */ } }
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const title = (value: string) => value.replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  const duration = (seconds: number) => { const min = Math.round(seconds / 60); return min >= 60 ? `${Math.floor(min / 60)}h ${min % 60}m` : `${min}m`; };
  const message = (reason: unknown, fallback: string) => typeof reason === "string" ? reason : reason instanceof Error ? reason.message : fallback;
  // Panels report outcomes through these rather than writing shared state, so
  // App stays the single owner of the notice and error lines it renders.
  const onNotice = (text: string) => { notice = text; error = ""; };
  const setError = (reason: unknown, fallback: string) => { error = message(reason, fallback); };
</script>

<div class="overlay" role="dialog" aria-modal="true" aria-label="Trackit workflow command center">
  <section class:wide={panel === "workflows"} class="card">
    {#if panel}
      <header class="panel-nav">
        <button class="ghost" type="button" onclick={closePanel}>← Command center</button>
        <span>Trackit</span>
      </header>

      {#if panel === "capture"}
        <CapturePanel {onNotice} onError={setError} />

      {:else if panel === "workflows"}
        <WorkflowStudio
          {commands}
          {onNotice}
          onError={setError}
          onLauncherChanged={refreshLauncher}
          onRun={runWorkflow}
        />

      {:else if panel === "projects"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">CONTEXTS</p><h1>Project modes</h1><p>One command opens the working context, not just one app.</p></div><span class="panel-icon">P</span></div>
          <div class="project-form"><input bind:value={projectName} placeholder="Project name" /><input bind:value={projectPath} placeholder="Root folder or project file" /><select bind:value={projectWorkflow}><option value="">Open the root path only</option>{#each workflows as workflow}<option value={workflow.id}>Run: {workflow.name}</option>{/each}</select><button class="primary" onclick={saveProject}>Create mode</button></div>
          <div class="project-grid">{#each projects as project}<article style={`--project:${project.color}`}><span class="project-dot"></span><div><h3>{project.name}</h3><p>{project.description || project.rootPath || "Workflow-backed project"}</p></div><div class="button-row"><button class="secondary" onclick={() => launchProject(project)}>Launch</button><button type="button" class="icon-button" aria-label={`Delete project ${project.name}`} onclick={() => removeProject(project.id)}><span aria-hidden="true">×</span></button></div></article>{:else}<p class="empty">No project modes yet.</p>{/each}</div>
        </div>

      {:else if panel === "dashboard"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">TODAY</p><h1>Creative review</h1><p>Evidence of output—not productivity theater.</p></div><span class="streak">{dashboard?.currentStreak ?? 0}<small>day rhythm</small></span></div>
          <div class="stat-grid">
            <div><small>Focused today</small><strong>{duration(dashboard?.todaySec ?? 0)}</strong><em>{dashboard?.todayCount ?? 0} sessions</em></div>
            <div><small>Workflows finished</small><strong>{review?.completedWorkflows ?? 0}</strong><em>{review?.failedWorkflows ?? 0} need attention</em></div>
            <div><small>Ideas captured</small><strong>{review?.capturesToday ?? 0}</strong><em>{review?.projectsTouched ?? 0} projects touched</em></div>
          </div>
          <div class="goal"><span style={`width:${Math.min(100, ((dashboard?.todaySec ?? 0) / ((dashboard?.dailyGoalMin ?? 60) * 60)) * 100)}%`}></span></div>
          <div class="review-columns">
            <section><h2>Workflow receipts</h2>{#each review?.recentRuns ?? [] as run}<article class="receipt"><span class:success={run.status === "completed"} class:failed={run.status === "failed"}></span><div><strong>{run.workflowName}</strong><small>{run.status}{run.error ? ` · ${run.error}` : ""}</small></div><time>{new Date(run.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</time></article>{:else}<p class="empty">No workflows run today.</p>{/each}</section>
            <section><h2>Recent ideas</h2>{#each review?.recentCaptures ?? [] as capture}<article class="idea"><p>{capture.content}</p><small>{capture.captureType} · {new Date(capture.createdAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</small></article>{:else}<p class="empty">Capture an idea without leaving your work.</p>{/each}</section>
          </div>
        </div>

      {:else if panel === "extensions"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">DEVELOPER MODE</p><h1>Local extensions</h1><p>Install manifest-driven commands. Permissions begin revoked.</p></div><span class="panel-icon">E</span></div>
          <div class="bundle-row"><input bind:value={extensionPath} placeholder="Path to .trackit-extension or Developer Mode directory" /><button class="primary" onclick={installBundle}>Install bundle</button></div>
          <textarea class="manifest" bind:value={manifestJson} spellcheck="false" placeholder={manifestPlaceholder}></textarea>
          <div class="button-row"><label class="check"><input type="checkbox" bind:checked={developerMode} /> Developer hot reload</label><button class="primary" onclick={installManifest}>Review and install</button></div>
          <div class="stack">{#each extensions as extension}<article class="extension-card"><span class="mini-icon">E</span><div><strong>{extension.name} <small>v{extension.version}</small></strong><p>{parseJson<{ permissions?: string[] }>(extension.manifest, {}).permissions?.join(" · ") || "No elevated permissions"}</p></div><button class="secondary" onclick={() => grantAll(extension)}>Grant declared</button><button type="button" class="icon-button" aria-label={`Uninstall ${extension.name}`} onclick={() => removeExtension(extension.id)}><span aria-hidden="true">×</span></button></article>{:else}<p class="empty">No local extensions installed.</p>{/each}</div>
        </div>

      {:else if panel === "settings"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">PERSONALIZE</p><h1>Make Trackit yours</h1></div><span class="panel-icon">S</span></div>
          <div class="setting"><div><strong>Daily creative goal</strong><small>Used only in your private review.</small></div><select bind:value={settings.dailyGoalMin}>{#each [30,60,90,120] as value}<option value={value}>{value} minutes</option>{/each}</select></div>
          <div class="setting"><div><strong>Favorite threshold</strong><small>Promote commands after repeated use.</small></div><select bind:value={settings.favoriteThreshold}>{#each [1,2,3,5,10] as value}<option value={value}>{value} launches</option>{/each}</select></div>
          <div class="setting"><div><strong>Command center shortcut</strong><small>Re-registers immediately and reports OS conflicts.</small></div><input class="shortcut-input" bind:value={launcherShortcut} placeholder="Alt+Shift+Space" /></div>
          <div class="setting secret-setting"><div><strong>Credential vault</strong><small>Store API and OBS secrets by reference; values never enter Trackit’s database.</small></div><span><input bind:value={secretName} placeholder="secret-name" /><input type="password" bind:value={secretValue} placeholder="value" /><button class="secondary" onclick={saveSecret}>Store</button></span></div>
          <h2>Theme</h2><div class="theme-grid">{#each themes as theme}<button class:active-theme={activeTheme?.id === theme.id} onclick={() => selectTheme(theme)} style={`--swatch:${parseJson<Record<string,string>>(theme.tokens, {}).accent ?? "#78b9e8"};--theme-bg:${parseJson<Record<string,string>>(theme.tokens, {}).surface ?? "#151b29"}`}><span></span><strong>{theme.name}</strong><small>{theme.builtIn ? "Built in" : "Custom"}</small></button>{/each}</div>
          <div class="button-row settings-actions"><button class="primary" onclick={saveSettings}>Save settings</button><button class="secondary" onclick={() => openPanel("extensions")}>Manage extensions</button></div>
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
      </header>
      {#if workflowRun || routine}
        <button class="active-work" onclick={stopActive}>
          <span class="pulse"></span>
          <span><strong>{workflowRun?.workflowName ?? title(routine?.routineType ?? "")}</strong><small>{workflowRun?.currentStep ?? title(routine?.phaseType ?? "")}</small></span>
          <span>{workflowRun ? `${workflowRun.currentIndex + 1}/${workflowRun.stepCount}` : clock(routine?.isTracking ? routine.elapsedSec : routine?.remainingSec ?? 0)} · stop</span>
        </button>
      {/if}
      <div class="command-list" id="command-list" role="listbox" aria-label="Commands">
        {#each filtered as command, index (command.id)}
          {#if index === 0 || command.category !== filtered[index - 1]?.category}<div class="group-label">{command.category}</div>{/if}
          <!-- No onmouseenter: moving the mouse used to overwrite the keyboard
               highlight, so an arrow-key selection jumped under the cursor. -->
          <button type="button" id={`command-${command.id}`} class:selected={selectedIndex === index} role="option" aria-selected={selectedIndex === index} onclick={() => runCommand(command)}>
            <span class="command-icon" aria-hidden="true">{command.icon}</span>
            <span class="command-copy"><strong>{command.title}</strong><small>{command.description}</small></span>
            {#if command.shortcut}<kbd>{command.shortcut}</kbd>{:else}<span class="source">{command.sourceKind === "builtin" ? "" : command.sourceKind}</span>{/if}
          </button>
        {:else}<p class="empty">No command matches “{query}”. Build it in Workflow Studio.</p>{/each}
      </div>
      {#if error}<p class="error">{error}</p>{/if}
      <footer><span><kbd>↑</kbd><kbd>↓</kbd> Navigate</span><span><kbd>↵</kbd> Run</span><span>{activeContext.app ? `${activeContext.app} · ` : ""}{commands.length} commands · local-first</span></footer>
    {/if}
  </section>
</div>
