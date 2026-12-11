#![cfg(feature = "ai")]

use scholarflow::ai::{AiClient, AiError, ModelHub, ModelProfile, Provider};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};
use tokio::sync::oneshot;

const MOCK_KEY: &str = "synthetic-key";

#[test]
fn discovers_models_using_only_the_provider_base_url_and_key() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for (provider, header, body, expected) in [
        (
            Provider::OpenAi,
            "authorization: Bearer synthetic-key",
            r#"{"data":[{"id":"mock-chat"},{"id":"mock-chat"},{"id":"mock-other"}]}"#,
            vec!["mock-chat", "mock-other"],
        ),
        (
            Provider::Anthropic,
            "x-api-key: synthetic-key",
            r#"{"data":[{"id":"claude-mock"}],"has_more":false}"#,
            vec!["claude-mock"],
        ),
        (
            Provider::Gemini,
            "x-goog-api-key: synthetic-key",
            r#"{"models":[{"name":"models/mock-gemini","supportedGenerationMethods":["generateContent"]},{"name":"models/mock-embed","supportedGenerationMethods":["embedContent"]}]}"#,
            vec!["mock-gemini"],
        ),
    ] {
        let (base, worker) = mock(move |mut socket, request| {
            assert_eq!(request.line, "GET /v1/models HTTP/1.1");
            assert!(request.headers.iter().any(|line| line == header));
            response(&mut socket, "200 OK", body);
        });
        let models = runtime
            .block_on(async {
                AiClient::new(Duration::from_secs(1))
                    .unwrap()
                    .models(provider, &format!("{base}/v1/"), MOCK_KEY)
                    .await
            })
            .unwrap();
        worker.join().unwrap();
        assert_eq!(models, expected);
    }
}

#[test]
fn saved_models_persist_default_without_credential_fields() {
    let temporary = tempfile::tempdir().unwrap();
    let mut hub = ModelHub::load(temporary.path()).unwrap();
    let first = profile(Provider::OpenAi, "https://api.example.test".into());
    let mut second = profile(Provider::Gemini, "https://other.example.test".into());
    second.id = "a0aebc63-f6b7-4a05-a8d9-44997d5a6f90".into();
    hub.upsert(first.clone(), false).unwrap();
    hub.upsert(second.clone(), true).unwrap();
    hub.persist(temporary.path()).unwrap();
    let mut loaded = ModelHub::load(temporary.path()).unwrap();
    assert_eq!(loaded.default_id, Some(second.id.clone()));
    assert_eq!(loaded.profiles, [first.clone(), second.clone()]);
    loaded.remove(&second.id).unwrap();
    assert_eq!(loaded.default_id, Some(first.id.clone()));

    let mut invalid = first;
    invalid.base_url = "https://secret@host.example.test/v1".into();
    assert_eq!(invalid.validate(), Err(AiError::InvalidProfile));
    assert!(loaded.upsert(invalid, true).is_err());
    let data = std::fs::read_to_string(temporary.path().join("ai-models.json")).unwrap();
    assert!(!data.contains("apiKey"));
}

#[test]
fn provider_reported_budget_overrun_is_rejected() {
    let (base, worker) = mock(|mut socket, _| {
        response(&mut socket, "200 OK",
        "data: {\"choices\":[{\"delta\":{\"content\":\"over budget\"}}],\"usage\":{\"completion_tokens\":33}}\n\n")
    });
    let (_keep_open, stop) = oneshot::channel();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut output = String::new();
    let result = runtime.block_on(async {
        AiClient::new(Duration::from_secs(1))
            .unwrap()
            .stream(
                &profile(Provider::OpenAi, base),
                MOCK_KEY,
                "test",
                stop,
                |text| output.push_str(text),
            )
            .await
    });
    worker.join().unwrap();
    assert_eq!(result.unwrap_err(), AiError::OutputLimit);
    assert!(output.is_empty());
}

fn profile(provider: Provider, endpoint: String) -> ModelProfile {
    ModelProfile {
        id: "a1aebc63-f6b7-4a05-a8d9-44997d5a6f90".into(),
        label: "Example model".into(),
        provider,
        base_url: format!("{endpoint}/v1/"),
        model: "mock-model".into(),
        max_output_tokens: 32,
    }
}

