//! External user-configured MCP clients. The Codex loopback server is a separate surface.
//! One task owns each transport and serializes discovery, calls and shutdown. No request is replayed.
use super::{Core, RpcResult, store};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};
mod http;
mod registration;
pub(super) use registration::{manage, redact_call};
mod protocol;
mod stdio;
mod tools;
use protocol::Connection;
use tools::Tool;

fn error(reason: impl Into<String>) -> Value {
    json!({"ok":false,"error":reason.into()})
}

#[derive(Clone, Copy, PartialEq)]
struct Deadlines {
    connect: Duration,
    call: Duration,
    shutdown: Duration,
}
impl Deadlines {
    fn read(cfg: &Value) -> Self {
        let read = |k: &str, min, max, default| {
            Duration::from_millis(
                cfg[k]
                    .as_u64()
                    .filter(|n| (min..=max).contains(n))
                    .unwrap_or(default),
            )
        };
        Self {
            connect: read("connect_timeout_ms", 1000, 600000, 60000),
            call: read("tool_call_timeout_ms", 1000, 600000, 120000),
            shutdown: read("shutdown_timeout_ms", 100, 60000, 5000),
        }
    }
}
fn validate(name: &str, s: &Value) -> Result<bool, &'static str> {
    if !(1..=32).contains(&name.len()) || !name.bytes().all(tools::safe) {
        return Err("服务器名只允许 A-Za-z0-9_- 的 1..32 个字符");
    }
    if !s.is_object() {
        return Err("服务器配置必须是对象");
    }
    if s["command"].is_null() == s["url"].is_null() {
        return Err("必须指定 command 或 url，二者只能选一个");
    }
    if !s["enabled"].is_null() && !s["enabled"].is_boolean() {
        return Err("enabled 必须是布尔值");
    }
    let map = |key: &str| {
        s[key].is_null()
            || s[key]
                .as_object()
                .is_some_and(|m| m.values().all(Value::is_string))
    };
    if !s["url"].is_null() {
        if s["url"].as_str().is_none_or(|v| v.trim().is_empty()) {
            return Err("url 必须是非空字符串");
        }
        if !map("headers") {
            return Err("headers 必须是字符串映射");
        }
    } else {
        if s["command"].as_str().is_none_or(|v| v.trim().is_empty()) {
            return Err("command 必须是非空字符串");
        }
        if !s["args"].is_null()
            && !s["args"]
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string))
        {
            return Err("args 必须是字符串数组");
        }
        if !s["cwd"].is_null() && !s["cwd"].is_string() {
            return Err("cwd 必须是字符串");
        }
        if !map("env") {
            return Err("env 必须是字符串映射");
        }
    }
    Ok(s["enabled"].as_bool().unwrap_or(true))
}

struct Snapshot {
    generation: String,
    row: Value,
    tools: Vec<Tool>,
}
type Shared = Arc<Mutex<Snapshot>>;
impl Snapshot {
    fn initial(name: &str, cfg: &Value, valid: Result<bool, &str>) -> Self {
        let transport = if !cfg["url"].is_null() {
            Some("streamable-http")
        } else if !cfg["command"].is_null() {
            Some("stdio")
        } else {
            None
        };
        let state = match valid {
            Ok(true) => "connecting",
            Ok(false) => "disabled",
            Err(_) => "failed",
        };
        Self {
            generation: super::new_id(),
            row: json!({"name":name,"transport":transport,"state":state,"era":null,
            "protocolVersion":null,"toolCount":0,"lastError":valid.err(),"lastConnectedAt":null}),
            tools: vec![],
        }
    }
    fn failed(&mut self, msg: &str) {
        self.row["state"] = json!("failed");
        self.row["lastError"] = json!(msg);
        self.row["toolCount"] = json!(0);
    }
    fn connected(&mut self, version: &str, tools: Vec<Tool>) {
        self.row["state"] = json!("connected");
        self.row["era"] = json!(if version == protocol::MODERN {
            "modern"
        } else {
            "legacy"
        });
        self.row["protocolVersion"] = json!(version);
        self.row["toolCount"] = json!(tools.len());
        self.row["lastConnectedAt"] =
            json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        self.row["lastError"] = Value::Null;
        self.tools = tools;
    }
}
fn binding(server: &str, config: &Value, raw: &str, definition: &Value) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "mcp:{:x}",
        Sha256::digest(json!([server, config, raw, definition]).to_string())
    )
}

