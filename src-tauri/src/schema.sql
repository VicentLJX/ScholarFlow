CREATE TABLE items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    authors TEXT NOT NULL DEFAULT '',
    year INTEGER CHECK (year BETWEEN 1 AND 9999),
    publication TEXT NOT NULL DEFAULT '',
    doi TEXT NOT NULL DEFAULT '',
    abstract_text TEXT NOT NULL DEFAULT '',
    favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    added_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL UNIQUE CHECK (
        length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'
    ),
    filename TEXT NOT NULL,
    byte_size INTEGER NOT NULL CHECK (byte_size >= 5)
);

CREATE INDEX attachments_by_item ON attachments(item_id);

CREATE TABLE groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL CHECK (kind IN ('collection', 'tag')),
    name TEXT NOT NULL COLLATE NOCASE,
    UNIQUE(kind, name)
);

CREATE TABLE item_groups (
    item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
    group_id INTEGER NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, group_id)
) WITHOUT ROWID;

CREATE INDEX members_by_group ON item_groups(group_id, item_id);

PRAGMA user_version = 1;
