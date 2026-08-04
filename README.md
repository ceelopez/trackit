# Trackit

Trackit is a quiet, local-first command center for focus, todos, and project
access.

Press one global shortcut to:

- Start Focus, Learning, Relax, Meditation, or a simple Timer
- Add and complete todos without changing context
- Organize tasks by project, category, and tags
- Open frequently used project folders or project files
- Review focus time, completed tasks, and recent sessions
- Personalize the launcher with a global shortcut and token-based themes

All core data is stored locally in SQLite. Trackit works offline and does not
require an account.

## Development

Requirements:

- Node.js and pnpm
- Rust 1.91 or newer
- Tauri v2 platform prerequisites

```bash
pnpm install
pnpm tauri dev
```

Useful checks:

```bash
pnpm check
pnpm check:ipc
cargo test --manifest-path src-tauri/Cargo.toml
pnpm build
```

## Structure

```text
src/
  App.svelte                 command launcher and main panels
  TimerWidget.svelte         compact routine status window
  panels/TodoPanel.svelte    project-aware todo list
  lib/ipc.ts                 typed Tauri command boundary
  lib/timerStore.ts          routine lifecycle events
  lib/types.ts               shared frontend data types

src-tauri/src/
  commands.rs                routine and settings commands
  context.rs                 active application context
  db.rs                      SQLite persistence and review data
  platform.rs                launcher, projects, todos, and themes
  shortcuts.rs               configurable global launcher shortcut
  timer.rs                   focus and timer engine
  tray.rs                    tray and window controls
```
