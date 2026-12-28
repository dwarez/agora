CREATE TABLE memory (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),
    thread TEXT REFERENCES threads(id),
    path TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('note','guide','journal','decision','policy','preference','attachment')),
    body TEXT NOT NULL,
    actor TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    current INTEGER NOT NULL CHECK(current IN (0,1)),
    deleted INTEGER NOT NULL CHECK(deleted IN (0,1)),
    collection TEXT NOT NULL DEFAULT '',
    origin TEXT,
    meta TEXT NOT NULL DEFAULT '{}' CHECK(json_valid(meta) AND json_type(meta)='object'),
    UNIQUE(id,revision),
    CHECK(kind NOT IN ('policy','preference') OR (actor='owner' AND thread IS NULL AND collection=''))
) STRICT;
CREATE UNIQUE INDEX memory_head ON memory(id) WHERE current=1;
CREATE UNIQUE INDEX memory_path ON memory(ifnull(thread,''),collection,path) WHERE current=1 AND deleted=0;
CREATE INDEX memory_recent ON memory(thread,seq) WHERE current=1 AND deleted=0;
CREATE INDEX memory_visible_path ON memory(thread,path) WHERE current=1 AND deleted=0;
CREATE VIRTUAL TABLE memory_fts USING fts5(path,body,refs,tokenize='porter unicode61 remove_diacritics 2');
CREATE TRIGGER memory_add AFTER INSERT ON memory WHEN new.current=1 AND new.deleted=0 AND new.kind!='attachment' BEGIN
    INSERT INTO memory_fts(rowid,path,body,refs) VALUES (new.seq,new.path,new.body,
      coalesce(json_extract(new.meta,'$.aliases'),'') || ' ' || coalesce(json_extract(new.meta,'$.links'),'') || ' ' ||
      coalesce(json_extract(new.meta,'$.tags'),'') || ' ' || coalesce(json_extract(new.meta,'$.source'),''));
END;
CREATE TRIGGER memory_retire AFTER UPDATE OF current ON memory WHEN old.current=1 AND new.current=0 BEGIN
    DELETE FROM memory_fts WHERE rowid=old.seq;
END;
INSERT INTO memory_fts(rowid,path,body,refs) SELECT -seq,key,value,source FROM facts WHERE searchable IS NOT NULL;
CREATE TRIGGER memory_fact_add AFTER INSERT ON facts WHEN new.searchable IS NOT NULL BEGIN
    INSERT INTO memory_fts(rowid,path,body,refs) VALUES (-new.seq,new.key,new.value,new.source);
END;
CREATE TRIGGER memory_fact_retire AFTER UPDATE OF searchable ON facts WHEN new.searchable IS NULL BEGIN
    DELETE FROM memory_fts WHERE rowid=-old.seq;
END;
CREATE TRIGGER memory_fact_remove AFTER DELETE ON facts BEGIN
    DELETE FROM memory_fts WHERE rowid=-old.seq;
END;
CREATE TABLE memory_sessions (
    seq INTEGER PRIMARY KEY,
    thread TEXT REFERENCES threads(id),
    session TEXT NOT NULL,
    actor TEXT NOT NULL REFERENCES actors(id),
    created_at INTEGER NOT NULL,
    bytes INTEGER NOT NULL,
    items TEXT NOT NULL CHECK(json_valid(items))
) STRICT;
CREATE INDEX memory_session_thread ON memory_sessions(thread,seq);
PRAGMA user_version=9;
