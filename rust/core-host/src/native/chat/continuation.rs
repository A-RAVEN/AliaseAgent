//! Keep completed effects separate from delivery. A cursor never executes a tool.
use super::*;

// The model snapshot, never the later catalog, identifies the service.
pub(super) fn stamp(call: &mut Value, cfg: &model::Config) {
    if let Some(name) = call["name"]
        .as_str()
        .filter(|name| name.starts_with("mcp__"))
    {
        call["serviceBinding"] = cfg.template["_mcpSources"][name][0].clone();
    }
}

const BRIDGE_BYTES: usize = crate::gateway::MAX_REQUEST_BYTES / 12;
fn bridge_capacity(cfg: &model::Config) -> usize {
    usize::try_from(cfg.window)
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(BRIDGE_BYTES)
        .min(BRIDGE_BYTES)
}

pub(super) fn definition() -> Value {
    json!({"name":"read_tool_result","description":"只读续取本成员的工具原文。传入返回的 reference 和 nextOffset（字节），从头读取用 0。按 nextOffset 继续，按顺序拼接 text 后再解析原数据。不会重复执行。","input_schema":{"type":"object","properties":{"reference":{"type":"string"},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1}},"required":["reference","offset"],"additionalProperties":false}})
}

pub(super) fn save(
    c: &Connection,
    t: &Turn,
    call: &Value,
    body: &str,
    scope: Value,
    message: Option<&str>,
) -> Result<String, RpcError> {
    let id = required(call, "id")?;
    let tool = required(call, "name")?;
    let run = call["runId"].as_str().unwrap_or(&t.run_id);
    let rev = t.lease["configRevision"].to_string();
    let token = digest(&json!([
        t.sid,
        t.member(),
        rev,
        run,
        id,
        tool,
        scope,
        format!("{:x}", Sha256::digest(body.as_bytes()))
    ]));
    c.execute("INSERT OR IGNORE INTO tool_deliveries(token,sid,member,revision,run,call_id,tool,scope,body,message)
        VALUES(?,?,?,?,?,?,?,?,?,?)",params![token,t.sid,t.member(),rev,run,id,tool,scope.to_string(),message.is_none().then_some(body),message])?;
    Ok(token)
}

fn page(body: &str, token: &str, offset: usize, limit: usize) -> RpcResult {
    if offset >= body.len() || !body.is_char_boundary(offset) || limit == 0 {
        return Err(invalid("无效的结果位置"));
    }
    let end = body.floor_char_boundary(offset.saturating_add(limit).min(body.len()));
    if end <= offset {
        return Err(invalid("本页放不下一个字符，请增加读取长度"));
    }
    Ok(
        json!({"partial":offset>0 || end<body.len(),"reference":token,"offset":offset,"nextOffset":(end<body.len()).then_some(end),
        "totalBytes":body.len(),"text":&body[offset..end],"tool":"read_tool_result"}),
    )
}

fn locate(c: &Connection, t: &Turn, token: &str) -> RpcResult {
    t.validate(c)?;
    let row=c.query_row("SELECT tool,scope,call_id,body,message,run FROM tool_deliveries WHERE token=? AND sid=? AND member IS ? AND revision=?",
        params![token,t.sid,t.member(),t.lease["configRevision"].to_string()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,Option<String>>(4)?,r.get::<_,String>(5)?)))
        .optional()?.ok_or_else(||invalid("结果已失效或无权读取"))?;
    let (tool, scope, id, body, message, run) = row;
    let scope: Value = serde_json::from_str(&scope)?;
    if tool == "group_external_read" {
        let a = cross::access(c, t, &scope, "read")?;
        if a != scope["participant"]
            || scope["execution"] != json!(t.work_execution)
            || (scope["jobs"] == true
                && store::cross::owner(c, required(&scope, "groupId")?)?.as_deref()
                    != a["id"].as_str())
        {
            return Err(invalid("跨群读取授权已变更"));
        }
    }
    let body = if let Some(body) = body {
        body
    } else {
        c.query_row("SELECT j.value ->> '$.result' FROM messages m,json_each(m.tool_calls) j
        WHERE m.id=? AND m.session_id=? AND m.author IS ? AND j.value ->> '$.id'=? AND m.role='assistant'",
        params![message,t.sid,t.member(),id],|r|r.get::<_,String>(0)).optional()?.ok_or_else(||invalid("原始消息已失效"))?
    };
    let expected = digest(&json!([
        t.sid,
        t.member(),
        t.lease["configRevision"].to_string(),
        run,
        id,
        tool,
        scope,
        format!("{:x}", Sha256::digest(body.as_bytes()))
    ]));
    if expected != token {
        return Err(invalid("结果版本已改变"));
    }
    Ok(json!({"body":body,"tool":tool,"binding":scope["binding"]}))
}

