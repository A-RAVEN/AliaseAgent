use std::{
    collections::{BTreeMap, HashMap},
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, stream};
use percent_encoding::percent_decode_str;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    time::{Instant, timeout},
};

use crate::pipe::{
    CHUNK, CREDITS, HostFrame, META, MobileAsset, ResourceError, ResourceMetadata, ResourceMode,
    ResourceRoute, WorkerFrame,
};

const ACTIVE: usize = 16;
const SSE_STREAMS: usize = 32;
const RESOURCE_QUEUE: usize = ACTIVE * (CREDITS + 3);
const CONTROL_QUEUE: usize = (ACTIVE + SSE_STREAMS) * (CREDITS + 2);
const REQUEST_MAX: usize = 32 * 1024 * 1024;
const MOBILE_REQUEST_MAX: usize = 4096;
const IMAGE_MAX: usize = 32 * 1024 * 1024;
const RESPONSE_MAX: usize = 64 * 1024 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(15);
const HEARTBEAT: Duration = Duration::from_secs(15);

struct Head {
    status: StatusCode,
    headers: HeaderMap,
    mode: ResourceMode,
    length: Option<usize>,
    after_delivery: bool,
    asset: Option<MobileAsset>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Terminal {
    Active,
    End,
    Error(StatusCode),
}

struct Peer {
    slot: OwnedSemaphorePermit,
    _monitor_end: oneshot::Sender<()>,
    cancel: mpsc::OwnedPermit<HostFrame>,
    upload: Arc<Semaphore>,
    post: bool,
    mcp_get: bool,
    route: ResourceRoute,
    epoch: Option<u64>,
    deferred_control: bool,
    request_ended: bool,
    head: Option<oneshot::Sender<Result<Head, StatusCode>>>,
    body: Option<mpsc::Sender<Bytes>>,
    terminal: watch::Sender<Terminal>,
    mode: Option<ResourceMode>,
    credit: usize,
    received: usize,
    length: Option<usize>,
    pending: usize,
    progress: Instant,
}

struct Peers {
    next: u64,
    stopped: bool,
    live: HashMap<u64, Peer>,
}

pub struct Resources {
    peers: Mutex<Peers>,
    slots: Arc<Semaphore>,
    sse: Arc<Semaphore>,
    frames: mpsc::Sender<HostFrame>,
    controls: mpsc::Sender<HostFrame>,
}

pub struct Outgoing {
    pub frames: mpsc::Receiver<HostFrame>,
    pub controls: mpsc::Receiver<HostFrame>,
}

struct ResourceLease {
    shared: Arc<Resources>,
    rid: u64,
}

impl Drop for ResourceLease {
    fn drop(&mut self) {
        self.shared.remove(self.rid, true);
    }
}

struct Transfer {
    lease: ResourceLease,
    upload: Arc<Semaphore>,
    head: oneshot::Receiver<Result<Head, StatusCode>>,
    body: mpsc::Receiver<Bytes>,
    terminal: watch::Receiver<Terminal>,
    monitor_end: oneshot::Receiver<()>,
}

impl Resources {
    pub fn outbound_frames(&self) -> mpsc::Sender<HostFrame> {
        self.frames.clone()
    }

    pub fn new() -> (Arc<Self>, Outgoing) {
        let (frames, read_frames) = mpsc::channel(RESOURCE_QUEUE);
        let (controls, read_controls) = mpsc::channel(CONTROL_QUEUE);
        let resources = Arc::new(Self {
            peers: Mutex::new(Peers {
                next: 1,
                stopped: false,
                live: HashMap::new(),
            }),
            slots: Arc::new(Semaphore::new(ACTIVE)),
            sse: Arc::new(Semaphore::new(SSE_STREAMS)),
            frames,
            controls,
        });
        (
            resources,
            Outgoing {
                frames: read_frames,
                controls: read_controls,
            },
        )
    }

