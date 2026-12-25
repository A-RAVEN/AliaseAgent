//! Persistent group work. The send ledger and the scheduler's lease are not grants.
use super::*;
use std::collections::BTreeSet;

// A resource class, never a tool binding.
pub(super) const ATTACHMENT: &str = "visible_attachments";
const READERS: [&str; 6] = [
    ATTACHMENT,
    "read_file",
    "list_dir",
    "glob_file",
    "grep_file",
    "get_current_time",
];
const ACTIONS: [&str; 11] = [
    "publish", "claim", "propose", "approve", "reject", "submit", "confirm", "cancel", "reopen",
    "fail", "delete",
];

use store::cross::owner;
pub(super) mod proof;
mod handoff;
pub(super) mod dispatch;
pub(super) mod automatic;
mod surface;
pub(super) use surface::surface;
pub(super) use handoff::{offers, assignment, assignment_seqs};
fn list(c: &Connection, sid: &str, id: Option<&str>, current: bool) -> RpcResult {
    list_for(c, sid, id, current, None)
}
fn list_for(
    c: &Connection,
    sid: &str,
    id: Option<&str>,
    current: bool,
    member: Option<&str>,
) -> RpcResult {
    visible_work(c,sid,id,current,member,None)
}

fn visible_work(
    c:&Connection, sid:&str, id:Option<&str>, current:bool, member:Option<&str>, scope:Option<&str>,
)->RpcResult{
    let mut q=c.prepare("SELECT id,title,publisher,state,runner,execution,reason,updated,acceptance FROM group_work
     WHERE sid=?1 AND (?2 IS NULL OR id=?2)
     AND (?5 IS NULL OR request_id=?5 OR (request_id IS NULL AND state NOT IN ('done','failed','cancelled','rejected')))
     AND (?4 IS NULL OR EXISTS(SELECT 1 FROM group_members m WHERE m.group_session_id=?1 AND m.id=?4 AND m.removed_at IS NULL AND (m.history_after_seq IS NULL OR coalesce(published_seq,0)>m.history_after_seq)) OR EXISTS(SELECT 1 FROM external_participants e WHERE e.target=?1 AND e.id=?4 AND e.revoked IS NULL AND e.can_delegate AND published_seq>e.after_seq)) AND (NOT ?3 OR state NOT IN ('done','rejected','cancelled','failed')) ORDER BY updated,rowid")?;
    let mut rows=q.query_map(params![sid,id,current,member,scope],|r|Ok(json!({
        "id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"publisher":r.get::<_,String>(2)?,
        "state":r.get::<_,String>(3)?,"runner":r.get::<_,Option<String>>(4)?,"executionId":r.get::<_,Option<String>>(5)?,
        "reason":r.get::<_,Option<String>>(6)?,"updatedAt":r.get::<_,i64>(7)?,"acceptance":r.get::<_,Option<String>>(8)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if member.is_none() || owner(c,sid)?.as_deref()==member {
        for row in &mut rows {proof::decorate(c,sid,row)?;}
    } else {
        for row in &mut rows {
            if row["runner"].as_str()==member && row["state"]=="active" {
                proof::decorate(c,sid,row)?;
                // A runner sees its own actionable result, not manager audit records.
                if let Some(fields)=row["verification"].as_object_mut() {
                    fields.retain(|key,_| matches!(key.as_str(),"results"|"summary"|"ready"));
                }
            }
        }
    }
    if id.is_some() {
        return rows
            .into_iter()
            .next()
            .ok_or_else(|| invalid("work_not_found"));
    }
    Ok(Value::Array(rows))
}

fn active(c: &Connection, turn: &Turn, member: &str) -> Result<Option<(String, String)>, RpcError> {
    Ok(c.query_row(
        "SELECT id,execution FROM group_work WHERE sid=? AND runner=? AND state='active'
         AND (request_id IS NULL OR request_id=?)",
        params![turn.sid, member, turn.lease["requestId"].as_str()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?)
}

// Reserve a normal history sequence for visibility boundaries, without
// advancing the public speech cursor. Only structured readers project it.
fn notice(
    c: &Connection,
    sid: &str,
    actor: Option<&str>,
    send: Option<&str>,
    job: &Value,
    action: &str,
    step: Option<&str>,
    attempt: Option<&str>,
) -> RpcResult {
    let now = now_ms();
    let mut record = json!({
        "workId":job["id"], "title":job["title"], "action":action, "state":job["state"],
        "clientSendId":send, "stepId":step, "attemptId":attempt, "actor":actor, "createdAt":now,
        "runner":job["runner"]
    });
    if let Some(summary)=job["verification"]["summary"].as_str()
        && matches!(action,"submit"|"confirm"|"fail") {
        record["summary"]=json!(summary);
    }
    if action=="fail" && job["verification"]["fileMissing"]==true {
        record["issue"]=json!("file_missing");
    }
    if job["automatic"] == true {
        record["automatic"] = json!(true);
        if job["deliverySeq"].is_i64() {record["deliverySeq"] = job["deliverySeq"].clone();}
    }
    if matches!(action,"publish"|"reopen") && job["invited"].is_string() {
        record["invited"] = job["invited"].clone();
    }
    if action == "reopen" && job["previousRunner"].is_string() {
        record["previousRunner"] = job["previousRunner"].clone();
        record["submissionSeq"] = job["submissionSeq"].clone();
        // WORK_PROJECTION strips free-text reason; it is never nested.
        record["reason"] = job["revisionNote"].clone();
    }
    c.execute("INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES(?,?,'assistant',?,?,?,'work-event')",
        params![new_id(),sid,record.to_string(),now,actor])?;
    let seq = ledger::assign_inserted_seq(c)?;
    record.as_object_mut().unwrap().remove("reason");
    record.as_object_mut().unwrap().remove("invited");
    record["seq"] = json!(seq);
    record["currentState"] = job["state"].clone();
    record["currentRunner"] = job["runner"].clone();
    record["currentUpdatedAt"] = job["updatedAt"].clone();
    if matches!(action, "publish" | "propose") {
        c.execute(
            "UPDATE group_work SET published_seq=? WHERE id=?",
            params![seq, job["id"].as_str()],
        )?;
    }
    c.execute("UPDATE sessions SET updated_at=? WHERE id=?", params![now, sid])?;
    ledger::evidence(c, sid, send, "workEvents", Some(&seq.to_string()), None)?;
    Ok(record)
}

// A foreground claim and its optional, actual utterance commit together.
// Background notes still go through the ordered speech queue after commit.
fn claim_note(c: &Connection, a: &Actor<'_>, text: &str, input: &Value) -> RpcResult {
    let now = now_ms();
    let id = new_id();
    c.execute("INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES(?,?,'assistant',?,?,?,'public')",
        params![id,a.sid,text,now,a.member])?;
    let seq = ledger::assign_inserted_seq(c)?;
    ledger::evidence(c, a.sid, a.send, "publicMessages", Some(&seq.to_string()),
        Some(&json!({"source":"claim","stepId":a.step,"attemptId":a.attempt,"workId":input["id"],"author":a.member,"call":a.request,"attention":input["attention"],"audience":input["audience"]})))?;
    Ok(json!({"id":id,"sessionId":a.sid,"author":a.member,"role":"assistant","visibility":"public",
        "content":text,"seq":seq,"createdAt":now,"attachments":[],"isFinal":false}))
}

struct Actor<'a> {
    sid: &'a str,
    scope: Option<&'a str>,
    member: Option<&'a str>,
    send: Option<&'a str>,
    request: &'a str,
    turn_key: Option<&'a str>,
    step: Option<&'a str>,
    attempt: Option<&'a str>,
    foreground: bool,
    through: Option<i64>,
}

// All reads and writes here are under the same SQLite transaction.
fn transition(
    c: &Connection,
    a: Actor<'_>,
    input: &Value,
) -> Result<(Value, Vec<Value>), RpcError> {
    transition_for(c,a,input,None)
}

fn transition_for(c:&Connection, a:Actor<'_>, input:&Value, turn:Option<&Turn>) -> Result<(Value,Vec<Value>),RpcError> {
    let sid = a.sid;
    let actor = a.member.unwrap_or("@operator");
    let host = owner(c, sid)?;
    if a.member.is_some() && host.is_none() {
        return Err(invalid("owner_required"));
    }
    let can_publish = host.as_deref() == Some(actor);
    let action = required(input, "action")?;
    if a.member.is_some() && !ACTIONS.contains(&action) {
        return Err(invalid("work_action_denied"));
    }
    let fingerprint = digest(input);
    if let Some((hash, stored)) = c
        .query_row(
            "SELECT fingerprint,result FROM work_events WHERE sid=? AND actor=? AND request=?",
            params![sid, actor, a.request],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        if hash != fingerprint {
            return Err(invalid("work_call_conflict"));
        }
        let result:Value=serde_json::from_str(&stored)?;
        if a.member.is_some() && !can_publish && matches!(action,"confirm"|"publish"|"approve"|"reject"|"reopen"|"delete"){
            return Err(invalid("work_role_denied"));
        }
        if let Some(member)=a.member && action!="delete"{
            for item in result.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&result)){
                list_for(c,sid,Some(required(item,"id")?),false,Some(member))?;
            }
        }
        return Ok((result, Vec::new()));
    }
    // A retry changes attemptId but retains the scheduled stepId.
    if host.as_deref() == Some(actor) && matches!(action, "publish" | "claim") {
        let opposite = if action == "claim" {
            "publish"
        } else {
            "claim"
        };
        let conflict: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action=?)",
            params![sid, actor, a.turn_key, opposite],
            |row| row.get(0),
        )?;
        if conflict {
            return Err(invalid("work_turn_conflict"));
        }
    }
    // Operator actions may have no live lease. Only use the actual
    // publication record, never an adjacent chat utterance, for attribution.
    let origin = if a.send.is_none() && a.member.is_none() {
        c.query_row("SELECT json_extract(m.content,'$.clientSendId') FROM group_work w
            JOIN messages m ON m.session_id=w.sid AND m.seq=w.published_seq
            WHERE w.sid=? AND w.id=? AND m.visibility='work-event'",
            params![sid,input["id"].as_str()], |r|r.get::<_,Option<String>>(0)).optional()?.flatten()
    } else { None };
    let mut result = if action == "publish" {
        if !can_publish {
            return Err(invalid("work_role_denied"));
        }
        let tasks = input["tasks"]
            .as_array()
            .filter(|tasks| !tasks.is_empty())
            .ok_or_else(|| {
                invalid(
                    "work_tasks_required: publish 请填写 title 和 acceptance，批量用非空 tasks 数组",
                )
            })?;
        let mut jobs = Vec::with_capacity(tasks.len());
        for (index,task) in tasks.iter().enumerate() {
            let field=|key:&str|task[key].as_str().map(str::trim).filter(|v|!v.is_empty())
                .ok_or_else(||invalid(format!("tasks[{index}].{key} 需要非空文字")));
            field("title")?;
            let acceptance=field("acceptance")?;
            let invited = dispatch::recipient(c,turn,task,index)?;
            let mut job = create(c, sid, actor, task, Some(acceptance)).map_err(|mut e|{
                if e.code == -32602 {e.message=format!("tasks[{index}].{}",e.message);}
                e
            })?;
            if let Some(id) = invited {
                job["invited"] = json!(id);
            }
            jobs.push(job);
        }
        Value::Array(jobs)
    } else if action == "propose" {
        if can_publish {
            return Err(invalid("work_role_denied"));
        }
        create(c, sid, actor, input, None)?
    } else {
        let invite=if action=="reopen" {dispatch::recipient(c,turn,input,0)?} else {None};
        let mut checked=input.clone();
        checked["inviteMember"]=json!(invite);
        let mut job=update(c, &a, actor, host.as_deref(), action, &checked)?;
        if let Some(id)=invite{job["invited"]=json!(id);}
        job
    };
    let message = if action == "claim" && a.foreground {
        opt(input, "message")?
    } else {
        None
    };
    let jobs = result
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(&result));
    if let Some(scope) = a.scope {
        for job in jobs {
            c.execute(
                "UPDATE group_work SET request_id=? WHERE sid=? AND id=? AND request_id IS NULL",
                params![scope, sid, job["id"].as_str()],
            )?;
        }
    }
    let mut messages = jobs
        .iter()
        .map(|job| notice(c, sid, a.member, a.send.or(origin.as_deref()), job, action, a.step,a.attempt))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(jobs) = result.as_array_mut() {
        for job in jobs { job.as_object_mut().unwrap().remove("invited"); }
    }
    if action=="reopen" && let Some(job)=result.as_object_mut(){job.remove("invited");}
    if let Some(text) = message.filter(|text| !text.trim().is_empty()) {
        let note = claim_note(c, &a, text,input)?;
        result["messageDelivery"] = json!({"status":"published","seq":note["seq"]});
        messages.push(note);
    } else if matches!(action, "claim" | "submit") && opt(input,"message")?.is_some() {
        // If interrupted between commit and queue admission, a replay must
        // report uncertainty rather than silently resending an utterance.
        result["messageDelivery"] = json!({"status":"unknown"});
    }
    c.execute(
        "INSERT INTO work_events(sid,actor,request,fingerprint,result,turn_key,action) VALUES(?,?,?,?,?,?,?)",
        params![sid, actor, a.request, fingerprint, result.to_string(), a.turn_key, action],
    )?;
    Ok((result, messages))
}

fn create(
    c: &Connection,
    sid: &str,
    actor: &str,
    task: &Value,
    acceptance: Option<&str>,
) -> RpcResult {
    let title = required(task, "title")?.trim();
    let id = format!("W{}", new_id());
    let state = if acceptance.is_some() {
        "open"
    } else {
        "proposed"
    };
    c.execute(
        "INSERT INTO group_work(id,sid,title,publisher,state,updated,acceptance) VALUES(?,?,?,?,?,?,?)",
        params![id, sid, title, actor, state, now_ms(), acceptance],
    )?;
    proof::publish(c,&id,task)?;
    list(c, sid, Some(&id), false)
}

fn update(
    c: &Connection,
    a: &Actor<'_>,
    actor: &str,
    host: Option<&str>,
    action: &str,
    input: &Value,
) -> RpcResult {
    let sid = a.sid;
    let id = required(input, "id")?;
    let old = list_for(c, sid, Some(id), false, a.member)?;
    if let Some(scope) = a.scope
        && c.query_row(
            "SELECT request_id IS NOT NULL AND request_id<>? FROM group_work WHERE sid=? AND id=?",
            params![scope, sid, id],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("work_belongs_to_another_request"));
    }
    let state = old["state"].as_str().unwrap();
    let manager = a.member.is_none() || host == Some(actor);
    let runner = old["runner"] == actor;
    let next = match action {
        "delete" if manager && matches!(state, "open" | "submitted" | "failed" | "proposed") => {
            // The task leaves the board. Its public history, calls and audit remain.
            c.execute(
                "DELETE FROM group_work WHERE sid=? AND id=?",
                params![sid, id],
            )?;
            let mut removed = old;
            removed["state"] = json!("deleted");
            return Ok(removed);
        }
        "fail" if (manager || runner) && matches!(state, "open" | "active" | "submitted") => {
            let reason = required(input, "reason")?.trim();
            if reason.is_empty() {
                return Err(invalid("work_failure_reason_required"));
            }
            c.execute(
                "UPDATE group_work SET reason=? WHERE id=?",
                params![reason, id],
            )?;
            if outstanding(c, &old)? {
                "stopping"
            } else {
                "failed"
            }
        }
        "claim" if state == "open" => {
            handoff::check_opening(c, a, id)?;
            if a.member.is_some() && c.query_row("SELECT EXISTS(SELECT 1 FROM work_retry_evidence WHERE work=? AND scope=? AND runner=? AND redirect=1)",params![id,a.scope,actor],|r|r.get::<_,bool>(0))?{
                return Err(invalid("本次工作已改派，请由其他成员接手。"))
            }
            if c.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND state IN ('active','stopping'))",
                params![sid,actor],|r|r.get::<_,bool>(0))?{return Err(invalid("member_busy"))}
            c.execute(
                "UPDATE group_work SET runner=?,execution=?,reason=NULL WHERE sid=? AND id=?",
                params![actor, new_id(), sid, id],
            )?;
            "active"
        }
        "claim" => return Err(invalid("work_unavailable")),
        "approve" | "reject" if state == "proposed" && host == Some(actor) => {
            c.execute(
                "UPDATE group_work SET publisher=? WHERE id=?",
                params![actor, id],
            )?;
            if action == "approve" {
                "open"
            } else {
                "rejected"
            }
        }
        "submit" if state == "active" && runner => "submitted",
        "confirm" if state == "submitted" && manager => "done",
        "reopen" if manager && matches!(state, "submitted" | "failed" | "cancelled" | "done") => {
            proof::guard_reopen(c,&old,a.member.and(a.scope),input["inviteMember"].as_str().filter(|who| *who!=actor))?;
            c.execute(
                "UPDATE group_work SET runner=NULL,execution=NULL,reason=NULL WHERE id=?",
                [&id],
            )?;
            "open"
        }
        "cancel"
            if (manager || runner)
                && matches!(state, "open" | "proposed" | "active" | "submitted") =>
        {
            c.execute("UPDATE group_work SET reason='cancelled' WHERE id=?", [&id])?;
            if outstanding(c, &old)? {
                "stopping"
            } else {
                "failed"
            }
        }
        "resolve"
            if a.member.is_none() && state == "stopping" && old["reason"] == "core_restarted" =>
        {
            c.execute("UPDATE work_audit SET decision='operator_reconciled' WHERE execution=? AND decision='started'",[old["executionId"].as_str()])?;
            "failed"
        }
        _ => return Err(invalid("work_action_denied")),
    };
    if action=="submit" && c.query_row("SELECT EXISTS(SELECT 1 FROM delegations WHERE execution=? AND operation='send' AND status<>'completed')",[old["executionId"].as_str()],|r|r.get::<_,bool>(0))? {return Err(invalid("delegation_incomplete: 请核对委托进度，失败时请 fail"))}
    if action == "submit" && outstanding(c, &old)? {
        return Err(invalid("work_still_running"));
    }
    if matches!(action,"submit"|"confirm"){
        proof::check(c,sid,&old,action,input)?;
    }
    c.execute(
        "UPDATE group_work SET state=?,updated=max(updated+1,?) WHERE sid=? AND id=?",
        params![next, now_ms(), sid, id],
    )?;
    let mut job = list(c, sid, Some(id), false)?;
    if action == "reopen" && state == "submitted" {
        if let Some((seq, event)) = handoff::latest(c, sid, id)?
            && event["action"] == "submit" && event["runner"] == old["runner"]
        {
            job["previousRunner"] = old["runner"].clone();
            job["submissionSeq"] = json!(seq);
            job["revisionNote"] = json!(opt(input, "reason")?);
        }
    }
    Ok(job)
}

