use super::*;

pub(super) fn status(conn: &Connection, sid: &str, client: &str) -> RpcResult {
    let row=conn.query_row("SELECT user_seq,status,result_json FROM send_receipts WHERE session_id=?1 AND client_send_id=?2",params![sid,client],|r|{
        Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?))
    }).optional()?;
    let mut value = json!({"sessionId":sid,"clientSendId":client,"status":"unknown"});
    if let Some((seq, status, result)) = row {
        value["status"] = json!(status);
        if let Some(n) = seq {
            value["userSeq"] = json!(n)
        }
        if let Some(text) = result {
            value["result"] = serde_json::from_str(&text)?
        }
    }
    Ok(value)
}
pub(super) fn read_status(core: &Core, p: &Value) -> RpcResult {
    status(
        &*db(core)?,
        required(p, "sessionId")?,
        required(p, "clientSendId")?,
    )
}
pub(super) fn replay(core: &Core, sid: &str, r: &Receipt) -> Result<Option<Value>, RpcError> {
    let conn = db(core)?;
    let matches=conn.query_row("SELECT kind=?3 AND fingerprint=?4 FROM send_receipts WHERE session_id=?1 AND client_send_id=?2",
        params![sid,r.client,r.kind,r.fingerprint],|r|r.get::<_,bool>(0)).optional()?;
    match matches {
        None => return Ok(None),
        Some(false) => return Err(invalid("clientSendId 已用于不同的发送载荷")),
        Some(true) => {}
    }
    let receipt = status(&conn, sid, &r.client)?;
    let mut response = if r.kind == "group" {
        let status = receipt["result"]["status"].as_str().unwrap_or("started");
        json!({"groupId":sid,"sessionId":sid,"status":status,"triggerSeq":receipt["userSeq"]})
    } else if receipt["result"].is_object() {
        receipt["result"].clone()
    } else {
        json!({"sessionId":sid,"status":"failed","finalText":null,"error":"核心重启中断了原发送","metering":Meter::default().json()})
    };
    response["receipt"] = receipt;
    Ok(Some(response))
}
pub(super) fn finish(
    conn: &Connection,
    sid: &str,
    client: &str,
    result: &Value,
) -> Result<(), RpcError> {
    let state = match result["status"].as_str() {
        Some("failed") => "failed",
        Some("cancelled") => "cancelled",
        _ => "completed",
    };
    // Single chats historically store cancellation only in result_json.
    conn.execute("UPDATE send_receipts SET status=CASE WHEN kind<>'group' AND ?3='cancelled' THEN 'completed' ELSE ?3 END,result_json=?4 WHERE session_id=?1 AND client_send_id=?2 AND status='accepted'",
        params![sid,client,state,result.to_string()])?;
    Ok(())
}

