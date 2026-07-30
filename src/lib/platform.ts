/**
 * Pure launcher helpers.
 *
 * IPC payload types moved to `./types`; they are re-exported here so existing
 * imports keep working while call sites migrate to `./ipc`.
 */

export * from "./types";
import type { LauncherCommand } from "./types";

/**
 * Parses JSON that came from the database, falling back rather than throwing.
 *
 * The `as T` is an unchecked assertion, not validation — every caller is reading
 * a string a user or an extension author wrote, so treat the result as a hint
 * about shape rather than a guarantee. `CommandInput` is deliberately declared
 * with all-optional fields for this reason.
 */
export function parseJson<T>(value: string, fallback: T): T {
  try { return JSON.parse(value) as T; } catch { return fallback; }
}

export function fuzzyScore(command: LauncherCommand, query: string): number {
  const needle = query.trim().toLowerCase();
  if (!needle) return 1;
  const keywords = parseJson<string[]>(command.keywords, []).join(" ");
  const haystack = `${command.title} ${command.description} ${keywords} ${command.category}`.toLowerCase();
  const direct = haystack.indexOf(needle);
  if (direct >= 0) return 1_000 - direct * 2 - haystack.length / 100;
  let cursor = 0;
  let gaps = 0;
  for (const char of needle) {
    const found = haystack.indexOf(char, cursor);
    if (found < 0) return -1;
    gaps += found - cursor;
    cursor = found + 1;
  }
  return 500 - gaps - haystack.length / 100;
}
