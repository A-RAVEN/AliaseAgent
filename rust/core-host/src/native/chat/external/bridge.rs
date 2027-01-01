//! One capability per process and turn. A process can never choose the session,
//! workspace, member or tool catalog by changing the JSON-RPC arguments.
use super::*;
use crate::native::resources::{Response, SseStream};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::{Notify, broadcast, watch};

const SUBMITTED_GUIDANCE: &str = "本轮已提交，无需再调用其他工具；如需后续操作请等待下一轮。";
const TOOLS_CHANGED: &[u8] =
    b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n";

static ACTIVE: LazyLock<Mutex<HashMap<String, Arc<Binding>>>> = LazyLock::new(Default::default);

#[derive(Default)]
struct Submission {
    corrections: u8,
    decision: Option<Reply>,
    receipts: HashMap<String, Value>,
}
impl Submission {
    fn reject(&mut self) -> bool {
        self.corrections = self.corrections.saturating_add(1);
        self.corrections > 4
    }
}
type Receipt = tokio::sync::watch::Receiver<Option<RpcResult>>;
struct Binding {
    calls: Mutex<HashMap<String,(String,Receipt)>>,
    turn: Turn,
    cfg: model::Config,
    catalog: Vec<Value>,
    // A cached bridge catalog must never silently inherit an unrelated claim.
    offered_turn: Mutex<Option<Turn>>,
    session_id: String,
    notifications: Mutex<Option<broadcast::Sender<Vec<u8>>>>,
    closed: watch::Receiver<()>,
    active: AtomicBool,
    started: AtomicBool,
    submitted: Mutex<Submission>,
    recovery: Mutex<model::recovery::Recovery>,
    blocked: AtomicBool,
    followup: AtomicBool,
    images: Mutex<HashMap<String, Value>>,
    exhausted: Notify,
    listed: AtomicBool,
}
pub(super) struct Guard {
    pub token: String,
    binding: Arc<Binding>,
    _lifetime: watch::Sender<()>,
}
impl Guard {
    pub fn register(turn: &Turn, cfg: &model::Config, defs: &Value) -> Self {
        let token = new_id();
        let mut catalog: Vec<_> = defs
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| {
                json!({
                    "name":d["name"],"description":d["description"],"inputSchema":d["input_schema"]
                })
            })
            .collect();
        if turn.member().is_some() && !catalog.iter().any(|v| v["name"] == "group_react") {
            catalog.push(json!({"name":"group_react","description":"群成员提交发言，主持轮请使用 group_route。只说有用的新信息，工作状态已记录，已公开或排队的交付不要重复。",
                "inputSchema":{"type":"object","properties":{"audience":crate::native::chat::presentation::audience(),"attention":crate::native::chat::presentation::attention(),"pass":{"type":"boolean"},"message":{"type":"string"},
                "attachment_ids":{"type":"array","items":{"type":"string"}}},"required":["pass"]}}));
        }
        let (lifetime, closed) = watch::channel(());
        let binding = Arc::new(Binding {
            session_id: new_id(),
            notifications: Mutex::new(Some(broadcast::channel(16).0)),
            closed,
            calls: Mutex::default(),
            turn: turn.clone(),
            cfg: cfg.clone(),
            catalog,
            offered_turn: Mutex::default(),
            active: AtomicBool::new(true),
            started: AtomicBool::new(false),
            submitted: Mutex::default(),
            recovery: Mutex::default(),
            blocked: AtomicBool::new(false),
            followup: AtomicBool::new(false),
            images: Mutex::default(),
            exhausted: Notify::new(),
            listed: AtomicBool::new(false),
        });
        ACTIVE
            .lock()
            .unwrap()
            .insert(token.clone(), binding.clone());
        Self { token, binding, _lifetime: lifetime }
    }
    pub fn tool_names(&self) -> impl Iterator<Item = &str> {
        self.binding.catalog.iter().filter_map(|tool| tool["name"].as_str())
    }
    pub fn offers(&self, name: &str) -> bool {
        self.tool_names().any(|offered| offered == name)
    }
    pub fn has_tools(&self) -> bool {
        self.binding.turn.member().is_some()
            || self
                .binding
                .catalog
                .iter()
                .any(|t| t["name"] != "load_skill")
    }
    pub fn renew(&mut self) {
        let mut active = ACTIVE.lock().unwrap();
        active.remove(&self.token);
        self.token = new_id();
        active.insert(self.token.clone(), self.binding.clone());
    }
    pub fn start(&self) {
        self.binding.started.store(true, Ordering::Release)
    }
    pub fn stop(&self) {
        self.binding.started.store(false, Ordering::Release)
    }
    pub fn corrections(&self) -> u8 {
        self.binding.submitted.lock().unwrap().corrections
    }
    pub fn decision(&self) -> Option<Reply> {
        self.binding.submitted.lock().unwrap().decision.take()
    }
    pub fn missed(&self, before: u8) -> bool {
        let mut state = self.binding.submitted.lock().unwrap();
        if state.corrections == before {
            let exhausted = state.reject();
            drop(state);
            if !exhausted {
                let kind = if self.binding.turn.mode() == "owner" {
                    "missing_group_route"
                } else {
                    "missing_group_react"
                };
                self.binding.turn.step_correction(kind);
            }
            exhausted
        } else {
            state.corrections > 4
        }
    }
    pub fn had_tool_error(&self) -> bool {
        self.binding.recovery.lock().unwrap().had_error
    }
    pub fn blocked(&self) -> bool {
        self.binding.blocked.load(Ordering::Acquire)
    }
    pub fn closing(&self) -> bool {
        self.binding.recovery.lock().unwrap().closing
    }
    pub fn needs_followup(&self) -> bool {
        // Scheduling a follow-up does not discharge a required reply.
        self.binding.followup.swap(false, Ordering::AcqRel)
    }
    pub async fn exhausted(&self) -> RpcError {
        self.binding.exhausted.notified().await;
        failed(if self.blocked() { model::recovery::BLOCKED } else { "protocol_corrections_exhausted" })
    }
    pub fn image(&self, path: &str) -> Option<Value> {
        self.binding.images.lock().unwrap().get(path).cloned()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.binding.active.store(false, Ordering::Release);
        self.binding.notifications.lock().unwrap().take();
        ACTIVE.lock().unwrap().remove(&self.token);
        if self.binding.cfg.provider["kind"] == "antigravity" {
            eprintln!(
                "[native] ACP bridge listed={} tools={}",
                self.binding.listed.load(Ordering::Acquire),
                self.binding.catalog.len()
            );
        }
    }
}

fn text(message: &str, error: bool) -> Value {
    json!({"content":[{"type":"text","text":message}],"isError":error})
}

