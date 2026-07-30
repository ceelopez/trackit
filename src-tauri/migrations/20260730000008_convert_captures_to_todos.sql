ALTER TABLE capture_categories RENAME TO todo_categories;
ALTER TABLE captures RENAME TO todos;
ALTER TABLE todos RENAME COLUMN capture_type TO todo_type;
ALTER TABLE todos ADD COLUMN completed_at TEXT;

DROP INDEX IF EXISTS idx_captures_created_at;
DROP INDEX IF EXISTS idx_captures_category_id;
CREATE INDEX IF NOT EXISTS idx_todos_created_at ON todos(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_todos_category_id ON todos(category_id);
CREATE INDEX IF NOT EXISTS idx_todos_completed_at ON todos(completed_at);

UPDATE launcher_commands
SET id = 'system.todos',
    title = 'Todo list',
    description = 'Capture and complete tasks without leaving your work',
    keywords = '["todo","task","idea","inbox","capture"]',
    category = 'Create',
    icon = '✓',
    action_ref = 'todos',
    updated_at = CURRENT_TIMESTAMP
WHERE id = 'system.capture';

UPDATE launcher_commands
SET title = 'Dashboard',
    description = 'Review focus activity, completed tasks, and projects',
    keywords = '["dashboard","review","activity","streak","todos"]',
    category = 'Insights',
    updated_at = CURRENT_TIMESTAMP
WHERE id = 'system.dashboard';