pub(super) fn evidence(
    conn: &Connection,
    sid: &str,
    client: Option<&str>,
    kind: &str,
    reference: Option<&str>,
    detail: Option<&Value>,
) -> Result<(), RpcError> {
    if let Some(client) = client {
        conn.execute("INSERT OR IGNORE INTO group_task_evidence(group_id,client_send_id,kind,ref,detail) VALUES(?1,?2,?3,?4,?5)",
            params![sid,client,kind,reference,detail.map(Value::to_string)])?;
    }
    Ok(())
}
// Match MessageRepository.insert on either side of an upgrade/rollback.
// SQLite assigns a database-wide rowid. Never renumber existing history.
pub(super) fn assign_inserted_seq(conn: &Connection) -> Result<i64, RpcError> {
    let seq = conn.last_insert_rowid();
    if conn.execute(
        "UPDATE messages SET seq=rowid WHERE rowid=?1 AND seq IS NULL",
        [seq],
    )? != 1
    {
        return Err(RpcError::internal("无法为新增消息分配序号"));
    }
    Ok(seq)
}
pub(super) enum Target<'a> {
    Single(&'a str),
    External(Option<&'a Turn>, &'a Value),
    Group,
    DirectExternal,
    Videos(&'a [String], &'a str),
}
pub(super) fn accept(
    core: &Core,
    sid: &str,
    text: Option<&str>,
    paths: &[String],
    images: bool,
    receipt: Option<&Receipt>,
    target: Target<'_>,
) -> Result<Option<i64>, RpcError> {
    let group = !matches!(target, Target::Single(_));
    let mut prepared_blocks = Vec::with_capacity(paths.len());
    if text.is_some() && !matches!(target, Target::DirectExternal) {
        for path in paths {
            prepared_blocks.push((path.as_str(), model::projection::attachment_block(core, path)?));
        }
    }
    let external_author = if let Target::External(_, d) = target {
        Some(required(d, "participantId")?.to_owned())
    } else {
        None
    };
    let mut conn = db(core)?;
    let tx = conn.transaction()?;
    if is_group(&tx, sid)? != group {
        return Err(invalid("会话类型不匹配"));
    }
    let child: bool = tx.query_row(
        "SELECT parent_session_id IS NOT NULL FROM sessions WHERE id=?1",
        [sid],
        |r| r.get(0),
    )?;
    let mut message = None;
    let mut seq = None;
    let mut title = None;
    if let Some(text) = text {
        // A single turn is keyed by the same user ID in live updates and history.
        let id = match target {
            Target::Single(id) => id.to_owned(),
            Target::Group | Target::DirectExternal | Target::Videos(..) | Target::External(..) => new_id(),
        };
        let now = now_ms();
        let mut links: Vec<_> = paths.iter().map(|p| json!({"path":p})).collect();
        if let Target::Videos(ids,_) = target{
            links.extend(ids.iter().map(|id| json!({"id":id,"type":"video"})));
        }
        tx.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,attachments,display_parts,author)
            VALUES(?1,?2,'user',?3,?4,?5,?6,?7)",
            params![
                id,
                sid,
                text,
                now,
                (!links.is_empty()).then(|| json!(links).to_string()),
                (!paths.is_empty()).then(|| json!({"imagesSupportedAtSend":images}).to_string()),
                external_author.as_deref()
            ],
        )?;
        if let Target::Videos(ids,scope)=target{
            for video in ids {
                crate::native::audio_outputs::check(&tx,video,None,Some(sid))?;
                if tx.execute("UPDATE videos SET session_id=?1,message_id=?2 WHERE id=?3 AND scope=?4 AND author IS NULL AND session_id IS NULL AND (draft_group IS NULL OR draft_group=?1)",params![sid,id,video,scope])? != 1 {
                    return Err(invalid("视频草稿已发送、失效或无权使用"))
                }
            }
        }
        let n = assign_inserted_seq(&tx)?;
        for (path, block) in &prepared_blocks {
            history::material(&tx,sid,"",&digest(&json!([id,path])),block)?;
        }
        if !child && !matches!(target, Target::External(..)) && !text.trim().is_empty() {
            let short: String = text
                .trim()
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(40)
                .collect();
            if tx.execute(
                "UPDATE sessions SET title=?2,auto_title=0 WHERE id=?1 AND auto_title=1",
                params![sid, short],
            )? == 1
            {
                title = Some(short);
            }
        }
        tx.execute(
            "UPDATE sessions SET updated_at=?2 WHERE id=?1",
            params![sid, now],
        )?;
        seq = Some(n);
        let mut event = json!({"id":id,"sessionId":sid,"role":"user","content":text,"seq":n,"createdAt":now,"attachments":paths,"visibility":"public","author":external_author,"toolCalls":null,"thinking":null,"tokenCount":null,"outputTokenCount":null});
        if let Target::Videos(ids,_)=target{event["videoIds"]=json!(ids);}
        if !paths.is_empty() {
            event["imagesSupportedAtSend"] = json!(images)
        }
        if let Target::External(_, d) = target {
            event["requestId"] = d["requestId"].clone();
        }
        message = Some(event);
    }
    if let Some(r) = receipt {
        tx.execute("INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status) VALUES(?1,?2,?3,?4,?5,'accepted')",
            params![sid,r.client,r.kind,r.fingerprint,seq])?;
    }
    let notices = if let Target::External(turn, d) = target {
        let n=seq.ok_or_else(||invalid("missing_trigger"))?;
        if let Some(turn)=turn{cross::record(&tx, turn, d,n)?}else{independent::record(&tx,d,n)?}
    } else {
        vec![]
    };
    tx.commit()?;
    drop(conn);
    if child {
        return Ok(seq);
    }
    if let Some(v) = message {
        event(core, sid, group, None, "user.message", v);
        if let Some(n) = seq {
            core.notify_session_activity(sid, json!({"latestPublicSeq": n}));
        }
    }
    work::notify(core, sid, None, None, notices);
    if let Some(title) = title {
        event(
            core,
            sid,
            group,
            None,
            "session.title",
            json!({"title":title}),
        )
    }
    Ok(seq)
}

pub(super) fn assistant(turn: &Turn, reply: &Reply, private: bool, calls: &[Value]) -> RpcResult {
    store_reply(turn, reply, private, calls, true)
}

pub(super) fn progress(turn: &Turn, text: String, presentation: Value) -> RpcResult {
    store_reply(
        turn,
        &Reply {
            text,
            presentation,
            ..Default::default()
        },
        false,
        &[],
        false,
    )
}