fn outstanding(c: &Connection, job: &Value) -> Result<bool, RpcError> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='started')",
        [job["executionId"].as_str()],
        |r| r.get(0),
    )?)
}

pub(super) fn policy(c: &Connection, sid: &str) -> Result<BTreeSet<String>, RpcError> {
    let mut available: BTreeSet<_> = READERS.iter().map(|s| s.to_string()).collect();
    let mut q = c.prepare("SELECT binding FROM trusted_work_tools")?;
    for binding in q.query_map([], |r| r.get::<_, String>(0))? {
        available.insert(binding?);
    }
    if let Some(raw) = c
        .query_row(
            "SELECT exemptions FROM work_policy WHERE sid=?",
            [sid],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        let subset: BTreeSet<String> = serde_json::from_str(&raw)?;
        available.retain(|x| subset.contains(x));
    }
    Ok(available)
}

// Capture the actual turn before committing cancellation. A submitted task
// retains its historical runner, who may already be working on something else.
fn cancellation(
    c: &Connection,
    sid: &str,
    actor: Option<&str>,
    input: &Value,
) -> Result<Option<watch::Sender<bool>>, RpcError> {
    if !matches!(input["action"].as_str(), Some("cancel" | "fail")) {
        return Ok(None);
    }
    let target: Option<(String,Option<String>)> = c
        .query_row(
            "SELECT runner,request_id FROM group_work WHERE sid=? AND id=? AND state='active'",
            params![sid, required(input, "id")?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(target.filter(|(m, _)| Some(m.as_str()) != actor)
        .and_then(|(m, scope)| slot(sid).active.lock().unwrap().get(&m)
            .filter(|active| scope.is_none() || active.request == scope)
            .map(|active| active.stop.clone())))
}

pub(super) fn notify(
    core: &Core,
    sid: &str,
    actor: Option<&str>,
    stop: Option<watch::Sender<bool>>,
    messages: Vec<Value>,
) {
    if messages.is_empty() {
        return;
    }
    if let Some(tx) = stop {
        let _ = tx.send(true);
    }
    for row in messages {
        let kind = if row["visibility"] == "public" { "assistant.message" } else { "group.work" };
        event(core, sid, true, actor, kind, row);
    }
}

pub(super) fn rpc(core: &Core, name: &str, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    let mut conn = db(core)?;
    if !is_group(&conn, sid)? {
        return Err(invalid("group_required"));
    }
    match name {
        "group.work.list" => {
            let mut jobs = list(&conn,sid,None,false)?;
            if let Some(client) = opt(p,"clientSendId")? {
                let mut q = conn.prepare("SELECT DISTINCT json_extract(m.content,'$.workId')
                    FROM group_task_evidence e JOIN messages m ON m.session_id=e.group_id AND m.seq=e.ref
                    WHERE e.group_id=? AND e.client_send_id=? AND e.kind='workEvents' AND m.visibility='work-event'")?;
                let ids = q.query_map(params![sid,client], |r| r.get::<_,String>(0))?
                    .collect::<rusqlite::Result<BTreeSet<_>>>()?;
                jobs.as_array_mut().unwrap().retain(|job| job["id"].as_str().is_some_and(|id| ids.contains(id)));
            }
            Ok(json!({"groupId":sid,"work":jobs}))
        }
        "group.work.get" => list(&conn, sid, Some(required(p, "id")?), false),
        "group.work.policy" => {
            let bindings = super::super::mcp::bindings();
            let tx = conn.transaction()?;
            if let Some(v) = p.get("exemptions") {
                tx.execute("DELETE FROM work_policy WHERE sid=?", [sid])?;
                if !v.is_null() {
                    let requested: BTreeSet<String> = serde_json::from_value(v.clone())
                        .map_err(|_| invalid("invalid_exemptions"))?;
                    if !requested.is_subset(&policy(&tx, sid)?) {
                        return Err(invalid("exemption_not_allowed"));
                    }
                    tx.execute(
                        "INSERT INTO work_policy VALUES(?,?)",
                        params![sid, json!(requested).to_string()],
                    )?;
                }
            }
            let inherited: bool = tx.query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM work_policy WHERE sid=?)",
                [sid],
                |r| r.get(0),
            )?;
            let result =
                json!({"inherited":inherited,"exemptions":policy(&tx,sid)?,"mcpBindings":bindings});
            tx.commit()?;
            Ok(result)
        }
        "group.work.trust" => {
            let key = required(p, "binding")?;
            if p["trusted"] == true && super::super::mcp::bindings().values().any(|b| b == key) {
                conn.execute("INSERT OR IGNORE INTO trusted_work_tools VALUES(?)", [key])?;
            } else if p["trusted"] == false {
                conn.execute("DELETE FROM trusted_work_tools WHERE binding=?", [key])?;
            } else {
                return Err(invalid("unknown_tool_binding"));
            }
            Ok(json!({"binding":key,"trusted":p["trusted"],"scope":"application"}))
        }
        "group.work.cancel" | "group.work.resolve" | "group.work.delete" => {
            let action = name.rsplit('.').next().unwrap();
            let tx = conn.transaction()?;
            let input = json!({"action":action,"id":required(p,"id")?});
            let stop = cancellation(&tx, sid, None, &input)?;
            let (job, msg) = transition(
                &tx,
                Actor {
                    sid,
                    scope: None,
                    member: None,
                    turn_key: None,
                    step: None, attempt:None,
                    through: None,
                    foreground: false,
                    send: None,
                    request: required(p, "requestId")?,
                },
                &input,
            )?;
            tx.commit()?;
            drop(conn);
            notify(core, sid, None, stop, msg);
            Ok(job)
        }
        _ => Err(RpcError::new(-32601, "Method not found")),
    }
}

// Settle in the same transaction as the two receipts. Do not release an
// execution slot while a previously admitted side effect may still be live.
pub(super) fn close_request(
    c: &Connection,
    sid: &str,
    scope: &str,
    client: Option<&str>,
    reason: &str,
) -> Result<(bool, Vec<Value>), RpcError> {
    let mut query =
        c.prepare("SELECT id,state FROM group_work WHERE sid=? AND request_id=? ORDER BY rowid")?;
    let jobs = query
        .query_map(params![sid, scope], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut messages = Vec::new();
    let mut failure = false;
    for (id, state) in jobs {
        let cause = match state.as_str() {
            "done" | "rejected" => continue,
            "failed" | "stopping" => {
                failure = true;
                continue;
            }
            "proposed" => "not_approved",
            _ if reason != "all_passed" => reason,
            "open" => "unclaimed",
            "submitted" => "unconfirmed",
            _ => "unfinished",
        };
        let end = if state == "proposed" {
            "rejected"
        } else {
            failure = true;
            if state == "active" && outstanding(c, &list(c, sid, Some(&id), false)?)? {
                "stopping"
            } else {
                "failed"
            }
        };
        c.execute(
            "UPDATE group_work SET state=?,reason=?,updated=? WHERE sid=? AND id=?",
            params![end, cause, now_ms(), sid, id],
        )?;
        let job = list(c, sid, Some(&id), false)?;
        messages.push(notice(c, sid, None, client, &job, "settle", None,None)?);
    }
    c.execute(
        "UPDATE group_work SET request_id=NULL WHERE sid=? AND request_id=? AND request_id NOT IN (SELECT id FROM delegations)",
        params![sid, scope],
    )?;
    Ok((failure, messages))
}

// Use the internal request ID even if the caller omitted clientSendId.
// A submission on the same work ID is a new decision for the owner.
pub(super) fn pending(
    c: &Connection,
    sid: &str,
) -> Result<HashMap<String, HashMap<String, String>>, RpcError> {
    let mut query = c.prepare(
        "SELECT request_id,id,state FROM group_work WHERE sid=? AND request_id IS NOT NULL
         AND (state IN ('open','submitted') OR (state='proposed' AND request_id IN (SELECT id FROM delegations)) OR (state='failed' AND reason='step_failed'))",
    )?;
    let mut rows = query.query([sid])?;
    let mut pending = HashMap::<String, HashMap<String, String>>::new();
    while let Some(row) = rows.next()? {
        pending
            .entry(row.get(0)?)
            .or_default()
            .insert(row.get(1)?, row.get(2)?);
    }
    Ok(pending)
}

pub(super) const FOLLOWUP_KEYS: [&str; 3] = ["unclaimedWorkIds", "reviewWorkIds", "failedWorkIds"];

pub(super) fn owner_followup(turn: &Turn) -> Option<&'static str> {
    (turn.mode() == "owner" && FOLLOWUP_KEYS.iter().any(|key| turn.lease[*key].is_array())).then_some(
        "请处理剩余工作：安排接手、核验交付或用 fail 说明无法完成的原因。"
    )
}

// Classify the exact catalog sent to this member. This text never grants
// access. admit() checks the current binding and execution at dispatch.
pub(super) fn describe_access(turn: &Turn, cfg: &model::Config, defs: &mut Value) -> Result<(), RpcError> {
    if turn.member().is_none() { return Ok(()); }
    let exempt = policy(&*db(&turn.core)?, &turn.sid)?;
    let local=model::media::local_turn(turn,&*db(&turn.core)?)?;
    const MEDIA: &str = "【本群可见附件直读免认领，本机路径和其他服务需任务授权】";
    const FREE: &str = "【免认领】";
    const WORK: &str = "【需当前任务授权】";
    for item in defs.as_array_mut().into_iter().flatten() {
        let Some(name) = item["name"].as_str() else { continue };
        let key = if name.starts_with("mcp__") {
            cfg.template["_mcpSources"][name][0].as_str()
        } else if super::super::tools::available(super::super::mcp::capability(name)) {
            Some(super::super::mcp::capability(name))
        } else {
            // Speech, submission and work management have separate rules.
            continue;
        };
        let prefix = if local && exempt.contains(ATTACHMENT) && model::media::direct(cfg,name) {
            MEDIA
        } else if key.is_some_and(|k| exempt.contains(k)) { FREE } else { WORK };
        let description = item["description"].as_str().unwrap_or("");
        let text = description.trim_start_matches(MEDIA).trim_start_matches(FREE).trim_start_matches(WORK);
        item["description"] = json!(format!("{prefix}{text}"));
    }
    Ok(())
}

pub(super) fn configure(
    turn: &Turn,
    system: &mut String,
    defs: &mut Value,
) -> Result<(), RpcError> {
    let Some(member) = turn.member() else {
        return Ok(());
    };
    let c = db(&turn.core)?;
    let mut jobs = visible_work(&c, &turn.sid, None, true, Some(member),turn.lease["requestId"].as_str())?;
    if let Some(scope)=turn.lease["requestId"].as_str(){
        let mut q=c.prepare("SELECT id FROM group_work WHERE sid=? AND request_id=? AND state='failed'
           AND published_seq>coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=? AND id=?),-1)")?;
        for row in q.query_map(params![turn.sid,scope,turn.sid,member],|r|r.get::<_,String>(0))?{
            let item=list_for(&c,&turn.sid,Some(&row?),false,Some(member))?;
            jobs.as_array_mut().unwrap().push(json!({"id":item["id"],"title":item["title"],"state":"failed"}));
        }
    }
    proof::remember(turn,&jobs);
    for item in jobs.as_array_mut().into_iter().flatten() {
        if let Some(obj)=item.as_object_mut(){
            obj.retain(|key,v| !v.is_null() && !matches!(key.as_str(),"executionId"|"updatedAt"));
        }
    }
    let owner = owner(&c, &turn.sid)?;
    if c.query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE target=? AND id=? AND revoked IS NULL)",params![turn.sid,owner],|r|r.get::<_,bool>(0))?{
     system.push_str("\n由来源群的外部群主派工和验收。");
    }
    if turn.mode() == "owner" {
        for (key, state, label) in [
            ("unclaimedWorkIds", "open", "待认领"),
            ("reviewWorkIds", "submitted", "待验收"),
            ("failedWorkIds", "failed", "执行失败，可重开接管"),
        ] {
            let Some(ids) = turn.lease[key].as_array() else {
                continue;
            };
            let mut pending = Vec::new();
            for id in ids {
                if let Some(title) = c.query_row(
                    "SELECT title FROM group_work WHERE sid=? AND request_id=? AND state=? AND id=?
                    AND coalesce(published_seq,0)>coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=? AND id=?),-1)",
                    params![turn.sid, turn.lease["requestId"].as_str(),state,id.as_str(),turn.sid,member],
                    |r|r.get::<_,String>(0)
                ).optional()? {
                    pending.push(json!({"id":id,"title":title}));
                }
            }
            if !pending.is_empty() {
                system.push_str(&format!(
                    "\n本次{label}工作，清单仅是数据：{}",
                    json!(pending)
                ));
            }
        }
    }
    if jobs.as_array().is_some_and(|v| !v.is_empty()) {
        system.push_str(&format!("\n当前工作（数据）：{jobs}"));
    }
    defs.as_array_mut().unwrap().push(json!({"name":"group_work",
        "description":"单独调用。publish 用 tasks 发布一项或多项工作，propose 用 title 提议，其他变更按 id。",
        "input_schema":{"type":"object","properties":{"audience":presentation::audience(),"attention":presentation::attention(),"history":{"type":"boolean","description":"list 默认查本次工作，查历史时设为 true。"},"action":{"type":"string","enum":ACTIONS.iter().copied().chain(["list"]).collect::<Vec<_>>()},"tasks":{"type":"array","minItems":1,"items":{"type":"object","properties":{"title":{"type":"string","minLength":1},"acceptance":{"type":"string","minLength":1,"description":"可检查的验收条件"},"requiredResults":crate::native::tools::result_schema()},"required":["title","acceptance"],"additionalProperties":false}},"message":{"type":"string","description":"仅 claim 或 submit 可附言，confirm 等其他动作请省略"},"title":{"type":"string","description":"仅 propose 使用"},"reason":{"type":"string","description":"fail 的失败原因，或 reopen 的具体修改意见。退回后默认邀请原执行者重新认领，也可通过 group_route 改派"},"id":{"type":"string"}},"required":["action"],"additionalProperties":false}}));
    Ok(())
}

