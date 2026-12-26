use super::*;
use crate::local_packages::tests::bundle;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Reply {
    status: &'static str,
    headers: String,
    body: Vec<u8>,
    delay: Duration,
    length: Option<usize>,
}
impl Reply {
    fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            headers: String::new(),
            body: body.into(),
            delay: Duration::ZERO,
            length: None,
        }
    }
    fn status(status: &'static str) -> Self {
        Self {
            status,
            ..Self::ok(Vec::new())
        }
    }
}
fn serve(replies: Vec<Reply>) -> (String, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut requests = Vec::new();
        for reply in replies {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("mock accept: {e}"),
                }
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.set_nonblocking(false).unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
                assert!(request.len() <= 16384);
            }
            requests.push(String::from_utf8_lossy(&request).into_owned());
            thread::sleep(reply.delay);
            let length = reply.length.unwrap_or(reply.body.len());
            let head = format!(
                "HTTP/1.1 {}\r\nContent-Length: {length}\r\nConnection: close\r\n{}\r\n",
                reply.status, reply.headers
            );
            let _ = stream
                .write_all(head.as_bytes())
                .and_then(|_| stream.write_all(&reply.body));
        }
        requests
    });
    (base, handle)
}
fn http(timeout: Duration) -> Client {
    Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .unwrap()
}
fn release(tag: &str, draft: bool, compatible: bool) -> serde_json::Value {
    let v = Version::parse(tag.trim_start_matches('v')).unwrap();
    let name = archive::package_name(&v);
    let assets = if compatible {
        vec![
            json!({"name": name}),
            json!({"name": format!("{name}.sha256")}),
        ]
    } else {
        vec![json!({"name":"wrong.tar.gz"})]
    };
    json!({"tag_name":tag,"draft":draft,"assets":assets})
}
fn pkg(version: &str) -> Package {
    Package {
        id: version.into(),
        version: version.into(),
        origin: Origin::Release,
    }
}
static SERIAL: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "retrotree-m2-http-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let p = self.0.canonicalize().unwrap();
        assert_eq!(
            p.parent(),
            Some(std::env::temp_dir().canonicalize().unwrap().as_path())
        );
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("retrotree-m2-http-")
        );
        std::fs::remove_dir_all(p).unwrap();
    }
}
#[test]
fn paginates_without_following_untrusted_links_and_filters_channels() {
    let first = Reply {
        headers: "Link: <https://evil.invalid/page>; rel=\"next\"\r\n".into(),
        ..Reply::ok(
            serde_json::to_vec(&vec![
                release("v1.9.0", false, true),
                release("v9.0.0", true, true),
            ])
            .unwrap(),
        )
    };
    let second = Reply::ok(
        serde_json::to_vec(&vec![
            release("v1.10.0-alpha.11", false, true),
            release("v1.10.0-beta.2", false, true),
            release("v2.0.0", false, false),
            release("v1.9.0", false, true),
        ])
        .unwrap(),
    );
    let (base, server) = serve(vec![first, second]);
    let found = list_from(
        &http(Duration::from_secs(2)),
        &base,
        &Channel::Alpha,
        &Cancellation::default(),
    )
    .unwrap();
    assert_eq!(found.len(), 3);
    assert_eq!(
        crate::validation::newest(&found, &Channel::Alpha)
            .unwrap()
            .version,
        "1.10.0-beta.2"
    );
    assert_eq!(
        crate::validation::newest(&found, &Channel::Stable)
            .unwrap()
            .version,
        "1.9.0"
    );
    let requests = server.join().unwrap();
    assert!(requests[0].starts_with("GET /?per_page=100&page=1 "));
    assert!(requests[1].starts_with("GET /?per_page=100&page=2 "));
}
#[test]
fn http_errors_rate_limit_invalid_json_and_connection_failures() {
    for reply in [
        Reply {
            headers: "X-RateLimit-Remaining: 0\r\nRetry-After: 60\r\n".into(),
            ..Reply::status("403 Forbidden")
        },
        Reply::status("429 Too Many Requests"),
        Reply::status("500 Internal Server Error"),
        Reply::ok(b"{bad".to_vec()),
    ] {
        let (base, server) = serve(vec![reply]);
        assert!(
            list_from(
                &http(Duration::from_secs(2)),
                &base,
                &Channel::Alpha,
                &Cancellation::default()
            )
            .is_err()
        );
        server.join().unwrap();
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    assert!(
        list_from(
            &http(Duration::from_millis(200)),
            &base,
            &Channel::Alpha,
            &Cancellation::default()
        )
        .is_err()
    );
}
#[test]
fn timeout_and_cancel_are_errors() {
    let (base, server) = serve(vec![Reply {
        delay: Duration::from_millis(150),
        ..Reply::ok(b"[]".to_vec())
    }]);
    let err = list_from(
        &http(Duration::from_millis(40)),
        &base,
        &Channel::Alpha,
        &Cancellation::default(),
    )
    .unwrap_err();
    assert!(err.contains("espera"), "{err}");
    server.join().unwrap();
    let cancel = Cancellation::default();
    cancel.cancel();
    assert!(
        list_from(
            &http(Duration::from_secs(1)),
            "http://127.0.0.1:1",
            &Channel::Alpha,
            &cancel
        )
        .unwrap_err()
        .contains("cancelada")
    );
}
#[test]
fn download_verifies_and_reuses_local_package_without_network() {
    let (_, data, checksum) = bundle("1.2.3-alpha.1");
    let (base, server) = serve(vec![Reply::ok(checksum), Reply::ok(data)]);
    let tmp = Temp::new();
    let cancel = Cancellation::default();
    let p = pkg("1.2.3-alpha.1");
    let local = download_from(
        &http(Duration::from_secs(2)),
        &base,
        &tmp.0,
        &p,
        &cancel,
        &|_| {},
    )
    .unwrap();
    assert_eq!(local.origin, Origin::Local);
    let reused = download_from(
        &http(Duration::from_secs(1)),
        "http://127.0.0.1:1",
        &tmp.0,
        &p,
        &cancel,
        &|_| {},
    )
    .unwrap();
    assert_eq!(local, reused);
    assert!(Store::new(&tmp.0).verify(&local, &cancel, &|_| {}).is_ok());
    let requests = server.join().unwrap();
    assert!(requests[0].contains(".tar.gz.sha256"));
    assert!(requests[1].contains(".tar.gz "));
}
#[test]
fn corrupt_checksum_and_interrupted_download_never_publish() {
    let (_, data, checksum) = bundle("1.2.3");
    let bad = format!(
        "{}  {}\n",
        "0".repeat(64),
        archive::package_name(&Version::parse("1.2.3").unwrap())
    )
    .into_bytes();
    for (sum, body) in [
        (bad, Reply::ok(data.clone())),
        (
            checksum,
            Reply {
                length: Some(data.len() + 10),
                ..Reply::ok(data.clone())
            },
        ),
    ] {
        let tmp = Temp::new();
        let (base, server) = serve(vec![Reply::ok(sum), body]);
        assert!(
            download_from(
                &http(Duration::from_secs(2)),
                &base,
                &tmp.0,
                &pkg("1.2.3"),
                &Cancellation::default(),
                &|_| {}
            )
            .is_err()
        );
        server.join().unwrap();
        let names: Vec<_> = std::fs::read_dir(tmp.0.join("packages"))
            .unwrap()
            .map(|x| x.unwrap().file_name())
            .collect();
        assert!(
            names.iter().all(|n| n == ".retrotree-packages.lock"),
            "{names:?}"
        );
    }
}
#[test]
fn redirect_allowlist_rejects_downgrade_and_host_spoofing() {
    for url in [
        "http://github.com/a",
        "https://github.com.evil.invalid/a",
        "https://user@github.com/a",
        "https://github.com:8443/a",
    ] {
        assert!(
            !trusted_redirect(&reqwest::Url::parse(url).unwrap()),
            "{url}"
        );
    }
    assert!(trusted_redirect(
        &reqwest::Url::parse("https://release-assets.githubusercontent.com/a").unwrap()
    ));
}

#[test]
fn online_install_then_update_uses_verified_packages_and_transaction_preview() {
    use crate::providers::Demo;
    let (_, old, old_sum) = bundle("1.0.0-alpha.1");
    let (_, new, new_sum) = bundle("1.0.0-alpha.2");
    let (base, server) = serve(vec![
        Reply::ok(old_sum),
        Reply::ok(old),
        Reply::ok(new_sum),
        Reply::ok(new),
    ]);
    let tmp = Temp::new();
    let client = http(Duration::from_secs(2));
    let cancel = Cancellation::default();
    let installer = Demo::default();
    let store = Store::new(&tmp.0);
    assert!(!installer.inspect().unwrap().present);
    for (version, op) in [
        ("1.0.0-alpha.1", Operation::Install),
        ("1.0.0-alpha.2", Operation::Update),
    ] {
        let local = download_from(&client, &base, &tmp.0, &pkg(version), &cancel, &|_| {}).unwrap();
        let verified = store.verify(&local, &cancel, &|_| {}).unwrap();
        let preview = installer.preview(op, Some(&verified)).unwrap();
        installer
            .execute(&preview, Some(&verified), &|_| {})
            .unwrap();
        assert!(installer.inspect().unwrap().present);
    }
    assert_eq!(server.join().unwrap().len(), 4);
}
#[test]
fn cancellation_during_stream_removes_owned_temporaries() {
    let (v, bytes, checksum) = bundle("1.0.0");
    let tmp = Temp::new();
    let cancel = Cancellation::default();
    let signal = cancel.clone();
    let result = Store::new(&tmp.0).fetch(
        &v,
        &cancel,
        &move |p| {
            if p.stage == Stage::Downloading && p.bytes > 0 {
                signal.cancel();
            }
        },
        || {
            Ok(Download {
                checksum,
                total: Some(bytes.len() as u64),
                input: Box::new(std::io::Cursor::new(bytes)),
            })
        },
    );
    assert!(result.unwrap_err().contains("cancelada"));
    let names: Vec<_> = std::fs::read_dir(tmp.0.join("packages"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(names.iter().all(|n| n == ".retrotree-packages.lock"));
}

#[test]
fn cancellation_interrupts_waiting_for_http_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let cancel = Cancellation::default();
    let signal = cancel.clone();
    let (release, wait) = std::sync::mpsc::channel();
    let server = thread::spawn(move || {
        let (_stream, _) = listener.accept().unwrap();
        signal.cancel();
        let _ = wait.recv_timeout(Duration::from_secs(5));
    });
    let error = list_from(
        &http(Duration::from_secs(3)),
        &base,
        &Channel::Alpha,
        &cancel,
    )
    .unwrap_err();
    let _ = release.send(());
    server.join().unwrap();
    assert!(error.contains("cancelada"), "{error}");
}