fn store_reply(
    turn: &Turn,
    reply: &Reply,
    private: bool,
    calls: &[Value],
    terminal: bool,
) -> RpcResult {
    let mut conn = db(&turn.core)?;
    let tx = conn.transaction()?;
    let blank = Reply::default();
    let reply = if !calls.is_empty() && (private || turn.member().is_none()) {
        turn.validate_scope(&tx)?;
        if turn.cancelled() { &blank } else { reply }
    } else {
        turn.validate(&tx)?;
        reply
    };
    let id = new_id();
    let sid = &turn.sid;
    let now = now_ms();
    let member = turn.member();
    let visibility = if private {
        "private-to-author"
    } else {
        "public"
    };
    let mut sanitized;
    let calls = if calls.iter().any(|v| v["name"].as_str().is_some_and(super::super::mcp::registration_name)) {
        sanitized = calls.to_vec();
        for call in &mut sanitized { super::super::mcp::redact_call(call); }
        sanitized.as_slice()
    } else { calls };
    let tools = (!calls.is_empty()).then(|| json!(calls));
    let parts = display::for_row(turn, reply, calls);
    let links: Vec<_> = reply
        .attachments
        .iter()
        .map(|id| json!({"id":id}))
        .collect();
    let thinking = if private || member.is_none() {
        reply.thinking.clone()
    } else {
        Value::Null
    };
    tx.execute("INSERT INTO messages(id,session_id,role,content,created_at,author,visibility,tool_calls,thinking_json,token_count,output_token_count,attachments,display_parts)
        VALUES(?1,?2,'assistant',?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        params![id,sid,reply.text,now,member,visibility,tools.as_ref().map(Value::to_string),
            (!thinking.is_null()).then(||thinking.to_string()),reply.input,reply.output,(!links.is_empty()).then(||json!(links).to_string()),
            parts.as_ref().map(Value::to_string)])?;
    if !private {
        for vid in reply.attachments.iter().filter(|s|s.starts_with("vid_")){
            if !member.is_some_and(|m|crate::native::video_jobs::shareable(&tx,vid,sid,m)
                || crate::native::audio_outputs::shareable(&tx,vid,sid,m))
                || tx.execute("UPDATE videos SET message_id=coalesce(message_id,?) WHERE id=? AND session_id=? AND author=?",params![id,vid,sid,member])?!=1{
                return Err(invalid("附件未完成、已交付或来源授权失效"))
            }
        }
    }
    let n = assign_inserted_seq(&tx)?;
    for call in calls {
        tx.execute("UPDATE tool_deliveries SET message=?1,body=NULL WHERE sid=?2 AND member IS ?3 AND run=?4 AND call_id=?5 AND body=?6 AND message IS NULL",
            params![id,sid,member,turn.run_id,call["id"].as_str(),call["result"].as_str()])?;
    }
    tx.execute(
        "UPDATE sessions SET updated_at=?2 WHERE id=?1",
        params![sid, now],
    )?;
    if member.is_some() && !private {
        if let Some(p)=reply.presentation["notifyParticipantId"].as_str() {
            participation::mention(&tx,sid,p,n)?;
        }
        evidence(
            &tx,
            sid,
            turn.task(),
            "publicMessages",
            Some(&n.to_string()),
            reply.presentation.is_object().then_some(&reply.presentation),
        )?
    }
    history::Origin::for_action(turn).put(&tx,
        if private {"message.private"} else {"message.public"},None,
        &serde_json::to_vec(&json!({"id":id,"seq":n,"thinking":reply.thinking,"content":reply.text,
            "toolCalls":tools,"presentation":reply.presentation,"attachments":links}))?)?;
    let reported=terminal && !private && calls.is_empty() && (!reply.text.trim().is_empty() || !reply.attachments.is_empty())
        && work::report(&tx,turn,n)?;
    let auto_events = if terminal && !private && member.is_some() && calls.is_empty() {
        work::automatic::settle(&tx,turn,reply,n)?
    } else { Vec::new() };
    tx.commit()?;
    drop(conn);
    if !private && (!reply.text.trim().is_empty() || !reply.attachments.is_empty()) {
        turn.core
            .notify_session_activity(sid, json!({"latestPublicSeq": n}));
    }
    work::notify(&turn.core,sid,member,None,auto_events);
    // Keep only committed public messages of this exact owner attempt.
    // Sends without a client receipt have no group_task_evidence rows.
    if !private && turn.mode() == "owner" {
        turn.published.lock().unwrap().push(n);
    }
    if reported || (!private && reply.presentation["notifyParticipantId"].is_string()) {participation::dispatch(&turn.core);}
    let mut row = json!({"id":id,"sessionId":sid,"role":"assistant","content":reply.text,"seq":n,"createdAt":now,
        "author":member,"visibility":visibility,"toolCalls":tools,"thinking":thinking,"tokenCount":reply.input,"outputTokenCount":reply.output,"attachments":[],"isFinal":terminal&&calls.is_empty()&&!private&&(!reply.text.is_empty()||!links.is_empty())});
    if !links.is_empty() {
        let (videos,images):(Vec<_>,Vec<_>)=reply.attachments.iter().partition(|id|id.starts_with("vid_"));
        if !videos.is_empty(){row["videoIds"]=json!(videos);}
        if !images.is_empty(){row["attachment_ids"]=json!(images);}
    }
    if let Some(parts) = parts {
        row["displayParts"] = parts;
    }
    Ok(row)
}

/// Numeric PIDs may be reused. An earlier process, including a process with
/// the same PID, cannot provide live evidence for an unfinished activity.
fn process_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(new_id)
}

/// Task evidence, history and notifications expose the same public fields.
/// The private tool call identifier stays in the activity table.
fn project_activity(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Value>> {
    let mut status: String = row.get("status")?;
    if row.get::<_, i64>("position")? < 0 || (row.get::<_, bool>("control")? && status != "error") {
        return Ok(None);
    }
    if status == "executing" && row.get::<_, String>("process_id")? != process_id() {
        status = "unknown".into();
    }
    let id: String = row.get("id")?;
    let mut item = json!({"id":id,"callId":id,"memberId":row.get::<_,String>("member_id")?,
        "runId":row.get::<_,String>("run_id")?,"toolName":row.get::<_,String>("tool_name")?,
        "afterSeq":row.get::<_,i64>("after_seq")?,"order":row.get::<_,i64>("activity_order")?,"status":status});
    if let Ok(Some(client)) = row.get::<_,Option<String>>("client_send_id") {
        item["clientSendId"] = json!(client);
    }
    Ok(Some(item))
}

// Keep ordinary single replies free of empty disclosure controls.
pub(in crate::native) const PROCESS_EVIDENCE: &str = "(
 e.kind IN ('workEvents','toolSummaries')
 OR (e.kind='routingDecisions' AND json_array_length(e.detail,'$.selectedMemberIds')>0)
 OR (e.kind='steps' AND (json_extract(e.detail,'$.source')='job-settled'
     OR json_extract(e.detail,'$.status') IN ('failed','forced_empty','forced_pass','cancelled','empty')
     OR json_extract(e.detail,'$.hadToolError')=1
     OR json_extract(e.detail,'$.correctionsUsed')>0)))";

