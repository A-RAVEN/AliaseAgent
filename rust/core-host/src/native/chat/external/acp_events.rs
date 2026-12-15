use super::*;

/// ACP tool updates are sparse patches. IDs are scoped to this prompt.
#[derive(Default)]
pub(super) struct Stream {
    exchange: events::Exchange,
    tools: HashMap<String, Value>,
    thought: String,
    text: String,
    index: u64,
    usage: Value,
    generated: std::collections::HashSet<String>,
}

pub(super) fn bridge_tool(call: &Value) -> Option<(&str, &Value)> {
    let raw = &call["rawInput"];
    let meta = &call["_meta"];
    for obj in [raw, meta, call] {
        let server = obj
            .get("ServerName")
            .or_else(|| obj.get("serverName"))
            .or_else(|| obj.get("server"))
            .or_else(|| obj.get("server_name"));
        if server.and_then(Value::as_str) == Some("aliasagent") {
            let name = obj
                .get("ToolName")
                .or_else(|| obj.get("toolName"))
                .or_else(|| obj.get("tool"))
                .or_else(|| obj.get("tool_name"))
                .or_else(|| obj.get("name"))?
                .as_str()?;
            return Some((
                name,
                raw.get("Arguments")
                    .or_else(|| raw.get("arguments"))
                    .or_else(|| raw.get("args"))
                    .unwrap_or(raw),
            ));
        }
    }
    let title = call["title"].as_str()?;
    [
        "mcp__aliasagent__",
        "mcp_aliasagent_",
        "aliasagent/",
        "aliasagent.",
    ]
    .iter()
    .find_map(|prefix| title.strip_prefix(prefix).map(|name| (name, raw)))
}

fn merge(target: &mut Value, patch: &Value) {
    if let Some(fields) = patch.as_object() {
        if !target.is_object() {
            *target = json!({})
        }
        for (k, v) in fields {
            if !v.is_null() {
                merge(&mut target[k], v)
            }
        }
    } else {
        *target = patch.clone()
    }
}

