-- Outgoing operations beyond metadata edits. Existing v4 rows remain edits.
-- Operation kinds are validated in Rust, so new kinds need no table rebuild.
ALTER TABLE metadata_outbox ADD COLUMN kind TEXT NOT NULL DEFAULT 'edit';

-- A synced reference may arrive before its content object is downloaded.
ALTER TABLE attachments ADD COLUMN present INTEGER NOT NULL DEFAULT 1
    CHECK (present IN (0, 1));
CREATE INDEX attachments_pending ON attachments(present, id) WHERE present = 0;

-- Conflicts for item creation keep metadata; attachment conflicts keep the reference.
ALTER TABLE metadata_conflicts ADD COLUMN kind TEXT NOT NULL DEFAULT 'edit';

-- Deleted item and attachment UUIDs, so a late operation cannot resurrect them.
CREATE TABLE sync_tombstones (
    uuid TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('item', 'attachment', 'group', 'annotation')),
    deleted_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

-- A group created independently on two replicas with the same name is merged:
-- the remote UUID then resolves to the local group.
CREATE TABLE sync_group_aliases (
    uuid TEXT PRIMARY KEY,
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE
) WITHOUT ROWID;

PRAGMA user_version = 5;
