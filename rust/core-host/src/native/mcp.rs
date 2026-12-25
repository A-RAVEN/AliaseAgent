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
mod launch;
#[cfg(test)]
mod receipt_tests;
mod effects;
mod registration;
pub(super) use registration::{manage, manage_recorded};
mod registration_input;
pub(super) use registration_input::{expand,redact_call,registration_name,capability,operation};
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
    call: Option<Duration>,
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
            // Every value also crosses the JSON/JavaScript client boundary.
            call: cfg["tool_call_timeout_ms"].as_u64()
                .filter(|n| (1000..=(1u64 << 53) - 1).contains(n))
                .map(Duration::from_millis)
                .filter(|d| tokio::time::Instant::now().checked_add(*d).is_some()),
            shutdown: read("shutdown_timeout_ms", 100, 60000, 5000),
        }
    }
}
fn timeout_status(cfg: &Value, d: Deadlines) -> Value {
    let effective = json!({
        "connect_timeout_ms":d.connect.as_millis(),
        "tool_call_timeout_ms":d.call.map(|n|n.as_millis()),
        "shutdown_timeout_ms":d.shutdown.as_millis()
    });
    let mut warnings = vec![];
    for (key, rule) in [
        ("connect_timeout_ms", "1000 到 600000"),
        ("tool_call_timeout_ms", "至少 1000 且可由客户端和计时器无损表示"),
        ("shutdown_timeout_ms", "100 到 60000"),
    ] {
        if let Some(value) = cfg.get(key)
            && (value != &effective[key] || !value.is_u64())
        {
            let actual = effective[key].as_u64().map_or_else(||"不设总时限".into(), |v|format!("{v} 毫秒"));
            warnings.push(format!("mcp.{key} 应为{rule}的整数毫秒数，本次采用{actual}"));
        }
    }
    json!({"timeouts":effective,"warnings":warnings})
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

fn single_target(def:&Value)->bool {
    let props=&def["input_schema"]["properties"];
    ["path","filePath","uri"].iter().filter(|k|props[**k]["type"]=="string").count()==1
}

pub(super) fn target_supported(name:&str, registrations:&[&Value])->bool {
    if let Some((_,_,def,_,_))=routes().into_iter().find(|(_,_,d,_,_)|d["name"]==name) {
        return single_target(&def) || def["_receipt"].is_object()
    }
    registrations.iter().any(|r|r["target"].as_str().is_some_and(|s|
        valid_server_name(s) && name.strip_prefix(&format!("mcp__{s}__")).and_then(effects::standard_key).is_some()))
}

pub(super) fn possible_public(name:&str)->bool {
    let Some(rest)=name.strip_prefix("mcp__") else {return false;};
    name.len()<=128 && rest.bytes().all(tools::safe)
        && (1..=32.min(rest.len())).any(|i|rest[i..].strip_prefix("__").is_some_and(|raw|!raw.is_empty()) && valid_server_name(&rest[..i]))
}

pub(super) fn raw_only(name:&str)->bool {
    !matches!(name,"text"|"mcp_save_disabled"|"mcp_register"|"mcp_register_stdio"|"mcp_register_http"|"mcp_unregister")
        && !name.starts_with("mcp__") && !super::tools::available(name) &&
        (effects::standard_key(name).is_some() || routes().iter().any(|(_,raw,..)|raw==name))
}

// Hints for pending goals are not evidence. Prefer the actual, unique route.
// Before registration only canonical reference names have a known owner.
pub(super) fn read_source(name:&str)->Option<String> {
    lookup_source(name,true)
}
pub(super) fn expected_reader(name:&str)->Option<String> {
    // An undiscovered name with several potential service boundaries is ambiguous.
    lookup_source(name,name.matches("__").count()==2 && !name.contains("___"))
}
fn lookup_source(name:&str,allow_hint:bool)->Option<String>{
    let mgr=MANAGER.lock().unwrap();
    let owners:Vec<_>=mgr.active.iter().filter_map(|(server,s)| {
        let snap=s.view.lock().unwrap();
        snap.tools.iter().find(|t|t.public==name).map(|t|(server,t.definition["_receipt"].is_object()))
    }).collect();
    if !owners.is_empty(){
        return match owners.as_slice(){[(server,true)]=>Some((*server).clone()),_=>None}
    }
    if !allow_hint{return None}
    let (server,raw)=name.strip_prefix("mcp__")?.rsplit_once("__")?;
    (valid_server_name(server) && effects::standard_key(raw).is_some()).then(||server.to_owned())
}

pub(super) fn valid_server_name(name:&str)->bool {
    (1..=32).contains(&name.len()) && name.bytes().all(tools::safe)
}

pub(super) fn bindings() -> BTreeMap<String, String> {
    routes()
        .into_iter()
        .map(|(_, _, d, b, _)| (d["name"].as_str().unwrap().to_owned(), b))
        .collect()
}

type GrantCheck = Arc<dyn Fn() -> bool + Send + Sync>;

fn expired() -> Value {
    error("execution_grant_expired：工具授权已撤销，已停止等待，请先核对原操作结果")
}

async fn revoked(check: Option<&GrantCheck>) {
    let Some(allowed) = check else {
        return std::future::pending().await;
    };
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if !allowed() {
            return;
        }
    }
}