    fn begin(
        self: &Arc<Self>,
        route: ResourceRoute,
        method: &Method,
        metadata: ResourceMetadata,
    ) -> Result<Transfer, StatusCode> {
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let cancel = self
            .controls
            .clone()
            .try_reserve_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let (head_tx, head) = oneshot::channel();
        let (body_tx, body) = mpsc::channel(CREDITS);
        let (terminal_tx, terminal) = watch::channel(Terminal::Active);
        let (monitor_tx, monitor_end) = oneshot::channel();
        let upload = Arc::new(Semaphore::new(0));
        let mut peers = self.peers.lock().unwrap();
        if peers.stopped {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let rid = peers.next;
        peers.next += 1;
        let (epoch, deferred_control) = match &metadata {
            ResourceMetadata::Mobile { epoch, path, .. } => (
                *epoch,
                route == ResourceRoute::Mobile
                    && *method == Method::POST
                    && matches!(
                        path.as_str(),
                        "/mobile-control/enable" | "/mobile-control/disable"
                    ),
            ),
            _ => (None, false),
        };
        let open = HostFrame::ResourceOpen {
            rid,
            route,
            method: method.to_string(),
            metadata,
        };
        if serde_json::to_vec(&open)
            .map_err(|_| StatusCode::BAD_REQUEST)?
            .len()
            > META
        {
            return Err(StatusCode::URI_TOO_LONG);
        }
        // Serialize registration and enqueueing so Open IDs are increasing on the wire.
        self.frames
            .try_send(open)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        peers.live.insert(
            rid,
            Peer {
                slot,
                _monitor_end: monitor_tx,
                cancel,
                upload: upload.clone(),
                post: uploads(route, method),
                mcp_get: route == ResourceRoute::Mcp && method == Method::GET,
                route,
                epoch,
                deferred_control,
                request_ended: false,
                head: Some(head_tx),
                body: Some(body_tx),
                terminal: terminal_tx,
                mode: None,
                credit: 0,
                received: 0,
                length: None,
                pending: 0,
                progress: Instant::now(),
            },
        );
        Ok(Transfer {
            lease: ResourceLease {
                shared: self.clone(),
                rid,
            },
            upload,
            head,
            body,
            terminal,
            monitor_end,
        })
    }

    fn promote_sse(
        &self,
        rid: u64,
        slot: OwnedSemaphorePermit,
        terminal: &watch::Receiver<Terminal>,
    ) -> Result<(), StatusCode> {
        let mut peers = self.peers.lock().unwrap();
        if let Some(peer) = peers.live.get_mut(&rid) {
            // Swap the regular slot for the SSE slot under the dispatch lock.
            peer.slot = slot;
            return Ok(());
        }
        // End may have removed the peer between receiving the head and promotion.
        // Drop the unused permit and let the body drain its existing channel.
        match *terminal.borrow() {
            Terminal::End => Ok(()),
            Terminal::Error(status) => Err(status),
            Terminal::Active => Err(StatusCode::SERVICE_UNAVAILABLE),
        }
    }

    pub fn active(&self, rid: u64) -> bool {
        self.peers.lock().unwrap().live.contains_key(&rid)
    }

    pub fn reserve_control(&self) -> Result<mpsc::OwnedPermit<HostFrame>, StatusCode> {
        self.controls
            .clone()
            .try_reserve_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }

    pub fn cancel_epoch(&self, epoch: u64) {
        let mut peers = self.peers.lock().unwrap();
        for (rid, peer) in peers.live.extract_if(|_, peer| peer.epoch == Some(epoch)) {
            peer.abort(rid, StatusCode::SERVICE_UNAVAILABLE);
        }
    }

    fn remove(&self, rid: u64, cancel: bool) {
        if let Some(peer) = self.peers.lock().unwrap().live.remove(&rid)
            && cancel
            && *peer.terminal.borrow() == Terminal::Active
        {
            peer.cancel.send(HostFrame::ResourceCancel { rid });
        }
    }

    pub fn stop(&self) {
        let mut peers = self.peers.lock().unwrap();
        peers.stopped = true;
        for (_, peer) in peers.live.drain() {
            if *peer.terminal.borrow() == Terminal::Active {
                peer.terminal
                    .send_replace(Terminal::Error(StatusCode::SERVICE_UNAVAILABLE));
            }
        }
    }

    pub fn dispatch(&self, rid: u64, frame: WorkerFrame) -> io::Result<()> {
        let mut peers = self.peers.lock().unwrap();
        if rid == 0 || rid >= peers.next {
            return Err(invalid("worker used an unassigned resource ID"));
        }
        let Some(peer) = peers.live.get_mut(&rid) else {
            return Ok(());
        };
        if *peer.terminal.borrow() != Terminal::Active {
            // Credit already queued in the other direction may cross a terminal frame.
            return if matches!(frame, WorkerFrame::ResourceCredit { .. }) {
                Ok(())
            } else {
                Err(invalid("worker sent a frame after resource termination"))
            };
        }

        match frame {
            WorkerFrame::ResourceCredit { chunks, .. } => {
                if !peer.post || chunks == 0 || chunks > CREDITS {
                    return Err(invalid("invalid resource upload credit"));
                }
                // Credit from already written chunks can reach us after requestEnd.
                if !peer.request_ended {
                    if peer.upload.available_permits() + chunks > CREDITS {
                        return Err(invalid("resource upload credit exceeds window"));
                    }
                    peer.upload.add_permits(chunks);
                }
            }
            WorkerFrame::ResourceHead {
                status,
                headers,
                mode,
                cookie_headers,
                after_delivery,
                asset,
                ..
            } => {
                let Some(sender) = peer.head.take() else {
                    return Err(invalid("duplicate resource head"));
                };
                if !peer.request_ended {
                    return Err(invalid("resource head precedes request end"));
                }
                let mut head = parse_head(
                    status,
                    headers,
                    mode,
                    peer.route == ResourceRoute::Mcp,
                    peer.mcp_get,
                    peer.limit(),
                    peer.route.mobile(),
                )?;
                if (!peer.route.mobile() && !cookie_headers.is_empty())
                    || cookie_headers.len() > 16
                    || (after_delivery
                        && (!peer.deferred_control
                            || status != 202
                            || mode != ResourceMode::Body
                            || head.length.is_none_or(|size| size > META)))
                    || (asset.is_some()
                        && (peer.route != ResourceRoute::Mobile
                            || status != 200
                            || mode != ResourceMode::Body
                            || head.length.is_some_and(|size| size != 0)))
                {
                    return Err(invalid("invalid mobile resource response metadata"));
                }
                for value in cookie_headers {
                    head.headers.append(
                        header::SET_COOKIE,
                        HeaderValue::from_str(&value)
                            .map_err(|_| invalid("invalid mobile cookie value"))?,
                    );
                }
                if asset.is_some() {
                    head.length = Some(0);
                }
                head.after_delivery = after_delivery;
                head.asset = asset;
                peer.mode = Some(mode);
                peer.length = head.length;
                let _ = sender.send(Ok(head));
            }
            WorkerFrame::ResourceChunk { data, .. } => {
                if !matches!(peer.mode, Some(ResourceMode::Body | ResourceMode::Sse)) || peer.credit == 0 {
                    return Err(invalid("resource chunk without head or credit"));
                }
                if data.len() > CHUNK.div_ceil(3) * 4 {
                    return Err(invalid("resource chunk exceeds size limit"));
                }
                let raw = STANDARD
                    .decode(data)
                    .map_err(|_| invalid("invalid resource chunk encoding"))?;
                if raw.is_empty() || raw.len() > CHUNK {
                    return Err(invalid("invalid resource chunk size"));
                }
                peer.credit -= 1;
                if peer.mode == Some(ResourceMode::Body) {
                    peer.received += raw.len();
                }
                if peer.received > peer.length.unwrap_or(peer.limit()) {
                    let peer = peers.live.remove(&rid).unwrap();
                    peer.abort(rid, StatusCode::BAD_GATEWAY);
                } else {
                    if peer.pending == 0 {
                        peer.progress = Instant::now();
                    }
                    peer.pending += 1;
                    // Receiver disappearance schedules cancellation through the lease.
                    if matches!(
                        peer.body.as_ref().unwrap().try_send(Bytes::from(raw)),
                        Err(mpsc::error::TrySendError::Full(_))
                    ) {
                        return Err(invalid("resource chunk exceeds receive window"));
                    }
                }
            }
            WorkerFrame::ResourceEnd { .. } => {
                if peer.mode.is_none() {
                    return Err(invalid("resource end precedes head"));
                }
                let terminal = if peer.length.is_some_and(|length| length != peer.received) {
                    Terminal::Error(StatusCode::BAD_GATEWAY)
                } else {
                    Terminal::End
                };
                peer.terminal.send_replace(terminal);
                peer.body.take();
                if peer.mode == Some(ResourceMode::Sse) {
                    // The HTTP body may never be polled again after backpressure.
                    peers.live.remove(&rid);
                }
            }
            WorkerFrame::ResourceError { category, .. } => {
                let status = match category {
                    ResourceError::BadRequest => StatusCode::BAD_REQUEST,
                    ResourceError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
                    ResourceError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
                };
                if let Some(sender) = peer.head.take() {
                    let _ = sender.send(Err(status));
                }
                peer.terminal.send_replace(Terminal::Error(status));
                peer.body.take();
                if peer.mode == Some(ResourceMode::Sse) {
                    peers.live.remove(&rid);
                }
            }
            _ => unreachable!("non-resource frame was routed as a resource"),
        }
        Ok(())
    }

    async fn send(&self, frame: HostFrame) -> Result<(), StatusCode> {
        timeout(IO_TIMEOUT, self.frames.send(frame))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
    }

    async fn end_request(&self, rid: u64) -> Result<(), StatusCode> {
        let mut slots = timeout(IO_TIMEOUT, self.frames.reserve_many(2))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let mut peers = self.peers.lock().unwrap();
        let peer = peers
            .live
            .get_mut(&rid)
            .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        peer.request_ended = true;
        peer.credit = CREDITS;
        slots.next().unwrap().send(HostFrame::ResourceEnd { rid });
        slots.next().unwrap().send(HostFrame::ResourceCredit {
            rid,
            chunks: CREDITS,
        });
        Ok(())
    }

    fn consumed(&self, rid: u64, grant: bool) {
        let mut peers = self.peers.lock().unwrap();
        let Some(peer) = peers.live.get_mut(&rid) else {
            return;
        };
        peer.pending -= 1;
        peer.progress = Instant::now();
        if grant && *peer.terminal.borrow() == Terminal::Active {
            if self
                .controls
                .try_send(HostFrame::ResourceCredit { rid, chunks: 1 })
                .is_ok()
            {
                peer.credit += 1;
            } else {
                // A reserved cancel slot remains available even under control pressure.
                let peer = peers.live.remove(&rid).unwrap();
                peer.abort(rid, StatusCode::SERVICE_UNAVAILABLE);
            }
        }
    }

    async fn monitor(self: Arc<Self>, rid: u64, mut end: oneshot::Receiver<()>) {
        loop {
            tokio::select! {
                _ = &mut end => return,
                _ = tokio::time::sleep(IO_TIMEOUT) => {}
            }
            let mut peers = self.peers.lock().unwrap();
            let Some(peer) = peers.live.get(&rid) else {
                return;
            };
            if peer.pending != 0 && peer.progress.elapsed() >= IO_TIMEOUT {
                let peer = peers.live.remove(&rid).unwrap();
                peer.abort(rid, StatusCode::GATEWAY_TIMEOUT);
                return;
            }
        }
    }
}

impl Peer {
    fn limit(&self) -> usize {
        match self.route {
            ResourceRoute::GeneratedImage => IMAGE_MAX,
            ResourceRoute::MobileWs => META,
            _ => RESPONSE_MAX,
        }
    }