fn tool_item(call: &Value) -> Value {
    let raw = &call["rawInput"];
    let title = call["title"]
        .as_str()
        .or_else(|| call["kind"].as_str())
        .unwrap_or("tool");
    let mut item = json!({"id":call["toolCallId"],"status":call["status"]});
    let content = call["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.get("content").unwrap_or(v));
    let mut texts = vec![];
    let mut image = None;
    for block in content {
        match block["type"].as_str() {
            Some("text") => texts.push(block["text"].clone()),
            Some("diff") => texts.push(block.clone()),
            Some("image") => image = block["data"].as_str(),
            _ => {}
        }
    }
    let output = if texts.is_empty() && !call["rawOutput"].is_null() && image.is_none() {
        call["rawOutput"].clone()
    } else {
        json!(texts)
    };
    if let Some((tool, args)) = bridge_tool(call) {
        merge(
            &mut item,
            &json!({"type":"mcpToolCall","server":"aliasagent","tool":tool,"arguments":args,"result":output}),
        );
    } else if matches!(
        title,
        "generate_image" | "image_generation" | "imageGeneration"
    ) {
        merge(
            &mut item,
            &json!({"type":"imageGeneration","source":"acp","result":image,
            "savedPath":call["rawOutput"].get("savedPath").unwrap_or(&call["rawOutput"]["path"])}),
        );
    } else {
        merge(
            &mut item,
            &json!({"type":"dynamicToolCall","tool":title,"arguments":raw,"contentItems":output}),
        );
    }
    item
}

impl Stream {
    pub(super) fn permission(&self, request: &mut Value) {
        let call = &mut request["params"]["toolCall"];
        if let Some(id) = call["toolCallId"].as_str()
            && let Some(previous) = self.tools.get(id)
        {
            let mut fields = previous.clone();
            merge(&mut fields, call);
            *call = fields;
        }
    }
    fn flush(
        &mut self,
        turn: &Turn,
        guard: &Guard,
        meter: &mut Meter,
        sid: &str,
    ) -> Result<(), RpcError> {
        if !self.thought.is_empty() {
            let t = std::mem::take(&mut self.thought);
            self.exchange.item(
                turn,
                guard,
                sid,
                meter,
                &json!({"type":"reasoning","id":new_id(),"summary":[t]}),
                true,
            )?;
        }
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.exchange.item(
                turn,
                guard,
                sid,
                meter,
                &json!({"type":"agentMessage","id":format!("msg-{}",self.index),"text":text}),
                true,
            )?;
            self.index += 1;
        }
        Ok(())
    }
    pub(super) fn update(
        &mut self,
        turn: &Turn,
        guard: &Guard,
        meter: &mut Meter,
        sid: &str,
        u: &Value,
    ) -> Result<(), RpcError> {
        // Don't persist transport credentials in tool arguments or display parts.
        let clean;
        let encoded = u.to_string();
        let u = if encoded.contains(&guard.token) {
            clean = serde_json::from_str::<Value>(&encoded.replace(&guard.token, "[private]"))
                .unwrap_or_default();
            &clean
        } else {
            u
        };
        match u["sessionUpdate"].as_str() {
            Some("agent_thought_chunk") => {
                if !self.text.is_empty() {
                    self.flush(turn, guard, meter, sid)?
                }
                if let Some(s) = u["content"]["text"].as_str() {
                    self.thought.push_str(s)
                }
            }
            Some("agent_message_chunk") => {
                if !self.thought.is_empty() {
                    self.flush(turn, guard, meter, sid)?
                }
                if let Some(s) = u["content"]["text"].as_str() {
                    self.text.push_str(s);
                    self.exchange.ingest(
                        turn,
                        guard,
                        meter,
                        sid,
                        "",
                        &json!({"method":"item/agentMessage/delta",
                        "params":{"itemId":format!("msg-{}",self.index),"delta":s}}),
                    )?;
                } else if u["content"]["type"] == "image" {
                    let data = &u["content"]["data"];
                    let hash = format!(
                        "{:x}",
                        Sha256::digest(data.as_str().unwrap_or_default().as_bytes())
                    );
                    if !self.generated.insert(hash.clone()) {
                        return Ok(());
                    }
                    self.exchange.item(
                        turn,
                        guard,
                        sid,
                        meter,
                        &json!({"type":"imageGeneration","source":"acp",
                        "id":hash,"result":data}),
                        true,
                    )?;
                }
            }
            Some("tool_call" | "tool_call_update") => {
                let Some(id) = u["toolCallId"].as_str() else {
                    return Ok(());
                };
                if !self.tools.contains_key(id) {
                    self.flush(turn, guard, meter, sid)?
                }
                let call = self.tools.entry(id.into()).or_default();
                merge(call, u);
                let done = matches!(
                    call["status"].as_str(),
                    Some("completed" | "failed" | "cancelled")
                );
                let item = tool_item(call);
                if item["type"] == "imageGeneration"
                    && call["status"] == "completed"
                    && let Some(data) = item["result"].as_str()
                {
                    self.generated
                        .insert(format!("{:x}", Sha256::digest(data.as_bytes())));
                }
                self.exchange.item(turn, guard, sid, meter, &item, done)?;
            }
            Some("usage_update") => merge(&mut self.usage, u),
            _ => {}
        }
        Ok(())
    }
    pub(super) fn abort(&mut self, turn: &Turn) {
        self.exchange.abort(turn)
    }
    pub(super) fn finish(
        mut self,
        turn: &Turn,
        guard: &Guard,
        meter: &mut Meter,
        sid: &str,
        result: &Value,
    ) -> Result<Reply, RpcError> {
        self.flush(turn, guard, meter, sid)?;
        if result["usage"].is_object() {
            merge(&mut self.usage, &result["usage"])
        }
        self.exchange.ingest(turn,guard,meter,sid,"",&json!({"method":"thread/tokenUsage/updated","params":{"tokenUsage":{"last":self.usage}}}))?;
        self.exchange.finish(turn, meter)
    }
}
