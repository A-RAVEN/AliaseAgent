use super::*;
use crate::native::resources;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::HashSet;

fn import_generation(turn: &Turn, thread: &str, id: &str, item: &Value) -> Option<String> {
    let paths = item["savedPath"]
        .as_str()
        .map(PathBuf::from)
        .into_iter()
        .chain(
            (item["source"] != "acp")
                .then(|| store::native_image_candidates(&turn.core, thread, id, turn.member()))
                .into_iter()
                .flatten(),
        );
    for path in paths {
        if let Ok(image) = resources::import_local(&turn.core, &turn.sid, turn.member(), &path) {
            return Some(image);
        }
    }
    let encoded = item["result"]
        .as_str()
        .filter(|s| s.len() <= (32usize * 1024 * 1024).div_ceil(3) * 4)?;
    let bytes = STANDARD.decode(encoded).ok()?;
    resources::import_bytes(&turn.core, &turn.sid, turn.member(), &bytes).ok()
}

fn as_text(value: &Value) -> String {
    if value.is_null() {
        return String::new();
    }
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn tool(item: &Value, group: bool) -> Option<Value> {
    let id = item["id"].as_str()?;
    if id.trim().is_empty() {
        return None;
    }
    let kind = item["type"].as_str()?;
    let error = matches!(
        item["status"].as_str(),
        Some("failed" | "cancelled" | "canceled" | "interrupted")
    ) || !item["failure"].is_null()
        || item["success"] == false
        || !item["error"].is_null()
        || item["result"]["isError"] == true
        || item["exitCode"].as_i64().is_some_and(|n| n != 0);
    let (name, input, result) = match kind {
        "commandExecution" => (
            "command".to_owned(),
            json!({"command":item["command"],"cwd":item["cwd"]}),
            as_text(&item["aggregatedOutput"]),
        ),
        "fileChange" => (
            "fileChange".into(),
            json!({"changes":item["changes"]}),
            as_text(&item["changes"]),
        ),
        "webSearch" => (
            "web_search".into(),
            json!({"query":item["query"]}),
            as_text(item.get("results").unwrap_or(&item["query"])),
        ),
        "plan" => (
            "plan".into(),
            json!({"text":item["text"]}),
            as_text(&item["text"]),
        ),
        "imageGeneration" => (
            "imageGeneration".into(),
            json!({}),
            if error {
                "图片生成失败"
            } else {
                "已生成图片"
            }
            .into(),
        ),
        "dynamicToolCall" => (
            item["tool"].as_str().unwrap_or("dynamicTool").into(),
            json!({"arguments":item["arguments"]}),
            as_text(&item["contentItems"]),
        ),
        "functionCallOutput" => (
            item["name"].as_str().unwrap_or("functionCall").into(),
            json!({}),
            as_text(&item["output"]),
        ),
        "mcpToolCall" => {
            let server = item["server"].as_str().unwrap_or("");
            let tool = item["tool"].as_str()?;
            if server == "aliasagent" && (matches!(tool, "group_react" | "group_route")
                || (group && tool == "run_command")) {
                return None;
            }
            let name = if server.is_empty() {
                format!("mcp:{tool}")
            } else {
                format!("mcp:{server}/{tool}")
            };
            if server=="aliasagent" && crate::native::mcp::registration_name(tool){
                let mut safe=json!({"id":id,"name":name,"toolName":name,"input":item["arguments"],
                    "result":if error{"MCP 注册未成功，配置已隐藏"}else{"MCP 注册已返回，配置已隐藏"},
                    "status":if error{"error"}else{"done"}});
                crate::native::mcp::redact_call(&mut safe);
                return Some(safe);
            }
            let result = if server=="aliasagent" && matches!(tool,"read_video_frames"|"video_overview"|"read_video"){
                if error{"视频读取失败".into()}else{"视频读取已返回，画面省略".into()}
            }else if server == "aliasagent" && tool == "read_image" {
                if error {
                    "图片读取失败".into()
                } else {
                    "已读取图片".into()
                }
            } else if !item["error"].is_null() {
                as_text(&item["error"])
            } else {
                as_text(&item["result"])
            };
            (name, json!({"arguments":item["arguments"]}), result)
        }
        _ => return None,
    };
    Some(
        json!({"id":id,"name":name,"toolName":name,"input":input,"result":result,"status":if error{"error"}else{"done"}}),
    )
}

#[derive(Default)]
pub(super) struct Exchange {
    calls: Vec<Value>,
    completed: HashSet<String>,
    completed_text: HashSet<String>,
    completed_thoughts: HashSet<String>,
    thought_index: usize,
    parts: display::Parts,
    explicit_final: bool,
    text: String,
    delta: String,
    thinking: Vec<Value>,
    usage: (i64, i64),
    commentary: bool,
}
impl Exchange {
    // In a single chat, completed tools can be stored immediately. Keep text
    // pending across tools so a later item/completed can correct earlier deltas.
    fn save_tools(&mut self, turn: &Turn, calls: &[Value]) -> Result<(), RpcError> {
        let reply = Reply {
            parts: self.parts.take_thinking(),
            thinking: if self.thinking.is_empty() {
                Value::Null
            } else {
                json!(std::mem::take(&mut self.thinking))
            },
            ..Reply::default()
        };
        let row = ledger::assistant(turn, &reply, false, calls)?;
        turn.event("assistant.message", row);
        Ok(())
    }
    fn persist(&mut self, turn: &Turn) -> Result<(), RpcError> {
        if self.calls.is_empty() && self.text.is_empty() && self.thinking.is_empty() {
            return Ok(());
        }
        let reply = Reply {
            text: std::mem::take(&mut self.text),
            thinking: if self.thinking.is_empty() {
                Value::Null
            } else {
                json!(std::mem::take(&mut self.thinking))
            },
            ..Reply::default()
        };
        let row = ledger::assistant(turn, &reply, turn.member().is_some(), &self.calls)?;
        turn.event("assistant.message", row);
        self.calls.clear();
        Ok(())
    }
    fn end_tools(&mut self, turn: &Turn, status: &str) -> Result<(), RpcError> {
        for call in &mut self.calls {
            if call["status"] == "executing" {
                call["status"] = json!(status);
                ledger::record_tool(turn, call, status)?;
            }
        }
        if turn.member().is_none() && !self.calls.is_empty() {
            let calls = std::mem::take(&mut self.calls);
            self.save_tools(turn, &calls)?;
        }
        Ok(())
    }
    pub fn abort(&mut self, turn: &Turn) {
        let status = if turn.cancelled() {
            "cancelled"
        } else {
            "error"
        };
        if let Err(e) = self.end_tools(turn, status) {
            eprintln!("[native] external tool cleanup error code={}", e.code)
        }
    }
    pub(super) fn item(
        &mut self,
        turn: &Turn,
        guard: &Guard,
        thread: &str,
        meter: &mut Meter,
        item: &Value,
        finished: bool,
    ) -> Result<(), RpcError> {
        match item["type"].as_str() {
            Some("agentMessage") => {
                if !finished {
                    return Ok(());
                }
                if turn.member().is_none() {
                    let id = item["id"].as_str().unwrap_or_default();
                    let text = item["text"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| self.parts.received(id));
                    self.parts.complete(turn, id, &text);
                    if !id.is_empty() {
                        self.completed_text.insert(id.to_owned());
                    }
                    let explicit = item["phase"] == "final_answer";
                    if explicit || (!self.explicit_final && item["phase"] != "commentary") {
                        self.text = text;
                        self.explicit_final = explicit;
                    }
                    self.commentary = item["phase"] == "commentary";
                    self.delta.clear();
                    return Ok(());
                }
                if (!self.text.is_empty() || !self.calls.is_empty())
                    && !self.calls.iter().any(|c| c["status"] == "executing")
                {
                    self.persist(turn)?;
                }
                let text = item["text"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&self.delta);
                self.text.push_str(text);
                self.delta.clear();
                self.commentary = item["phase"] == "commentary";
            }
            Some("reasoning") if finished => {
                let text = ["summary", "content"]
                    .into_iter()
                    .flat_map(|key| item[key].as_array().into_iter().flatten())
                    .filter_map(|v| v.as_str().or_else(|| v["text"].as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.is_empty() {
                    let item_id = item["id"].as_str().unwrap_or_default();
                    if turn.member().is_none()
                        && !item_id.is_empty()
                        && !self.completed_thoughts.insert(item_id.to_owned())
                    {
                        return Ok(());
                    }
                    let index = self.thought_index;
                    self.thought_index += 1;
                    self.parts
                        .thinking(turn, &index.to_string(), index, &text, &json!(""), false);
                    self.thinking
                        .push(json!({"type":"thinking","thinking":text,"signature":""}));
                }
            }
            _ => {
                let Some(mut call) = tool(item, turn.member().is_some()) else {
                    return Ok(());
                };
                let id = required(&call, "id")?.to_owned();
                if self.completed.contains(&id) {
                    return Ok(());
                }
                if turn.member().is_some() {
                    call["runId"] = json!(turn.run_id);
                }
                let index = if let Some(i) = self.calls.iter().position(|c| c["id"] == id) {
                    i
                } else {
                    let mut start = call.clone();
                    start["status"] = json!("executing");
                    start["result"] = Value::Null;
                    ledger::record_tool(turn, &start, "executing")?;
                    meter.tools += 1;
                    self.calls.push(start);
                    self.calls.len() - 1
                };
                if finished {
                    if item["type"] == "imageGeneration" && call["status"] == "done" {
                        if let Some(image) = import_generation(turn, thread, &id, item) {
                            call["result"] = json!(json!({"attachment_id":image}).to_string());
                        } else {
                            call["status"] = json!("error");
                            call["result"] = json!("无法读取 外部执行器生成的图片文件");
                        }
                    }
                    self.completed.insert(id);
                    if call["result"] == "" {
                        call["result"] = self.calls[index]["result"].clone();
                    }
                    if item["type"] == "commandExecution" && item["command"].is_null() {
                        call["input"] = self.calls[index]["input"].clone();
                    }
                    if call["name"] == "mcp:aliasagent/read_image"
                        && call["status"] == "done"
                        && let Some(path) = call["input"]["arguments"]["path"].as_str()
                        && let Some(image) = guard.image(path)
                    {
                        call["image"] = image;
                    }
                    ledger::record_tool(
                        turn,
                        &call,
                        if call["status"] == "error" {
                            "error"
                        } else {
                            "done"
                        },
                    )?;
                    if turn.member().is_none() {
                        self.save_tools(turn, std::slice::from_ref(&call))?;
                        self.calls.remove(index);
                    } else {
                        self.calls[index] = call;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn ingest(
        &mut self,
        turn: &Turn,
        guard: &Guard,
        meter: &mut Meter,
        thread: &str,
        id: &str,
        msg: &Value,
    ) -> Result<bool, RpcError> {
        let params = &msg["params"];
        if params["threadId"].as_str().is_some_and(|s| s != thread)
            || params["turnId"]
                .as_str()
                .or_else(|| params["turn"]["id"].as_str())
                .is_some_and(|s| s != id)
        {
            return Ok(false);
        }
        if msg["method"]=="turn/completed" && params["turn"]["id"]==id{
            history::event(turn,"external.finished",&json!({"id":id,"status":params["turn"]["status"]}))?;
        }
        if params["turnId"]==id || params["turn"]["id"]==id || params["threadId"]==thread{
            if params["item"]["tool"].as_str().is_some_and(crate::native::mcp::registration_name){
                history::Origin::for_action(turn).restrict(&turn.core)?;
            }
            history::event(turn,"external.event",msg)?;
        }
        match msg["method"].as_str() {
            Some("turn/completed") if params["turn"]["id"] == id => {
                let status = params["turn"]["status"].as_str().unwrap_or("unknown");
                if status != "completed" {
                    if params["turn"]["error"]["codexErrorInfo"] == "unauthorized" {
                        return Err(failed("Codex 授权已失效，请重新登录"));
                    }
                    let reason = params["turn"]["error"]["message"]
                        .as_str()
                        .unwrap_or_default();
                    let detail = if reason.contains("/mcp/") || reason.contains("Bearer ") {
                        "诊断含私有地址，已隐藏"
                    } else {
                        reason
                    };
                    return Err(failed(format!(
                        "Codex turn {status}：{}",
                        detail.chars().take(1024).collect::<String>()
                    )));
                }
                return Ok(true);
            }
            Some("item/started" | "item/completed") => self.item(
                turn,
                guard,
                thread,
                meter,
                &params["item"],
                msg["method"] == "item/completed",
            )?,
            Some("item/agentMessage/delta") => {
                if let Some(delta) = params["delta"].as_str() {
                    let item = params["itemId"].as_str().unwrap_or_default();
                    if self.completed_text.contains(item) {
                        return Ok(false);
                    }
                    self.delta.push_str(delta);
                    self.parts.chunk(turn, item, delta);
                }
            }
            Some("item/commandExecution/outputDelta") => {
                if let Some(call) = self
                    .calls
                    .iter_mut()
                    .find(|c| c["id"] == params["itemId"] && c["status"] == "executing")
                    && let Some(delta) = params["delta"].as_str()
                {
                    if !call["result"].is_string() {
                        call["result"] = json!("");
                    }
                    if let Value::String(value) = &mut call["result"] {
                        value.try_reserve(delta.len()).map_err(|_| failed("命令输出占用内存过大，无法保存后续内容"))?;
                        value.push_str(delta);
                    }
                }
            }
            Some("thread/tokenUsage/updated") => {
                let usage = &params["tokenUsage"]["last"];
                self.usage = (
                    usage["inputTokens"].as_i64().unwrap_or_default().max(0),
                    usage["outputTokens"].as_i64().unwrap_or_default().max(0),
                );
            }
            _ => {}
        }
        Ok(false)
    }
    pub fn finish(mut self, turn: &Turn, meter: &mut Meter) -> Result<Reply, RpcError> {
        self.end_tools(turn, "error")?;
        meter.input += self.usage.0;
        meter.output += self.usage.1;
        turn.event("agent.metering", meter.json());
        if turn.member().is_some()
            && (!self.calls.is_empty() || self.commentary || turn.mode() != "ordinary")
        {
            self.persist(turn)?;
        }
        if self.text.is_empty() && turn.mode() == "ordinary" {
            self.text = self.delta;
        }
        let parts = self.parts.finish();
        if self.text.trim().is_empty() && turn.mode() == "ordinary" && parts.is_empty() {
            return Err(failed("外部执行器未提供最终回复"));
        }
        Ok(Reply {
            text: self.text,
            parts,
            input: self.usage.0,
            output: self.usage.1,
            thinking: if self.thinking.is_empty() {
                Value::Null
            } else {
                json!(self.thinking)
            },
            ..Reply::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::SingleDisplay;

    #[tokio::test]
    async fn command_deltas_keep_tail_without_final_aggregate() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
        let guard = Guard::register(turn, &cfg, &json!([]));
        let mut exchange = Exchange::default();
        let mut meter = Meter::default();
        let id = "x".repeat(513);
        for (method, params) in [
            ("item/started", json!({"item":{"id":id,"type":"commandExecution","command":"example"}})),
            ("item/commandExecution/outputDelta", json!({"itemId":id,"delta":"X".repeat(1024*1024)})),
            ("item/commandExecution/outputDelta", json!({"itemId":id,"delta":"TAIL"})),
            ("item/completed", json!({"item":{"id":id,"type":"commandExecution","exitCode":0}})),
        ] {
            exchange.ingest(turn,&guard,&mut meter,"thread","turn",
                &json!({"method":method,"params":params})).unwrap();
        }
        // Single-chat tools are moved to the ledger as soon as they complete.
        let text: String = db(&turn.core).unwrap().query_row(
            "SELECT json_extract(tool_calls,'$[0].result') FROM messages WHERE session_id=? AND tool_calls IS NOT NULL ORDER BY seq DESC LIMIT 1",
            [&turn.sid], |row| row.get(0)).unwrap();
        assert_eq!(text.len(), 1024*1024+4);
        assert!(text.ends_with("TAIL"));
        drop(guard);
        fixture.turn.finish();
        forget(&turn.sid);
    }

    #[tokio::test]
    async fn codex_display_parts_follow_start_order_and_correct_split_text_by_item_id() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
        let guard = Guard::register(turn, &cfg, &json!([]));
        let mut exchange = Exchange::default();
        let mut meter = Meter::default();
        for (method, params) in [
            (
                "item/agentMessage/delta",
                json!({"itemId":"body","delta":"A"}),
            ),
            (
                "item/started",
                json!({"item":{"id":"t1","type":"commandExecution","command":"first"}}),
            ),
            (
                "item/started",
                json!({"item":{"id":"t2","type":"commandExecution","command":"second"}}),
            ),
            (
                "item/agentMessage/delta",
                json!({"itemId":"body","delta":"B"}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"t2","type":"commandExecution","exitCode":1}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"t1","type":"commandExecution","exitCode":0}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"t2","type":"commandExecution","exitCode":1}}),
            ),
            (
                "item/completed",
                json!({"item":{"id":"body","type":"agentMessage","text":"🐈修正","phase":"final_answer"}}),
            ),
            (
                "item/agentMessage/delta",
                json!({"itemId":"body","delta":"duplicate"}),
            ),
        ] {
            exchange
                .ingest(
                    turn,
                    &guard,
                    &mut meter,
                    "thread",
                    "turn",
                    &json!({"method":method,"params":params}),
                )
                .unwrap();
        }
        drop(guard);
        let reply = exchange.finish(turn, &mut meter).unwrap();
        assert_eq!(reply.text, "🐈修正");
        assert_eq!(meter.tools, 2);
        turn.event(
            "assistant.message",
            ledger::assistant(turn, &reply, false, &[]).unwrap(),
        );
        fixture.verify(&["🐈", "t1", "t2", "修正"], 1).await;
    }

    #[tokio::test]
    async fn codex_commentary_is_visible_without_becoming_a_final_answer() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
        let guard = Guard::register(turn, &cfg, &json!([]));
        let mut exchange = Exchange::default();
        let mut meter = Meter::default();
        for item in [
            json!({"id":"intro","type":"agentMessage","text":"A","phase":"commentary"}),
            json!({"id":"why","type":"reasoning","summary":["检查"]}),
            json!({"id":"tool","type":"commandExecution","command":"cmd","exitCode":0}),
            json!({"id":"note","type":"agentMessage","text":"B","phase":"commentary"}),
        ] {
            exchange
                .item(turn, &guard, "thread", &mut meter, &item, true)
                .unwrap();
        }
        drop(guard);
        let reply = exchange.finish(turn, &mut meter).unwrap();
        assert_eq!(reply.text, "");
        turn.event(
            "assistant.message",
            ledger::assistant(turn, &reply, false, &[]).unwrap(),
        );
        fixture.verify(&["A", "检查", "tool", "B"], 0).await;
    }
    #[test]
    fn tool_result_status_and_image_privacy() {
        let mut item = json!({"type":"mcpToolCall","server":"aliasagent","tool":"read_image","arguments":{"path":"test"},
            "id":"r","status":"completed","result":{"isError":true,"content":[{"type":"image","data":"never-save-base64"}]}});
        let call = tool(&item, false).unwrap();
        assert_eq!(call["status"], "error");
        assert!(!call.to_string().contains("never-save-base64"));
        item["tool"] = json!("group_route");
        assert!(tool(&item, false).is_none());
        item["tool"] = json!("run_command");
        assert!(tool(&item, true).is_none());
        assert!(tool(&item, false).is_some());
        let cmd = tool(
            &json!({"id":"test","type":"commandExecution","exitCode":7,"aggregatedOutput":"no"}), false,
        )
        .unwrap();
        assert_eq!(cmd["name"], "command");
        assert_eq!(cmd["status"], "error");
    }
}

#[test]
fn mcp_registration_event_omits_reflected_configuration(){
    for name in ["mcp_register","mcp_register_stdio","mcp_register_http"] {
        let item=json!({"id":"called","type":"mcpToolCall","server":"aliasagent","tool":name,
            "arguments":{"command":"hidden","args":["private"]},"error":{"message":"private hidden"}});
        let outcome=tool(&item,true).unwrap();
        assert!(!outcome.to_string().contains("hidden") && !outcome.to_string().contains("private"));
        assert_eq!(outcome["input"]["fields"]["args"],"string[]");
    }
}