#[test]
fn providers_stream_native_events_and_send_explicit_budgets() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for (provider, path, auth_header, budget, body) in [
        (Provider::OpenAi, "/v1/chat/completions", "authorization: Bearer synthetic-key", "max_tokens", concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"正\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"常\"}}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n")),
        (Provider::Anthropic, "/v1/messages", "x-api-key: synthetic-key", "max_tokens", concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"正常\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":2}}\n\n",
            "data: {\"type\":\"message_stop\"}\n\n")),
        (Provider::Gemini, "/v1/models/mock-model:streamGenerateContent?alt=sse", "x-goog-api-key: synthetic-key", "maxOutputTokens", concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"正常\"}]},\"finishReason\":\"STOP\"}],",
            "\"usageMetadata\":{\"promptTokenCount\":5,\"candidatesTokenCount\":2}}\n\n")),
    ] {
        let (base, worker) = mock(move |mut socket, request| {
            assert_eq!(request.line, format!("POST {path} HTTP/1.1"));
            assert!(request.headers.iter().any(|line| line == auth_header));
            assert!(request.body.contains(&format!("\"{budget}\":32")));
            assert!(request.body.contains("synthetic prompt"));
            response(&mut socket, "200 OK", body);
        });
        let (keep_open, cancel) = oneshot::channel();
        let mut output = String::new();
        let report = runtime.block_on(async {
            AiClient::new(Duration::from_secs(1)).unwrap().stream(&profile(provider, base), MOCK_KEY, "synthetic prompt", cancel, |text| output.push_str(text)).await
        }).unwrap();
        drop(keep_open);
        worker.join().unwrap();
        assert_eq!(output, "正常");
        assert_eq!(report.text, output);
        assert_eq!(report.input_tokens, Some(5));
        assert_eq!(report.output_tokens, Some(2));
    }
}

#[test]
fn status_errors_are_sanitized_and_a_waiting_stream_can_be_stopped() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    for (status, expected) in [
        ("401 Unauthorized", AiError::Unauthorized),
        ("429 Too Many Requests", AiError::RateLimited),
    ] {
        let (base, worker) = mock(move |mut socket, _| {
            response(&mut socket, status, "synthetic-key echoed by provider")
        });
        let (_keep_open, stop) = oneshot::channel();
        let result = runtime.block_on(async {
            AiClient::new(Duration::from_secs(1))
                .unwrap()
                .stream(
                    &profile(Provider::OpenAi, base),
                    MOCK_KEY,
                    "test",
                    stop,
                    |_| {},
                )
                .await
        });
        worker.join().unwrap();
        assert_eq!(result.unwrap_err(), expected);
        assert!(!expected.to_string().contains(MOCK_KEY));
    }

    for expected in [AiError::Cancelled, AiError::Timeout] {
        let (base, worker) = mock(move |mut socket, _| {
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            thread::sleep(Duration::from_millis(250));
        });
        let (send, stop) = oneshot::channel();
        let result = runtime.block_on(async {
            let cancel = expected == AiError::Cancelled;
            let trigger = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(if cancel { 40 } else { 400 })).await;
                let _ = send.send(());
            });
            let value = AiClient::new(Duration::from_millis(120))
                .unwrap()
                .stream(
                    &profile(Provider::OpenAi, base),
                    MOCK_KEY,
                    "test",
                    stop,
                    |_| {},
                )
                .await;
            trigger.abort();
            value
        });
        worker.join().unwrap();
        assert_eq!(result.unwrap_err(), expected);
    }
}

struct Request {
    line: String,
    headers: Vec<String>,
    body: String,
}

fn mock(
    handler: impl FnOnce(TcpStream, Request) + Send + 'static,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut headers = Vec::new();
        let mut length = 0;
        loop {
            let mut header = String::new();
            assert_ne!(reader.read_line(&mut header).unwrap(), 0);
            if header == "\r\n" {
                break;
            }
            if let Some((name, value)) = header.trim_end().split_once(": ") {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.parse().unwrap();
                }
            }
            headers.push(header.trim_end().to_owned());
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        handler(
            socket,
            Request {
                line: line.trim_end().into(),
                headers,
                body: String::from_utf8(body).unwrap(),
            },
        );
    });
    (endpoint, worker)
}

fn response(socket: &mut TcpStream, status: &str, body: &str) {
    write!(socket, "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
}