// The board can change on restart or revocation without a new speaker
// turn. Preserve each historical state and project current state separately.
// Keep free-form diagnostics and acceptance criteria out of shared history.
pub(in crate::native) const WORK_PROJECTION: &str = "
 SELECT json_set(json_remove(m.content,'$.acceptance','$.reason','$.invited'),'$.seq',m.seq,
         '$.currentState',CASE WHEN w.state='cancelled' AND w.reason='withdrawn' THEN 'withdrawn' ELSE coalesce(w.state,'deleted') END,
         '$.currentRunner',w.runner,'$.currentUpdatedAt',w.updated,
         '$.summary',CASE w.reason
            WHEN 'core_restarted' THEN '应用重启，工作中断'
            WHEN 'member_changed' THEN '成员设置已变更'
            WHEN 'workspace_changed' THEN '工作目录已变更'
            WHEN 'unclaimed' THEN '无人认领'
            WHEN 'round_cap' THEN '已用完本次协作轮次'
            WHEN 'no_members' THEN '没有可接手的成员'
            WHEN 'unconfirmed' THEN '交付尚未确认'
            WHEN 'cancelled' THEN '已取消'
            WHEN 'step_failed' THEN '执行中断'
            WHEN 'step_skipped' THEN '成员当前步已由用户跳过'
            ELSE json_extract(m.content,'$.summary') END)
 FROM messages m LEFT JOIN group_work w
   ON w.sid=m.session_id AND w.id=json_extract(m.content,'$.workId')
 WHERE m.session_id=?1 AND m.visibility='work-event'";

pub(in crate::native) fn activity_page(
    conn: &Connection,
    sid: &str,
    lower: Option<i64>,
    upper: Option<i64>,
) -> RpcResult {
    let mut query = conn.prepare(
        "SELECT a.*, e.client_send_id FROM group_activities a
        LEFT JOIN group_task_evidence e ON e.group_id=a.group_id AND e.ref=a.id AND e.kind='toolSummaries'
        WHERE a.group_id=?1 AND position>=0
        AND (?2 IS NULL OR position>=?2) AND (?3 IS NULL OR position<?3) ORDER BY activity_order",
    )?;
    let items = query
        .query_map(params![sid, lower, upper], project_activity)?
        .filter_map(Result::transpose)
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(items))
}
fn activity(conn: &Connection, sid: &str, id: &str) -> Result<Option<Value>, RpcError> {
    Ok(conn
        .query_row(
            "SELECT * FROM group_activities WHERE group_id=?1 AND id=?2",
            params![sid, id],
            project_activity,
        )
        .optional()?
        .flatten())
}

pub(super) fn finish_activities(turn: &Turn, member: &str) -> Result<Vec<Value>, RpcError> {
    let conn = db(&turn.core)?;
    let status = if turn.cancelled() {
        "cancelled"
    } else {
        "unknown"
    };
    let mut stmt = conn.prepare(
        "UPDATE group_activities SET status=?5 WHERE group_id=?1 AND member_id=?2
        AND run_id=?3 AND process_id=?4 AND status='executing' AND NOT EXISTS (SELECT 1 FROM work_audit a WHERE a.sid=?1 AND a.member=?2 AND a.run=?3 AND a.call_id=group_activities.call_id AND a.tool='run_command' AND a.decision IN ('started','exempt_running')) RETURNING *",
    )?;
    let mut changes = stmt
        .query_map(
            params![turn.sid, member, turn.run_id, process_id(), status],
            project_activity,
        )?
        .filter_map(Result::transpose)
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if let Some(client) = turn.task() {
        for item in &mut changes { item["clientSendId"] = json!(client); }
    }
    changes.sort_by_key(|row| row["order"].as_i64());
    Ok(changes)
}

