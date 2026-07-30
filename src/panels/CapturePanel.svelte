<!--
  Capture inbox: jot an idea, tag it to a project and category, review recent ones.

  Owns its own form state and loads its own data, so App.svelte no longer carries
  ten variables and four handlers that only this panel uses. It reports outcomes
  upward through `onNotice`/`onError` rather than reaching into shared state.
-->
<script lang="ts">
  import { onMount } from "svelte";
  import { ipc, isTauri } from "../lib/ipc";
  import type { Capture, CaptureCategory, Project } from "../lib/types";

  interface Props {
    onNotice: (message: string) => void;
    onError: (reason: unknown, fallback: string) => void;
  }
  let { onNotice, onError }: Props = $props();

  let projects = $state<Project[]>([]);
  let categories = $state<CaptureCategory[]>([]);
  let captures = $state<Capture[]>([]);

  let content = $state("");
  let captureType = $state("text");
  let projectId = $state("");
  let categoryId = $state("");
  let tags = $state("");

  let showProjectCreator = $state(false);
  let newProjectName = $state("");
  let newProjectPath = $state("");
  let newProjectColor = $state("#78b9e8");
  let showCategoryCreator = $state(false);
  let newCategoryName = $state("");
  let newCategoryColor = $state("#78b9e8");

  let contentEl = $state<HTMLTextAreaElement>();

  onMount(async () => {
    // Focus straight away: the whole point of this panel is capturing a thought
    // before it evaporates.
    contentEl?.focus();
    if (!isTauri) return;
    try {
      [projects, captures, categories] = await Promise.all([
        ipc.listProjects(),
        ipc.listCaptures(50),
        ipc.listCaptureCategories(),
      ]);
    } catch (reason) {
      onError(reason, "Could not load the capture inbox.");
    }
  });

  async function save() {
    try {
      await ipc.createCapture({
        captureType,
        content,
        sourceApp: null,
        projectId: projectId || null,
        categoryId: categoryId || null,
        tags: tags.split(",").map((tag) => tag.trim()).filter(Boolean),
      });
      content = "";
      tags = "";
      captures = await ipc.listCaptures(50);
      onNotice("Captured without breaking your flow.");
      contentEl?.focus();
    } catch (reason) {
      onError(reason, "Could not save capture.");
    }
  }

  async function remove(id: number) {
    try {
      await ipc.deleteCapture(id);
      captures = await ipc.listCaptures(50);
    } catch (reason) {
      onError(reason, "Could not delete capture.");
    }
  }

  async function createProject() {
    try {
      const project = await ipc.saveProject({
        id: null,
        name: newProjectName,
        description: "",
        color: newProjectColor,
        rootPath: newProjectPath || null,
        workflowId: null,
      });
      projects = await ipc.listProjects();
      projectId = project.id;
      newProjectName = "";
      newProjectPath = "";
      showProjectCreator = false;
      onNotice(`${project.name} created and selected.`);
    } catch (reason) {
      onError(reason, "Could not create project.");
    }
  }

  async function createCategory() {
    try {
      const category = await ipc.createCaptureCategory(newCategoryName, newCategoryColor);
      categories = await ipc.listCaptureCategories();
      categoryId = category.id;
      newCategoryName = "";
      showCategoryCreator = false;
      onNotice(`${category.name} created and selected.`);
    } catch (reason) {
      onError(reason, "Could not create category.");
    }
  }
</script>

<div class="panel capture-panel">
  <div class="panel-title">
    <div><p class="eyebrow">INBOX</p><h1>Capture without switching context</h1></div>
    <span class="panel-icon" aria-hidden="true">+</span>
  </div>

  <textarea
    class="capture-input"
    bind:this={contentEl}
    bind:value={content}
    aria-label="What you want to capture"
    placeholder="An idea, link, note, or next move…"
  ></textarea>

  <div class="category-picker">
    <span class="field-label" id="capture-project-label">Project</span>
    <div class="category-chips" role="group" aria-labelledby="capture-project-label">
      <button class:active={projectId === ""} type="button" aria-pressed={projectId === ""} onclick={() => projectId = ""}>No project</button>
      {#each projects as project}
        <button
          class:active={projectId === project.id}
          class="category-chip"
          style={`--category-color: ${project.color}`}
          type="button"
          aria-pressed={projectId === project.id}
          onclick={() => projectId = project.id}
        ><i aria-hidden="true"></i>{project.name}</button>
      {/each}
      <button class="new-category" type="button" aria-expanded={showProjectCreator} onclick={() => showProjectCreator = !showProjectCreator}>+ New project</button>
    </div>
    {#if showProjectCreator}
      <div class="project-creator">
        <input bind:value={newProjectName} placeholder="Project name" aria-label="New project name" maxlength="80" onkeydown={(event) => event.key === "Enter" && createProject()} />
        <input bind:value={newProjectPath} placeholder="Root folder (optional)" aria-label="Project root folder" />
        <input class="color-input" bind:value={newProjectColor} type="color" aria-label="Project color" />
        <button class="primary compact" type="button" disabled={!newProjectName.trim()} onclick={createProject}>Create</button>
      </div>
    {/if}
  </div>

  <div class="category-picker">
    <span class="field-label" id="capture-category-label">Category</span>
    <div class="category-chips" role="group" aria-labelledby="capture-category-label">
      <button class:active={categoryId === ""} type="button" aria-pressed={categoryId === ""} onclick={() => categoryId = ""}>Uncategorized</button>
      {#each categories as category}
        <button
          class:active={categoryId === category.id}
          class="category-chip"
          style={`--category-color: ${category.color}`}
          type="button"
          aria-pressed={categoryId === category.id}
          onclick={() => categoryId = category.id}
        ><i aria-hidden="true"></i>{category.name}</button>
      {/each}
      <button class="new-category" type="button" aria-expanded={showCategoryCreator} onclick={() => showCategoryCreator = !showCategoryCreator}>+ New category</button>
    </div>
    {#if showCategoryCreator}
      <div class="category-creator">
        <input bind:value={newCategoryName} placeholder="Category name" aria-label="New category name" maxlength="40" onkeydown={(event) => event.key === "Enter" && createCategory()} />
        <input class="color-input" bind:value={newCategoryColor} type="color" aria-label="Category color" />
        <button class="primary compact" type="button" disabled={!newCategoryName.trim()} onclick={createCategory}>Create</button>
      </div>
    {/if}
  </div>

  <div class="form-row capture-fields">
    <select bind:value={captureType} aria-label="Capture type">
      <option value="text">Text</option>
      <option value="link">Link</option>
      <option value="file">File reference</option>
    </select>
    <input bind:value={tags} placeholder="tags, comma separated" aria-label="Tags" />
    <button class="primary" type="button" disabled={!content.trim()} onclick={save}>Save capture</button>
  </div>

  <h2>Recent captures</h2>
  <div class="stack">
    {#each captures.slice(0, 8) as capture}
      <article class="capture-card">
        <div class="capture-meta">
          {#if capture.projectName}<span style={`--meta-color: ${capture.projectColor ?? "#78b9e8"}`}>{capture.projectName}</span>{/if}
          <span style={`--meta-color: ${capture.categoryColor ?? "#78b9e8"}`}>{capture.categoryName ?? capture.captureType}</span>
        </div>
        <p>{capture.content}</p>
        <button type="button" class="icon-button" aria-label="Delete capture" onclick={() => remove(capture.id)}><span aria-hidden="true">×</span></button>
      </article>
    {:else}
      <p class="empty">Your capture inbox is clear.</p>
    {/each}
  </div>
</div>
