ALTER TABLE budgets ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(revision > 0);
ALTER TABLE workspace_policy ADD COLUMN revision INTEGER NOT NULL DEFAULT 1 CHECK(revision > 0);
PRAGMA user_version=8;
