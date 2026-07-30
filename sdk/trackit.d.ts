export type Permission =
  | "process:run"
  | "filesystem:read"
  | "filesystem:write"
  | "network"
  | "clipboard"
  | "notifications"
  | "secrets"
  | "obs";

export interface PreferenceSchema {
  name: string;
  title: string;
  type: "text" | "password" | "checkbox" | "select" | "file" | "directory";
  required?: boolean;
  default?: unknown;
  options?: Array<{ title: string; value: string }>;
}

export interface InputSchema {
  name: string;
  title: string;
  type: "text" | "password" | "number" | "boolean" | "file" | "directory" | "select";
  required?: boolean;
  default?: unknown;
}

export interface ContextRule {
  apps?: string[];
}

export interface TrackitManifest {
  manifestVersion: 1;
  id: string;
  name: string;
  version: string;
  minTrackitVersion: string;
  permissions: Permission[];
  preferences?: PreferenceSchema[];
  commands: Array<{
    id: string;
    title: string;
    description: string;
    keywords?: string[];
    icon?: string;
    handler: string;
    inputs?: InputSchema[];
    availability?: ContextRule[];
  }>;
}

/**
 * A v1 handler is a dependency-free QuickJS script that defines this global.
 * Host APIs are deliberately absent until their declared permission adapters
 * are available; use workflows for process, HTTP, clipboard, and file actions.
 *
 * Declared inside `declare global` because this file has top-level exports and
 * is therefore a module: a bare `declare function` would be scoped to the module
 * and would not type the `function run(input) { ... }` an extension author
 * actually writes.
 */
declare global {
  function run(input: unknown): unknown;
}
