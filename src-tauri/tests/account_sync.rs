#![cfg(feature = "account-sync")]
//! Runs the account client and sync transport against an in-memory loopback
//! server that follows docs/api/account-sync-v1.md.

use scholarflow::{
    backup::restore_backup,
    metadata_transport::{
        account::{AccountClient, AccountError, AccountTransport, DeviceInfo},
        exchange_metadata, MetadataTransport,
    },
    Library,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{mpsc, Arc, Mutex},
    thread,
    time::Duration,
};
use tempfile::tempdir;

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");
const PASSWORD: &str = "fixture-password";

/// (library, key, body)
type StoredObject = (String, String, Vec<u8>);

#[derive(Default)]
struct State {
    users: BTreeMap<String, (String, String)>, // email -> (password, user uuid)
    revoked: Vec<String>,                      // device uuids
    sessions: BTreeMap<String, Session>,       // access token -> session
    refresh: BTreeMap<String, String>,         // refresh token -> access token
    used_refresh: Vec<String>,
    libraries: BTreeMap<String, String>, // library uuid -> owner email
    objects: Vec<StoredObject>,          // index + 1 = seq
    blobs: BTreeMap<(String, String), Vec<u8>>,
    counter: u64,
    page_size: usize,
}

#[derive(Clone)]
struct Session {
    email: String,
    device: String,
    expired: bool,
    revoked: bool,
}

struct Server {
    base: String,
    state: Arc<Mutex<State>>,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State {
            page_size: 2,
            ..State::default()
        }));
        let (stop, stopped) = mpsc::channel();
        let shared = state.clone();
        let worker = thread::spawn(move || loop {
            if stopped.try_recv().is_ok() {
                return;
            }
            match listener.accept() {
                Ok((stream, _)) => serve(stream, &shared),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(error) => panic!("mock listener: {error}"),
            }
        });
        Self {
            base,
            state,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        let _ = self.worker.take().unwrap().join();
    }
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut input = BufReader::new(&stream);
    let mut head = String::new();
    if input.read_line(&mut head).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = head.split_ascii_whitespace();
    let method = parts.next().unwrap().to_owned();
    let target = parts.next().unwrap().to_owned();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        input.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers
        .get("content-length")
        .map_or(0, |value| value.parse().unwrap());
    let mut body = vec![0; length];
    input.read_exact(&mut body).unwrap();
    let (status, content_type, reply) = {
        let mut state = state.lock().unwrap();
        route(&mut state, &method, &target, &headers, body)
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
        reply.len()
    )
    .unwrap();
    stream.write_all(&reply).unwrap();
}

type Reply = (&'static str, &'static str, Vec<u8>);

#[test]
fn probes_the_server_without_credentials_and_rejects_incompatible_responses() {
    let server = Server::start();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let client = AccountClient::new(&server.base).unwrap();
        assert_eq!(client.check_server().await.unwrap(), 1);

        for instance in ["wrong-version", "wrong-service", "large-response", "legacy"] {
            let client = AccountClient::new(&format!("{}/{instance}", server.base)).unwrap();
            assert!(client.check_server().await.is_err(), "accepted {instance}");
        }
    });
    let state = server.state.lock().unwrap();
    assert!(state.sessions.is_empty() && state.libraries.is_empty());
}

fn ok(status: &'static str, value: Value) -> Reply {
    (status, "application/json", value.to_string().into_bytes())
}

fn error(status: &'static str, code: &str) -> Reply {
    ok(
        status,
        json!({"error": {"code": code, "message": format!("模拟错误：{code}")}}),
    )
}

