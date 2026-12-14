CREATE TABLE meta (
    name  TEXT NOT NULL PRIMARY KEY,
    value BLOB NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE devices (
    id         BLOB    NOT NULL PRIMARY KEY,
    keys       BLOB    NOT NULL,
    revoked    INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Only a hash is kept, so a copy of the database gives no access.
CREATE TABLE tokens (
    hash       BLOB    NOT NULL PRIMARY KEY,
    device_id  BLOB    NOT NULL REFERENCES devices (id),
    expires_at INTEGER NOT NULL
) STRICT;

CREATE TABLE log (
    position  INTEGER PRIMARY KEY AUTOINCREMENT,
    op_id     BLOB    NOT NULL UNIQUE,
    entity_id BLOB    NOT NULL,
    device_id BLOB    NOT NULL,
    sequence  INTEGER NOT NULL,
    version   BLOB    NOT NULL,
    envelope  BLOB    NOT NULL,
    UNIQUE (device_id, sequence)
) STRICT;
CREATE INDEX log_by_entity ON log (entity_id);
