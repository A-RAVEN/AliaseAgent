use super::*;
use sha2::{Digest, Sha256};

fn decode(raw: &Option<String>) -> Value {
    raw.as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null)
}

fn message(row: &Row<'_>) -> rusqlite::Result<Value> {
    let s = |key: &str| row.get::<_, Option<String>>(key);
    let n = |key: &str| row.get::<_, Option<i64>>(key);
    let mut result = json!({
        "id":s("id")?, "sessionId":s("session_id")?, "seq":row.get::<_,i64>("seq")?,
        "role":s("role")?, "content":s("content")?, "author":s("author")?,
        "createdAt":n("created_at")?, "visibility":s("visibility")?,
        "tokenCount":n("token_count")?, "outputTokenCount":n("output_token_count")?
    });
    if let Ok(Some(client)) = s("client_send_id") {
        result["clientSendId"] = json!(client);
        result["hasProcess"] = json!(row.get::<_,bool>("has_process")?);
    }
    for (key, col) in [("toolCalls", "tool_calls"), ("thinking", "thinking_json")] {
        let raw = s(col)?;
        result[key] = decode(&raw);
        if raw.is_some() && result[key].is_null() {
            result[format!("{key}Raw")] = json!(raw);
        }
    }
    let parts = s("display_parts")?;
    if parts.is_some() {
        let part = decode(&parts);
        if part["imagesSupportedAtSend"].is_boolean() {
            result["imagesSupportedAtSend"] = part["imagesSupportedAtSend"].clone();
        } else {
            result["displayParts"] = part;
        }
    }
    let mut ids = vec![];
    let mut paths = vec![];
    if let Value::Array(links) = decode(&s("attachments")?) {
        for link in links {
            if let Some(id) = link["id"].as_str().filter(|s| !s.is_empty()) {
                ids.push(id.to_owned());
            } else if let Some(path) = link["path"].as_str().filter(|s| !s.is_empty()) {
                paths.push(path.to_owned());
            } else {
                ids.clear();
                paths.clear();
                break;
            }
        }
    }
    result["attachments"] = json!(paths);
    let (videos,ids):(Vec<_>,Vec<_>)=ids.into_iter().partition(|s|s.starts_with("vid_"));
    if !videos.is_empty(){result["videoIds"]=json!(videos);}
    if !ids.is_empty() {
        result["attachment_ids"] = json!(ids);
    }
    Ok(result)
}

const DETAIL: [&str; 5] = [
    "input",
    "result",
    "resultPreview",
    "hunks",
    "resultSections",
];

fn detail_ref(call: &Value) -> Option<String> {
    call["id"].as_str()?;
    // Preserve the legacy field order for stable references across reloads.
    let encoded = format!(
        "{{{}}}",
        DETAIL
            .iter()
            .filter(|&&k| !call[k].is_null())
            .map(|&k| format!("\"{k}\":{}", call[k]))
            .collect::<Vec<_>>()
            .join(",")
    );
    (encoded.encode_utf16().count() > 1000)
        .then(|| format!("{:x}", Sha256::digest(encoded.as_bytes())))
}

