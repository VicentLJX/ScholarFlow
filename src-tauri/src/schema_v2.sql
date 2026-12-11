-- Preserve v1 integer IDs and relational joins while assigning stable identifiers.
CREATE VIEW new_uuid AS
    SELECT lower(printf('%s-%s-4%s-%s%s-%s',
        hex(randomblob(4)), hex(randomblob(2)), substr(hex(randomblob(2)), 2),
        substr('89ab', 1 + abs(random() % 4), 1), substr(hex(randomblob(2)), 2),
        hex(randomblob(6)))) AS value;

ALTER TABLE items ADD COLUMN uuid TEXT;
ALTER TABLE groups ADD COLUMN uuid TEXT;
ALTER TABLE attachments ADD COLUMN uuid TEXT;

-- The correlated WHERE prevents SQLite from reusing a scalar result for all rows.
UPDATE items SET uuid = (SELECT value FROM new_uuid WHERE items.id IS NOT NULL);
UPDATE groups SET uuid = (SELECT value FROM new_uuid WHERE groups.id IS NOT NULL);
UPDATE attachments SET uuid = (SELECT value FROM new_uuid WHERE attachments.id IS NOT NULL);

CREATE UNIQUE INDEX items_uuid ON items(uuid);
CREATE UNIQUE INDEX groups_uuid ON groups(uuid);
CREATE UNIQUE INDEX attachments_uuid ON attachments(uuid);

CREATE TRIGGER items_assign_uuid AFTER INSERT ON items WHEN new.uuid IS NULL BEGIN
    UPDATE items SET uuid = (SELECT value FROM new_uuid) WHERE id = new.id;
END;
CREATE TRIGGER groups_assign_uuid AFTER INSERT ON groups WHEN new.uuid IS NULL BEGIN
    UPDATE groups SET uuid = (SELECT value FROM new_uuid) WHERE id = new.id;
END;
CREATE TRIGGER attachments_assign_uuid AFTER INSERT ON attachments WHEN new.uuid IS NULL BEGIN
    UPDATE attachments SET uuid = (SELECT value FROM new_uuid) WHERE id = new.id;
END;

CREATE VIRTUAL TABLE item_search USING fts5(
    title, authors, publication, doi, abstract_text, year,
    content='items', content_rowid='id', tokenize='trigram'
);

INSERT INTO item_search(item_search) VALUES ('rebuild');

CREATE TRIGGER item_search_insert AFTER INSERT ON items BEGIN
    INSERT INTO item_search(rowid, title, authors, publication, doi, abstract_text, year)
    VALUES (new.id, new.title, new.authors, new.publication, new.doi, new.abstract_text, new.year);
END;
CREATE TRIGGER item_search_delete AFTER DELETE ON items BEGIN
    INSERT INTO item_search(item_search, rowid, title, authors, publication, doi, abstract_text, year)
    VALUES ('delete', old.id, old.title, old.authors, old.publication, old.doi, old.abstract_text, old.year);
END;
CREATE TRIGGER item_search_update
AFTER UPDATE OF title, authors, publication, doi, abstract_text, year ON items BEGIN
    INSERT INTO item_search(item_search, rowid, title, authors, publication, doi, abstract_text, year)
    VALUES ('delete', old.id, old.title, old.authors, old.publication, old.doi, old.abstract_text, old.year);
    INSERT INTO item_search(rowid, title, authors, publication, doi, abstract_text, year)
    VALUES (new.id, new.title, new.authors, new.publication, new.doi, new.abstract_text, new.year);
END;

-- Reading records outlive the item relationship to the immutable content object.
CREATE TABLE reading_progress (
    sha256 TEXT PRIMARY KEY,
    page INTEGER NOT NULL CHECK (page BETWEEN 1 AND 100000),
    zoom REAL CHECK (zoom BETWEEN 0.25 AND 4.0),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE TABLE annotations (
    id TEXT PRIMARY KEY,
    sha256 TEXT NOT NULL,
    page INTEGER NOT NULL CHECK (page BETWEEN 1 AND 100000),
    text TEXT NOT NULL,
    note TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;

CREATE INDEX annotations_by_content ON annotations(sha256, page, created_at);

CREATE TABLE annotation_quads (
    annotation_id TEXT NOT NULL REFERENCES annotations(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    x1 REAL NOT NULL, y1 REAL NOT NULL,
    x2 REAL NOT NULL, y2 REAL NOT NULL,
    x3 REAL NOT NULL, y3 REAL NOT NULL,
    x4 REAL NOT NULL, y4 REAL NOT NULL,
    PRIMARY KEY (annotation_id, ordinal)
) WITHOUT ROWID;

PRAGMA user_version = 2;
