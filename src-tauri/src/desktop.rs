#[cfg(feature = "account-sync")]
mod account;
#[cfg(feature = "ai")]
mod ai;
mod exchange;
mod snapshots;
mod sync;

use crate::*;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::{ipc::Response, AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tempfile::TempDir;

type SharedLibrary = Arc<Result<Mutex<Library>, String>>;
type CmdResult<T> = Result<T, String>;

async fn with_library<T: Send + 'static>(
    state: State<'_, SharedLibrary>,
    operation: impl FnOnce(&mut Library) -> CmdResult<T> + Send + 'static,
) -> CmdResult<T> {
    let shared = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let library = shared.as_ref().as_ref().map_err(Clone::clone)?;
        let mut library = library
            .lock()
            .map_err(|_| "文献库暂时不可用。请重启应用。".to_owned())?;
        operation(&mut library)
    })
    .await
    .map_err(message)?
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[tauri::command]
async fn library_snapshot(
    state: State<'_, SharedLibrary>,
    query: String,
    area: Area,
) -> CmdResult<Snapshot> {
    with_library(state, move |lib| {
        lib.snapshot(&query, area).map_err(message)
    })
    .await
}

#[tauri::command]
async fn item_detail(state: State<'_, SharedLibrary>, id: i64) -> CmdResult<Detail> {
    with_library(state, move |lib| lib.detail(id).map_err(message)).await
}

#[tauri::command]
async fn update_metadata(
    state: State<'_, SharedLibrary>,
    id: i64,
    metadata: Metadata,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.update_metadata(id, metadata).map_err(message)
    })
    .await
}

#[tauri::command]
async fn set_favorite(state: State<'_, SharedLibrary>, id: i64, value: bool) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.set_favorite(id, value).map_err(message)
    })
    .await
}

#[tauri::command]
async fn create_group(
    state: State<'_, SharedLibrary>,
    kind: GroupKind,
    name: String,
) -> CmdResult<i64> {
    with_library(state, move |lib| {
        lib.create_group(kind, &name).map_err(message)
    })
    .await
}

#[tauri::command]
async fn rename_group(
    state: State<'_, SharedLibrary>,
    kind: GroupKind,
    id: i64,
    name: String,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.rename_group(kind, id, &name).map_err(message)
    })
    .await
}

#[tauri::command]
async fn remove_group(state: State<'_, SharedLibrary>, kind: GroupKind, id: i64) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.remove_group(kind, id).map_err(message)
    })
    .await
}

#[tauri::command]
async fn set_group(
    state: State<'_, SharedLibrary>,
    id: i64,
    kind: GroupKind,
    group_id: i64,
    assigned: bool,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.set_group(id, kind, group_id, assigned).map_err(message)
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportReport {
    items: Vec<ImportOutcome>,
    errors: Vec<String>,
}

#[tauri::command]
async fn import_pdfs(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
    item_id: Option<i64>,
) -> CmdResult<ImportReport> {
    let selection = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app.dialog().file().add_filter("PDF", &["pdf"]);
        #[cfg(debug_assertions)]
        let dialog = match std::env::var_os("SCHOLARFLOW_DEV_PICKER_DIR") {
            Some(path) => dialog.set_directory(PathBuf::from(path)),
            None => dialog,
        };
        dialog.blocking_pick_files()
    })
    .await
    .map_err(message)?
    .unwrap_or_default();

    with_library(state, move |lib| {
        let mut report = ImportReport {
            items: Vec::new(),
            errors: Vec::new(),
        };
        for file in selection {
            match file.into_path() {
                Ok(path) => match lib.import_pdf(&path, item_id) {
                    Ok(item) => report.items.push(item),
                    Err(error) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        report.errors.push(format!("{name}：{error}"));
                    }
                },
                Err(error) => report.errors.push(message(error)),
            }
        }
        Ok(report)
    })
    .await
}

#[tauri::command]
async fn read_pdf_range(
    state: State<'_, SharedLibrary>,
    id: i64,
    offset: u64,
    length: u32,
) -> CmdResult<Response> {
    with_library(state, move |lib| {
        lib.read_pdf_range(id, offset, length)
            .map(Response::new)
            .map_err(message)
    })
    .await
}

#[tauri::command]
async fn reader_state(state: State<'_, SharedLibrary>, id: i64) -> CmdResult<ReaderState> {
    with_library(state, move |lib| lib.reader_state(id).map_err(message)).await
}

