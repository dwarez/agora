CREATE TABLE IF NOT EXISTS budgets (
    thread TEXT PRIMARY KEY NOT NULL REFERENCES threads(id),
    limit_micros INTEGER NOT NULL CHECK(limit_micros >= 0),
    spent_micros INTEGER NOT NULL DEFAULT 0 CHECK(spent_micros >= 0),
    reserved_micros INTEGER NOT NULL DEFAULT 0 CHECK(reserved_micros >= 0),
    expires_at INTEGER NOT NULL,
    max_actions INTEGER NOT NULL CHECK(max_actions > 0),
    actions INTEGER NOT NULL DEFAULT 0 CHECK(actions BETWEEN 0 AND max_actions),
    max_parallel INTEGER NOT NULL CHECK(max_parallel > 0),
    active INTEGER NOT NULL DEFAULT 0 CHECK(active BETWEEN 0 AND max_parallel),
    paused INTEGER NOT NULL DEFAULT 0 CHECK(paused IN (0,1)),
    CHECK(spent_micros + reserved_micros <= limit_micros)
) STRICT;

CREATE TABLE IF NOT EXISTS charges (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    thread TEXT NOT NULL REFERENCES budgets(thread),
    actor TEXT NOT NULL REFERENCES actors(id),
    label TEXT NOT NULL,
    amount_micros INTEGER NOT NULL CHECK(amount_micros > 0),
    actual_micros INTEGER CHECK(actual_micros BETWEEN 0 AND amount_micros),
    status TEXT NOT NULL DEFAULT 'reserved' CHECK(status IN ('reserved','uncertain','settled')),
    created_at INTEGER NOT NULL,
    settled_at INTEGER,
    CHECK((status = 'settled') = (actual_micros IS NOT NULL)),
    CHECK((status = 'settled') = (settled_at IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS open_charges ON charges(thread,seq) WHERE status != 'settled';
CREATE INDEX IF NOT EXISTS uncertain_charges ON charges(thread) WHERE status = 'uncertain';
CREATE INDEX IF NOT EXISTS settled_charges ON charges(thread,settled_at,seq) WHERE status = 'settled';

CREATE TABLE IF NOT EXISTS routing_rules (
    thread TEXT PRIMARY KEY NOT NULL REFERENCES threads(id),
    pattern TEXT NOT NULL,
    topic TEXT NOT NULL
) STRICT;
