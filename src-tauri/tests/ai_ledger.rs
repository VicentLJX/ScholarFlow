#![cfg(feature = "ai")]

use scholarflow::ai::{
    estimate_tokens, month_key, AiClient, AiError, AiLedger, AiTask, ModelHub, ModelProfile,
    Provider,
};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::oneshot;

const KEY: &str = "synthetic-key";
const REPLY: &str = concat!(
    "data: {\"choices\":[{\"delta\":{\"content\":\"缓存\"}}]}\n\n",
    "data: {\"choices\":[{\"delta\":{\"content\":\"答案\"}}],\"usage\":{\"prompt_tokens\":40,\"completion_tokens\":7}}\n\n",
    "data: [DONE]\n\n"
);

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

const DECEMBER: u64 = 1_796_947_199; // 2026-12-10T23:59:59Z
const JANUARY: u64 = 1_798_847_999; // 2027-01-01T23:59:59Z

fn profile(base: &str, max_output_tokens: u32) -> ModelProfile {
    ModelProfile {
        id: "a1aebc63-f6b7-4a05-a8d9-44997d5a6f90".into(),
        label: "Ledger model".into(),
        provider: Provider::OpenAi,
        base_url: format!("{base}/v1/"),
        model: "mock-model".into(),
        max_output_tokens,
    }
}

async fn key() -> Result<String, AiError> {
    Ok(KEY.into())
}

async fn no_key() -> Result<String, AiError> {
    panic!("a cached answer or a refused budget must not read the credential")
}

#[test]
fn month_keys_follow_the_utc_calendar() {
    assert_eq!(month_key(at(0)), "1970-01");
    assert_eq!(month_key(at(951_868_799)), "2000-02");
    assert_eq!(month_key(at(946_684_799)), "1999-12");
    assert_eq!(month_key(at(DECEMBER)), "2026-12");
    assert_eq!(month_key(at(JANUARY)), "2027-01");
    assert_eq!(estimate_tokens("abcdef"), 2);
    assert_eq!(estimate_tokens("正常"), 2);
}

#[test]
fn identical_requests_are_answered_from_the_local_cache() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let ledger = AiLedger::new(directory.path());
    let (base, worker) = mock(1, |mut socket, request| {
        assert!(request.contains("cache me"));
        respond(&mut socket, REPLY);
    });
    let model = profile(&base, 64);
    let client = AiClient::new(Duration::from_secs(1)).unwrap();

    let (_open, stop) = oneshot::channel();
    let mut streamed = String::new();
    let first = runtime
        .block_on(ledger.run(
            &client,
            &model,
            key(),
            "cache me",
            None,
            true,
            at(DECEMBER),
            stop,
            |text| streamed.push_str(text),
        ))
        .unwrap();
    worker.join().unwrap();
    assert_eq!(
        (first.text.as_str(), first.cached, first.estimated),
        ("缓存答案", false, false)
    );
    assert_eq!(streamed, "缓存答案");
    assert_eq!(
        (first.usage.input_tokens, first.usage.output_tokens),
        (40, 7)
    );

    // The mock accepted exactly one connection: a second network request would fail.
    let (_open, stop) = oneshot::channel();
    let mut replayed = String::new();
    let second = runtime
        .block_on(ledger.run(
            &client,
            &model,
            no_key(),
            "cache me",
            None,
            true,
            at(DECEMBER),
            stop,
            |text| replayed.push_str(text),
        ))
        .unwrap();
    assert!(second.cached);
    assert_eq!(
        (second.text.as_str(), replayed.as_str()),
        ("缓存答案", "缓存答案")
    );
    assert_eq!(second.output_tokens, Some(7));
    assert_eq!(second.usage.total(), 47, "cached answers add no tokens");
    assert_eq!(
        (second.usage.requests, second.usage.cached_requests),
        (1, 1)
    );

    // Changing the output ceiling is a different request, as is asking for a fresh answer.
    let summary = ledger.summary(at(DECEMBER)).unwrap();
    assert_eq!(summary.cache_entries, 1);
    let (_open, stop) = oneshot::channel();
    let refused = runtime.block_on(ledger.run(
        &client,
        &profile(&base, 65),
        key(),
        "cache me",
        None,
        true,
        at(DECEMBER),
        stop,
        |_| {},
    ));
    assert_eq!(refused.unwrap_err(), AiError::Network);
    assert_eq!(ledger.clear_cache().unwrap(), 1);
    assert_eq!(ledger.summary(at(DECEMBER)).unwrap().cache_entries, 0);
}

