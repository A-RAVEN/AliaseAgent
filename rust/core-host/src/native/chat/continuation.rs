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

/// Window-derived per-call serialized byte cap for normal-gateway text tool results
/// (worst-case 1 byte ≈ 1 token: max(3% of window, 4096 B), capped by BRIDGE_BYTES).
/// Falls back to BRIDGE_BYTES when window is unknown (<= 0).
pub(super) fn per_call_budget(cfg: &model::Config) -> usize {
    match usize::try_from(cfg.window).ok().filter(|n| *n > 0) {
        Some(window) => (window.saturating_mul(3) / 100).max(4096).min(BRIDGE_BYTES),
        None => BRIDGE_BYTES,
    }
}

/// Window-derived per-turn serialized byte cap across ALL text tool results in a
/// single turn (worst-case 1 byte ≈ 1 token: max(6% of window, 8192 B)).
pub(super) fn per_turn_budget(cfg: &model::Config) -> usize {
    match usize::try_from(cfg.window).ok().filter(|n| *n > 0) {
        Some(window) => (window.saturating_mul(6) / 100)
            .max(8192)
            .min(BRIDGE_BYTES.saturating_mul(2)),
        None => BRIDGE_BYTES.saturating_mul(2),
    }
}

pub(super) fn serialized_text_bytes(s: &str) -> usize {
    serde_json::to_string(s).map_or(s.len().saturating_add(2), |j| j.len())
}

/// Pure, side-effect-free bounded text projection (zero DB writes).
/// Used both as safe fallback for legacy history rows and by L1 summary assembly.
pub(super) fn pure_bounded_text(raw: &str, max_bytes: usize) -> String {
    if serialized_text_bytes(raw) <= max_bytes {
        return raw.to_owned();
    }
    let suffix = format!(" ...[truncated, total {} bytes]", raw.len());
    let suffix_ser = serialized_text_bytes(&suffix);
    if max_bytes <= suffix_ser + 4 {
        let mut limit = raw.floor_char_boundary(max_bytes.saturating_sub(2).min(raw.len()));
        while limit > 0 && serialized_text_bytes(&raw[..limit]) > max_bytes {
            limit = raw.floor_char_boundary(limit.saturating_sub(limit.div_ceil(4).max(1)));
        }
        return raw[..limit].to_owned();
    }
    let target = max_bytes.saturating_sub(suffix_ser);
    let mut limit = raw.floor_char_boundary(target.min(raw.len()));
    while limit > 0 {
        let candidate = format!("{}{}", &raw[..limit], suffix);
        if serialized_text_bytes(&candidate) <= max_bytes {
            return candidate;
        }
        let excess = serialized_text_bytes(&candidate).saturating_sub(max_bytes);
        let step = excess.min(limit.div_ceil(2)).max(1);
        limit = raw.floor_char_boundary(limit.saturating_sub(step));
    }
    suffix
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
    let tool = call["name"]
        .as_str()
        .or_else(|| call["toolName"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("缺少工具名称"))?;
    let run = call["runId"]
        .as_str()
        .or(message)
        .unwrap_or(&t.run_id);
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
    let token = reference(&c, t, call, &body, None)?;
    Ok(page(&body, &token, 0, (available / 2).max(4))?.to_string())
}

fn shrink_json_text_field(
    mut obj: Value,
    field: &str,
    max_serialized_bytes: usize,
    mut on_cut: impl FnMut(&mut Value, usize),
) -> Option<String> {
    let text = obj.get(field)?.as_str()?.to_owned();
    let mut limit = text.floor_char_boundary(max_serialized_bytes.min(text.len()));
    loop {
        obj[field] = json!(&text[..limit]);
        on_cut(&mut obj, limit);
        let candidate = obj.to_string();
        if serialized_text_bytes(&candidate) <= max_serialized_bytes {
            return Some(candidate);
        }
        if limit == 0 {
            return None;
        }
        let excess = serialized_text_bytes(&candidate).saturating_sub(max_serialized_bytes);
        let step = excess.min(limit.div_ceil(2)).max(1);
        limit = text.floor_char_boundary(limit.saturating_sub(step));
    }
}

fn fit_continuation_page(body: &str, token: &str, max_serialized_bytes: usize) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let mut limit = body.floor_char_boundary(max_serialized_bytes.min(body.len()));
    while limit > 0 {
        if let Ok(p) = page(body, token, 0, limit) {
            let s = p.to_string();
            if serialized_text_bytes(&s) <= max_serialized_bytes {
                return Some(s);
            }
            let excess = serialized_text_bytes(&s).saturating_sub(max_serialized_bytes);
            let step = excess.min(limit.div_ceil(2)).max(1);
            limit = body.floor_char_boundary(limit.saturating_sub(step));
        } else {
            return None;
        }
    }
    None
}

