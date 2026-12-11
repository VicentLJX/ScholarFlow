#![cfg(feature = "remote-sync")]

use scholarflow::{
    backup::restore_backup,
    metadata_transport::{exchange_metadata, MetadataTransport, RemoteMetadataTransport},
    Library,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::Duration,
};
use tempfile::tempdir;

const ROOT: &str = "scholarflow-metadata/v1/";

#[test]
fn s3_exchange_publishes_with_a_condition_and_replays_between_replicas() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let mut a = Library::open(&root.join("a")).unwrap();
    let sample = root.join("sample.pdf");
    fs::write(
        &sample,
        include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf"),
    )
    .unwrap();
    let id = a.import_pdf(&sample, None).unwrap().item_id;
    let seed = a.create_backup(root).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    let mut b = Library::open(&restore_backup(&seed.path, &root.join("b")).unwrap().path).unwrap();
    let mut value = a.detail(id).unwrap().metadata;
    value.title = "Changed via synthetic S3".into();
    a.update_metadata(id, value.clone()).unwrap();

    let server = MockServer::start(MockService::S3);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let mut transport = RemoteMetadataTransport::s3(
        &server.endpoint,
        "fixture",
        "us-east-1",
        "sample-access",
        "sample-secret",
    )
    .unwrap();
    assert_eq!(
        exchange_metadata(&mut a, &mut transport).unwrap().published,
        1
    );
    let keys = transport.list("metadata-").unwrap();
    assert_eq!(keys.len(), 1);
    let data = transport.read(&keys[0]).unwrap();
    assert!(!transport.create(&keys[0], b"must never overwrite").unwrap());
    assert_eq!(transport.read(&keys[0]).unwrap(), data);
    assert_eq!(
        exchange_metadata(&mut b, &mut transport).unwrap().applied,
        1
    );
    assert_eq!(b.detail(id).unwrap().metadata, value);
    assert_eq!(
        exchange_metadata(&mut b, &mut transport).unwrap().applied,
        0
    );
}

#[test]
fn s3_transport_rejects_insecure_endpoints_or_embedded_credentials() {
    for url in [
        "http://example.invalid",
        "https://secret@example.invalid",
        "https://example.invalid/?token=secret",
    ] {
        let error = RemoteMetadataTransport::s3(
            url,
            "fixture",
            "us-east-1",
            "sample-access",
            "sample-secret",
        )
        .err()
        .unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!error.to_string().contains("secret"));
    }
}

#[test]
fn webdav_stages_objects_and_rejects_an_endpoint_that_overwrites() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let compliant = MockServer::start(MockService::WebDav { overwrite: false });
    let mut transport = RemoteMetadataTransport::webdav(
        &format!("{}/dav/", compliant.endpoint),
        "sample",
        "fixture",
    )
    .unwrap();
    let key = "metadata-fixture.json";
    assert!(transport.create(key, b"original").unwrap());
    assert!(!transport.create(key, b"must never overwrite").unwrap());
    assert_eq!(transport.read(key).unwrap(), b"original");
    assert_eq!(transport.list("metadata-").unwrap(), [key]);

    let unsafe_endpoint = MockServer::start(MockService::WebDav { overwrite: true });
    let error = RemoteMetadataTransport::webdav(
        &format!("{}/dav/", unsafe_endpoint.endpoint),
        "sample",
        "fixture",
    )
    .err()
    .unwrap();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
}

const PDF: &[u8] = include_bytes!("../../fixtures/ScholarFlow Sample - North Star.pdf");

/// A imports a PDF after both replicas were seeded; B receives the item and its bytes.
fn new_pdf_round_trip(transport: &mut RemoteMetadataTransport) {
    let temp = tempdir().unwrap();
    let root = temp.path();
    let mut a = Library::open(&root.join("a")).unwrap();
    let seed = a.create_backup(root).unwrap();
    fs::create_dir(root.join("b")).unwrap();
    let mut b = Library::open(&restore_backup(&seed.path, &root.join("b")).unwrap().path).unwrap();
    fs::write(root.join("North Star.pdf"), PDF).unwrap();
    a.import_pdf(&root.join("North Star.pdf"), None).unwrap();

    let sent = exchange_metadata(&mut a, transport).unwrap();
    assert_eq!((sent.published, sent.uploaded), (1, 1));
    let received = exchange_metadata(&mut b, transport).unwrap();
    assert_eq!((received.applied, received.downloaded), (2, 1));
    assert_eq!(received.pending_attachments, 0);
    let item = b.snapshot("", scholarflow::Area::All).unwrap().items[0].id;
    let attachment = &b.detail(item).unwrap().attachments[0];
    assert_eq!(b.read_pdf(attachment.id).unwrap(), PDF);

    // A second identical import on B reuses and verifies the remote object.
    fs::create_dir(root.join("c")).unwrap();
    let mut c = Library::open(&restore_backup(&seed.path, &root.join("c")).unwrap().path).unwrap();
    c.import_pdf(&root.join("North Star.pdf"), None).unwrap();
    assert_eq!(exchange_metadata(&mut c, transport).unwrap().uploaded, 0);
}