    fn abort(self, rid: u64, status: StatusCode) {
        let active = *self.terminal.borrow() == Terminal::Active;
        self.terminal.send_replace(Terminal::Error(status));
        if active {
            self.cancel.send(HostFrame::ResourceCancel { rid });
        }
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn parse_head(
    status: u16,
    headers: BTreeMap<String, String>,
    mode: ResourceMode,
    mcp: bool,
    mcp_get: bool,
    max: usize,
    mobile: bool,
) -> io::Result<Head> {
    let status =
        StatusCode::from_u16(status).map_err(|_| invalid("invalid resource response status"))?;
    if status.as_u16() < 200
        || status.as_u16() >= 600
        || mode == ResourceMode::Sse && (!mcp_get || status != StatusCode::OK)
    {
        return Err(invalid("invalid resource response mode or status"));
    }
    let mut result = HeaderMap::new();
    let mut length = None;
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "content-type"
                | "content-length"
                | "cache-control"
                | "cross-origin-resource-policy"
                | "x-content-type-options"
        ) && !(mcp && name == "mcp-session-id") && !(mobile
            && matches!(
                name.as_str(),
                "referrer-policy" | "x-frame-options" | "location"
            ))
        {
            return Err(invalid("unexpected worker resource response header"));
        }
        if name == "content-length" {
            let size = value
                .parse::<usize>()
                .map_err(|_| invalid("invalid resource response length"))?;
            if size > max || mode == ResourceMode::Sse {
                return Err(invalid("unexpected resource response length"));
            }
            length = Some(size);
        }
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| invalid("invalid resource header name"))?;
        let value =
            HeaderValue::from_str(&value).map_err(|_| invalid("invalid resource header value"))?;
        if result.insert(name, value).is_some() {
            return Err(invalid("duplicate worker resource header"));
        }
    }
    if mode == ResourceMode::Sse
        && !result
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.split(';').next() == Some("text/event-stream"))
    {
        return Err(invalid("invalid SSE media type"));
    }
    Ok(Head {
        status,
        headers: result,
        mode,
        length,
        after_delivery: false,
        asset: None,
    })
}

