CREATE TABLE metadata_sync_identity (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    library_id TEXT NOT NULL UNIQUE
);
INSERT INTO metadata_sync_identity (singleton, library_id)
VALUES (1, (SELECT value FROM new_uuid));

CREATE TABLE metadata_outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    operation_id TEXT NOT NULL UNIQUE,
    device_id TEXT NOT NULL,
    item_uuid TEXT NOT NULL,
    base_sha256 TEXT NOT NULL,
    value_json TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX metadata_outbox_by_replica ON metadata_outbox(device_id, seq);

CREATE TABLE metadata_inbound_cursors (
    device_id TEXT PRIMARY KEY,
    through_seq INTEGER NOT NULL CHECK (through_seq >= 0)
) WITHOUT ROWID;

CREATE TABLE metadata_received (
    operation_id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    change_sha256 TEXT NOT NULL,
    UNIQUE(device_id, seq)
) WITHOUT ROWID;

CREATE TABLE metadata_conflicts (
    operation_id TEXT PRIMARY KEY REFERENCES metadata_received(operation_id),
    item_uuid TEXT NOT NULL,
    local_json TEXT,
    incoming_json TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

PRAGMA user_version = 4;
