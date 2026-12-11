use super::{message, with_library, CmdResult, SharedLibrary};
use crate::backup::{self, BackupReceipt, CopyInfo};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, State};
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;

const BACKUP_PICKER: &str = "SCHOLARFLOW_DEV_BACKUP_DIR";

pub(super) struct LibraryHomes {
    pub base: CmdResult<PathBuf>,
    pub active: Option<PathBuf>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BackupStatus {
    copies: Vec<CopyInfo>,
    active_id: Option<String>,
    next_id: Option<String>,
    selection_warning: Option<String>,
}

#[tauri::command]
pub(super) async fn backup_status(homes: State<'_, LibraryHomes>) -> CmdResult<BackupStatus> {
    let base = homes.base.as_ref().map_err(Clone::clone)?.clone();
    let active = homes.active.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let copies = backup::list_copies(&base).map_err(message)?;
        let active_id = copies
            .iter()
            .find(|copy| Some(&copy.path) == active.as_ref())
            .map(|copy| copy.id.clone());
        let (next_id, selection_warning) = match backup::selected_copy(&base) {
            Ok(path) => (
                copies
                    .iter()
                    .find(|copy| copy.path == path)
                    .map(|copy| copy.id.clone()),
                None,
            ),
            Err(error) => (None, Some(message(error))),
        };
        Ok(BackupStatus {
            copies,
            active_id,
            next_id,
            selection_warning,
        })
    })
    .await
    .map_err(message)?
}

#[tauri::command]
pub(super) async fn create_local_backup(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
) -> CmdResult<Option<BackupReceipt>> {
    let Some(folder) = choose_folder(app, "选择备份保存位置", BACKUP_PICKER).await? else {
        return Ok(None);
    };
    with_library(state, move |library| {
        library.create_backup(&folder).map(Some).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn restore_local_backup(
    app: AppHandle,
    homes: State<'_, LibraryHomes>,
) -> CmdResult<Option<CopyInfo>> {
    let base = homes.base.as_ref().map_err(Clone::clone)?.clone();
    let Some(folder) = choose_folder(
        app,
        "选择含 manifest.json 的 ScholarFlow 备份目录",
        BACKUP_PICKER,
    )
    .await?
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        backup::restore_backup(&folder, &base)
            .map(Some)
            .map_err(message)
    })
    .await
    .map_err(message)?
}

#[tauri::command]
pub(super) async fn set_next_library(homes: State<'_, LibraryHomes>, id: String) -> CmdResult<()> {
    let base = homes.base.as_ref().map_err(Clone::clone)?.clone();
    tauri::async_runtime::spawn_blocking(move || backup::schedule_copy(&base, &id).map_err(message))
        .await
        .map_err(message)?
}

#[cfg(desktop)]
pub(super) async fn choose_folder(
    app: AppHandle,
    title: &'static str,
    _debug_directory: &'static str,
) -> CmdResult<Option<PathBuf>> {
    tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file().set_title(title);
        #[cfg(debug_assertions)]
        let dialog = match std::env::var_os(_debug_directory) {
            Some(path) => dialog.set_directory(PathBuf::from(path)),
            None => dialog,
        };
        dialog
            .blocking_pick_folder()
            .map(|folder| folder.into_path().map_err(message))
            .transpose()
    })
    .await
    .map_err(message)?
}

#[cfg(not(desktop))]
pub(super) async fn choose_folder(
    _app: AppHandle,
    _title: &'static str,
    _debug_directory: &'static str,
) -> CmdResult<Option<PathBuf>> {
    Err("选择本机目录目前需要桌面端。".to_owned())
}