pub async fn generated_image(
    State(resources): State<Arc<Resources>>,
    request: Request,
) -> Response {
    let authority = request
        .headers()
        .get(header::HOST)
        .map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.parse::<axum::http::uri::Authority>().ok())
        })
        .unwrap_or_else(|| request.uri().authority().cloned());
    let host = authority
        .as_ref()
        .map(|value| value.host().trim_matches(['[', ']']).to_ascii_lowercase())
        .unwrap_or_default();
    let fetch_site = request
        .headers()
        .get("sec-fetch-site")
        .map(|value| value.to_str().unwrap_or("invalid").to_owned());
    let query = request.uri().query().unwrap_or_default().to_owned();
    serve_resource(
        resources,
        ResourceRoute::GeneratedImage,
        ResourceMetadata::Image {
            host,
            fetch_site,
            query,
        },
        request,
    )
    .await
}

fn bridge_authorization(request: &mut Request) -> Option<String> {
    let raw = request.uri().path().strip_prefix("/mcp/")?;
    if raw.is_empty() || raw.contains('/') {
        return None;
    }
    if raw == "codex" {
        if request.headers().get_all(header::AUTHORIZATION).iter().count() != 1 {
            return None;
        }
        let header = request.headers_mut().remove(header::AUTHORIZATION)?;
        let token = header.to_str().ok()?.strip_prefix("Bearer ")?;
        return (!token.is_empty() && !token.contains(char::is_whitespace)).then(|| token.to_owned());
    }
    Some(percent_decode_str(raw).decode_utf8().ok()?.into_owned())
}

pub async fn mcp(State(resources): State<Arc<Resources>>, mut request: Request) -> Response {
    let Some(token) = bridge_authorization(&mut request) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !matches!(*request.method(), Method::GET | Method::POST) {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            "MCP endpoint requires GET or POST",
        )
            .into_response();
    }
    serve_resource(
        resources,
        ResourceRoute::Mcp,
        ResourceMetadata::Mcp { token },
        request,
    )
    .await
}

async fn serve_resource(
    resources: Arc<Resources>,
    route: ResourceRoute,
    metadata: ResourceMetadata,
    request: Request,
) -> Response {
    match exchange(resources, route, metadata, request).await {
        Ok(response) => response,
        Err(status) => status.into_response(),
    }
}

#[derive(Clone, Copy)]
pub struct AfterDelivery {
    pub rid: u64,
    pub epoch: u64,
}

fn uploads(route: ResourceRoute, method: &Method) -> bool {
    matches!(
        route,
        ResourceRoute::Mcp | ResourceRoute::Mobile | ResourceRoute::DesktopControl
    ) && method == Method::POST
}

