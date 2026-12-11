//! Optional sign-in to a self-hosted ScholarFlow server and sync through it.
//! Nothing here runs unless the user opens the account dialog.

use super::{message, snapshots::LibraryHomes, with_library, CmdResult, SharedLibrary};
use crate::{
    account_session::{self, AccountProfile, TokenStore},
    metadata_transport::{
        account::{
            AccountClient, AccountDevice, AccountError, AccountSession, AccountTransport,
            DeviceInfo,
        },
        exchange_metadata, MetadataExchangeReport,
    },
    Library,
};
use std::{future::Future, path::PathBuf, sync::Mutex};
use tauri::State;

/// The live session (with its short-lived access token) of this app run.
#[derive(Default)]
pub(super) struct AccountState(Mutex<Option<AccountSession>>);

impl AccountState {
    fn get(&self) -> Option<AccountSession> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
    fn set(&self, session: Option<AccountSession>) {
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner()) = session;
    }
}

const CAN_REMEMBER: bool = cfg!(target_os = "macos");

fn store() -> Box<dyn TokenStore + Send> {
    #[cfg(target_os = "macos")]
    return Box::new(account_session::KeychainTokens);
    #[cfg(not(target_os = "macos"))]
    return Box::new(account_session::MemoryTokens::default());
}

fn app_root(homes: &LibraryHomes) -> CmdResult<PathBuf> {
    homes.base.clone()
}

#[tauri::command]
pub(super) async fn load_sync_server(homes: State<'_, LibraryHomes>) -> CmdResult<Option<String>> {
    let root = app_root(&homes)?;
    tauri::async_runtime::spawn_blocking(move || account_session::load_sync_server(&root))
        .await
        .map_err(message)?
        .map_err(message)
}

#[tauri::command]
pub(super) async fn save_sync_server(
    homes: State<'_, LibraryHomes>,
    address: String,
) -> CmdResult<Option<String>> {
    let root = app_root(&homes)?;
    tauri::async_runtime::spawn_blocking(move || account_session::save_sync_server(&root, &address))
        .await
        .map_err(message)?
        .map_err(message)
}