pub(super) fn read(t: &Turn, cfg: &model::Config, call: &Value) -> RpcResult {
    let p = &call["input"];
    let token = required(p, "reference")?;
    let offset = p["offset"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| invalid("无效的结果位置"))?;
    let c = db(&t.core)?;
    let saved = locate(&c, t, token)?;
    let name = required(&saved, "tool")?;
    if !matches!(name, "group_work" | "group_read") {
        if !cfg.names.iter().any(|n| n == name) || name == "read_context_source" {
            return Err(invalid("原工具授权已失效"));
        }
        if name.starts_with("mcp__")
            && (saved["binding"].is_null()
                || saved["binding"] != json!(super::super::mcp::bindings().get(name)))
        {
            return Err(invalid("服务身份已改变"));
        }
        if t.member().is_some() {
            work::recheck_locked(t, saved["binding"].as_str().unwrap_or(name), &c)?;
        }
    }
    let available = call["pageBytes"]
        .as_u64()
        .unwrap_or_else(|| (bridge_capacity(cfg) / 2).max(4) as u64);
    let limit = match p.get("limit") {
        Some(v) => v.as_u64().ok_or_else(|| invalid("无效读取长度"))?,
        None => available,
    };
    let size = limit
        .min(available)
        .min(crate::gateway::MAX_REQUEST_BYTES as u64 / 12);
    let v = page(required(&saved, "body")?, token, offset, size as usize)?;
    Ok(json!({"ok":true,"content":v.to_string()}))
}

// The envelope itself must fit after JSON escaping. The external bridge has
// no running context estimate, so also respect its configured window.
pub(super) fn bridge(
    t: &Turn,
    cfg: &model::Config,
    call: &Value,
    body: String,
) -> Result<String, RpcError> {
    let available = bridge_capacity(cfg);
    if body.len() <= available || call["name"] == "read_tool_result" {
        return Ok(body);
    }
    let c = db(&t.core)?;
    t.validate(&c)?;
    let token = reference(&c, t, call, &body, true)?;
    Ok(page(&body, &token, 0, (available / 2).max(4))?.to_string())
}

fn reference(
    c: &Connection,
    t: &Turn,
    call: &Value,
    body: &str,
    bridge: bool,
) -> Result<String, RpcError> {
    let id = required(call, "id")?;
    let name = required(call, "name")?;
    // Group reads are receipted before consumption, including the access stamp.
    if matches!(name, "group_read" | "group_external_read") {
        let mut q=c.prepare("SELECT d.token FROM tool_deliveries d WHERE d.sid=? AND d.member IS ? AND d.call_id=? AND d.tool=? AND d.revision=?
            AND (d.body=? OR EXISTS(SELECT 1 FROM messages m,json_each(m.tool_calls) j WHERE m.id=d.message AND j.value ->> '$.id'=d.call_id AND j.value ->> '$.result'=?)) ORDER BY rowid DESC")?;
        return q
            .query_row(
                params![
                    t.sid,
                    t.member(),
                    id,
                    name,
                    t.lease["configRevision"].to_string(),
                    body,
                    body
                ],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| invalid("原读取回执不可用"));
    }
    let mut scope = json!({"binding":call["serviceBinding"]});
    if bridge {
        return save(c, t, call, body, scope, None);
    }
    let (message,run,binding)=c.query_row("SELECT m.id,j.value ->> '$.runId', j.value ->> '$.serviceBinding' FROM messages m,json_each(m.tool_calls) j WHERE m.session_id=? AND m.author IS ? AND m.role='assistant' AND j.value ->> '$.id'=? AND j.value ->> '$.result'=? ORDER BY m.seq DESC LIMIT 1",
        params![t.sid,t.member(),id,body],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?))).optional()?.ok_or_else(||invalid("未找到原始工具消息"))?;
    if name.starts_with("mcp__") && binding.is_none() {
        return Err(invalid("旧结果缺少原服务身份"));
    }
    scope["binding"] = json!(binding);
    let mut saved = call.clone();
    saved["runId"] = json!(run.unwrap_or_else(|| message.clone()));
    save(c, t, &saved, body, scope, Some(&message))
}

