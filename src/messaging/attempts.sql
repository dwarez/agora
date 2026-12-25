ALTER TABLE messages ADD COLUMN attempt INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN withdrawal TEXT CHECK(withdrawal IS NULL OR (kind='request' AND status='acked' AND claimed_by IS NULL));
UPDATE messages SET attempt=1 WHERE claimed_by IS NOT NULL;
PRAGMA user_version=7;
