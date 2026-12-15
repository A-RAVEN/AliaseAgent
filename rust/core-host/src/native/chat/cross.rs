//! Cross-group requests always run with the original member's current grant.
//! No target turn, thread, private transcript or implicit directory is inherited.
use super::*;
use std::time::Duration;
use store::cross as admin;

// Revocation is effective at the next effect boundary, even before
// the monitor acquires the scheduler lock to drain the request.
pub(super) fn live(c: &Connection, t: &Turn) -> Result<(), RpcError> {
    if let Some(id)=t.lease["requestId"].as_str()
        && c.query_row("SELECT EXISTS(SELECT 1 FROM delegations d JOIN external_participants e ON e.id=d.participant
           WHERE d.id=? AND d.target=? AND (d.status NOT IN ('accepted','running') OR d.deadline<=? OR e.revoked IS NOT NULL
           OR NOT EXISTS(SELECT 1 FROM group_work w WHERE w.sid=d.source AND w.execution=d.execution AND w.state='active')))",
           params![id,t.sid,now_ms()],|r|r.get::<_,bool>(0))? {
          return Err(invalid("delegation_expired"))
    }
    Ok(())
}
fn authority(c: &Connection, t: &Turn) -> Result<(), RpcError> {
    t.validate(c)?;
    if t.delegated_by.is_some()
        || !c.query_row(
            "SELECT EXISTS(SELECT 1
            FROM group_work
            WHERE sid=?
            AND runner=?
            AND execution=?
            AND state='active')",
            params![t.sid, t.member(), t.work_execution],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("execution_grant_expired"));
    }
    Ok(())
}
fn access(c: &Connection, t: &Turn, p: &Value, right: &str) -> RpcResult {
    authority(c, t)?;
    let target = required(p, "groupId")?;
    let v=c.query_row("SELECT id,name,after_seq,can_read,can_send,can_delegate
            FROM external_participants
            WHERE source=?
            AND member=?
            AND target=?
            AND revoked IS NULL",params![t.sid,t.member(),target],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"after":r.get::<_,i64>(2)?,"read":r.get::<_,bool>(3)?,"send":r.get::<_,bool>(4)?,"delegate":r.get::<_,bool>(5)?}))).optional()?.ok_or_else(||invalid("participant_unavailable"))?;
    if v[right] != true {
        return Err(invalid("permission_denied"));
    }
    Ok(v)
}
fn origin(t: &Turn, p: &Value) -> Value {
    json!({"sourceGroupId":t.sid,"sourceMemberId":t.member(),"sourceClientSendId":t.task(),"executionId":t.work_execution,"stepId":t.lease["stepId"],"clientRequestId":p["clientRequestId"],"groupId":p["groupId"],"requestId":p["requestId"]})
}
fn create(t: &Turn, p: &Value) -> RpcResult {
    let cfg = store::load_config(&t.core)?;
    let mut c = db(&t.core)?;
    let tx = c.transaction()?;
    authority(&tx, t)?;
    let (template, overrides, path): (String, Option<String>, Option<String>) = tx.query_row(
        "SELECT m.template_name,m.overrides_json,s.workspace
            FROM group_members m
            JOIN sessions s ON s.id=m.group_session_id
            WHERE m.id=?
            AND s.id=?",
        params![t.member(), t.sid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let mut args = origin(t, p);
    let mut members = Vec::new();
    for item in p["members"]
        .as_array()
        .ok_or_else(|| invalid("members_required"))?
    {
        if item
            .as_object()
            .is_none_or(|m| m.keys().any(|k| k != "name"))
        {
            return Err(invalid("name_only"));
        }
        let mut child = json!({"name":required(item,"name")?,"templateName":template});
        let scope = parse(overrides.clone());
        if scope["toolsSubset"].is_array() {
            child["overrides"] = json!({"toolsSubset":scope["toolsSubset"]});
        }
        members.push(child);
    }
    if members.len() > 16 {
        return Err(invalid("too_many_members"));
    }
    args["parentGroupId"] = json!(t.sid);
    args["members"] = json!(members);
    args["title"] = json!(required(p, "title")?);
    args["ownerKind"] = p["ownerKind"].clone();
    let mut created = None;
    if p["shareWorkspace"] == true {
        args["workspace"] = json!(path.ok_or_else(|| invalid("explicit_workspace_required"))?);
    } else {
        let directory = t.core.root.join("child-workspaces").join(digest(&json!([
            t.sid,
            t.member(),
            required(p, "clientRequestId")?
        ])));
        args["workspace"] = json!(directory);
        if !directory.exists() {
            std::fs::create_dir_all(&directory)?;
            created = Some(directory);
        }
    }
    let v = admin::create(&tx, &cfg, &args).inspect_err(|_| {
        if let Some(path) = created {
            let _ = std::fs::remove_dir(path);
        }
    })?;
    let g = &v["group"];
    let id = required(g, "id")?;
    let roster = group::roster(&tx, id)?
        .iter()
        .map(|m| json!({"id":m.id,"name":m.name}))
        .collect::<Vec<_>>();
    tx.commit()?;
    drop(c);
    event(&t.core, id, true, None, "session.list.changed", json!({}));
    Ok(
        json!({"groupId":id,"requestId":v["requestId"],"members":roster,"ownerKind":g["ownerKind"],"workspaceShared":p["shareWorkspace"]==true}),
    )
}
pub(super) fn budget(c: &Connection, t: &Turn, target: &str) -> Result<i64, RpcError> {
    let mut deadline = now_ms() + 240000;
    let mut group = t.sid.clone();
    let mut client = t.task().map(str::to_owned);
    for _ in 0..8 {
        if group == target {
            return Err(invalid("delegation_cycle"));
        }
        let Some((src,send,end))=c.query_row("SELECT source,source_send,deadline FROM delegations WHERE target=? AND target_send=?",params![group,client],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,i64>(2)?))).optional()? else{return Ok(deadline)};
        deadline = deadline.min(end - 5000);
        if deadline <= now_ms() {
            return Err(invalid("delegation_timeout"));
        }
        group = src;
        client = send;
    }
    Err(invalid("delegation_depth"))
}
pub(super) fn prepare(c: &Connection, t: &Turn, p: &Value) -> Result<(Value, bool), RpcError> {
    let a = access(c, t, p, "send")?;
    let sid = required(p, "groupId")?;
    let key = required(p, "clientRequestId")?;
    if !p["tasks"].is_null()
        && (a["delegate"] != true || admin::owner(c, sid)?.as_deref() != a["id"].as_str())
    {
        return Err(invalid("external_owner_required"));
    }
    if required(p, "text")?.len() > 32768 {
        return Err(invalid("message_too_long"));
    }
    if let Some(prev) = opt(p, "previousRequestId")?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1
            FROM delegations
            WHERE id=?
            AND participant=?
            AND operation='send')",
            params![prev, a["id"].as_str()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("invalid_reference"));
    }
    let fp = digest(p);
    let saved = c
        .query_row(
            "SELECT id,target_send,fingerprint,participant
            FROM delegations
            WHERE source=?
            AND member=?
            AND client_key=?",
            params![t.sid, t.member(), key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let mut d = p.clone();
    d["participantId"] = a["id"].clone();
    d["name"] = a["name"].clone();
    if let Some((id, client, hash, participant)) = saved {
        if fp != hash || a["id"] != participant {
            return Err(invalid("idempotency_conflict"));
        }
        d["requestId"] = json!(id);
        d["clientSendId"] = json!(client);
        return Ok((d, true));
    }
    d["requestId"] = json!(new_id());
    d["clientSendId"] = json!(new_id());
    d["deadline"] = json!(budget(c, t, sid)?);
    d["fingerprint"] = json!(fp);
    Ok((d, false))
}
pub(super) fn record(
    c: &Connection,
    t: &Turn,
    d: &Value,
    seq: i64,
) -> Result<Vec<Value>, RpcError> {
    let a = access(c, t, d, "send")?;
    if a["id"] != d["participantId"] || d["deadline"].as_i64().unwrap_or(0) <= now_ms() {
        return Err(invalid("authorization_changed"));
    }
    let s = |k: &str| d[k].as_str();
    c.execute("INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,previous,deadline,status,created) VALUES(?,?,?,?,?,?,?,'send',?,?,?,?,?,?,'accepted',?)",params![s("requestId"),t.sid,t.member(),t.task(),t.work_execution,s("clientRequestId"),s("fingerprint"),s("groupId"),s("participantId"),s("clientSendId"),seq,s("previousRequestId"),d["deadline"].as_i64(),now_ms()])?;
    if d["tasks"].is_null() {
        return Ok(vec![]);
    }
    if a["delegate"] != true {
        return Err(invalid("delegate_required"));
    }
    work::external_action(c, d, &json!({"action":"publish","tasks":d["tasks"]}))
}
pub(super) fn receipt(c: &Connection, t: &Turn, p: &Value) -> RpcResult {
    let a = access(c, t, p, "send")?;
    c.query_row("SELECT id,target,target_send,trigger_seq,status
            FROM delegations
            WHERE id=?
            AND participant=?",params![required(p,"requestId")?,a["id"].as_str()],|r|Ok(json!({"requestId":r.get::<_,String>(0)?,"groupId":r.get::<_,String>(1)?,"clientSendId":r.get::<_,String>(2)?,"triggerSeq":r.get::<_,i64>(3)?,"status":r.get::<_,String>(4)?}))).optional()?.ok_or_else(||invalid("unknown_request"))
}

fn read(c: &Connection, t: &Turn, p: &Value) -> RpcResult {
    let a = access(c, t, p, "read")?;
    let sid = required(p, "groupId")?;
    let request = opt(p, "requestId")?;
    let mut status = None;
    let mut jobs = vec![];
    if let Some(id) = request {
        status = Some(
            c.query_row(
                "SELECT status FROM delegations WHERE id=? AND participant=? AND operation='send'",
                params![id, a["id"].as_str()],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| invalid("invalid_reference"))?,
        );
        if a["delegate"] == true && admin::owner(c, sid)?.as_deref() == a["id"].as_str() {
            let mut q = c.prepare(
                "SELECT id,title,state,updated,runner,acceptance
            FROM group_work
            WHERE sid=?
            AND request_id=?
            AND published_seq>?
            ORDER BY rowid",
            )?;
            jobs=q.query_map(params![sid,id,a["after"].as_i64()],|r|Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"updatedAt":r.get::<_,i64>(3)?,"runner":r.get::<_,Option<String>>(4)?,"acceptance":r.get::<_,Option<String>>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        }
    }
    let after = p["afterSeq"]
        .as_i64()
        .unwrap_or(0)
        .max(a["after"].as_i64().unwrap());
    let limit = p["limit"].as_i64().unwrap_or(20).clamp(1, 50);
    let mut q=c.prepare("SELECT m.seq,m.author,m.content,coalesce(g.name,e.name),e.id IS NOT NULL FROM messages m
 LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
 LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
 WHERE m.session_id=?1 AND m.seq>?2 AND m.visibility='public' AND m.content<>'' AND
 (?3 IS NULL OR EXISTS(SELECT 1 FROM group_task_evidence ev JOIN delegations d ON d.target=ev.group_id AND d.target_send=ev.client_send_id WHERE d.id=?3 AND ev.kind='publicMessages' AND ev.ref=cast(m.seq AS TEXT)))
 ORDER BY m.seq LIMIT ?4")?;
    let rows=q.query_map(params![sid,after,request,limit+1],|r|Ok(json!({"seq":r.get::<_,i64>(0)?,"author":r.get::<_,Option<String>>(1)?,"text":r.get::<_,String>(2)?,"name":r.get::<_,Option<String>>(3)?,"external":r.get::<_,bool>(4)?})))?;
    let mut messages = vec![];
    let mut bytes = 0;
    let mut more = false;
    for row in rows {
        let row = row?;
        if messages.len() >= limit as usize || bytes >= 24576 {
            more = true;
            break;
        }
        bytes += row.to_string().len();
        messages.push(row);
    }
    Ok(
        json!({"source":"external_public_data","groupId":sid,"requestId":request,"status":status,"work":jobs,"afterSeq":messages.last().map(|v|&v["seq"]),"hasMore":more,"messages":messages}),
    )
}
async fn wait(t: &Turn, p: &Value) -> RpcResult {
    let end = now_ms() + p["waitMs"].as_i64().unwrap_or(0).clamp(0, 15000);
    loop {
        let v = read(&*db(&t.core)?, t, p)?;
        if now_ms() >= end
            || v["status"] != "running"
            || v["work"]
                .as_array()
                .unwrap()
                .iter()
                .any(|j| matches!(j["state"].as_str(), Some("submitted" | "proposed")))
            || (p.get("afterSeq").is_some() && !v["messages"].as_array().unwrap().is_empty())
        {
            return Ok(v);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
pub(super) fn verify_decision(c: &Connection, t: &Turn, p: &Value, cancel: bool) -> RpcResult {
    let a = access(c, t, p, if cancel { "send" } else { "delegate" })?;
    let mut d = p.clone();
    d["participantId"] = a["id"].clone();
    d["clientSendId"] = json!(
        c.query_row(
            "SELECT target_send
            FROM delegations
            WHERE id=?
            AND participant=?
            AND execution=?
            AND status='running'
            AND deadline>?",
            params![
                required(p, "requestId")?,
                a["id"].as_str(),
                t.work_execution,
                now_ms()
            ],
            |r| r.get::<_, String>(0)
        )
        .optional()?
        .ok_or_else(|| invalid("decision_expired"))?
    );
    Ok(d)
}
pub(super) fn decide(t: &Turn, p: &Value) -> Result<Vec<Value>, RpcError> {
    let mut c = db(&t.core)?;
    let tx = c.transaction()?;
    let d = verify_decision(&tx, t, p, false)?;
    let msgs = work::external_action(&tx, &d, p)?;
    tx.commit()?;
    Ok(msgs)
}
pub(super) fn supervise(core: Core, sid: String, id: String) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let state = db(&core).and_then(|c| {
                Ok(c.query_row(
                    "SELECT deadline>?
            AND e.revoked IS NULL
            AND EXISTS(SELECT 1
            FROM group_work w
            WHERE w.sid=d.source
            AND w.execution=d.execution
            AND w.state='active')
            FROM delegations d
            JOIN external_participants e ON e.id=d.participant
            WHERE d.id=?
            AND d.status IN ('accepted','running')",
                    params![now_ms(), id],
                    |r| r.get::<_, bool>(0),
                )
                .optional()?)
            });
            match state {
                Ok(None) => break,
                Ok(Some(true)) => continue,
                Err(err) => eprintln!("delegation monitor {id}: {err}"),
                Ok(Some(false)) => {}
            }
            if let Err(err) = group::expire(&core, &sid, &id).await {
                eprintln!("delegation stop {id}: {err}")
            } else {
                break;
            }
        }
    });
}
pub(super) async fn tool(t: &Turn, call: &Value) -> RpcResult {
    let name = required(call, "name")?;
    let p = &call["input"];
    let keys = match name {
        "group_create_child" => "title members clientRequestId ownerKind shareWorkspace",
        "group_external_send" => {
            "groupId text clientRequestId previousRequestId tasks recipientIds"
        }
        "group_external_read" => "groupId requestId afterSeq limit waitMs",
        "group_external_decide" => "groupId requestId id updatedAt action reason acceptance",
        _ => return Err(invalid("invalid_tool")),
    };
    let mut entry = origin(t, p);
    entry["callId"] = call["id"].clone();
    let result = if p
        .as_object()
        .is_none_or(|o| o.keys().any(|k| !keys.split_whitespace().any(|x| x == k)))
    {
        Err(invalid("reserved_identity_or_unknown_parameter"))
    } else {
        match name {
            "group_create_child" => create(t, p),
            "group_external_send" => group::incoming(t, p).await,
            "group_external_read" => wait(t, p).await,
            _ => group::decision(t, p).await,
        }
    };
    if let Ok(v) = &result {
        if v["groupId"].is_string() {
            entry["groupId"] = v["groupId"].clone();
        }
        entry["requestId"] = v["requestId"].clone();
    }
    // Persist only a stable error code. Provider text and private paths stay local.
    let decision = match &result {
        Ok(_) => "allowed".to_owned(),
        Err(err) => {
            let code = err.message.split(':').next().unwrap_or_default();
            if !code.is_empty()
                && code.len() <= 64
                && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                format!("denied:{code}")
            } else {
                "denied".to_owned()
            }
        }
    };
    admin::audit(&*db(&t.core)?, &entry, name, &decision)?;
    Ok(json!({"ok":true,"content":result?.to_string()}))
}
