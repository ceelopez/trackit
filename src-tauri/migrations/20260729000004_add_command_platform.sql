CREATE TABLE IF NOT EXISTS launcher_commands (
  id           TEXT PRIMARY KEY,
  source_kind  TEXT NOT NULL,
  source_id    TEXT,
  title        TEXT NOT NULL,
  description  TEXT NOT NULL DEFAULT '',
  keywords     TEXT NOT NULL DEFAULT '[]',
  category     TEXT NOT NULL DEFAULT 'Commands',
  icon         TEXT NOT NULL DEFAULT '›',
  action_kind  TEXT NOT NULL,
  action_ref   TEXT NOT NULL,
  input_schema TEXT NOT NULL DEFAULT '[]',
  context_rule TEXT,
  enabled      INTEGER NOT NULL DEFAULT 1,
  created_at   TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at   TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS workflows (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  icon        TEXT NOT NULL DEFAULT 'W',
  keywords    TEXT NOT NULL DEFAULT '[]',
  definition  TEXT NOT NULL,
  enabled     INTEGER NOT NULL DEFAULT 1,
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS workflow_runs (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  workflow_id   TEXT NOT NULL,
  workflow_name TEXT NOT NULL,
  trigger_kind  TEXT NOT NULL DEFAULT 'launcher',
  status        TEXT NOT NULL,
  current_step  TEXT,
  started_at    TEXT NOT NULL,
  ended_at      TEXT,
  error         TEXT
);

CREATE TABLE IF NOT EXISTS workflow_step_runs (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  run_id      INTEGER NOT NULL REFERENCES workflow_runs(id) ON DELETE CASCADE,
  node_id     TEXT NOT NULL,
  label       TEXT NOT NULL,
  action_kind TEXT NOT NULL,
  status      TEXT NOT NULL,
  started_at  TEXT NOT NULL,
  ended_at    TEXT,
  output      TEXT,
  error       TEXT
);

CREATE TABLE IF NOT EXISTS projects (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  color       TEXT NOT NULL DEFAULT '#78b9e8',
  root_path   TEXT,
  workflow_id TEXT,
  created_at  TEXT NOT NULL,
  updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS captures (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  capture_type TEXT NOT NULL,
  content     TEXT NOT NULL,
  source_app  TEXT,
  project_id  TEXT,
  tags        TEXT NOT NULL DEFAULT '[]',
  created_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS extensions (
  id                  TEXT PRIMARY KEY,
  name                TEXT NOT NULL,
  version             TEXT NOT NULL,
  manifest_version    INTEGER NOT NULL,
  min_trackit_version TEXT NOT NULL,
  manifest            TEXT NOT NULL,
  install_path        TEXT,
  enabled             INTEGER NOT NULL DEFAULT 1,
  developer_mode      INTEGER NOT NULL DEFAULT 0,
  installed_at        TEXT NOT NULL,
  updated_at          TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS extension_permissions (
  extension_id TEXT NOT NULL REFERENCES extensions(id) ON DELETE CASCADE,
  permission   TEXT NOT NULL,
  granted      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (extension_id, permission)
);

CREATE TABLE IF NOT EXISTS command_shortcuts (
  command_id TEXT PRIMARY KEY,
  shortcut   TEXT NOT NULL UNIQUE,
  enabled    INTEGER NOT NULL DEFAULT 1,
  error      TEXT
);

CREATE TABLE IF NOT EXISTS workflow_triggers (
  id           TEXT PRIMARY KEY,
  workflow_id  TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
  trigger_kind TEXT NOT NULL,
  config       TEXT NOT NULL DEFAULT '{}',
  enabled      INTEGER NOT NULL DEFAULT 1,
  last_fired   TEXT,
  last_error   TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS themes (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  tokens     TEXT NOT NULL,
  built_in   INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_launcher_commands_enabled ON launcher_commands(enabled);
CREATE INDEX IF NOT EXISTS idx_workflow_runs_started_at ON workflow_runs(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_workflow_step_runs_run_id ON workflow_step_runs(run_id);
CREATE INDEX IF NOT EXISTS idx_captures_created_at ON captures(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_workflow_triggers_enabled ON workflow_triggers(enabled, trigger_kind);

INSERT OR IGNORE INTO launcher_commands
  (id, source_kind, title, description, keywords, category, icon, action_kind, action_ref)
VALUES
  ('builtin.focus', 'builtin', 'Focus routine', 'High-leverage focus blocks with breaks', '["pomodoro","focus","work","deep"]', 'Execution', '◎', 'routine', 'focus'),
  ('builtin.learning', 'builtin', 'Learning time', 'Track study, reading, and deliberate practice', '["learn","study","reading","course","practice"]', 'Execution', 'L', 'routine', 'learning'),
  ('builtin.relax', 'builtin', 'Relax time', 'Take an intentional, restorative break', '["relax","rest","break","calm"]', 'Capacity', '☀', 'routine', 'relax'),
  ('builtin.meditation', 'builtin', 'Meditation', 'Create a quiet moment to reset', '["meditate","mindful","breathe","calm"]', 'Capacity', '◌', 'routine', 'meditation'),
  ('builtin.timer', 'builtin', 'Timer', 'A simple countdown for anything', '["timer","countdown","alarm"]', 'Execution', 'T', 'routine', 'timer'),
  ('system.capture', 'builtin', 'Quick capture', 'Save an idea, link, or note without leaving your work', '["note","idea","inbox","capture"]', 'Create', '+', 'panel', 'capture'),
  ('system.workflows', 'builtin', 'Workflow studio', 'Build and manage automations', '["automation","builder","script","workflow"]', 'System', 'W', 'panel', 'workflows'),
  ('system.projects', 'builtin', 'Project modes', 'Launch a complete creative or developer context', '["project","workspace","mode"]', 'System', 'P', 'panel', 'projects'),
  ('system.dashboard', 'builtin', 'Creative review', 'Review activity, workflow output, and captured ideas', '["dashboard","review","activity","streak"]', 'Insights', 'D', 'panel', 'dashboard'),
  ('system.settings', 'builtin', 'Settings', 'Customize Trackit, shortcuts, and appearance', '["settings","theme","shortcut"]', 'System', 'S', 'panel', 'settings');

INSERT OR IGNORE INTO themes (id, name, tokens, built_in, created_at, updated_at)
VALUES
  ('midnight', 'Midnight',
   '{"background":"#0d111a","surface":"#151b29","surfaceHover":"#263652","text":"#e8eef9","muted":"#8b99af","accent":"#78b9e8","accentSoft":"rgba(120,185,232,.18)","radius":"18px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('paper', 'Paper',
   '{"background":"#ece8df","surface":"#f8f5ee","surfaceHover":"#e5ded0","text":"#282723","muted":"#716d64","accent":"#bf5b3f","accentSoft":"rgba(191,91,63,.14)","radius":"14px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP);

INSERT OR IGNORE INTO settings (key, value) VALUES ('active_theme', 'midnight');
INSERT OR IGNORE INTO settings (key, value) VALUES ('launcher_shortcut', 'Alt+Shift+Space');
INSERT OR IGNORE INTO settings (key, value) VALUES ('developer_mode', '0');
