//! Credit-controlled bridge between the inherited pipe and scoped resources.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::sync::{Semaphore, broadcast, watch};
pub(crate) mod files;
pub(crate) use files::{allow_attachment, local_name, ordinary_image, read_file as bounded_read, import_bytes, import_local, owns, path_for};
pub(super) use files::{key, owner_dir, probe};
const MAX_IMAGE: usize = 32 * 1024 * 1024;

#[derive(Default)]
pub(super) struct State {
    pending: Mutex<HashMap<u64, Request>>,
    uploads: Mutex<HashMap<PathBuf, (String, i64)>>,
    buffered: std::sync::atomic::AtomicUsize,
}
#[cfg(test)]
impl State {
    pub(super) fn pending_count(&self) -> usize {
        self.pending.lock().unwrap().len()
    }
}

struct Request {
    head: Value,
    body: Vec<u8>,
    credits: Arc<Semaphore>,
    task: Option<tokio::task::AbortHandle>,
    delivered: Option<tokio::sync::oneshot::Sender<bool>>,
}

pub(crate) struct SseStream {
    pub events: broadcast::Receiver<Vec<u8>>,
    pub closed: watch::Receiver<()>,
    pub catch_up: &'static [u8],
}

impl SseStream {
    async fn forward(&mut self, core: &Core, rid: u64, credits: &Semaphore) -> Result<(), RpcError> {
        let forward = async {
            loop {
                let event = match self.events.recv().await {
                    Ok(bytes) => bytes,
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        // One invalidation covers the entire backlog up to this point.
                        self.events = self.events.resubscribe();
                        self.catch_up.to_vec()
                    }
                };
                credits.acquire().await.map_err(|_| RpcError::internal("Stream closed"))?.forget();
                core.emit_wait(json!({"kind":"resource.responseChunk","rid":rid,
                    "data":STANDARD.encode(event)}), false).await?;
            }
        };
        // A slow client may never return credit. Guard drop must still end the task.
        tokio::select! {
            biased;
            _ = self.closed.changed() => Ok(()),
            result = forward => result,
        }
    }
}

pub(crate) struct Response {
    pub status: u16,
    pub headers: Value,
    pub body: Vec<u8>,
    pub cookies: Vec<String>,
    pub asset: Option<String>,
    pub sse: Option<SseStream>,
    pub after: Option<Value>,
}
impl Response {
    pub fn new(status: u16, media: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            body,
            headers: json!({"content-type":media}),
            cookies: vec![],
            asset: None,
            sse: None,
            after: None,
        }
    }
    pub fn json(status: u16, value: Value) -> Self {
        Self::new(
            status,
            "application/json; charset=utf-8",
            value.to_string().into_bytes(),
        )
    }
    pub fn text(status: u16, message: &str) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            message.as_bytes().to_vec(),
        )
    }
    pub fn sse(stream: SseStream) -> Self {
        Self {
            sse: Some(stream),
            ..Self::new(200, "text/event-stream", vec![])
        }
    }
}

