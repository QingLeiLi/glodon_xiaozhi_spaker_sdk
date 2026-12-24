use crate::{
    engine::Engine,
    protocol::{ApiError, ControlRequest, Reply},
};
use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::{
    body::{Frame, Incoming},
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Value};
use std::{
    convert::Infallible,
    fs::{File, OpenOptions},
    net::SocketAddr,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    net::{TcpListener, UnixListener, UnixStream},
    sync::Semaphore,
    task::JoinSet,
};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Body = UnsyncBoxBody<Bytes, Error>;
pub const MAX_BODY: usize = 262144;
fn http_builder(keep_alive: bool) -> hyper::server::conn::http1::Builder {
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(10))
        .max_buf_size(16384)
        .keep_alive(keep_alive);
    builder
}
fn body(bytes: impl Into<Bytes>) -> Body {
    Full::new(bytes.into())
        .map_err(|never: Infallible| match never {})
        .boxed_unsync()
}
fn response(status: u16, value: &impl serde::Serialize) -> Response<Body> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(body(serde_json::to_vec(value).unwrap()))
        .unwrap()
}
fn error(id: String, e: ApiError) -> Response<Body> {
    response(e.http_status(), &Reply::failed(id, e))
}
fn token_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}
fn web_asset(path: &str) -> Option<(&'static str, &'static str)> {
    Some(match path {
        "/" | "/test" | "/device.html" => (
            "text/html; charset=utf-8",
            include_str!("../web/device.html"),
        ),
        "/bluetooth" | "/bluetooth/" => (
            "text/html; charset=utf-8",
            include_str!("../web/bluetooth/index.html"),
        ),
        "/bluetooth/panel.css" => (
            "text/css; charset=utf-8",
            include_str!("../web/bluetooth/panel.css"),
        ),
        "/bluetooth/panel.mjs" => (
            "text/javascript; charset=utf-8",
            include_str!("../web/bluetooth/panel.mjs"),
        ),
        _ => return None,
    })
}
async fn route(
    mut request: Request<Incoming>,
    engine: Arc<Engine>,
    token: Option<Arc<String>>,
) -> Result<Response<Body>, Infallible> {
    // Static assets contain no credentials.
    if let Some((mime, content)) = (request.method() == Method::GET)
        .then(|| web_asset(request.uri().path()))
        .flatten()
    {
        return Ok(Response::builder()
            .status(200)
            .header("content-type", mime)
            .header("cache-control", "no-store")
            .header("x-content-type-options", "nosniff")
            .header("referrer-policy", if request.uri().path().starts_with("/bluetooth") { "same-origin" } else { "no-referrer" })
            .header("content-security-policy", "default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
            .body(body(content))
            .unwrap());
    }
    if request.method() == Method::GET && request.uri().path() == "/health" {
        return Ok(response(
            200,
            &json!({"status":"ok","backend":engine.backend_name(),"version":env!("CARGO_PKG_VERSION")}),
        ));
    }
    let bluetooth_panel = request.uri().path() == "/bluetooth/control";
    if bluetooth_panel {
        let host = request.headers().get("host").and_then(|v| v.to_str().ok());
        let origin = request
            .headers()
            .get("origin")
            .and_then(|v| v.to_str().ok());
        let same_origin = host.zip(origin).is_some_and(|(host, origin)| {
            origin == format!("http://{host}") || origin == format!("https://{host}")
        });
        if !same_origin {
            return Ok(error(
                String::new(),
                ApiError::new("UNAUTHORIZED", "use the same-origin Bluetooth panel"),
            ));
        }
    }
    if let Some(token) = token.filter(|_| !bluetooth_panel) {
        let supplied = request
            .headers()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .unwrap_or("");
        if !token_equal(supplied.as_bytes(), token.as_bytes()) {
            return Ok(error(
                String::new(),
                ApiError::new("UNAUTHORIZED", "missing or invalid bearer token"),
            ));
        }
    }
    if request.method() == Method::GET && request.uri().path() == "/v1/events" {
        let mut events = engine.subscribe();
        let stream = async_stream::stream! {
            yield Ok::<_,Error>(Frame::data(Bytes::from_static(b": connected; live events only\n\n")));
            let mut heartbeat=tokio::time::interval(Duration::from_secs(15));
            loop {
                let message=tokio::select! {
                    _=heartbeat.tick()=>": keepalive\n\n".to_owned(),
                    event=events.recv()=>match event {
                        Ok(value)=>format!("event: device\ndata: {}\n\n",value),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(n))=>format!("event: gap\ndata: {{\"dropped\":{n}}}\n\n"),
                        Err(_)=>break,
                    }
                };
                yield Ok(Frame::data(Bytes::from(message)));
            }
        };
        return Ok(Response::builder()
            .status(200)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-cache")
            .body(StreamBody::new(stream).boxed_unsync())
            .unwrap());
    }
    if request.uri().path() != "/v1/control" && !bluetooth_panel {
        return Ok(error(
            String::new(),
            ApiError::new("NOT_FOUND", "unknown route"),
        ));
    }
    if request.method() != Method::POST {
        return Ok(response(
            405,
            &json!({"error":{"code":"METHOD_NOT_ALLOWED","message":"use POST"}}),
        ));
    }
    if !request
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .next()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        })
    {
        return Ok(response(
            415,
            &json!({"error":{"code":"UNSUPPORTED_MEDIA_TYPE","message":"use application/json"}}),
        ));
    }
    let collected = match tokio::time::timeout(
        Duration::from_secs(10),
        Limited::new(request.body_mut(), MAX_BODY).collect(),
    )
    .await
    {
        Ok(Ok(b)) => b.to_bytes(),
        Ok(Err(_)) => {
            return Ok(response(
                413,
                &json!({"error":{"code":"BODY_TOO_LARGE","message":"body limit is 256 KiB"}}),
            ))
        }
        Err(_) => {
            return Ok(response(
                408,
                &json!({"error":{"code":"REQUEST_TIMEOUT","message":"body read timed out"}}),
            ))
        }
    };
    let value: Value = match serde_json::from_slice(&collected) {
        Ok(v) => v,
        Err(e) => return Ok(error(String::new(), ApiError::invalid(e.to_string()))),
    };
    let request = match ControlRequest::parse(value) {
        Ok(r) => r,
        Err(e) => return Ok(error(String::new(), e)),
    };
    if bluetooth_panel
        && !matches!(
            &request, ControlRequest::Single(command) if command.capability == "bluetooth"
                && command.wait == crate::protocol::Wait::Completed && command.timeout_ms <= 55_000
        )
    {
        return Ok(error(
            request.id().to_owned(),
            ApiError::invalid("only completed Bluetooth commands are available here"),
        ));
    }
    let reply = engine.submit(request).await;
    let status = reply.error.as_ref().map_or(200, ApiError::http_status);
    Ok(response(status, &reply))
}