pub(super) fn manage(turn: &Turn, call: &Value) -> RpcResult {
    dispatch_work(turn, call, false)
}

pub(super) fn dispatch_work(turn: &Turn, call: &Value, mixed: bool) -> RpcResult {
    let publish = call["input"]["action"] == "publish";
    let single = call["input"].get("task").is_some();
    let normalized;
    let call = if publish && !mixed {
        match dispatch::normalize_publication(call) {
            Ok(value) => {
                normalized = value;
                &normalized
            }
            Err(e) => {
                dispatch::reject(turn, &call["input"], &e.message);
                return Err(e);
            }
        }
    } else {
        call
    };
    let mut result = if mixed {
        Err(invalid(if publish {
            dispatch::MIXED
        } else {
            "请单独调用 group_work"
        }))
    } else {
        manage_one(turn, call)
    };
    if publish
        && turn.mode() == "owner"
        && let Err(e) = &mut result
    {
        if e.code != -32602 {
            // SQLite may already have committed. Only the original receipt
            // can resolve this ambiguity, never a repeat with a fresh id.
            match dispatch::receipt(turn, call) {
                Ok(Some(content)) => {
                    dispatch::committed(turn, &call["input"]);
                    return Ok(json!({"ok":true,"content":content}));
                }
                Err(_) => {
                    dispatch::unknown(turn, &call["input"]);
                    return result;
                }
                Ok(None) => {}
            }
        }
        if single {
            e.message = e.message.replace("tasks[0]", "task");
        }
        dispatch::reject(turn, &call["input"], &e.message);
        e.message.push_str(" 本次未发布。");
    }
    if result.is_err()
        && call["input"]["action"] == "claim"
        && let Some(id) = call["input"]["id"].as_str()
        && turn.lease["offeredWork"].get(id).is_some()
    {
        turn.rejected_claims.lock().unwrap().push(id.to_owned());
    }
    result
}