fn image_response(root: &std::path::Path, result: &Value) -> RpcResult {
    use std::{fs::File, io::Read, path::Path};
    if result["readImageBlock"].is_object() {
        let source = &result["readImageBlock"]["source"];
        let mime = required(source, "media_type")?;
        let data = required(source, "data")?;
        return Ok(
            json!({"isError":false,"content":[{"type":"text","text":model::body(result)},
            {"type":"image","mimeType":mime,"data":data}]}),
        );
    }
    let image = &result["image"];
    let path = Path::new(required(image, "path")?);
    let max = 32 * 1024 * 1024;
    let path = crate::native::resources::ordinary_image(root, path)?;
    if path.metadata()?.len() > max {
        return Err(invalid("图片过大"));
    }
    let mut bytes = vec![];
    File::open(path)?.take(max + 1).read_to_end(&mut bytes)?;
    let info = crate::native::resources::probe(&bytes)?;
    if info["bytes"] != image["bytes"]
        || info["mediaType"] != image["media_type"]
        || info["width"] != image["width"]
        || info["height"] != image["height"]
    {
        return Err(invalid("图片在读取时发生变化"));
    }
    Ok(
        json!({"isError":false,"content":[{"type":"text","text":model::body(result)},
        {"type":"image","mimeType":info["mediaType"],"data":STANDARD.encode(bytes)}]}),
    )
}
impl Binding {
    fn offered(&self, turn: &mut Turn) -> Result<Value, RpcError> {
        if turn.member().is_none() {
            // The original catalog is a ceiling. Never route a cached tool to a
            // different template or a reconnected server with the same name.
            let mut live = model::Config::load(&turn.core, &turn.sid, None)?;
            if live.template_name != self.cfg.template_name {
                return Ok(json!([]));
            }
            crate::native::mcp::refresh(&mut live.names, &mut live.template, &mut json!([]));
            let allowed = |tool: &&Value| {
                let Some(name) = tool["name"].as_str() else { return false };
                if name == "read_tool_result" {
                    return true; // Host-provided continuation, independent of group work.
                }
                let capability = crate::native::mcp::capability(name);
                self.cfg.names.iter().any(|n| n == capability)
                    && live.names.iter().any(|n| n == capability)
                    && (!name.starts_with("mcp__")
                        || self.cfg.template["_mcpSources"][name] == live.template["_mcpSources"][name])
            };
            return Ok(Value::Array(self.catalog.iter().filter(allowed).cloned().collect()));
        }
        let mut defs = Value::Array(self.catalog.clone());
        work::surface(turn, &self.cfg, &mut String::new(), &mut defs)?;
        if self.recovery.lock().unwrap().closing {
            model::recovery::restrict(&mut defs, model::control_name(turn), !work::closing_ids(turn)?.is_empty());
        }
        Ok(defs)
    }
    fn advertised(&self, turn: &mut Turn) -> Result<Value, RpcError> {
        let mut defs = self.offered(turn)?;
        if !self.recovery.lock().unwrap().closing {
            work::append_deferred_external_tools(turn, &self.cfg, &self.catalog, &mut defs)?;
        }
        Ok(defs)
    }
    fn refresh_tools(&self, before: &Value) -> Result<(), RpcError> {
        let mut fresh = self.turn.clone();
        let after = self.offered(&mut fresh)?;
        fn names(defs: &Value) -> Vec<&str> {
            let mut names: Vec<_> = defs.as_array().into_iter().flatten()
                .filter_map(|tool| tool["name"].as_str()).collect();
            names.sort_unstable();
            names
        }
        if names(before) != names(&after) {
            *self.offered_turn.lock().unwrap() = Some(fresh);
            let receivers = self
                .notifications
                .lock()
                .unwrap()
                .as_ref()
                .map(|events| events.send(TOOLS_CHANGED.to_vec()).unwrap_or(0))
                .unwrap_or(0);
            eprintln!(
                "[native] mcp tools/list_changed member={} before={} after={} receivers={}",
                self.turn.member().unwrap_or("-"),
                names(before).len(),
                names(&after).len(),
                receivers
            );
        }
        Ok(())
    }

    fn available(&self) -> bool {
        self.active.load(Ordering::Acquire) && !self.turn.cancelled()
    }
    fn submit(&self, id: &Value, call: &Value) -> Value {
        let mut state = self.submitted.lock().unwrap();
        let key = id.to_string();
        if let Some(previous) = state.receipts.get(&key) {
            return previous.clone();
        }
        if state.decision.is_some()
            || state.corrections > 4
            || !self.available()
            || !self.started.load(Ordering::Acquire)
        {
            return text("本轮已结束或已提交。", true);
        }
        let owner = self.turn.mode() == "owner";
        let expected = if owner { "group_route" } else { "group_react" };
        let Some(member) = self.turn.member() else {
            return text("单聊不提供群聊工具。", true);
        };
        if self.turn.mode() == "ordinary" {
            return text("普通轮不接受群聊提交。", true);
        }
        let parsed = if call["name"] != expected {
            Err(format!("本轮请用 {expected} 提交。"))
        } else {
            model::control(call, owner, &self.cfg.members, member, &self.turn)
        };
        let (closing, pending) = {
            let recovery = self.recovery.lock().unwrap();
            (recovery.closing, recovery.pending)
        };
        let parsed = if pending || closing {
            parsed.and_then(|reply| model::recovery::validate_close(&self.turn, reply))
        } else { parsed };
        let mut corrected: Option<String> = None;
        let result = match parsed {
            Ok(decision) => {
                state.decision = Some(decision);
                text("已记录本轮提交。", false)
            }
            Err(reason) if closing => text(&reason, true),
            Err(reason) => {
                if state.reject() {
                    self.exhausted.notify_one();
                    text("已用完本次自动纠正机会。", true)
                } else {
                    corrected = Some(reason.clone());
                    text(&format!("请修正 {expected} 参数。{reason}"), true)
                }
            }
        };
        state.receipts.insert(key, result.clone());
        drop(state);
        if let Some(reason) = corrected {
            self.turn.step_correction(&reason);
        }
        result
    }
    async fn call(&self, id: &Value, params: &Value) -> RpcResult {
        if !self.available() || !self.started.load(Ordering::Acquire) {
            return Ok(text("当前没有有效的工具请求。", true));
        }
        self.turn.validate(&*db(&self.turn.core)?)?;
        // Reserve before dispatch. Never re-admit a lost receipt under a newer
        // work identity, even when the first HTTP waiter has disconnected.
        let key=id.to_string();
        let fingerprint=digest(params);
        let (writer,mut rx)={
            let mut calls=self.calls.lock().unwrap();
            if let Some((hash,prior))=calls.get(&key) {
                if *hash!=fingerprint {return Ok(text("工具调用标识已用于不同参数。",true))}
                (None,prior.clone())
            } else {
                if self.submitted.lock().unwrap().decision.is_some() {
                    return Ok(text(SUBMITTED_GUIDANCE, true));
                }
                let (tx,rx)=tokio::sync::watch::channel(None);
                calls.insert(key,(fingerprint,rx.clone()));
                (Some(tx),rx)
            }
        };
        if let Some(tx)=writer {
            let result = self.dispatch_once(id, params).await;
            tx.send_replace(Some(result.clone()));
            return result;
        }
        if rx.borrow().is_none() && rx.changed().await.is_err() {
            return Ok(text("原调用结果未知，请查原记录。",true));
        }
        self.turn.validate(&*db(&self.turn.core)?)?;
        let result=rx.borrow().clone();
        result.unwrap_or_else(||Err(failed("原调用未返回回执")))
    }
    async fn dispatch_once(&self,id:&Value,params:&Value)->RpcResult {
        let name = required(params, "name")?;
        let input = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut call = json!({"name":name,"input":input,"id":id.to_string()});
        continuation::stamp(&mut call,&self.cfg);
        let group = self.turn.mode() != "ordinary" && self.turn.member().is_some();
        let closing = group && self.recovery.lock().unwrap().closing;
        if self.blocked.load(Ordering::Acquire) || self.corrections_exhausted() {
            return Ok(text("本轮已结束。", true));
        }
        if work::dispatch::stopped(&self.turn) { return Ok(text("本次派工已结束。",true)); }
        if work::dispatch::pending(&self.turn) && (name=="group_send" ||
            (matches!(name,"group_route"|"group_react") && !work::dispatch::delivery(&self.turn,&input))) {
            return Ok(text(work::dispatch::hint(&self.turn),true));
        }
        if closing && !(name=="group_work" && input["action"]=="end_dispatch" && work::dispatch::pending(&self.turn)) {
            let active = work::closing_ids(&self.turn)?;
            if !model::recovery::closing_action(name, &input, model::control_name(&self.turn),
                input["id"].as_str().is_some_and(|id|active.contains(id))) {
                self.stop_blocked();
                return Ok(text("本轮只能说明已有结果或限制。", true));
            }
        }
        if matches!(name, "group_react" | "group_route") {
            let result = self.submit(id, &call);
            if closing && result["isError"] == true { self.stop_blocked(); }
            return Ok(result);
        }
        let mut turn = self.turn.clone();
        let offered = self.offered(&mut turn)?;
        let uncertain = self.recovery.lock().unwrap().uncertain(name, &input);
        let listed = offered.as_array().is_some_and(|rows| rows.iter().any(|item| item["name"] == name));
        let grant = json!([turn.work_execution, digest(&offered)]);
        let result = if uncertain {
            Ok(text("原操作结果未知，请先查原记录。", true))
        } else {
            self.invoke(turn, &offered, &call).await
        };
        let mut entered_closing = false;
        if group && let Ok(result) = &result {
            let mut recovery = self.recovery.lock().unwrap();
            let normalized = if listed { &input } else { &Value::Null };
            let outcome = result["content"][0]["text"].as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            recovery.observe(name, normalized, &grant, outcome.as_ref().unwrap_or(&result), result["isError"]==true);
            if work::dispatch::is_publish(&call) {
                work::dispatch::resume_active(&self.turn,&mut recovery.closing);
            }
            self.followup.store(recovery.pending, Ordering::Release);
            if closing && result["isError"] == true {
                self.stop_blocked();
            }
            entered_closing = recovery.closing && !closing;
        }
        // offered() takes recovery itself. Refresh even when entering closing or
        // when an invocation failed after creating automatic work.
        // Directed ordinary turns also expose group_work, without group recovery.
        if self.turn.member().is_some() {
            self.refresh_tools(&offered)?;
        }
        if entered_closing {
            return Ok(text("同一操作反复失败，请说明已完成的部分和限制。", true));
        }
        if let Ok(mut value) = result {
            if !self.available() {
                return Err(failed("工具请求已失效"));
            }
            if value["isError"] != true && self.turn.member().is_some() {
                if let Some(content) = value["content"].as_array_mut() {
                    let before_len = self.turn.reminders.lock().unwrap().len();
                    let notices = participation::take(&self.turn)?;
                    if !self.available() {
                        self.turn.reminders.lock().unwrap().truncate(before_len);
                        return Err(failed("工具请求已失效"));
                    }
                    for notice in notices {
                        content.push(json!({"type": "text", "text": notice}));
                    }
                }
            }
            return Ok(value);
        }
        result
    }