pub(super) fn bindings() -> BTreeMap<String, String> {
    routes()
        .into_iter()
        .map(|(_, _, d, b, _)| (d["name"].as_str().unwrap().to_owned(), b))
        .collect()
}

struct Call {
    binding: String,
    recheck: Option<Box<dyn FnOnce() -> bool + Send>>,
    public: String,
    raw: String,
    input: Value,
    reply: oneshot::Sender<Value>,
}
struct Server {
    config: Value,
    limits: Deadlines,
    view: Shared,
    calls: mpsc::Sender<Call>,
    quit: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}
#[derive(Default)]
struct Manager {
    active: BTreeMap<String, Server>,
    closing: BTreeMap<String, JoinHandle<()>>,
    stopped: bool,
}
static MANAGER: LazyLock<Mutex<Manager>> = LazyLock::new(Default::default);

pub fn start(core: &Core) {
    match store::load_config(core) {
        Ok(cfg) => apply(core, &cfg["mcp"]),
        Err(e) => eprintln!("[MCP] configuration unavailable: {e}"),
    }
}
pub(super) fn apply(core: &Core, mcp: &Value) {
    let mut mgr = MANAGER.lock().unwrap();
    if mgr.stopped {
        return;
    }
    let next = &mcp["servers"];
    let limits = Deadlines::read(mcp);
    mgr.closing.retain(|_, task| !task.is_finished());
    for (name, server) in std::mem::take(&mut mgr.active) {
        if next.get(&name) == Some(&server.config) && limits == server.limits {
            mgr.active.insert(name, server);
        } else {
            server.quit.send_replace(true);
            if let Some(task) = server.task {
                mgr.closing.insert(name, task);
            }
        }
    }
    let Some(map) = next.as_object() else { return };
    for (name, cfg) in map {
        if mgr.active.contains_key(name) {
            continue;
        }
        let valid = validate(name, cfg);
        let view = Arc::new(Mutex::new(Snapshot::initial(name, cfg, valid)));
        let (calls, rx) = mpsc::channel(32);
        let (quit, shutdown) = watch::channel(false);
        let task = if valid == Ok(true) {
            let preceding = mgr.closing.remove(name);
            let runtime = Runtime {
                core: core.clone(),
                name: name.clone(),
                config: cfg.clone(),
                limits,
                view: view.clone(),
                shutdown,
                calls: rx,
            };
            Some(tokio::spawn(async move {
                let deadline = tokio::time::Instant::now() + limits.connect;
                if let Some(mut previous) = preceding {
                    if tokio::time::timeout_at(deadline, &mut previous).await.is_err() {
                        runtime.view.lock().unwrap().failed("等待上个连接退出超时");
                        let _ = previous.await;
                        return;
                    }
                }
                runtime.run(deadline).await;
            }))
        } else {
            None
        };
        mgr.active.insert(
            name.clone(),
            Server {
                config: cfg.clone(),
                limits,
                view,
                calls,
                quit,
                task,
            },
        );
    }
}