pub async fn exchange(
    resources: Arc<Resources>,
    route: ResourceRoute,
    metadata: ResourceMetadata,
    request: Request,
) -> Result<Response, StatusCode> {
    let is_head = request.method() == Method::HEAD;
    let post = uploads(route, request.method());
    let request_max = if route.mobile() {
        MOBILE_REQUEST_MAX
    } else {
        REQUEST_MAX
    };
    let oversized = if route.mobile() {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::PAYLOAD_TOO_LARGE
    };
    let epoch = match &metadata {
        ResourceMetadata::Mobile { epoch, .. } => *epoch,
        _ => None,
    };
    if post
        && request
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|value| value > request_max as u64)
    {
        return Err(oversized);
    }

    let Transfer {
        lease,
        upload,
        mut head,
        body,
        terminal,
        monitor_end,
    } = resources.begin(route, request.method(), metadata)?;
    let rid = lease.rid;
    let request_body = request.into_body();
    let send = async {
        if post {
            send_upload(
                &resources,
                rid,
                upload,
                request_body,
                request_max,
                oversized,
            )
            .await?;
        }
        resources.end_request(rid).await
    };
    let head = tokio::select! {
        result = &mut head => result.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??,
        result = send => {
            result?;
            head.await.map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??
        }
    };

    let response_body = if head.after_delivery {
        let mut download = Download {
            lease,
            body,
            terminal,
            left: head.length,
        };
        let mut bytes = Vec::new();
        while let Some(chunk) = download.next().await? {
            bytes.extend_from_slice(&chunk);
        }
        Body::from(bytes)
    } else if head.mode == ResourceMode::Sse {
        let slot = resources
            .sse
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        resources.promote_sse(rid, slot, &terminal)?;
        let download = Download { lease, body, terminal, left: None };
        Body::from_stream(stream::unfold(download, |mut download| async move {
            let bytes = tokio::select! {
                biased;
                event = download.next_sse() => event.ok()??,
                _ = tokio::time::sleep(HEARTBEAT) => Bytes::from_static(b": ping\n\n"),
            };
            Some((Ok::<_, io::Error>(bytes), download))
        }))
    } else if head.length == Some(0)
        || head.status == StatusCode::NO_CONTENT
        || head.status == StatusCode::NOT_MODIFIED
    {
        await_end(terminal).await?;
        Body::empty()
    } else if is_head {
        Body::empty()
    } else {
        tokio::spawn(resources.clone().monitor(rid, monitor_end));
        let download = Download {
            lease,
            body,
            terminal,
            left: head.length,
        };
        Body::from_stream(stream::unfold(Some(download), |state| async {
            let mut download = state?;
            match download.next().await {
                Ok(Some(bytes)) => Some((Ok(bytes), Some(download))),
                Ok(None) => None,
                Err(status) => Some((Err(io::Error::other(status.as_str().to_owned())), None)),
            }
        }))
    };
    let mut response = Response::new(response_body);
    *response.status_mut() = head.status;
    *response.headers_mut() = head.headers;
    if let Some(asset) = head.asset {
        response.extensions_mut().insert(asset);
    }
    if head.after_delivery {
        response.extensions_mut().insert(AfterDelivery {
            rid,
            epoch: epoch.expect("validated mobile epoch"),
        });
    }
    Ok(response)
}

async fn send_upload(
    resources: &Resources,
    rid: u64,
    credit: Arc<Semaphore>,
    body: Body,
    limit: usize,
    oversized: StatusCode,
) -> Result<(), StatusCode> {
    let mut incoming = body.into_data_stream();
    let mut total = 0;
    while let Some(bytes) = timeout(IO_TIMEOUT, incoming.next())
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
    {
        let bytes = bytes.map_err(|_| StatusCode::BAD_REQUEST)?;
        total += bytes.len();
        if total > limit {
            return Err(oversized);
        }
        for chunk in bytes.chunks(CHUNK) {
            timeout(IO_TIMEOUT, credit.acquire())
                .await
                .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
                .forget();
            resources
                .send(HostFrame::ResourceChunk {
                    rid,
                    data: STANDARD.encode(chunk),
                })
                .await?;
        }
    }
    Ok(())
}

struct Download {
    lease: ResourceLease,
    body: mpsc::Receiver<Bytes>,
    terminal: watch::Receiver<Terminal>,
    left: Option<usize>,
}

impl Download {
    async fn next_sse(&mut self) -> Result<Option<Bytes>, StatusCode> {
        loop {
            if let Terminal::Error(status) = *self.terminal.borrow_and_update() {
                return Err(status);
            }
            // ResourceEnd drops the sender. Drain any credited frames before EOF.
            tokio::select! {
                biased;
                Ok(()) = self.terminal.changed() => continue,
                chunk = self.body.recv() => {
                    if let Some(bytes) = chunk {
                        self.lease.shared.consumed(self.lease.rid, true);
                        return Ok(Some(bytes));
                    }
                    return match *self.terminal.borrow() {
                        Terminal::End => Ok(None),
                        Terminal::Error(status) => Err(status),
                        Terminal::Active => Err(StatusCode::SERVICE_UNAVAILABLE),
                    };
                }
            }
        }
    }

