CREATE TABLE ai_matrix_entries (
    id INTEGER PRIMARY KEY,
    attachment_id INTEGER NOT NULL REFERENCES attachments(id) ON DELETE CASCADE,
    page INTEGER NOT NULL CHECK (page > 0),
    quote TEXT NOT NULL,
    fields_json TEXT NOT NULL
);
CREATE INDEX ai_matrix_by_attachment ON ai_matrix_entries(attachment_id);

PRAGMA user_version = 7;