struct SocketGuard {
    path: PathBuf,
    inode: u64,
    _lock: File,
}
impl Drop for SocketGuard {
    fn drop(&mut self) {
        if std::fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.file_type().is_socket() && m.ino() == self.inode)
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
async fn bind_local(path: &Path) -> anyhow::Result<(UnixListener, SocketGuard)> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("socket requires parent directory"))?;
    if !parent.exists() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let meta = std::fs::symlink_metadata(parent)?;
    anyhow::ensure!(
        meta.is_dir()
            && !meta.file_type().is_symlink()
            && meta.uid() == unsafe { libc::geteuid() }
            && meta.mode() & 0o077 == 0,
        "socket parent must be an owned directory with mode 0700"
    );
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(parent.join("service.lock"))?;
    anyhow::ensure!(
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
        "another device service holds this runtime directory"
    );
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        anyhow::ensure!(
            meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() },
            "refusing to replace non-owned socket/file"
        );
        anyhow::ensure!(
            UnixStream::connect(path).await.is_err(),
            "local socket is already serving"
        );
        std::fs::remove_file(path)?;
    }
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    let guard = SocketGuard {
        path: path.to_owned(),
        inode: std::fs::symlink_metadata(path)?.ino(),
        _lock: lock,
    };
    Ok((listener, guard))
}

