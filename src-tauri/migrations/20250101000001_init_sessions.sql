-- Append-only record of activity sessions (Pomodoro in v1).
CREATE TABLE IF NOT EXISTS sessions (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  session_type TEXT    NOT NULL,    -- 'pomodoro'
  duration_min INTEGER NOT NULL,    -- planned minutes (e.g. 25)
  start_time   TEXT    NOT NULL,    -- ISO8601, set when the timer starts
  end_time     TEXT,                -- NULL until the session ends
  status       TEXT    NOT NULL     -- 'running' | 'completed' | 'cancelled'
);