#[test]
fn the_monthly_budget_reserves_the_worst_case_and_resets_next_month() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let ledger = AiLedger::new(directory.path());
    let client = AiClient::new(Duration::from_secs(1)).unwrap();
    let prompt = "budget prompt"; // 13 bytes -> 5 estimated tokens
    let need = estimate_tokens(prompt) + 64;

    // Worst case above the budget: refused before any credential or connection.
    let (_open, stop) = oneshot::channel();
    let refused = runtime.block_on(ledger.run(
        &client,
        &profile("http://127.0.0.1:9", 64),
        no_key(),
        prompt,
        Some(need - 1),
        false,
        at(DECEMBER),
        stop,
        |_| {},
    ));
    assert_eq!(refused.unwrap_err(), AiError::BudgetExceeded);
    assert_eq!(ledger.summary(at(DECEMBER)).unwrap().usage.requests, 0);

    // A slow in-flight request holds its reservation, so a concurrent one is refused.
    let (base, worker) = mock(1, |mut socket, _| {
        thread::sleep(Duration::from_millis(300));
        respond(&mut socket, REPLY);
    });
    let model = profile(&base, 64);
    let budget = Some(need + need / 2);
    let (first, second) = runtime.block_on(async {
        let (_a, stop_a) = oneshot::channel();
        let (_b, stop_b) = oneshot::channel();
        let first = ledger.run(
            &client,
            &model,
            key(),
            prompt,
            budget,
            false,
            at(DECEMBER),
            stop_a,
            |_| {},
        );
        let second = async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            assert_eq!(ledger.summary(at(DECEMBER)).unwrap().reserved, need);
            ledger
                .run(
                    &client,
                    &model,
                    no_key(),
                    prompt,
                    budget,
                    false,
                    at(DECEMBER),
                    stop_b,
                    |_| {},
                )
                .await
        };
        tokio::join!(first, second)
    });
    worker.join().unwrap();
    assert_eq!(second.unwrap_err(), AiError::BudgetExceeded);
    let first = first.unwrap();
    assert_eq!(first.usage.total(), 47);
    let summary = ledger.summary(at(DECEMBER)).unwrap();
    assert_eq!((summary.reserved, summary.usage.requests), (0, 1));

    // 47 used + 69 needed exceeds 103, but January starts from zero.
    let (_open, stop) = oneshot::channel();
    let december = runtime.block_on(ledger.run(
        &client,
        &model,
        no_key(),
        prompt,
        budget,
        false,
        at(DECEMBER),
        stop,
        |_| {},
    ));
    assert_eq!(december.unwrap_err(), AiError::BudgetExceeded);
    let (base, worker) = mock(1, |mut socket, _| respond(&mut socket, REPLY));
    let (_open, stop) = oneshot::channel();
    let january = runtime
        .block_on(ledger.run(
            &client,
            &profile(&base, 64),
            key(),
            prompt,
            budget,
            false,
            at(JANUARY),
            stop,
            |_| {},
        ))
        .unwrap();
    worker.join().unwrap();
    assert_eq!(
        (january.month.as_str(), january.usage.total()),
        ("2027-01", 47)
    );
    assert_eq!(ledger.summary(at(DECEMBER)).unwrap().usage.total(), 47);
}

