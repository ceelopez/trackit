# Trackit

**One hotkey. Your entire creative setup.**

Trackit is a local-first workflow command center for creators and developers.
Its always-ready launcher can start routines, open project contexts, execute
safe scripts, transform clipboard content, capture ideas, control OBS, call
webhooks or AI providers, and compose those actions into reusable workflows.

Built with Tauri v2, Rust, Svelte 5, and SQLite.

## What is included

- Database-driven fuzzy command launcher
- Visual Workflow Studio with ordered, conditional, parallel, and nested blocks
- Safe executable arguments, explicitly approved full-shell blocks, timeouts,
  output limits, and redacted run logs
- Restricted, memory- and time-limited QuickJS transformations
- Clipboard, notification, capture, HTTP, AI, OBS, delay, open, and process blocks
- Launcher, global-shortcut, schedule, watched-folder, and deep-link triggers
- Project Modes for launching complete creative or development contexts
- Universal Capture Inbox associated with projects and tags
- Foreground-app contextual command decks
- Live workflow HUD with progress, cancellation, errors, and retry
- Creative Review with workflow receipts, focus history, and recent ideas
- OS credential-vault secrets referenced by name rather than stored in SQLite
- Token-based themes
- Portable workflow JSON import/export
- Local `.trackit-extension` bundles with schema validation, permission review,
  safe extraction, path confinement, and a restricted handler runtime
- Existing Focus, Learning, Relax, Meditation, and Timer routines

## Workflow blocks

Workflow definitions are versioned JSON documents shared by the editor, engine,
and export format. A block may reference previous output with `${last}`, named
step output with `${step-id}`, or command input with `${input.field}`.

Dangerous capabilities default off:

- `process` requires `"approved": true`
- `shell` requires `"approvedFullShell": true`
- external HTTP and AI require `"approvedNetwork": true`
- HTTP is HTTPS-only except for loopback services
- OBS is restricted to `localhost` / `127.0.0.1`
- API keys and OBS passwords use `secret-name` references from the OS vault

Each run and step is logged locally with completion, cancellation, failure,
bounded output, and a redacted error.

## Extensions

See [`sdk/README.md`](sdk/README.md), [`sdk/trackit.d.ts`](sdk/trackit.d.ts),
and [`sdk/manifest.schema.json`](sdk/manifest.schema.json).

An extension can be a live Developer Mode directory or a ZIP renamed to
`.trackit-extension`. Every declared permission begins revoked. The v1
JavaScript handler defines `run(input)` and executes without DOM, Node.js,
filesystem, process, environment, network, or clipboard globals.

## Development

```bash
pnpm install
pnpm tauri dev
pnpm check
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri build
```

The browser-only Vite preview supplies a small read-only command set for visual
development. Native workflows and persistence require the Tauri runtime.

## Architecture

```text
src/
  App.svelte                 launcher and management surfaces
  TimerWidget.svelte         routine/workflow HUD
  lib/platform.ts            public frontend records and fuzzy ranking
  lib/timerStore.ts          native routine events
  lib/workflowStore.ts       workflow lifecycle events

src-tauri/src/
  platform.rs                commands, workflows, projects, captures,
                             extensions, themes, shortcuts, review, secrets
  workflow.rs                safe workflow engine and action executors
  triggers.rs                schedules, folder watches, and deep links
  shortcuts.rs               runtime registration and conflict recovery
  context.rs                 foreground-app context capture
  timer.rs                   native routines and open-ended tracking
  db.rs                      SQLite connection, history, and migrations
  tray.rs                    tray and window management
```

All core features work offline. Hosted marketplace and encrypted account sync
remain intentionally outside this local-first release.
