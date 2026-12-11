-- A receive preference belongs to one receiving replica. On backup restore,
-- the new replica can reuse the history and cursors with its own preferences.
CREATE TABLE sync_paused_peers (
    local_id TEXT NOT NULL,
    peer_id TEXT NOT NULL CHECK (peer_id <> local_id),
    PRIMARY KEY (local_id, peer_id)
) WITHOUT ROWID;

PRAGMA user_version = 6;
