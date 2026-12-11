use super::{message, snapshots::choose_folder, with_library, CmdResult, SharedLibrary};
use crate::{
    metadata_sync::MetadataConflict,
    metadata_transport::{exchange_metadata, DirectoryTransport, MetadataExchangeReport},
};
use tauri::{AppHandle, State};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RemoteSyncAvailability {
    available: bool,
    can_remember: bool,
}

#[tauri::command]
pub(super) fn remote_sync_available() -> RemoteSyncAvailability {
    RemoteSyncAvailability {
        available: cfg!(all(feature = "remote-sync", desktop)),
        can_remember: cfg!(all(feature = "remote-sync", desktop, target_os = "macos")),
    }
}

#[tauri::command]
pub(super) async fn sync_local_metadata(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
) -> CmdResult<Option<MetadataExchangeReport>> {
    let Some(folder) =
        choose_folder(app, "选择独立的同步包目录", "SCHOLARFLOW_DEV_SYNC_DIR").await?
    else {
        return Ok(None);
    };
    with_library(state, move |library| {
        let folder = folder.canonicalize().map_err(message)?;
        let active = library
            .blobs
            .parent()
            .ok_or("无法确定当前文献库目录。")?
            .canonicalize()
            .map_err(message)?;
        if folder.starts_with(&active) || active.starts_with(&folder) {
            return Err("请选择独立于当前文献库的同步包目录。".to_owned());
        }
        let mut transport = DirectoryTransport::open(&folder).map_err(message)?;
        exchange_metadata(library, &mut transport)
            .map(Some)
            .map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn list_metadata_conflicts(
    state: State<'_, SharedLibrary>,
) -> CmdResult<Vec<MetadataConflict>> {
    with_library(state, |library| {
        library.metadata_conflicts().map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn list_sync_devices(
    state: State<'_, SharedLibrary>,
) -> CmdResult<crate::sync_devices::SyncDevices> {
    with_library(state, |library| library.sync_devices().map_err(message)).await
}

#[tauri::command]
pub(super) async fn set_sync_device_paused(
    state: State<'_, SharedLibrary>,
    id: String,
    paused: bool,
) -> CmdResult<crate::sync_devices::SyncDevices> {
    with_library(state, move |library| {
        library
            .set_sync_device_paused(&id, paused)
            .map_err(message)?;
        library.sync_devices().map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn resolve_metadata_conflict(
    state: State<'_, SharedLibrary>,
    operation_id: String,
    use_incoming: bool,
) -> CmdResult<Vec<MetadataConflict>> {
    with_library(state, move |library| {
        library
            .resolve_conflict(&operation_id, use_incoming)
            .and_then(|()| library.metadata_conflicts())
            .map_err(message)
    })
    .await
}

#[cfg(all(feature = "remote-sync", desktop))]
#[derive(serde::Deserialize)]
#[serde(
    tag = "provider",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum RemoteTarget {
    WebDav {
        endpoint: String,
        username: String,
        password: String,
    },
    S3 {
        endpoint: String,
        bucket: String,
        region: String,
        access_id: String,
        secret: String,
    },
}

#[cfg(all(feature = "remote-sync", desktop))]
impl RemoteTarget {
    fn split(self) -> (crate::remote_profile::RemoteProfile, String) {
        use crate::remote_profile::RemoteProfile;
        match self {
            Self::WebDav {
                endpoint,
                username,
                password,
            } => (RemoteProfile::WebDav { endpoint, username }, password),
            Self::S3 {
                endpoint,
                bucket,
                region,
                access_id,
                secret,
            } => (
                RemoteProfile::S3 {
                    endpoint,
                    bucket,
                    region,
                    access_id,
                },
                secret,
            ),
        }
    }
}

#[cfg(all(feature = "remote-sync", desktop))]
fn secret_store() -> Box<dyn crate::remote_profile::SecretStore + Send> {
    #[cfg(target_os = "macos")]
    return Box::new(crate::remote_profile::KeychainStore);
    #[cfg(not(target_os = "macos"))]
    return Box::new(crate::remote_profile::MemoryStore::default());
}

#[cfg(all(feature = "remote-sync", desktop))]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedRemote {
    profile: crate::remote_profile::RemoteProfile,
    has_secret: bool,
}

#[cfg(all(feature = "remote-sync", desktop))]
#[tauri::command]
pub(super) async fn saved_remote_profile(
    homes: State<'_, super::snapshots::LibraryHomes>,
    state: State<'_, SharedLibrary>,
) -> CmdResult<Option<SavedRemote>> {
    let root = homes.active.clone().ok_or("当前文献库不可用。")?;
    let replica = with_library(state, |library| Ok(library.replica_id.clone())).await?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(profile) = crate::remote_profile::load_profile(&root).map_err(message)? else {
            return Ok(None);
        };
        let has_secret =
            crate::remote_profile::saved_secret(&root, secret_store().as_ref(), &replica, &profile)
                .map_err(message)?
                .is_some();
        Ok(Some(SavedRemote {
            profile,
            has_secret,
        }))
    })
    .await
    .map_err(message)?
}

#[cfg(all(feature = "remote-sync", desktop))]
#[tauri::command]
pub(super) async fn forget_remote_profile(
    homes: State<'_, super::snapshots::LibraryHomes>,
    state: State<'_, SharedLibrary>,
) -> CmdResult<()> {
    let root = homes.active.clone().ok_or("当前文献库不可用。")?;
    let replica = with_library(state, |library| Ok(library.replica_id.clone())).await?;
    tauri::async_runtime::spawn_blocking(move || {
        crate::remote_profile::forget(&root, secret_store().as_ref(), &replica).map_err(message)
    })
    .await
    .map_err(message)?
}

/// An empty password or secret can use the credential for an exact saved profile.
/// With `remember`, the settings and secret are saved only after a successful sync.
#[cfg(all(feature = "remote-sync", desktop))]
#[tauri::command]
pub(super) async fn sync_remote_metadata(
    homes: State<'_, super::snapshots::LibraryHomes>,
    target: RemoteTarget,
    remember: bool,
) -> CmdResult<MetadataExchangeReport> {
    use crate::{
        metadata_transport::RemoteMetadataTransport,
        remote_profile::{self, RemoteProfile},
        Library,
    };

    if remember && !remote_sync_available().can_remember {
        return Err("当前平台暂不支持保存同步凭据。".to_owned());
    }
    let root = homes.active.clone().ok_or("当前文献库不可用。")?;
    tauri::async_runtime::spawn_blocking(move || {
        // Use a separate SQLite connection so a slow server leaves local reads available.
        let mut library = Library::open(&root).map_err(message)?;
        let store = secret_store();
        let (profile, mut secret) = target.split();
        if secret.is_empty() {
            secret =
                remote_profile::saved_secret(&root, store.as_ref(), &library.replica_id, &profile)
                    .map_err(message)?
                    .ok_or("没有与当前远端设置匹配的凭据，请填写密码或密钥。")?;
        }
        let mut transport = match &profile {
            RemoteProfile::WebDav { endpoint, username } => {
                RemoteMetadataTransport::webdav(endpoint, username, &secret)
            }
            RemoteProfile::S3 {
                endpoint,
                bucket,
                region,
                access_id,
            } => RemoteMetadataTransport::s3(endpoint, bucket, region, access_id, &secret),
        }
        .map_err(message)?;
        let report = exchange_metadata(&mut library, &mut transport).map_err(message)?;
        if remember {
            remote_profile::remember(
                &root,
                store.as_ref(),
                &library.replica_id,
                &profile,
                &secret,
            )
            .map_err(message)?;
        }
        Ok(report)
    })
    .await
    .map_err(message)?
}
