//! Client for a self-hosted ScholarFlow account and sync server.
//!
//! The wire protocol is `docs/api/account-sync-v1.md`; the server's MySQL schema is
//! `server/mysql/001_init.sql`. [`AccountClient`] covers sign-in and device
//! management; [`AccountTransport`] lets the existing sync engine
//! (`exchange_metadata`, `download_attachments`) run against the server unchanged.

use super::{copy_limited, validate_key, validate_size, MetadataTransport, MAX_PACKET_BYTES};
use crate::attachments::MAX_PDF_BYTES;
use reqwest::{header, Method, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{self, Read, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::runtime::Handle;
use url::{Host, Url};

const PAGE_LIMIT: usize = 1000;
const MAX_LIST_PAGES: usize = 10_000;
const SYNC_API_VERSION: u16 = 1;
const MAX_STATUS_BYTES: u64 = 4096;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUser {
    pub id: String,
    pub email: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub created_at: i64,
    pub last_seen_at: i64,
    pub revoked_at: Option<i64>,
    #[serde(default)]
    pub current: bool,
}

/// What a device tells the server about itself when signing in.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    /// The library's replica ID (`Library::replica_id`).
    pub id: String,
    pub name: String,
    /// One of macos, windows, ios, ipados, linux, other.
    pub platform: String,
    pub app_version: String,
}

/// A signed-in session. Persist it (the refresh token belongs in the Keychain)
/// after every request batch, because refreshing rotates both tokens.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSession {
    pub access_token: String,
    pub access_expires_at: i64,
    pub refresh_token: String,
    pub refresh_expires_at: i64,
    pub user: AccountUser,
    pub device: AccountDevice,
}

#[derive(Debug, PartialEq, Eq)]
pub enum AccountError {
    /// The access token expired; refresh and retry.
    TokenExpired,
    /// Sign in again: the session is invalid, revoked or its refresh token was reused.
    Unauthorized,
    /// This device was revoked from another device.
    DeviceRevoked,
    /// Any other error the server reported.
    Server {
        status: u16,
        code: String,
        message: String,
    },
    Network(String),
    Invalid(String),
}

impl fmt::Display for AccountError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TokenExpired => formatter.write_str("登录已过期，请重试。"),
            Self::Unauthorized => formatter.write_str("登录已失效，请重新登录。"),
            Self::DeviceRevoked => formatter.write_str("此设备已被撤销，请重新登录。"),
            Self::Server { message, .. } | Self::Network(message) | Self::Invalid(message) => {
                formatter.write_str(message)
            }
        }
    }
}

impl std::error::Error for AccountError {}

impl From<AccountError> for io::Error {
    fn from(error: AccountError) -> Self {
        let kind = match &error {
            AccountError::TokenExpired
            | AccountError::Unauthorized
            | AccountError::DeviceRevoked => io::ErrorKind::PermissionDenied,
            AccountError::Server { status: 403, .. } => io::ErrorKind::PermissionDenied,
            AccountError::Server { status: 404, .. } => io::ErrorKind::NotFound,
            AccountError::Server { status: 413, .. } => io::ErrorKind::FileTooLarge,
            AccountError::Server { status: 422, .. } => io::ErrorKind::InvalidData,
            AccountError::Server { .. } => io::ErrorKind::Other,
            AccountError::Network(_) => io::ErrorKind::ConnectionAborted,
            AccountError::Invalid(_) => io::ErrorKind::InvalidInput,
        };
        io::Error::new(kind, error)
    }
}

type AccountResult<T> = Result<T, AccountError>;

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    code: String,
    message: String,
}

#[derive(Deserialize)]
struct ObjectPage {
    objects: Vec<ObjectEntry>,
    next: Option<u64>,
}

#[derive(Deserialize)]
struct ObjectEntry {
    key: String,
}

#[derive(Deserialize)]
struct DeviceList {
    devices: Vec<AccountDevice>,
}

#[derive(Clone)]
pub struct AccountClient {
    base: Url,
    http: reqwest::Client,
}

