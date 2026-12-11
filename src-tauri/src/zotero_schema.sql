CREATE TABLE zotero_runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source_id TEXT NOT NULL,
    started_at INTEGER NOT NULL DEFAULT (unixepoch()),
    rolled_back_at INTEGER
);

CREATE INDEX zotero_runs_by_source ON zotero_runs(source_id, id DESC);

CREATE TABLE zotero_item_map (
    source_id TEXT NOT NULL,
    source_item_id INTEGER NOT NULL,
    source_key TEXT NOT NULL,
    item_id INTEGER NOT NULL UNIQUE REFERENCES items(id) ON DELETE CASCADE,
    run_id INTEGER NOT NULL REFERENCES zotero_runs(id),
    rollback_signature TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (source_id, source_item_id, source_key)
) WITHOUT ROWID;

CREATE TABLE zotero_attachment_map (
    source_id TEXT NOT NULL,
    source_item_id INTEGER NOT NULL,
    source_key TEXT NOT NULL,
    attachment_id INTEGER NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    run_id INTEGER NOT NULL REFERENCES zotero_runs(id),
    created INTEGER NOT NULL CHECK (created IN (0, 1)),
    PRIMARY KEY (source_id, source_item_id, source_key)
) WITHOUT ROWID;

CREATE TABLE zotero_groups_created (
    run_id INTEGER NOT NULL REFERENCES zotero_runs(id),
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    original_name TEXT NOT NULL,
    PRIMARY KEY (run_id, group_id)
) WITHOUT ROWID;

CREATE TABLE zotero_run_entries (
    id INTEGER PRIMARY KEY,
    run_id INTEGER NOT NULL REFERENCES zotero_runs(id),
    source_item_id INTEGER NOT NULL,
    source_key TEXT NOT NULL,
    entity TEXT NOT NULL CHECK (entity IN ('item', 'attachment')),
    status TEXT NOT NULL CHECK (status IN ('imported', 'existing', 'skipped', 'failed')),
    message TEXT NOT NULL DEFAULT ''
);

CREATE INDEX zotero_run_entries_by_run ON zotero_run_entries(run_id, id);
