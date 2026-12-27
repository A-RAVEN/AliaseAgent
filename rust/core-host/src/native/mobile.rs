//! Paired devices renew against the same origin and the same hashed credential
//! store. Only the host may open the public listener or upgrade a WebSocket.
use super::*;
use resources::Response;
use tokio::sync::oneshot;
mod auth;
mod diagnostics;
mod tunnel;
use auth::{Credentials, digest, save, secret};

#[derive(Default)]
pub(super) struct State {
    inner: Mutex<Gateway>,
    #[cfg(feature = "mobile-fixture")]
    pub(super) writes: Mutex<[u64; 3]>,
    changes: tokio::sync::Mutex<()>,
    probing: tokio::sync::Mutex<()>,
    stopping: AtomicBool,
}
#[derive(Default)]
struct Gateway {
    trace: diagnostics::Trace,
    auth: Credentials,
    epoch: u64,
    options: Value,
    enabled: bool,
    status: String,
    challenge: String,
    listener: Option<oneshot::Sender<Option<u16>>>,
    supervisor: Option<tokio::task::JoinHandle<()>>,
    lost: Arc<Notify>,
    cancel: Arc<Notify>,
    release_ack: Option<oneshot::Sender<()>>,
}
impl Gateway {
    fn status(&self) -> Value {
        let mut options = self.options.clone();
        if let Some(o) = options.as_object_mut() {
            o.remove("verifiedDigest");
        }
        json!({"invitationExpiresAt":self.auth.invitation_expiry(),"phase":if self.enabled { self.trace.phase } else {"disabled"},"addressChanged":self.trace.changed,"enabled":self.enabled,"state":self.status,"origin":self.auth.origin,"options":options,"devices":self.auth.list()})
    }
}
impl State {
    #[cfg(feature = "mobile-fixture")]
    pub(super) fn expire_session(&self, hash: &str) -> bool {
        self.inner.lock().unwrap().auth.expire_session(hash)
    }
    pub(super) fn mobile_ping(&self) {
        let mut g = self.inner.lock().unwrap();
        g.trace.pings += 1;
        g.trace.ping_at = Some(now_ms());
    }
    pub(super) fn consume(&self, id: u64, token: &str) -> Option<String> {
        self.inner.lock().unwrap().auth.consume(id, token)
    }
    pub(super) fn valid(&self, hash: &str) -> bool {
        self.device(hash).is_some()
    }
    pub(super) fn device(&self, hash: &str) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .auth
            .authorize(hash)
            .map(str::to_owned)
    }
    #[cfg(test)]
    pub(super) fn grant_test_session(&self, root: &Path) -> String {
        let mut g = self.inner.lock().unwrap();
        if !g.auth.devices.is_object() {
            g.auth.devices = json!({});
        }
        g.auth.bind(Some("https://phone.invalid".into()));
        let url = g.auth.open().unwrap()["url"].as_str().unwrap().to_owned();
        let code = url.rsplit('#').next().unwrap();
        let file = root.join("mobile-access").join("devices.json");
        let (session, _) = g.auth.exchange(&file, code, "test-phone").unwrap();
        digest(&session)
    }
}
fn folder(core: &Core) -> PathBuf {
    core.root.join("mobile-access")
}
pub(super) fn incoming(core: &Core, frame: Value) {
    let mut g = core.mobile.inner.lock().unwrap();
    if frame["epoch"] != g.epoch {
        return;
    }
    match frame["kind"].as_str() {
        Some("mobile.listenerResult") if frame["opId"] == g.epoch * 2 => {
            if let Some(tx) = g.listener.take() {
                let _ = tx.send(frame["port"].as_u64().and_then(|p| u16::try_from(p).ok()));
            }
        }
        Some("mobile.listenerResult") if frame["opId"] == g.epoch * 2 + 1 => {
            if let Some(tx) = g.release_ack.take() {
                let _ = tx.send(());
            }
        }
        Some("mobile.listenerLost") => {
            g.auth.bind(None);
            g.lost.notify_one();
        }
        Some("mobile.releasePermit") => {
            if let Some(id) = frame["connId"].as_u64() {
                g.auth.tickets.remove(&id);
            }
        }
        _ => {}
    }
}
fn expire(core: &Core, code: u16, reason: &str) {
    let mut peers = core.peers.lock().unwrap();
    peers.retain(|id, p| {
        if p.device.as_deref().is_some_and(|h| !core.mobile.valid(h)) {
            let _ = core.emit(json!({"kind":"close","id":id,"code":code,"reason":reason}));
            false
        } else {
            true
        }
    });
}
fn load(path: &Path) -> RpcResult {
    if !path.try_exists()? {
        return Ok(json!({}));
    }
    if !path.symlink_metadata()?.is_file() {
        return Err(RpcError::invalid("移动访问文件无效"));
    }
    let v: Value = serde_json::from_slice(&fs::read(path)?)?;
    if !v.is_object() {
        return Err(RpcError::invalid("移动访问文件无效"));
    }
    Ok(v)
}
pub(super) fn restore(core: &Core) {
    let root = folder(core);
    let setup = (|| -> Result<_, RpcError> {
        let config = load(&root.join("settings.json"))?;
        let mut options = tunnel::options(&config)?;
        if let Some(hash) = config.get("verifiedDigest") {
            if options["executable"] == ""
                || !hash
                    .as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(RpcError::invalid("无效的 cpolar 文件摘要"));
            }
            options["verifiedDigest"] = hash.clone();
        }
        let devices = load(&root.join("devices.json"))?;
        Ok((
            devices,
            options,
            config["enabled"] == true
                && (core.profile != "test" || cfg!(feature = "mobile-fixture")),
        ))
    })();
    let mut g = core.mobile.inner.lock().unwrap();
    match setup {
        Ok((devices, options, enabled)) => {
            g.auth.devices = devices;
            g.options = options;
            g.enabled = enabled;
            g.status = if enabled {
                "正在启动移动访问"
            } else {
                "已关闭"
            }
            .into();
            if enabled {
                g.supervisor = Some(tokio::spawn(tunnel::run(core.clone())));
            }
        }
        Err(e) => {
            g.status = "无法恢复移动访问，请在桌面检查设置".into();
            eprintln!("[rust-worker] mobile restore: {e}");
        }
    }
    let weak = Arc::downgrade(&core.mobile);
    let peers = Arc::downgrade(&core.peers);
    let tx = core.tx.downgrade();
    let output = core.output.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let (Some(m), Some(p), Some(tx)) = (weak.upgrade(), peers.upgrade(), tx.upgrade())
            else {
                break;
            };
            p.lock().unwrap().retain(|id, peer| {
                if peer.device.as_deref().is_some_and(|h| !m.valid(h)) {
                    !output.expire(&tx,*id)
                } else {
                    true
                }
            });
        }
    });
}
async fn release(core: &Core) {
    let task = {
        let mut g = core.mobile.inner.lock().unwrap();
        if g.enabled {
            g.emit_event(core,"stopRequested",json!({"by":if core.mobile.stopping.load(Ordering::Acquire){"shutdown"}else{"control"}}));
        }
        g.enabled = false;
        g.auth.bind(None);
        g.listener.take();
        g.lost.notify_one();
        g.cancel.notify_one();
        if core.mobile.stopping.load(Ordering::Acquire) {
            g.release_ack.take();
        }
        g.supervisor.take()
    };
    if let Some(task) = task {
        let _ = task.await;
    }
    expire(core, 4001, "renew");
}
pub(super) async fn stop(core: &Core) {
    core.mobile.stopping.store(true, Ordering::Release);
    let _guard = core.mobile.changes.lock().await;
    release(core).await;
}
async fn change(core: &Core, enabled: bool, options: Value, auth: Option<&str>) -> RpcResult {
    let _guard = core.mobile.changes.lock().await;
    if core.mobile.stopping.load(Ordering::Acquire) || auth.is_some_and(|h| !core.mobile.valid(h)) {
        return Err(RpcError::invalid("移动访问已失效"));
    }
    if enabled && core.profile == "test" && !cfg!(feature = "mobile-fixture") {
        return Err(RpcError::invalid("测试环境不能连接真实 cpolar 账号"));
    }
    let mut config = options.clone();
    config["enabled"] = json!(enabled);
    save(&folder(core).join("settings.json"), &config)?;
    release(core).await;
    let mut g = core.mobile.inner.lock().unwrap();
    g.enabled = enabled;
    g.options = options;
    g.status = if enabled {
        "正在启动移动访问"
    } else {
        "已关闭"
    }
    .into();
    if enabled {
        g.supervisor = Some(tokio::spawn(tunnel::run(core.clone())));
    }
    Ok(g.status())
}
pub(super) async fn after_delivery(core: &Core, action: Value) {
    let Some(auth) = action["auth"].as_str().map(str::to_string) else {
        return;
    };
    let c = core.clone();
    tokio::spawn(async move {
        if let Err(e) = change(
            &c,
            action["enabled"] == true,
            action["options"].clone(),
            Some(&auth),
        )
        .await
        {
            eprintln!("[rust-worker] mobile update failed: {e}");
        }
    });
}
async fn control(
    core: &Core,
    path: &str,
    body: &[u8],
    auth: Option<&str>,
) -> Result<Response, RpcError> {
    let mut p: Value = serde_json::from_slice(body)?;
    if !p.is_object() {
        return Err(RpcError::invalid("请检查移动访问设置"));
    }
    if auth.is_some_and(|s| !core.mobile.valid(s)) {
        return Ok(Response::text(401, ""));
    }
    let value = match path {
        "/mobile-control/status" => {
            let g = core.mobile.inner.lock().unwrap();
            let mut v = g.status();
            if auth.is_none() {
                v["diagnostics"] = g.diagnostics(core);
            }
            v
        }
        "/mobile-control/probe" if auth.is_none() => tunnel::probe(core).await?,
        "/mobile-control/pair" => {
            let mut g = core.mobile.inner.lock().unwrap();
            if g.trace.phase != "ready" {
                return Err(RpcError::invalid("入口正在恢复，请等待验证成功"));
            }
            g.auth.open()?
        }
        "/mobile-control/revoke" => {
            let id = p["id"]
                .as_str()
                .ok_or_else(|| RpcError::invalid("需要设备 ID"))?;
            core.mobile
                .inner
                .lock()
                .unwrap()
                .auth
                .revoke(&folder(core).join("devices.json"), id)?;
            expire(core, 4003, "revoked");
            core.mobile.inner.lock().unwrap().status()
        }
        "/mobile-control/enable" | "/mobile-control/disable" => {
            let enabled = path.ends_with("/enable");
            let current = core.mobile.inner.lock().unwrap().options.clone();
            if enabled && core.profile == "test" && !cfg!(feature = "mobile-fixture") {
                return Err(RpcError::invalid("测试环境不能连接真实 cpolar 账号"));
            }
            if auth.is_some() && p.get("executable").is_none() {
                p["executable"] = current["executable"].clone();
            }
            let mut options = if enabled {
                tunnel::options(&p)?
            } else {
                current.clone()
            };
            if let Some(hash) = auth {
                if enabled {
                    tunnel::verify_remote(&current, &mut options)?;
                }
                let mut state = core.mobile.inner.lock().unwrap().status();
                state["state"] = if enabled {
                    json!("正在应用新的入口设置")
                } else {
                    json!("正在关闭远程访问")
                };
                if !enabled {
                    state["enabled"] = json!(false);
                    state["origin"] = Value::Null;
                }
                let mut reply = Response::json(202, state);
                reply.after = Some(json!({"auth":hash,"options":options,"enabled":enabled}));
                return Ok(reply);
            }
            change(core, enabled, options, None).await?
        }
        _ => return Ok(Response::text(404, "")),
    };
    Ok(Response::json(200, value))
}
fn header<'a>(meta: &'a Value, name: &str) -> Option<&'a str> {
    let mut items = meta["headers"]
        .as_array()?
        .iter()
        .filter(|h| h[0].as_str().is_some_and(|s| s.eq_ignore_ascii_case(name)));
    let value = items.next()?[1].as_str()?;
    items.next().is_none().then_some(value)
}
fn cookie<'a>(meta: &'a Value, name: &str) -> Option<&'a str> {
    header(meta, "cookie")?
        .split(';')
        .filter_map(|s| s.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
}
pub(super) async fn handle(
    core: &Core,
    route: &str,
    method: &str,
    meta: &Value,
    body: &[u8],
) -> Response {
    let mut response = handle_inner(core, route, method, meta, body)
        .await
        .unwrap_or_else(|e| {
            let message = if e.code == -32602 {
                e.message
            } else {
                "请检查移动访问设置".into()
            };
            Response::json(400, json!({"error":message}))
        });
    response.headers["cache-control"] = json!("no-store");
    if route != "desktopControl" {
        response.headers["referrer-policy"] = json!("no-referrer");
        response.headers["x-content-type-options"] = json!("nosniff");
        response.headers["x-frame-options"] = json!("DENY");
    }
    response
}
async fn handle_inner(
    core: &Core,
    route: &str,
    method: &str,
    meta: &Value,
    body: &[u8],
) -> Result<Response, RpcError> {
    let forbidden = || Ok(Response::text(403, ""));
    let host = header(meta, "host").unwrap_or("");
    let origin = header(meta, "origin").unwrap_or("");
    let path = meta["path"].as_str().unwrap_or("");
    if route == "desktopControl" {
        if method != "POST"
            || !(host == format!("127.0.0.1:{}", core.port)
                || host == format!("localhost:{}", core.port))
            || origin != format!("http://{host}")
        {
            return forbidden();
        }
        return control(core, path, body, None).await;
    }
    let hash = digest(cookie(meta, "__Host-aa_session").unwrap_or(""));
    {
        let mut g = core.mobile.inner.lock().unwrap();
        if meta["epoch"] != g.epoch || !g.enabled {
            return forbidden();
        }
        if path == "/mobile-health" && method == "GET" {
            return Ok(Response::text(200, &g.challenge));
        }
        let expected = format!("https://{host}");
        if g.auth.origin.as_deref() != Some(&expected) {
            return forbidden();
        }
        if path == "/pair" && method == "GET" {
            return Ok(Response::new(
                200,
                "text/html; charset=utf-8",
                include_bytes!("mobile/pair.html").to_vec(),
            ));
        }
        let valid = g.auth.authorize(&hash).is_some();
        if method == "POST" && matches!(path, "/pair/renew" | "/pair/exchange") {
            if origin != expected {
                return forbidden();
            }
            if path == "/pair/renew" {
                g.trace.renewal_attempt = Some(now_ms());
            }
            if path == "/pair/renew" && valid {
                return Ok(Response::text(204, ""));
            }
            if path == "/pair/exchange" && g.trace.phase != "ready" {
                return Ok(Response::text(503, ""));
            }
            let file = folder(core).join("devices.json");
            let grant = if path == "/pair/exchange" {
                match g.auth.exchange_checked(
                    &file,
                    std::str::from_utf8(body).unwrap_or(""),
                    header(meta, "user-agent").unwrap_or(""),
                ) {
                    Ok(value) => value,
                    Err(_) => return Ok(Response::text(503, "exchange_unavailable")),
                }
            } else {
                match g.auth.renew_checked(&file,cookie(meta,"__Host-aa_device").unwrap_or("")) {
                    Ok(Some(grant)) => {
                        g.trace.renewal = Some(now_ms());
                        Some(grant)
                    }
                    Ok(None) => return Ok(Response::text(401, "pairing_required")),
                    Err(_) => return Ok(Response::text(503, "renewal_unavailable")),
                }
            };
            let Some((session, device)) = grant else {
                return Ok(Response::text(401, "pairing_required"));
            };
            let mut r = Response::text(204, "");
            r.cookies.push(format!("__Host-aa_session={session}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=1800"));
            if let Some(device) = device {
                r.cookies.push(format!("__Host-aa_device={device}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=7776000"));
            }
            return Ok(r);
        }
        if !valid {
            if path == "/" && method == "GET" {
                let mut r = Response::text(303, "");
                r.headers["location"] = json!("/pair");
                return Ok(r);
            }
            return Ok(Response::text(401, ""));
        }
        if route == "mobileWs" {
            if path != "/ws" || origin != expected {
                return forbidden();
            }
            let Some(permit) = meta["connId"]
                .as_u64()
                .and_then(|id| g.auth.permit(id, &hash))
            else {
                return Ok(Response::text(401, ""));
            };
            return Ok(Response::json(200, json!({"permit":permit})));
        }
        if path.starts_with("/mobile-control/") && (origin != expected || method != "POST") {
            return forbidden();
        }
    }
    if path.starts_with("/mobile-control/") {
        return control(core, path, body, Some(&hash)).await;
    }
    if matches!(method, "GET" | "HEAD") {
        if path == "/generated-image" {
            return Ok(resources::image(
                core,
                method,
                &json!({"query":meta["query"],"fetchSite":header(meta,"sec-fetch-site")}),
                true,
            ));
        }
        if path == "/" || path.starts_with("/assets/") {
            let mut r = Response::text(200, "");
            r.asset = Some(
                if path == "/" {
                    "mobileIndex"
                } else {
                    "mobileAsset"
                }
                .to_string(),
            );
            return Ok(r);
        }
    }
    Ok(Response::text(404, ""))
}
