DELETE FROM launcher_commands
WHERE source_kind IN ('workflow', 'extension')
   OR id = 'system.workflows'
   OR action_kind IN ('workflow', 'extension')
   OR action_ref IN ('workflows', 'extensions');

UPDATE launcher_commands
SET description = 'Review focus activity and captured ideas',
    keywords = '["dashboard","review","activity","streak","ideas"]',
    updated_at = CURRENT_TIMESTAMP
WHERE id = 'system.dashboard';

DELETE FROM settings WHERE key = 'developer_mode';

DROP TABLE IF EXISTS workflow_grants;
DROP TABLE IF EXISTS workflow_triggers;
DROP TABLE IF EXISTS workflow_step_runs;
DROP TABLE IF EXISTS workflow_runs;
DROP TABLE IF EXISTS workflows;
DROP TABLE IF EXISTS extension_permissions;
DROP TABLE IF EXISTS extensions;
DROP TABLE IF EXISTS command_shortcuts;

ALTER TABLE projects DROP COLUMN workflow_id;