fn activity_name(name: &str) -> &str {
    let short = name
        .strip_prefix("mcp:")
        .and_then(|n| n.rsplit('/').next())
        .unwrap_or(name);
    if short.len() <= 80
        && short
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && short
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
    {
        short
    } else {
        "工具调用"
    }
}
pub(super) fn record_tool(turn: &Turn, call: &Value, status: &str) -> Result<(), RpcError> {
    let start = status == "executing";
    let name = required(call, "name")?;
    let call_id = required(call, "id")?;
    let mut data = call.clone();
    super::super::mcp::redact_call(&mut data);
    data["toolName"] = json!(name);
    data["status"] = json!(status);
    history::event(turn,if start {"tool.started"}else{"tool.result"},&data)?;
    if let Some(member) = turn.member() {
        let mut conn = db(&turn.core)?;
        let tx = conn.transaction()?;
        let display = activity_name(name);
        let control = matches!(display, "group_react" | "group_route");
        data["runId"] = json!(turn.run_id);
        let anchored = start || (control && status == "error");
        let changed=tx.execute("INSERT INTO group_activities(id,group_id,member_id,run_id,process_id,call_id,tool_name,position,after_seq,status,control)
            SELECT ?1,?2,?3,?4,?5,?6,?7,CASE WHEN ?8 THEN coalesce(max(seq),0) ELSE -1 END,
                coalesce(max(CASE WHEN visibility='public' THEN seq END),0),?9,?10
            FROM messages WHERE session_id=?2
            ON CONFLICT(group_id,member_id,run_id,call_id) DO UPDATE SET status=excluded.status
                WHERE group_activities.status='executing' AND excluded.status!='executing'
                AND group_activities.process_id=excluded.process_id",
            params![new_id(),turn.sid,member,turn.run_id,process_id(),call_id,display,anchored,status,control])?;
        let (id,position,order):(String,i64,i64)=tx.query_row("SELECT id,position,activity_order FROM group_activities WHERE group_id=?1 AND member_id=?2 AND run_id=?3 AND call_id=?4",
            params![turn.sid,member,turn.run_id,call_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        if position >= 0 {
            data["startedAfterSeq"] = json!(position);
            data["startOrder"] = json!(order);
        }
        let summary = if changed == 0 {
            None
        } else {
            activity(&tx, &turn.sid, &id)?
        };
        if summary.is_some() {
            evidence(
                &tx,
                &turn.sid,
                turn.task(),
                "toolSummaries",
                Some(&id),
                None,
            )?
        }
        tx.commit()?;
        drop(conn);
        if let Some(mut summary) = summary {
            if let Some(client) = turn.task() { summary["clientSendId"] = json!(client); }
            turn.event("group.activity", summary)
        }
    } else {
        data["displayPart"] = display::tool(turn, call_id);
    }
    turn.event(if start { "tool.call" } else { "tool.result" }, data);
    Ok(())
}

fn task_metering(conn: &Connection, sid: &str, client: &str) -> RpcResult {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='gateway_attempts')",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(json!({
            "requests": 0,
            "uncached_input_tokens": 0,
            "cache_read_input_tokens": Value::Null,
            "cache_creation_input_tokens": Value::Null,
            "cache_hit_ratio": Value::Null,
            "prefix_changes": 0,
            "cacheAnomaly": Value::Null,
        }));
    }
    let mut stmt = conn.prepare(
        "SELECT record FROM gateway_attempts
         WHERE session_id=?1 AND client_send_id=?2
           AND json_extract(record,'$.uploaded')=1
         ORDER BY ordinal ASC",
    )?;
    let mut rows = stmt.query(params![sid, client])?;
    let mut requests = 0u64;
    let mut uncached = 0i64;
    let mut cache_read = 0i64;
    let mut cache_creation = 0i64;
    let mut cache_reported = false;
    let mut prefix_changes = 0u64;
    let mut anomaly = Value::Null;
    while let Some(row) = rows.next()? {
        let raw: String = row.get(0)?;
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        requests += 1;
        if v["prefixChanged"] == true {
            prefix_changes += 1;
        }
        if v["cacheAnomaly"].is_object() {
            anomaly = v["cacheAnomaly"].clone();
        }
        let metrics = &v["cacheMetrics"];
        if metrics.is_object() {
            uncached = uncached
                .saturating_add(metrics["uncachedInputTokens"].as_i64().unwrap_or(0).max(0));
            if metrics["cacheHitRatio"].is_number()
                || metrics["cacheReadInputTokens"].is_number()
                || metrics["cacheCreationInputTokens"].is_number()
            {
                cache_reported = true;
                cache_read = cache_read
                    .saturating_add(metrics["cacheReadInputTokens"].as_i64().unwrap_or(0).max(0));
                cache_creation = cache_creation.saturating_add(
                    metrics["cacheCreationInputTokens"]
                        .as_i64()
                        .unwrap_or(0)
                        .max(0),
                );
            }
        } else if v["counts"].is_object() {
            let derived = usage::cache_metrics(&v["counts"], v["actualInputTokens"].as_i64());
            uncached = uncached
                .saturating_add(derived["uncachedInputTokens"].as_i64().unwrap_or(0).max(0));
            if derived["cacheHitRatio"].is_number() {
                cache_reported = true;
                cache_read = cache_read
                    .saturating_add(derived["cacheReadInputTokens"].as_i64().unwrap_or(0).max(0));
                cache_creation = cache_creation.saturating_add(
                    derived["cacheCreationInputTokens"]
                        .as_i64()
                        .unwrap_or(0)
                        .max(0),
                );
            }
        }
    }
    let ratio = if cache_reported {
        let total = uncached
            .saturating_add(cache_read)
            .saturating_add(cache_creation);
        if total > 0 {
            json!((cache_read as f64 / total as f64).clamp(0.0, 1.0))
        } else {
            json!(0.0)
        }
    } else {
        Value::Null
    };
    Ok(json!({
        "requests": requests,
        "uncached_input_tokens": uncached,
        "cache_read_input_tokens": if cache_reported { json!(cache_read) } else { Value::Null },
        "cache_creation_input_tokens": if cache_reported { json!(cache_creation) } else { Value::Null },
        "cache_hit_ratio": ratio,
        "prefix_changes": prefix_changes,
        "cacheAnomaly": anomaly,
    }))
}

pub(super) fn task(core: &Core, p: &Value) -> RpcResult {
    let mut out = task_at(&*db(core)?, p)?;
    let sid = required(p, "groupId")?;
    let client = required(p, "clientSendId")?;
    out["runningSteps"] = json!(running_step_values(sid, Some(client), true));
    out["backgroundJobs"] = json!(group::background_job_values(sid, Some(client), true));
    Ok(out)
}

