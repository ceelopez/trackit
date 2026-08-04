INSERT OR IGNORE INTO launcher_commands
  (id, source_kind, title, description, keywords, category, icon, action_kind, action_ref)
VALUES
  ('builtin.stopwatch', 'builtin', 'Stopwatch',
   'Track elapsed time without setting a duration',
   '["stopwatch","elapsed","count up","track"]',
   'Execution', 'S', 'routine', 'stopwatch');
