CREATE TABLE IF NOT EXISTS workspace_policy (
    id INTEGER PRIMARY KEY CHECK(id=1),
    paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
    limit_micros INTEGER CHECK(limit_micros >= 0),
    expires_at INTEGER CHECK(expires_at > 0),
    max_actions INTEGER CHECK(max_actions > 0),
    max_parallel INTEGER CHECK(max_parallel > 0),
    CHECK((limit_micros IS NULL) = (expires_at IS NULL)),
    CHECK((limit_micros IS NULL) = (max_actions IS NULL)),
    CHECK((limit_micros IS NULL) = (max_parallel IS NULL))
) STRICT;
INSERT OR IGNORE INTO workspace_policy(id) VALUES(1);
CREATE VIEW IF NOT EXISTS workspace_budget AS
    SELECT p.*, u.* FROM workspace_policy p CROSS JOIN (
        SELECT coalesce(sum(spent_micros),0) AS spent_micros,
               coalesce(sum(reserved_micros),0) AS reserved_micros,
               coalesce(sum(actions),0) AS actions,
               coalesce(sum(active),0) AS active
        FROM budgets
    ) u WHERE p.limit_micros IS NOT NULL;
PRAGMA user_version=4;
