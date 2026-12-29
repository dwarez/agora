CREATE TABLE memory_field (
    id TEXT PRIMARY KEY NOT NULL,
    nonce BLOB UNIQUE,
    project BLOB NOT NULL,
    day TEXT NOT NULL,
    opened INTEGER NOT NULL,
    result TEXT CHECK (result IS NULL OR json_valid(result))
);
CREATE TABLE memory_field_sessions (
    digest BLOB PRIMARY KEY NOT NULL,
    attempt TEXT NOT NULL REFERENCES memory_field(id),
    position INTEGER NOT NULL,
    UNIQUE(attempt, position)
);
PRAGMA user_version=11;