#[test]
fn missing_usage_and_cancelled_streams_are_charged_by_estimate() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let ledger = AiLedger::new(directory.path());
    let client = AiClient::new(Duration::from_secs(1)).unwrap();
    let prompt = "estimate this prompt"; // 20 bytes -> 7 tokens

    let (base, worker) = mock(1, |mut socket, _| {
        respond(
            &mut socket,
            "data: {\"choices\":[{\"delta\":{\"content\":\"abcdef\"}}]}\n\ndata: [DONE]\n\n",
        )
    });
    let (_open, stop) = oneshot::channel();
    let outcome = runtime
        .block_on(ledger.run(
            &client,
            &profile(&base, 64),
            key(),
            prompt,
            None,
            false,
            at(DECEMBER),
            stop,
            |_| {},
        ))
        .unwrap();
    worker.join().unwrap();
    assert!(outcome.estimated);
    assert_eq!((outcome.input_tokens, outcome.output_tokens), (None, None));
    assert_eq!(
        (outcome.usage.input_tokens, outcome.usage.output_tokens),
        (7, 2)
    );
    assert_eq!(outcome.usage.estimated_requests, 1);

    // Text that already streamed before cancellation was produced, so it is charged.
    let (base, worker) = mock(1, |mut socket, _| {
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        write!(
            socket,
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"abcdefghi\"}}}}]}}\n\n"
        )
        .unwrap();
        socket.flush().unwrap();
        thread::sleep(Duration::from_millis(300));
    });
    let (send, stop) = oneshot::channel();
    let cancelled = runtime.block_on(async {
        let trigger = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let _ = send.send(());
        });
        let result = ledger
            .run(
                &client,
                &profile(&base, 64),
                key(),
                prompt,
                None,
                true,
                at(DECEMBER),
                stop,
                |_| {},
            )
            .await;
        trigger.abort();
        result
    });
    worker.join().unwrap();
    assert_eq!(cancelled.unwrap_err(), AiError::Cancelled);
    let summary = ledger.summary(at(DECEMBER)).unwrap();
    assert_eq!(
        (summary.usage.input_tokens, summary.usage.output_tokens),
        (14, 5)
    );
    assert_eq!(
        (summary.usage.requests, summary.usage.estimated_requests),
        (2, 2)
    );
    assert_eq!(
        summary.cache_entries, 0,
        "incomplete answers are not cached"
    );
}

#[test]
fn task_models_and_budget_persist_and_follow_profile_removal() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("ai-models.json"),
        r#"{"profiles":[],"defaultId":null}"#,
    )
    .unwrap();
    let mut hub = ModelHub::load(directory.path()).unwrap();
    let general = profile("https://general.example.test", 256);
    let mut translator = profile("https://translate.example.test", 512);
    translator.id = "b2aebc63-f6b7-4a05-a8d9-44997d5a6f90".into();
    hub.upsert(general.clone(), true).unwrap();
    hub.upsert(translator.clone(), false).unwrap();

    let unknown = BTreeMap::from([(
        AiTask::Question,
        "c3aebc63-f6b7-4a05-a8d9-44997d5a6f90".into(),
    )]);
    assert!(hub.set_preferences(unknown, None).is_err());
    assert!(hub.set_preferences(BTreeMap::new(), Some(0)).is_err());
    hub.set_preferences(
        BTreeMap::from([(AiTask::Translate, translator.id.clone())]),
        Some(50_000),
    )
    .unwrap();
    hub.persist(directory.path()).unwrap();

    let mut loaded = ModelHub::load(directory.path()).unwrap();
    assert_eq!(loaded.monthly_token_budget, Some(50_000));
    assert_eq!(
        loaded.profile_for(Some(AiTask::Translate)),
        Some(&translator)
    );
    assert_eq!(loaded.profile_for(Some(AiTask::Question)), Some(&general));
    assert_eq!(loaded.profile_for(None), Some(&general));
    let saved = std::fs::read_to_string(directory.path().join("ai-models.json")).unwrap();
    assert!(saved.contains("\"translate\""));

    loaded.remove(&translator.id).unwrap();
    assert!(loaded.task_models.is_empty());
    assert_eq!(loaded.profile_for(Some(AiTask::Translate)), Some(&general));
}

fn mock(
    connections: usize,
    handler: impl Fn(TcpStream, String) + Send + 'static,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let worker = thread::spawn(move || {
        for _ in 0..connections {
            let (socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.trim_end().split_once(": ") {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.parse().unwrap();
                    }
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            handler(socket, String::from_utf8(body).unwrap());
        }
    });
    (endpoint, worker)
}

fn respond(socket: &mut TcpStream, body: &str) {
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}
