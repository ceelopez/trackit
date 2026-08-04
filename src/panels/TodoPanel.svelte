<script lang="ts">
  import { onMount } from "svelte";
  import { ipc, isTauri } from "../lib/ipc";
  import type { Project, Todo, TodoCategory } from "../lib/types";

  interface Props {
    onNotice: (message: string) => void;
    onError: (reason: unknown, fallback: string) => void;
    onChanged?: () => void;
  }
  let { onNotice, onError, onChanged = () => {} }: Props = $props();

  let projects = $state<Project[]>([]);
  let categories = $state<TodoCategory[]>([]);
  let todos = $state<Todo[]>([]);
  let content = $state("");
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
    contentEl?.focus();
    if (!isTauri) return;
    try {
      [projects, todos, categories] = await Promise.all([
        ipc.listProjects(),
        ipc.listTodos(200, true),
        ipc.listTodoCategories(),
      ]);
    } catch (reason) {
      onError(reason, "Could not load the todo list.");
    }
  });

  async function reload() {
    todos = await ipc.listTodos(200, true);
    onChanged();
  }

  async function save() {
    try {
      await ipc.createTodo({
        todoType: "todo",
        content,
        sourceApp: null,
        projectId: projectId || null,
        categoryId: categoryId || null,
        tags: tags.split(",").map((tag) => tag.trim()).filter(Boolean),
      });
      content = "";
      tags = "";
      await reload();
      onNotice("Todo added.");
      contentEl?.focus();
    } catch (reason) {
      onError(reason, "Could not add todo.");
    }
  }

  async function toggle(todo: Todo) {
    try {
      await ipc.setTodoCompleted(todo.id, !todo.completedAt);
      await reload();
    } catch (reason) {
      onError(reason, "Could not update todo.");
    }
  }

  async function remove(id: number) {
    try {
      await ipc.deleteTodo(id);
      await reload();
    } catch (reason) {
      onError(reason, "Could not delete todo.");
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
      const category = await ipc.createTodoCategory(newCategoryName, newCategoryColor);
      categories = await ipc.listTodoCategories();
      categoryId = category.id;
      newCategoryName = "";
      showCategoryCreator = false;
      onNotice(`${category.name} created and selected.`);
    } catch (reason) {
      onError(reason, "Could not create category.");
    }
  }
</script>

<div class="panel todo-panel">
  <div class="panel-title">
    <div><p class="eyebrow">TASKS</p><h1>Todo list</h1><p>Capture the next move, then finish it.</p></div>
    <span class="panel-icon" aria-hidden="true">✓</span>
  </div>

  <textarea
    class="todo-input"
    bind:this={contentEl}
    bind:value={content}
    aria-label="New todo"
    placeholder="What needs to get done?"
    onkeydown={(event) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "Enter") save();
    }}
  ></textarea>

  <div class="category-picker">
    <span class="field-label" id="todo-project-label">Project</span>
    <div class="category-chips" role="group" aria-labelledby="todo-project-label">
      <button class:active={projectId === ""} type="button" aria-pressed={projectId === ""} onclick={() => projectId = ""}>No project</button>
      {#each projects as project}
        <button class:active={projectId === project.id} class="category-chip" style={`--category-color:${project.color}`} type="button" aria-pressed={projectId === project.id} onclick={() => projectId = project.id}><i aria-hidden="true"></i>{project.name}</button>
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
    <span class="field-label" id="todo-category-label">Category</span>
    <div class="category-chips" role="group" aria-labelledby="todo-category-label">
      <button class:active={categoryId === ""} type="button" aria-pressed={categoryId === ""} onclick={() => categoryId = ""}>Uncategorized</button>
      {#each categories as category}
        <button class:active={categoryId === category.id} class="category-chip" style={`--category-color:${category.color}`} type="button" aria-pressed={categoryId === category.id} onclick={() => categoryId = category.id}><i aria-hidden="true"></i>{category.name}</button>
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

  <div class="form-row todo-fields">
    <input bind:value={tags} placeholder="tags, comma separated" aria-label="Tags" />
    <button class="primary" type="button" disabled={!content.trim()} onclick={save}>Add todo</button>
  </div>

  <div class="todo-heading"><h2>Tasks</h2><small>{todos.filter((todo) => !todo.completedAt).length} open · {todos.filter((todo) => todo.completedAt).length} done</small></div>
  <div class="todo-stack">
    {#each todos as todo (todo.id)}
      <article class:completed={Boolean(todo.completedAt)} class="todo-card">
        <button class="todo-check" type="button" aria-label={todo.completedAt ? "Mark todo incomplete" : "Complete todo"} aria-pressed={Boolean(todo.completedAt)} onclick={() => toggle(todo)}>{todo.completedAt ? "✓" : ""}</button>
        <div class="todo-copy">
          <p>{todo.content}</p>
          <div class="todo-meta">
            {#if todo.projectName}<span style={`--meta-color:${todo.projectColor ?? "#78b9e8"}`}>{todo.projectName}</span>{/if}
            {#if todo.categoryName}<span style={`--meta-color:${todo.categoryColor ?? "#78b9e8"}`}>{todo.categoryName}</span>{/if}
          </div>
        </div>
        <button type="button" class="icon-button" aria-label="Delete todo" onclick={() => remove(todo.id)}><span aria-hidden="true">×</span></button>
      </article>
    {:else}
      <p class="empty">Nothing pending. Enjoy the clear runway.</p>
    {/each}
  </div>
</div>
