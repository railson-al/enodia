-- Who registered a device and who revoked it. NULL means the setup token
-- or the operator's command line.
ALTER TABLE devices ADD COLUMN added_by BLOB;
ALTER TABLE devices ADD COLUMN revoked_by BLOB;

-- Control envelopes (membership and keys) are never compacted. Rows written
-- before this column existed are classified by the server when it starts.
ALTER TABLE log ADD COLUMN control INTEGER NOT NULL DEFAULT 0;