impl AccountClient {
    /// `base_url` is the server root, e.g. `https://sync.example.com`. Plain HTTP is
    /// accepted only for loopback test servers.
    pub fn new(base_url: &str) -> AccountResult<Self> {
        let mut base = parse_server_url(base_url)?;
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| AccountError::Network(format!("无法创建网络连接：{error}")))?;
        Ok(Self { base, http })
    }

    /// Checks the sync protocol without reading the library or sending credentials.
    pub async fn check_server(&self) -> AccountResult<u16> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Status {
            service: String,
            api_version: u16,
        }

        let response = self
            .request(Method::GET, "status")?
            .header(header::ACCEPT, "application/json")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|error| AccountError::Network(network_message(&error)))?;
        if response.status() != StatusCode::OK {
            return Err(AccountError::Invalid(format!(
                "同步服务状态检查失败（HTTP {}）。请检查服务器地址和同步接口。",
                response.status().as_u16()
            )));
        }
        let body = limited_body(response, MAX_STATUS_BYTES)
            .await
            .map_err(|_| AccountError::Network("无法完整读取同步服务的状态响应。".into()))?;
        let status: Status = serde_json::from_slice(&body).map_err(|_| {
            AccountError::Invalid("服务器未返回有效的 ScholarFlow 同步状态。".into())
        })?;
        if status.service != "scholarflow-sync" || status.api_version != SYNC_API_VERSION {
            return Err(AccountError::Invalid(
                "服务器与 ScholarFlow 同步协议 v1 不兼容。".into(),
            ));
        }
        Ok(status.api_version)
    }

    pub async fn register(
        &self,
        email: &str,
        password: &str,
        display_name: &str,
    ) -> AccountResult<AccountUser> {
        #[derive(Deserialize)]
        struct Registered {
            user: AccountUser,
        }
        let body = serde_json::json!({ "email": email, "password": password, "displayName": display_name });
        let response = self
            .send(self.request(Method::POST, "auth/register")?.json(&body))
            .await?;
        Ok(json::<Registered>(response).await?.user)
    }

    pub async fn login(
        &self,
        email: &str,
        password: &str,
        device: &DeviceInfo,
    ) -> AccountResult<AccountSession> {
        let body = serde_json::json!({ "email": email, "password": password, "device": device });
        json(
            self.send(self.request(Method::POST, "auth/login")?.json(&body))
                .await?,
        )
        .await
    }

    /// Exchanges a refresh token for a new session. The old refresh token stops working.
    pub async fn refresh(&self, refresh_token: &str) -> AccountResult<AccountSession> {
        let body = serde_json::json!({ "refreshToken": refresh_token });
        json(
            self.send(self.request(Method::POST, "auth/refresh")?.json(&body))
                .await?,
        )
        .await
    }

    pub async fn logout(&self, access_token: &str) -> AccountResult<()> {
        self.send(
            self.request(Method::POST, "auth/logout")?
                .bearer_auth(access_token),
        )
        .await
        .map(drop)
    }

    pub async fn devices(&self, access_token: &str) -> AccountResult<Vec<AccountDevice>> {
        let response = self
            .send(
                self.request(Method::GET, "devices")?
                    .bearer_auth(access_token),
            )
            .await?;
        Ok(json::<DeviceList>(response).await?.devices)
    }

    /// Revokes a device: its sessions end and the server refuses its writes.
    pub async fn revoke_device(&self, access_token: &str, device_id: &str) -> AccountResult<()> {
        let path = format!("devices/{}", checked_id(device_id)?);
        self.send(
            self.request(Method::DELETE, &path)?
                .bearer_auth(access_token),
        )
        .await
        .map(drop)
    }

    /// Registers a library under the account. Repeating it is harmless.
    pub async fn register_library(
        &self,
        access_token: &str,
        library_id: &str,
        name: &str,
    ) -> AccountResult<()> {
        let path = format!("libraries/{}", checked_id(library_id)?);
        let body = serde_json::json!({ "name": name });
        self.send(
            self.request(Method::PUT, &path)?
                .bearer_auth(access_token)
                .json(&body),
        )
        .await
        .map(drop)
    }

    fn request(&self, method: Method, path: &str) -> AccountResult<RequestBuilder> {
        let url = self
            .base
            .join(&format!("api/v1/{path}"))
            .map_err(|_| AccountError::Invalid("账号服务器地址无效。".into()))?;
        Ok(self.http.request(method, url))
    }

    async fn send(&self, request: RequestBuilder) -> AccountResult<Response> {
        let response = request
            .send()
            .await
            .map_err(|error| AccountError::Network(network_message(&error)))?;
        if response.status().is_success() || response.status() == StatusCode::PRECONDITION_FAILED {
            return Ok(response);
        }
        Err(server_error(response).await)
    }
}

