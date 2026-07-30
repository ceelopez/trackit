# Trackit

A system-wide hotkey utility that surfaces an overlay command bar to launch
**guided routines** — Focus, Relax, and Meditation — and logs each session
without disrupting your workflow.

Built with **Tauri v2** (Rust backend) + **Svelte 5** (overlay UI).

## How it works

1. **Trigger** — press the global hotkey (`Alt+Shift+Space` on Windows/Linux,
   `Cmd+Shift+Space` on macOS).
2. **Overlay** — a frameless, always-on-top command bar appears centered over
   your current windows, auto-focused.
3. **Choose** — pick a routine (Focus / Relax / Meditation), then a duration or
   round count. ↑/↓ to navigate, Enter to choose, Esc to go back / dismiss.
4. **Run** — the overlay hides and the routine runs in the background. A small,
   always-on-top **timer widget** appears bottom-right showing the current
   phase and live countdown. Dismissing the overlay or widget does **not**
   stop the routine.
5. **Complete** — a native notification fires at each phase boundary and at the
   end; the widget auto-hides when the routine ends.

### Routines

| Routine | What it does |
|---|---|
| **Focus** | 2–4 rounds of 25-minute focus blocks with automatic 5-min short breaks and a 15-min long break after the final round (a structured Pomodoro). |
| **Relax** | A single timed restorative break (5–30 min). |
| **Meditation** | A single quiet timed block (5–20 min). |

Breaks can be **skipped** from the widget or overlay while running. Any routine
can be **ended** early (logged as `cancelled`).

A system-tray icon shows the current phase + remaining time and offers quick
actions: Toggle overlay, Show Timer, End Routine, Quit. The timer widget is
draggable and dismissible.

## Development

```bash
pnpm install        # install JS deps
pnpm tauri dev      # run the app (hot-reloads frontend)
pnpm check          # type-check the Svelte frontend
cargo test          # run Rust unit tests
pnpm tauri build    # produce a production bundle
```

### Requirements

- [Node.js](https://nodejs.org/) + pnpm
- [Rust](https://www.rust-lang.org/tools/install) (stable)
- Platform build tools: MSVC Build Tools + WebView2 (Windows),
  Xcode CLT (macOS), webkit2gtk etc. (Linux). See the
  [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

> **Dev DB reset:** the schema is managed by `sqlx` migrations with integrity
> checks. If you edit a migration after it has been applied, the app will refuse
> to start (`migration … was previously applied but has been modified`). During
> development, just delete the dev DB (`…/com.trackit.app/trackit.db`) so
> migrations re-apply cleanly.

## Architecture

```
src/                 Svelte UI (overlay + timer widget)
  App.svelte           command-bar overlay: routine picker + options
  TimerWidget.svelte   small routine-phase widget window (?view=timer)
  lib/commands.ts      routine command registry + start helpers
  lib/timerStore.ts    reactive view over backend routine events
src-tauri/           Rust backend
  src/db.rs            SQLite pool + routines/routine_phases schema (sqlx)
  src/timer.rs         multi-phase routine engine (dedicated thread)
  src/tray.rs          system tray + overlay/timer window management
  src/commands.rs      IPC commands (start_focus/relax/meditation, skip, …)
  src/lib.rs           wiring: hotkey, plugins, window events
  migrations/          SQL migrations (routines + phases tables)
```

Both windows are served from a single page (`index.html`); the timer widget
loads `index.html?view=timer` and `main.ts` mounts a different root component.
The engine broadcasts `tick`/`completed`/`cancelled` events to all windows, so
the overlay and widget stay in sync for free.

### Session logging

Routines and their phases are stored in a local SQLite database
(`trackit.db`, in the OS app-config dir):

- `routines` — one row per run: `routine_type`, `planned_duration_sec`,
  `start_time`, `end_time`, `status` (`running` / `completed` / `cancelled`).
- `routine_phases` — one row per phase: `routine_id`, `phase_index`,
  `phase_type`, `planned_duration_sec`, `actual_duration_sec`, `start_time`,
  `end_time`, `status` (`pending` / `running` / `completed` / `skipped` /
  `cancelled`).

## Roadmap (v2+)

Per the PRD: custom durations, additional behaviors (Quick Note, Water Tracker,
Webhook Triggers), fuzzy command matching, and an activity dashboard with
CSV/JSON export.