#[test]
fn s3_carries_a_new_pdf_by_hash_between_replicas() {
    let server = MockServer::start(MockService::S3);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let mut transport = RemoteMetadataTransport::s3(
        &server.endpoint,
        "fixture",
        "us-east-1",
        "sample-access",
        "sample-secret",
    )
    .unwrap();
    new_pdf_round_trip(&mut transport);
}

#[test]
fn streamed_downloads_stop_at_the_recorded_size() {
    let server = MockServer::start(MockService::S3);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let mut transport = RemoteMetadataTransport::s3(
        &server.endpoint,
        "fixture",
        "us-east-1",
        "sample-access",
        "sample-secret",
    )
    .unwrap();
    let key = format!("attachment-{}-{}.pdf", "0".repeat(8), "a".repeat(64));
    let body = vec![7u8; 300 * 1024];
    assert!(transport
        .create_blob(&key, &mut body.as_slice(), body.len() as u64)
        .unwrap());
    let mut sink = Vec::new();
    assert_eq!(
        transport
            .read_blob(&key, &mut sink, body.len() as u64)
            .unwrap(),
        body.len() as u64
    );
    assert_eq!(sink, body);
    let mut short = Vec::new();
    assert!(transport
        .read_blob(&key, &mut short, body.len() as u64 - 1)
        .is_err());
}

#[test]
fn webdav_carries_a_new_pdf_by_hash_between_replicas() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    let server = MockServer::start(MockService::WebDav { overwrite: false });
    let mut transport =
        RemoteMetadataTransport::webdav(&format!("{}/dav/", server.endpoint), "sample", "fixture")
            .unwrap();
    new_pdf_round_trip(&mut transport);
}

#[derive(Clone, Copy)]
enum MockService {
    S3,
    WebDav { overwrite: bool },
}

struct MockServer {
    endpoint: String,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(service: MockService) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let (stop, signal) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut objects = BTreeMap::new();
            while signal.try_recv().is_err() {
                match listener.accept() {
                    Ok((stream, _)) => respond(stream, &mut objects, service),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("mock listener: {error}"),
                }
            }
        });
        Self {
            endpoint,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        let _ = self.worker.take().unwrap().join();
    }
}

fn respond(mut stream: TcpStream, objects: &mut BTreeMap<String, Vec<u8>>, service: MockService) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut input = BufReader::new(&stream);
    let mut head = String::new();
    if input.read_line(&mut head).unwrap() == 0 {
        return;
    }
    let mut request = head.split_ascii_whitespace();
    let method = request.next().unwrap();
    let path = request.next().unwrap();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        assert_ne!(input.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let mut body = vec![
        0;
        headers
            .get("content-length")
            .map_or(0, |size| size.parse().unwrap())
    ];
    input.read_exact(&mut body).unwrap();
    let (status, response, range) = match service {
        MockService::S3 => respond_s3(method, path, &headers, body, objects),
        MockService::WebDav { overwrite } => {
            respond_webdav(method, path, &headers, body, objects, overwrite)
        }
    };
    write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/xml\r\nETag: \"fixture\"\r\n{range}Content-Length: {}\r\n\r\n", response.len()).unwrap();
    stream.write_all(&response).unwrap();
}

