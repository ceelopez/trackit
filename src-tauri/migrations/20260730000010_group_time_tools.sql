UPDATE launcher_commands
SET category = 'Tools',
    updated_at = CURRENT_TIMESTAMP
WHERE id IN ('builtin.timer', 'builtin.stopwatch');