    async fn next(&mut self) -> Result<Option<Bytes>, StatusCode> {
        loop {
            if let Terminal::Error(status) = *self.terminal.borrow_and_update() {
                return Err(status);
            }
            tokio::select! {
                biased;
                Ok(()) = self.terminal.changed() => {}
                chunk = timeout(IO_TIMEOUT, self.body.recv()) => {
                    let Some(chunk) = chunk.map_err(|_| StatusCode::GATEWAY_TIMEOUT)? else {
                        return match *self.terminal.borrow() {
                            Terminal::End => Ok(None),
                            Terminal::Error(status) => Err(status),
                            Terminal::Active => Err(StatusCode::SERVICE_UNAVAILABLE),
                        };
                    };
                    let mut final_chunk = false;
                    if let Some(left) = &mut self.left {
                        *left -= chunk.len();
                        final_chunk = *left == 0;
                    }
                    if final_chunk {
                        // Hyper may stop polling once Content-Length is satisfied.
                        // Require End before offering the final bytes.
                        await_end(self.terminal.clone()).await?;
                    }
                    self.lease.shared.consumed(self.lease.rid, !final_chunk);
                    return Ok(Some(chunk));
                }
            }
        }
    }
}

async fn await_end(mut terminal: watch::Receiver<Terminal>) -> Result<(), StatusCode> {
    timeout(IO_TIMEOUT, async {
        loop {
            match *terminal.borrow_and_update() {
                Terminal::End => return Ok(()),
                Terminal::Error(status) => return Err(status),
                Terminal::Active => {}
            }
            terminal
                .changed()
                .await
                .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        }
    })
    .await
    .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> ResourceMetadata {
        ResourceMetadata::Image {
            host: "127.0.0.1".into(),
            fetch_site: None,
            query: String::new(),
        }
    }

    fn image_head(rid: u64, size: usize) -> WorkerFrame {
        WorkerFrame::ResourceHead {
            rid,
            status: 200,
            mode: ResourceMode::Body,
            headers: BTreeMap::from([("content-length".into(), size.to_string())]),
            cookie_headers: Vec::new(),
            after_delivery: false,
            asset: None,
        }
    }

    fn chunk(rid: u64, bytes: &[u8]) -> WorkerFrame {
        WorkerFrame::ResourceChunk {
            rid,
            data: STANDARD.encode(bytes),
        }
    }

    #[tokio::test]
    async fn cancellation_uses_reserved_control_and_ignores_late_frames() {
        let (resources, mut outbound) = Resources::new();
        let transfer = resources
            .begin(ResourceRoute::GeneratedImage, &Method::GET, image())
            .unwrap();
        let rid = transfer.lease.rid;
        assert!(matches!(
            outbound.frames.recv().await,
            Some(HostFrame::ResourceOpen { rid: 1, .. })
        ));
        for _ in 0..CONTROL_QUEUE - 1 {
            resources
                .controls
                .try_send(HostFrame::ResourceCredit { rid, chunks: 1 })
                .unwrap();
        }
        drop(transfer);
        for _ in 0..CONTROL_QUEUE - 1 {
            assert!(matches!(
                outbound.controls.recv().await,
                Some(HostFrame::ResourceCredit { .. })
            ));
        }
        assert!(matches!(
            outbound.controls.recv().await,
            Some(HostFrame::ResourceCancel { rid: 1 })
        ));
        assert_eq!(resources.slots.available_permits(), ACTIVE);
        resources.dispatch(rid, image_head(rid, 0)).unwrap();
        assert!(resources.dispatch(rid + 1, image_head(rid + 1, 0)).is_err());
    }

    #[tokio::test]
    async fn chunks_obey_credit_and_only_consumption_replenishes_it() {
        let (resources, mut outbound) = Resources::new();
        let Transfer {
            lease,
            head,
            body,
            terminal,
            ..
        } = resources
            .begin(ResourceRoute::GeneratedImage, &Method::GET, image())
            .unwrap();
        let rid = lease.rid;
        resources.end_request(rid).await.unwrap();
        resources.dispatch(rid, image_head(rid, 3)).unwrap();
        head.await.unwrap().unwrap();
        resources.dispatch(rid, chunk(rid, b"a")).unwrap();
        resources.dispatch(rid, chunk(rid, b"b")).unwrap();
        assert!(resources.dispatch(rid, chunk(rid, b"c")).is_err());
        let mut download = Download {
            lease,
            body,
            terminal,
            left: Some(3),
        };
        assert_eq!(download.next().await.unwrap().unwrap(), "a");
        assert!(matches!(
            outbound.controls.recv().await,
            Some(HostFrame::ResourceCredit { rid: 1, chunks: 1 })
        ));
        resources.dispatch(rid, chunk(rid, b"c")).unwrap();
        resources
            .dispatch(rid, WorkerFrame::ResourceEnd { rid })
            .unwrap();
        assert_eq!(download.next().await.unwrap().unwrap(), "b");
        assert_eq!(download.next().await.unwrap().unwrap(), "c");
        assert!(download.next().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn length_mismatch_does_not_emit_a_clean_body_end() {
        for length in [1, 3] {
            let (resources, _outbound) = Resources::new();
            let Transfer {
                lease,
                head,
                body,
                terminal,
                ..
            } = resources
                .begin(ResourceRoute::GeneratedImage, &Method::GET, image())
                .unwrap();
            let rid = lease.rid;
            resources.end_request(rid).await.unwrap();
            resources.dispatch(rid, image_head(rid, length)).unwrap();
            head.await.unwrap().unwrap();
            resources.dispatch(rid, chunk(rid, b"ab")).unwrap();
            resources
                .dispatch(rid, WorkerFrame::ResourceEnd { rid })
                .unwrap();
            let mut download = Download {
                lease,
                body,
                terminal,
                left: Some(length),
            };
            assert_eq!(download.next().await.unwrap_err(), StatusCode::BAD_GATEWAY);
        }
    }

    #[test]
    fn codex_bridge_requires_one_authorization_and_strips_it_before_forwarding() {
        for (headers, expected) in [
            (vec![], None),
            (vec!["Basic fixture"], None),
            (vec!["Bearer first", "Bearer second"], None),
            (vec!["Bearer fixture"], Some("fixture")),
        ] {
            let mut req = Request::post("/mcp/codex");
            for h in headers {
                req = req.header(header::AUTHORIZATION, h);
            }
            let mut req = req.body(Body::empty()).unwrap();
            assert_eq!(bridge_authorization(&mut req).as_deref(), expected);
            if expected.is_some() {
                assert!(!req.headers().contains_key(header::AUTHORIZATION));
            }
        }
        let mut other = Request::post("/mcp/synthetic").body(Body::empty()).unwrap();
        assert_eq!(bridge_authorization(&mut other).as_deref(), Some("synthetic"));
    }

    async fn start_mcp(
        resources: &Arc<Resources>,
        outbound: &mut Outgoing,
        method: Method,
    ) -> (u64, tokio::task::JoinHandle<Result<Response, StatusCode>>) {
        let host = resources.clone();
        let get = method == Method::GET;
        let request = Request::builder().uri("/mcp/codex").method(method)
            .body(Body::empty()).unwrap();
        let exchange = tokio::spawn(exchange(host, ResourceRoute::Mcp,
            ResourceMetadata::Mcp { token: "fixture".into() }, request));
        let Some(HostFrame::ResourceOpen { rid, .. }) = outbound.frames.recv().await else {
            panic!("expected resource.open");
        };
        assert!(matches!(outbound.frames.recv().await, Some(HostFrame::ResourceEnd { .. })));
        assert!(matches!(outbound.frames.recv().await, Some(HostFrame::ResourceCredit { .. })));
        let mut headers = BTreeMap::from([("mcp-session-id".into(), "session".into())]);
        if get {
            headers.insert("content-type".into(), "text/event-stream".into());
        } else {
            headers.insert("content-length".into(), "0".into());
        }
        resources.dispatch(rid, WorkerFrame::ResourceHead {
            rid, status: 200, headers,
            mode: if get { ResourceMode::Sse } else { ResourceMode::Body },
            cookie_headers: vec![], after_delivery: false, asset: None,
        }).unwrap();
        if !get {
            resources.dispatch(rid, WorkerFrame::ResourceEnd { rid }).unwrap();
        }
        (rid, exchange)
    }

    async fn open_mcp(
        resources: &Arc<Resources>,
        outbound: &mut Outgoing,
        method: Method,
    ) -> (u64, Result<Response, StatusCode>) {
        let (rid, exchange) = start_mcp(resources, outbound, method).await;
        (rid, exchange.await.unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn sse_end_reclaims_full_pool_slot_before_poll_and_preserves_buffered_frames() {
        let (resources, mut outbound) = Resources::new();
        let mut held = Vec::new();
        for _ in 1..SSE_STREAMS {
            let (_, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
            held.push(response.unwrap());
        }
        let (rid, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
        let mut stream = response.unwrap().into_body().into_data_stream();
        assert_eq!(resources.sse.available_permits(), 0);
        resources.dispatch(rid, chunk(rid, b"first")).unwrap();
        resources.dispatch(rid, chunk(rid, b"second")).unwrap();
        resources.dispatch(rid, WorkerFrame::ResourceEnd { rid }).unwrap();

        // Keep the stalled body alive and unpolled until its slot has been reused.
        assert_eq!((resources.active(rid), resources.sse.available_permits()), (false, 1));
        let (next, replacement) = open_mcp(&resources, &mut outbound, Method::GET).await;
        let replacement = replacement.unwrap();
        assert_eq!(resources.sse.available_permits(), 0);
        assert_eq!(stream.next().await.unwrap().unwrap(), "first");
        assert_eq!(stream.next().await.unwrap().unwrap(), "second");
        assert!(stream.next().await.is_none());
        assert!(resources.active(next));
        assert!(outbound.controls.try_recv().is_err());
        drop(replacement);
        drop(held);
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
    }

    #[tokio::test(start_paused = true)]
    async fn sse_error_reclaims_unpolled_response_without_cancellation() {
        let (resources, mut outbound) = Resources::new();
        let (rid, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
        let response = response.unwrap();
        resources.dispatch(rid, WorkerFrame::ResourceError {
            rid, category: ResourceError::Unavailable,
        }).unwrap();
        assert!(!resources.active(rid));
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
        assert!(response.into_body().into_data_stream().next().await.is_none());
        assert!(outbound.controls.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn sse_end_before_promotion_preserves_head_and_drains_buffer() {
        let (resources, mut outbound) = Resources::new();
        // On this single-thread runtime the exchange cannot resume until we yield.
        let (rid, exchange) = start_mcp(&resources, &mut outbound, Method::GET).await;
        assert_eq!(resources.slots.available_permits(), ACTIVE - 1);
        resources.dispatch(rid, chunk(rid, b"last")).unwrap();
        resources.dispatch(rid, WorkerFrame::ResourceEnd { rid }).unwrap();
        let response = exchange.await.unwrap().unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!resources.active(rid));
        assert_eq!(resources.slots.available_permits(), ACTIVE);
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
        let mut stream = response.into_body().into_data_stream();
        assert_eq!(stream.next().await.unwrap().unwrap(), "last");
        assert!(stream.next().await.is_none());
        assert!(outbound.controls.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn sse_error_before_promotion_keeps_worker_status_and_releases_slots() {
        let (resources, mut outbound) = Resources::new();
        let (rid, exchange) = start_mcp(&resources, &mut outbound, Method::GET).await;
        resources.dispatch(rid, WorkerFrame::ResourceError {
            rid, category: ResourceError::BadRequest,
        }).unwrap();
        assert!(!resources.active(rid));
        assert_eq!(resources.slots.available_permits(), ACTIVE);
        assert_eq!(exchange.await.unwrap().unwrap_err(), StatusCode::BAD_REQUEST);
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
        assert!(outbound.controls.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn sse_heartbeats_do_not_consume_credit_or_time_out_and_end_drains_frames() {
        let (resources, mut outbound) = Resources::new();
        let (rid, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
        let response = response.unwrap();
        assert_eq!(response.headers()["mcp-session-id"], "session");
        let mut stream = response.into_body().into_data_stream();
        let start = Instant::now();
        for _ in 0..2 {
            assert_eq!(stream.next().await.unwrap().unwrap(), ": ping\n\n");
        }
        assert_eq!(start.elapsed(), Duration::from_secs(30));
        assert!(outbound.controls.try_recv().is_err());
        resources.dispatch(rid, chunk(rid, b"one")).unwrap();
        resources.dispatch(rid, chunk(rid, b"two")).unwrap();
        assert!(resources.dispatch(rid, chunk(rid, b"over credit")).is_err());
        assert_eq!(stream.next().await.unwrap().unwrap(), "one");
        assert!(matches!(outbound.controls.try_recv(), Ok(HostFrame::ResourceCredit { chunks: 1, .. })));
        resources.dispatch(rid, chunk(rid, b"three")).unwrap();
        resources.dispatch(rid, WorkerFrame::ResourceEnd { rid }).unwrap();
        assert_eq!(stream.next().await.unwrap().unwrap(), "two");
        assert_eq!(stream.next().await.unwrap().unwrap(), "three");
        assert!(stream.next().await.is_none());
        assert!(!resources.active(rid));
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
        assert!(outbound.controls.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn full_sse_pool_rejects_only_excess_get_and_reclaims_every_slot() {
        let (resources, mut outbound) = Resources::new();
        let mut streams = Vec::new();
        for _ in 0..SSE_STREAMS {
            let (rid, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
            streams.push((rid, response.unwrap()));
        }
        assert_eq!(resources.slots.available_permits(), ACTIVE);
        assert_eq!(resources.sse.available_permits(), 0);
        let (rejected, response) = open_mcp(&resources, &mut outbound, Method::GET).await;
        assert_eq!(response.unwrap_err(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(matches!(outbound.controls.try_recv(), Ok(HostFrame::ResourceCancel { rid }) if rid == rejected));
        let (_, post) = open_mcp(&resources, &mut outbound, Method::POST).await;
        assert_eq!(post.unwrap().headers()["mcp-session-id"], "session");
        let regular: Vec<_> = (0..ACTIVE).map(|_| {
            resources.begin(ResourceRoute::GeneratedImage, &Method::GET, image()).unwrap()
        }).collect();
        for (rid, response) in streams {
            drop(response);
            assert!(!resources.active(rid));
            assert!(matches!(outbound.controls.try_recv(), Ok(HostFrame::ResourceCancel { rid: id }) if id == rid));
        }
        drop(regular);
        assert_eq!(resources.sse.available_permits(), SSE_STREAMS);
        assert_eq!(resources.slots.available_permits(), ACTIVE);
        assert!(resources.peers.lock().unwrap().live.is_empty());
    }

    #[tokio::test]
    async fn upload_overflow_never_sends_request_end() {
        let (resources, mut outbound) = Resources::new();
        let request = Request::post("/mcp/synthetic")
            .body(Body::from(vec![0; REQUEST_MAX + 1]))
            .unwrap();
        assert_eq!(
            exchange(
                resources,
                ResourceRoute::Mcp,
                ResourceMetadata::Mcp {
                    token: "synthetic".into()
                },
                request
            )
            .await
            .unwrap_err(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert!(matches!(
            outbound.frames.try_recv(),
            Ok(HostFrame::ResourceOpen { .. })
        ));
        assert!(outbound.frames.try_recv().is_err());
        assert!(matches!(
            outbound.controls.try_recv(),
            Ok(HostFrame::ResourceCancel { .. })
        ));
    }
}
