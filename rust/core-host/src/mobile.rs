use std::{
    convert::Infallible,
    io,
    net::Ipv4Addr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    extract::{ConnectInfo, FromRequestParts, Request, State, WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    serve::Listener,
};
use hyper::{server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Deserialize;
use tokio::{net::TcpListener, sync::watch, task::JoinHandle, time::timeout};

use crate::{
    bridge::{Bridge, MobilePermit},
    listener::{ConnectionInfo, LoopbackListener},
    pipe::{HostFrame, MAX_TEXT, META, MobileAsset, ResourceMetadata, ResourceRoute, WorkerFrame},
    resources::{AfterDelivery, Resources, exchange},
    static_files,
};

const MOBILE_CONTROL_TIMEOUT: Duration = Duration::from_secs(20);
const MOBILE_HTTP_HEADER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_ENTRY: usize = 256 * 1024;

struct ActiveListener {
    epoch: u64,
    port: u16,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Listeners {
    current: Option<ActiveListener>,
    last_epoch: u64,
}

pub struct MobileHost {
    listeners: Mutex<Listeners>,
    resources: Arc<Resources>,
    bridge: Arc<Bridge>,
    web_root: Option<PathBuf>,
}

#[derive(Clone)]
pub struct DesktopMobile {
    pub host: Arc<MobileHost>,
    pub port: u16,
}

#[derive(Clone)]
struct RemoteMobile {
    host: Arc<MobileHost>,
    epoch: u64,
    port: u16,
}

impl MobileHost {
    pub fn new(
        resources: Arc<Resources>,
        bridge: Arc<Bridge>,
        web_root: Option<PathBuf>,
    ) -> Arc<Self> {
        Arc::new(Self {
            listeners: Mutex::new(Listeners::default()),
            resources,
            bridge,
            web_root,
        })
    }

    pub async fn dispatch(self: &Arc<Self>, frame: WorkerFrame) -> io::Result<()> {
        let control = self
            .resources
            .reserve_control()
            .map_err(|_| io::Error::other("mobile listener control queue unavailable"))?;
        let (op_id, epoch, port, error) = match frame {
            WorkerFrame::MobileListen { op_id, epoch } => match self.listen(epoch) {
                Ok(port) => (op_id, epoch, Some(port), None),
                Err(error) => (op_id, epoch, None, Some(error)),
            },
            WorkerFrame::MobileUnlisten { op_id, epoch } => {
                self.unlisten(epoch).await;
                (op_id, epoch, None, None)
            }
            _ => unreachable!("non-mobile listener frame"),
        };
        control.send(HostFrame::MobileListenerResult {
            op_id,
            epoch,
            port,
            error,
        });
        Ok(())
    }

    fn listen(self: &Arc<Self>, epoch: u64) -> Result<u16, &'static str> {
        let mut listeners = self.listeners.lock().unwrap();
        if let Some(active) = &listeners.current {
            if active.epoch == epoch {
                return Ok(active.port);
            }
            return Err(if epoch <= listeners.last_epoch {
                "stale"
            } else {
                "busy"
            });
        }
        if epoch <= listeners.last_epoch {
            return Err("stale");
        }
        listeners.last_epoch = epoch;
        let listener =
            std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| "bindFailed")?;
        listener.set_nonblocking(true).map_err(|_| "bindFailed")?;
        let port = listener.local_addr().map_err(|_| "bindFailed")?.port();
        let listener = TcpListener::from_std(listener).map_err(|_| "bindFailed")?;
        let (stop, cancelled) = watch::channel(false);
        let state = RemoteMobile {
            host: self.clone(),
            epoch,
            port,
        };
        self.bridge.set_mobile_epoch(epoch);
        let weak = Arc::downgrade(self);
        let task = tokio::spawn(async move {
            serve_mobile(LoopbackListener::mobile(listener, cancelled), state).await;
            if let Some(host) = weak.upgrade() {
                host.lost(epoch);
            }
        });
        listeners.current = Some(ActiveListener {
            epoch,
            port,
            stop,
            task,
        });
        Ok(port)
    }

    fn take(&self, epoch: u64) -> Option<ActiveListener> {
        let mut listeners = self.listeners.lock().unwrap();
        if listeners.current.as_ref().map(|active| active.epoch) != Some(epoch) {
            return None;
        }
        let active = listeners.current.take().unwrap();
        self.bridge.close_epoch(epoch);
        self.resources.cancel_epoch(epoch);
        active.stop.send_replace(true);
        Some(active)
    }

    async fn unlisten(&self, epoch: u64) {
        if let Some(listener) = self.take(epoch) {
            listener.task.abort();
            let _ = listener.task.await;
        }
    }

    fn lost(&self, epoch: u64) {
        if self.take(epoch).is_some()
            && let Ok(control) = self.resources.reserve_control()
        {
            control.send(HostFrame::MobileListenerLost { epoch });
        }
    }

    pub async fn stop(&self) {
        let epoch = self
            .listeners
            .lock()
            .unwrap()
            .current
            .as_ref()
            .map(|active| active.epoch);
        if let Some(epoch) = epoch {
            self.unlisten(epoch).await;
        }
    }
}

async fn serve_mobile(mut listener: LoopbackListener, state: RemoteMobile) {
    let mut http = http1::Builder::new();
    // Applies before the first request and between HTTP requests, while
    // leaving active bodies and upgraded sockets to their existing limits.
    http.timer(TokioTimer::new())
        .header_read_timeout(MOBILE_HTTP_HEADER_TIMEOUT);
    loop {
        let (connection, _) = listener.accept().await;
        let info = connection.info();
        let state = state.clone();
        let service = service_fn(move |request| {
            let state = state.clone();
            let info = info.clone();
            async move {
                Ok::<_, Infallible>(
                    remote(State(state), ConnectInfo(info), request.map(Body::new)).await,
                )
            }
        });
        let connection = http.serve_connection(TokioIo::new(connection), service);
        tokio::spawn(async move {
            let _ = connection.with_upgrades().await;
        });
    }
}

pub async fn desktop(State(state): State<DesktopMobile>, request: Request) -> Response {
    if !matches!(
        request.uri().path(),
        "/mobile-control/status"
            | "/mobile-control/probe"
            | "/mobile-control/enable"
            | "/mobile-control/disable"
            | "/mobile-control/pair"
            | "/mobile-control/revoke"
    ) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let metadata = match metadata(&request, state.port, None, None) {
        Ok(metadata) => metadata,
        Err(status) => return status.into_response(),
    };
    match exchange(
        state.host.resources.clone(),
        ResourceRoute::DesktopControl,
        metadata,
        request,
    )
    .await
    {
        Ok(response) => response,
        Err(status) => status.into_response(),
    }
}

fn route(path: &str) -> bool {
    matches!(
        path,
        "/" | "/generated-image"
            | "/mobile-health"
            | "/pair"
            | "/pair/exchange"
            | "/pair/renew"
            | "/ws"
    ) || path.starts_with("/assets/")
        || path.starts_with("/mobile-control/")
}

async fn remote(
    State(state): State<RemoteMobile>,
    ConnectInfo(connection): ConnectInfo<ConnectionInfo>,
    request: Request,
) -> Response {
    let response = if request.uri().path() == "/ws" {
        websocket(state, connection, request).await
    } else {
        remote_resource(state, connection, request).await
    };
    secured(response.unwrap_or_else(IntoResponse::into_response))
}

async fn remote_resource(
    state: RemoteMobile,
    connection: ConnectionInfo,
    request: Request,
) -> Result<Response, StatusCode> {
    let mut metadata = metadata(&request, state.port, Some(state.epoch), None)?;
    if !route(request.uri().path())
        && let ResourceMetadata::Mobile { path, query, .. } = &mut metadata
    {
        // Preserve the authorization result without dispatching the unknown
        // path or its query to any resource handler.
        *path = "/.aliasagent-unmatched-mobile-request".into();
        query.clear();
    }
    let is_pair_or_control = request.uri().path().starts_with("/mobile-control/")
        || request.uri().path().starts_with("/pair/");
    let deferred = request.method() == Method::POST
        && matches!(
            request.uri().path(),
            "/mobile-control/enable" | "/mobile-control/disable"
        );
    let control = deferred
        .then(|| state.host.resources.reserve_control())
        .transpose()?;
    let method = request.method().clone();
    let uri = request.uri().clone();
    let exchange = exchange(
        state.host.resources.clone(),
        ResourceRoute::Mobile,
        metadata,
        request,
    );
    let mut response = if is_pair_or_control {
        timeout(MOBILE_CONTROL_TIMEOUT, exchange)
            .await
            .map_err(|_| StatusCode::GATEWAY_TIMEOUT)??
    } else {
        exchange.await?
    };
    if let Some(AfterDelivery { rid, epoch }) = response.extensions_mut().remove::<AfterDelivery>()
    {
        let control = control.ok_or(StatusCode::BAD_GATEWAY)?;
        response
            .headers_mut()
            .insert(header::CONNECTION, HeaderValue::from_static("close"));
        connection.track_delivery(rid, epoch, control);
    }
    if let Some(asset) = response.extensions_mut().remove::<MobileAsset>() {
        let entry = asset == MobileAsset::MobileIndex;
        if entry && uri.path() != "/" || !entry && !uri.path().starts_with("/assets/") {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let request = Request::builder()
            .method(if entry { Method::GET } else { method.clone() })
            .uri(uri)
            .body(Body::empty())
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        let mut asset = static_files::serve(state.host.web_root.clone(), request).await;
        for (name, value) in response.headers() {
            if !matches!(*name, header::CONTENT_LENGTH | header::CONTENT_TYPE) {
                asset.headers_mut().append(name, value.clone());
            }
        }
        if entry && asset.status().is_success() {
            let (mut head, body) = asset.into_parts();
            let bytes = to_bytes(body, MAX_ENTRY)
                .await
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let html =
                std::str::from_utf8(&bytes).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            let html = html.replacen(
                "<head>",
                "<head><meta name=\"aliasagent-mobile-access\" content=\"paired\">",
                1,
            );
            head.headers
                .insert(header::CONTENT_LENGTH, HeaderValue::from(html.len()));
            asset = Response::from_parts(head, Body::from(html));
        }
        if entry && method == Method::HEAD {
            *asset.body_mut() = Body::empty();
        }
        return Ok(asset);
    }
    Ok(response)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    permit: String,
}

async fn websocket(
    state: RemoteMobile,
    connection: ConnectionInfo,
    request: Request,
) -> Result<Response, StatusCode> {
    let pieces=request.uri().query().is_some_and(|q|q.split('&').any(|pair|pair=="wire=pieces"));
    let (id, slot) = state.host.bridge.reserve(true)?;
    let control = state.host.resources.reserve_control()?;
    let mut ticket = MobilePermit {
        epoch: state.epoch,
        id,
        value: String::new(),
        release: Some(control),
    };
    let metadata = metadata(&request, state.port, Some(state.epoch), Some(id))?;
    let (mut parts, _) = request.into_parts();
    let authorization = Request::builder()
        .method(parts.method.clone())
        .uri(parts.uri.clone())
        .body(Body::empty())
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let authorization = timeout(
        MOBILE_CONTROL_TIMEOUT,
        exchange(
            state.host.resources.clone(),
            ResourceRoute::MobileWs,
            metadata,
            authorization,
        ),
    )
    .await
    .map_err(|_| StatusCode::GATEWAY_TIMEOUT)??;
    if authorization.status() != StatusCode::OK {
        return Ok(authorization);
    }
    let bytes = timeout(
        MOBILE_CONTROL_TIMEOUT,
        to_bytes(authorization.into_body(), META),
    )
    .await
    .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
    .map_err(|_| StatusCode::BAD_GATEWAY)?;
    ticket.value = serde_json::from_slice::<Ticket>(&bytes)
        .map_err(|_| StatusCode::BAD_GATEWAY)?
        .permit;
    if ticket.value.is_empty() || ticket.value.len() > 256 {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return Ok(rejection.into_response()),
    };
    Ok(upgrade
        .max_message_size(MAX_TEXT)
        .max_frame_size(MAX_TEXT)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            connection.upgraded();
            state
                .host
                .bridge
                .serve_socket(socket, connection, true,false,pieces, id, Some(ticket))
                .await;
        }))
}