    fn corrections_exhausted(&self) -> bool {
        self.submitted.lock().unwrap().corrections > 4
    }

    fn stop_blocked(&self) {
        self.blocked.store(true, Ordering::Release);
        self.exhausted.notify_one();
    }

    async fn invoke(&self, mut turn: Turn, offered: &Value, call: &Value) -> RpcResult {
        let name = required(call, "name")?;
        let input = &call["input"];
        let frozen=self.offered_turn.lock().unwrap().clone();
        if let Some(snapshot)=frozen && !matches!(name,"group_work"|"group_send"|"group_read") {
            if snapshot.work_execution!=turn.work_execution {
                return Ok(text("执行授权已变更，请刷新工具清单。",true));
            }
            turn.auto_ticket=snapshot.auto_ticket;
        }
        if !offered.as_array().is_some_and(|rows|rows.iter().any(|item| item["name"] == name))
            && self.catalog.iter().any(|v| v["name"] == name) {
            if turn.work_execution.is_none()
                && turn.delegated_by.is_none()
                && work::has_template_tool(&turn, &self.cfg, name)
                && let Some(wid) = work::held_active_id(&turn)?
            {
                return Ok(text(&work::held_ungranted_hint(&turn, &wid), true));
            }
            return Ok(text("execution_permission_required：当前工作未授权此操作",true));
        }
        if !input.is_object() || !self.catalog.iter().any(|item| item["name"] == name) {
            return Ok(text("本轮未授权该工具或工具参数无效。", true));
        }
        let guard;
        let outcome = if matches!(name, "group_send" | "group_read" | "group_work")
            && turn.member().is_some()
        {
            let state = self.submitted.lock().unwrap();
            if state.decision.is_some() {
                return Ok(text(SUBMITTED_GUIDANCE, true));
            }
            if !self.available() {
                return Ok(text("本轮已结束或已提交。", true));
            }
            guard = turn.begin_step_tool(name);
            if name == "group_work" {
                let outcome=work::manage(&turn, &call);
                if outcome.is_ok() && matches!(input["action"].as_str(),Some("claim"|"release"|"complete"|"withdraw")) {
                    let mut fresh=self.turn.clone();
                    self.offered(&mut fresh)?;
                    *self.offered_turn.lock().unwrap()=Some(fresh);
                }
                outcome
            } else {
                speech::call(&turn, &call)
            }
        } else {
            if self.submitted.lock().unwrap().decision.is_some() {
                return Ok(text(SUBMITTED_GUIDANCE, true));
            }
            if !self.available() {
                return Ok(text("本轮已结束或已提交。", true));
            }
            guard = self.turn.begin_step_tool(name);
            let outcome=model::tool(&turn, &self.cfg, call).await;
            if turn.auto_ticket.is_some() && work::automatic::active_auto(&turn)? {
                self.offered(&mut turn)?;
                *self.offered_turn.lock().unwrap()=Some(turn.clone());
            }
            outcome
        };
        if self.available() {
            guard.finish(&outcome);
        }
        let result = match outcome {
            Ok(v) => v,
            Err(e) => return Ok(text(&e.message, true)),
        };
        if !self.available() {
            return Err(failed("工具请求已失效"));
        }
        let error = result["ok"] == false || result["error"].is_string();
        if !error && let Some(images)=result["videoImages"].as_array(){
            model::media::guard_call(&turn,&self.cfg,&call)?;
            let mut content=vec![json!({"type":"text","text":model::body(&result)})];
            content.extend(images.iter().map(|s|json!({"type":"image","mimeType":"image/jpeg","data":s})));
            return Ok(json!({"content":content,"isError":false}))
        }
        if !error && name == "read_image" {
            let image = result["image"].clone();
            let root = self.turn.core.root.clone();
            let response = tokio::task::spawn_blocking(move || image_response(&root, &result))
                .await
                .map_err(|_| failed("图片读取任务中断"))?;
            if !self.available() {
                return Err(failed("工具请求已失效"));
            }
            if turn.member().is_some() {
                model::media::guard_call(&turn,&self.cfg,&call)?;
            }
            match response {
                Ok(value) => {
                    if let Some(path) = input["path"].as_str() {
                        self.images.lock().unwrap().insert(path.into(), image);
                    }
                    return Ok(value);
                }
                Err(e) => return Ok(text(&e.message, true)),
            }
        }
        let mut response = text(&continuation::bridge(&turn,&self.cfg,&call,model::body(&result))?, error);
        if !error && turn.mode() == "owner" && name == "group_work"
            && matches!(input["action"].as_str(), Some("publish" | "withdraw"))
        {
            // Keep the first block parseable by recovery and structured callers.
            for note in work::step_notices(&turn)? {
                response["content"].as_array_mut().unwrap().push(json!({"type":"text","text":note}));
            }
        }
        Ok(response)
    }
    async fn dispatch(&self, id: &Value, message: &Value) -> RpcResult {
        let params = &message["params"];
        match required(message, "method")? {
            "initialize" => Ok(json!({"protocolVersion":params["protocolVersion"].as_str()
                .filter(|s|!s.is_empty()).unwrap_or("2025-06-18"),"capabilities":{"tools":{"listChanged":true}},
                "serverInfo":{"name":"aliasagent","version":"1.0.0"}})),
            "ping" => Ok(json!({})),
            "tools/list" => {
                self.listed.store(true, Ordering::Release);
                let mut turn=self.turn.clone();
                let tools=self.advertised(&mut turn)?;
                let count = tools.as_array().map(Vec::len).unwrap_or(0);
                eprintln!(
                    "[native] mcp tools/list member={} count={}",
                    self.turn.member().unwrap_or("-"),
                    count
                );
                *self.offered_turn.lock().unwrap()=Some(turn);
                Ok(json!({"tools":tools}))
            }
            "tools/call" => self.call(id, params).await,
            _ => Err(RpcError::new(-32601, "Method not found")),
        }
    }
}