/// Universal normal-gateway bounded text projection covering ALL text tools
/// (including paginated tools like `read_tool_result`, `read_spill`, and `read_context_source`).
/// Never overwrites DB originals; never recursively wraps paginated tools.
pub(super) fn project_text_result(
    t: &Turn,
    call: &Value,
    name: &str,
    raw_text: &str,
    message: Option<&str>,
    max_serialized_bytes: usize,
) -> Result<String, RpcError> {
    if serialized_text_bytes(raw_text) <= max_serialized_bytes {
        return Ok(raw_text.to_owned());
    }
    // Paginated tools keep their native cursor and never wrap in another read_tool_result.
    if name == "read_tool_result" {
        if let Ok(parsed) = serde_json::from_str::<Value>(raw_text)
            && parsed.is_object()
            && parsed.get("reference").is_some()
            && parsed.get("text").and_then(Value::as_str).is_some()
        {
            let start_offset = parsed["offset"].as_u64().unwrap_or(0) as usize;
            let total_bytes = parsed["totalBytes"].as_u64().unwrap_or(0) as usize;
            if let Some(shrunk) = shrink_json_text_field(parsed, "text", max_serialized_bytes, |obj, kept| {
                let next = start_offset.saturating_add(kept);
                obj["partial"] = json!(start_offset > 0 || next < total_bytes);
                obj["nextOffset"] = if next < total_bytes { json!(next) } else { Value::Null };
            }) {
                return Ok(shrunk);
            }
        }
        return Ok(pure_bounded_text(raw_text, max_serialized_bytes));
    }
    if name == "read_spill" {
        if let Ok(parsed) = serde_json::from_str::<Value>(raw_text)
            && parsed.is_object()
            && parsed["ok"] == true
            && parsed.get("text").and_then(Value::as_str).is_some()
        {
            let orig_bytes = parsed["bytes_read"].as_u64().unwrap_or(0);
            let total_bytes = parsed["total_bytes"].as_u64().unwrap_or(orig_bytes);
            let start_offset = call["input"]["offset"]
                .as_u64()
                .or_else(|| parsed["next_offset"].as_u64().and_then(|n| n.checked_sub(orig_bytes)))
                .unwrap_or(0);
            if let Some(shrunk) = shrink_json_text_field(parsed, "text", max_serialized_bytes, |obj, kept| {
                let kept_u64 = kept as u64;
                let next = start_offset.saturating_add(kept_u64);
                obj["bytes_read"] = json!(kept_u64);
                obj["next_offset"] = if next < total_bytes { json!(next) } else { Value::Null };
                obj["limit_clamped"] = json!(true);
            }) {
                return Ok(shrunk);
            }
        }
        return Ok(pure_bounded_text(raw_text, max_serialized_bytes));
    }
    if name == "read_context_source" {
        // read_context_source enforces its own JSON-valid <=8192B budget via sourceBudgetBytes
        // (already tightened by per_call_budget at execution time), and continuation::read
        // explicitly rejects it. Never slice a valid <=8192B JSON page mid-string.
        if serialized_text_bytes(raw_text) <= max_serialized_bytes.max(8192) {
            return Ok(raw_text.to_owned());
        }
        return Ok(pure_bounded_text(raw_text, max_serialized_bytes.max(8192)));
    }
    // All other text tools (read_file, grep_file, glob_file, run_command, web_fetch, group_read,
    // group_external_read, mcp__*, read_image text metadata, etc.): save/reuse stable receipt.
    if let Ok(c) = db(&t.core)
        && let Ok(token) = reference(&c, t, call, raw_text, message)
        && let Some(paged) = fit_continuation_page(raw_text, &token, max_serialized_bytes)
    {
        return Ok(paged);
    }
    Ok(pure_bounded_text(raw_text, max_serialized_bytes))
}

fn reference(
    c: &Connection,
    t: &Turn,
    call: &Value,
    body: &str,
    message: Option<&str>,
) -> Result<String, RpcError> {
    let id = required(call, "id")?;
    let name = call["name"]
        .as_str()
        .or_else(|| call["toolName"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("缺少工具名称"))?;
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
    let scope=json!({"binding":call["serviceBinding"]});
    if name.starts_with("mcp__") && !scope["binding"].is_string(){return Err(invalid("旧结果缺少原服务身份"));}
    save(c,t,call,body,scope,message)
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
        result["excessBytes"]=json!(wire_bytes-crate::gateway::MAX_REQUEST_BYTES);
    }
    Ok(())
}