#[tauri::command]
async fn save_reading_progress(
    state: State<'_, SharedLibrary>,
    id: i64,
    page: u32,
    zoom: Option<f64>,
    position: Option<ReadingOffset>,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.save_reading_position(id, page, zoom, position)
            .map_err(message)
    })
    .await
}

#[tauri::command]
async fn create_annotation(
    state: State<'_, SharedLibrary>,
    id: i64,
    page: u32,
    text: String,
    note: String,
    quads: Vec<[f64; 8]>,
) -> CmdResult<Annotation> {
    with_library(state, move |lib| {
        lib.create_annotation(id, page, &text, &note, quads)
            .map_err(message)
    })
    .await
}

#[tauri::command]
async fn update_annotation(
    state: State<'_, SharedLibrary>,
    id: i64,
    annotation_id: String,
    note: String,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.update_annotation(id, &annotation_id, &note)
            .map_err(message)
    })
    .await
}

#[tauri::command]
async fn delete_annotation(
    state: State<'_, SharedLibrary>,
    id: i64,
    annotation_id: String,
) -> CmdResult<()> {
    with_library(state, move |lib| {
        lib.delete_annotation(id, &annotation_id).map_err(message)
    })
    .await
}

#[tauri::command]
async fn open_pdf(app: AppHandle, state: State<'_, SharedLibrary>, id: i64) -> CmdResult<()> {
    let (folder, path) = with_library(state, move |lib| {
        let folder = tempfile::Builder::new()
            .prefix("scholarflow-preview-")
            .tempdir()
            .map_err(message)?;
        let path = folder.path().join("ScholarFlow.pdf");
        lib.export_pdf(id, &path).map_err(message)?;
        Ok((folder, path))
    })
    .await?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(message)?;
    app.state::<Mutex<Vec<TempDir>>>()
        .lock()
        .map_err(message)?
        .push(folder);
    Ok(())
}

#[tauri::command]
async fn export_pdf(
    app: AppHandle,
    state: State<'_, SharedLibrary>,
    id: i64,
    filename: String,
) -> CmdResult<bool> {
    let location = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app
            .dialog()
            .file()
            .add_filter("PDF", &["pdf"])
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
    let Some(location) = location else {
        return Ok(false);
    };
    let destination = location.into_path().map_err(message)?;
    with_library(state, move |lib| {
        lib.export_pdf(id, &destination).map_err(message)
    })
    .await?;
    Ok(true)
}

#[tauri::command]
async fn remove_attachment(state: State<'_, SharedLibrary>, id: i64) -> CmdResult<()> {
    with_library(state, move |lib| lib.remove_attachment(id).map_err(message)).await
}

#[tauri::command]
async fn delete_item(state: State<'_, SharedLibrary>, id: i64) -> CmdResult<()> {
    with_library(state, move |lib| lib.delete_item(id).map_err(message)).await
}

fn library_root(app: &tauri::App) -> CmdResult<PathBuf> {
    // A dev-only override allows GUI tests without touching a personal library.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("SCHOLARFLOW_DEV_LIBRARY_DIR") {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            return Ok(path);
        }
        return Err("SCHOLARFLOW_DEV_LIBRARY_DIR 必须是绝对路径。".to_owned());
    }
    app.path().app_local_data_dir().map_err(message)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