struct Call {
    binding: String,
    recheck: Option<GrantCheck>,
    public: String,
    raw: String,
    input: Value,
    reply: oneshot::Sender<Value>,
}
struct Server {
    config: Value,
    limits: Arc<Mutex<Deadlines>>,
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
    timeouts: Value,
}
static MANAGER: LazyLock<Mutex<Manager>> = LazyLock::new(Default::default);

pub fn start(core: &Core) {
    match store::load_config(core) {
        Ok(cfg) => apply(core, &cfg["mcp"]),
        Err(e) => eprintln!("[MCP] configuration unavailable: {e}"),
    }
}
pub(super) fn apply(core: &Core, mcp: &Value) {
    reconcile(core,mcp,&mut MANAGER.lock().unwrap())
}

fn reconcile(core:&Core, mcp:&Value, mgr:&mut Manager) {
    if mgr.stopped {
        return;
    }
    let next = &mcp["servers"];
    let limits = Deadlines::read(mcp);
    let status = timeout_status(mcp, limits);
    if mgr.timeouts != status {
        if let Some(warnings) = status["warnings"].as_array() {
            for warning in warnings {
                eprintln!("[MCP] {warning}");
            }
        }
        mgr.timeouts = status;
    }
    mgr.closing.retain(|_, task| !task.is_finished());
    for (name, server) in std::mem::take(&mut mgr.active) {
        if next.get(&name) == Some(&server.config) {
            *server.limits.lock().unwrap() = limits;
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
        let settings = Arc::new(Mutex::new(limits));
        let task = if valid == Ok(true) {
            let preceding = mgr.closing.remove(name);
            let runtime = Runtime {
                core: core.clone(),
                name: name.clone(),
                config: cfg.clone(),
                limits: settings.clone(),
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
                runtime.run().await;
            }))
        } else {
            None
        };
        mgr.active.insert(
            name.clone(),
            Server {
                config: cfg.clone(),
                limits: settings,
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
        .map(|s| {
            let snapshot=s.view.lock().unwrap();
            let mut row=snapshot.row.clone();
            row["generation"]=json!(snapshot.generation);
            if row["state"]=="connected" {
                row["capabilities"]=json!(snapshot.tools.iter().map(|t|json!({"name":t.public,"raw":t.raw,
                    "readContract":t.definition["_receipt"]})).collect::<Vec<_>>());
            }
            row
        })
        .collect();
    let mut result = if mgr.timeouts.is_null() {
        timeout_status(&Value::Null, Deadlines::read(&Value::Null))
    } else {
        mgr.timeouts.clone()
    };
    result["servers"] = Value::Array(rows);
    Ok(result)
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
    for (_, _, mut d, binding, generation) in routes() {
        d.as_object_mut().unwrap().remove("_receipt");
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
    recheck: Option<Box<dyn Fn() -> bool + Send + Sync>>,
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
    let request = Call {
        binding,
        recheck: recheck.map(Arc::from),
        public: name.into(),
        raw,
        input: input.clone(),
        reply,
    };
    let mut value=wait_for_reply(&calls, request, result).await.unwrap_or_else(unavailable);
    if expected.is_none() && let Some(obj)=value.as_object_mut(){obj.remove("_observedRead");}
    Ok(value)
}

// The serialized worker may be occupied by a different tool indefinitely.
// Keep cancellation live both outside the queue and after admission. Dropping
// the receiver also interrupts a reconnect or an already executing request.
async fn wait_for_reply(
    calls: &mpsc::Sender<Call>,
    request: Call,
    result: oneshot::Receiver<Value>,
) -> Option<Value> {
    let check = request.recheck.clone();
    let denied = || check.as_ref().is_some_and(|allowed| !allowed());
    if denied() {
        return Some(expired());
    }
    let operation = async {
        let permit = calls.reserve().await.ok()?;
        if denied() {
            return Some(expired());
        }
        permit.send(request);
        let value = result.await.unwrap_or_else(|_|json!({"ok":false,"unknown":true,
            "error":"MCP 调用已交给服务，未收到结果。请核对原操作。"}));
        // A response can race revocation before the next timer tick.
        Some(if denied() { expired() } else { value })
    };
    tokio::select! {biased;
        _ = revoked(check.as_ref()) => Some(expired()),
        value = operation => value,
    }
}

struct Runtime {
    core: Core,
    name: String,
    config: Value,
    limits: Arc<Mutex<Deadlines>>,
    view: Shared,
    shutdown: watch::Receiver<bool>,
    calls: mpsc::Receiver<Call>,
}
impl Runtime {
    async fn close(&self, mut conn: Connection) {
        conn.limits.shutdown = self.limits.lock().unwrap().shutdown;
        conn.close().await;
    }
    async fn open(&mut self, waiting: Option<&mut oneshot::Sender<Value>>) -> Option<Connection> {
        if *self.shutdown.borrow() {
            return None;
        }
        let name = &self.name;
        self.view.lock().unwrap().row["state"] = json!("connecting");
        let limits = *self.limits.lock().unwrap();
        let mut conn = match Connection::new(&self.core, name, &self.config, limits) {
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
            _=async {
                if let Some(reply)=waiting {reply.closed().await}
                else {std::future::pending::<()>().await}
            }=>Err("重连已取消".to_string()),
            // Each handshake request and tools/list page has its own connect deadline.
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
                    format!("探针超时 {} ms，initialize 失败：{cause}",limits.connect.as_millis())
                } else { registration::safe_reason(&reason, false).to_owned() };
                eprintln!("[MCP] {name} discovery failed: {safe}");
                self.view.lock().unwrap().failed(&safe);
                self.close(conn).await;
                None
            }
        }
    }
    async fn run(mut self) {
        let mut conn = self.open(None).await;
        while !*self.shutdown.borrow() {
            let Some(mut call) = (tokio::select! {biased;
                _=self.shutdown.changed()=>None,
                msg=Connection::disconnected(&mut conn)=>{
                    self.view.lock().unwrap().failed(&msg);
                    if let Some(c)=conn.take(){self.close(c).await}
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
                conn = self.open(Some(&mut call.reply)).await;
                if call.reply.is_closed() {
                    continue;
                }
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
            if call.recheck.as_ref().is_some_and(|check| !check()) {
                let _ = call.reply.send(error("execution_grant_expired"));
                continue;
            }
            let limits = *self.limits.lock().unwrap();
            c.limits.call = limits.call;
            let result = tokio::select! {biased;
                _=self.shutdown.changed()=>break,
                _=call.reply.closed()=>{ self.view.lock().unwrap().failed("工具调用已取消"); if let Some(c)=conn.take(){self.close(c).await} continue; }
                _=revoked(call.recheck.as_ref())=>{
                    let _=call.reply.send(expired());
                    self.view.lock().unwrap().failed("工具授权已撤销");
                    if let Some(c)=conn.take(){self.close(c).await}
                    continue;
                }
                result=c.invoke(&call.raw,&call.input)=>result,
            };
            match result {
                Ok(v) => {
                    let value = if call.recheck.as_ref().is_some_and(|allowed| !allowed()) {
                        expired()
                    } else {
                        let mut reply=tools::result(name, &call.raw, &v);
                        if reply["ok"]==true && let Some(contract)=self.view.lock().unwrap().tools.iter()
                            .find(|t|t.public==call.public && t.raw==call.raw)
                            .map(|t|t.definition["_receipt"].clone()).filter(Value::is_object) {
                            let mut observed=effects::observe(&contract,&call.input,&v)
                                .unwrap_or_else(||json!({"total":0,"paths":[]}));
                            // A URI parameter alone does not promise a read. Keep a
                            // normal successful operation when no resource was returned.
                            if contract["kind"]!="resource" || observed["paths"].as_array().is_some_and(|paths|!paths.is_empty()){
                                observed["server"]=json!(self.name);
                                reply["_observedRead"]=observed;
                            }
                        }
                        reply
                    };
                    let _ = call.reply.send(value);
                }
                Err(e) => {
                    let message = if e.timeout && let Some(limit) = limits.call {
                        format!(
                            "tools/call \"{}\" timed out after {} ms",
                            call.raw,
                            limit.as_millis()
                        )
                    } else if e.status == Some(404) {
                        "会话已失效（HTTP 404），下一次调用会重连；本次调用失败".into()
                    } else {
                        registration::diagnostic(&self.config, e.code, &e.message)
                    };
                    let mut failure=error(format!("MCP {name}: {message}"));
                    if e.timeout || (e.code.is_none() && e.status.is_none()) { failure["unknown"]=json!(true); }
                    let _ = call.reply.send(failure);
                    self.view.lock().unwrap().failed(&message);
                    if let Some(c) = conn.take() {
                        self.close(c).await
                    }
                }
            }
        }
        if let Some(c) = conn {
            self.close(c).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    use std::sync::atomic::{AtomicBool, Ordering};

    async fn submit(calls: &mpsc::Sender<Call>, grant: Arc<AtomicBool>) -> Value {
        let (reply, result) = oneshot::channel();
        let request = Call {
            binding: "demo".into(),
            recheck: Some(Arc::new(move || grant.load(Ordering::SeqCst))),
            public: "mcp__demo__append".into(),
            raw: "append".into(),
            input: json!({}),
            reply,
        };
        wait_for_reply(calls, request, result).await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn mcp_revocation_unblocks_queued_and_unadmitted_calls() {
        let (tx, mut rx) = mpsc::channel(1);
        let granted = Arc::new(AtomicBool::new(true));
        let first = submit(&tx, Arc::new(AtomicBool::new(true)));
        let second = submit(&tx, granted.clone());
        let third = submit(&tx, granted.clone());
        tokio::pin!(first, second, third);
        assert!(first.as_mut().now_or_never().is_none());
        let running = rx.recv().await.unwrap(); // Hold the only worker indefinitely.
        assert!(second.as_mut().now_or_never().is_none());
        assert_eq!(tx.capacity(), 0);
        assert!(third.as_mut().now_or_never().is_none());
        granted.store(false, Ordering::SeqCst);
        let (queued, waiting) = tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(second, third)
        }).await.unwrap();
        assert_eq!(queued, expired());
        assert_eq!(waiting, expired());
        assert!(!running.reply.is_closed());
        assert!(rx.recv().await.unwrap().reply.is_closed());
        assert!(rx.try_recv().is_err());
        running.reply.send(json!({"ok":true})).unwrap();
        assert_eq!(first.await["ok"], true);
    }

    #[tokio::test(start_paused = true)]
    async fn mcp_revocation_discards_immediate_result_before_next_tick() {
        let (tx, mut rx) = mpsc::channel(1);
        let granted = Arc::new(AtomicBool::new(true));
        let start = tokio::time::Instant::now();
        let pending = submit(&tx, granted.clone());
        tokio::pin!(pending);
        assert!(pending.as_mut().now_or_never().is_none());
        let call = rx.recv().await.unwrap();
        assert!(call.recheck.as_ref().unwrap()());
        granted.store(false, Ordering::SeqCst);
        call.reply.send(json!({"ok":true,"content":"private-result"})).unwrap();
        assert_eq!(pending.await, expired());
        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test]
    async fn mcp_abandoned_and_disconnected_calls_are_never_replayed() {
        use axum::{Router, http::StatusCode, routing::post};
        use std::fs;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let (notice, mut submitted) = mpsc::unbounded_channel();
        let counter = Arc::new(AtomicUsize::new(0));
        let calls = counter.clone();
        let definition = json!({"name":"append","inputSchema":{"type":"object"}});
        let item = definition.clone();
        let app = Router::new().route("/",post(move |body: String| {
            let call = calls.clone();
            let item = item.clone();
            let notice = notice.clone();
            async move {
                let req: Value = serde_json::from_str(&body).unwrap();
                let result = match req["method"].as_str().unwrap() {
                    "server/discover" => json!({}),
                    "tools/list" => json!({"tools":[item]}),
                    "tools/call" => {
                        let n=call.fetch_add(1,Ordering::SeqCst);
                        assert_eq!(req["params"]["arguments"]["n"],n);
                        notice.send(n).unwrap();
                        match n {
                            0 => return (StatusCode::NOT_FOUND,String::new()),
                            1 | 2 => std::future::pending().await,
                            _ => json!({"content":[{"type":"text","text":"done"}]}),
                        }
                    }
                    _ => panic!("unexpected request"),
                };
                (StatusCode::OK,json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string())
            }
        }));
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = json!({"url":format!("http://{}/",socket.local_addr().unwrap())});
        let server = tokio::spawn(async move {axum::serve(socket,app).await.unwrap()});
        let name = "demo";
        let root=std::env::temp_dir().join(format!("aliasagent-mcp-{}",super::super::new_id()));
        fs::create_dir(&root).unwrap();
        let (quit,shutdown)=watch::channel(false);
        let (tx,calls)=mpsc::channel(4);
        let runtime = Runtime {
            core: crate::native::fixture::core(&root),
            name:name.into(), config:config.clone(), limits:Arc::new(Mutex::new(Deadlines::read(&Value::Null))),
            view:Arc::new(Mutex::new(Snapshot::initial(name,&config,Ok(true)))),
            shutdown, calls,
        };
        let task=tokio::spawn(runtime.run());
        let tool=tools::translate(name,true,&[definition]).unwrap().pop().unwrap();
        tokio::time::timeout(Duration::from_secs(10),async {
            for n in 0..4 {
                let (reply,result)=oneshot::channel();
                let active = Arc::new(std::sync::atomic::AtomicBool::new(true));
                let grant = active.clone();
                tx.send(Call {
                    binding:binding(name,&config,&tool.raw,&tool.definition),
                    recheck:Some(Arc::new(move ||grant.load(Ordering::SeqCst))),public:tool.public.clone(),raw:tool.raw.clone(),
                    input:json!({"n":n}),reply,
                }).await.unwrap();
                assert_eq!(submitted.recv().await,Some(n));
                match n {
                    0 => assert!(result.await.unwrap()["error"].as_str().unwrap().contains("404")),
                    1 => drop(result),
                    2 => {
                        active.store(false,Ordering::SeqCst);
                        assert!(result.await.unwrap()["error"].as_str().unwrap().contains("execution_grant_expired"));
                    }
                    _ => assert_eq!(result.await.unwrap()["content"],"done"),
                }
            }
            quit.send_replace(true);
            task.await.unwrap();
        }).await.unwrap();
        assert_eq!(counter.load(Ordering::SeqCst),4);
        server.abort();
        let _=server.await;
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mcp_effective_timeouts() {
        for (cfg, expected, warnings) in [
            (json!({}), None, 0),
            (json!({"tool_call_timeout_ms":120000}), Some(120000), 0),
            (json!({"tool_call_timeout_ms":900000}), Some(900000), 0),
            (json!({"tool_call_timeout_ms":u64::MAX}), None, 1),
            (json!({"tool_call_timeout_ms":"900000"}), None, 1),
            (json!({"tool_call_timeout_ms":null}), None, 1),
            (json!({"tool_call_timeout_ms":999,"connect_timeout_ms":0,"shutdown_timeout_ms":-1}), None, 3),
        ] {
            let d = Deadlines::read(&cfg);
            let status = timeout_status(&cfg, d);
            assert_eq!(status["timeouts"]["tool_call_timeout_ms"], json!(expected));
            assert_eq!(status["warnings"].as_array().unwrap().len(), warnings);
        }
    }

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
        assert_eq!(d.call.unwrap().as_millis(), 1001);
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
        limits: Arc::new(Mutex::new(Deadlines::read(&Value::Null))),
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

pub(super) fn proof_live(tool:&str, binding:&str, generation:Option<&str>, disabled:bool)->bool{
    let Some(version)=generation else{return false};
    if tool=="mcp_register"{
        return MANAGER.lock().unwrap().active.values().any(|s|{
            let snap=s.view.lock().unwrap();
            let expected = if disabled { "disabled" } else { "connected" };
            snap.generation==version && snap.row["state"]==expected
        });
    }
    let mgr=MANAGER.lock().unwrap();
    mgr.active.values().any(|s|{
        let snapshot=s.view.lock().unwrap();
        snapshot.generation==version && snapshot.row["state"]=="connected"
    }) && routes_for(&mgr).iter().any(|(_,_,d,b,g)|d["name"]==tool && b==binding && g==version)
}