// Only replace a body if the complete request actually exceeds its budget.
// Re-measure after each reduction, including images and the reference itself.
pub(super) fn reduce(t: &Turn, messages: &mut [Value], defs: &Value) -> Result<bool, RpcError> {
    if !defs
        .as_array()
        .is_some_and(|a| a.iter().any(|d| d["name"] == "read_tool_result"))
    {
        return Ok(false);
    }
    let mut calls = HashMap::new();
    let mut candidates = vec![];
    for (i, m) in messages.iter().enumerate() {
        for (j, b) in m["content"].as_array().into_iter().flatten().enumerate() {
            if b["type"] == "tool_use" {
                calls.insert(b["id"].clone(), b.clone());
            }
            if b["type"] == "tool_result"
                && let Some(raw) = b["content"].as_str()
                && let Some(call) = calls.get(&b["tool_use_id"])
                && call["name"] != "read_context_source"
            {
                candidates.push((raw.len(), i, j, call.clone()));
            }
        }
    }
    candidates.sort_unstable_by_key(|v| std::cmp::Reverse(v.0));
    for (size, i, j, call) in candidates {
        if size < 4 {
            break;
        }
        let text = &mut messages[i]["content"][j]["content"];
        let raw = text.as_str().unwrap();
        // A previously delivered partial page may itself have to shrink as the
        // conversation grows. Never nest references or advance past hidden bytes.
        if let Ok(mut v) = serde_json::from_str::<Value>(raw)
            && v["tool"] == "read_tool_result"
            && v["reference"].is_string()
            && (call["name"]=="read_tool_result" || db(&t.core)?.query_row(
                "SELECT EXISTS(SELECT 1 FROM tool_deliveries WHERE sid=? AND member IS ? AND call_id=? AND token=? AND revision=?)",
                params![t.sid,t.member(),call["id"].as_str(),v["reference"].as_str(),t.lease["configRevision"].to_string()],|r|r.get::<_,bool>(0))?)
            && let Some(s) = v["text"].as_str()
        {
            let n = s.floor_char_boundary(s.len() / 2);
            if s.is_empty() || (n == 0 && call["name"] == "read_tool_result") {
                continue;
            }
            let next = v["offset"]
                .as_u64()
                .unwrap_or_default()
                .saturating_add(n as u64);
            v["text"] = json!(&s[..n]);
            v["nextOffset"] = json!(next);
            v["partial"] = json!(true);
            if v.to_string().len() >= size {
                continue;
            }
            *text = json!(v.to_string());
            return Ok(true);
        }
        if call["name"] == "read_tool_result"
            || size < page("x", &"0".repeat(64), 0, 1)?.to_string().len()
        {
            continue;
        }
        let Ok(token) = reference(&*db(&t.core)?, t, &call, raw, false) else {
            continue;
        };
        let mut v = page(raw, &token, 0, size / 3)?;
        if v.to_string().len() >= size {
            v["text"] = json!("");
            v["nextOffset"] = json!(0);
            if v.to_string().len() >= size {
                continue;
            }
        }
        *text = json!(v.to_string());
        return Ok(true);
    }
    Ok(false)
}

pub(super) fn check_wire(
    cfg: &model::Config,
    system: &str,
    messages: &[Value],
    defs: &Value,
    result: &mut Value,
) -> Result<(), RpcError> {
    let wire_bytes = model::media::wire_size(cfg, system, defs, messages)?;
    if wire_bytes > crate::gateway::MAX_REQUEST_BYTES {
        result["fits"] = json!(false);
    }
    Ok(())
}