pub async fn stop(_: &Core) {
    let tasks = {
        let mut mgr = MANAGER.lock().unwrap();
        mgr.stopped = true;
        let mut tasks: Vec<_> = std::mem::take(&mut mgr.closing).into_values().collect();
        for server in std::mem::take(&mut mgr.active).into_values() {
            server.quit.send_replace(true);
            if let Some(task) = server.task {
                tasks.push(task);
            }
        }
        tasks
    };
    for task in tasks {
        if let Err(e) = task.await {
            eprintln!("[MCP] worker exit: {e}")
        }
    }
}
pub fn status(_: &Core) -> RpcResult {
    let mgr = MANAGER.lock().unwrap();
    let rows: Vec<_> = mgr
        .active
        .values()
        .map(|s| s.view.lock().unwrap().row.clone())
        .collect();
    Ok(json!({"servers":rows}))
}

// A name may be ambiguous across server names containing "__". Never infer
// the destination by splitting the public name or by accepting a later collision.
type Route = (mpsc::Sender<Call>, String, Value, String, String);
// Keep this unit probe independent of concurrent config reload/stop tests.
// The caller and delivery task still go through the same routes_for and admission checks.
#[cfg(test)]
thread_local! {
    // #[tokio::test] uses one thread per runtime, including committed()'s spawned task.
    static PROBE_MANAGER: std::cell::RefCell<Option<Manager>> = const {std::cell::RefCell::new(None)};
}
fn routes() -> Vec<Route> {
    #[cfg(test)]
    if let Some(routes)=PROBE_MANAGER.with(|manager|manager.borrow().as_ref().map(routes_for)) {
        return routes;
    }
    routes_for(&MANAGER.lock().unwrap())
}
fn routes_for(mgr: &Manager) -> Vec<Route> {
    let mut names = BTreeMap::<String, usize>::new();
    let mut routes = vec![];
    for (server, s) in &mgr.active {
        let snapshot = s.view.lock().unwrap();
        for t in &snapshot.tools {
            *names.entry(t.public.clone()).or_default() += 1;
            routes.push((
                s.calls.clone(),
                t.raw.clone(),
                t.definition.clone(),
                binding(server, &s.config, &t.raw, &t.definition),
                snapshot.generation.clone(),
            ));
        }
    }
    routes.retain(|(_, _, d, _, _)| names[d["name"].as_str().unwrap()] == 1);
    routes
}
pub(super) fn refresh(names: &mut Vec<String>, template: &mut Value, defs: &mut Value) {
    names.retain(|n| !n.starts_with("mcp__"));
    let items = defs.as_array_mut().expect("tool definitions");
    items.retain(|t| !t["name"].as_str().is_some_and(|n| n.starts_with("mcp__")));
    let mut sources = json!({});
    for (_, _, d, binding, generation) in routes() {
        let name = d["name"].as_str().unwrap().to_owned();
        sources[&name] = json!([binding, generation]);
        names.push(name);
        items.push(d);
    }
    template["_mcpSources"] = sources;
}
pub async fn call(
    _: &Core,
    name: &str,
    input: &Value,
    expected: Option<&str>,
    source: &Value,
    recheck: Option<Box<dyn FnOnce() -> bool + Send>>,
) -> RpcResult {
    let unavailable = || {
        error(format!(
            "MCP: tool \"{name}\" is not available: 未发现唯一可用的工具或服务器已关闭"
        ))
    };
    let Some((calls, raw, _, binding, generation)) =
        routes().into_iter().find(|(_, _, d, _, _)| d["name"] == name)
    else {
        return Ok(unavailable());
    };
    if !input.is_object() {
        return Ok(error("MCP 工具参数必须是对象"));
    }
    if expected.is_some_and(|b| b != binding)
        || source[0] != binding || source[1] != generation {
        return Ok(unavailable());
    }
    let (reply, result) = oneshot::channel();
    if calls
        .send(Call {
            binding,
            recheck,
            public: name.into(),
            raw,
            input: input.clone(),
            reply,
        })
        .await
        .is_err()
    {
        return Ok(unavailable());
    }
    Ok(result.await.unwrap_or_else(|_| unavailable()))
}