pub(crate) async fn mcp(core: &Core, token: &str, method: &str, body: &[u8]) -> Response {
    let binding = ACTIVE
        .lock()
        .unwrap()
        .get(token)
        .cloned()
        .filter(|b| Arc::ptr_eq(&core.db, &b.turn.core.db) && b.available());
    if method == "GET" {
        let Some(binding) = binding else {
            return Response::text(403, "Forbidden");
        };
        let Some(events) = binding.notifications.lock().unwrap().as_ref().map(|tx| tx.subscribe()) else {
            return Response::text(403, "Forbidden");
        };
        eprintln!(
            "[native] mcp sse subscribed member={}",
            binding.turn.member().unwrap_or("-")
        );
        let mut response = Response::sse(SseStream {
            events,
            closed: binding.closed.clone(),
            catch_up: TOOLS_CHANGED,
        });
        response.headers["mcp-session-id"] = json!(binding.session_id);
        return response;
    }
    if method != "POST" {
        return Response::text(405, "Method not allowed");
    }
    let error = |id: &Value, code: i64, message: &str| {
        Response::json(
            200,
            json!({"jsonrpc":"2.0","id":id,
        "error":{"code":code,"message":message}}),
        )
    };
    let Ok(message) = serde_json::from_slice::<Value>(body) else {
        return error(&Value::Null, -32700, "Parse error");
    };
    let id = &message["id"];
    if !message.is_object()
        || !message["method"].is_string()
        || !(id.is_null() || id.is_string() || id.is_number())
    {
        return error(&Value::Null, -32600, "Invalid Request");
    }
    let Some(binding) = binding else {
        return error(id, -32001, "未知或失效的 MCP 令牌");
    };
    if id.is_null() {
        return Response::new(202, "application/json", vec![]);
    }
    match binding.dispatch(id, &message).await {
        Ok(result) => {
            let mut response = Response::json(200, json!({"jsonrpc":"2.0","id":id,"result":result}));
            if message["method"] == "initialize" {
                response.headers["mcp-session-id"] = json!(binding.session_id);
            }
            response
        }
        Err(err) => error(id, err.code, &err.message),
    }
}

