mod ledger;
mod profiles;
mod stream;
pub use ledger::{
    estimate_tokens, month_key, AiLedger, MonthUsage, RunOutcome, UsageSummary, MAX_MONTHLY_BUDGET,
};
pub use profiles::{AiTask, ModelHub};

use reqwest::{header, Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fmt, time::Duration};
use tokio::sync::oneshot;
use url::{Host, Url};

const MAX_PROMPT_BYTES: usize = 24_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    OpenAi,
    Anthropic,
    Gemini,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelProfile {
    pub id: String,
    pub label: String,
    pub provider: Provider,
    pub base_url: String,
    pub model: String,
    pub max_output_tokens: u32,
}

impl ModelProfile {
    pub fn validate(&self) -> Result<(), AiError> {
        self.endpoint().map(drop)
    }

    fn endpoint(&self) -> Result<Url, AiError> {
        if !matches!(self.label.trim().chars().count(), 1..=80)
            || !valid_model_name(&self.model)
            || !(1..=4096).contains(&self.max_output_tokens)
        {
            return Err(AiError::InvalidProfile);
        }
        let mut url = base_endpoint(&self.base_url)?;
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| AiError::InvalidProfile)?;
        segments.pop_if_empty();
        match self.provider {
            Provider::OpenAi => {
                segments.extend(["chat", "completions"]);
            }
            Provider::Anthropic => {
                segments.push("messages");
            }
            Provider::Gemini => {
                let model = self.model.strip_prefix("models/").unwrap_or(&self.model);
                if model.is_empty() || model.contains('/') || model.contains(':') {
                    return Err(AiError::InvalidProfile);
                }
                segments.extend(["models", &format!("{model}:streamGenerateContent")]);
            }
        }
        drop(segments);
        if self.provider == Provider::Gemini {
            url.query_pairs_mut().append_pair("alt", "sse");
        }
        Ok(url)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiError {
    InvalidProfile,
    InvalidPrompt,
    InvalidKey,
    Unauthorized,
    RateLimited,
    Timeout,
    Network,
    Provider,
    InvalidStream,
    InvalidModelList,
    Cancelled,
    OutputLimit,
    BudgetExceeded,
    Ledger,
}

impl fmt::Display for AiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidProfile => {
                "请检查模型、输出上限和 API 地址。地址须为 HTTPS 或本机环回测试地址。"
            }
            Self::InvalidPrompt => "请输入内容，单次输入最多 24,000 字节。",
            Self::InvalidKey => "请填写有效的 API 密钥。",
            Self::Unauthorized => "服务商拒绝了凭据或模型访问权限。",
            Self::RateLimited => "服务商限制了请求频率，请稍后重试。",
            Self::Timeout => "等待模型响应超时。",
            Self::Network => "无法连接模型服务。",
            Self::Provider => "模型服务拒绝或中断了请求。",
            Self::InvalidStream => "服务商返回了无效或不完整的流。",
            Self::InvalidModelList => "服务商返回了无法读取的模型列表。",
            Self::Cancelled => "请求已取消。",
            Self::OutputLimit => "模型响应超过本机输出限制。",
            Self::BudgetExceeded => {
                "本月 AI Token 预算不足以发送此请求（按输入估算加最大输出预留）。可在 AI 模型设置中调整预算。"
            }
            Self::Ledger => "无法读取或更新本机 AI 用量记录或缓存。",
        })
    }
}

impl std::error::Error for AiError {}

impl From<AiError> for String {
    fn from(error: AiError) -> Self {
        error.to_string()
    }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub text: String,
}

pub struct AiClient(Client);

impl AiClient {
    pub fn new(idle_timeout: Duration) -> Result<Self, AiError> {
        Client::builder()
            .connect_timeout(idle_timeout)
            .read_timeout(idle_timeout)
            .timeout(Duration::from_secs(180))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map(Self)
            .map_err(|_| AiError::Network)
    }

    pub async fn stream(
        &self,
        profile: &ModelProfile,
        key: &str,
        prompt: &str,
        stop: oneshot::Receiver<()>,
        on_text: impl FnMut(&str),
    ) -> Result<RunReport, AiError> {
        let request = self.request(profile, key, prompt)?;
        tokio::select! {
            biased;
            _ = stop => Err(AiError::Cancelled),
            result = async {
                let response = request.send().await.map_err(network_error)?;
                check_status(response.status())?;
                stream::read(response, profile, on_text).await
            } => result,
        }
    }

