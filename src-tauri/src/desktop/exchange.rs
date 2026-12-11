use super::{message, with_library, CmdResult, SharedLibrary};
use crate::{
    bibliography::{BibliographyFormat, BibliographyImport},
    zotero::{ZoteroPlan, ZoteroPreview, ZoteroReport},
};
use serde::Serialize;
#[cfg(debug_assertions)]
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};

fn import_dialog(app: &AppHandle) -> FileDialogBuilder<tauri::Wry> {
    let dialog = app.dialog().file();
    #[cfg(debug_assertions)]
    let dialog = match std::env::var_os("SCHOLARFLOW_DEV_PICKER_DIR") {
        Some(path) => dialog.set_directory(PathBuf::from(path)),
        None => dialog,
    };
    dialog
}

fn format_details(format: &BibliographyFormat) -> (&'static str, &'static str, &'static str) {
    match format {
        BibliographyFormat::Bibtex => ("BibTeX", "bib", "ScholarFlow.bib"),
        BibliographyFormat::Ris => ("RIS", "ris", "ScholarFlow.ris"),
    }
}

#[tauri::command]
pub(super) async fn import_bibliography(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
    format: BibliographyFormat,
) -> CmdResult<Option<BibliographyImport>> {
    let (name, extension, _) = format_details(&format);
    let file = tauri::async_runtime::spawn_blocking(move || {
        import_dialog(&app)
            .add_filter(name, &[extension])
            .blocking_pick_file()
    })
    .await
    .map_err(message)?;
    let Some(file) = file else { return Ok(None) };
    let path = file.into_path().map_err(message)?;
    with_library(state, move |lib| {
        lib.import_bibliography(&path, format)
            .map(Some)
            .map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn export_bibliography(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
    ids: Vec<i64>,
    format: BibliographyFormat,
) -> CmdResult<bool> {
    if ids.is_empty() {
        return Err("当前没有可导出的文献。".into());
    }
    let (name, extension, filename) = format_details(&format);
    let target = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app
            .dialog()
            .file()
            .add_filter(name, &[extension])
            .set_file_name(filename);
        #[cfg(debug_assertions)]
        let dialog = match std::env::var_os("SCHOLARFLOW_DEV_EXPORT_DIR") {
            Some(path) => dialog.set_directory(PathBuf::from(path)),
            None => dialog,
        };
        dialog.blocking_save_file()
    })
    .await
    .map_err(message)?;
    let Some(target) = target else {
        return Ok(false);
    };
    let path = target.into_path().map_err(message)?;
    with_library(state, move |lib| {
        lib.export_bibliography(&ids, &path, format)
            .map_err(message)
    })
    .await?;
    Ok(true)
}

#[tauri::command]
pub(super) async fn formatted_citation(
    state: State<'_, SharedLibrary>,
    id: i64,
) -> CmdResult<String> {
    with_library(state, move |lib| {
        lib.formatted_citation(id).map_err(message)
    })
    .await
}

#[derive(Default)]
pub(super) struct PendingZotero {
    generation: u32,
    current: Option<ZoteroPlan>,
}

#[derive(Serialize)]
pub(super) struct ZoteroSelection {
    token: u32,
    preview: ZoteroPreview,
}

#[tauri::command]
pub(super) async fn preview_zotero(
    app: AppHandle,
    pending: State<'_, Mutex<PendingZotero>>,
) -> CmdResult<Option<ZoteroSelection>> {
    let token = {
        let mut pending = pending.lock().map_err(message)?;
        pending.current = None;
        pending.generation = pending.generation.wrapping_add(1);
        pending.generation
    };
    let plan = tauri::async_runtime::spawn_blocking(move || {
        let file = import_dialog(&app)
            .add_filter("Zotero SQLite", &["sqlite"])
            .blocking_pick_file();
        let Some(file) = file else { return Ok(None) };
        let path = file.into_path().map_err(message)?;
        ZoteroPlan::read(&path).map(Some).map_err(message)
    })
    .await
    .map_err(message)??;
    let Some(plan) = plan else { return Ok(None) };
    let preview = plan.preview();
    let mut pending = pending.lock().map_err(message)?;
    if pending.generation != token {
        return Err("已有更新的迁移预览，请重新打开。".into());
    }
    pending.current = Some(plan);
    Ok(Some(ZoteroSelection { token, preview }))
}

#[tauri::command]
pub(super) async fn execute_zotero(
    state: State<'_, SharedLibrary>,
    pending: State<'_, Mutex<PendingZotero>>,
    token: u32,
) -> CmdResult<ZoteroReport> {
    let plan = {
        let mut pending = pending.lock().map_err(message)?;
        if pending.generation != token {
            return Err("迁移预览已过期，请重新选择 Zotero 数据库。".into());
        }
        pending
            .current
            .take()
            .ok_or_else(|| "请先预览 Zotero 数据库。".to_owned())?
    };
    with_library(state, move |lib| lib.execute_zotero(&plan).map_err(message)).await
}

#[tauri::command]
pub(super) async fn rollback_zotero(
    state: State<'_, SharedLibrary>,
    run_id: i64,
) -> CmdResult<usize> {
    with_library(state, move |lib| {
        lib.rollback_zotero(run_id).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn latest_zotero_report(
    state: State<'_, SharedLibrary>,
) -> CmdResult<Option<ZoteroReport>> {
    with_library(state, move |lib| {
        lib.latest_zotero_report().map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) fn discard_zotero(
    pending: State<'_, Mutex<PendingZotero>>,
    token: u32,
) -> CmdResult<()> {
    let mut pending = pending.lock().map_err(message)?;
    if pending.generation == token {
        pending.current = None;
        pending.generation = pending.generation.wrapping_add(1);
    }
    Ok(())
}