pub async fn serve(
    engine: Arc<Engine>,
    listen: SocketAddr,
    socket: PathBuf,
    token: Option<String>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        listen.ip().is_loopback() || token.as_ref().is_some_and(|s| s.len() >= 16),
        "non-loopback HTTP listener requires a token of at least 16 bytes"
    );
    if let Some(t) = &token {
        anyhow::ensure!(t.len() >= 16, "token must contain at least 16 bytes");
    }
    let (local, _socket_guard) = bind_local(&socket).await?;
    let tcp = TcpListener::bind(listen).await?;
    let token = token.map(Arc::new);
    tracing::info!(http=%tcp.local_addr()?,socket=%socket.display(),backend=engine.backend_name(),"device service listening");
    let slots = Arc::new(Semaphore::new(64));
    let mut connections = JoinSet::new();
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut playing_monitor = crate::monitor::PlayingMonitor::new();
    if engine.backend_name() == "native" && crate::backend::executable("mphelper") {
        let observed_engine = engine.clone();
        playing_monitor.start(move |event| {
            let engine=observed_engine.clone();
            async move {
                engine.publish_event(json!({"type":"playback.changed","source":"mphelper mute_stat","covers_all_outputs":false,"state":event}));
                Ok(())
            }
        }).await;
    }
    loop {
        tokio::select! {
            result=tcp.accept()=>{
                let (stream,_)=result?;
                stream.set_nodelay(true)?;
                let Ok(permit)=slots.clone().try_acquire_owned() else {continue;};
                let engine=engine.clone();let token=token.clone();
                connections.spawn(async move {
                    let _permit=permit;
                    let _=http_builder(true)
                        .serve_connection(TokioIo::new(stream),service_fn(move |r|route(r,engine.clone(),token.clone()))).await;
                });
            },
            result=local.accept()=>{
                let (stream,_)=result?;
                let Ok(permit)=slots.clone().try_acquire_owned() else {continue;};
                let engine=engine.clone();
                connections.spawn(async move {
                    let _permit=permit;
                    let _=http_builder(false)
                        .serve_connection(TokioIo::new(stream),service_fn(move |r|route(r,engine.clone(),None))).await;
                });
            },
            _=connections.join_next(),if !connections.is_empty()=>{},
            _=tokio::signal::ctrl_c()=>break,
            _=terminate.recv()=>break,
        }
    }
    engine.shutdown();
    playing_monitor.stop().await;
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    // 给已接受的后台任务机会清理进程组，再关闭 PCM 子进程。
    tokio::time::sleep(Duration::from_millis(50)).await;
    crate::audio::play::AudioPlayer::instance()
        .stop()
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    Ok(())
}

pub async fn local_call(socket: &Path, value: Value) -> anyhow::Result<Reply> {
    let stream = UnixStream::connect(socket).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/control")
        .header("host", "localhost")
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(serde_json::to_vec(&value)?)))?;
    let response = sender.send_request(request).await?;
    let bytes = Limited::new(response.into_body(), 4 * 1024 * 1024)
        .collect()
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?
        .to_bytes();
    Ok(serde_json::from_slice(&bytes)?)
}