type Reply = (&'static str, Vec<u8>, String);

fn respond_s3(
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
    body: Vec<u8>,
    objects: &mut BTreeMap<String, Vec<u8>>,
) -> Reply {
    let signed = headers
        .get("authorization")
        .is_some_and(|value| value.contains("Credential=sample-access/"));
    if !signed {
        (
            "403 Forbidden",
            b"<Error><Code>AccessDenied</Code></Error>".to_vec(),
            String::new(),
        )
    } else if method == "GET" && path.starts_with("/fixture?") {
        let mut list = String::from("<ListBucketResult><IsTruncated>false</IsTruncated>");
        for (name, body) in objects.iter() {
            list.push_str(&format!("<Contents><Key>{ROOT}{name}</Key><Size>{}</Size><LastModified>2026-12-10T00:00:00Z</LastModified><ETag>\"fixture\"</ETag></Contents>", body.len()));
        }
        list.push_str("</ListBucketResult>");
        ("200 OK", list.into_bytes(), String::new())
    } else if let Some(key) = path.strip_prefix(&format!("/fixture/{ROOT}")) {
        match method {
            "PUT" if headers.get("if-none-match").map(String::as_str) != Some("*") => (
                "400 Bad Request",
                b"missing conditional write".to_vec(),
                String::new(),
            ),
            "PUT" => match objects.entry(key.into()) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(body);
                    ("200 OK", Vec::new(), String::new())
                }
                std::collections::btree_map::Entry::Occupied(_) => (
                    "412 Precondition Failed",
                    b"<Error><Code>PreconditionFailed</Code></Error>".to_vec(),
                    String::new(),
                ),
            },
            "GET" => get_object(objects.get(key), headers),
            other => panic!("unexpected method: {other}"),
        }
    } else {
        (
            "404 Not Found",
            format!("unexpected path: {path}").into_bytes(),
            String::new(),
        )
    }
}

fn respond_webdav(
    method: &str,
    path: &str,
    headers: &BTreeMap<String, String>,
    body: Vec<u8>,
    objects: &mut BTreeMap<String, Vec<u8>>,
    overwrite: bool,
) -> Reply {
    let Some(key) = path.strip_prefix("/dav/") else {
        return ("404 Not Found", Vec::new(), String::new());
    };
    assert!(headers
        .get("authorization")
        .is_some_and(|value| value.starts_with("Basic ")));
    let status = match method {
        "PUT" => {
            assert!(key.starts_with(".scholarflow-draft-"));
            objects.insert(key.to_owned(), body);
            "201 Created"
        }
        "MOVE" => {
            assert_eq!(headers.get("overwrite").map(String::as_str), Some("F"));
            let destination = headers["destination"].split_once("/dav/").unwrap().1;
            if !overwrite && objects.contains_key(destination) {
                "412 Precondition Failed"
            } else {
                let value = objects.remove(key).unwrap();
                objects.insert(destination.to_owned(), value);
                "201 Created"
            }
        }
        "GET" => return get_object(objects.get(key), headers),
        "DELETE" => {
            objects.remove(key);
            "204 No Content"
        }
        "MKCOL" if key.is_empty() => "405 Method Not Allowed",
        "PROPFIND" => {
            let mut xml = String::from("<D:multistatus xmlns:D=\"DAV:\">");
            if key.is_empty() {
                xml.push_str(&dav_property("", None));
                for (name, value) in objects.iter() {
                    xml.push_str(&dav_property(name, Some(value.len())));
                }
            } else if let Some(value) = objects.get(key) {
                xml.push_str(&dav_property(key, Some(value.len())));
            } else {
                return ("404 Not Found", Vec::new(), String::new());
            }
            xml.push_str("</D:multistatus>");
            return ("207 Multi-Status", xml.into_bytes(), String::new());
        }
        other => panic!("unexpected DAV method: {other}"),
    };
    (status, Vec::new(), String::new())
}

fn dav_property(key: &str, length: Option<usize>) -> String {
    let property = length.map_or_else(
        || "<D:resourcetype><D:collection/></D:resourcetype>".to_owned(),
        |length| format!("<D:resourcetype/><D:getcontentlength>{length}</D:getcontentlength>"),
    );
    format!("<D:response><D:href>/dav/{key}</D:href><D:propstat><D:prop>{property}</D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>")
}

fn get_object(value: Option<&Vec<u8>>, headers: &BTreeMap<String, String>) -> Reply {
    match value {
        Some(body) if headers.contains_key("range") => (
            "206 Partial Content",
            body.clone(),
            format!(
                "Content-Range: bytes 0-{}/{}\r\n",
                body.len() - 1,
                body.len()
            ),
        ),
        Some(body) => ("200 OK", body.clone(), String::new()),
        None => ("404 Not Found", Vec::new(), String::new()),
    }
}