/// Runs the sync engine against one library on the account server. Use it inside
/// a Tokio runtime from a blocking thread, as with `RemoteMetadataTransport`.
pub struct AccountTransport {
    client: AccountClient,
    library_id: String,
    session: Arc<Mutex<AccountSession>>,
    runtime: Handle,
}

impl AccountTransport {
    pub fn new(
        client: AccountClient,
        library_id: &str,
        session: AccountSession,
    ) -> AccountResult<Self> {
        let runtime = Handle::try_current()
            .map_err(|_| AccountError::Invalid("账号同步需要在异步运行时中创建。".into()))?;
        Ok(Self {
            client,
            library_id: checked_id(library_id)?.to_owned(),
            session: Arc::new(Mutex::new(session)),
            runtime,
        })
    }

    /// The current session, including tokens rotated by automatic refreshes.
    pub fn session(&self) -> AccountSession {
        self.session
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn library_path(&self, rest: &str) -> String {
        format!("libraries/{}/{rest}", self.library_id)
    }

    /// Sends a request with the current access token, refreshing it once if it expired.
    async fn authorized(
        &self,
        build: impl Fn(&AccountClient) -> AccountResult<RequestBuilder>,
    ) -> AccountResult<Response> {
        let token = self.session().access_token;
        match self
            .client
            .send(build(&self.client)?.bearer_auth(token))
            .await
        {
            Err(AccountError::TokenExpired) => {
                let refresh = self.session().refresh_token;
                let renewed = self.client.refresh(&refresh).await?;
                let token = renewed.access_token.clone();
                *self
                    .session
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = renewed;
                self.client
                    .send(build(&self.client)?.bearer_auth(token))
                    .await
            }
            result => result,
        }
    }

    fn blob_sha<'a>(&self, key: &'a str) -> io::Result<&'a str> {
        key.strip_prefix("attachment-")
            .and_then(|rest| rest.strip_prefix(self.library_id.as_str()))
            .and_then(|rest| rest.strip_prefix('-'))
            .and_then(|rest| rest.strip_suffix(".pdf"))
            .filter(|sha| {
                sha.len() == 64
                    && sha
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "附件对象名称无效"))
    }
}

