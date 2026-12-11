-- Normalized point inside the saved page. Existing progress resumes at page start.
ALTER TABLE reading_progress ADD COLUMN position_json TEXT;

PRAGMA user_version = 9;
