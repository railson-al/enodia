-- Causal history of each record. NULL until sync is enabled.
ALTER TABLE records ADD COLUMN version BLOB;

-- Encrypted envelopes that no later change replaced. `position` is this
-- device's own order, used as the cursor when a peer or server reads it.
CREATE TABLE sync_log (
    position  INTEGER PRIMARY KEY AUTOINCREMENT,
    op_id     BLOB    NOT NULL UNIQUE,
    entity_id BLOB    NOT NULL,
    control   INTEGER NOT NULL,
    device_id BLOB    NOT NULL,
    sequence  INTEGER NOT NULL,
    version   BLOB    NOT NULL,
    envelope  BLOB    NOT NULL,
    origin    TEXT,
    UNIQUE (device_id, sequence)
) STRICT;
CREATE INDEX sync_log_by_entity ON sync_log (entity_id);

-- Concurrent versions waiting for the user. Payloads are sealed by the vault.
CREATE TABLE sync_conflicts (
    op_id     BLOB NOT NULL PRIMARY KEY,
    entity_id BLOB NOT NULL,
    device_id BLOB NOT NULL,
    version   BLOB NOT NULL,
    payload   BLOB NOT NULL
) STRICT;
CREATE INDEX sync_conflicts_by_entity ON sync_conflicts (entity_id);

-- Changes whose author or key is not known yet.
CREATE TABLE sync_quarantine (
    op_id    BLOB NOT NULL PRIMARY KEY,
    envelope BLOB NOT NULL,
    origin   TEXT NOT NULL
) STRICT;

CREATE TABLE sync_remotes (
    name        TEXT    NOT NULL PRIMARY KEY,
    log_id      BLOB,
    pull_cursor INTEGER NOT NULL DEFAULT 0,
    push_cursor INTEGER NOT NULL DEFAULT 0
) STRICT;