fn manage_one(turn: &Turn, call: &Value) -> RpcResult {
    let mut conn = db(&turn.core)?;
    let tx = conn.transaction()?;
    turn.validate(&tx)?;
    let sid = &turn.sid;
    let actor = turn.member().ok_or_else(|| invalid("group_required"))?;
    let input = &call["input"];
    if dispatch::check(turn,input)? {
        let detail=if input["action"]=="decline" {"未认领，已交回。"} else {"本次未派出，已结束派工。"};
        return Ok(json!({"ok":true,"content":detail}));
    }
    if input["action"] == "list" {
        let scope=if input["history"]==true {None} else {turn.lease["requestId"].as_str()};
        return Ok(json!({"ok":true,"content":visible_work(&tx,sid,None,false,Some(actor),scope)?.to_string()}));
    }
    if input["action"]=="submit" && let Some((id,exec))=automatic::current(&tx,turn)?
        && input["id"]==id && !automatic::needs_review(&tx,&exec)? {
        return Err(invalid("本次工作随最终答复交付。"));
    }
    let message = opt(input, "message")?;
    if message.is_some_and(|text| text.trim().is_empty()) {
        return Err(invalid("附言为空，请省略 message"));
    }
    if message.is_some()
        && (!matches!(input["action"].as_str(), Some("claim" | "submit")) || turn.speech.is_none())
    {
        return Err(invalid("work_message_unavailable：请去掉 message 后再调用。仅支持发言的 claim 和 submit 可以附言"));
    }
    let stop = cancellation(&tx, sid, Some(actor), input)?;
    let request = format!("{}:{}", turn.run_id, required(call, "id")?);
    let step = turn.lease["stepId"].as_str().unwrap_or(&turn.run_id);
    let turn_key = json!([turn.task(), step]).to_string();
    let foreground = turn.speech.as_ref().is_some_and(|s| s.foreground());
    if input["action"]=="confirm" && !tx.query_row("SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND request=?)",params![sid,actor,request],|r|r.get::<_,bool>(0))? {
        let id=required(input,"id")?;
        let seen=turn.review_versions.lock().unwrap();
        if let Some(versions)=seen.as_ref() && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND id=? AND updated=? AND state='submitted')",
            params![sid,id,versions.get(id).map(|x|x.0)],|r|r.get::<_,bool>(0))?{
            return Err(invalid("work_version_changed: 请核对当前提交再验收"));
        }
    }
    let (job, msg) = transition_for(
        &tx,
        Actor {
            sid,
            scope: turn.lease["requestId"].as_str(),
            member: Some(actor),
            turn_key: Some(&turn_key),
            step: Some(step), attempt:turn.lease["attemptId"].as_str(),
            foreground,
            through: turn.lease["workThroughSeq"].as_i64(),
            send: turn.task(),
            request: &request,
        },
        input, Some(turn),
    )?;
    if input["action"]=="publish" && !msg.is_empty() {dispatch::correction(turn,input)?;}
    if input["action"]=="publish" && msg.is_empty() && dispatch::pending(turn) {
        return Err(invalid("此前已发布的工作不能代替这次纠正"));
    }
    tx.commit()?;
    drop(conn);
    if input["action"]=="claim" && !msg.is_empty() {dispatch::claimed(turn,&input["id"]);}
    if input["action"]=="publish" && !msg.is_empty() { dispatch::committed(turn,input); }
    if input["action"]=="submit" { participation::dispatch(&turn.core); }
    let changed = !msg.is_empty();
    if turn.mode() == "owner" && foreground && changed {
        turn.published.lock().unwrap().extend(msg.iter()
            .filter(|row|row["visibility"]=="public").filter_map(|row|row["seq"].as_i64()));
    }
    let work_seq=msg.iter().find(|m|m["workId"]==job["id"] && m["action"]==input["action"]).and_then(|m|m["seq"].as_i64());
    notify(&turn.core, sid, Some(actor), stop, msg);
    if changed
        && input["action"] == "claim"
        && let Some(speech) = &turn.speech
    {
        speech.handoff();
    }
    let mut response = json!({"ok":true,"content":job.to_string()});
    if changed && input["action"]=="fail" && job["runner"]==actor && job["verification"]["fileMissing"]==true{
        response["reportedFailure"]=json!(true);
    }
    if changed
        && (input["action"] == "submit" || !foreground)
        && let Some(text) = message
    {
        let send =
            json!({"workSeq":work_seq,"workId":job["id"],"id":format!("work-{request}"),"name":"group_send","input":{"message":text,"attention":input["attention"],"audience":input["audience"]}});
        let delivery = match speech::call_with_source(turn, &send, required(input,"action")?) {
            Ok(v) => serde_json::from_str(required(&v, "content")?)
                .map_err(|_| failed("invalid_speech_receipt"))?,
            Err(e) => json!({"status":"failed","error":e.message}),
        };
        let mut receipt = job;
        receipt["messageDelivery"] = delivery;
        db(&turn.core)?.execute("UPDATE work_events SET result=? WHERE sid=? AND actor=? AND request=?",
            params![receipt.to_string(),sid,actor,request])?;
        response["content"] = json!(receipt.to_string());
    }
    Ok(response)
}

