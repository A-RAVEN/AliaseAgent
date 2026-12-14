//! One capability per process and turn. A process can never choose the session,
//! workspace, member or tool catalog by changing the JSON-RPC arguments.
use super::*;
use crate::native::resources::Response;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Notify;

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
struct Binding {
    turn: Turn,
    cfg: model::Config,
    catalog: Vec<Value>,
    active: AtomicBool,
    started: AtomicBool,
    submitted: Mutex<Submission>,
    images: Mutex<HashMap<String, Value>>,
    exhausted: Notify,
    listed: AtomicBool,
}
pub(super) struct Guard {
    pub token: String,
    binding: Arc<Binding>,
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
            catalog.push(json!({"name":"group_react","description":"群成员提交发言，主持轮请使用 group_route。",
                "inputSchema":{"type":"object","properties":{"pass":{"type":"boolean"},"message":{"type":"string"},
                "attachment_ids":{"type":"array","items":{"type":"string"}}},"required":["pass"]}}));
        }
        let binding = Arc::new(Binding {
            turn: turn.clone(),
            cfg: cfg.clone(),
            catalog,
            active: AtomicBool::new(true),
            started: AtomicBool::new(false),
            submitted: Mutex::default(),
            images: Mutex::default(),
            exhausted: Notify::new(),
            listed: AtomicBool::new(false),
        });
        ACTIVE
            .lock()
            .unwrap()
            .insert(token.clone(), binding.clone());
        Self { token, binding }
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
            state.reject()
        } else {
            state.corrections > 4
        }
    }
    pub async fn exhausted(&self) {
        self.binding.exhausted.notified().await;
    }
    pub fn image(&self, path: &str) -> Option<Value> {
        self.binding.images.lock().unwrap().get(path).cloned()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.binding.active.store(false, Ordering::Release);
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

fn image_response(workspace: &std::path::Path, result: &Value) -> RpcResult {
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
    if !path.is_absolute()
        || !path.canonicalize()?.starts_with(workspace.canonicalize()?)
        || !path.is_file()
        || path.metadata()?.len() > max
    {
        return Err(invalid("图片路径不可用或超出工作区"));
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
        let result = match parsed {
            Ok(decision) => {
                state.decision = Some(decision);
                text("已记录本轮提交。", false)
            }
            Err(reason) => {
                if state.reject() {
                    self.exhausted.notify_one();
                    text("已用完本次自动纠正机会。", true)
                } else {
                    text(&format!("请修正 {expected} 参数。{reason}"), true)
                }
            }
        };
        state.receipts.insert(key, result.clone());
        result
    }
    async fn call(&self, id: &Value, params: &Value) -> RpcResult {
        if !self.available() || !self.started.load(Ordering::Acquire) {
            return Ok(text("当前没有有效的工具请求。", true));
        }
        self.turn.validate(&*db(&self.turn.core)?)?;
        let name = required(params, "name")?;
        let input = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let call = json!({"name":name,"input":input,"id":id.to_string()});
        if matches!(name, "group_react" | "group_route") {
            return Ok(self.submit(id, &call));
        }
        if !input.is_object() || !self.catalog.iter().any(|item| item["name"] == name) {
            return Ok(text("本轮未授权该工具或工具参数无效。", true));
        }
        let mut turn = self.turn.clone();
        turn.work_execution = work::snapshot(&turn)?;
        let outcome = if matches!(name, "group_send" | "group_read" | "group_work")
            && turn.member().is_some()
        {
            let state = self.submitted.lock().unwrap();
            if state.decision.is_some() || !self.available() {
                return Ok(text("本轮已结束或已提交。", true));
            }
            if name == "group_work" {
                work::manage(&turn, &call)
            } else {
                speech::call(&turn, &call)
            }
        } else {
            model::tool(&turn, &self.cfg, &call).await
        };
        let result = match outcome {
            Ok(v) => v,
            Err(e) => return Ok(text(&e.message, true)),
        };
        if !self.available() {
            return Err(failed("工具请求已失效"));
        }
        let error = result["ok"] == false || result["error"].is_string();
        if !error && name == "read_image" {
            let workspace = self.cfg.workspace.clone();
            let image = result["image"].clone();
            let response = tokio::task::spawn_blocking(move || image_response(&workspace, &result))
                .await
                .map_err(|_| failed("图片读取任务中断"))?;
            if !self.available() {
                return Err(failed("工具请求已失效"));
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
        Ok(text(&model::body(&result), error))
    }
    async fn dispatch(&self, id: &Value, message: &Value) -> RpcResult {
        let params = &message["params"];
        match required(message, "method")? {
            "initialize" => Ok(json!({"protocolVersion":params["protocolVersion"].as_str()
                .filter(|s|!s.is_empty()).unwrap_or("2025-06-18"),"capabilities":{"tools":{}},
                "serverInfo":{"name":"aliasagent","version":"1.0.0"}})),
            "ping" => Ok(json!({})),
            "tools/list" => {
                self.listed.store(true, Ordering::Release);
                Ok(json!({"tools":self.catalog}))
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
        return if binding.is_some() {
            Response::sse()
        } else {
            Response::text(403, "Forbidden")
        };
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
        Ok(result) => Response::json(200, json!({"jsonrpc":"2.0","id":id,"result":result})),
        Err(err) => error(id, err.code, &err.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fifth_shared_correction_exhausts_attempt() {
        let mut state = Submission::default();
        for _ in 0..4 {
            assert!(!state.reject());
        }
        assert!(state.reject());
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
}
