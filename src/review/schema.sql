CREATE TABLE IF NOT EXISTS reviews (
    thread TEXT PRIMARY KEY NOT NULL REFERENCES threads(id),
    through INTEGER NOT NULL REFERENCES events(seq),
    reviewed_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS active_requests ON messages(thread,status) WHERE kind='request' AND status!='acked';
PRAGMA user_version=3;
