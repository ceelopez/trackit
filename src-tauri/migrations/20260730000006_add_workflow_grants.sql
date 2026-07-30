-- Capability grants for workflows, held outside the workflow document.
--
-- Dangerous blocks (process, shell, http/ai) used to be gated by `approved`,
-- `approvedFullShell`, and `approvedNetwork` flags stored *inside* the workflow
-- definition. Because `import_workflow` accepts an arbitrary JSON file, that let
-- a shared workflow authorize its own shell execution: the file carried both the
-- PowerShell script and the flag permitting it, and saving registered it as a
-- launcher command ready to run.
--
-- Authorization now lives here, keyed by workflow id, and is only ever written by
-- an explicit user action. An imported workflow is assigned a fresh id and so
-- starts with no rows at all — it cannot arrive pre-approved.
--
-- Any `approved*` flags left in stored definitions are inert: the executor no
-- longer reads them. `save_workflow` strips them when a workflow is next written.
CREATE TABLE IF NOT EXISTS workflow_grants (
  workflow_id TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
  capability  TEXT NOT NULL,
  granted_at  TEXT NOT NULL,
  PRIMARY KEY (workflow_id, capability)
);

CREATE INDEX IF NOT EXISTS idx_workflow_grants_workflow_id
  ON workflow_grants (workflow_id);
