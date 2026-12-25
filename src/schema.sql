CREATE TABLE IF NOT EXISTS threads (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS actors (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    thread TEXT REFERENCES threads(id),
    token_hash BLOB UNIQUE,
    revoked INTEGER NOT NULL DEFAULT 0,
    topics TEXT NOT NULL DEFAULT '[]',
    harness TEXT,
    last_seen INTEGER
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS active_names ON actors(thread, name COLLATE NOCASE) WHERE revoked=0;
INSERT OR IGNORE INTO actors(id,name) VALUES ('owner','You');
CREATE TABLE IF NOT EXISTS connections (
    id TEXT PRIMARY KEY NOT NULL,
    actor TEXT NOT NULL UNIQUE REFERENCES actors(id),
    session TEXT NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS expiry ON connections(expires);
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    thread TEXT NOT NULL REFERENCES threads(id),
    actor TEXT NOT NULL REFERENCES actors(id),
    kind TEXT NOT NULL,
    detail TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS journal ON events(thread,seq);
CREATE TABLE IF NOT EXISTS receipts (
    actor TEXT NOT NULL REFERENCES actors(id),
    nonce TEXT NOT NULL,
    op TEXT NOT NULL,
    digest BLOB NOT NULL,
    response TEXT NOT NULL,
    PRIMARY KEY (actor,nonce)
) STRICT;
CREATE TABLE IF NOT EXISTS messages (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    thread TEXT NOT NULL REFERENCES threads(id),
    actor TEXT NOT NULL REFERENCES actors(id),
    kind TEXT NOT NULL CHECK(kind IN ('event','request','direct')),
    topic TEXT NOT NULL,
    body TEXT NOT NULL,
    recipient TEXT REFERENCES actors(id),
    reply_to TEXT REFERENCES messages(id),
    created_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('open','claimed','acked','uncertain','published')),
    claimed_by TEXT REFERENCES actors(id),
    connection TEXT,
    CHECK((kind='direct')=(recipient IS NOT NULL))
) STRICT;
CREATE INDEX IF NOT EXISTS timeline ON messages(thread,seq);
CREATE INDEX IF NOT EXISTS queue ON messages(thread,status,seq);
CREATE INDEX IF NOT EXISTS owner_inbox ON messages(thread) WHERE recipient='owner' AND status='open';
CREATE INDEX IF NOT EXISTS assigned ON messages(claimed_by) WHERE status='claimed';
CREATE TABLE IF NOT EXISTS deliveries (
    message TEXT NOT NULL REFERENCES messages(id),
    actor TEXT NOT NULL REFERENCES actors(id),
    acked INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (message,actor)
) STRICT;
CREATE INDEX IF NOT EXISTS pending ON deliveries(actor,message) WHERE acked=0;
CREATE TABLE IF NOT EXISTS candidates (
    actor TEXT NOT NULL REFERENCES actors(id),
    request INTEGER NOT NULL REFERENCES messages(seq),
    PRIMARY KEY (actor,request)
) STRICT;
CREATE INDEX IF NOT EXISTS request_candidates ON candidates(request);
CREATE TRIGGER IF NOT EXISTS close_request AFTER UPDATE OF status ON messages
WHEN NEW.kind='request' AND NEW.status='acked'
BEGIN
    DELETE FROM candidates WHERE request=NEW.seq;
END;
PRAGMA application_id=1095192402;
PRAGMA user_version=1;