pub(super) fn command_pending(turn:&Turn)->Result<bool,RpcError> {
    Ok(db(&turn.core)?.query_row("SELECT EXISTS(SELECT 1 FROM work_audit a JOIN group_work w
        ON a.execution=w.execution WHERE a.sid=? AND a.member=? AND a.tool IN ('run_command','generate_video')
        AND a.decision='started' AND w.state='active' AND w.request_id=?)",
        params![turn.sid,turn.member(),turn.lease["requestId"].as_str()],|r|r.get(0))?)
}

pub(super) fn active_id(turn: &Turn) -> Result<Option<String>, RpcError> {
    let Some(member) = turn.member() else { return Ok(None); };
    Ok(active(&*db(&turn.core)?, turn, member)?.map(|v| v.0))
}

pub(super) fn snapshot(turn: &Turn) -> Result<Option<String>, RpcError> {
    match turn.member() {
        None => Ok(None),
        Some(m) => Ok(active(&*db(&turn.core)?, turn, m)?.map(|v| v.1)),
    }
}

pub(super) fn recheck(turn: &Turn, binding: &str) -> Result<(), RpcError> {
    recheck_locked(turn, binding, &*db(&turn.core)?)
}

pub(super) fn recheck_locked(turn: &Turn, binding: &str, c: &Connection) -> Result<(), RpcError> {
    turn.validate(c)?;
    if binding!="generate_video" && policy(c, &turn.sid)?.contains(binding) {
        return Ok(());
    }
    let grant = active(
        &c,
        turn,
        turn.member().ok_or_else(|| invalid("group_required"))?,
    )?;
    if grant.is_some_and(|(_, id)| Some(id) == turn.work_execution) {
        Ok(())
    } else {
        Err(invalid("execution_grant_expired"))
    }
}

