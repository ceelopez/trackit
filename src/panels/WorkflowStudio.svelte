<!--
  Workflow studio: the two-pane authoring surface — workflow list and starter
  recipes on the left, node editor plus permissions, triggers, and import/export
  on the right.

  This was the largest single slice of App.svelte: ~90 lines of markup, twelve
  pieces of form state, and thirteen handlers that nothing else used.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { ipc, isTauri } from "../lib/ipc";
  import { parseJson } from "../lib/platform";
  import { BLOCKS, STARTER_RECIPES, makeNode, type BlockTemplate, type Recipe } from "../lib/blocks";
  import { CAPABILITY_BY_KIND, CAPABILITY_COPY } from "../lib/capabilities";
  import type { LauncherCommand, Workflow, WorkflowCapability, WorkflowDefinition, WorkflowNode, WorkflowTrigger } from "../lib/types";

  interface Props {
    /** Launcher commands, used to recover a workflow's saved context rule. */
    commands: LauncherCommand[];
    onNotice: (message: string) => void;
    onError: (reason: unknown, fallback: string) => void;
    /** Re-read the launcher after a change that adds or renames a command. */
    onLauncherChanged: () => Promise<void>;
    /** Run a workflow and dismiss the overlay. */
    onRun: (id: string) => Promise<void>;
  }
  let { commands, onNotice, onError, onLauncherChanged, onRun }: Props = $props();

  let workflows = $state<Workflow[]>([]);
  /** `null` shows the empty state, `""` is a new unsaved workflow, else an id. */
  let editingId = $state<string | null>(null);
  let name = $state("");
  let description = $state("");
  let icon = $state("W");
  let keywords = $state("");
  let shortcut = $state("");
  let contexts = $state("");
  let nodes = $state<WorkflowNode[]>([]);
  let triggers = $state<WorkflowTrigger[]>([]);
  let grants = $state<WorkflowCapability[]>([]);
  let triggerKind = $state("schedule");
  let triggerValue = $state("300");
  let addBlockOpen = $state(false);
  let transferJson = $state("");

  /** Capabilities the current blocks would need in order to run. */
  let requested = $derived([
    ...new Set(
      nodes
        .map((node) => CAPABILITY_BY_KIND[node.kind])
        .filter((capability): capability is WorkflowCapability => Boolean(capability)),
    ),
  ]);

  onMount(async () => {
    if (!isTauri) return;
    try {
      workflows = await ipc.listWorkflows();
    } catch (reason) {
      onError(reason, "Could not load workflows.");
    }
  });

  async function reload() {
    workflows = await ipc.listWorkflows();
  }

  function startNew() {
    editingId = "";
    name = "";
    description = "";
    icon = "W";
    keywords = "";
    shortcut = "";
    contexts = "";
    nodes = [];
    triggers = [];
    grants = [];
    transferJson = "";
  }

  async function edit(workflow: Workflow) {
    const definition = parseJson<WorkflowDefinition>(workflow.definition, { version: 1, nodes: [] });
    editingId = workflow.id;
    name = workflow.name;
    description = workflow.description;
    icon = workflow.icon;
    keywords = parseJson<string[]>(workflow.keywords, []).join(", ");
    nodes = definition.nodes;
    shortcut = "";
    const command = commands.find((item) => item.id === `workflow.${workflow.id}`);
    contexts = parseJson<Array<{ apps?: string[] }>>(command?.contextRule ?? "[]", [])[0]?.apps?.join(", ") ?? "";
    try {
      [triggers, grants] = await Promise.all([
        ipc.listWorkflowTriggers(workflow.id),
        ipc.listWorkflowGrants(workflow.id),
      ]);
    } catch (reason) {
      onError(reason, "Could not load workflow settings.");
    }
  }

  /**
   * Grants are authorization for shell, process, and network access, so this is
   * only ever reached by a direct click — never inferred from a file or a default.
   */
  async function toggleGrant(capability: WorkflowCapability) {
    if (!editingId) {
      onError(null, "Save the workflow before granting it capabilities.");
      return;
    }
    const next = grants.includes(capability)
      ? grants.filter((held) => held !== capability)
      : [...grants, capability];
    try {
      grants = await ipc.setWorkflowGrants(editingId, next);
      onNotice(next.includes(capability) ? `Granted: ${CAPABILITY_COPY[capability]}.` : "Capability revoked.");
    } catch (reason) {
      onError(reason, "Could not change capabilities.");
    }
  }

  function addBlock(template: BlockTemplate) {
    nodes = [...nodes, makeNode(template.kind, template.label, structuredClone(template.config))];
    addBlockOpen = false;
  }

  function moveNode(index: number, direction: -1 | 1) {
    const target = index + direction;
    if (target < 0 || target >= nodes.length) return;
    const next = [...nodes];
    [next[index], next[target]] = [next[target], next[index]];
    nodes = next;
  }

  const removeNode = (index: number) => { nodes = nodes.filter((_, current) => current !== index); };

  function patchNode(index: number, patch: Partial<WorkflowNode>) {
    nodes = nodes.map((node, current) => (current === index ? { ...node, ...patch } : node));
  }

  function updateNodeConfig(index: number, value: string) {
    try {
      patchNode(index, { config: JSON.parse(value) });
    } catch {
      onError(null, "Block configuration must be valid JSON.");
    }
  }

  async function selectNodePath(index: number, field: "target" | "executable" | "cwd", directory: boolean) {
    try {
      const current = nodes[index]?.config[field];
      const selected = await open({
        title: directory ? "Choose a folder" : "Choose an app or file",
        directory,
        multiple: false,
        defaultPath: typeof current === "string" && current ? current : undefined,
      });
      if (typeof selected !== "string") return;
      patchNode(index, { config: { ...nodes[index].config, [field]: selected } });
    } catch (reason) {
      onError(reason, "Could not open the system picker.");
    }
  }

  async function save() {
    if (!name.trim()) {
      onError(null, "Give the workflow a name.");
      return;
    }
    try {
      const saved = await ipc.saveWorkflow({
        id: editingId || null,
        name,
        description,
        icon: icon || "W",
        keywords: keywords.split(",").map((item) => item.trim()).filter(Boolean),
        definition: { version: 1, nodes },
        enabled: true,
      });
      editingId = saved.id;
      if (shortcut.trim()) await ipc.saveCommandShortcut(`workflow.${saved.id}`, shortcut.trim());
      await ipc.saveCommandContext(`workflow.${saved.id}`, contexts.split(",").map((app) => app.trim()).filter(Boolean));
      onNotice("Workflow saved and available in the launcher.");
      await reload();
      await onLauncherChanged();
    } catch (reason) {
      onError(reason, "Could not save workflow.");
    }
  }

  async function createRecipe(recipe: Recipe) {
    try {
      const saved = await ipc.saveWorkflow({
        id: null,
        name: recipe.name,
        description: recipe.description,
        icon: recipe.icon,
        keywords: ["starter", "recipe"],
        definition: { version: 1, nodes: recipe.nodes() },
        enabled: true,
      });
      await reload();
      await edit(saved);
      onNotice("Starter recipe added. Replace its placeholders, then save.");
    } catch (reason) {
      onError(reason, "Could not add the starter recipe.");
    }
  }

  async function remove(id: string) {
    try {
      await ipc.deleteWorkflow(id);
      if (editingId === id) editingId = null;
      await reload();
      await onLauncherChanged();
    } catch (reason) {
      onError(reason, "Could not delete workflow.");
    }
  }

  async function saveTrigger() {
    if (!editingId) {
      onError(null, "Save the workflow before adding an automatic trigger.");
      return;
    }
    const config = triggerKind === "schedule"
      ? { intervalSeconds: Number(triggerValue) }
      : triggerKind === "watch"
        ? { path: triggerValue }
        : {};
    try {
      await ipc.saveWorkflowTrigger({ id: null, workflowId: editingId, triggerKind, config, enabled: true });
      triggers = await ipc.listWorkflowTriggers(editingId);
      onNotice("Trigger is active.");
    } catch (reason) {
      onError(reason, "Could not save trigger.");
    }
  }

  async function removeTrigger(id: string) {
    try {
      await ipc.deleteWorkflowTrigger(id);
      triggers = triggers.filter((trigger) => trigger.id !== id);
    } catch (reason) {
      onError(reason, "Could not remove trigger.");
    }
  }

  async function exportCurrent() {
    if (!editingId) return;
    try {
      transferJson = await ipc.exportWorkflow(editingId);
      onNotice("Portable workflow JSON is ready to copy.");
    } catch (reason) {
      onError(reason, "Could not export workflow.");
    }
  }

  async function importCopy() {
    try {
      // The import arrives with no granted capabilities whatever the file claims,
      // so open it and tell the user what it wants before they decide.
      const result = await ipc.importWorkflow(transferJson);
      await reload();
      await edit(result.workflow);
      onNotice(
        result.requested.length
          ? `Imported without permissions. It wants to: ${result.dangerous.join("; ")}. Review the blocks, then grant only what you trust.`
          : "Workflow imported.",
      );
    } catch (reason) {
      onError(reason, "Could not import workflow.");
    }
  }
