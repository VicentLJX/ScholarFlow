//! Cumulative token budget and local response cache for model requests.
//!
//! The ledger counts provider-reported usage per UTC month. When a provider omits usage the
//! request is charged with a conservative byte-based estimate and flagged as estimated. Budget
//! checks reserve the worst case (estimated input plus the profile's output ceiling) before a
//! request is sent, so concurrent requests cannot jointly overspend.

use super::{AiClient, AiError, ModelProfile, RunReport};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    future::Future,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;

const USAGE: &str = "ai-usage.json";
const CACHE: &str = "cache";
const MAX_CACHE_ENTRIES: usize = 200;
const MAX_CACHE_BYTES: u64 = 512 * 1024;
const KEPT_MONTHS: usize = 24;
pub const MAX_MONTHLY_BUDGET: u64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MonthUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub requests: u64,
    pub estimated_requests: u64,
    pub cached_requests: u64,
}

impl MonthUsage {
    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Ledger {
    months: BTreeMap<String, MonthUsage>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub month: String,
    pub usage: MonthUsage,
    pub reserved: u64,
    pub cache_entries: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunOutcome {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub text: String,
    pub cached: bool,
    pub estimated: bool,
    pub month: String,
    pub usage: MonthUsage,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CachedAnswer {
    text: String,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

/// Rough upper-leaning estimate: about one token per three UTF-8 bytes.
pub fn estimate_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(3)
}

/// `YYYY-MM` for a point in time, in UTC.
pub fn month_key(time: SystemTime) -> String {
    let days = time
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    // Civil-from-days (Howard Hinnant), proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}")
}

/// Shared budget state for one application-local AI directory.
pub struct AiLedger {
    root: PathBuf,
    reserved: Mutex<u64>,
}

struct Reservation<'a> {
    ledger: &'a AiLedger,
    amount: u64,
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        if let Ok(mut reserved) = self.ledger.reserved.lock() {
            *reserved = reserved.saturating_sub(self.amount);
        }
    }
}

impl AiLedger {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            reserved: Mutex::new(0),
        }
    }

    pub fn summary(&self, now: SystemTime) -> io::Result<UsageSummary> {
        let reserved = *self.reserved.lock().map_err(|_| poisoned())?;
        let month = month_key(now);
        let usage = load_ledger(&self.root)?
            .months
            .get(&month)
            .copied()
            .unwrap_or_default();
        Ok(UsageSummary {
            month,
            usage,
            reserved,
            cache_entries: cache_files(&self.root)?.len(),
        })
    }

    pub fn clear_cache(&self) -> io::Result<usize> {
        let files = cache_files(&self.root)?;
        for (path, _) in &files {
            fs::remove_file(path)?;
        }
        Ok(files.len())
    }

    /// Runs one request through the cache and budget. `key` is only awaited when the
    /// provider has to be contacted, so cached answers never touch credentials.
    #[allow(clippy::too_many_arguments)]
    pub async fn run<E: From<AiError>>(
        &self,
        client: &AiClient,
        profile: &ModelProfile,
        key: impl Future<Output = Result<String, E>>,
        prompt: &str,
        budget: Option<u64>,
        use_cache: bool,
        now: SystemTime,
        stop: oneshot::Receiver<()>,
        mut on_text: impl FnMut(&str),
    ) -> Result<RunOutcome, E> {
        let month = month_key(now);
        let cache_key = cache_key(profile, prompt);
        if use_cache {
            if let Some(answer) = read_cache(&self.root, &cache_key)? {
                on_text(&answer.text);
                let usage = self.record(&month, |usage| usage.cached_requests += 1)?;
                return Ok(RunOutcome {
                    input_tokens: answer.input_tokens,
                    output_tokens: answer.output_tokens,
                    text: answer.text,
                    cached: true,
                    estimated: false,
                    month,
                    usage,
                });
            }
        }
        let reservation = self.reserve(
            &month,
            budget,
            estimate_tokens(prompt) + u64::from(profile.max_output_tokens),
        )?;
        let secret = key.await?;
        let mut streamed = String::new();
        let result = client
            .stream(profile, &secret, prompt, stop, |text| {
                streamed.push_str(text);
                on_text(text);
            })
            .await;
        let outcome = match result {
            Ok(report) => self.settle(&month, prompt, report, use_cache.then_some(&cache_key)),
            Err(error) => {
                // Text already streamed was produced (and likely billed) by the provider.
                if !streamed.is_empty() {
                    self.record(&month, |usage| {
                        usage.input_tokens += estimate_tokens(prompt);
                        usage.output_tokens += estimate_tokens(&streamed);
                        usage.requests += 1;
                        usage.estimated_requests += 1;
                    })?;
                }
                Err(error.into())
            }
        };
        drop(reservation);
        outcome
    }

    fn settle<E: From<AiError>>(
        &self,
        month: &str,
        prompt: &str,
        report: RunReport,
        cache: Option<&String>,
    ) -> Result<RunOutcome, E> {
        let estimated = report.input_tokens.is_none() || report.output_tokens.is_none();
        let input = report
            .input_tokens
            .unwrap_or_else(|| estimate_tokens(prompt));
        let output = report
            .output_tokens
            .unwrap_or_else(|| estimate_tokens(&report.text));
        let usage = self.record(month, |usage| {
            usage.input_tokens = usage.input_tokens.saturating_add(input);
            usage.output_tokens = usage.output_tokens.saturating_add(output);
            usage.requests += 1;
            usage.estimated_requests += u64::from(estimated);
        })?;
        if let Some(key) = cache {
            // A cache write failure must not discard a completed, already billed answer.
            let _ = write_cache(
                &self.root,
                key,
                &CachedAnswer {
                    text: report.text.clone(),
                    input_tokens: report.input_tokens,
                    output_tokens: report.output_tokens,
                },
            );
        }
        Ok(RunOutcome {
            input_tokens: report.input_tokens,
            output_tokens: report.output_tokens,
            text: report.text,
            cached: false,
            estimated,
            month: month.to_owned(),
            usage,
        })
    }

    fn reserve(
        &self,
        month: &str,
        budget: Option<u64>,
        need: u64,
    ) -> Result<Reservation<'_>, AiError> {
        let mut reserved = self.reserved.lock().map_err(|_| AiError::Provider)?;
        if let Some(limit) = budget {
            let used = load_ledger(&self.root)
                .map_err(|_| AiError::Ledger)?
                .months
                .get(month)
                .map(MonthUsage::total)
                .unwrap_or(0);
            if used.saturating_add(*reserved).saturating_add(need) > limit {
                return Err(AiError::BudgetExceeded);
            }
        }
        *reserved += need;
        Ok(Reservation {
            ledger: self,
            amount: need,
        })
    }

    fn record(
        &self,
        month: &str,
        update: impl FnOnce(&mut MonthUsage),
    ) -> Result<MonthUsage, AiError> {
        let _reserved = self.reserved.lock().map_err(|_| AiError::Ledger)?;
        let mut ledger = load_ledger(&self.root).map_err(|_| AiError::Ledger)?;
        let usage = ledger.months.entry(month.to_owned()).or_default();
        update(usage);
        let usage = *usage;
        while ledger.months.len() > KEPT_MONTHS {
            ledger.months.pop_first();
        }
        write_atomic(&self.root, USAGE, &ledger).map_err(|_| AiError::Ledger)?;
        Ok(usage)
    }
}

