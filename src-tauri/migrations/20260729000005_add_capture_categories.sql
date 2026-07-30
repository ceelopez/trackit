CREATE TABLE IF NOT EXISTS capture_categories (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL COLLATE NOCASE UNIQUE,
  color      TEXT NOT NULL DEFAULT '#78b9e8',
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

ALTER TABLE captures ADD COLUMN category_id TEXT REFERENCES capture_categories(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_captures_category_id ON captures(category_id);

INSERT OR IGNORE INTO capture_categories (id, name, color, created_at, updated_at)
VALUES
  ('ideas', 'Ideas', '#d49be8', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('research', 'Research', '#78b9e8', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('todo', 'Next actions', '#78d6aa', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP);