struct Runtime {
    core: Core,
    name: String,
    config: Value,
    limits: Deadlines,
    view: Shared,
    shutdown: watch::Receiver<bool>,
    calls: mpsc::Receiver<Call>,
}
impl Runtime {
    async fn open(&mut self, deadline: tokio::time::Instant) -> Option<Connection> {
        if *self.shutdown.borrow() {
            return None;
        }
        let name = &self.name;
        self.view.lock().unwrap().row["state"] = json!("connecting");
        let mut conn = match Connection::new(&self.core, name, &self.config, self.limits) {
            Ok(c) => c,
            Err(reason) => {
                let safe = registration::safe_reason(&reason, true);
                eprintln!("[MCP] {name} launch failed: {safe}");
                self.view.lock().unwrap().failed(safe);
                return None;
            }
        };
        let result = tokio::select! {biased;
            _=self.shutdown.changed()=>Err("已关闭".to_string()),
            // Legacy servers may ignore the probe for the first full window.
            // Bound initialization and all pages by a second, shared window.
            _=tokio::time::sleep_until(deadline + self.limits.connect)=>Err("MCP 发现超时".into()),
            r=conn.discover(name)=>r,
        };
        match result {
            Ok(tools) => {
                eprintln!(
                    "[MCP] {name} connected version={} tools={}",
                    conn.version,
                    tools.len()
                );
                self.view.lock().unwrap().connected(conn.version, tools);
                Some(conn)
            }
            Err(reason) => {
                let safe = if conn.probe_timed_out && conn.version.is_empty() {
                    let cause = if reason.contains("超时") || reason.contains("没有响应") {
                        "超时"
                    } else { registration::safe_reason(&reason, false) };
                    format!("探针超时 {} ms，initialize 失败：{cause}",self.limits.connect.as_millis())
                } else { registration::safe_reason(&reason, false).to_owned() };
                eprintln!("[MCP] {name} discovery failed: {safe}");
                self.view.lock().unwrap().failed(&safe);
                conn.close().await;
                None
            }
        }
    }
    async fn run(mut self, deadline: tokio::time::Instant) {
        let mut conn = self.open(deadline).await;
        while !*self.shutdown.borrow() {
            let Some(mut call) = (tokio::select! {biased;
                _=self.shutdown.changed()=>None,
                msg=Connection::disconnected(&mut conn)=>{
                    self.view.lock().unwrap().failed(&msg);
                    if let Some(c)=conn.take(){c.close().await}
                    continue;
                }
                req=self.calls.recv()=>req
            }) else {
                break;
            };
            if call.reply.is_closed() {
                continue;
            }
            if conn.is_none() {
                conn = self.open(tokio::time::Instant::now() + self.limits.connect).await;
            }
            if *self.shutdown.borrow() {
                break;
            }
            let name = &self.name;
            if !self.view.lock().unwrap().tools.iter().any(|t| {
                t.raw == call.raw
                    && t.public == call.public
                    && binding(name, &self.config, &t.raw, &t.definition) == call.binding
            }) {
                let _ = call.reply.send(error(format!(
                    "MCP {name}: tool \"{}\" is not available: 工具已从服务端移除",
                    call.public
                )));
                continue;
            }
            let Some(c) = &mut conn else {
                let reason = self.view.lock().unwrap().row["lastError"].clone();
                let _ = call.reply.send(error(format!(
                    "MCP {name}: tool \"{}\" is not available: 重连失败 {reason}",
                    call.public
                )));
                continue;
            };
            if call.recheck.is_some_and(|check| !check()) {
                let _ = call.reply.send(error("execution_grant_expired"));
                continue;
            }
            let result = tokio::select! {biased;
                _=self.shutdown.changed()=>break,
                _=call.reply.closed()=>{ self.view.lock().unwrap().failed("工具调用已取消"); if let Some(c)=conn.take(){c.close().await} continue; }
                result=c.invoke(&call.raw,&call.input)=>result,
            };
            match result {
                Ok(v) => {
                    let _ = call.reply.send(tools::result(name, &call.raw, &v));
                }
                Err(e) => {
                    let message = if e.timeout {
                        format!(
                            "tools/call \"{}\" timed out after {} ms",
                            call.raw,
                            self.limits.call.as_millis()
                        )
                    } else if e.status == Some(404) {
                        "会话已失效（HTTP 404），下一次调用会重连；本次调用失败".into()
                    } else {
                        registration::diagnostic(&self.config, e.code, &e.message)
                    };
                    let _ = call.reply.send(error(format!("MCP {name}: {message}")));
                    self.view.lock().unwrap().failed(&message);
                    if let Some(c) = conn.take() {
                        c.close().await
                    }
                }
            }
        }
        if let Some(c) = conn {
            c.close().await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configuration_isolated_per_server() {
        assert!(validate("bad name", &json!({"url":"x"})).is_err());
        assert!(validate("both", &json!({"url":"x","command":"y"})).is_err());
        assert!(validate("bad", &json!({"command":"x","args":[1]})).is_err());
        let cfg = json!({"url":"x","enabled":false,"headers":{"token":"secret-value"}});
        let row = Snapshot::initial("disabled", &cfg, validate("disabled", &cfg)).row;
        assert_eq!(row["state"], "disabled");
        assert!(!row.to_string().contains("secret-value"));
        let d = Deadlines::read(
            &json!({"connect_timeout_ms":0,"tool_call_timeout_ms":1001,"shutdown_timeout_ms":60001}),
        );
        assert_eq!(d.connect.as_millis(), 60000);
        assert_eq!(d.call.as_millis(), 1001);
        assert_eq!(d.shutdown.as_millis(), 5000);
    }
}

#[test]
fn work_mcp_identity_includes_source_configuration_and_schema() {
    let cfg = json!({"url":"http://localhost/one"});
    let def = json!({"name":"mcp__demo__read_file","input_schema":{"type":"object"}});
    let key = binding("demo", &cfg, "read_file", &def);
    assert_ne!(key, binding("other", &cfg, "read_file", &def));
    assert_ne!(
        key,
        binding(
            "demo",
            &json!({"url":"http://localhost/two"}),
            "read_file",
            &def
        )
    );
    assert_ne!(
        key,
        binding(
            "demo",
            &cfg,
            "read_file",
            &json!({"name":"mcp__demo__read_file"})
        )
    );
    assert_ne!(key, "read_file");
}

#[cfg(test)]
pub(super) async fn work_transport_probe<F, Fut>(probe: F)
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let name = "authorization_probe";
    let config = json!({"url":"http://localhost/never-connected"});
    let public = format!("mcp__{name}__read_file");
    let mut snap = Snapshot::initial(name, &config, Ok(true));
    snap.tools.push(Tool {
        public: public.clone(),
        raw: "read_file".into(),
        definition: json!({"name":public,"input_schema":{"type":"object"}}),
    });
    let (calls, mut rx) = mpsc::channel::<Call>(4);
    let (quit, _) = watch::channel(false);
    let server = Server {
        config,
        limits: Deadlines::read(&Value::Null),
        view: Arc::new(Mutex::new(snap)),
        calls,
        quit,
        task: None,
    };
    let mut isolated = Manager::default();
    isolated.active.insert(name.into(),server);
    PROBE_MANAGER.with(|manager|manager.replace(Some(isolated)));
    let delivery = tokio::spawn(async move {
        let mut sent = 0;
        while let Some(mut item) = rx.recv().await {
            assert!(item.recheck.take().unwrap()());
            sent += 1;
            let _ = item.reply.send(json!({"ok":true}));
        }
        sent
    });
    probe(public).await;
    PROBE_MANAGER.with(|manager|manager.take());

    assert_eq!(delivery.await.unwrap(), 1);
}

pub(super) fn generation(name: &str) -> Option<String> {
    MANAGER.lock().unwrap().active.get(name).map(|s| s.view.lock().unwrap().generation.clone())
}
