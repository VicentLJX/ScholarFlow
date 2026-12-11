use super::{network_error, AiError, ModelProfile, Provider, RunReport};
use serde_json::Value;

const MAX_EVENT_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 128 * 1024;

pub(super) async fn read(
    mut response: reqwest::Response,
    profile: &ModelProfile,
    mut on_text: impl FnMut(&str),
) -> Result<RunReport, AiError> {
    let mut frames = Sse::default();
    let mut state = StreamState::default();
    let mut total = 0;
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        total += chunk.len();
        if total > MAX_BODY_BYTES {
            return Err(AiError::OutputLimit);
        }
        for part in chunk.split_inclusive(|b| *b == b'\n') {
            if let Some(event) = frames.push(part)? {
                if event == b"[DONE]" && profile.provider == Provider::OpenAi {
                    state.finished = true;
                    return state.complete();
                }
                state.event(profile, &event, &mut on_text)?;
                if state.finished && profile.provider == Provider::Anthropic {
                    return state.complete();
                }
            }
        }
    }
    state.complete()
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: Vec<u8>,
}

impl Sse {
    fn push(&mut self, part: &[u8]) -> Result<Option<Vec<u8>>, AiError> {
        if self.line.len() + part.len() > MAX_EVENT_BYTES {
            return Err(AiError::InvalidStream);
        }
        self.line.extend_from_slice(part);
        if !part.ends_with(b"\n") {
            return Ok(None);
        }
        self.line.pop();
        if self.line.ends_with(b"\r") {
            self.line.pop();
        }
        let frame = if self.line.is_empty() && !self.data.is_empty() {
            Some(std::mem::take(&mut self.data))
        } else {
            if let Some(data) = self.line.strip_prefix(b"data:") {
                if self.data.len() + data.len() + 1 > MAX_EVENT_BYTES {
                    return Err(AiError::InvalidStream);
                }
                if !self.data.is_empty() {
                    self.data.push(b'\n');
                }
                self.data
                    .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
            }
            None
        };
        self.line.clear();
        Ok(frame)
    }
}

#[derive(Default)]
struct StreamState {
    report: RunReport,
    finished: bool,
}

impl StreamState {
    fn complete(self) -> Result<RunReport, AiError> {
        if self.finished && !self.report.text.is_empty() {
            Ok(self.report)
        } else {
            Err(AiError::InvalidStream)
        }
    }

    fn event(
        &mut self,
        profile: &ModelProfile,
        frame: &[u8],
        on_text: &mut impl FnMut(&str),
    ) -> Result<(), AiError> {
        let data: Value = serde_json::from_slice(frame).map_err(|_| AiError::InvalidStream)?;
        if data.get("error").is_some() || data.get("type").and_then(Value::as_str) == Some("error")
        {
            return Err(AiError::Provider);
        }
        let (input, output) = match profile.provider {
            Provider::OpenAi => ("/usage/prompt_tokens", "/usage/completion_tokens"),
            Provider::Anthropic => ("/message/usage/input_tokens", "/usage/output_tokens"),
            Provider::Gemini => (
                "/usageMetadata/promptTokenCount",
                "/usageMetadata/candidatesTokenCount",
            ),
        };
        self.report.input_tokens = data
            .pointer(input)
            .and_then(Value::as_u64)
            .or(self.report.input_tokens);
        self.report.output_tokens = data
            .pointer(output)
            .and_then(Value::as_u64)
            .or(self.report.output_tokens);
        if self
            .report
            .output_tokens
            .is_some_and(|count| count > u64::from(profile.max_output_tokens))
        {
            return Err(AiError::OutputLimit);
        }
        match profile.provider {
            Provider::OpenAi => {
                self.finished |= data
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    .is_some();
                self.emit(data.pointer("/choices/0/delta/content"), on_text)?;
            }
            Provider::Anthropic => match data.get("type").and_then(Value::as_str) {
                Some("message_stop") => self.finished = true,
                Some("content_block_delta")
                    if data.pointer("/delta/type").and_then(Value::as_str)
                        == Some("text_delta") =>
                {
                    self.emit(data.pointer("/delta/text"), on_text)?;
                }
                _ => {}
            },
            Provider::Gemini => {
                self.finished |= data
                    .pointer("/candidates/0/finishReason")
                    .and_then(Value::as_str)
                    .is_some();
                if let Some(parts) = data
                    .pointer("/candidates/0/content/parts")
                    .and_then(Value::as_array)
                {
                    for part in parts {
                        if part.get("thought").and_then(Value::as_bool) != Some(true) {
                            self.emit(part.get("text"), on_text)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn emit(
        &mut self,
        text: Option<&Value>,
        on_text: &mut impl FnMut(&str),
    ) -> Result<(), AiError> {
        if let Some(text) = text.and_then(Value::as_str).filter(|text| !text.is_empty()) {
            if self.report.text.len() + text.len() > MAX_TEXT_BYTES {
                return Err(AiError::OutputLimit);
            }
            self.report.text.push_str(text);
            on_text(text);
        }
        Ok(())
    }
}