#[tauri::command]
pub(super) async fn check_sync_server(address: String) -> CmdResult<u16> {
    AccountClient::new(&address)
        .map_err(message)?
        .check_server()
        .await
        .map_err(message)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AccountStatus {
    can_remember: bool,
    signed_in: bool,
    profile: Option<AccountProfile>,
}

#[tauri::command]
pub(super) async fn account_status(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
) -> CmdResult<AccountStatus> {
    let root = app_root(&homes)?;
    let live = state.get().is_some();
    tauri::async_runtime::spawn_blocking(move || {
        let profile = account_session::load_profile(&root).map_err(message)?;
        let signed_in = live
            || match &profile {
                Some(profile) => account_session::remembered_token(store().as_ref(), profile)
                    .map_err(message)?
                    .is_some(),
                None => false,
            };
        Ok(AccountStatus {
            can_remember: CAN_REMEMBER,
            signed_in,
            profile,
        })
    })
    .await
    .map_err(message)?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SignInRequest {
    server: String,
    email: String,
    password: String,
    /// Creates the account first.
    register: bool,
    display_name: String,
    device_name: String,
    remember: bool,
}

#[tauri::command]
pub(super) async fn account_sign_in(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
    library: State<'_, SharedLibrary>,
    request: SignInRequest,
) -> CmdResult<AccountStatus> {
    if request.remember && !CAN_REMEMBER {
        return Err("当前平台暂不支持记住登录。".to_owned());
    }
    let server = request.server.trim().trim_end_matches('/').to_owned();
    let email = request.email.trim().to_owned();
    let password = request.password;
    // Debug builds only: GUI automation cannot type into a password field, which
    // macOS secure input blocks, so an empty field may use a fixture password.
    #[cfg(debug_assertions)]
    let password = match password.is_empty() {
        true => std::env::var("SCHOLARFLOW_DEV_ACCOUNT_PASSWORD").unwrap_or_default(),
        false => password,
    };
    if server.is_empty() || email.is_empty() || password.is_empty() {
        return Err("请填写服务器地址、邮箱和密码。".to_owned());
    }
    let root = app_root(&homes)?;
    let replica = with_library(library, |library| Ok(library.replica_id().to_owned())).await?;
    let client = AccountClient::new(&server).map_err(message)?;
    let display_name = request.display_name.trim().to_owned();
    if request.register {
        client
            .register(&email, &password, &display_name)
            .await
            .map_err(message)?;
    }
    let device_name = match request.device_name.trim() {
        "" => default_device_name(),
        name => name.to_owned(),
    };
    let device = DeviceInfo {
        id: replica,
        name: device_name.clone(),
        platform: platform().into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    };
    let session = client
        .login(&email, &password, &device)
        .await
        .map_err(message)?;
    let profile = AccountProfile {
        server,
        email: session.user.email.clone(),
        display_name: session.user.display_name.clone(),
        user_id: session.user.id.clone(),
        device_id: session.device.id.clone(),
        device_name,
        remembered: request.remember,
    };
    let refresh = session.refresh_token.clone();
    let saved = profile.clone();
    let save_root = root.clone();
    tauri::async_runtime::spawn_blocking(move || {
        account_session::sign_in(&save_root, store().as_ref(), &saved, &refresh)
    })
    .await
    .map_err(message)?
    .map_err(message)?;
    state.set(Some(session));
    Ok(AccountStatus {
        can_remember: CAN_REMEMBER,
        signed_in: true,
        profile: Some(profile),
    })
}

#[tauri::command]
pub(super) async fn account_sign_out(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
) -> CmdResult<()> {
    let root = app_root(&homes)?;
    if let (Some(session), Some(profile)) = (state.get(), load(&root).await?) {
        // Best effort: the local sign-out happens even when the server is unreachable.
        if let Ok(client) = AccountClient::new(&profile.server) {
            let _ = client.logout(&session.access_token).await;
        }
    }
    state.set(None);
    tauri::async_runtime::spawn_blocking(move || account_session::sign_out(&root, store().as_ref()))
        .await
        .map_err(message)?
        .map_err(message)
}

#[tauri::command]
pub(super) async fn account_devices(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
) -> CmdResult<Vec<AccountDevice>> {
    let root = app_root(&homes)?;
    authorized(&root, &state, |client, token| async move {
        client.devices(&token).await
    })
    .await
}

#[tauri::command]
pub(super) async fn account_revoke_device(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
    id: String,
) -> CmdResult<Vec<AccountDevice>> {
    let root = app_root(&homes)?;
    let target = id.clone();
    authorized(&root, &state, move |client, token| {
        let target = target.clone();
        async move { client.revoke_device(&token, &target).await }
    })
    .await?;
    authorized(&root, &state, |client, token| async move {
        client.devices(&token).await
    })
    .await
}

#[tauri::command]
pub(super) async fn account_sync(
    homes: State<'_, LibraryHomes>,
    state: State<'_, AccountState>,
    library: State<'_, SharedLibrary>,
) -> CmdResult<MetadataExchangeReport> {
    let root = app_root(&homes)?;
    let active = homes.active.clone().ok_or("当前文献库不可用。")?;
    let (library_id, replica) = with_library(library, |library| {
        Ok((
            library.library_uuid().map_err(message)?,
            library.replica_id().to_owned(),
        ))
    })
    .await?;
    let profile = load(&root).await?.ok_or("尚未登录。")?;
    if profile.device_id != replica {
        return Err("当前文献库副本与登录时不同，请退出后重新登录。".to_owned());
    }
    let id = library_id.clone();
    authorized(&root, &state, move |client, token| {
        let id = id.clone();
        async move {
            client
                .register_library(&token, &id, "ScholarFlow 文献库")
                .await
        }
    })
    .await?;
    let session = live_session(&root, &state).await?.1;
    let client = AccountClient::new(&profile.server).map_err(message)?;
    let (report, rotated) = tauri::async_runtime::spawn_blocking(move || {
        // A separate SQLite connection keeps local reads available during a slow sync.
        let mut library = match Library::open(&active) {
            Ok(library) => library,
            Err(error) => return (Err(message(error)), None),
        };
        let mut transport = match AccountTransport::new(client, &library_id, session) {
            Ok(transport) => transport,
            Err(error) => return (Err(message(error)), None),
        };
        let report = exchange_metadata(&mut library, &mut transport).map_err(message);
        (report, Some(transport.session()))
    })
    .await
    .map_err(message)?;
    if let Some(rotated) = rotated {
        keep(&state, &profile, rotated).await?;
    }
    if let Err(error) = &report {
        // Unauthorized and DeviceRevoked both ask the user to sign in again.
        if error.contains("重新登录") {
            forget_session(&root, &state).await?;
        }
    }
    report
}

async fn load(root: &std::path::Path) -> CmdResult<Option<AccountProfile>> {
    let root = root.to_owned();
    tauri::async_runtime::spawn_blocking(move || account_session::load_profile(&root))
        .await
        .map_err(message)?
        .map_err(message)
}

/// The current session, refreshing a remembered login after a restart.
async fn live_session(
    root: &std::path::Path,
    state: &AccountState,
) -> CmdResult<(AccountClient, AccountSession, AccountProfile)> {
    let profile = load(root).await?.ok_or("尚未登录。")?;
    let client = AccountClient::new(&profile.server).map_err(message)?;
    if let Some(session) = state.get() {
        return Ok((client, session, profile));
    }
    let lookup = profile.clone();
    let token = tauri::async_runtime::spawn_blocking(move || {
        account_session::remembered_token(store().as_ref(), &lookup)
    })
    .await
    .map_err(message)?
    .map_err(message)?
    .ok_or("登录已过期，请重新登录。")?;
    match client.refresh(&token).await {
        Ok(session) => {
            keep(state, &profile, session.clone()).await?;
            Ok((client, session, profile))
        }
        Err(error) => {
            if matches!(
                error,
                AccountError::Unauthorized | AccountError::DeviceRevoked
            ) {
                forget_session(root, state).await?;
            }
            Err(error.to_string())
        }
    }
}

/// Runs a server call, refreshing an expired access token once.
async fn authorized<T, F, Fut>(
    root: &std::path::Path,
    state: &AccountState,
    call: F,
) -> CmdResult<T>
where
    F: Fn(AccountClient, String) -> Fut,
    Fut: Future<Output = Result<T, AccountError>>,
{
    let (client, session, profile) = live_session(root, state).await?;
    let result = match call(client.clone(), session.access_token.clone()).await {
        Err(AccountError::TokenExpired) => match client.refresh(&session.refresh_token).await {
            Ok(renewed) => {
                let token = renewed.access_token.clone();
                keep(state, &profile, renewed).await?;
                call(client, token).await
            }
            Err(error) => Err(error),
        },
        result => result,
    };
    if let Err(AccountError::Unauthorized | AccountError::DeviceRevoked) = &result {
        forget_session(root, state).await?;
    }
    result.map_err(message)
}

async fn keep(
    state: &AccountState,
    profile: &AccountProfile,
    session: AccountSession,
) -> CmdResult<()> {
    let token = session.refresh_token.clone();
    state.set(Some(session));
    let profile = profile.clone();
    tauri::async_runtime::spawn_blocking(move || {
        account_session::rotate(store().as_ref(), &profile, &token)
    })
    .await
    .map_err(message)?
    .map_err(message)
}

async fn forget_session(root: &std::path::Path, state: &AccountState) -> CmdResult<()> {
    state.set(None);
    let root = root.to_owned();
    tauri::async_runtime::spawn_blocking(move || account_session::sign_out(&root, store().as_ref()))
        .await
        .map_err(message)?
        .map_err(message)
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "other"
    }
}

fn default_device_name() -> String {
    match platform() {
        "macos" => "Mac",
        "windows" => "Windows 电脑",
        "ios" => "iPhone 或 iPad",
        "linux" => "Linux 电脑",
        _ => "设备",
    }
    .to_owned()
}