fn remove(core: &Core, requests: &mut HashMap<u64, Request>, rid: u64) {
    if let Some(mut r) = requests.remove(&rid) {
        core.resources
            .buffered
            .fetch_sub(r.body.len(), Ordering::AcqRel);
        if let Some(t) = r.task.take() {
            t.abort();
        }
    }
}
pub(super) fn incoming(core: &Core, mut f: Value) {
    let Some(rid) = f["rid"].as_u64() else {
        return;
    };
    let mut requests = core.resources.pending.lock().unwrap();
    let fail = |category: &str| {
        let _ = core.emit(json!({"kind":"resource.error","rid":rid,"category":category}));
    };
    let kind = f["kind"].as_str().unwrap_or("");
    if kind == "resource.open" {
        if requests.len() >= 64 || requests.contains_key(&rid) {
            fail("unavailable");
            return;
        }
        let upload = f["method"] == "POST"
            && matches!(
                f["route"].as_str(),
                Some("mobile" | "desktopControl" | "mcp")
            );
        requests.insert(
            rid,
            Request {
                head: f,
                body: vec![],
                credits: Arc::new(Semaphore::new(0)),
                task: None,
                delivered: None,
            },
        );
        if upload {
            let _ = core.emit(json!({"kind":"resource.credit","rid":rid,"chunks":2}));
        }
        return;
    }
    let Some(r) = requests.get_mut(&rid) else {
        return;
    };
    match kind {
        "resource.cancel" => remove(core, &mut requests, rid),
        "resource.credit" => {
            if let Some(n) = f["chunks"].as_u64().filter(|n| (1..=2).contains(n)) {
                r.credits.add_permits(n as usize);
            }
        }
        "resource.delivered" => {
            if r.head["metadata"]["epoch"] == f["epoch"] {
                if let Some(tx) = r.delivered.take() {
                    let _ = tx.send(f["delivered"] == true);
                }
            }
        }
        "resource.requestChunk" if r.task.is_none() => {
            let Ok(chunk) = STANDARD.decode(f["data"].take().as_str().unwrap_or("")) else {
                remove(core, &mut requests, rid);
                fail("badRequest");
                return;
            };
            let limit = if r.head["route"] == "mcp" {
                MAX_IMAGE
            } else {
                4096
            };
            if chunk.is_empty()
                || chunk.len() > crate::pipe::CHUNK
                || r.body.len() + chunk.len() > limit
                || core.resources.buffered.load(Ordering::Acquire) + chunk.len() > MAX_IMAGE * 2
            {
                remove(core, &mut requests, rid);
                fail("tooLarge");
                return;
            }
            core.resources
                .buffered
                .fetch_add(chunk.len(), Ordering::AcqRel);
            r.body.extend_from_slice(&chunk);
            let _ = core.emit(json!({"kind":"resource.credit","rid":rid,"chunks":1}));
        }
        "resource.requestEnd" if r.task.is_none() => {
            let (tx, rx) = tokio::sync::oneshot::channel();
            r.delivered = Some(tx);
            let head = r.head.clone();
            let body = std::mem::take(&mut r.body);
            let credits = r.credits.clone();
            let core = core.clone();
            let meter = Meter(core.resources.clone(), body.len());
            r.task = Some(
                tokio::spawn(async move {
                    let _meter = meter;
                    let rid = head["rid"].as_u64().unwrap();
                    let method = head["method"].as_str().unwrap_or("");
                    let meta = &head["metadata"];
                    let response = match head["route"].as_str() {
                        Some("generatedImage") => image(&core, method, meta, false),
                        Some("mcp") => {
                            chat::external::mcp(
                                &core,
                                meta["token"].as_str().unwrap_or(""),
                                method,
                                &body,
                            )
                            .await
                        }
                        Some(route @ ("mobile" | "desktopControl" | "mobileWs")) => {
                            mobile::handle(&core, route, method, meta, &body).await
                        }
                        _ => Response::text(404, "Unknown resource"),
                    };
                    if transmit(&core, rid, response, credits, rx).await.is_err() {
                        let _ = core.emit(
                            json!({"kind":"resource.error","rid":rid,"category":"unavailable"}),
                        );
                    }
                    core.resources.pending.lock().unwrap().remove(&rid);
                })
                .abort_handle(),
            );
        }
        _ => {}
    }
}
struct Meter(Arc<State>, usize);
impl Drop for Meter {
    fn drop(&mut self) {
        self.0.buffered.fetch_sub(self.1, Ordering::AcqRel);
    }
}
async fn transmit(
    core: &Core,
    rid: u64,
    mut response: Response,
    credits: Arc<Semaphore>,
    delivered: tokio::sync::oneshot::Receiver<bool>,
) -> Result<(), RpcError> {
    let wait = Duration::from_secs(30);
    if response.sse.is_none() {
        response.headers["content-length"] = json!(response.body.len().to_string());
    }
    core.emit_wait(
        json!({"kind":"resource.head","rid":rid,"status":response.status,"headers":response.headers,
        "mode":if response.sse.is_some(){"sse"}else{"body"},"cookieHeaders":response.cookies,
        "asset":response.asset,"afterDelivery":response.after.is_some()}),
    false).await?;
    if let Some(mut stream) = response.sse {
        stream.forward(core, rid, &credits).await?;
        return core.emit_wait(json!({"kind":"resource.end","rid":rid}), true).await;
    }
    for chunk in response.body.chunks(crate::pipe::CHUNK) {
        tokio::time::timeout(wait, credits.acquire())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| RpcError::internal("Download stalled"))?
            .forget();
        core.emit_wait(
            json!({"kind":"resource.responseChunk","rid":rid,"data":STANDARD.encode(chunk)}),
        false).await?;
    }
    core.emit_wait(json!({"kind":"resource.end","rid":rid}),false).await?;
    if let Some(action) = response.after {
        if matches!(tokio::time::timeout(wait, delivered).await, Ok(Ok(true))) {
            mobile::after_delivery(core, action).await;
        }
    }
    Ok(())
}

pub(super) fn image(core: &Core, method: &str, meta: &Value, remote: bool) -> Response {
    let mut reply = if method != "GET"
        || !remote
            && !matches!(
                meta["host"].as_str(),
                Some("localhost" | "127.0.0.1" | "::1")
            )
        || !meta["fetchSite"].is_null() && meta["fetchSite"] != "same-origin"
    {
        Response::text(403, "图片读取被拒绝")
    } else {
        let mut params = json!({});
        for (k, v) in meta["query"]
            .as_str()
            .unwrap_or("")
            .split('&')
            .filter_map(|s| s.split_once('='))
        {
            let value = percent_encoding::percent_decode_str(v).decode_utf8_lossy();
            params[k] = if k == "publicSeq" {
                json!(value.parse::<i64>().unwrap_or(-1))
            } else {
                json!(value)
            };
        }
        match files::generated(core, &params) {
            Ok((info, data)) => Response::new(200, info["mediaType"].as_str().unwrap(), data),
            Err(_) => Response::text(404, "图片不存在或不属于当前视图"),
        }
    };
    reply.headers["cross-origin-resource-policy"] = json!("same-origin");
    reply.headers["x-content-type-options"] = json!("nosniff");
    reply.headers["cache-control"] = json!("private, no-store");
    reply
}

pub(super) async fn rpc(core: &Core, device: Option<&str>, method: &str, p: &Value) -> RpcResult {
    let core = core.clone();
    let device = device.map(str::to_string);
    let method = method.to_string();
    let p = p.clone();
    tokio::task::spawn_blocking(move || files::handle(&core, device.as_deref(), &method, &p))
        .await
        .map_err(|_| RpcError::internal("Resource worker stopped"))?
}
