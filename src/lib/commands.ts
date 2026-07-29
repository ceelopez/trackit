import { invoke } from "@tauri-apps/api/core";

/**
 * A selectable, runnable behavior surfaced in the command bar.
 *
 * v1 ships a single default command (a 25-minute Pomodoro). The registry is
 * shaped so v2 behaviors (Quick Note, Water Tracker, Break Timer, Webhook
 * Triggers, custom durations) slot in as additional entries without changes
 * to the UI or backend dispatch.
 */
export interface Command {
  id: string;
  label: string;
  /** Extra tokens used for substring matching alongside the label. */
  keywords: string[];
  /** Invokes the matching Rust command. Throws on failure; caller handles UI dismissal. */
  run: () => Promise<void>;
}

export const commands: Command[] = [
  {
    id: "pomodoro-25",
    label: "Start Pomodoro Timer (25 min)",
    keywords: ["pomodoro", "timer", "focus", "25"],
    run: async () => {
      await invoke("start_pomodoro", { durationMin: 25 });
    },
  },
];