fn task_at(conn: &Connection, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    let client = required(p, "clientSendId")?;
    let cursor = p
        .get("cursor")
        .map_or(Some(0), Value::as_i64)
        .filter(|i| *i >= 0)
        .ok_or_else(|| invalid("cursor 必须为非负整数"))?;
    let size = p
        .get("pageSize")
        .map_or(Some(50), Value::as_i64)
        .filter(|n| (1..=100).contains(n))
        .ok_or_else(|| invalid("pageSize 范围 1..100"))?;
    let receipt=if conn.query_row("SELECT EXISTS(SELECT 1 FROM send_receipts WHERE kind='group' AND session_id=?1 AND client_send_id=?2)",params![sid,client],|r|r.get::<_,bool>(0))?{
        status(conn,sid,client)?
    }else{json!({"sessionId":sid,"clientSendId":client,"status":"unknown"})};
    let task = conn
        .query_row(
            "SELECT status,stop_reason FROM group_tasks WHERE group_id=?1 AND client_send_id=?2",
            params![sid, client],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .optional()?;
    let (state, reason, complete) = match task {
        Some((s, r)) => (s, json!(r), "complete"),
        None if receipt["status"] == "unknown" => ("unknown".into(), Value::Null, "unknown"),
        None => (
            if receipt["status"] == "interrupted" {
                "interrupted"
            } else {
                "indeterminate"
            }
            .into(),
            receipt["result"]
                .get("stopReason")
                .unwrap_or(&receipt["status"])
                .clone(),
            "limited",
        ),
    };
    let mut out = json!({"groupId":sid,"clientSendId":client,"status":state,"userSeq":receipt["userSeq"],"stopReason":reason,
        "evidenceCompleteness":complete,"receipt":receipt,"nextCursor":null,"steps":[],"routingDecisions":[],"publicMessages":[],"workEvents":[],"toolSummaries":[]});
    if p["publicOnly"] == true {
        out.as_object_mut().unwrap().remove("receipt");
    } else {
        out["metering"] = task_metering(conn, sid, client)?;
    }
    let mut stmt=conn.prepare("SELECT id,kind,ref,detail FROM group_task_evidence WHERE group_id=?1 AND client_send_id=?2 AND id>?3 ORDER BY id LIMIT ?4")?;
    let mut rows = stmt.query(params![sid, client, cursor, size + 1])?;
    let mut last = cursor;
    for i in 0..=size {
        let Some(r) = rows.next()? else { break };
        if i == size {
            out["nextCursor"] = json!(last);
            break;
        }
        last = r.get(0)?;
        let kind: String = r.get(1)?;
        let reference = r.get::<_, Option<String>>(2)?.unwrap_or_default();
        let value=match kind.as_str(){
            "steps"|"routingDecisions"=>{
                let mut detail = serde_json::from_str::<Value>(&r.get::<_,String>(3)?)?;
                if p["publicOnly"] == true && let Some(fields) = detail.as_object_mut() {
                    fields.retain(|key,value| (key == "reasonCode" && value.as_str().is_some_and(|code| code == model::recovery::BLOCKED || code == model::CACHE_MISS_STORM_STOPPED || code == "user_skipped" || model::is_public_provider_reason_code(code)))
                        || (key == "hadToolError" && *value == true)
                        || (key == "retryable" && value.is_boolean())
                        || ((key == "provider" || key == "model") && value.as_str().is_some_and(|s| !s.trim().is_empty()))
                        || (key=="dispatchIssue" && matches!(value.as_str(),Some("mixed"|"member"|"goal"|"invalid"|"unknown")))
                        || matches!(key.as_str(),"memberId"|"stepId"|"attemptId"|"status"|
                        "source"|"triggerSeq"|"publicSeq"|"handoffResults"|"selectedMemberIds"|"correctionsUsed"|"resolution"));
                }
                Some(detail)
            },
            "toolSummaries"=>activity(conn,sid,&reference)?.map(|mut item| {
                item["clientSendId"] = json!(client);
                item
            }),
            "workEvents"=>conn.query_row(&format!("{WORK_PROJECTION} AND m.seq=?2"),
                params![sid,reference], |row|row.get::<_,String>(0)).optional()?.map(|s|serde_json::from_str::<Value>(&s)).transpose()?,
            "publicMessages"=>conn.query_row("SELECT id,seq,author,content,attachments FROM messages WHERE session_id=?1 AND seq=?2 AND role='assistant' AND visibility='public'",
                params![sid,reference],|r|{
                    let links=parse(r.get(4)?);
                    let mut paths=vec![];let mut ids=vec![];
                    for link in links.as_array().into_iter().flatten(){
                        if let Some(path)=link["path"].as_str(){paths.push(path)}
                        if let Some(id)=link["id"].as_str(){ids.push(id)}
                    }
                    let mut v=json!({"id":r.get::<_,String>(0)?,"seq":r.get::<_,i64>(1)?,"author":r.get::<_,Option<String>>(2)?,
                        "role":"assistant","visibility":"public","content":r.get::<_,String>(3)?,"attachments":paths});
                    let (video_ids,images):(Vec<_>,Vec<_>)=ids.into_iter().partition(|s|s.starts_with("vid_"));
                    if !images.is_empty(){v["attachment_ids"]=json!(images)}
                    if !video_ids.is_empty(){v["videoIds"]=json!(video_ids)}
                    Ok(v)
                }).optional()?,
            _=>None
        };
        if let Some(mut v) = value {
            if p["publicOnly"] == true {
                // Public process rows refer to the original speech instead
                // of redistributing the body or local attachment paths.
                if kind == "publicMessages" {
                    v = json!({"seq":v["seq"],"author":v["author"]});
                }
                v["evidenceOrder"] = json!(last);
            }
            out[&kind].as_array_mut().unwrap().push(v)
        }
    }
    if p["publicOnly"] != true {
        presentation::annotate(conn,sid,out["publicMessages"].as_array_mut().unwrap(),&Value::Null);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_pages_follow_receipt_links_without_leaking_interleaved_or_private_messages() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE work_events(sid,actor,turn_key,action,result);
            CREATE TABLE send_receipts(session_id TEXT, client_send_id TEXT, kind TEXT, user_seq INTEGER, status TEXT, result_json TEXT);
            CREATE TABLE group_tasks(group_id TEXT, client_send_id TEXT, status TEXT, stop_reason TEXT);
            CREATE TABLE group_task_evidence(id INTEGER PRIMARY KEY AUTOINCREMENT,group_id TEXT,client_send_id TEXT,kind TEXT,ref TEXT,detail TEXT,UNIQUE(group_id,client_send_id,kind,ref));
            CREATE TABLE messages(id TEXT,seq INTEGER,session_id TEXT,role TEXT,visibility TEXT,author TEXT,content TEXT,attachments TEXT);
            INSERT INTO send_receipts VALUES ('g','a','group',1,'accepted',NULL), ('g','b','group',2,'accepted',NULL);
            INSERT INTO group_tasks VALUES ('g','a','completed','all_passed'),('g','b','running',NULL);
            INSERT INTO messages VALUES ('3',3,'g','assistant','public','one','other-task',NULL),
              ('4',4,'g','assistant','private-to-author','two','secret',NULL),('5',5,'g','assistant','public','two','own',NULL);
        ").unwrap();
        for (client, seq) in [("b", "3"), ("a", "4"), ("a", "5"), ("a", "5")] {
            evidence(&conn, "g", Some(client), "publicMessages", Some(seq), None).unwrap();
        }
        evidence(
            &conn,
            "g",
            Some("a"),
            "steps",
            Some("attempt"),
            Some(&json!({"attemptId":"attempt"})),
        )
        .unwrap();
        finish(&conn, "g", "a", &json!({"status":"completed"})).unwrap();
        finish(&conn, "g", "a", &json!({"status":"failed"})).unwrap();
        let mut query = json!({"groupId":"g","clientSendId":"a","pageSize":2});
        let first = task_at(&conn, &query).unwrap();
        assert_eq!(first["receipt"]["status"], "completed");
        assert_eq!(first["publicMessages"].as_array().unwrap().len(), 1);
        assert_eq!(first["publicMessages"][0]["content"], "own");
        assert!(!first.to_string().contains("secret"));
        query["cursor"] = first["nextCursor"].clone();
        let page = task_at(&conn, &query).unwrap();
        assert_eq!(page["steps"][0]["attemptId"], "attempt");
        assert_eq!(page["nextCursor"], Value::Null);
        assert_eq!(status(&conn, "g", "b").unwrap()["status"], "accepted");
        query["pageSize"] = json!(101);
        assert_eq!(task_at(&conn, &query).unwrap_err().code, -32602);
    }

    #[test]
    fn stage_n_task_get_live_metering_and_public_only_boundary() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE work_events(sid,actor,turn_key,action,result);
            CREATE TABLE send_receipts(session_id TEXT, client_send_id TEXT, kind TEXT, user_seq INTEGER, status TEXT, result_json TEXT);
            CREATE TABLE group_tasks(group_id TEXT, client_send_id TEXT, status TEXT, stop_reason TEXT);
            CREATE TABLE group_task_evidence(id INTEGER PRIMARY KEY AUTOINCREMENT,group_id TEXT,client_send_id TEXT,kind TEXT,ref TEXT,detail TEXT,UNIQUE(group_id,client_send_id,kind,ref));
            CREATE TABLE messages(id TEXT,seq INTEGER,session_id TEXT,role TEXT,visibility TEXT,author TEXT,content TEXT,attachments TEXT);
            CREATE TABLE gateway_attempts(ordinal INTEGER PRIMARY KEY AUTOINCREMENT,attempt_id TEXT,session_id TEXT,member_id TEXT,client_send_id TEXT,run_id TEXT,status TEXT,record TEXT);
            INSERT INTO send_receipts VALUES ('g','live-1','group',1,'accepted',NULL);
            INSERT INTO group_tasks VALUES ('g','live-1','running',NULL);
            ",
        )
        .unwrap();
        let rec1 = json!({
            "uploaded": true,
            "prefixChanged": false,
            "cacheMetrics": {"uncachedInputTokens": 200, "cacheReadInputTokens": 19800, "cacheCreationInputTokens": 0, "cacheHitRatio": 0.99}
        });
        let rec2 = json!({
            "uploaded": true,
            "prefixChanged": true,
            "cacheMetrics": {"uncachedInputTokens": 100, "cacheReadInputTokens": 19900, "cacheCreationInputTokens": 0, "cacheHitRatio": 0.995},
            "cacheAnomaly": {"kind": "low_cache_hit_streak", "consecutiveLowHit": 3, "stopped": false}
        });
        conn.execute(
            "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record) VALUES ('a1','g','B','live-1','r1','completed',?1),('a2','g','B','live-1','r1','completed',?2)",
            params![rec1.to_string(), rec2.to_string()],
        )
        .unwrap();
        evidence(
            &conn,
            "g",
            Some("live-1"),
            "steps",
            Some("a2"),
            Some(&json!({"attemptId": "a2", "memberId": "B", "reasonCode": model::CACHE_MISS_STORM_STOPPED, "error": "internal detail"})),
        )
        .unwrap();

        let local = task_at(&conn, &json!({"groupId": "g", "clientSendId": "live-1"})).unwrap();
        assert_eq!(local["status"], "running");
        assert_eq!(local["metering"]["requests"], 2);
        assert_eq!(local["metering"]["uncached_input_tokens"], 300);
        assert_eq!(local["metering"]["cache_read_input_tokens"], 39700);
        assert_eq!(local["metering"]["cache_creation_input_tokens"], 0);
        assert_eq!(local["metering"]["prefix_changes"], 1);
        assert!(local["metering"]["cache_hit_ratio"].as_f64().unwrap() > 0.99);
        assert_eq!(local["metering"]["cacheAnomaly"]["kind"], "low_cache_hit_streak");

        let public = task_at(
            &conn,
            &json!({"groupId": "g", "clientSendId": "live-1", "publicOnly": true}),
        )
        .unwrap();
        assert!(public.get("metering").is_none());
        assert!(public.get("receipt").is_none());
        assert_eq!(public["steps"][0]["reasonCode"], model::CACHE_MISS_STORM_STOPPED);
        assert!(public["steps"][0].get("error").is_none());
    }

    #[test]
    fn stage_o2_public_only_keeps_user_skipped_reason_code() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "
            CREATE TABLE work_events(sid,actor,turn_key,action,result);
            CREATE TABLE send_receipts(session_id TEXT, client_send_id TEXT, kind TEXT, user_seq INTEGER, status TEXT, result_json TEXT);
            CREATE TABLE group_tasks(group_id TEXT, client_send_id TEXT, status TEXT, stop_reason TEXT);
            CREATE TABLE group_task_evidence(id INTEGER PRIMARY KEY AUTOINCREMENT,group_id TEXT,client_send_id TEXT,kind TEXT,ref TEXT,detail TEXT,UNIQUE(group_id,client_send_id,kind,ref));
            CREATE TABLE messages(id TEXT,seq INTEGER,session_id TEXT,role TEXT,visibility TEXT,author TEXT,content TEXT,attachments TEXT);
            INSERT INTO send_receipts VALUES ('g','skip-1','group',1,'accepted',NULL);
            INSERT INTO group_tasks VALUES ('g','skip-1','completed','user_skipped');
            ",
        )
        .unwrap();
        evidence(
            &conn,
            "g",
            Some("skip-1"),
            "steps",
            Some("attempt"),
            Some(&json!({
                "attemptId": "attempt",
                "memberId": "B",
                "status": "cancelled",
                "reasonCode": "user_skipped",
                "correctionsUsed": 2,
                "error": null,
                "finalText": "private body"
            })),
        )
        .unwrap();
        let local = task_at(&conn, &json!({"groupId": "g", "clientSendId": "skip-1"})).unwrap();
        assert_eq!(local["stopReason"], "user_skipped");
        assert_eq!(local["steps"][0]["reasonCode"], "user_skipped");
        let public = task_at(
            &conn,
            &json!({"groupId": "g", "clientSendId": "skip-1", "publicOnly": true}),
        )
        .unwrap();
        assert_eq!(public["steps"][0]["reasonCode"], "user_skipped");
        assert_eq!(public["steps"][0]["status"], "cancelled");
        assert_eq!(public["steps"][0]["correctionsUsed"], 2);
        assert!(public["steps"][0].get("error").is_none());
        assert!(public["steps"][0].get("finalText").is_none());
        assert!(!public.to_string().contains("private body"));
    }
}

