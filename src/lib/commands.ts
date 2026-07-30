import { invoke } from "@tauri-apps/api/core";

export type RoutineKind = "focus" | "relax" | "meditation";

export interface RoutineCommand {
  id: RoutineKind;
  label: string;
  description: string;
  keywords: string[];
}

export const commands: RoutineCommand[] = [
  { id: "focus", label: "Focus routine", description: "2–4 focus rounds with automatic breaks", keywords: ["pomodoro", "focus", "work", "deep"] },
  { id: "relax", label: "Relax time", description: "A restorative timed break", keywords: ["relax", "rest", "break", "calm"] },
  { id: "meditation", label: "Meditation", description: "A quiet, guided time block", keywords: ["meditate", "mindful", "breathe", "calm"] },
];

export function startFocus(rounds: number) {
  return invoke<number>("start_focus", { rounds });
}

export function startRelax(durationMin: number) {
  return invoke<number>("start_relax", { durationMin });
}

export function startMeditation(durationMin: number) {
  return invoke<number>("start_meditation", { durationMin });
}
