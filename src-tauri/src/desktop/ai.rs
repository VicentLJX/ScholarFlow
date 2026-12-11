use super::{message, snapshots::LibraryHomes, with_library, CmdResult, SharedLibrary};
#[cfg(target_os = "macos")]
use crate::ai::Provider;
use crate::ai::{AiClient, AiLedger, AiTask, ModelHub, ModelProfile, RunOutcome, UsageSummary};
#[cfg(target_os = "macos")]
use serde::Deserialize;
use serde::Serialize;
use std::{
    collections::{hash_map::Entry, BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, SystemTime},
};
use tauri::{ipc::Channel, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct AiState {
    settings: Arc<Mutex<()>>,
    requests: Mutex<HashMap<String, Option<oneshot::Sender<()>>>>,
    ledger: OnceLock<Arc<AiLedger>>,
}

fn ledger(state: &AiState, homes: &LibraryHomes) -> CmdResult<Arc<AiLedger>> {
    let path = root(homes)?;
    Ok(Arc::clone(
        state.ledger.get_or_init(|| Arc::new(AiLedger::new(path))),
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ModelSettings {
    hub: ModelHub,
    can_remember: bool,
}

fn root(homes: &LibraryHomes) -> CmdResult<PathBuf> {
    homes
        .base
        .as_ref()
        .map_err(Clone::clone)
        .map(|base| base.join("ai"))
}

async fn settings(
    state: &AiState,
    homes: &LibraryHomes,
    edit: impl FnOnce(&mut ModelHub, &std::path::Path) -> CmdResult<()> + Send + 'static,
) -> CmdResult<ModelSettings> {
    let path = root(homes)?;
    let lock = Arc::clone(&state.settings);
    tauri::async_runtime::spawn_blocking(move || {
        let _locked = lock.lock().map_err(message)?;
        let mut hub = ModelHub::load(&path).map_err(message)?;
        edit(&mut hub, &path)?;
        Ok(ModelSettings {
            hub,
            can_remember: cfg!(target_os = "macos"),
        })
    })
    .await
    .map_err(message)?
}

#[tauri::command]
pub(super) async fn list_models(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
) -> CmdResult<ModelSettings> {
    settings(&state, &homes, |_, _| Ok(())).await
}

#[tauri::command]
pub(super) async fn save_model(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
    profile: ModelProfile,
    make_default: bool,
    remember_key: Option<String>,
) -> CmdResult<ModelSettings> {
    settings(&state, &homes, move |hub, root| {
        hub.upsert(profile.clone(), make_default).map_err(message)?;
        if let Some(key) = remember_key.filter(|key| !key.is_empty()) {
            if key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
                return Err("请填写有效的 API 密钥。".to_owned());
            }
            keychain_write(&profile, key)?;
        }
        hub.persist(root).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn remove_model(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
    id: String,
) -> CmdResult<ModelSettings> {
    settings(&state, &homes, move |hub, root| {
        hub.remove(&id).map_err(message)?;
        keychain_delete(&id)?;
        hub.persist(root).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn discover_models(profile: ModelProfile, key: String) -> CmdResult<Vec<String>> {
    let secret = model_secret(&profile, key).await?;
    let client = AiClient::new(Duration::from_secs(10)).map_err(message)?;
    tokio::time::timeout(
        Duration::from_secs(30),
        client.models(profile.provider, &profile.base_url, &secret),
    )
    .await
    .map_err(|_| "获取模型列表超时。".to_owned())?
    .map_err(message)
}

struct Running<'a> {
    state: &'a AiState,
    id: String,
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Ok(mut requests) = self.state.requests.lock() {
            requests.remove(&self.id);
        }
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_model(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
    request_id: String,
    mut profile: ModelProfile,
    key: String,
    prompt: String,
    probe: bool,
    fresh: Option<bool>,
    output: Channel<String>,
) -> CmdResult<RunOutcome> {
    if uuid::Uuid::parse_str(&request_id).is_err() {
        return Err("请求标识无效。".to_owned());
    }
    let (send, stop) = oneshot::channel();
    {
        let mut requests = state.requests.lock().map_err(message)?;
        if requests.len() >= 4 {
            return Err("模型请求过多，请等待或取消已有请求。".to_owned());
        }
        match requests.entry(request_id.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(Some(send));
            }
            Entry::Occupied(_) => return Err("此模型请求已在运行。".to_owned()),
        }
    }
    let _running = Running {
        state: &state,
        id: request_id,
    };
    profile.validate().map_err(message)?;
    let budget = settings(&state, &homes, |_, _| Ok(()))
        .await?
        .hub
        .monthly_token_budget;
    let ledger = ledger(&state, &homes)?;
    let prompt = if probe {
        profile.max_output_tokens = profile.max_output_tokens.min(16);
        "Reply with OK."
    } else {
        &prompt
    };
    let client = AiClient::new(Duration::from_secs(30)).map_err(message)?;
    ledger
        .run(
            &client,
            &profile,
            model_secret(&profile, key),
            prompt,
            budget,
            !probe && !fresh.unwrap_or(false),
            SystemTime::now(),
            stop,
            |text| {
                let _ = output.send(text.to_owned());
            },
        )
        .await
}

#[tauri::command]
pub(super) async fn save_ai_preferences(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
    task_models: BTreeMap<AiTask, String>,
    monthly_token_budget: Option<u64>,
) -> CmdResult<ModelSettings> {
    settings(&state, &homes, move |hub, root| {
        hub.set_preferences(task_models, monthly_token_budget)
            .map_err(message)?;
        hub.persist(root).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn ai_usage(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
) -> CmdResult<UsageSummary> {
    let ledger = ledger(&state, &homes)?;
    tauri::async_runtime::spawn_blocking(move || ledger.summary(SystemTime::now()).map_err(message))
        .await
        .map_err(message)?
}

#[tauri::command]
pub(super) async fn clear_ai_cache(
    state: State<'_, AiState>,
    homes: State<'_, LibraryHomes>,
) -> CmdResult<usize> {
    let ledger = ledger(&state, &homes)?;
    tauri::async_runtime::spawn_blocking(move || ledger.clear_cache().map_err(message))
        .await
        .map_err(message)?
}

async fn model_secret(profile: &ModelProfile, key: String) -> CmdResult<String> {
    if key.is_empty() {
        let profile = profile.clone();
        let saved = tauri::async_runtime::spawn_blocking(move || keychain_read(&profile))
            .await
            .map_err(message)??;
        // Debug builds only: lets native QA reach a loopback mock without typing into a
        // password field, which macOS secure input blocks for automation.
        #[cfg(debug_assertions)]
        let saved = saved.or_else(|| std::env::var("SCHOLARFLOW_DEV_AI_KEY").ok());
        saved.ok_or_else(|| "请填写 API 密钥，或使用此端点的已保存密钥。".to_owned())
    } else {
        Ok(key)
    }
}

#[tauri::command]
pub(super) fn cancel_model(state: State<'_, AiState>, request_id: String) -> CmdResult<()> {
    if let Some(sender) = state
        .requests
        .lock()
        .map_err(message)?
        .get_mut(&request_id)
        .and_then(Option::take)
    {
        let _ = sender.send(());
    }
    Ok(())
}

#[tauri::command]
pub(super) async fn save_matrix_entry(
    state: State<'_, SharedLibrary>,
    draft: crate::research_matrix::MatrixDraft,
) -> CmdResult<crate::research_matrix::SaveOutcome> {
    with_library(state, move |library| {
        library.save_matrix_entry(&draft).map_err(message)
    })
    .await
}

#[tauri::command]
pub(super) async fn list_matrix_entries(
    state: State<'_, SharedLibrary>,
) -> CmdResult<Vec<crate::research_matrix::MatrixEntry>> {
    with_library(state, |library| library.matrix_entries().map_err(message)).await
}

#[tauri::command]
pub(super) async fn export_matrix(
    app: tauri::AppHandle,
    state: State<'_, SharedLibrary>,
    ids: Vec<i64>,
    columns: Vec<String>,
) -> CmdResult<bool> {
    if ids.is_empty() {
        return Err("当前没有可导出的矩阵记录。".into());
    }
    let location = tauri::async_runtime::spawn_blocking(move || {
        let dialog = app
            .dialog()
            .file()
            .set_file_name("ScholarFlow Matrix.csv")
            .add_filter("CSV", &["csv"]);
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
    let path = location.into_path().map_err(message)?;
    with_library(state, move |library| {
        library
            .export_matrix(&path, &ids, &columns)
            .map_err(message)
    })
    .await?;
    Ok(true)
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "org.scholarflow.desktop.ai-model";

#[cfg(target_os = "macos")]
#[derive(Deserialize, Serialize)]
struct ModelSecret {
    provider: Provider,
    base_url: String,
    key: String,
}

#[cfg(target_os = "macos")]
fn keychain_write(profile: &ModelProfile, key: String) -> CmdResult<()> {
    let data = serde_json::to_vec(&ModelSecret {
        provider: profile.provider,
        base_url: profile.base_url.clone(),
        key,
    })
    .map_err(|_| "无法保存模型密钥。".to_owned())?;
    security_framework::passwords::set_generic_password(SERVICE, &profile.id, &data)
        .map_err(|_| "无法写入系统钥匙串。".to_owned())
}

#[cfg(target_os = "macos")]
fn keychain_read(profile: &ModelProfile) -> CmdResult<Option<String>> {
    if uuid::Uuid::parse_str(&profile.id).is_err() {
        return Ok(None);
    }
    match security_framework::passwords::get_generic_password(SERVICE, &profile.id) {
        Ok(data) => {
            let stored: ModelSecret =
                serde_json::from_slice(&data).map_err(|_| "已存模型密钥无法读取。".to_owned())?;
            Ok(
                (stored.provider == profile.provider && stored.base_url == profile.base_url)
                    .then_some(stored.key),
            )
        }
        Err(error) if error.code() == -25300 => Ok(None),
        Err(_) => Err("无法读取系统钥匙串。".to_owned()),
    }
}

#[cfg(target_os = "macos")]
fn keychain_delete(id: &str) -> CmdResult<()> {
    match security_framework::passwords::delete_generic_password(SERVICE, id) {
        Ok(()) => Ok(()),
        Err(error) if error.code() == -25300 => Ok(()),
        Err(_) => Err("无法从系统钥匙串移除模型密钥。".to_owned()),
    }
}

#[cfg(not(target_os = "macos"))]
fn keychain_write(_: &ModelProfile, _: String) -> CmdResult<()> {
    Err("当前平台请使用单次 API 密钥。".to_owned())
}
#[cfg(not(target_os = "macos"))]
fn keychain_read(_: &ModelProfile) -> CmdResult<Option<String>> {
    Ok(None)
}
#[cfg(not(target_os = "macos"))]
fn keychain_delete(_: &str) -> CmdResult<()> {
    Ok(())
}
