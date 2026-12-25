CREATE TABLE IF NOT EXISTS facts (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    thread TEXT NOT NULL REFERENCES threads(id),
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    source TEXT,
    revision INTEGER NOT NULL CHECK(revision > 0),
    actor TEXT NOT NULL REFERENCES actors(id),
    created_at INTEGER NOT NULL,
    searchable TEXT,
    UNIQUE(thread, key, revision)
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS current_fact ON facts(thread, key) WHERE searchable IS NOT NULL;
CREATE INDEX IF NOT EXISTS recent_facts ON facts(thread, seq) WHERE searchable IS NOT NULL;

CREATE TABLE IF NOT EXISTS traces (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    thread TEXT NOT NULL REFERENCES threads(id),
    title TEXT NOT NULL,
    actor TEXT NOT NULL REFERENCES actors(id),
    created_at INTEGER NOT NULL,
    jsonl TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS recent_traces ON traces(thread, seq);
