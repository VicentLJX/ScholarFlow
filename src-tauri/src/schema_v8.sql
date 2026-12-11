-- Per-field evidence for whole-document extraction: JSON array of {field, page, quote}.
-- NULL for single-selection entries, whose page and quote cover every field.
ALTER TABLE ai_matrix_entries ADD COLUMN evidence_json TEXT;

PRAGMA user_version = 8;
