//! Independent local callers. Binding proves identity, never group access.
use super::*;

const SOURCE: &str = "@caller";
const DENIED: &str = "此身份没有有效授权，请核对调用环境和群权限";
#[derive(Default)]
pub(in crate::native) struct Channel {
    id: Option<String>,
    challenge: Option<String>,
}
fn only(p: &Value, keys: &str) -> Result<(), RpcError> {
    if !p
        .as_object()
        .is_some_and(|o| o.keys().all(|k| keys.split_whitespace().any(|s| s == k)))
    {
        return Err(invalid("此入口不接受额外参数或指定作者"));
    }
    Ok(())
}
fn caller(c: &Connection, id: &str) -> Result<String, RpcError> {
    c.query_row(
        "SELECT name FROM independent_callers WHERE id=? AND revoked IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| invalid(DENIED))
}
pub(in crate::native) fn admin(core: &Core, method: &str, p: &Value) -> RpcResult {
    let mut c = db(core)?;
    let tx = c.transaction()?;
    let v = match method {
        "caller.register" => {
            only(p, "name")?;
            let name = required(p, "name")?.trim();
            if name.chars().any(char::is_control) || tx.query_row("SELECT EXISTS(SELECT 1 FROM independent_callers WHERE name=? AND revoked IS NULL)",[name],|r|r.get::<_,bool>(0))?{return Err(invalid("请使用可区分的单行名称"))}
            let id = new_id();
            tx.execute(
                "INSERT INTO independent_callers(id,name,created) VALUES(?,?,?)",
                params![id, name, now_ms()],
            )?;
            if !crate::caller_key::create(&core.profile, &id) {
                return Err(invalid(
                    "无法创建 Windows 本机绑定，请核对当前系统账户的凭据存储",
                ));
            }
            json!({"callerId":id,"name":name})
        }
        "caller.list" => {
            let mut q =
                tx.prepare("SELECT id,name,revoked FROM independent_callers ORDER BY rowid")?;
            let rows=q.query_map([],|r|Ok(json!({"callerId":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"revokedAt":r.get::<_,Option<i64>>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            return Ok(json!({"callers":rows}));
        }
        "caller.revoke" => {
            only(p, "callerId")?;
            let id = required(p, "callerId")?;
            caller(&tx, id)?;
            let now = now_ms();
            tx.execute(
                "UPDATE independent_callers SET revoked=? WHERE id=?",
                params![now, id],
            )?;
            let n=tx.execute("UPDATE external_participants SET revoked=? WHERE source='@caller' AND member=? AND revoked IS NULL",params![now,id])?;
            json!({"revoked":true,"groups":n})
        }
        _ => return Err(invalid(DENIED)),
    };
    tx.commit()?;
    drop(c);
    event(core,"",false,None,"session.list.changed",json!({"participantsChanged":true}));
    Ok(v)
}
pub(in crate::native) async fn restricted(
    core: &Core,
    peer: u64,
    method: &str,
    p: &Value,
) -> RpcResult {
    let (id, nonce) = {
        let mut peers = core.peers.lock().unwrap();
        let ch = peers
            .get_mut(&peer)
            .and_then(|a| a.participant.as_mut())
            .ok_or_else(|| invalid(DENIED))?;
        if method == "participant.hello" {
            let id = required(p, "callerId")?;
            if ch.id.as_deref().is_some_and(|old| old != id) {
                return Err(invalid(DENIED));
            }
            ch.id = Some(id.to_owned());
            ch.challenge = Some(new_id());
            return Ok(
                json!({"profile":core.profile,"rootTag":crate::caller_key::root_tag(&core.root),"challenge":ch.challenge}),
            );
        }
        if method != "participant.invoke" {
            return Err(invalid("调用者不能使用管理接口"));
        }
        (
            ch.id.clone().ok_or_else(|| invalid(DENIED))?,
            ch.challenge.take().ok_or_else(|| invalid(DENIED))?,
        )
    };
    let action = required(p, "action")?;
    if !crate::caller_key::verify(
        &core.profile,
        &id,
        &nonce,
        action,
        &p["input"],
        required(p, "proof")?,
    ) {
        return Err(invalid(DENIED));
    }
    invoke(core, &id, action, &p["input"]).await
}
fn groups(c: &Connection, id: &str) -> Result<Vec<Value>, RpcError> {
    let mut q=c.prepare("SELECT e.target,s.title,e.id,e.can_read,e.can_send,e.can_delegate,e.after_seq FROM external_participants e JOIN sessions s ON s.id=e.target WHERE e.source='@caller' AND e.member=? AND e.revoked IS NULL ORDER BY e.rowid")?;
    Ok(q.query_map([id],|r|Ok(json!({"groupId":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"participantId":r.get::<_,String>(2)?,"read":r.get::<_,bool>(3)?,"send":r.get::<_,bool>(4)?,"delegate":r.get::<_,bool>(5)?,"historyAfterSeq":r.get::<_,i64>(6)?})))?.collect::<rusqlite::Result<_>>()?)
}
fn access(c: &Connection, id: &str, p: &Value, right: &str) -> RpcResult {
    caller(c, id)?;
    participation::access(c, SOURCE, id, required(p, "groupId")?, right)
        .map_err(|_| invalid(DENIED))
}
fn events(c: &Connection, a: &Value, p: &Value) -> RpcResult {
    let pid = required(a, "id")?;
    let cursor = opt(p, "cursor")?;
    let mut after = 0;
    if let Some(cursor) = cursor {
        after = cursor
            .strip_prefix(&format!("{pid}:"))
            .and_then(|n| n.parse::<i64>().ok())
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("游标与当前参与身份不符"))?;
        if after > 0
            && !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM participation_events WHERE participant=? AND seq=?)",
                params![pid, after],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid("事件游标已失效"));
        }
    }
    let mut q=c.prepare("SELECT seq,kind,ref,request,outcome FROM participation_events WHERE participant=? AND seq>? AND ((kind='mention' AND ? AND CAST(ref AS INTEGER)>?) OR (kind='result' AND ?)) ORDER BY seq LIMIT 100")?;
    let rows=q.query_map(params![pid,after,a["read"].as_bool(),a["after"].as_i64(),a["delegate"].as_bool()],|r|{
 let seq=r.get::<_,i64>(0)?;
 Ok(json!({"eventId":seq,"participantId":pid,"groupId":p["groupId"],"event":r.get::<_,String>(1)?,"ref":r.get::<_,String>(2)?,"requestId":r.get::<_,Option<String>>(3)?,"status":r.get::<_,Option<String>>(4)?}))
 })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let next = rows
        .last()
        .and_then(|m| m["eventId"].as_i64())
        .unwrap_or(after);
    Ok(json!({"events":rows,"cursor":format!("{pid}:{next}")}))
}
fn receipt_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
 "groupId":r.get::<_,String>(1)?,"participantId":r.get::<_,String>(2)?,"triggerSeq":r.get::<_,i64>(3)?,
 "requestId":r.get::<_,Option<String>>(4)?,"clientSendId":r.get::<_,Option<String>>(5)?,"status":r.get::<_,Option<String>>(6)?.unwrap_or_else(||"published".into()),"deadline":r.get::<_,Option<i64>>(7)?,"previousRequestId":r.get::<_,Option<String>>(8)?,"clientRequestId":r.get::<_,String>(0)?
 }))
}
// Receipts always bind the current participant; `clientRequestId`/`requestId`
// only narrow within that boundary and both must hit the same row.
fn receipt(
    c: &Connection,
    a: &Value,
    client_key: Option<&str>,
    request_id: Option<&str>,
) -> RpcResult {
    const HEAD: &str = "SELECT r.client_key,r.target,r.participant,r.seq,r.request,d.target_send,d.status,d.deadline,d.previous FROM caller_receipts r LEFT JOIN delegations d ON r.request=d.id WHERE r.participant=?1";
    let pid = a["id"].as_str();
    let found = match (client_key, request_id) {
        (Some(key), Some(req)) => c
            .query_row(
                &format!("{HEAD} AND r.client_key=?2 AND r.request=?3"),
                params![pid, key, req],
                receipt_row,
            )
            .optional()?,
        (Some(key), None) => c
            .query_row(
                &format!("{HEAD} AND r.client_key=?2"),
                params![pid, key],
                receipt_row,
            )
            .optional()?,
        (None, Some(req)) => c
            .query_row(
                &format!("{HEAD} AND r.request=?2"),
                params![pid, req],
                receipt_row,
            )
            .optional()?,
        (None, None) => return Err(invalid("缺少有效字符串 clientRequestId 或 requestId")),
    };
    found.ok_or_else(|| invalid("当前参与身份下找不到这条回执"))
}