    pub async fn models(
        &self,
        provider: Provider,
        base_url: &str,
        key: &str,
    ) -> Result<Vec<String>, AiError> {
        let mut endpoint = base_endpoint(base_url)?;
        endpoint
            .path_segments_mut()
            .map_err(|_| AiError::InvalidProfile)?
            .pop_if_empty()
            .push("models");
        let mut cursor: Option<(&str, String)> = None;
        let mut models = BTreeSet::new();
        for _ in 0..12 {
            let mut page = endpoint.clone();
            if let Some((name, value)) = cursor.as_ref() {
                page.query_pairs_mut().append_pair(name, value);
            }
            let mut response = authorize(self.0.get(page), provider, key)?
                .send()
                .await
                .map_err(network_error)?;
            check_status(response.status())?;
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(network_error)? {
                if body.len() + chunk.len() > 2 * 1024 * 1024 {
                    return Err(AiError::InvalidModelList);
                }
                body.extend_from_slice(&chunk);
            }
            let data: Value =
                serde_json::from_slice(&body).map_err(|_| AiError::InvalidModelList)?;
            let key = if provider == Provider::Gemini {
                "models"
            } else {
                "data"
            };
            let entries = data
                .get(key)
                .and_then(Value::as_array)
                .ok_or(AiError::InvalidModelList)?;
            models.extend(
                entries
                    .iter()
                    .filter_map(|entry| model_name(provider, entry))
                    .filter(|id| valid_model_name(id))
                    .map(str::to_owned),
            );
            let next = match provider {
                Provider::Anthropic
                    if data.get("has_more").and_then(Value::as_bool) == Some(true) =>
                {
                    data.get("last_id")
                        .and_then(Value::as_str)
                        .map(|value| ("after_id", value.to_owned()))
                }
                Provider::Gemini => data
                    .get("nextPageToken")
                    .and_then(Value::as_str)
                    .map(|value| ("pageToken", value.to_owned())),
                _ => None,
            };
            if next.is_none() || next == cursor {
                break;
            }
            cursor = next;
        }
        Ok(models.into_iter().collect())
    }

    fn request(
        &self,
        profile: &ModelProfile,
        key: &str,
        prompt: &str,
    ) -> Result<RequestBuilder, AiError> {
        if prompt.trim().is_empty() || prompt.len() > MAX_PROMPT_BYTES {
            return Err(AiError::InvalidPrompt);
        }
        let request = self
            .0
            .post(profile.endpoint()?)
            .header(header::ACCEPT, "text/event-stream");
        let body = match profile.provider {
            Provider::OpenAi | Provider::Anthropic => {
                json!({"model": profile.model, "messages": [{"role": "user", "content": prompt}],
                "max_tokens": profile.max_output_tokens, "stream": true})
            }
            Provider::Gemini => json!({"contents": [{"role": "user", "parts": [{"text": prompt}]}],
                "generationConfig": {"maxOutputTokens": profile.max_output_tokens}}),
        };
        Ok(authorize(request, profile.provider, key)?.json(&body))
    }
}

fn valid_model_name(name: &str) -> bool {
    (1..=160).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:/".contains(&byte))
}

fn model_name(provider: Provider, entry: &Value) -> Option<&str> {
    if provider != Provider::Gemini {
        return entry.get("id")?.as_str();
    }
    let methods = entry.get("supportedGenerationMethods")?.as_array()?;
    if !methods.iter().any(|method| {
        matches!(
            method.as_str(),
            Some("generateContent" | "streamGenerateContent")
        )
    }) {
        return None;
    }
    entry.get("name")?.as_str()?.strip_prefix("models/")
}

fn base_endpoint(base_url: &str) -> Result<Url, AiError> {
    if base_url.len() > 2048 {
        return Err(AiError::InvalidProfile);
    }
    let url = Url::parse(base_url).map_err(|_| AiError::InvalidProfile)?;
    let loopback = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if !(url.scheme() == "https" || (url.scheme() == "http" && loopback))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AiError::InvalidProfile);
    }
    Ok(url)
}

fn authorize(
    request: RequestBuilder,
    provider: Provider,
    key: &str,
) -> Result<RequestBuilder, AiError> {
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(AiError::InvalidKey);
    }
    Ok(match provider {
        Provider::OpenAi => request.bearer_auth(key),
        Provider::Anthropic => request
            .header("x-api-key", sensitive_header(key)?)
            .header("anthropic-version", "2023-06-01"),
        Provider::Gemini => request.header("x-goog-api-key", sensitive_header(key)?),
    })
}

fn check_status(status: StatusCode) -> Result<(), AiError> {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(AiError::Unauthorized),
        StatusCode::TOO_MANY_REQUESTS => Err(AiError::RateLimited),
        status if status.is_success() => Ok(()),
        _ => Err(AiError::Provider),
    }
}

fn sensitive_header(value: &str) -> Result<header::HeaderValue, AiError> {
    let mut header = header::HeaderValue::from_str(value).map_err(|_| AiError::InvalidKey)?;
    header.set_sensitive(true);
    Ok(header)
}

fn network_error(error: reqwest::Error) -> AiError {
    if error.is_timeout() {
        AiError::Timeout
    } else {
        AiError::Network
    }
}