pub async fn local_events(socket: &Path) -> anyhow::Result<()> {
    let stream = UnixStream::connect(socket).await?;
    let (mut sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let request = Request::builder()
        .uri("/v1/events")
        .header("host", "localhost")
        .body(Full::new(Bytes::new()))?;
    let response = sender.send_request(request).await?;
    anyhow::ensure!(
        response.status() == StatusCode::OK,
        "event subscription failed"
    );
    let mut stream = response.into_body().into_data_stream();
    use tokio::io::AsyncWriteExt;
    let mut stdout = tokio::io::stdout();
    while let Some(chunk) = stream.next().await {
        stdout.write_all(&chunk?).await?;
        stdout.flush().await?;
    }
    Ok(())
}

use std::os::unix::fs::DirBuilderExt;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockBackend;

    async fn memory_http(
        engine: Arc<Engine>,
        request: Request<Full<Bytes>>,
        token: Option<&str>,
    ) -> Response<Incoming> {
        let (client, server) = tokio::io::duplex(1024 * 1024);
        let token = token.map(|t| Arc::new(t.to_owned()));
        tokio::spawn(async move {
            let _ = hyper::server::conn::http1::Builder::new()
                .serve_connection(
                    TokioIo::new(server),
                    service_fn(move |r| route(r, engine.clone(), token.clone())),
                )
                .await;
        });
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(client))
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        sender.send_request(request).await.unwrap()
    }
    fn request(
        path: &str,
        auth: Option<&str>,
        data: &[u8],
        content_type: &str,
    ) -> Request<Full<Bytes>> {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri(path)
            .header("host", "localhost")
            .header("content-type", content_type);
        if let Some(token) = auth {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        builder
            .body(Full::new(Bytes::copy_from_slice(data)))
            .unwrap()
    }
    async fn json_body(response: Response<Incoming>) -> Value {
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
    }

    #[tokio::test]
    async fn persistent_http_reuses_one_connection_and_authenticates_each_request() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        let (client, server) = tokio::io::duplex(1024 * 1024);
        let server = tokio::spawn(async move {
            http_builder(true)
                .serve_connection(
                    TokioIo::new(server),
                    service_fn(move |r| {
                        route(
                            r,
                            engine.clone(),
                            Some(Arc::new("persistent-test-token".into())),
                        )
                    }),
                )
                .await
        });
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(client))
            .await
            .unwrap();
        let driver = tokio::spawn(connection);
        let payload = br#"{"capability":"device","action":"info"}"#;
        let first = sender
            .send_request(request(
                "/v1/control",
                Some("persistent-test-token"),
                payload,
                "application/json",
            ))
            .await
            .unwrap();
        assert_eq!(first.status(), StatusCode::OK);
        assert_eq!(json_body(first).await["status"], "completed");
        let denied = sender
            .send_request(request("/v1/control", None, b"", "application/json"))
            .await
            .unwrap();
        assert_eq!(json_body(denied).await["error"]["code"], "UNAUTHORIZED");
        let next = sender
            .send_request(request(
                "/v1/control",
                Some("persistent-test-token"),
                payload,
                "application/json",
            ))
            .await
            .unwrap();
        assert_eq!(json_body(next).await["status"], "completed");
        driver.abort();
        server.abort();
    }

    #[tokio::test]
    async fn test_page_is_public_but_controls_still_require_bearer() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        for path in ["/", "/test", "/device.html", "/bluetooth"] {
            let page = memory_http(
                engine.clone(),
                Request::builder()
                    .method(Method::GET)
                    .uri(path)
                    .body(Full::new(Bytes::new()))
                    .unwrap(),
                Some("test-token"),
            )
            .await;
            assert_eq!(page.status(), 200);
            assert_eq!(page.headers()["content-type"], "text/html; charset=utf-8");
            assert!(page.headers()["content-security-policy"]
                .to_str()
                .unwrap()
                .contains("connect-src 'self'"));
            let bytes = page.into_body().collect().await.unwrap().to_bytes();
            let html = std::str::from_utf8(&bytes).unwrap();
            assert!(html.contains("type=\"module\""));
            assert!(!html.contains("test-token"));
        }
        let control = memory_http(
            engine,
            request(
                "/v1/control",
                None,
                br#"{"capability":"bluetooth","action":"forget","params":{"address":"AA:22:33:44:55:66"}}"#,
                "application/json",
            ),
            Some("test-token"),
        )
        .await;
        assert_eq!(control.status(), 401);
    }

    #[tokio::test]
    async fn bluetooth_panel_allows_only_same_origin_bluetooth_requests() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        for (origin, payload, expected) in [
            (
                "http://device.local:8090",
                r#"{"capability":"bluetooth","action":"list"}"#,
                503,
            ),
            (
                "https://other.local",
                r#"{"capability":"bluetooth","action":"list"}"#,
                401,
            ),
            (
                "http://device.local:8090",
                r#"{"capability":"volume","action":"get"}"#,
                400,
            ),
            (
                "http://device.local:8090",
                r#"{"commands":[{"capability":"bluetooth","action":"list"}]}"#,
                400,
            ),
        ] {
            let response = memory_http(
                engine.clone(),
                Request::builder()
                    .method(Method::POST)
                    .uri("/bluetooth/control")
                    .header("host", "device.local:8090")
                    .header("origin", origin)
                    .header("content-type", "application/json")
                    .body(Full::new(Bytes::from_static(payload.as_bytes())))
                    .unwrap(),
                Some("test-token"),
            )
            .await;
            assert_eq!(response.status(), expected);
        }
    }

    #[tokio::test]
    async fn http_authentication_and_shared_dispatch() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        let set = br#"{"capability":"volume","action":"set","params":{"value":41}}"#;
        let rejected = memory_http(
            engine.clone(),
            request("/v1/control", None, set, "application/json"),
            Some("test-token"),
        )
        .await;
        assert_eq!(rejected.status(), 401);
        let ok = memory_http(
            engine.clone(),
            request(
                "/v1/control",
                Some("test-token"),
                set,
                "application/json; charset=utf-8",
            ),
            Some("test-token"),
        )
        .await;
        assert_eq!(ok.status(), 200);
        assert_eq!(json_body(ok).await["data"]["value"], 41);
        let get = br#"{"capability":"volume","action":"get"}"#;
        let local = memory_http(
            engine,
            request("/v1/control", None, get, "application/json"),
            None,
        )
        .await;
        assert_eq!(json_body(local).await["data"]["value"], 41);
    }
    #[tokio::test]
    async fn http_limits_errors_and_batch_prevalidation() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        let valid = br#"{"capability":"volume","action":"get"}"#;
        for (path, data, content_type, status) in [
            ("/unknown", valid.as_slice(), "application/json", 404),
            ("/v1/control", valid.as_slice(), "text/plain", 415),
            ("/v1/control", b"{".as_slice(), "application/json", 400),
        ] {
            let response = memory_http(
                engine.clone(),
                request(path, None, data, content_type),
                None,
            )
            .await;
            assert_eq!(response.status(), status);
        }
        let response = memory_http(
            engine.clone(),
            request(
                "/v1/control",
                None,
                &vec![b'x'; MAX_BODY + 1],
                "application/json",
            ),
            None,
        )
        .await;
        assert_eq!(response.status(), 413);
        let batch=br#"{"commands":[{"capability":"volume","action":"set","params":{"value":60}},{"capability":"volume","action":"set","params":{"value":101}}]}"#;
        assert_eq!(
            memory_http(
                engine.clone(),
                request("/v1/control", None, batch, "application/json"),
                None
            )
            .await
            .status(),
            400
        );
        let response = memory_http(
            engine,
            request("/v1/control", None, valid, "application/json"),
            None,
        )
        .await;
        assert_eq!(json_body(response).await["data"]["value"], 0);
    }
    #[tokio::test]
    async fn sse_streams_control_events() {
        let engine = Engine::new(Arc::new(MockBackend::default()));
        let req = Request::builder()
            .uri("/v1/events")
            .header("host", "localhost")
            .body(Full::new(Bytes::new()))
            .unwrap();
        let mut response = memory_http(engine.clone(), req, None).await;
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        let first = response
            .body_mut()
            .frame()
            .await
            .unwrap()
            .unwrap()
            .into_data()
            .unwrap();
        assert!(String::from_utf8_lossy(&first).contains("connected"));
        engine.publish_event(json!({"type":"smoke.event"}));
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let data = response
                    .body_mut()
                    .frame()
                    .await
                    .unwrap()
                    .unwrap()
                    .into_data()
                    .unwrap();
                if String::from_utf8_lossy(&data).contains("smoke.event") {
                    break;
                }
            }
        })
        .await
        .unwrap();
    }
}
