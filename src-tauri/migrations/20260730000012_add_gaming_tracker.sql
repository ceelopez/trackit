INSERT OR IGNORE INTO launcher_commands
  (id, source_kind, title, description, keywords, category, icon, action_kind, action_ref)
VALUES
  ('builtin.gaming', 'builtin', 'Gaming',
   'Track how long you have been gaming without a countdown',
   '["gaming","game","play","session","elapsed"]',
   'Capacity', 'G', 'routine', 'gaming');