// Only the adapter's numeric terminal markers may be appended to a preview.
// A lookalike in command output must not pull a long or private section back in.
fn command_marker(result: &str) -> Option<&str> {
    let lower = result.to_ascii_lowercase();
    for (prefix, suffix, negative) in [
        ("[timed out after ", "ms]", false),
        ("[exit code: ", "]", true),
    ] {
        for (i, _) in lower.match_indices(prefix) {
            let mut start = i + prefix.len();
            if negative && lower[start..].starts_with('-') {
                start += 1;
            }
            let count = lower[start..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            if count > 0 && lower[start + count..].starts_with(suffix) {
                return Some(&result[i..start + count + suffix.len()]);
            }
        }
    }
    None
}

fn compact_call(call: &mut Value, message_id: Option<&str>) {
    let Some(reference) = detail_ref(call) else {
        return;
    };
    let result = field(call, "result").to_owned();
    let mut preview = call["resultPreview"]
        .as_str()
        .unwrap_or(&result)
        .chars()
        .take(160)
        .collect::<String>();
    if matches!(
        call["toolName"]
            .as_str()
            .unwrap_or_else(|| field(call, "name")),
        "command" | "run_command" | "mcp:aliasagent/run_command"
    ) && let Some(marker) = command_marker(&result)
        && !preview.contains(marker)
    {
        preview.push('\n');
        preview.push_str(marker);
    }
    if let Some(obj) = call.as_object_mut() {
        for key in DETAIL {
            if key == "result"
                && obj.get(key).is_some_and(Value::is_string)
                && result.encode_utf16().count() <= 300
            {
                continue;
            }
            obj.remove(key);
        }
    }
    call["detailRef"] = json!(reference);
    if let Some(id) = message_id {
        call["detailMessageId"] = json!(id);
    }
    if !preview.is_empty() {
        call["resultPreview"] = json!(preview);
    }
}

pub(super) fn query(db: &Connection, p: &Value, id: &str, group: bool) -> RpcResult {
    let size = p["pageSize"]
        .as_i64()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid("pageSize 必填且必须是正整数"))?;
    let cursor = |k: &str| {
        if p[k].is_null() {
            Ok(None)
        } else {
            p[k].as_i64()
                .map(Some)
                .ok_or_else(|| invalid(format!("{k} 必须是整数")))
        }
    };
    let after = cursor("cursor")?;
    let before = cursor("before")?;
    if after.is_some() && before.is_some() {
        return Err(invalid("cursor 与 before 不能同时出现"));
    }
    let anchor = optional(p, "anchor")?.unwrap_or("tail");
    if !matches!(anchor, "head" | "tail") {
        return Err(invalid("anchor 只能是 tail 或 head"));
    }
    let forward = after.is_some() || (before.is_none() && anchor == "head");
    let order = if forward { "ASC" } else { "DESC" };
    let association = if group {
        format!(", (SELECT client_send_id FROM send_receipts WHERE session_id=?1 AND kind='group'
            AND user_seq=messages.seq AND messages.role='user' LIMIT 1) AS client_send_id,
            EXISTS(SELECT 1 FROM send_receipts r JOIN group_task_evidence e
            ON e.group_id=r.session_id AND e.client_send_id=r.client_send_id
            WHERE r.session_id=?1 AND r.kind='group' AND r.user_seq=messages.seq AND messages.role='user'
            AND {}) AS has_process", super::super::chat::PROCESS_EVIDENCE)
    } else { String::new() };
    let mut q=db.prepare(&format!("SELECT *{association} FROM messages WHERE session_id=?1 AND visibility!='work-event' AND (?2 IS NULL OR seq>?2) AND (?3 IS NULL OR seq<?3) ORDER BY seq {order} LIMIT ?4"))?;
    let mut page = q
        .query_map(params![id, after, before, size], message)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !forward {
        page.reverse();
    }
    let (mut prev, mut next) = (None, None);
    if let (Some(first), Some(last)) = (page.first(), page.last()) {
        let start = first["seq"]
            .as_i64()
            .ok_or_else(|| internal("消息缺少 seq"))?;
        let end = last["seq"]
            .as_i64()
            .ok_or_else(|| internal("消息缺少 seq"))?;
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=? AND visibility!='work-event' AND seq<?)",
            params![id, start],
            |r| r.get::<_, bool>(0),
        )? {
            prev = Some(start);
        }
        if (forward && page.len() as i64 == size)
            || (!forward
                && db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=? AND visibility!='work-event' AND seq>?)",
                    params![id, end],
                    |r| r.get::<_, bool>(0),
                )?)
        {
            next = Some(end);
        }
    }
    let mut anchor=db.prepare_cached("SELECT position,activity_order FROM group_activities WHERE group_id=? AND member_id=? AND run_id=? AND call_id=? AND position>=0")?;
    for m in &mut page {
        let private = group && m["visibility"] == "private-to-author";
        let author = field(m, "author").to_owned();
        let msg_id = field(m, "id").to_owned();
        if let Some(calls) = m["toolCalls"].as_array_mut() {
            for call in calls {
                if private {crate::native::video::annotate(db,id,&author,call)?;}
                if private && call["runId"].is_string() && call["id"].is_string() {
                    if let Some((position, order)) = anchor
                        .query_row(
                            params![id, author, field(call, "runId"), field(call, "id")],
                            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                        )
                        .optional()?
                    {
                        call["startedAfterSeq"] = json!(position);
                        call["startOrder"] = json!(order);
                    }
                }
                if p["compact"] == true {
                    compact_call(call, Some(&msg_id));
                }
            }
        }
    }
    let mut out =
        json!({"sessionId":id,"pageSize":size,"messages":page,"prevCursor":prev,"nextCursor":next});
    if group {
        let updates = super::super::chat::presentation::annotate(db,id,out["messages"].as_array_mut().unwrap(),&p["presentationFor"]);
        if !p["presentationFor"].is_null() { out["presentationUpdates"] = updates; }
        let upper = before.or_else(|| {
            if forward {
                next.and_then(|s| s.checked_add(1))
            } else {
                None
            }
        });
        // Work records share the sequence space, but never consume a chat
        // page or appear as a speaker. Include gaps between adjacent pages.
        let mut events = db.prepare_cached(&format!(
            "{} AND (?2 IS NULL OR m.seq>?2) AND (?3 IS NULL OR m.seq<?3) ORDER BY m.seq",
            super::super::chat::WORK_PROJECTION))?;
        let records = events.query_map(params![id, after.or(prev), upper], |r| r.get::<_,String>(0))?
            .map(|line| Ok(serde_json::from_str::<Value>(&line?)?))
            .collect::<Result<Vec<_>,RpcError>>()?;
        out["groupWorkEvents"] = Value::Array(records);
        out["groupActivities"] = super::super::chat::activity_page(db, id, after.or(prev), upper)?;
    }
    Ok(out)
}

