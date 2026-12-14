-- Encrypted library. Everything meaningful lives inside `payload`.
CREATE TABLE records (
    id       BLOB    NOT NULL PRIMARY KEY,
    kind     TEXT    NOT NULL,
    payload  BLOB,
    revision INTEGER NOT NULL DEFAULT 1,
    deleted  INTEGER NOT NULL DEFAULT 0,
    CHECK (deleted = 1 OR payload IS NOT NULL)
) STRICT;
CREATE INDEX records_by_kind ON records (kind) WHERE deleted = 0;

-- Vault header and non-sensitive preferences.
CREATE TABLE settings (
    name  TEXT NOT NULL PRIMARY KEY,
    value BLOB NOT NULL
) STRICT;
