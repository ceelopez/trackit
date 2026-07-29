# Trackit

A system-wide hotkey utility that surfaces an overlay command bar to trigger
activities — starting with a Pomodoro timer — and logs each session without
disrupting your workflow.

Built with **Tauri v2** (Rust backend) + **Svelte 5** (overlay UI).

## How it works

1. **Trigger** — press the global hotkey (`Alt+Shift+Space` on Windows/Linux,
   `Cmd+Shift+Space` on macOS).
2. **Overlay** — a frameless, always-on-top command bar appears centered over
   your current windows, auto-focused.
3. **Select** — search and run "Start Pomodoro Timer" (↑/↓ to navigate,
   Enter to run, Esc to dismiss).
4. **Run** — the overlay hides and a 25-minute countdown starts in the
   background. Closing the overlay does **not** stop it.
5. **Complete** — a native notification fires at zero, and the session is
   logged as completed.

A system-tray icon shows the remaining time and offers quick actions
(Toggle overlay, Cancel timer, Quit).

## Development

```bash
pnpm install        # install JS deps
pnpm tauri dev      # run the app (hot-reloads frontend)
pnpm check          # type-check the Svelte frontend
pnpm tauri build    # produce a production bundle
```

### Requirements

- [Node.js](https://nodejs.org/) + pnpm
- [Rust](https://www.rust-lang.org/tools/install) (stable)
- Platform build tools: MSVC Build Tools + WebView2 (Windows),
  Xcode CLT (macOS), webkit2gtk etc. (Linux). See the
  [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

## Architecture

```
src/                 Svelte overlay UI (App.svelte + lib/)
  lib/commands.ts      static command registry (MVP: Pomodoro)
  lib/timerStore.ts    reactive view over backend timer events
src-tauri/           Rust backend
  src/db.rs            SQLite pool + sessions schema (sqlx migrations)
  src/timer.rs         background Pomodoro engine (dedicated thread)
  src/tray.rs          system tray + overlay show/hide
  src/commands.rs      IPC commands (start_pomodoro, cancel_timer, …)
  src/lib.rs           wiring: hotkey, plugins, window events
  migrations/          SQL migrations (append-only sessions table)
```

### Session logging

Sessions are stored in a local SQLite database (`trackit.db`, in the OS
app-config dir) with: `session_type`, `duration_min`, `start_time`,
`end_time`, and `status` (`running` / `completed` / `cancelled`).

## Roadmap (v2+)

Per the PRD: custom timer durations, additional behaviors (Quick Note, Water
Tracker, Break Timer, Webhook Triggers), fuzzy command matching, and an
activity dashboard with CSV/JSON export.
