CREATE TABLE IF NOT EXISTS local_workers (
    thread TEXT PRIMARY KEY NOT NULL REFERENCES threads(id),
    actor TEXT UNIQUE NOT NULL REFERENCES actors(id),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
CREATE TABLE IF NOT EXISTS local_runs (
    request INTEGER PRIMARY KEY REFERENCES messages(seq),
    thread TEXT NOT NULL REFERENCES local_workers(thread),
    status TEXT NOT NULL CHECK(status IN ('queued','completed','released')),
    reply TEXT UNIQUE REFERENCES messages(id),
    completed_at INTEGER,
    CHECK((status='completed')=(reply IS NOT NULL)),
    CHECK((status='completed')=(completed_at IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS run_history ON local_runs(thread,request);
CREATE INDEX IF NOT EXISTS run_status ON local_runs(thread,status);
CREATE INDEX IF NOT EXISTS queued_work ON local_runs(thread,request) WHERE status='queued';
PRAGMA user_version=2;