#[cfg(test)]
mod sse_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[tokio::test]
    async fn standalone_image_on_external_bridge_has_no_group_work_gate() {
        let scratch=crate::native::chat::tests::Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=new_id();
        db(&core).unwrap().execute("INSERT INTO sessions(id,agent_type,kind,created_at,updated_at)
            VALUES(?,'general','single',1,1)",[&sid]).unwrap();
        let mut cfg=model::Config::load(&core,&sid,None).unwrap();
        cfg.provider["kind"]=json!("codex");
        let turn=Turn::begin(&core,&sid,Value::Null).unwrap();
        let file=core.root.join("own.gif");
        std::fs::write(&file,b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3b").unwrap();
        let id=crate::native::resources::import_local(&core,&sid,None,&file).unwrap();
        let (_,defs)=cfg.surface(&turn);
        let guard=Guard::register(&turn,&cfg,&defs);
        guard.start();
        let p=json!({"name":"read_image","arguments":{"path":format!("attachment:{id}")}});
        let response=guard.binding.call(&json!("own"),&p).await.unwrap();
        assert_eq!(response["isError"],false);
        drop(guard);
        turn.finish();
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn external_bridge_visible_image_requires_live_membership_and_policy() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn};
        let scratch=Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let mut config=crate::native::store::load_config(&core).unwrap();
        config["providers"]["P"]["kind"]=json!("codex");
        std::fs::write(&core.config,config.to_string()).unwrap();
        let file=core.root.join("shared.gif");
        std::fs::write(&file,b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3b").unwrap();
        let image=crate::native::resources::import_local(&core,&sid,Some("B"),&file).unwrap();
        db(&core).unwrap().execute("INSERT INTO messages(id,seq,session_id,author,role,content,attachments,created_at)
            VALUES('m',20,?1,'B','assistant','共享',?2,2)",params![sid,json!([{"id":image}]).to_string()]).unwrap();
        let mut turn=work_turn(&core,&sid,"A");
        turn.lease["visibilitySeq"]=json!(20);
        let cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        assert!(cfg.external());
        let (_,defs)=cfg.surface(&turn);
        let guard=Guard::register(&turn,&cfg,&defs);
        guard.start();
        let p=json!({"name":"read_image","arguments":{"path":format!("attachment:{image}")}});
        let first=guard.binding.call(&json!("first"),&p).await.unwrap();
        assert_eq!(first["isError"],false,"{}",first["content"][0]["text"]);
        assert!(first["content"].as_array().unwrap().iter().any(|b|b["type"]=="image"));
        work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":[]})).unwrap();
        assert_eq!(guard.binding.call(&json!("closed"),&p).await.unwrap()["isError"],true);
        work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":null})).unwrap();
        db(&core).unwrap().execute("UPDATE group_members SET history_after_seq=20 WHERE id='A'",[]).unwrap();
        assert_eq!(guard.binding.call(&json!("hidden"),&p).await.unwrap()["isError"],true);
        drop(guard);
        db(&core).unwrap().execute("UPDATE group_members SET history_after_seq=NULL WHERE id='A'",[]).unwrap();
        config["agent_types"]["general"]["input_modalities"]=json!(["text"]);
        std::fs::write(&core.config,config.to_string()).unwrap();
        let text=model::Config::load(&core,&sid,Some("A")).unwrap();
        assert!(text.external() && text.names.iter().any(|n|n=="read_image"));
        crate::native::chat::tests::publish_then_claim(&turn,"text-image","核对图片");
        let (_,defs)=text.surface(&turn);
        let guard=Guard::register(&turn,&text,&defs);
        guard.start();
        let denied=guard.binding.call(&json!("text-only"),&p).await.unwrap();
        assert_eq!(denied["isError"],true);
        assert!(denied["content"][0]["text"].as_str().unwrap().contains("图片输入能力"),"{denied}");
        assert!(denied["content"].as_array().unwrap().iter().all(|v|v["type"]=="text"));
        drop(guard);
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn mcp_registration_bridge_respects_logical_grant_and_rejects_secrets(){
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn,publish_then_claim};
        let scratch=Scratch::new();
        let path=scratch.0.join("config.json");
        let mut settings:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        settings["agent_types"]["general"]["tools"]=json!(["mcp_register"]);
        std::fs::write(&path,settings.to_string()).unwrap();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let t=work_turn(&core,&sid,"A");
        let cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        let (_,defs)=cfg.surface(&t);
        let guard=Guard::register(&t,&cfg,&defs);
        guard.start();
        // Loading a legacy template assigns provider_id before any tool is called.
        let before=std::fs::read(&path).unwrap();
        let p=json!({"name":"mcp_register_http","arguments":{"name":"files","command":"hidden","env":{"private":"private"}}});
        let denied=guard.binding.call(&json!("no_grant"),&p).await.unwrap();
        assert!(denied["isError"]==true && !denied.to_string().contains("hidden"));
        publish_then_claim(&t,"claim","test");
        let result=guard.binding.call(&json!("bad"),&p).await.unwrap();
        assert_eq!(result["isError"],true);
        assert!(result.to_string().contains("transport"),"{result}");
        assert!(!result.to_string().contains("hidden") && !result.to_string().contains("private"));
        assert_eq!(std::fs::read(&path).unwrap(),before);
    }

    #[tokio::test]
    async fn video_path_on_external_bridge() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn,publish_then_claim};
        let scratch=Scratch::new();
        let mut core=crate::native::fixture::core(&scratch.0);
        core.program=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let sid=tracked_group(&core);
        let turn=work_turn(&core,&sid,"A");
        let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        cfg.provider["kind"]=json!("codex");
        let (_,defs)=cfg.surface(&turn);
        let guard=Guard::register(&turn,&cfg,&defs);
        guard.start();
        let frame=guard.binding.catalog.iter().find(|d|d["name"]=="read_video_frames").unwrap();
        assert!(frame["inputSchema"]["properties"]["path"].is_object());
        assert_eq!(frame["inputSchema"]["required"],json!(["start_ms","end_ms"]));
        let original=core.program.join("build/rust-android-emulator-37.3.10/emulator/resources/macroPreviews/Walk_to_image_room.mp4");
        let file=scratch.0.join("视频 1.mp4");
        std::fs::copy(original,file).unwrap();
        let p=json!({"name":"read_video_frames","arguments":{"path":"../视频 1.mp4","start_ms":0,"end_ms":500}});
        assert_eq!(guard.binding.call(&json!("no_grant"),&p).await.unwrap()["isError"],true);
        publish_then_claim(&turn,"check","inspect");
        let result=guard.binding.call(&json!("frames"),&p).await.unwrap();
        assert_eq!(result["isError"],false,"{}",result["content"][0]);
        assert_eq!(result["content"].as_array().unwrap().len(),2);
        assert_eq!(result["content"][1]["mimeType"],"image/jpeg");
        assert!(!result["content"][0]["text"].as_str().unwrap().contains("视频 1.mp4"));
        drop(guard);
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn owner_publish_notices_precede_direct_route_and_follow_live_offers() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn,publish_input,work_call};
        for scenario in ["direct", "mixed", "busy", "withdraw"] {
            let scratch = Scratch::new();
            let core = crate::native::fixture::core(&scratch.0);
            let sid = tracked_group(&core);
            let mut turn = work_turn(&core,&sid,"A");
            turn.lease["mode"] = json!("owner");
            turn.lease["stepId"] = json!("host");
            if scenario == "busy" {
                let mut previous = turn.clone();
                previous.lease["stepId"] = json!("earlier");
                let job = work_call(&previous,"first",publish_input("ongoing")).unwrap();
                let b = work_turn(&core,&sid,"B");
                work_call(&b,"take",json!({"action":"claim","id":job[0]["id"]})).unwrap();
                b.finish();
            }
            let cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
            let (mut system,mut defs) = cfg.surface(&turn);
            work::configure(&turn,&mut system,&mut defs).unwrap();
            assert!(!system.contains("剩余轮次预算"));
            let guard = Guard::register(&turn,&cfg,&defs);
            guard.start();
            let invoke = async |i:i32,name:&str,args:Value| {
                let v = guard.binding.call(&json!(i),&json!({"name":name,"arguments":args})).await.unwrap();
                assert_ne!(v["isError"],true,"{scenario}: {v}");
                v
            };
            let mut input = publish_input("unassigned");
            if matches!(scenario,"mixed"|"busy") {
                input["tasks"].as_array_mut().unwrap().push(json!({"title":"invited","inviteMember":"B"}));
            }
            let result = invoke(1,"group_work",input).await;
            let rows: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert!(rows[0]["id"].is_string());
            assert_eq!(result.to_string().contains("剩余轮次预算"),scenario != "mixed","{scenario}: {result}");
            if scenario == "withdraw" {
                let removed = invoke(2,"group_work",json!({"action":"withdraw","id":rows[0]["id"]})).await;
                assert!(!removed.to_string().contains("剩余轮次预算"));
                assert!(work::step_notices(&turn).unwrap().is_empty());
            }
            if scenario == "direct" {
                invoke(3,"group_route",json!({"pass":true,"message":"","members":[]})).await;
                assert!(guard.decision().is_some());
                assert_eq!(guard.corrections(),0);
            }
            drop(guard);
            turn.finish();
            crate::native::chat::forget(&sid);
        }
    }

    #[tokio::test]
    async fn dispatch_bridge_cannot_route_failed_publication() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn,publish_input};
        let scratch=Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let mut turn=work_turn(&core,&sid,"A");
        turn.lease["mode"]=json!("owner");
        turn.lease["stepId"]=json!("host");
        let cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        let (mut system,mut defs)=cfg.surface(&turn);
        work::configure(&turn,&mut system,&mut defs).unwrap();
        let guard=Guard::register(&turn,&cfg,&defs);
        guard.start();
        let invoke=async |i:i32,name:&str,args:Value| {
            guard.binding.call(&json!(i),&json!({"name":name,"arguments":args})).await.unwrap()
        };
        let mut task=publish_input("审稿");
        task["tasks"][0]["inviteMember"]=json!("absent");
        assert_eq!(invoke(1,"group_work",task.clone()).await["isError"],true);
        assert!(work::dispatch::pending(&turn));
        assert_eq!(guard.binding.advertised(&mut turn.clone()).unwrap(),
            guard.binding.offered(&mut turn.clone()).unwrap());
        assert_ne!(invoke(2,"group_work",json!({"action":"list"})).await["isError"],true);
        assert_eq!(invoke(3,"group_route",json!({"pass":false,"message":"已安排","members":["B"]})).await["isError"],true);
        assert!(guard.decision().is_none());
        task["tasks"][0]["inviteMember"]=json!("B");
        let corrected=invoke(4,"group_work",task).await;
        assert_ne!(corrected["isError"],true,"{corrected}");
        assert!(work::dispatch::silent(&turn).unwrap());
        assert_eq!(work::offers(&turn).unwrap()[0]["invited"],"B");
    }

    #[tokio::test]
    async fn repeated_refusal_limits_bridge_without_spending_delivery_corrections() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core,&sid,"A");
        turn.lease["mode"] = json!("owner");
        let cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
        let (_,defs) = cfg.surface(&turn);
        for choice in ["answer","repeat","empty","pass","invalid","followup_pass"] {
            let guard = Guard::register(&turn,&cfg,&defs);
            guard.start();
            let invoke = async |i: i32| {
                guard.binding.call(&json!(i),&json!({"name":"unlisted","arguments":{}})).await.unwrap()
            };
            let first = invoke(1).await;
            assert_eq!(first["isError"],true);
            assert_eq!(invoke(1).await,first);
            assert!(!guard.closing());
            assert!(guard.needs_followup());
            assert!(!guard.needs_followup());
            if choice == "followup_pass" {
                guard.stop();
                guard.start();
                let mut route = json!({"name":"group_route","arguments":{"message":"","pass":true,"members":[]}});
                assert_eq!(guard.binding.call(&json!(2),&route).await.unwrap()["isError"],true);
                assert!(guard.decision().is_none());
                assert_eq!(guard.corrections(),1);
                route["arguments"] = json!({"message":"暂时无法读取。","pass":false,"members":[]});
                assert_eq!(guard.binding.call(&json!(3),&route).await.unwrap()["isError"],false);
                assert_eq!(guard.decision().unwrap().text,"暂时无法读取。");
                continue;
            }
            let mut events = mcp(&core, &guard.token, "GET", &[]).await.sse.unwrap().events;
            assert_eq!(invoke(2).await["isError"],true);
            assert!(guard.closing());
            assert_eq!(events.try_recv().unwrap(), TOOLS_CHANGED);
            let offered = guard.binding.offered(&mut turn.clone()).unwrap();
            assert_eq!(offered.as_array().unwrap().len(),1);
            assert_eq!(offered[0]["name"],"group_route");
            assert_eq!(guard.binding.advertised(&mut turn.clone()).unwrap(), offered);
            if choice == "answer" {
                let answer=json!({"name":"group_route","arguments":{"message":"当前无法读取音轨。","pass":false,"members":[]}});
                assert_eq!(guard.binding.call(&json!(3),&answer).await.unwrap()["isError"],false);
                assert_eq!(guard.decision().unwrap().text,"当前无法读取音轨。");
            } else {
                let rejected = if choice == "repeat" { invoke(3).await } else {
                    let mut args = json!({"message":" ","pass":choice=="pass","members":[]});
                    if choice == "invalid" { args["pass"] = json!("bad"); }
                    guard.binding.call(&json!(3), &json!({"name":"group_route","arguments":args})).await.unwrap()
                };
                assert_eq!(rejected["isError"],true);
                assert!(guard.decision().is_none());
                assert!(guard.blocked());
                assert_eq!(guard.exhausted().await.message,model::recovery::BLOCKED);
            }
            assert_eq!(guard.corrections(),0);
        }
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn video_generation_on_external_bridge_uses_lease_and_member_identity() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn,publish_then_claim};
        let scratch=Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let turn=work_turn(&core,&sid,"A");
        let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        cfg.provider["kind"]=json!("codex");
        cfg.names=vec!["generate_video".into(),"video_status".into(),"video_cancel".into()];
        let mut data=store::load_config(&core).unwrap();
        data["agent_types"]["general"]["tools"]=json!(cfg.names);
        std::fs::write(&core.config,data.to_string()).unwrap();
        let (_,defs)=cfg.surface(&turn);
        let guard=Guard::register(&turn,&cfg,&defs);
        guard.start();
        for name in &cfg.names{assert!(guard.offers(name),"{name}")}
        let p=json!({"name":"generate_video","arguments":{"prompt":"ocean"}});
        let denied=guard.binding.call(&json!("no"),&p).await.unwrap();
        assert_eq!(denied["isError"],true);
        assert!(denied.to_string().contains("execution_permission_required"),"{denied}");
        publish_then_claim(&turn,"video","ocean");
        let replay=guard.binding.call(&json!("no"),&p).await.unwrap();
        assert_eq!(replay,denied);
        let changed=guard.binding.call(&json!("no"),&json!({"name":"generate_video","arguments":{"prompt":"different"}})).await.unwrap();
        assert_eq!(changed["isError"],true);
        let no_target=guard.binding.call(&json!("yes"),&p).await.unwrap();
        assert!(no_target.to_string().contains("视频生成服务"),"{no_target}");
        data["agent_types"]["general"]["tools"]=json!([]);
        std::fs::write(&core.config,data.to_string()).unwrap();
        let narrowed=guard.binding.dispatch(&json!("relist"),&json!({"method":"tools/list"})).await.unwrap();
        assert!(!narrowed["tools"].as_array().unwrap().iter().any(|definition|definition["name"]=="generate_video"));
        let revoked=guard.binding.call(&json!("revoked"),&p).await.unwrap();
        assert!(revoked.to_string().contains("execution_permission_required"),"{revoked}");
        drop(guard);
        turn.finish();
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn owner_held_ungranted_bridge_hint_and_member_compatibility() {
        use crate::native::chat::tests::{Scratch,tracked_group,work_turn,work_call};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut data = store::load_config(&core).unwrap();
        data["agent_types"]["general"]["tools"] = json!(["read_file", "run_command"]);
        std::fs::write(&core.config, data.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;

        // Owner publishes two works in step p1; A and B claim one each, then both steps end normally.
        let mut publisher = work_turn(&core, &sid, "A");
        publisher.lease["mode"] = json!("owner");
        publisher.lease["stepId"] = json!("publish");
        let jobs = work_call(
            &publisher,
            "pub",
            json!({"action":"publish","tasks":[{"title":"群主任务"},{"title":"成员任务"}]}),
        )
        .unwrap();
        let wid_a = jobs[0]["id"].as_str().unwrap().to_owned();
        let wid_b = jobs[1]["id"].as_str().unwrap().to_owned();
        publisher.finish();

        let mut runner_a = work_turn(&core, &sid, "A");
        runner_a.lease["mode"] = json!("owner");
        runner_a.lease["stepId"] = json!("a-s1");
        work_call(&runner_a, "claim-a", json!({"action":"claim","id":&wid_a})).unwrap();
        work::abort(&runner_a, "step_ended").unwrap();
        runner_a.finish();

        let mut runner_b = work_turn(&core, &sid, "B");
        runner_b.lease["mode"] = json!("reaction");
        runner_b.lease["stepId"] = json!("b-s1");
        work_call(&runner_b, "claim-b", json!({"action":"claim","id":&wid_b})).unwrap();
        work::abort(&runner_b, "step_ended").unwrap();
        runner_b.finish();

        // Owner wakes without continueWorks: bridge refusal gives owner self-renewal wording naming wid_a.
        let mut turn_a = work_turn(&core, &sid, "A");
        turn_a.lease["mode"] = json!("owner");
        turn_a.lease["stepId"] = json!("a-s2");
        let cfg_a = model::Config::load(&core, &sid, Some("A")).unwrap();
        let (mut sys_a, mut defs_a) = cfg_a.surface(&turn_a);
        work::configure(&turn_a, &mut sys_a, &mut defs_a).unwrap();
        defs_a.as_array_mut().unwrap().push(json!({"name":"mcp__demo__read","description":"read","input_schema":{"type":"object"}}));
        let guard_a = Guard::register(&turn_a, &cfg_a, &defs_a);
        guard_a.start();
        let denied = guard_a.binding.call(&json!("a-cmd"), &json!({"name":"run_command","arguments":{"command":"echo hi"}})).await.unwrap();
        assert_eq!(denied["isError"], true);
        let denied_text = denied.to_string();
        assert!(denied_text.contains(&wid_a), "{denied_text}");
        assert!(denied_text.contains("你作为群主"), "{denied_text}");
        assert!(denied_text.contains("group_route"), "{denied_text}");
        assert!(denied_text.contains("members 传空数组 []"), "{denied_text}");
        assert!(denied_text.contains("continueWork"), "{denied_text}");
        assert!(denied_text.contains("continueWorks"), "{denied_text}");
        assert!(!denied_text.contains("请群主"), "{denied_text}");
        // A catalog tool outside the member template keeps the generic refusal, not held-work wording.
        let generic = guard_a.binding.call(&json!("a-mcp"), &json!({"name":"mcp__demo__read","arguments":{}})).await.unwrap();
        assert_eq!(generic["isError"], true);
        let generic_text = generic.to_string();
        assert!(generic_text.contains("execution_permission_required"), "{generic_text}");
        assert!(!generic_text.contains(&wid_a), "{generic_text}");
        drop(guard_a);
        turn_a.finish();

        // Ordinary member B keeps the original member wording and does not get owner self-renewal guidance.
        let mut turn_b = work_turn(&core, &sid, "B");
        turn_b.lease["mode"] = json!("reaction");
        turn_b.lease["stepId"] = json!("b-s2");
        let cfg_b = model::Config::load(&core, &sid, Some("B")).unwrap();
        let (mut sys_b, mut defs_b) = cfg_b.surface(&turn_b);
        work::configure(&turn_b, &mut sys_b, &mut defs_b).unwrap();
        let guard_b = Guard::register(&turn_b, &cfg_b, &defs_b);
        guard_b.start();
        let denied_b = guard_b.binding.call(&json!("b-cmd"), &json!({"name":"run_command","arguments":{"command":"echo hi"}})).await.unwrap();
        assert_eq!(denied_b["isError"], true);
        let denied_b_text = denied_b.to_string();
        assert!(denied_b_text.contains(&wid_b), "{denied_b_text}");
        assert!(denied_b_text.contains("你名下有进行中工作"), "{denied_b_text}");
        assert!(denied_b_text.contains("请用 group_react 说明进展并请群主用 continueWork/continueWorks 续签授权"), "{denied_b_text}");
        assert!(!denied_b_text.contains("group_route"), "{denied_b_text}");
        assert!(!denied_b_text.contains("members 传空数组 []"), "{denied_b_text}");
        drop(guard_b);
        turn_b.finish();
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn catalog_access_follows_policy_binding_and_bridge() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["mode"] = json!("reaction");
        let mut cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
        let (mut system,mut defs) = cfg.surface(&turn);
        work::configure(&turn,&mut system,&mut defs).unwrap();
        db(&core).unwrap().execute("INSERT INTO trusted_work_tools VALUES('trusted')",[]).unwrap();
        defs.as_array_mut().unwrap().push(json!({"name":"mcp__demo__read",
            "description":"read","input_schema":{"type":"object"}}));
        cfg.template["_mcpSources"] = json!({"mcp__demo__read":["trusted",1]});
        let original = defs.as_array().unwrap().len();
        let description = |rows:&Value,name:&str| rows.as_array().unwrap().iter()
            .find(|d|d["name"]==name).unwrap()["description"].as_str().unwrap().to_owned();
        for _ in 0..2 {
            work::describe_access(&turn,&cfg,&mut defs).unwrap();
        }
        assert_eq!(defs.as_array().unwrap().len(),original);
        assert_eq!(description(&defs,"mcp__demo__read"),"【免认领】read");
        assert!(description(&defs,"read_file").starts_with("【免认领】"));
        assert!(description(&defs,"read_image").starts_with("【本群可见附件直读免认领"));
        assert!(!description(&defs,"group_work").contains("任务授权"));
        cfg.template["_mcpSources"]["mcp__demo__read"] = json!(["changed",2]);
        work::describe_access(&turn,&cfg,&mut defs).unwrap();
        assert_eq!(description(&defs,"mcp__demo__read"),"【需当前任务授权】read");
        assert!(description(&defs,"read_file").starts_with("【免认领】"));
        work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":[]})).unwrap();
        work::describe_access(&turn,&cfg,&mut defs).unwrap();
        assert_eq!(description(&defs,"mcp__demo__read"),"【需当前任务授权】read");
        let prefix = "【需先通过 group_work(claim) 认领工单授权】";
        let image = defs.as_array_mut().unwrap().iter_mut().find(|v| v["name"] == "read_image").unwrap();
        image["description"] = json!(format!(
            "【免认领】{prefix}【本群可见附件直读免认领，本机路径和其他服务需任务授权】【需当前任务授权】图片"
        ));
        let guard = Guard::register(&turn,&cfg,&defs);
        let response = guard.binding.dispatch(&json!(1),&json!({"method":"tools/list"})).await.unwrap();
        assert!(!response["tools"].as_array().unwrap().iter()
            .any(|v| v["name"] == "mcp__demo__read"));
        assert_eq!(description(&response["tools"], "read_image"), format!("{prefix}图片"));
        let original = description(&defs, "read_file");
        let plain = original.strip_prefix("【需当前任务授权】").unwrap();
        assert_eq!(description(&response["tools"], "read_file"), format!("{prefix}{plain}"));
        guard.start();
        for name in ["read_file", "mcp__demo__read"] {
            let denied = guard.binding.call(&json!(name), &json!({"name":name,"arguments":{}})).await.unwrap();
            assert_eq!(denied["isError"], true);
            assert!(denied.to_string().contains("execution_permission_required"), "{denied}");
        }
        drop(guard);
        turn.finish();
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn search_hint_from_dll_reaches_both_surfaces() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let scratch = Scratch::new();
        let mut core = crate::native::fixture::core(&scratch.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap().into();
        let sid = tracked_group(&core);
        let turn = work_turn(&core,&sid,"A");
        let mut data=store::load_config(&core).unwrap();
        data["agent_types"]["general"]["tools"]=json!(["glob_file"]);
        std::fs::write(&core.config,data.to_string()).unwrap();
        let cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
        let (_,mut defs) = cfg.surface(&turn);
        work::describe_access(&turn,&cfg,&mut defs).unwrap();
        let guard = Guard::register(&turn,&cfg,&defs);
        guard.start();
        let params = json!({"name":"glob_file","arguments":{"pattern":"../extra/*.txt"}});
        let result = guard.binding.call(&json!("bridge"),&params).await.unwrap();
        assert_eq!(result["isError"],true);
        let retry=guard.binding.call(&json!("bridge"),&params).await.unwrap();
        assert_eq!(retry,result);
        assert_eq!(db(&core).unwrap().query_row("SELECT count(*) FROM work_audit WHERE tool='glob_file'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
        let direct = model::tool(&turn,&cfg,&json!({"name":"glob_file","id":"native","input":params["arguments"]})).await.unwrap();
        assert_eq!(direct["error"],"path traversal not allowed (..)");
        assert!(direct["hint"].as_str().unwrap().contains("root"));
        assert_eq!(result["content"][0]["text"],model::body(&direct));
        std::fs::create_dir_all(core.root.join("extra")).unwrap();
        std::fs::write(core.root.join("extra/a.txt"),"ok").unwrap();
        let corrected = guard.binding.call(&json!("corrected"),
            &json!({"name":"glob_file","arguments":{"root":"../extra","pattern":"*.txt"}})).await.unwrap();
        assert_eq!(corrected["isError"],false, "{corrected}");
        assert!(corrected["content"][0]["text"].as_str().unwrap().contains("a.txt"));
        drop(guard);
        turn.finish();
        crate::native::tools::contexts::stop(&core).await.unwrap();
    }
    #[test]
    fn fifth_shared_correction_exhausts_attempt() {
        let mut state = Submission::default();
        for _ in 0..4 {
            assert!(!state.reject());
        }
        assert!(state.reject());
    }
    #[test]
    fn bridge_allows_external_images_but_not_managed_paths() {
        let root = std::env::temp_dir().join(new_id());
        let bytes = include_bytes!("../../../../../../sidecar/test/fixtures/images/tiny.png");
        for name in ["other", "generated-images", "attachments"] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("image.png");
            std::fs::write(&path, bytes).unwrap();
            let response = image_response(&root, &json!({"image":{"path":path,"width":4,"height":3,"bytes":bytes.len(),"media_type":"image/png"}}));
            if name == "other" {
                assert_eq!(response.unwrap()["content"][1]["data"], STANDARD.encode(bytes));
            } else {
                assert!(response.is_err());
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn attachment_bytes_are_sent_as_an_image_not_in_the_note() {
        let response = image_response(
            std::path::Path::new("."),
            &json!({
                "ok":true,"content":"已读取图片 attachment:id","image":{"path":"attachment:id"},
                "readImageBlock":{"source":{"type":"base64","data":"AA==","media_type":"image/png"}}
            }),
        )
        .unwrap();
        assert_eq!(response["content"][1]["data"], "AA==");
        assert_eq!(response["content"][1]["mimeType"], "image/png");
        assert_eq!(response["content"][0]["text"], "已读取图片 attachment:id");
    }

    #[tokio::test]
    async fn external_bridge_injects_mid_turn_participation_notices_safely() {
        use crate::native::chat::tests::{Scratch, publish_then_claim, tracked_group, work_turn};
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let child = new_id();
        let now = now_ms();
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at)
                 VALUES(?1,'子群','group','general',?2,?2)",
                params![child, now],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('p-a',?1,?2,'A','群主A',1,1,1,0),
                       ('p-b',?1,?2,'B','成员B',1,1,1,0)",
                params![child, sid],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('d-1',?2,'A','ck-1','fp-1','send',?1,'p-a','ts-1',1,'completed',?3),
                       ('d-2',?2,'A','ck-2','fp-2','send',?1,'p-a','ts-2',1,'completed',?3)",
                params![child, sid, now],
            )
            .unwrap();
        }
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["mode"] = json!("owner");
        publish_then_claim(&turn, "coord", "统筹");
        let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        cfg.provider["kind"] = json!("codex");
        let (mut system, mut defs) = cfg.surface(&turn);
        work::configure(&turn, &mut system, &mut defs).unwrap();
        let guard = Guard::register(&turn, &cfg, &defs);
        guard.start();

        // 1. Mid-turn notice for A is appended after content[0] (content[0] stays valid JSON),
        //    while notice for B is strictly isolated from A.
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES('p-a','result','d-1',0,'d-1','completed'),
                       ('p-b','result','d-b',0,'d-b','completed')",
                [],
            )
            .unwrap();
        }
        let res1 = guard
            .binding
            .call(&json!("c1"), &json!({"name":"group_work","arguments":{"action":"list"}}))
            .await
            .unwrap();
        assert_eq!(res1["isError"], false, "{res1}");
        let blocks = res1["content"].as_array().unwrap();
        assert_eq!(blocks.len(), 2, "{res1}");
        let parsed: Value = serde_json::from_str(blocks[0]["text"].as_str().unwrap()).unwrap();
        assert!(parsed.is_array());
        let note = blocks[1]["text"].as_str().unwrap();
        assert!(note.contains("[跨群私有提醒]"), "{note}");
        assert!(note.contains("d-1"), "{note}");
        assert!(!note.contains("d-b"), "{note}");

        // 2. Subsequent call does not duplicate already-staged reminder.
        let res2 = guard
            .binding
            .call(&json!("c2"), &json!({"name":"group_work","arguments":{"action":"list"}}))
            .await
            .unwrap();
        assert_eq!(res2["content"].as_array().unwrap().len(), 1, "{res2}");

        // 3. Notice already consumed via read_back (as group_external_read does) is NOT duplicated.
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES('p-a','result','d-2',0,'d-2','completed')",
                [],
            )
            .unwrap();
            let a = participation::access(&conn, &sid, "A", &child, "read").unwrap();
            participation::read_back(&conn, &a, Some("d-2"), Some("completed"), &[], &[]).unwrap();
        }
        let res3 = guard
            .binding
            .call(&json!("c3"), &json!({"name":"group_work","arguments":{"action":"list"}}))
            .await
            .unwrap();
        assert_eq!(res3["content"].as_array().unwrap().len(), 1, "{res3}");

        // 4. Error / entered_closing MUST NOT inject or stage pending notices.
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES('p-a','result','d-close',0,'d-close','completed')",
                [],
            )
            .unwrap();
        }
        let staged_before = turn.reminders.lock().unwrap().len();
        let err1 = guard
            .binding
            .call(&json!("e1"), &json!({"name":"unlisted","arguments":{}}))
            .await
            .unwrap();
        assert_eq!(err1["isError"], true);
        assert_eq!(turn.reminders.lock().unwrap().len(), staged_before);
        let err2 = guard
            .binding
            .call(&json!("e2"), &json!({"name":"unlisted","arguments":{}}))
            .await
            .unwrap();
        assert_eq!(err2["isError"], true);
        assert!(guard.closing());
        assert_eq!(turn.reminders.lock().unwrap().len(), staged_before);
        assert!(!err2.to_string().contains("d-close"), "{err2}");
        assert!(
            participation::pending(&db(&core).unwrap(), &sid, "A").unwrap(),
            "closing refusal must not swallow pending notice"
        );

        drop(guard);
        turn.finish();
        crate::native::chat::forget(&sid);
    }
}
