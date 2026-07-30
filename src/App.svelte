<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import { destroyTimerStore, initTimerStore, timerStore } from "./lib/timerStore";
  import { destroyWorkflowStore, initWorkflowStore, workflowStore } from "./lib/workflowStore";
  import {
    fuzzyScore, parseJson,
    type Capture, type CaptureCategory, type CreativeReview, type ExtensionRecord,
    type ImportedWorkflow, type LauncherCommand,
    type Project, type Theme, type Workflow, type WorkflowNode,
  } from "./lib/platform";

  type Panel = "dashboard" | "settings" | "capture" | "workflows" | "projects" | "extensions";
  interface RoutineOption { value: number; primary: string; secondary: string; }
  interface AppSettings { dailyGoalMin: number; favoriteThreshold: number; }
  interface RecentActivity { kind: string; startedAt: string; status: string; durationSec: number; }
  interface Dashboard { todaySec: number; monthSec: number; todayCount: number; monthCount: number; dailyGoalMin: number; currentStreak: number; recent: RecentActivity[]; }
  interface WorkflowTrigger { id: string; workflowId: string; triggerKind: string; config: string; enabled: boolean; lastFired?: string; lastError?: string; }
  interface ActiveContext { app: string; title: string; workingDirectory: string; }
  interface CommandInput { name: string; title?: string; type?: string; required?: boolean; default?: unknown; }

  // Mirrors `workflow::required_capability` in src-tauri/src/workflow.rs. The
  // backend is authoritative — this only drives what the grant UI offers.
  const CAPABILITY_BY_KIND: Record<string, string> = { process: "process", shell: "shell", http: "network", ai: "network" };
  const CAPABILITY_COPY: Record<string, string> = {
    process: "Launch programs on your computer",
    shell: "Run shell scripts with your full account access",
    network: "Send and receive data over the network",
  };

  const blocks = [
    { kind: "open", label: "Open app, file, or URL", icon: "↗", config: { target: "" } },
    { kind: "process", label: "Run executable", icon: "›_", config: { executable: "", args: [], cwd: "", timeoutMs: 30000 } },
    { kind: "shell", label: "Run shell script", icon: "$", config: { script: "", cwd: "", timeoutMs: 30000 } },
    { kind: "clipboard.read", label: "Read clipboard", icon: "C", config: {} },
    { kind: "clipboard.write", label: "Write clipboard", icon: "C", config: { text: "${last}" } },
    { kind: "notification", label: "Show notification", icon: "N", config: { title: "Trackit", body: "${last}" } },
    { kind: "capture", label: "Save to capture inbox", icon: "+", config: { captureType: "text", content: "${last}" } },
    { kind: "delay", label: "Wait", icon: "…", config: { milliseconds: 1000 } },
    { kind: "http", label: "HTTP request / webhook", icon: "H", config: { url: "https://", method: "GET", headers: {} } },
    { kind: "javascript", label: "Transform with JavaScript", icon: "JS", config: { code: "return trackitInput.last;" } },
    { kind: "condition", label: "Condition", icon: "?", config: { left: "${last}", right: "", then: [], else: [] } },
    { kind: "parallel", label: "Parallel group", icon: "∥", config: { nodes: [] } },
    { kind: "workflow", label: "Run another workflow", icon: "W", config: { workflowId: "" } },
    { kind: "obs", label: "Control OBS", icon: "O", config: { url: "ws://127.0.0.1:4455", requestType: "StartRecord", requestData: {} } },
    { kind: "ai", label: "AI transformation", icon: "AI", config: { endpoint: "http://localhost:11434/api/generate", model: "", prompt: "${last}" } },
  ];
  const starterRecipes = [
    {
      name: "YouTube edit mode", description: "Open a project folder, editing app, references, and begin a focused session.", icon: "Y",
      nodes: [
        makeNode("open", "Open project folder", { target: "Choose your project folder" }),
        makeNode("open", "Open editing app", { target: "Choose your editing app" }),
        makeNode("open", "Open references", { target: "https://studio.youtube.com" }),
        makeNode("notification", "Ready to create", { title: "YouTube edit mode", body: "Your creative setup is ready." }),
      ],
    },
    {
      name: "Developer workspace", description: "Open a repository and start its development command.", icon: "D",
      nodes: [
        makeNode("open", "Open repository", { target: "Choose your repository folder" }),
        makeNode("process", "Start development server", { executable: "pnpm", args: ["dev"], cwd: "Choose your repository folder", timeoutMs: 30000 }),
      ],
    },
    {
      name: "Capture clipboard", description: "Turn whatever is on the clipboard into a timestamped creative capture.", icon: "+",
      nodes: [makeNode("clipboard.read", "Read clipboard", {}), makeNode("capture", "Save idea", { captureType: "text", content: "${last}" })],
    },
    {
      name: "OBS recording", description: "Start recording in OBS and confirm that the session is live.", icon: "O",
      nodes: [
        makeNode("obs", "Start OBS recording", { url: "ws://127.0.0.1:4455", requestType: "StartRecord", requestData: {} }),
        makeNode("notification", "Recording started", { title: "Trackit", body: "OBS recording started." }),
      ],
    },
  ];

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
  let settings = $state<AppSettings>({ dailyGoalMin: 60, favoriteThreshold: 3 });
  let dashboard = $state<Dashboard | null>(null);
  let review = $state<CreativeReview | null>(null);
  let workflows = $state<Workflow[]>([]);
  let projects = $state<Project[]>([]);
  let captures = $state<Capture[]>([]);
  let captureCategories = $state<CaptureCategory[]>([]);
  let themes = $state<Theme[]>([]);
  let extensions = $state<ExtensionRecord[]>([]);
  let activeTheme = $state<Theme | null>(null);
  let captureText = $state("");
  let captureType = $state("text");
  let captureProject = $state("");
  let captureCategory = $state("");
  let captureTags = $state("");
  let showProjectCreator = $state(false);
  let newCaptureProjectName = $state("");
  let newCaptureProjectPath = $state("");
  let newCaptureProjectColor = $state("#78b9e8");
  let showCategoryCreator = $state(false);
  let newCategoryName = $state("");
  let newCategoryColor = $state("#78b9e8");
  let projectName = $state("");
  let projectPath = $state("");
  let projectWorkflow = $state("");
  let editingId = $state<string | null>(null);
  let workflowName = $state("");
  let workflowDescription = $state("");
  let workflowIcon = $state("W");
  let workflowKeywords = $state("");
  let workflowShortcut = $state("");
  let workflowContexts = $state("");
  let workflowNodes = $state<WorkflowNode[]>([]);
  let workflowTriggers = $state<WorkflowTrigger[]>([]);
  /** Capabilities the user has granted the workflow being edited. */
  let workflowGrants = $state<string[]>([]);
  /** What the edited workflow's blocks would need in order to run. */
  let requestedCapabilities = $derived([...new Set(workflowNodes.map((node) => CAPABILITY_BY_KIND[node.kind]).filter((cap): cap is string => Boolean(cap)))]);
  let triggerKind = $state("schedule");
  let triggerValue = $state("300");
  let addBlockOpen = $state(false);
  let transferJson = $state("");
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

  function makeNode(kind: string, label: string, config: Record<string, unknown>): WorkflowNode {
    return { id: crypto.randomUUID(), kind, label, config, enabled: true, continueOnError: false };
  }
  function commandAvailable(command: LauncherCommand, context: ActiveContext) {
    const rules = parseJson<Array<{ apps?: string[] }>>(command.contextRule ?? "[]", []);
    if (!rules.length || !context.app) return true;
    const app = `${context.app} ${context.title}`.toLowerCase();
    return rules.some((rule) => !rule.apps?.length || rule.apps.some((name) => app.includes(name.toLowerCase())));
  }
  async function refreshLauncher() {
    try {
      [commands, activeContext] = await Promise.all([
        invoke<LauncherCommand[]>("list_launcher_commands"),
        invoke<ActiveContext>("get_active_context"),
      ]);
      selectedIndex = 0;
      window.setTimeout(() => searchEl?.focus(), 0);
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
  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      if (addBlockOpen) addBlockOpen = false;
      else if (pendingCommand) pendingCommand = null;
      else if (picker) picker = null;
      else if (panel) closePanel();
      else hide();
      return;
    }
    if (panel || picker) return;
    if (event.key === "ArrowDown") { event.preventDefault(); selectedIndex = Math.min(filtered.length - 1, selectedIndex + 1); }
    if (event.key === "ArrowUp") { event.preventDefault(); selectedIndex = Math.max(0, selectedIndex - 1); }
    if (event.key === "Enter" && filtered[selectedIndex]) { event.preventDefault(); void runCommand(filtered[selectedIndex]); }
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
      if (command.actionKind === "panel") { await openPanel(command.actionRef as Panel); return; }
      if (command.actionKind === "workflow") {
        await invoke("run_workflow", { workflowId: command.actionRef, input, triggerKind: "launcher" });
        await hide();
        return;
      }
      if (command.actionKind === "extension") {
        await invoke("run_extension_command", { actionRef: command.actionRef, input });
        await hide();
        return;
      }
      if (command.actionRef === "learning") { await invoke("start_learning"); await hide(); return; }
      picker = command.actionRef;
      selectedIndex = 0;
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
      if (picker === "focus") await invoke("start_focus", { rounds: value });
      else if (picker === "relax") await invoke("start_relax", { durationMin: value });
      else if (picker === "meditation") await invoke("start_meditation", { durationMin: value });
      else await invoke("start_timer", { durationMin: value });
      await hide();
    } catch (reason) { error = message(reason, "Could not start routine."); }
  }
  async function openPanel(next: Panel) {
    panel = next; picker = null; query = ""; error = ""; notice = "";
    if (!("__TAURI_INTERNALS__" in window)) return;
    if (next === "dashboard") {
      [dashboard, review, captures] = await Promise.all([
        invoke<Dashboard>("get_dashboard"), invoke<CreativeReview>("creative_review"), invoke<Capture[]>("list_captures", { limit: 8 }),
      ]);
    }
    if (next === "workflows") await loadWorkflows();
    if (next === "projects") { await Promise.all([loadProjects(), loadWorkflows()]); }
    if (next === "capture") { await Promise.all([loadProjects(), loadCaptures(), loadCaptureCategories()]); window.setTimeout(() => document.querySelector<HTMLTextAreaElement>(".capture-input")?.focus(), 0); }
    if (next === "settings") {
      [settings, themes, activeTheme, extensions, launcherShortcut] = await Promise.all([
        invoke<AppSettings>("get_settings"), invoke<Theme[]>("list_themes"), invoke<Theme>("get_active_theme"), invoke<ExtensionRecord[]>("list_extensions"), invoke<string>("get_launcher_shortcut"),
      ]);
    }
    if (next === "extensions") extensions = await invoke("list_extensions");
  }
  function closePanel() {
    panel = null; editingId = null; addBlockOpen = false; error = ""; notice = ""; void refreshLauncher();
  }
  async function loadWorkflows() { workflows = await invoke("list_workflows"); }
  async function loadProjects() { projects = await invoke("list_projects"); }
  async function loadCaptures() { captures = await invoke("list_captures", { limit: 50 }); }
  async function loadCaptureCategories() { captureCategories = await invoke("list_capture_categories"); }
  function newWorkflow() {
    editingId = ""; workflowName = ""; workflowDescription = ""; workflowIcon = "W"; workflowKeywords = ""; workflowShortcut = ""; workflowContexts = ""; workflowNodes = []; workflowTriggers = []; transferJson = ""; workflowGrants = [];
  }
  async function editWorkflow(workflow: Workflow) {
    const definition = parseJson<{ version: number; nodes: WorkflowNode[] }>(workflow.definition, { version: 1, nodes: [] });
    editingId = workflow.id; workflowName = workflow.name; workflowDescription = workflow.description; workflowIcon = workflow.icon;
    workflowKeywords = parseJson<string[]>(workflow.keywords, []).join(", "); workflowNodes = definition.nodes; workflowShortcut = "";
    const command = commands.find((item) => item.id === `workflow.${workflow.id}`);
    workflowContexts = parseJson<Array<{ apps?: string[] }>>(command?.contextRule ?? "[]", [])[0]?.apps?.join(", ") ?? "";
    [workflowTriggers, workflowGrants] = await Promise.all([
      invoke<WorkflowTrigger[]>("list_workflow_triggers", { workflowId: workflow.id }),
      invoke<string[]>("list_workflow_grants", { id: workflow.id }),
    ]);
  }
  /** Grants are authorization, so this is only ever driven by a direct click. */
  async function toggleGrant(capability: string) {
    if (!editingId) { error = "Save the workflow before granting it capabilities."; return; }
    const next = workflowGrants.includes(capability)
      ? workflowGrants.filter((held) => held !== capability)
      : [...workflowGrants, capability];
    try {
      workflowGrants = await invoke<string[]>("set_workflow_grants", { id: editingId, capabilities: next });
      notice = next.includes(capability) ? `Granted: ${CAPABILITY_COPY[capability] ?? capability}.` : "Capability revoked.";
    } catch (reason) { error = message(reason, "Could not change capabilities."); }
  }
  function addBlock(template: typeof blocks[number]) {
    workflowNodes = [...workflowNodes, makeNode(template.kind, template.label, structuredClone(template.config))];
    addBlockOpen = false;
  }
  function moveNode(index: number, direction: -1 | 1) {
    const target = index + direction;
    if (target < 0 || target >= workflowNodes.length) return;
    const next = [...workflowNodes];
    [next[index], next[target]] = [next[target], next[index]];
    workflowNodes = next;
  }
  function removeNode(index: number) { workflowNodes = workflowNodes.filter((_, current) => current !== index); }
  function updateNodeLabel(index: number, value: string) {
    workflowNodes = workflowNodes.map((node, current) => current === index ? { ...node, label: value } : node);
  }
  function updateNodeConfig(index: number, value: string) {
    try {
      const config = JSON.parse(value);
      workflowNodes = workflowNodes.map((node, current) => current === index ? { ...node, config } : node);
      error = "";
    } catch { error = "Block configuration must be valid JSON."; }
  }
  async function selectNodePath(index: number, field: "target" | "executable" | "cwd", directory: boolean) {
    try {
      const current = workflowNodes[index]?.config[field];
      const selected = await open({
        title: directory ? "Choose a folder" : "Choose an app or file",
        directory,
        multiple: false,
        defaultPath: typeof current === "string" && current ? current : undefined,
      });
      if (typeof selected !== "string") return;
      workflowNodes = workflowNodes.map((node, currentIndex) =>
        currentIndex === index ? { ...node, config: { ...node.config, [field]: selected } } : node
      );
      error = "";
    } catch (reason) { error = message(reason, "Could not open the system picker."); }
  }
  async function saveWorkflow() {
    if (!workflowName.trim()) { error = "Give the workflow a name."; return; }
    try {
      const saved = await invoke<Workflow>("save_workflow", { workflow: {
        id: editingId || null, name: workflowName, description: workflowDescription, icon: workflowIcon || "W",
        keywords: workflowKeywords.split(",").map((item) => item.trim()).filter(Boolean),
        definition: { version: 1, nodes: workflowNodes }, enabled: true,
      } });
      editingId = saved.id;
      if (workflowShortcut.trim()) await invoke("save_command_shortcut", { commandId: `workflow.${saved.id}`, shortcut: workflowShortcut.trim() });
      await invoke("save_command_context", { commandId: `workflow.${saved.id}`, apps: workflowContexts.split(",").map((app) => app.trim()).filter(Boolean) });
      notice = "Workflow saved and available in the launcher.";
      await loadWorkflows();
      await refreshLauncher();
    } catch (reason) { error = message(reason, "Could not save workflow."); }
  }
  async function saveTrigger() {
    if (!editingId) { error = "Save the workflow before adding an automatic trigger."; return; }
    const config = triggerKind === "schedule" ? { intervalSeconds: Number(triggerValue) } : triggerKind === "watch" ? { path: triggerValue } : {};
    try {
      await invoke("save_workflow_trigger", { trigger: { id: null, workflowId: editingId, triggerKind, config, enabled: true } });
      workflowTriggers = await invoke("list_workflow_triggers", { workflowId: editingId });
      notice = "Trigger is active.";
    } catch (reason) { error = message(reason, "Could not save trigger."); }
  }
  async function removeTrigger(id: string) {
    await invoke("delete_workflow_trigger", { id });
    workflowTriggers = workflowTriggers.filter((trigger) => trigger.id !== id);
  }
  async function createRecipe(recipe: typeof starterRecipes[number]) {
    const saved = await invoke<Workflow>("save_workflow", { workflow: {
      id: null, name: recipe.name, description: recipe.description, icon: recipe.icon,
      keywords: ["starter", "recipe"], definition: { version: 1, nodes: recipe.nodes }, enabled: true,
    } });
    await loadWorkflows(); editWorkflow(saved); notice = "Starter recipe added. Replace its placeholders, then save.";
  }
  async function removeWorkflow(workflow: Workflow) {
    await invoke("delete_workflow", { id: workflow.id }); await loadWorkflows(); await refreshLauncher();
  }
  async function runWorkflow(id: string) {
    try { await invoke("run_workflow", { workflowId: id, input: null, triggerKind: "studio" }); await hide(); }
    catch (reason) { error = message(reason, "Could not run workflow."); }
  }
  async function exportWorkflow(id: string) { transferJson = await invoke("export_workflow", { id }); notice = "Portable workflow JSON is ready to copy."; }
  async function importWorkflow() {
    try {
      // An imported workflow always lands with zero capabilities, whatever the
      // file claims. Open it so the user can review the blocks it wants to run
      // before deciding to grant anything.
      const result = await invoke<ImportedWorkflow>("import_workflow", { json: transferJson });
      await loadWorkflows();
      await editWorkflow(result.workflow);
      notice = result.requested.length
        ? `Imported without permissions. It wants to: ${result.dangerous.join("; ")}. Review the blocks, then grant only what you trust.`
        : "Workflow imported.";
    } catch (reason) { error = message(reason, "Could not import workflow."); }
  }
  async function saveCapture() {
    try {
      await invoke("create_capture", { capture: {
        captureType, content: captureText, sourceApp: null, projectId: captureProject || null,
        categoryId: captureCategory || null,
        tags: captureTags.split(",").map((tag) => tag.trim()).filter(Boolean),
      } });
      captureText = ""; captureTags = ""; notice = "Captured without breaking your flow."; await loadCaptures();
    } catch (reason) { error = message(reason, "Could not save capture."); }
  }
  async function createCaptureCategory() {
    try {
      const category = await invoke<CaptureCategory>("create_capture_category", {
        name: newCategoryName,
        color: newCategoryColor,
      });
      await loadCaptureCategories();
      captureCategory = category.id;
      newCategoryName = "";
      showCategoryCreator = false;
      notice = `${category.name} created and selected.`;
    } catch (reason) { error = message(reason, "Could not create category."); }
  }
  async function createCaptureProject() {
    try {
      const project = await invoke<Project>("save_project", { project: {
        id: null,
        name: newCaptureProjectName,
        description: "",
        color: newCaptureProjectColor,
        rootPath: newCaptureProjectPath || null,
        workflowId: null,
      } });
      await loadProjects();
      captureProject = project.id;
      newCaptureProjectName = "";
      newCaptureProjectPath = "";
      showProjectCreator = false;
      notice = `${project.name} created and selected.`;
    } catch (reason) { error = message(reason, "Could not create project."); }
  }
  async function deleteCapture(id: number) { await invoke("delete_capture", { id }); await loadCaptures(); }
  async function saveProject() {
    try {
      await invoke("save_project", { project: {
        id: null, name: projectName, description: "", color: "#78b9e8",
        rootPath: projectPath || null, workflowId: projectWorkflow || null,
      } });
      projectName = ""; projectPath = ""; projectWorkflow = ""; notice = "Project mode created."; await loadProjects();
    } catch (reason) { error = message(reason, "Could not save project."); }
  }
  async function launchProject(project: Project) {
    if (project.workflowId) { await runWorkflow(project.workflowId); return; }
    if (project.rootPath) {
      const saved = await invoke<Workflow>("save_workflow", { workflow: {
        id: null, name: `${project.name} mode`, description: `Open ${project.name}`, icon: "P", keywords: ["project"],
        definition: { version: 1, nodes: [makeNode("open", "Open project", { target: project.rootPath })] }, enabled: true,
      } });
      await invoke("save_project", { project: { ...project, workflowId: saved.id } });
      await runWorkflow(saved.id);
    }
  }
  async function removeProject(id: string) { await invoke("delete_project", { id }); await loadProjects(); }
  async function saveSettings() {
    try {
      await invoke("save_settings", { dailyGoalMin: settings.dailyGoalMin, favoriteThreshold: settings.favoriteThreshold });
      await invoke("set_launcher_shortcut", { shortcut: launcherShortcut });
      notice = "Settings and launcher shortcut saved.";
    }
    catch (reason) { error = message(reason, "Could not save settings."); }
  }
  async function saveSecret() {
    try {
      await invoke("set_secret", { key: secretName, value: secretValue });
      secretValue = ""; notice = `Secret “${secretName}” stored in the operating-system credential vault.`;
    } catch (reason) { error = message(reason, "Could not store secret."); }
  }
  async function selectTheme(theme: Theme) {
    await invoke("set_active_theme", { id: theme.id }); activeTheme = theme; applyTheme(theme); notice = `${theme.name} applied.`;
  }
  async function applyActiveTheme() {
    try { const theme = await invoke<Theme>("get_active_theme"); activeTheme = theme; applyTheme(theme); } catch { /* first migration may still be starting */ }
  }
  function applyTheme(theme: Theme) {
    const tokens = parseJson<Record<string, string>>(theme.tokens, {});
    const root = document.documentElement;
    for (const [key, value] of Object.entries(tokens)) root.style.setProperty(`--${key.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`, value);
  }
  async function installManifest() {
    try {
      await invoke("install_extension_manifest", { manifestJson, developerMode });
      extensions = await invoke("list_extensions"); manifestJson = ""; notice = "Extension manifest installed. Review and grant its permissions before use.";
      await refreshLauncher();
    } catch (reason) { error = message(reason, "Could not install extension."); }
  }
  async function installBundle() {
    try {
      await invoke("install_extension_bundle", { bundlePath: extensionPath, developerMode });
      extensions = await invoke("list_extensions"); extensionPath = ""; notice = "Extension bundle installed. Review and grant its declared permissions.";
      await refreshLauncher();
    } catch (reason) { error = message(reason, "Could not install extension bundle."); }
  }
  async function grantAll(extension: ExtensionRecord) {
    const manifest = parseJson<{ permissions?: string[] }>(extension.manifest, {});
    await invoke("grant_extension_permissions", { id: extension.id, permissions: manifest.permissions ?? [] });
    notice = `Permissions granted to ${extension.name}.`;
  }
  async function removeExtension(id: string) { await invoke("uninstall_extension", { id }); extensions = await invoke("list_extensions"); await refreshLauncher(); }
  async function stopActive() {
    if (workflowRun?.status === "running") await invoke("cancel_workflow");
    else if (routine) await invoke(routine.isTracking ? "stop_learning" : "cancel_routine");
  }
  async function hide() { try { await invoke("hide_overlay"); } catch { /* browser preview */ } }
  const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${(seconds % 60).toString().padStart(2, "0")}`;
  const title = (value: string) => value.replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  const duration = (seconds: number) => { const min = Math.round(seconds / 60); return min >= 60 ? `${Math.floor(min / 60)}h ${min % 60}m` : `${min}m`; };
  const message = (reason: unknown, fallback: string) => typeof reason === "string" ? reason : reason instanceof Error ? reason.message : fallback;
</script>

<div class="overlay" role="dialog" aria-label="Trackit workflow command center">
  <section class:wide={panel === "workflows"} class="card">
    {#if panel}
      <header class="panel-nav">
        <button class="ghost" type="button" onclick={closePanel}>← Command center</button>
        <span>Trackit</span>
      </header>

      {#if panel === "capture"}
        <div class="panel capture-panel">
          <div class="panel-title"><div><p class="eyebrow">INBOX</p><h1>Capture without switching context</h1></div><span class="panel-icon">+</span></div>
          <textarea class="capture-input" bind:value={captureText} placeholder="An idea, link, note, or next move…"></textarea>
          <div class="category-picker">
            <span class="field-label">Project</span>
            <div class="category-chips">
              <button class:active={captureProject === ""} type="button" onclick={() => captureProject = ""}>No project</button>
              {#each projects as project}
                <button
                  class:active={captureProject === project.id}
                  class="category-chip"
                  style={`--category-color: ${project.color}`}
                  type="button"
                  onclick={() => captureProject = project.id}
                ><i></i>{project.name}</button>
              {/each}
              <button class="new-category" type="button" onclick={() => showProjectCreator = !showProjectCreator}>+ New project</button>
            </div>
            {#if showProjectCreator}
              <div class="project-creator">
                <input bind:value={newCaptureProjectName} placeholder="Project name" maxlength="80" onkeydown={(event) => event.key === "Enter" && createCaptureProject()} />
                <input bind:value={newCaptureProjectPath} placeholder="Root folder (optional)" />
                <input class="color-input" bind:value={newCaptureProjectColor} type="color" aria-label="Project color" />
                <button class="primary compact" type="button" disabled={!newCaptureProjectName.trim()} onclick={createCaptureProject}>Create</button>
              </div>
            {/if}
          </div>
          <div class="category-picker">
            <span class="field-label">Category</span>
            <div class="category-chips">
              <button class:active={captureCategory === ""} type="button" onclick={() => captureCategory = ""}>Uncategorized</button>
              {#each captureCategories as category}
                <button
                  class:active={captureCategory === category.id}
                  class="category-chip"
                  style={`--category-color: ${category.color}`}
                  type="button"
                  onclick={() => captureCategory = category.id}
                ><i></i>{category.name}</button>
              {/each}
              <button class="new-category" type="button" onclick={() => showCategoryCreator = !showCategoryCreator}>+ New category</button>
            </div>
            {#if showCategoryCreator}
              <div class="category-creator">
                <input bind:value={newCategoryName} placeholder="Category name" maxlength="40" onkeydown={(event) => event.key === "Enter" && createCaptureCategory()} />
                <input class="color-input" bind:value={newCategoryColor} type="color" aria-label="Category color" />
                <button class="primary compact" type="button" disabled={!newCategoryName.trim()} onclick={createCaptureCategory}>Create</button>
              </div>
            {/if}
          </div>
          <div class="form-row capture-fields">
            <select bind:value={captureType}><option value="text">Text</option><option value="link">Link</option><option value="file">File reference</option></select>
            <input bind:value={captureTags} placeholder="tags, comma separated" />
            <button class="primary" type="button" onclick={saveCapture}>Save capture</button>
          </div>
          <h2>Recent captures</h2>
          <div class="stack">{#each captures.slice(0, 8) as capture}<article class="capture-card"><div class="capture-meta">{#if capture.projectName}<span style={`--meta-color: ${capture.projectColor ?? "#78b9e8"}`}>{capture.projectName}</span>{/if}<span style={`--meta-color: ${capture.categoryColor ?? "#78b9e8"}`}>{capture.categoryName ?? capture.captureType}</span></div><p>{capture.content}</p><button class="icon-button" aria-label="Delete capture" onclick={() => deleteCapture(capture.id)}>×</button></article>{:else}<p class="empty">Your capture inbox is clear.</p>{/each}</div>
        </div>

      {:else if panel === "workflows"}
        <div class="studio">
          <aside class="studio-sidebar">
            <div class="aside-heading"><div><p class="eyebrow">AUTOMATIONS</p><h2>Workflow studio</h2></div><button class="primary compact" onclick={newWorkflow}>New</button></div>
            <div class="workflow-list">{#each workflows as workflow}<button class:active-row={editingId === workflow.id} onclick={() => editWorkflow(workflow)}><span class="mini-icon">{workflow.icon}</span><span><strong>{workflow.name}</strong><small>{workflow.description || "No description"}</small></span></button>{:else}<p class="empty">Create your first workflow.</p>{/each}</div>
            <h3>Starter recipes</h3>
            <div class="recipe-list">{#each starterRecipes as recipe}<button onclick={() => createRecipe(recipe)}><span>{recipe.icon}</span>{recipe.name}<b>+</b></button>{/each}</div>
          </aside>
          <section class="builder">
            {#if editingId !== null}
              <div class="builder-heading">
                <div class="workflow-meta">
                  <input class="icon-input" bind:value={workflowIcon} maxlength="2" aria-label="Workflow icon" />
                  <div><input class="title-input" bind:value={workflowName} placeholder="Untitled workflow" /><input class="description-input" bind:value={workflowDescription} placeholder="What does this workflow accomplish?" /></div>
                </div>
                <div class="button-row"><button class="secondary" onclick={() => runWorkflow(editingId || "")} disabled={!editingId}>Run</button><button class="primary" onclick={saveWorkflow}>Save workflow</button></div>
              </div>
              <div class="workflow-options"><input bind:value={workflowKeywords} placeholder="Keywords: edit, youtube, launch" /><input bind:value={workflowShortcut} placeholder="Shortcut, e.g. Ctrl+Alt+E" /><input class="context-input" bind:value={workflowContexts} placeholder="Only in apps: Code, Premiere, OBS" /></div>
              {#if requestedCapabilities.length}
                <div class="grant-editor">
                  <span>Permissions</span>
                  <p class="grant-note">This workflow contains blocks that need your permission. Nothing runs until you allow it.</p>
                  <div class="grant-list">
                    {#each requestedCapabilities as capability}
                      <label class:granted={workflowGrants.includes(capability)}>
                        <input
                          type="checkbox"
                          checked={workflowGrants.includes(capability)}
                          disabled={!editingId}
                          onchange={() => toggleGrant(capability)}
                        />
                        <span><strong>{capability}</strong><small>{CAPABILITY_COPY[capability] ?? capability}</small></span>
                      </label>
                    {/each}
                  </div>
                  {#if !editingId}<p class="grant-note">Save the workflow first to grant permissions.</p>{/if}
                </div>
              {/if}
              <div class="trigger-editor">
                <span>Triggers</span>
                <select bind:value={triggerKind}><option value="schedule">Every N seconds</option><option value="watch">Watched folder</option><option value="deep-link">Deep link</option></select>
                {#if triggerKind !== "deep-link"}<input bind:value={triggerValue} placeholder={triggerKind === "schedule" ? "300 (minimum 60)" : "Folder path"} />{:else}<code>{editingId ? `trackit://workflow/${editingId}` : "Save to create link"}</code>{/if}
                <button class="secondary" onclick={saveTrigger}>Add</button>
                <div class="trigger-list">{#each workflowTriggers as trigger}<button title={trigger.lastError ?? ""} onclick={() => removeTrigger(trigger.id)}>{trigger.triggerKind} · {trigger.config} <b>×</b></button>{/each}</div>
              </div>
              <div class="flow">
                {#each workflowNodes as node, index (node.id)}
                  <article class="flow-node">
                    <div class="connector"></div>
                    <span class="node-icon">{blocks.find((block) => block.kind === node.kind)?.icon ?? "›"}</span>
                    <div class="node-content">
                      <div class="node-heading"><input value={node.label} onchange={(event) => updateNodeLabel(index, event.currentTarget.value)} /><code>{node.kind}</code></div>
                      {#if node.kind === "open"}
                        <div class="node-path-tools">
                          <button class="secondary" type="button" onclick={() => selectNodePath(index, "target", false)}>Choose app / file</button>
                          <button class="secondary" type="button" onclick={() => selectNodePath(index, "target", true)}>Choose folder</button>
                          <small>{String(node.config.target || "No target selected")}</small>
                        </div>
                      {:else if node.kind === "process"}
                        <div class="node-path-tools">
                          <button class="secondary" type="button" onclick={() => selectNodePath(index, "executable", false)}>Choose app / executable</button>
                          <button class="secondary" type="button" onclick={() => selectNodePath(index, "cwd", true)}>Choose working folder</button>
                          <small>{String(node.config.executable || "No executable selected")}</small>
                        </div>
                      {:else if node.kind === "shell"}
                        <div class="node-path-tools">
                          <button class="secondary" type="button" onclick={() => selectNodePath(index, "cwd", true)}>Choose working folder</button>
                          <small>{String(node.config.cwd || "No working folder selected")}</small>
                        </div>
                      {/if}
                      <textarea class="config-editor" spellcheck="false" value={JSON.stringify(node.config, null, 2)} onblur={(event) => updateNodeConfig(index, event.currentTarget.value)}></textarea>
                      <label><input type="checkbox" checked={node.continueOnError} onchange={(event) => workflowNodes = workflowNodes.map((item, current) => current === index ? { ...item, continueOnError: event.currentTarget.checked } : item)} /> Continue if this block fails</label>
                    </div>
                    <div class="node-actions"><button onclick={() => moveNode(index, -1)} disabled={index === 0}>↑</button><button onclick={() => moveNode(index, 1)} disabled={index === workflowNodes.length - 1}>↓</button><button onclick={() => removeNode(index)}>×</button></div>
                  </article>
                {/each}
                <button class="add-block" onclick={() => addBlockOpen = !addBlockOpen}>+ Add action block</button>
                {#if addBlockOpen}<div class="block-library">{#each blocks as block}<button onclick={() => addBlock(block)}><span>{block.icon}</span><strong>{block.label}</strong><small>{block.kind}</small></button>{/each}</div>{/if}
              </div>
              <details class="transfer"><summary>Import / export</summary><textarea bind:value={transferJson} placeholder="Portable workflow JSON"></textarea><div class="button-row"><button class="secondary" onclick={() => editingId && exportWorkflow(editingId)}>Export current</button><button class="secondary" onclick={importWorkflow}>Import as copy</button>{#if editingId}<button class="danger" onclick={() => removeWorkflow(workflows.find((item) => item.id === editingId)!)}>Delete workflow</button>{/if}</div></details>
            {:else}
              <div class="studio-empty"><span>⌘</span><h1>Build your creative command center</h1><p>Choose a workflow, begin from a polished recipe, or create one from scratch.</p><button class="primary" onclick={newWorkflow}>Create workflow</button></div>
            {/if}
          </section>
        </div>

      {:else if panel === "projects"}
        <div class="panel">
          <div class="panel-title"><div><p class="eyebrow">CONTEXTS</p><h1>Project modes</h1><p>One command opens the working context, not just one app.</p></div><span class="panel-icon">P</span></div>
          <div class="project-form"><input bind:value={projectName} placeholder="Project name" /><input bind:value={projectPath} placeholder="Root folder or project file" /><select bind:value={projectWorkflow}><option value="">Open the root path only</option>{#each workflows as workflow}<option value={workflow.id}>Run: {workflow.name}</option>{/each}</select><button class="primary" onclick={saveProject}>Create mode</button></div>
          <div class="project-grid">{#each projects as project}<article style={`--project:${project.color}`}><span class="project-dot"></span><div><h3>{project.name}</h3><p>{project.description || project.rootPath || "Workflow-backed project"}</p></div><div class="button-row"><button class="secondary" onclick={() => launchProject(project)}>Launch</button><button class="icon-button" onclick={() => removeProject(project.id)}>×</button></div></article>{:else}<p class="empty">No project modes yet.</p>{/each}</div>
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
          <div class="stack">{#each extensions as extension}<article class="extension-card"><span class="mini-icon">E</span><div><strong>{extension.name} <small>v{extension.version}</small></strong><p>{parseJson<{ permissions?: string[] }>(extension.manifest, {}).permissions?.join(" · ") || "No elevated permissions"}</p></div><button class="secondary" onclick={() => grantAll(extension)}>Grant declared</button><button class="icon-button" onclick={() => removeExtension(extension.id)}>×</button></article>{:else}<p class="empty">No local extensions installed.</p>{/each}</div>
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
        <div class="option-list">{#each pickerOptions as option}<button onclick={() => beginRoutine(option.value)}><strong>{option.primary}</strong><small>{option.secondary}</small><span>↵</span></button>{/each}</div>
        {#if error}<p class="error">{error}</p>{/if}
      </div>

    {:else}
      <header class="search-bar">
        <span class="mark">T</span>
        <input bind:this={searchEl} bind:value={query} oninput={() => selectedIndex = 0} placeholder="What do you want to make happen?" autocomplete="off" spellcheck="false" />
        <kbd>Esc</kbd>
      </header>
      {#if workflowRun || routine}
        <button class="active-work" onclick={stopActive}>
          <span class="pulse"></span>
          <span><strong>{workflowRun?.workflowName ?? title(routine?.routineType ?? "")}</strong><small>{workflowRun?.currentStep ?? title(routine?.phaseType ?? "")}</small></span>
          <span>{workflowRun ? `${workflowRun.currentIndex + 1}/${workflowRun.stepCount}` : clock(routine?.isTracking ? routine.elapsedSec : routine?.remainingSec ?? 0)} · stop</span>
        </button>
      {/if}
      <div class="command-list" role="listbox">
        {#each filtered as command, index (command.id)}
          {#if index === 0 || command.category !== filtered[index - 1]?.category}<div class="group-label">{command.category}</div>{/if}
          <button class:selected={selectedIndex === index} role="option" aria-selected={selectedIndex === index} onmouseenter={() => selectedIndex = index} onclick={() => runCommand(command)}>
            <span class="command-icon">{command.icon}</span>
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