#[cfg(target_os = "macos")]
fn macos_menu(app: &tauri::App) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{
        AboutMetadata, Menu, PredefinedMenuItem as Native, Submenu, HELP_SUBMENU_ID,
        WINDOW_SUBMENU_ID,
    };

    let application = Submenu::with_items(
        app,
        "阅笺",
        true,
        &[
            &Native::about(
                app,
                Some("关于阅笺"),
                Some(AboutMetadata {
                    name: Some("阅笺".into()),
                    version: Some(app.package_info().version.to_string()),
                    ..Default::default()
                }),
            )?,
            &Native::separator(app)?,
            &Native::services(app, Some("服务"))?,
            &Native::separator(app)?,
            &Native::hide(app, Some("隐藏阅笺"))?,
            &Native::hide_others(app, Some("隐藏其他应用"))?,
            &Native::separator(app)?,
            &Native::quit(app, Some("退出阅笺"))?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "文件",
        true,
        &[&Native::close_window(app, Some("关闭窗口"))?],
    )?;
    let edit = Submenu::with_items(
        app,
        "编辑",
        true,
        &[
            &Native::undo(app, Some("撤销"))?,
            &Native::redo(app, Some("重做"))?,
            &Native::separator(app)?,
            &Native::cut(app, Some("剪切"))?,
            &Native::copy(app, Some("复制"))?,
            &Native::paste(app, Some("粘贴"))?,
            &Native::select_all(app, Some("全选"))?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "显示",
        true,
        &[&Native::fullscreen(app, Some("切换全屏"))?],
    )?;
    let window = Submenu::with_id_and_items(
        app,
        WINDOW_SUBMENU_ID,
        "窗口",
        true,
        &[
            &Native::minimize(app, Some("最小化"))?,
            &Native::maximize(app, Some("缩放窗口"))?,
            &Native::separator(app)?,
            &Native::close_window(app, Some("关闭窗口"))?,
        ],
    )?;
    let help = Submenu::with_id_and_items(app, HELP_SUBMENU_ID, "帮助", true, &[])?;
    Menu::with_items(app, &[&application, &file, &edit, &view, &window, &help])
}

pub fn run() {
    tauri::Builder::default()
        .manage(Mutex::new(Vec::<TempDir>::new()))
        .manage(Mutex::new(exchange::PendingZotero::default()))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_menu(macos_menu(app)?)?;
            #[cfg(feature = "ai")]
            app.manage(ai::AiState::default());
            #[cfg(feature = "account-sync")]
            app.manage(account::AccountState::default());
            let base = library_root(app);
            let active = base
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|path| backup::selected_copy(path).map_err(message));
            let library = active
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|path| Library::open(path).map_err(message));
            app.manage(snapshots::LibraryHomes {
                base,
                active: active.ok(),
            });
            app.manage(Arc::new(library.map(Mutex::new)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_snapshot,
            item_detail,
            update_metadata,
            set_favorite,
            create_group,
            rename_group,
            remove_group,
            set_group,
            import_pdfs,
            read_pdf_range,
            reader_state,
            save_reading_progress,
            create_annotation,
            update_annotation,
            delete_annotation,
            open_pdf,
            export_pdf,
            remove_attachment,
            delete_item,
            exchange::import_bibliography,
            exchange::export_bibliography,
            exchange::formatted_citation,
            exchange::preview_zotero,
            exchange::execute_zotero,
            exchange::rollback_zotero,
            exchange::latest_zotero_report,
            exchange::discard_zotero,
            snapshots::backup_status,
            snapshots::create_local_backup,
            snapshots::restore_local_backup,
            snapshots::set_next_library,
            sync::sync_local_metadata,
            sync::list_metadata_conflicts,
            sync::list_sync_devices,
            sync::set_sync_device_paused,
            sync::resolve_metadata_conflict,
            sync::remote_sync_available,
            #[cfg(all(feature = "remote-sync", desktop))]
            sync::sync_remote_metadata,
            #[cfg(all(feature = "remote-sync", desktop))]
            sync::saved_remote_profile,
            #[cfg(all(feature = "remote-sync", desktop))]
            sync::forget_remote_profile,
            ai_enabled,
            account_enabled,
            #[cfg(feature = "account-sync")]
            account::load_sync_server,
            #[cfg(feature = "account-sync")]
            account::save_sync_server,
            #[cfg(feature = "account-sync")]
            account::check_sync_server,
            #[cfg(feature = "account-sync")]
            account::account_status,
            #[cfg(feature = "account-sync")]
            account::account_sign_in,
            #[cfg(feature = "account-sync")]
            account::account_sign_out,
            #[cfg(feature = "account-sync")]
            account::account_devices,
            #[cfg(feature = "account-sync")]
            account::account_revoke_device,
            #[cfg(feature = "account-sync")]
            account::account_sync,
            #[cfg(feature = "ai")]
            ai::list_models,
            #[cfg(feature = "ai")]
            ai::save_model,
            #[cfg(feature = "ai")]
            ai::discover_models,
            #[cfg(feature = "ai")]
            ai::remove_model,
            #[cfg(feature = "ai")]
            ai::run_model,
            ai::save_ai_preferences,
            ai::ai_usage,
            ai::clear_ai_cache,
            #[cfg(feature = "ai")]
            ai::cancel_model,
            #[cfg(feature = "ai")]
            ai::save_matrix_entry,
            #[cfg(feature = "ai")]
            ai::list_matrix_entries,
            #[cfg(feature = "ai")]
            ai::export_matrix
        ])
        .run(tauri::generate_context!())
        .expect("无法启动 ScholarFlow");
}

#[tauri::command]
fn ai_enabled() -> bool {
    cfg!(feature = "ai")
}

#[tauri::command]
fn account_enabled() -> bool {
    cfg!(feature = "account-sync")
}