impl MetadataTransport for AccountTransport {
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        validate_key(prefix)?;
        self.runtime.block_on(async {
            let mut keys = Vec::new();
            let mut after = 0;
            for _ in 0..MAX_LIST_PAGES {
                // Keys are validated to [a-z0-9.-], so they need no escaping.
                let path = self.library_path(&format!(
                    "objects?prefix={prefix}&after={after}&limit={PAGE_LIMIT}"
                ));
                let page: ObjectPage = json(
                    self.authorized(|client| client.request(Method::GET, &path))
                        .await?,
                )
                .await?;
                for entry in page.objects {
                    if entry.key.starts_with(prefix) {
                        validate_key(&entry.key)?;
                        keys.push(entry.key);
                    }
                }
                match page.next {
                    Some(next) if next > after => after = next,
                    _ => return Ok(keys),
                }
            }
            Err(io::Error::other("同步对象过多，列表未结束。"))
        })
    }

    fn read(&self, key: &str) -> io::Result<Vec<u8>> {
        validate_key(key)?;
        self.runtime.block_on(async {
            let path = self.library_path(&format!("objects/{key}"));
            let response = self
                .authorized(|client| client.request(Method::GET, &path))
                .await?;
            let data = limited_body(response, MAX_PACKET_BYTES).await?;
            validate_size(data.len())?;
            Ok(data)
        })
    }

    fn create(&mut self, key: &str, data: &[u8]) -> io::Result<bool> {
        validate_key(key)?;
        validate_size(data.len())?;
        self.runtime.block_on(async {
            let path = self.library_path(&format!("objects/{key}"));
            let response = self
                .authorized(|client| {
                    Ok(client
                        .request(Method::PUT, &path)?
                        .header(header::IF_NONE_MATCH, "*")
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(data.to_vec()))
                })
                .await?;
            Ok(response.status() != StatusCode::PRECONDITION_FAILED)
        })
    }

    fn create_blob(&mut self, key: &str, source: &mut dyn Read, length: u64) -> io::Result<bool> {
        validate_key(key)?;
        let sha = self.blob_sha(key)?.to_owned();
        if length > MAX_PDF_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "附件超过大小上限",
            ));
        }
        // Buffered so an expired token can be refreshed and the upload retried.
        let mut data = Vec::with_capacity(length as usize);
        if source.take(length + 1).read_to_end(&mut data)? as u64 != length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "附件长度与记录不一致",
            ));
        }
        self.runtime.block_on(async {
            let path = self.library_path(&format!("blobs/{sha}"));
            let response = self
                .authorized(|client| {
                    Ok(client
                        .request(Method::PUT, &path)?
                        .header(header::CONTENT_TYPE, "application/pdf")
                        .body(data.clone()))
                })
                .await?;
            Ok(response.status() == StatusCode::CREATED)
        })
    }

    fn read_blob(&self, key: &str, sink: &mut dyn Write, limit: u64) -> io::Result<u64> {
        validate_key(key)?;
        let sha = self.blob_sha(key)?;
        self.runtime.block_on(async {
            let path = self.library_path(&format!("blobs/{sha}"));
            let mut response = self
                .authorized(|client| client.request(Method::GET, &path))
                .await?;
            let mut written = 0u64;
            while let Some(chunk) = response.chunk().await.map_err(read_error)? {
                written += copy_limited(&mut chunk.as_ref(), sink, limit - written)?;
            }
            Ok(written)
        })
    }
}

pub(crate) fn normalize_server_url(value: &str) -> AccountResult<String> {
    Ok(parse_server_url(value)?
        .as_str()
        .trim_end_matches('/')
        .to_owned())
}

fn parse_server_url(value: &str) -> AccountResult<Url> {
    Url::parse(value.trim())
        .ok()
        .filter(is_supported_base)
        .ok_or_else(|| {
            AccountError::Invalid(
                "同步服务器地址须使用 HTTPS 或本机测试地址，且不能包含凭据、查询或片段。".into(),
            )
        })
}

fn is_supported_base(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    };
    (url.scheme() == "https" || (url.scheme() == "http" && loopback))
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}

fn checked_id(value: &str) -> AccountResult<&str> {
    if crate::metadata_sync::valid_id(value) {
        Ok(value)
    } else {
        Err(AccountError::Invalid("文献库或设备标识无效。".into()))
    }
}

async fn json<T: for<'de> Deserialize<'de>>(response: Response) -> AccountResult<T> {
    response
        .json()
        .await
        .map_err(|_| AccountError::Network("账号服务器返回了无法识别的内容。".into()))
}

async fn server_error(response: Response) -> AccountError {
    let status = response.status().as_u16();
    let detail = response
        .json::<ErrorBody>()
        .await
        .ok()
        .map(|body| body.error);
    match (status, detail.as_ref().map(|detail| detail.code.as_str())) {
        (401, Some("token_expired")) => AccountError::TokenExpired,
        (401, _) => AccountError::Unauthorized,
        (403, Some("device_revoked")) => AccountError::DeviceRevoked,
        _ => {
            let (code, message) = detail.map_or_else(
                || {
                    (
                        "http_error".to_owned(),
                        format!("账号服务器返回错误（HTTP {status}）。"),
                    )
                },
                |detail| (detail.code, detail.message),
            );
            AccountError::Server {
                status,
                code,
                message,
            }
        }
    }
}

async fn limited_body(mut response: Response, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(read_error)? {
        if data.len() as u64 + chunk.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "同步包超过大小上限",
            ));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

fn read_error(error: reqwest::Error) -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, network_message(&error))
}

fn network_message(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "连接账号服务器超时。".into()
    } else if error.is_connect() {
        "无法连接账号服务器。".into()
    } else {
        "与账号服务器通信失败。".into()
    }
}