pub(super) struct Admission {
    core: Core,
    seq: i64,
    pub binding: Option<String>,
}

#[cfg(test)]
pub(super) fn admit(turn: &Turn, call: &Value) -> Result<Admission, RpcError> {
    admit_scoped(turn,call,false)
}

pub(super) fn admit_scoped(turn: &Turn, call: &Value, attachment:bool) -> Result<Admission, RpcError> {
    let c = db(&turn.core)?;
    turn.validate(&c)?;
    let member = turn.member().ok_or_else(|| invalid("group_required"))?;
    let name = required(call, "name")?;
    let current = active(&c, turn, member)?;
    let binding = if name.starts_with("mcp__") {
        Some(
            super::super::mcp::bindings()
                .remove(name)
                .ok_or_else(|| invalid("tool_binding_unavailable"))?,
        )
    } else {
        None
    };
    let allowed = policy(&c, &turn.sid)?;
    let exempt = (name!="generate_video" && allowed.contains(binding.as_deref().unwrap_or(super::super::mcp::capability(name))))
        || (attachment && turn.work_execution.is_none() && allowed.contains(ATTACHMENT));
    let expected = turn.work_execution.as_deref();
    if let Some(exec)=expected && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_audit wa JOIN automatic_work a ON a.execution=wa.execution
          WHERE wa.execution=? AND wa.call_id=? AND wa.decision IN ('started','finished','tool_error'))",
        params![exec,required(call,"id")?],|r|r.get::<_,bool>(0))? {
        return Err(invalid("该调用已经登记，请查原结果。"));
    }
    let decision = if exempt {
        "exempt"
    } else if expected.is_none() || (!automatic::permits(name) && automatic::current(&c,turn)?.is_some()) {
        "execution_permission_required"
    } else if current.as_ref().map(|v| v.1.as_str()) != expected {
        "execution_grant_expired"
    } else {
        "started"
    };
    c.execute("INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at) VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![turn.sid,member,turn.run_id,required(call,"id")?,name,current.as_ref().map(|v|&v.0),expected,digest(&json!([allowed,binding,attachment])),decision,now_ms()])?;
    let audit=c.last_insert_rowid();
    if expected.is_some() && expected==current.as_ref().map(|v|v.1.as_str()) {
        proof::start(&c,turn,call,audit,binding.as_deref(),!matches!(decision,"started"|"exempt"))?;
    }
    if !matches!(decision, "started" | "exempt") {
        return Err(invalid(format!(
            "{decision}：本次未执行 {name}。先用 group_work list 查看工作，单独 claim 成功后再调用此工具"
        )));
    }
    if decision == "started" && turn.direct_owner {
        automatic::remember_read(turn, audit, name, &call["input"]);
    }
    Ok(Admission {
        core: turn.core.clone(),
        seq: audit,
        binding,
    })
}