</script>

<div class="studio">
  <aside class="studio-sidebar">
    <div class="aside-heading">
      <div><p class="eyebrow">AUTOMATIONS</p><h2>Workflow studio</h2></div>
      <button class="primary compact" type="button" onclick={startNew}>New</button>
    </div>
    <div class="workflow-list">
      {#each workflows as workflow}
        <button type="button" class:active-row={editingId === workflow.id} onclick={() => edit(workflow)}>
          <span class="mini-icon" aria-hidden="true">{workflow.icon}</span>
          <span><strong>{workflow.name}</strong><small>{workflow.description || "No description"}</small></span>
        </button>
      {:else}
        <p class="empty">Create your first workflow.</p>
      {/each}
    </div>
    <h3>Starter recipes</h3>
    <div class="recipe-list">
      {#each STARTER_RECIPES as recipe}
        <button type="button" onclick={() => createRecipe(recipe)}>
          <span aria-hidden="true">{recipe.icon}</span>{recipe.name}<b aria-hidden="true">+</b>
        </button>
      {/each}
    </div>
  </aside>

  <section class="builder">
    {#if editingId !== null}
      <div class="builder-heading">
        <div class="workflow-meta">
          <input class="icon-input" bind:value={icon} maxlength="2" aria-label="Workflow icon" />
          <div>
            <input class="title-input" bind:value={name} placeholder="Untitled workflow" aria-label="Workflow name" />
            <input class="description-input" bind:value={description} placeholder="What does this workflow accomplish?" aria-label="Workflow description" />
          </div>
        </div>
        <div class="button-row">
          <button class="secondary" type="button" onclick={() => editingId && onRun(editingId)} disabled={!editingId}>Run</button>
          <button class="primary" type="button" onclick={save}>Save workflow</button>
        </div>
      </div>

      <div class="workflow-options">
        <input bind:value={keywords} placeholder="Keywords: edit, youtube, launch" aria-label="Search keywords" />
        <input bind:value={shortcut} placeholder="Shortcut, e.g. Ctrl+Alt+E" aria-label="Keyboard shortcut" />
        <input class="context-input" bind:value={contexts} placeholder="Only in apps: Code, Premiere, OBS" aria-label="Limit to these apps" />
      </div>

      {#if requested.length}
        <div class="grant-editor">
          <span>Permissions</span>
          <p class="grant-note">This workflow contains blocks that need your permission. Nothing runs until you allow it.</p>
          <div class="grant-list">
            {#each requested as capability}
              <label class:granted={grants.includes(capability)}>
                <input
                  type="checkbox"
                  checked={grants.includes(capability)}
                  disabled={!editingId}
                  onchange={() => toggleGrant(capability)}
                />
                <span><strong>{capability}</strong><small>{CAPABILITY_COPY[capability]}</small></span>
              </label>
            {/each}
          </div>
          {#if !editingId}<p class="grant-note">Save the workflow first to grant permissions.</p>{/if}
        </div>
      {/if}

      <div class="trigger-editor">
        <span>Triggers</span>
        <select bind:value={triggerKind} aria-label="Trigger type">
          <option value="schedule">Every N seconds</option>
          <option value="watch">Watched folder</option>
          <option value="deep-link">Deep link</option>
        </select>
        {#if triggerKind !== "deep-link"}
          <input bind:value={triggerValue} aria-label="Trigger value" placeholder={triggerKind === "schedule" ? "300 (minimum 60)" : "Folder path"} />
        {:else}
          <code>{editingId ? `trackit://workflow/${editingId}` : "Save to create link"}</code>
        {/if}
        <button class="secondary" type="button" onclick={saveTrigger}>Add</button>
        <div class="trigger-list">
          {#each triggers as trigger}
            <button type="button" title={trigger.lastError ?? ""} aria-label={`Remove ${trigger.triggerKind} trigger`} onclick={() => removeTrigger(trigger.id)}>
              {trigger.triggerKind} · {trigger.config} <b aria-hidden="true">×</b>
            </button>
          {/each}
        </div>
      </div>

      <div class="flow">
        {#each nodes as node, index (node.id)}
          <article class="flow-node">
            <div class="connector" aria-hidden="true"></div>
            <span class="node-icon" aria-hidden="true">{BLOCKS.find((block) => block.kind === node.kind)?.icon ?? "›"}</span>
            <div class="node-content">
              <div class="node-heading">
                <input value={node.label} aria-label="Block label" onchange={(event) => patchNode(index, { label: event.currentTarget.value })} />
                <code>{node.kind}</code>
              </div>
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
              <textarea
                class="config-editor"
                spellcheck="false"
                aria-label={`${node.label || node.kind} configuration, JSON`}
                value={JSON.stringify(node.config, null, 2)}
                onblur={(event) => updateNodeConfig(index, event.currentTarget.value)}
              ></textarea>
              <label>
                <input type="checkbox" checked={node.continueOnError} onchange={(event) => patchNode(index, { continueOnError: event.currentTarget.checked })} />
                Continue if this block fails
              </label>
            </div>
            <div class="node-actions">
              <button type="button" aria-label={`Move ${node.label || node.kind} earlier`} onclick={() => moveNode(index, -1)} disabled={index === 0}><span aria-hidden="true">↑</span></button>
              <button type="button" aria-label={`Move ${node.label || node.kind} later`} onclick={() => moveNode(index, 1)} disabled={index === nodes.length - 1}><span aria-hidden="true">↓</span></button>
              <button type="button" aria-label={`Remove ${node.label || node.kind}`} onclick={() => removeNode(index)}><span aria-hidden="true">×</span></button>
            </div>
          </article>
        {/each}
        <button class="add-block" type="button" aria-expanded={addBlockOpen} onclick={() => addBlockOpen = !addBlockOpen}>+ Add action block</button>
        {#if addBlockOpen}
          <div class="block-library">
            {#each BLOCKS as block}
              <button type="button" onclick={() => addBlock(block)}>
                <span aria-hidden="true">{block.icon}</span><strong>{block.label}</strong><small>{block.kind}</small>
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <details class="transfer">
        <summary>Import / export</summary>
        <textarea bind:value={transferJson} aria-label="Portable workflow JSON" placeholder="Portable workflow JSON"></textarea>
        <div class="button-row">
          <button class="secondary" type="button" onclick={exportCurrent}>Export current</button>
          <button class="secondary" type="button" onclick={importCopy}>Import as copy</button>
          {#if editingId}<button class="danger" type="button" onclick={() => remove(editingId!)}>Delete workflow</button>{/if}
        </div>
      </details>
    {:else}
      <div class="studio-empty">
        <span aria-hidden="true">⌘</span>
        <h1>Build your creative command center</h1>
        <p>Choose a workflow, begin from a polished recipe, or create one from scratch.</p>
        <button class="primary" type="button" onclick={startNew}>Create workflow</button>
      </div>
    {/if}
  </section>
</div>
