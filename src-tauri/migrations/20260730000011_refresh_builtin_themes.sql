UPDATE settings
SET value = 'nord'
WHERE key = 'active_theme'
  AND value IN ('midnight', 'paper');

DELETE FROM themes
WHERE built_in = 1
  AND id IN ('midnight', 'paper');

INSERT INTO themes (id, name, tokens, built_in, created_at, updated_at)
VALUES
  ('nord', 'Nord',
   '{"colorScheme":"dark","background":"#2e3440","surface":"#3b4252","surfaceHover":"#434c5e","text":"#eceff4","muted":"#aeb8c8","accent":"#88c0d0","accentSoft":"rgba(136,192,208,.18)","radius":"14px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('catppuccin-mocha', 'Catppuccin Mocha',
   '{"colorScheme":"dark","background":"#1e1e2e","surface":"#313244","surfaceHover":"#45475a","text":"#cdd6f4","muted":"#a6adc8","accent":"#cba6f7","accentSoft":"rgba(203,166,247,.18)","radius":"16px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('cyberpunk-pink', 'Cyberpunk Pink',
   '{"colorScheme":"dark","background":"#08060f","surface":"#171022","surfaceHover":"#2d1740","text":"#fff2fc","muted":"#b69fbe","accent":"#ff2bd6","accentSoft":"rgba(255,43,214,.20)","radius":"10px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('light-graphite', 'Light Graphite',
   '{"colorScheme":"light","background":"#f1f1ef","surface":"#ffffff","surfaceHover":"#e5e5e2","text":"#252525","muted":"#707070","accent":"#3f3f46","accentSoft":"rgba(63,63,70,.13)","radius":"12px","font":"-apple-system, BlinkMacSystemFont, Segoe UI, system-ui, sans-serif"}',
   1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT(id) DO UPDATE SET
  name = excluded.name,
  tokens = excluded.tokens,
  built_in = 1,
  updated_at = excluded.updated_at;
