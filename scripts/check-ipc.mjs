#!/usr/bin/env node
/**
 * Verifies the frontend/backend IPC boundary.
 *
 * TypeScript cannot see across `invoke("some_name")`, so a renamed Rust command
 * or a changed argument name compiles cleanly and fails at runtime, under the
 * user's cursor. These checks close that gap with no dependencies:
 *
 *   1. Every `#[tauri::command]` is registered in `generate_handler!`.
 *   2. Every command named in `ipc.ts` exists, and every registered command has
 *      a wrapper.
 *   3. Argument names match, accounting for Tauri's snake_case → camelCase.
 *   4. Nothing outside `ipc.ts` calls `invoke` — the check that makes the
 *      boundary enforced rather than aspirational.
 *
 * Return types are deliberately not checked: a regex heuristic there would be
 * worse than nothing. That is the boundary where codegen (tauri-specta) is the
 * right tool.
 *
 * Usage: node scripts/check-ipc.mjs [--warn]
 *   --warn  report problems but exit 0 (for staging the boundary migration)
 */

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const ROOT = new URL("..", import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1");
const RUST_DIR = join(ROOT, "src-tauri", "src");
const IPC_FILE = join(ROOT, "src", "lib", "ipc.ts");
const FRONTEND_DIR = join(ROOT, "src");
const WARN_ONLY = process.argv.includes("--warn");

const problems = [];
const fail = (message) => problems.push(message);

/** Parameters Tauri injects rather than the caller passing. */
const INJECTED = /^(app|state|window|webview|app_handle)$/;
/** Escape hatch for a signature the regex cannot read: `// ipc-check: skip-args` */
const SKIP_ARGS = "ipc-check: skip-args";

const snakeToCamel = (name) => name.replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());

function walk(dir, test) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    if (entry === "node_modules" || entry === "target" || entry.startsWith(".")) continue;
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...walk(full, test));
    else if (test(entry)) out.push(full);
  }
  return out;
}

// ── 1. Parse the Rust side ──────────────────────────────────────────────────

const rustFiles = walk(RUST_DIR, (name) => name.endsWith(".rs"));

/** name -> { args: string[], skipArgs: boolean, file: string } */
const defined = new Map();
for (const file of rustFiles) {
  const src = readFileSync(file, "utf8");
  const pattern = /#\[tauri::command\][^\n]*\n(?:\s*\/\/[^\n]*\n)*\s*pub (?:async )?fn (\w+)\s*\(([\s\S]*?)\)\s*(?:->|\{)/g;
  for (const match of src.matchAll(pattern)) {
    const [, name, rawParams] = match;
    // Split on top-level commas only: `State<'_, AppState>` contains one.
    const params = [];
    let depth = 0;
    let current = "";
    for (const char of rawParams) {
      if (char === "<" || char === "(" || char === "[") depth += 1;
      if (char === ">" || char === ")" || char === "]") depth -= 1;
      if (char === "," && depth === 0) {
        params.push(current);
        current = "";
      } else current += char;
    }
    if (current.trim()) params.push(current);

    const args = params
      .map((param) => param.trim().replace(/^mut\s+/, "").split(":")[0].trim())
      .filter((arg) => arg && !INJECTED.test(arg));

    const before = src.slice(Math.max(0, match.index - 200), match.index);
    defined.set(name, { args, skipArgs: before.includes(SKIP_ARGS), file: relative(ROOT, file) });
  }
}

const libSrc = readFileSync(join(RUST_DIR, "lib.rs"), "utf8");
const handlerBlock = libSrc.match(/generate_handler!\[([\s\S]*?)\]/);
if (!handlerBlock) {
  console.error("check-ipc: could not find generate_handler![...] in src-tauri/src/lib.rs");
  process.exit(1);
}
const registered = new Set(
  handlerBlock[1]
    .split(",")
    .map((entry) => entry.trim().split("::").pop())
    .filter(Boolean),
);

for (const name of [...defined.keys()].sort()) {
  if (!registered.has(name)) {
    fail(`${defined.get(name).file}: #[tauri::command] ${name} is never registered in generate_handler!, so calling it fails at runtime`);
  }
}
for (const name of [...registered].sort()) {
  if (!defined.has(name)) {
    fail(`src-tauri/src/lib.rs: registers "${name}" but no #[tauri::command] with that name was found`);
  }
}

// ── 2 & 3. Parse ipc.ts and compare ─────────────────────────────────────────

const ipcSrc = readFileSync(IPC_FILE, "utf8");
/** command name -> the argument keys the wrapper passes */
const wrapped = new Map();
for (const match of ipcSrc.matchAll(/invoke<[^>]*>\(\s*"(\w+)"\s*(?:,\s*\{([^}]*)\})?\s*\)/g)) {
  const [, name, rawArgs] = match;
  const args = (rawArgs ?? "")
    .split(",")
    .map((entry) => entry.split(":")[0].trim())
    .filter(Boolean);
  wrapped.set(name, args);
}

if (wrapped.size === 0) {
  fail("src/lib/ipc.ts: no invoke calls found — the parser or the file layout changed");
}

for (const [name, args] of [...wrapped].sort()) {
  const rust = defined.get(name);
  if (!rust) {
    fail(`src/lib/ipc.ts: wraps "${name}", which is not a #[tauri::command]`);
    continue;
  }
  if (!registered.has(name)) continue; // already reported above
  if (rust.skipArgs) continue;

  const expected = rust.args.map(snakeToCamel).sort();
  const actual = [...args].sort();
  const missing = expected.filter((arg) => !actual.includes(arg));
  const extra = actual.filter((arg) => !expected.includes(arg));
  if (missing.length || extra.length) {
    const parts = [];
    if (missing.length) parts.push(`missing ${missing.join(", ")}`);
    if (extra.length) parts.push(`unexpected ${extra.join(", ")}`);
    fail(`src/lib/ipc.ts: "${name}" arguments disagree with ${rust.file} (${parts.join("; ")}). Rust expects: ${expected.join(", ") || "(none)"}`);
  }
}

const unwrapped = [...registered].filter((name) => !wrapped.has(name)).sort();
if (unwrapped.length) {
  fail(`src/lib/ipc.ts: no wrapper for registered command(s): ${unwrapped.join(", ")}`);
}

// ── 4. No invoke outside the boundary ───────────────────────────────────────

const frontendFiles = walk(FRONTEND_DIR, (name) => /\.(ts|js|svelte)$/.test(name));
for (const file of frontendFiles) {
  if (file === IPC_FILE) continue;
  const src = readFileSync(file, "utf8");
  if (/\binvoke\s*[<(]/.test(src) || /from\s+"@tauri-apps\/api\/core"/.test(src)) {
    fail(`${relative(ROOT, file)}: calls invoke directly. Add a wrapper to src/lib/ipc.ts and use it, so the call is typed and checkable.`);
  }
}

// ── Report ─────────────────────────────────────────────────────────────────

if (problems.length === 0) {
  console.log(`check-ipc: ${registered.size} commands, ${wrapped.size} wrappers, arguments and boundary all agree`);
  process.exit(0);
}

console.error(`check-ipc: ${problems.length} problem(s)\n`);
for (const problem of problems) console.error(`  - ${problem}`);
if (WARN_ONLY) {
  console.error("\n(--warn: not failing the build)");
  process.exit(0);
}
process.exit(1);