fn load_ledger(root: &Path) -> io::Result<Ledger> {
    match fs::read(root.join(USAGE)) {
        Ok(bytes) if bytes.len() <= 256 * 1024 => {
            serde_json::from_slice(&bytes).map_err(|_| invalid("无法读取 AI 用量记录。"))
        }
        Ok(_) => Err(invalid("无法读取 AI 用量记录。")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Ledger::default()),
        Err(error) => Err(error),
    }
}

fn cache_key(profile: &ModelProfile, prompt: &str) -> String {
    let material = serde_json::to_vec(&(
        profile.provider,
        &profile.base_url,
        &profile.model,
        profile.max_output_tokens,
        prompt,
    ))
    .unwrap_or_default();
    Sha256::digest(material)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn read_cache(root: &Path, key: &str) -> Result<Option<CachedAnswer>, AiError> {
    let path = root.join(CACHE).join(format!("{key}.json"));
    match fs::metadata(&path) {
        Ok(meta) if meta.len() <= MAX_CACHE_BYTES => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AiError::Ledger),
    }
    let bytes = fs::read(&path).map_err(|_| AiError::Ledger)?;
    // A damaged entry is treated as a miss and replaced by the next completed answer.
    Ok(serde_json::from_slice(&bytes).ok())
}

fn write_cache(root: &Path, key: &str, answer: &CachedAnswer) -> io::Result<()> {
    let directory = root.join(CACHE);
    write_atomic(&directory, &format!("{key}.json"), answer)?;
    let mut files = cache_files(root)?;
    if files.len() > MAX_CACHE_ENTRIES {
        files.sort_by_key(|(_, modified)| *modified);
        for (path, _) in &files[..files.len() - MAX_CACHE_ENTRIES] {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

fn cache_files(root: &Path) -> io::Result<Vec<(PathBuf, SystemTime)>> {
    let entries = match fs::read_dir(root.join(CACHE)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let named = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit()));
        if named && path.extension().is_some_and(|ext| ext == "json") {
            files.push((path, entry.metadata()?.modified()?));
        }
    }
    Ok(files)
}

fn write_atomic(directory: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let mut draft = tempfile::NamedTempFile::new_in(directory)?;
    draft.write_all(&serde_json::to_vec(value).map_err(io::Error::other)?)?;
    draft.as_file().sync_all()?;
    draft
        .persist(directory.join(name))
        .map_err(|error| error.error)?;
    Ok(())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn poisoned() -> io::Error {
    io::Error::other("AI 用量状态不可用。")
}