fn new_session(state: &mut State, email: &str, device: &str) -> Value {
    state.counter += 1;
    let access = format!("access-{}", state.counter);
    let refresh = format!("refresh-{}", state.counter);
    state.sessions.insert(
        access.clone(),
        Session {
            email: email.into(),
            device: device.into(),
            expired: false,
            revoked: false,
        },
    );
    state.refresh.insert(refresh.clone(), access.clone());
    let user = &state.users[email].1;
    json!({
        "accessToken": access, "accessExpiresAt": 1, "refreshToken": refresh, "refreshExpiresAt": 2,
        "user": {"id": user, "email": email, "displayName": "测试"},
        "device": {"id": device, "name": "fixture", "platform": "macos", "createdAt": 0, "lastSeenAt": 0, "revokedAt": null, "current": true}
    })
}

fn route(
    state: &mut State,
    method: &str,
    target: &str,
    headers: &BTreeMap<String, String>,
    body: Vec<u8>,
) -> Reply {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method == "GET" && path.ends_with("/api/v1/status") {
        assert!(!headers.contains_key("authorization") && !headers.contains_key("cookie"));
        assert!(body.is_empty() && query.is_empty());
        return match path {
            "/api/v1/status" => ok(
                "200 OK",
                json!({"service": "scholarflow-sync", "apiVersion": 1}),
            ),
            "/wrong-version/api/v1/status" => ok(
                "200 OK",
                json!({"service": "scholarflow-sync", "apiVersion": 2}),
            ),
            "/wrong-service/api/v1/status" => ok(
                "200 OK",
                json!({"service": "another-service", "apiVersion": 1}),
            ),
            "/large-response/api/v1/status" => ok(
                "200 OK",
                json!({"service": "scholarflow-sync", "apiVersion": 1, "extra": "x".repeat(4096)}),
            ),
            _ => error("404 Not Found", "not_found"),
        };
    }
    let path = path.strip_prefix("/api/v1/").expect("versioned path");
    let segments: Vec<&str> = path.split('/').collect();
    let input = || serde_json::from_slice::<Value>(&body).unwrap();
    match (method, segments.as_slice()) {
        ("POST", ["auth", "register"]) => {
            let value = input();
            let email = value["email"].as_str().unwrap().to_owned();
            if state.users.contains_key(&email) {
                return error("409 Conflict", "email_taken");
            }
            let id = "00000000-0000-4000-8000-000000000001".to_owned();
            let password = value["password"].as_str().unwrap().to_owned();
            state.users.insert(email.clone(), (password, id.clone()));
            return ok(
                "201 Created",
                json!({"user": {"id": id, "email": email, "displayName": value["displayName"]}}),
            );
        }
        ("POST", ["auth", "login"]) => {
            let value = input();
            let email = value["email"].as_str().unwrap();
            if state.users.get(email).map(|user| user.0.as_str()) != value["password"].as_str() {
                return error("401 Unauthorized", "unauthorized");
            }
            let device = value["device"]["id"].as_str().unwrap().to_owned();
            if state.revoked.contains(&device) {
                return error("403 Forbidden", "device_revoked");
            }
            return ok("200 OK", new_session(state, email, &device));
        }
        ("POST", ["auth", "refresh"]) => {
            let token = input()["refreshToken"].as_str().unwrap().to_owned();
            if state.used_refresh.contains(&token) {
                // Reuse of a rotated token revokes the whole session.
                for session in state.sessions.values_mut() {
                    session.revoked = true;
                }
                return error("401 Unauthorized", "unauthorized");
            }
            let Some(access) = state.refresh.remove(&token) else {
                return error("401 Unauthorized", "unauthorized");
            };
            state.used_refresh.push(token);
            let old = state.sessions.remove(&access).unwrap();
            return ok("200 OK", new_session(state, &old.email, &old.device));
        }
        _ => {}
    }

    let token = headers
        .get("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default();
    let Some(session) = state.sessions.get(token).cloned() else {
        return error("401 Unauthorized", "unauthorized");
    };
    if session.revoked {
        return error("401 Unauthorized", "unauthorized");
    }
    if state.revoked.contains(&session.device) {
        return error("403 Forbidden", "device_revoked");
    }
    if session.expired {
        return error("401 Unauthorized", "token_expired");
    }
    match (method, segments.as_slice()) {
        ("POST", ["auth", "logout"]) => {
            state.sessions.remove(token);
            ("204 No Content", "text/plain", Vec::new())
        }
        ("GET", ["devices"]) => ok(
            "200 OK",
            json!({"devices": [{"id": session.device, "name": "fixture", "platform": "macos", "createdAt": 0, "lastSeenAt": 0, "revokedAt": null, "current": true}]}),
        ),
        ("DELETE", ["devices", device]) => {
            state.revoked.push((*device).to_owned());
            ("204 No Content", "text/plain", Vec::new())
        }
        ("PUT", ["libraries", library]) => match state.libraries.get(*library) {
            Some(owner) if *owner != session.email => error("403 Forbidden", "forbidden"),
            Some(_) => ok("200 OK", json!({})),
            None => {
                state
                    .libraries
                    .insert((*library).to_owned(), session.email.clone());
                ok("201 Created", json!({}))
            }
        },
        (_, ["libraries", library, rest @ ..]) => {
            if state.libraries.get(*library) != Some(&session.email) {
                return error("403 Forbidden", "forbidden");
            }
            library_route(state, method, library, rest, query, &session, headers, body)
        }
        _ => error("404 Not Found", "not_found"),
    }
}

#[allow(clippy::too_many_arguments)]
fn library_route(
    state: &mut State,
    method: &str,
    library: &str,
    rest: &[&str],
    query: &str,
    session: &Session,
    headers: &BTreeMap<String, String>,
    body: Vec<u8>,
) -> Reply {
    match (method, rest) {
        ("GET", ["objects"]) => {
            let params: BTreeMap<&str, &str> = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .collect();
            let after: usize = params["after"].parse().unwrap();
            let limit = params["limit"]
                .parse::<usize>()
                .unwrap()
                .min(state.page_size);
            let matches: Vec<(usize, &StoredObject)> = state
                .objects
                .iter()
                .enumerate()
                .map(|(index, object)| (index + 1, object))
                .filter(|(seq, (lib, key, _))| {
                    *seq > after && lib == library && key.starts_with(params["prefix"])
                })
                .collect();
            let page: Vec<Value> = matches
                .iter()
                .take(limit)
                .map(|(seq, (_, key, data))| json!({"key": key, "seq": seq, "size": data.len()}))
                .collect();
            let next = (matches.len() > limit).then(|| matches[limit - 1].0);
            ok("200 OK", json!({"objects": page, "next": next}))
        }
        ("GET", ["objects", key]) => state
            .objects
            .iter()
            .find(|(lib, name, _)| lib == library && name == key)
            .map_or_else(
                || error("404 Not Found", "not_found"),
                |(_, _, data)| ("200 OK", "application/json", data.clone()),
            ),
        ("PUT", ["objects", key]) => {
            assert_eq!(headers.get("if-none-match").map(String::as_str), Some("*"));
            let own = format!("metadata-{library}-{}-", session.device);
            if !key.starts_with(&own) {
                return error("403 Forbidden", "forbidden");
            }
            if state
                .objects
                .iter()
                .any(|(lib, name, _)| lib == library && name == key)
            {
                return error("412 Precondition Failed", "already_exists");
            }
            state
                .objects
                .push((library.to_owned(), (*key).to_owned(), body));
            ok("201 Created", json!({}))
        }
        ("PUT", ["blobs", sha]) => {
            let digest: String = Sha256::digest(&body)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            if digest != *sha {
                return error("422 Unprocessable Entity", "hash_mismatch");
            }
            let key = (library.to_owned(), (*sha).to_owned());
            if state.blobs.insert(key, body).is_some() {
                ok("200 OK", json!({}))
            } else {
                ok("201 Created", json!({}))
            }
        }
        ("GET", ["blobs", sha]) => state
            .blobs
            .get(&(library.to_owned(), (*sha).to_owned()))
            .map_or_else(
                || error("404 Not Found", "not_found"),
                |data| ("200 OK", "application/pdf", data.clone()),
            ),
        _ => error("404 Not Found", "not_found"),
    }
}

fn device(library: &Library) -> DeviceInfo {
    DeviceInfo {
        id: library.replica_id().to_owned(),
        name: "测试设备".into(),
        platform: "macos".into(),
        app_version: "0.1.0".into(),
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn two_devices_sync_metadata_and_a_pdf_through_the_account_server() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let mut a = Library::open(&root.join("a")).unwrap();
    let seed = a.create_backup(root).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    let mut b = Library::open(&restore_backup(&seed.path, &root.join("b")).unwrap().path).unwrap();
    fs::write(root.join("North Star.pdf"), PDF).unwrap();
    a.import_pdf(&root.join("North Star.pdf"), None).unwrap();
    let library_id = a.library_uuid().unwrap();
    assert_eq!(library_id, b.library_uuid().unwrap());
    assert_ne!(a.replica_id(), b.replica_id());

    let server = Server::start();
    let runtime = runtime();
    let client = AccountClient::new(&server.base).unwrap();
    let user = runtime
        .block_on(client.register("a@example.com", PASSWORD, "测试"))
        .unwrap();
    assert_eq!(user.email, "a@example.com");
    assert!(matches!(
        runtime.block_on(client.register("a@example.com", PASSWORD, "测试")),
        Err(AccountError::Server { status: 409, .. })
    ));
    assert_eq!(
        runtime.block_on(client.login("a@example.com", "wrong", &device(&a))),
        Err(AccountError::Unauthorized)
    );
    let session_a = runtime
        .block_on(client.login("a@example.com", PASSWORD, &device(&a)))
        .unwrap();
    assert_eq!(session_a.device.id, a.replica_id());
    let session_b = runtime
        .block_on(client.login("a@example.com", PASSWORD, &device(&b)))
        .unwrap();
    for _ in 0..2 {
        runtime
            .block_on(client.register_library(&session_a.access_token, &library_id, "我的文献库"))
            .unwrap();
    }
    let devices = runtime
        .block_on(client.devices(&session_b.access_token))
        .unwrap();
    assert!(devices[0].current);

    let _entered = runtime.enter();
    let mut transport_a =
        AccountTransport::new(client.clone(), &library_id, session_a.clone()).unwrap();
    let sent = exchange_metadata(&mut a, &mut transport_a).unwrap();
    assert_eq!((sent.published, sent.uploaded), (1, 1));
    let key = transport_a.list("metadata-").unwrap().remove(0);
    assert!(!transport_a.create(&key, b"must never overwrite").unwrap());

    let mut transport_b = AccountTransport::new(client.clone(), &library_id, session_b).unwrap();
    let received = exchange_metadata(&mut b, &mut transport_b).unwrap();
    assert_eq!((received.applied, received.downloaded), (2, 1));
    let item = b.snapshot("", scholarflow::Area::All).unwrap().items[0].id;
    let attachment = &b.detail(item).unwrap().attachments[0];
    assert_eq!(b.read_pdf(attachment.id).unwrap(), PDF);

    // B may not publish under A's device ID.
    let stolen = key.replace(".json", "9.json");
    assert_eq!(
        transport_b.create(&stolen, b"{}").unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
fn listing_pages_and_expired_tokens_refresh_once() {
    let temp = tempdir().unwrap();
    let a = Library::open(&temp.path().join("a")).unwrap();
    let library_id = a.library_uuid().unwrap();
    let server = Server::start();
    let runtime = runtime();
    let client = AccountClient::new(&server.base).unwrap();
    runtime
        .block_on(client.register("a@example.com", PASSWORD, ""))
        .unwrap();
    let session = runtime
        .block_on(client.login("a@example.com", PASSWORD, &device(&a)))
        .unwrap();
    runtime
        .block_on(client.register_library(&session.access_token, &library_id, ""))
        .unwrap();
    let _entered = runtime.enter();
    let mut transport =
        AccountTransport::new(client.clone(), &library_id, session.clone()).unwrap();
    let prefix = format!("metadata-{library_id}-{}-", a.replica_id());
    for index in 0..5 {
        let key = format!("{prefix}{index:020}-{:020}.json", index + 1);
        assert!(transport.create(&key, b"{}").unwrap());
    }
    // The mock pages two at a time; all five come back in order.
    let keys = transport.list("metadata-").unwrap();
    assert_eq!(keys.len(), 5);
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));

    server
        .state
        .lock()
        .unwrap()
        .sessions
        .get_mut(&session.access_token)
        .unwrap()
        .expired = true;
    assert_eq!(transport.list("metadata-").unwrap().len(), 5);
    let renewed = transport.session();
    assert_ne!(renewed.access_token, session.access_token);
    assert_ne!(renewed.refresh_token, session.refresh_token);

    // Replaying the rotated-out refresh token signs every session out.
    assert_eq!(
        runtime.block_on(client.refresh(&session.refresh_token)),
        Err(AccountError::Unauthorized)
    );
    assert_eq!(
        transport.list("metadata-").unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
fn a_revoked_device_can_no_longer_sync_or_sign_in() {
    let temp = tempdir().unwrap();
    let a = Library::open(&temp.path().join("a")).unwrap();
    let library_id = a.library_uuid().unwrap();
    let server = Server::start();
    let runtime = runtime();
    let client = AccountClient::new(&server.base).unwrap();
    runtime
        .block_on(client.register("a@example.com", PASSWORD, ""))
        .unwrap();
    let session = runtime
        .block_on(client.login("a@example.com", PASSWORD, &device(&a)))
        .unwrap();
    runtime
        .block_on(client.register_library(&session.access_token, &library_id, ""))
        .unwrap();
    runtime
        .block_on(client.revoke_device(&session.access_token, a.replica_id()))
        .unwrap();
    assert_eq!(
        runtime.block_on(client.devices(&session.access_token)),
        Err(AccountError::DeviceRevoked)
    );
    assert_eq!(
        runtime.block_on(client.login("a@example.com", PASSWORD, &device(&a))),
        Err(AccountError::DeviceRevoked)
    );
    let _entered = runtime.enter();
    let transport = AccountTransport::new(client, &library_id, session).unwrap();
    assert_eq!(
        transport.list("metadata-").unwrap_err().kind(),
        std::io::ErrorKind::PermissionDenied
    );
}

#[test]
fn the_client_refuses_insecure_or_credentialed_server_addresses() {
    for url in [
        "http://sync.example.com",
        "https://user:secret@sync.example.com",
        "https://sync.example.com/?token=secret",
        "ftp://sync.example.com",
    ] {
        assert!(matches!(
            AccountClient::new(url),
            Err(AccountError::Invalid(_))
        ));
    }
    assert!(AccountClient::new("https://sync.example.com/scholarflow").is_ok());
    assert!(AccountClient::new("http://localhost:8080").is_ok());
    let runtime = runtime();
    let _entered = runtime.enter();
    assert!(matches!(
        AccountTransport::new(
            AccountClient::new("https://sync.example.com").unwrap(),
            "not-a-library",
            serde_json::from_value(json!({
                "accessToken": "a", "accessExpiresAt": 0, "refreshToken": "r", "refreshExpiresAt": 0,
                "user": {"id": "u", "email": "e", "displayName": ""},
                "device": {"id": "d", "name": "", "platform": "macos", "createdAt": 0, "lastSeenAt": 0, "revokedAt": null}
            }))
            .unwrap()
        ),
        Err(AccountError::Invalid(_))
    ));
}