pub(super) fn detail(core: &Core, p: &Value, allow_removed: bool) -> RpcResult {
    let sid = required(p, "sessionId")?;
    let member = opt(p, "memberId")?;
    let conn = db(core)?;
    let sole;
    let member = if member.is_none() && is_group(&conn, sid)? {
        sole = group::roster(&conn, sid)?;
        if sole.len() != 1 {
            return Err(invalid("请指定成员查看上下文"));
        }
        Some(sole[0].id.as_str())
    } else {
        member
    };
    let member_ok = if let Some(mid) = member {
        if allow_removed {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=?1 AND id=?2)",
                params![sid, mid],
                |r| r.get::<_, bool>(0),
            )?
        } else {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=?1 AND id=?2 AND removed_at IS NULL)",
                params![sid, mid],
                |r| r.get::<_, bool>(0),
            )?
        }
    } else {
        true
    };
    if is_group(&conn, sid)? != member.is_some() || !member_ok {
        return Err(invalid("会话与快照归属不匹配"));
    }
    let at = required(p, "capturedAt")?;
    let snap=history::snapshot_at(&conn,sid,member.unwrap_or_default(),None,Some(at))?
        .or_else(||snapshot(sid,member).filter(|s|s["capturedAt"]==at))
        .ok_or_else(||invalid("未找到该次请求原件"))?;
    Ok(json!({"system":snap["system"],"messages":snap["messages"],"tools":snap["tools"]}))
}