impl Admission {
    pub(super) fn background(&self) -> Result<(),RpcError> {
        db(&self.core)?.execute("UPDATE work_audit SET decision='exempt_running' WHERE seq=? AND decision='exempt'",[self.seq])?;
        Ok(())
    }
    pub(super) fn finish(self, success: bool) -> Result<(), RpcError> {
        self.settle(if success {"ok"} else {"failed"},None,None)
    }
    pub(super) fn settle(self, outcome:&str,generation:Option<&str>,artifact:Option<&str>)->Result<(),RpcError>{
        self.settle_with_reads(outcome,generation,artifact,None)
    }
    pub(super) fn settle_with_reads(self,outcome:&str,generation:Option<&str>,artifact:Option<&str>,read:Option<(&str,&Value)>)->Result<(),RpcError>{
        let success=matches!(outcome,"ok"|"disabled");
        let mut c = db(&self.core)?;
        let tx = c.transaction()?;
        tx.execute("UPDATE work_proofs SET outcome=?,generation=?,artifact=? WHERE audit=? AND outcome='pending'",
            params![outcome,generation,artifact,self.seq])?;
        if success && tx.changes()==1 && let Some((name,read))=read {
            let hashes=proof::read_targets(name,read);
            tx.execute("INSERT INTO work_read_receipts(audit,requested,targets) VALUES(?,?,?)",
                params![self.seq,read["total"].as_u64(),hashes.to_string()])?;
        }
        tx.execute(
            "UPDATE work_audit SET decision=CASE WHEN decision='exempt_running' THEN 'exempt' ELSE ? END WHERE seq=? AND decision IN ('started','exempt_running')",
            params![if success { "finished" } else { "tool_error" }, self.seq],
        )?;
        tx.execute("UPDATE group_work SET state='failed', updated=?
             WHERE state='stopping' AND execution=(SELECT execution FROM work_audit WHERE seq=?)
             AND NOT EXISTS(SELECT 1 FROM work_audit a WHERE a.execution=group_work.execution AND decision='started')",params![now_ms(),self.seq])?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn abort(turn: &Turn, reason: &str) -> Result<(), RpcError> {
    let Some(member) = turn.member() else {
        return Ok(());
    };
    let mut c = db(&turn.core)?;
    let tx = c.transaction()?;
    if let Some((id, execution)) = active(&tx, turn, member)? {
        tx.execute("UPDATE group_work SET state=CASE WHEN EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='started') THEN 'stopping' ELSE 'failed' END,reason=?,updated=? WHERE id=?",
            params![execution,reason,now_ms(),id])?;
        let job = list(&tx, &turn.sid, Some(&id), false)?;
        let msg = notice(
            &tx,
            &turn.sid,
            Some(member),
            turn.task(),
            &job,
            "fail",
            turn.lease["stepId"].as_str(),turn.lease["attemptId"].as_str(),
        )?;
        tx.commit()?;
        drop(c);
        event(
            &turn.core,
            &turn.sid,
            true,
            Some(member),
            "group.work",
            msg,
        );
    }
    Ok(())
}

pub(super) fn external_action(
    c: &Connection,
    d: &Value,
    input: &Value,
) -> Result<Vec<Value>, RpcError> {
    let sid = required(d, "groupId")?;
    let actor = required(d, "participantId")?;
    let scope = required(d, "requestId")?;
    let action = required(input, "action")?;
    if owner(c, sid)?.as_deref() != Some(actor) {
        return Err(invalid("external_owner_required"));
    }
    if action != "publish" {
        if !matches!(action, "confirm" | "approve" | "reject" | "fail") {
            return Err(invalid("decision_denied"));
        }
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND request_id=? AND id=? AND updated=?)",params![sid,scope,required(input,"id")?,input["updatedAt"].as_i64()],|r|r.get::<_,bool>(0))?{return Err(invalid("work_version_changed"))}
    }
    let key = digest(&json!([scope, action, input]));
    Ok(transition(
        c,
        Actor {
            sid,
            scope: Some(scope),
            member: Some(actor),
            send: d["clientSendId"].as_str(),
            request: &key,
            turn_key: Some(scope),
            step: None, attempt:None,
            through: None,
            foreground: true,
        },
        input,
    )?
    .1)
}

pub(super) fn review_summary(c:&Connection,sid:&str,id:&str)->RpcResult{
    Ok(list(c,sid,Some(id),false)?["verification"].clone())
}

// A review wake is for a specific set of submissions. Ordinary routing,
// pending work on other sends and an incoming new submission do not block it.
pub(super) fn review_pending(c: &Connection, t: &Turn) -> Result<bool, RpcError> {
    Ok(!review_ids(c,t)?.is_empty())
}

pub(super) fn closing_ids(t:&Turn) -> Result<BTreeSet<String>,RpcError>{
    let mut ids=review_ids(&*db(&t.core)?,t)?;
    ids.extend(active_id(t)?);
    Ok(ids)
}

fn review_ids(c:&Connection,t:&Turn) -> Result<BTreeSet<String>,RpcError>{
    let (Some(member), Some(ids)) = (t.member(), t.lease["reviewWorkIds"].as_array()) else {
        return Ok(BTreeSet::new());
    };
    if ids.is_empty() || owner(c, &t.sid)?.as_deref() != Some(member) {
        return Ok(BTreeSet::new());
    }
    let mut q=c.prepare("SELECT id FROM group_work WHERE sid=?1 AND request_id=?2
        AND state='submitted' AND id IN (SELECT value FROM json_each(?3))
        AND coalesce(published_seq,0)>coalesce((SELECT history_after_seq FROM group_members
            WHERE group_session_id=?1 AND id=?4),-1)")?;
    Ok(q.query_map(params![t.sid, t.lease["requestId"].as_str(), json!(ids).to_string(), member],
        |row|row.get(0))?.collect::<rusqlite::Result<_>>()?)
}