fn delivery_summary(c: &Connection, a: &Value, base: &Value) -> RpcResult {
    let sid = required(base, "groupId")?;
    let after = a["after"].as_i64().unwrap_or(0);
    let Some(req_id) = base["requestId"].as_str() else {
        return Ok(json!({"publicSeqs": [], "works": []}));
    };
    let mut seq_q = c.prepare(
        "SELECT DISTINCT m.seq
         FROM messages m
         JOIN group_task_evidence ev
           ON ev.group_id = m.session_id
          AND ev.kind = 'publicMessages'
          AND ev.ref = cast(m.seq AS TEXT)
         JOIN delegations d
           ON d.target = ev.group_id
          AND d.target_send = ev.client_send_id
         WHERE m.session_id = ?1
           AND m.seq > ?2
           AND m.visibility = 'public'
           AND m.content <> ''
           AND d.id = ?3
         ORDER BY m.seq",
    )?;
    let public_seqs: Vec<i64> = seq_q
        .query_map(params![sid, after, req_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut work_q = c.prepare(
        "SELECT w.id,
                CASE WHEN w.reason = 'withdrawn' THEN 'withdrawn' ELSE w.state END,
                w.title
         FROM group_work w
         WHERE w.sid = ?1
           AND (w.request_id = ?2 OR EXISTS(SELECT 1 FROM work_grants g WHERE g.work = w.id AND g.scope = ?2))
           AND NOT EXISTS(SELECT 1 FROM automatic_work a WHERE a.work = w.id)
           AND coalesce(w.published_seq, 0) > ?3
         ORDER BY w.updated, w.rowid",
    )?;
    let works: Vec<Value> = work_q
        .query_map(params![sid, req_id, after], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "state": r.get::<_, String>(1)?,
                "title": r.get::<_, String>(2)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"publicSeqs": public_seqs, "works": works}))
}
pub(super) async fn invoke(core: &Core, id: &str, action: &str, input: &Value) -> RpcResult {
    let mut p = input.clone();
    {
        let c = db(core)?;
        let name = caller(&c, id)?;
        let keys = match action {
            "whoami" => {
                only(&p, "")?;
                return Ok(json!({"callerId":id,"name":name,"groups":groups(&c,id)?}));
            }
            "read" => "afterSeq limit requestId",
            "post" => "clientRequestId text notifyParticipantId",
            "delegate" => "clientRequestId text previousRequestId",
            "receipt" => "clientRequestId requestId",
            "events" => "cursor",
            _ => return Err(invalid("调用者不能执行此操作")),
        };
        only(&p, &format!("group groupId {keys}"))?;
        if let Some(title) = opt(&p, "group")? {
            if p.get("groupId").is_some() {
                return Err(invalid("请选择一个群"));
            }
            let opts: Vec<_> = groups(&c, id)?
                .into_iter()
                .filter(|g| g["title"] == title)
                .collect();
            if opts.len() > 1 {
                return Err(invalid(format!(
                    "有同名群，请按 groupId 选择 {}",
                    json!(opts)
                )));
            }
            p["groupId"] = opts.first().ok_or_else(|| invalid(DENIED))?["groupId"].clone();
            p.as_object_mut().unwrap().remove("group");
        }
        if action == "events" {
            let a = access(&c, id, &p, "read").or_else(|_| access(&c, id, &p, "delegate"))?;
            return events(&c, &a, &p);
        }
        if action == "read" {
            let a = access(&c, id, &p, "read")?;
            let mut v = cross::public_read(&c, &a, &p, false)?;
            let mut q=c.prepare("SELECT id,name FROM external_participants WHERE target=? AND revoked IS NULL AND can_read AND id<>?")?;
            let targets = q
                .query_map(params![p["groupId"].as_str(), a["id"].as_str()], |r| {
                    Ok(json!({"participantId":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v["canNotify"] = json!(targets);
            return Ok(v);
        }
        let a = access(&c, id, &p, "send")?;
        if action == "receipt" {
            let mut v = receipt(
                &c,
                &a,
                opt(&p, "clientRequestId")?,
                opt(&p, "requestId")?,
            )?;
            if a["read"] == true {
                v["delivery"] = delivery_summary(&c, &a, &v)?;
            }
            return Ok(v);
        }
        p["participantId"] = a["id"].clone();
    }
    group::independent_send(core, id, action, &p).await
}

pub(super) fn prepare(
    c: &Connection,
    id: &str,
    action: &str,
    p: &Value,
) -> Result<(Value, bool), RpcError> {
    let a = access(c, id, p, "send")?;
    if a["id"] != p["participantId"] || (action == "delegate" && a["delegate"] != true) {
        return Err(invalid(DENIED));
    }
    let key = required(p, "clientRequestId")?;
    required(p, "text")?;
    let hash = digest(&json!([action, p]));
    if let Some(saved) = c
        .query_row(
            "SELECT fingerprint FROM caller_receipts WHERE caller=? AND client_key=?",
            params![id, key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        if saved != hash {
            return Err(invalid("同一发送键已用于其他请求"));
        }
        return Ok((receipt(c, &a, Some(key), None)?, true));
    }
    let mut d = p.clone();
    d["callerId"] = json!(id);
    d["fingerprint"] = json!(hash);
    if action == "delegate" {
        if let Some(prev)=opt(p,"previousRequestId")? && !c.query_row("SELECT EXISTS(SELECT 1 FROM delegations WHERE id=? AND participant=? AND operation='send')",params![prev,a["id"].as_str()],|r|r.get::<_,bool>(0))?{return Err(invalid("无法引用此请求"))}
        d["requestId"] = json!(new_id());
        d["clientSendId"] = json!(new_id());
    }
    Ok((d, false))
}
// This runs under the same transaction as the public message and rechecks
// the grant after waiting for the floor.
pub(super) fn record(c: &Connection, d: &Value, seq: i64) -> Result<Vec<Value>, RpcError> {
    let s = |k: &str| d[k].as_str();
    let id = required(d, "callerId")?;
    let a = access(c, id, d, "send")?;
    if a["id"] != d["participantId"] {
        return Err(invalid(DENIED));
    }
    if let Some(req) = s("requestId") {
        if a["delegate"] != true {
            return Err(invalid(DENIED));
        }
        c.execute("INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,previous,status,created)
    VALUES(?,'@caller',?,?,?,'send',?,?,?,?,?,'accepted',?)",params![req,id,s("clientRequestId"),s("fingerprint"),s("groupId"),s("participantId"),s("clientSendId"),seq,s("previousRequestId"),now_ms()])?;
    }
    if let Some(recipient) = opt(d, "notifyParticipantId")? {
        if recipient==required(&a,"id")? || !c.query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE id=? AND target=? AND revoked IS NULL AND can_read)",params![recipient,s("groupId")],|r|r.get::<_,bool>(0))?{return Err(invalid("请选择本群可接收通知的其他参与者"))}
        participation::mention(c, required(d, "groupId")?, recipient, seq)?;
    }
    c.execute("INSERT INTO caller_receipts(caller,client_key,fingerprint,participant,target,seq,request) VALUES(?,?,?,?,?,?,?)",params![id,s("clientRequestId"),s("fingerprint"),s("participantId"),s("groupId"),seq,s("requestId")])?;
    Ok(vec![])
}
pub(super) fn result(c: &Connection, id: &str, d: &Value) -> RpcResult {
    let a = access(c, id, d, "send")?;
    receipt(c, &a, Some(required(d, "clientRequestId")?), None)
}

#[cfg(test)]
mod tests;