pub(super) fn compact_snapshot(v: &mut Value, id: &str, member: Option<&str>) {
    if let Some(obj) = v.as_object_mut() {
        for k in ["system", "messages", "tools"] {
            obj.remove(k);
        }
        v["detailSessionId"] = json!(id);
        if let Some(m) = member {
            v["detailMemberId"] = json!(m);
        }
    }
}

pub fn compact(params: &Value) -> Value {
    let mut event = params.clone();
    if !event["data"].is_object() {
        return event;
    }
    let data = &mut event["data"];
    match field(params, "type") {
        "tool.call" | "tool.result" => compact_call(data, None),
        "assistant.message" => {
            let id = field(&params["data"], "id");
            if let Some(calls) = data.get_mut("toolCalls").and_then(Value::as_array_mut) {
                for c in calls {
                    compact_call(c, Some(id));
                }
            }
        }
        "context.snapshot" => compact_snapshot(
            data,
            field(params, "sessionId"),
            params["memberId"].as_str(),
        ),
        _ => {}
    }
    event
}

pub(super) fn detail(db: &Connection, p: &Value, id: &str, group: bool) -> RpcResult {
    let sole;
    let member = match optional(p, "memberId")? {
        None if group => {
            sole = sessions::sole_member(db, id)?;
            Some(sole.as_str())
        }
        other => other,
    };
    if group != member.is_some() {
        return Err(invalid("请从原会话或成员视图读取工具结果"));
    }
    let call_id = text(p, "toolCallId")?;
    let reference = text(p, "detailRef")?;
    let message = optional(p, "messageId")?;
    let mut q=db.prepare("SELECT tool_calls FROM messages WHERE session_id=?1 AND role='assistant' AND tool_calls IS NOT NULL
        AND ((?2 IS NULL AND visibility='public') OR (visibility='private-to-author' AND author=?2))
        AND (?3 IS NULL OR id=?3) ORDER BY seq DESC")?;
    for row in q.query_map(params![id, member, message], |r| {
        r.get::<_, Option<String>>(0)
    })? {
        if let Value::Array(items) = decode(&row?) {
            for item in items {
                if item["id"] == call_id && detail_ref(&item).as_deref() == Some(reference) {
                    return Ok(item);
                }
            }
        }
    }
    Err(invalid("此视图中尚无该版本的工具详情，请稍后重试"))
}
