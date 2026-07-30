-- Guided routines are kept separate from the original sessions table so
-- existing Pomodoro history remains readable without a data migration.
CREATE TABLE IF NOT EXISTS routines (
  id                   INTEGER PRIMARY KEY AUTOINCREMENT,
  routine_type         TEXT NOT NULL,
  planned_duration_sec INTEGER NOT NULL,
  start_time           TEXT NOT NULL,
  end_time             TEXT,
  status               TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS routine_phases (
  id                   INTEGER PRIMARY KEY AUTOINCREMENT,
  routine_id           INTEGER NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
  phase_index          INTEGER NOT NULL,
  phase_type           TEXT NOT NULL,
  planned_duration_sec INTEGER NOT NULL,
  actual_duration_sec  INTEGER,
  start_time           TEXT,
  end_time             TEXT,
  status               TEXT NOT NULL,
  UNIQUE (routine_id, phase_index)
);

CREATE INDEX IF NOT EXISTS idx_routine_phases_routine_id ON routine_phases(routine_id);