fn metadata(
    request: &Request,
    port: u16,
    epoch: Option<u64>,
    conn_id: Option<u64>,
) -> Result<ResourceMetadata, StatusCode> {
    let list = request.headers();
    if list.get_all(header::HOST).iter().count() > 1
        || list.get_all(header::ORIGIN).iter().count() > 1
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let headers = [
        header::HOST,
        header::ORIGIN,
        header::COOKIE,
        header::USER_AGENT,
        header::HeaderName::from_static("sec-fetch-site"),
    ];
    let mut values = Vec::new();
    for name in headers {
        for value in list.get_all(&name) {
            values.push((
                name.as_str().to_owned(),
                value
                    .to_str()
                    .map_err(|_| StatusCode::BAD_REQUEST)?
                    .to_owned(),
            ));
        }
    }
    Ok(ResourceMetadata::Mobile {
        epoch,
        local_port: port,
        path: request.uri().path().to_owned(),
        query: request.uri().query().unwrap_or_default().to_owned(),
        headers: values,
        conn_id,
    })
}

fn secured(mut response: Response) -> Response {
    let headers: &mut HeaderMap = response.headers_mut();
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers
        .entry(header::REFERRER_POLICY)
        .or_insert(HeaderValue::from_static("no-referrer"));
    headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert(HeaderValue::from_static("nosniff"));
    headers
        .entry(header::X_FRAME_OPTIONS)
        .or_insert(HeaderValue::from_static("DENY"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipe::ResourceMode;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use std::collections::BTreeMap;
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpStream,
        time::advance,
    };

    async fn connect(port: u16) -> io::Result<tokio::net::TcpStream> {
        tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await
    }

    // Do not auto-advance Tokio while a normal loopback packet is in flight.
    // These tests advance the clock only at the explicit boundaries below.
    fn manual_clock() -> tokio::task::AbortHandle {
        tokio::spawn(async {
            loop {
                tokio::task::yield_now().await;
            }
        })
        .abort_handle()
    }

    async fn expect_idle_eof(socket: &TcpStream) {
        let wall_deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match socket.try_read(&mut [0]) {
                Ok(0) => return,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    assert!(
                        std::time::Instant::now() < wall_deadline,
                        "idle HTTP connection did not close at its deadline"
                    );
                    tokio::task::yield_now().await;
                }
                result => panic!("expected idle HTTP EOF, got {result:?}"),
            }
        }
    }

    async fn response_headers(socket: &mut BufReader<TcpStream>) -> String {
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            assert_ne!(socket.read_line(&mut line).await.unwrap(), 0);
            headers.push_str(&line);
            if line == "\r\n" {
                return headers;
            }
        }
    }

    async fn resource_id(out: &mut crate::resources::Outgoing) -> u64 {
        let Some(HostFrame::ResourceOpen { rid, .. }) = out.frames.recv().await else {
            panic!("expected mobile resource open");
        };
        assert!(
            matches!(out.frames.recv().await, Some(HostFrame::ResourceEnd { rid: ended }) if ended == rid)
        );
        assert!(matches!(
            out.frames.recv().await,
            Some(HostFrame::ResourceCredit { rid: credited, .. }) if credited == rid
        ));
        rid
    }

    fn response_head(resources: &Resources, rid: u64, length: usize) {
        resources
            .dispatch(
                rid,
                WorkerFrame::ResourceHead {
                    rid,
                    status: 200,
                    headers: BTreeMap::from([("content-length".into(), length.to_string())]),
                    mode: ResourceMode::Body,
                    cookie_headers: vec![],
                    asset: None,
                    after_delivery: false,
                },
            )
            .unwrap();
    }

    fn chunk(resources: &Resources, rid: u64, bytes: &[u8]) {
        resources
            .dispatch(
                rid,
                WorkerFrame::ResourceChunk {
                    rid,
                    data: STANDARD.encode(bytes),
                },
            )
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn mobile_http_releases_initial_and_keep_alive_idle_connections() {
        let clock = manual_clock();
        let (resources, mut out) = Resources::new();
        let (bridge, _, _) = Bridge::new();
        let host = MobileHost::new(resources.clone(), bridge, None);
        let port = host.listen(1).unwrap();

        let idle = connect(port).await.unwrap();
        let mut keep_alive = BufReader::new(connect(port).await.unwrap());
        keep_alive
            .get_mut()
            .write_all(b"GET /mobile-health HTTP/1.1\r\nHost: example.invalid\r\n\r\n")
            .await
            .unwrap();
        let rid = resource_id(&mut out).await;
        response_head(&resources, rid, 0);
        resources
            .dispatch(rid, WorkerFrame::ResourceEnd { rid })
            .unwrap();
        assert!(
            response_headers(&mut keep_alive)
                .await
                .starts_with("HTTP/1.1 200")
        );
        tokio::task::yield_now().await;

        advance(MOBILE_HTTP_HEADER_TIMEOUT - Duration::from_secs(1)).await;
        for socket in [&idle, keep_alive.get_ref()] {
            assert_eq!(
                socket.try_read(&mut [0]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
        advance(Duration::from_secs(2)).await;
        expect_idle_eof(&idle).await;
        expect_idle_eof(keep_alive.get_ref()).await;

        let mut next = BufReader::new(connect(port).await.unwrap());
        next.get_mut()
            .write_all(b"GET /mobile-health HTTP/1.1\r\nHost: example.invalid\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let rid = resource_id(&mut out).await;
        response_head(&resources, rid, 0);
        resources
            .dispatch(rid, WorkerFrame::ResourceEnd { rid })
            .unwrap();
        assert!(
            response_headers(&mut next)
                .await
                .starts_with("HTTP/1.1 200")
        );
        host.stop().await;
        clock.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn mobile_http_deadline_leaves_streaming_body_and_upgraded_socket_open() {
        let clock = manual_clock();
        let (resources, mut out) = Resources::new();
        let (bridge, mut frames, _) = Bridge::new();
        let host = MobileHost::new(resources.clone(), bridge.clone(), None);
        let port = host.listen(1).unwrap();

        let mut ws = BufReader::new(connect(port).await.unwrap());
        ws.get_mut().write_all(b"GET /ws HTTP/1.1\r\nHost: example.invalid\r\nOrigin: https://example.invalid\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").await.unwrap();
        let rid = resource_id(&mut out).await;
        let permit = br#"{"permit":"test-ticket"}"#;
        response_head(&resources, rid, permit.len());
        chunk(&resources, rid, permit);
        resources
            .dispatch(rid, WorkerFrame::ResourceEnd { rid })
            .unwrap();
        assert!(response_headers(&mut ws).await.starts_with("HTTP/1.1 101"));
        let Some(frame) = frames.recv().await else {
            panic!("expected upgraded worker connection");
        };
        let HostFrame::Open { id, .. } = frame.frame else {
            panic!("expected upgraded worker connection");
        };

        let mut image = BufReader::new(connect(port).await.unwrap());
        image
            .get_mut()
            .write_all(b"GET /generated-image HTTP/1.1\r\nHost: example.invalid\r\n\r\n")
            .await
            .unwrap();
        let rid = resource_id(&mut out).await;
        let bytes = vec![7; 64 * 1024];
        let mut actual = vec![0; bytes.len()];
        const CHUNKS: usize = 13;
        response_head(&resources, rid, bytes.len() * CHUNKS);
        for i in 0..CHUNKS {
            advance(Duration::from_secs(10)).await;
            chunk(&resources, rid, &bytes);
            if i == 0 {
                assert!(
                    response_headers(&mut image)
                        .await
                        .starts_with("HTTP/1.1 200")
                );
            }
            if i + 1 == CHUNKS {
                resources
                    .dispatch(rid, WorkerFrame::ResourceEnd { rid })
                    .unwrap();
            }
            image.read_exact(&mut actual).await.unwrap();
            assert_eq!(actual, bytes);
        }
        bridge
            .dispatch(WorkerFrame::Text {
                id,
                text: "still connected".into(),
            })
            .unwrap();
        let mut frame = [0; 17];
        ws.read_exact(&mut frame).await.unwrap();
        assert_eq!(&frame, b"\x81\x0fstill connected");
        host.stop().await;
        let mut close = [0; 9];
        ws.read_exact(&mut close).await.unwrap();
        assert_eq!(&close, b"\x88\x07\x0f\xa1renew");
        clock.abort();
    }

    #[tokio::test]
    async fn mobile_listener_retries_and_releases_only_the_requested_epoch() {
        let (resources, _) = Resources::new();
        let (bridge, _, _) = Bridge::new();
        let host = MobileHost::new(resources, bridge, None);
        let first = host.listen(1).unwrap();
        assert_eq!(host.listen(1), Ok(first));
        assert_eq!(host.listen(2), Err("busy"));
        host.unlisten(2).await;
        assert!(connect(first).await.is_ok());
        host.unlisten(1).await;
        host.unlisten(1).await;
        assert!(connect(first).await.is_err());
        assert_eq!(host.listen(1), Err("stale"));
        let next = host.listen(2).unwrap();
        host.unlisten(1).await;
        assert!(connect(next).await.is_ok());
        host.stop().await;
        assert!(connect(next).await.is_err());
    }

    #[tokio::test]
    async fn same_control_path_uses_distinct_metadata_by_listener() {
        let (resources, mut out) = Resources::new();
        let (bridge, _, _) = Bridge::new();
        let host = MobileHost::new(resources.clone(), bridge, None);
        let mobile_port = host.listen(1).unwrap();
        let desk = tokio::spawn(desktop(
            State(DesktopMobile {
                host: host.clone(),
                port: 8123,
            }),
            Request::get("/mobile-control/status")
                .body(Body::empty())
                .unwrap(),
        ));
        let mut handset = connect(mobile_port).await.unwrap();
        handset.write_all(b"GET /mobile-control/status HTTP/1.1\r\nHost: example.invalid\r\nConnection: close\r\n\r\n").await.unwrap();
        let mut routes = Vec::new();
        while routes.len() < 2 {
            let Some(frame) = timeout(Duration::from_secs(2), out.frames.recv())
                .await
                .unwrap()
            else {
                panic!("resource channel unexpectedly closed");
            };
            match frame {
                HostFrame::ResourceOpen {
                    route,
                    metadata:
                        ResourceMetadata::Mobile {
                            epoch, local_port, ..
                        },
                    ..
                } => {
                    routes.push((route, epoch, local_port));
                }
                HostFrame::ResourceEnd { rid } => {
                    resources
                        .dispatch(
                            rid,
                            WorkerFrame::ResourceHead {
                                rid,
                                status: 403,
                                headers: BTreeMap::from([("content-length".into(), "0".into())]),
                                mode: ResourceMode::Body,
                                cookie_headers: vec![],
                                asset: None,
                                after_delivery: false,
                            },
                        )
                        .unwrap();
                    resources
                        .dispatch(rid, WorkerFrame::ResourceEnd { rid })
                        .unwrap();
                }
                _ => {}
            }
        }
        assert!(routes.contains(&(ResourceRoute::DesktopControl, None, 8123)));
        assert!(routes.contains(&(ResourceRoute::Mobile, Some(1), mobile_port)));
        host.stop().await;
        desk.abort();
    }

    #[tokio::test]
    async fn deferred_response_reports_completion_after_the_http_body() {
        let (resources, mut out) = Resources::new();
        let (bridge, _, _) = Bridge::new();
        let host = MobileHost::new(resources.clone(), bridge, None);
        let port = host.listen(1).unwrap();
        let mut client = connect(port).await.unwrap();
        client.write_all(b"POST /mobile-control/disable HTTP/1.1\r\nHost: example.invalid\r\nContent-Length: 2\r\n\r\n{}").await.unwrap();
        assert!(matches!(
            out.frames.recv().await,
            Some(HostFrame::ResourceOpen {
                rid: 1,
                route: ResourceRoute::Mobile,
                ..
            })
        ));
        resources
            .dispatch(1, WorkerFrame::ResourceCredit { rid: 1, chunks: 2 })
            .unwrap();
        assert!(
            matches!(out.frames.recv().await, Some(HostFrame::ResourceChunk { rid: 1, data }) if data == "e30=")
        );
        assert!(matches!(
            out.frames.recv().await,
            Some(HostFrame::ResourceEnd { rid: 1 })
        ));
        resources
            .dispatch(
                1,
                WorkerFrame::ResourceHead {
                    rid: 1,
                    status: 202,
                    mode: ResourceMode::Body,
                    headers: BTreeMap::from([("content-length".into(), "2".into())]),
                    after_delivery: true,
                    cookie_headers: vec!["one=1; Path=/".into(), "two=2; Path=/".into()],
                    asset: None,
                },
            )
            .unwrap();
        resources
            .dispatch(
                1,
                WorkerFrame::ResourceChunk {
                    rid: 1,
                    data: "e30=".into(),
                },
            )
            .unwrap();
        assert!(out.controls.try_recv().is_err());
        resources
            .dispatch(1, WorkerFrame::ResourceEnd { rid: 1 })
            .unwrap();
        let mut raw = Vec::new();
        timeout(Duration::from_secs(2), client.read_to_end(&mut raw))
            .await
            .unwrap()
            .unwrap();
        let raw = String::from_utf8(raw).unwrap();
        assert!(raw.starts_with("HTTP/1.1 202"));
        assert!(raw.contains("set-cookie: one=1; Path=/\r\n"));
        assert!(raw.contains("set-cookie: two=2; Path=/\r\n"));
        assert!(raw.ends_with("\r\n\r\n{}"));
        assert!(matches!(
            timeout(Duration::from_secs(2), out.controls.recv())
                .await
                .unwrap(),
            Some(HostFrame::ResourceDelivered {
                rid: 1,
                epoch: 1,
                delivered: true
            })
        ));
        host.stop().await;
    }
}
