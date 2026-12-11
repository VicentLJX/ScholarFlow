use crate::{library::Result, metadata_sync::valid_id, Library, LibraryError};
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDevices {
    pub local_id: String,
    pub peers: Vec<SyncPeer>,
}

#[derive(Debug, Serialize)]
pub struct SyncPeer {
    pub id: String,
    pub paused: bool,
}

impl Library {
    pub fn sync_devices(&self) -> Result<SyncDevices> {
        let mut query = self.db.prepare(
            "SELECT peer.id, paused.peer_id IS NOT NULL
             FROM (
                 SELECT device_id AS id FROM metadata_inbound_cursors
                 UNION SELECT DISTINCT device_id FROM metadata_outbox WHERE device_id <> ?1
                 UNION SELECT peer_id FROM sync_paused_peers WHERE local_id = ?1
             ) AS peer
             LEFT JOIN sync_paused_peers AS paused ON paused.local_id = ?1 AND paused.peer_id = peer.id
             WHERE peer.id <> ?1
             ORDER BY peer.id",
        )?;
        let rows = query.query_map([&self.replica_id], |row| {
            Ok(SyncPeer {
                id: row.get(0)?,
                paused: row.get(1)?,
            })
        })?;
        let peers = rows.collect::<rusqlite::Result<_>>()?;
        Ok(SyncDevices {
            local_id: self.replica_id.clone(),
            peers,
        })
    }

    pub fn set_sync_device_paused(&self, peer_id: &str, paused: bool) -> Result<()> {
        if !valid_id(peer_id) || peer_id == self.replica_id {
            return Err(LibraryError::new("请选择有效的其他副本。"));
        }
        let sql = if paused {
            "INSERT INTO sync_paused_peers(local_id, peer_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM sync_paused_peers WHERE local_id = ?1 AND peer_id = ?2"
        };
        self.db.execute(sql, params![self.replica_id, peer_id])?;
        Ok(())
    }
}

pub(crate) fn is_peer_paused(db: &Connection, local_id: &str, peer_id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sync_paused_peers WHERE local_id = ?1 AND peer_id = ?2)",
        params![local_id, peer_id],
        |row| row.get(0),
    )?)
}
