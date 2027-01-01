//! Persistent group work. The send ledger and the scheduler's lease are not grants.
use super::*;
use std::collections::BTreeSet;

// A resource class, never a tool binding.
pub(super) const ATTACHMENT: &str = "visible_attachments";
/// 认领回执里的固定静态说明：逐字节恒定，不含动态计数或时间戳。
pub(super) const EXECUTION_GUIDANCE: &str = "当前工作回合没有单轮工具调用次数上限；鼓励同轮并行调用多个只读工具，完成必要修改与验证后再用 group_react 交卷，不要因猜测工具预算不足而提前停工。";
const READERS: [&str; 7] = [
    ATTACHMENT,
    "read_file",
    "list_dir",
    "glob_file",
    "grep_file",
    "find_symbol",
    "get_current_time",
];
const CLOSE_ROLE_DENIED: &str = "work_role_denied: 仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单。";
const ACTIONS: [&str; 8] = [
    "publish", "claim", "propose", "approve", "reject", "complete", "withdraw", "release",
];
mod grants;
use store::cross::owner;
pub(super) mod automatic;
pub(super) mod dispatch;
mod handoff;
pub(super) mod proof;
mod surface;
pub(super) use handoff::{assignment, assignment_seqs, offers};
pub(super) use surface::{
    append_deferred_external_tools, has_template_tool, held_ungranted_hint, step_notices, surface,
};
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
    visible_work(c, sid, id, current, member, None)
}

fn visible_work(
    c: &Connection,
    sid: &str,
    id: Option<&str>,
    current: bool,
    member: Option<&str>,
    scope: Option<&str>,
) -> RpcResult {
    let mut q=c.prepare("SELECT id,title,publisher,state,runner,execution,reason,updated,acceptance FROM group_work
     WHERE sid=?1 AND (?2 IS NULL OR id=?2)
     AND (?5 IS NULL OR request_id=?5 OR EXISTS(SELECT 1 FROM work_grants WHERE work=group_work.id AND scope=?5))
     AND NOT EXISTS (SELECT 1 FROM automatic_work a WHERE a.work=group_work.id AND (a.ticket LIKE 'direct:%' OR ?3) AND (?2 IS NULL OR ?4 IS NOT NULL))
     AND (?4 IS NULL OR EXISTS(SELECT 1 FROM group_members m WHERE m.group_session_id=?1 AND m.id=?4 AND m.removed_at IS NULL AND (m.history_after_seq IS NULL OR coalesce(published_seq,0)>m.history_after_seq)) OR EXISTS(SELECT 1 FROM external_participants e WHERE e.target=?1 AND e.id=?4 AND e.revoked IS NULL AND e.can_delegate AND published_seq>e.after_seq)) AND (NOT ?3 OR state NOT IN ('done','rejected','cancelled','failed')) ORDER BY updated,rowid")?;
    let mut rows=q.query_map(params![sid,id,current,member,scope],|r|Ok(json!({
        "id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"publisher":r.get::<_,String>(2)?,
        "state":r.get::<_,String>(3)?,"runner":r.get::<_,Option<String>>(4)?,"executionId":r.get::<_,Option<String>>(5)?,
        "reason":r.get::<_,Option<String>>(6)?,"updatedAt":r.get::<_,i64>(7)?,"acceptance":r.get::<_,Option<String>>(8)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let manager = member.is_none() || owner(c, sid)?.as_deref() == member;
    for item in &mut rows {
        if item["acceptance"].is_string() && (manager || item["runner"].as_str() == member) {
            if let Some(goals) = c
                .query_row(
                    "SELECT goals FROM work_goals WHERE work=?",
                    [item["id"].as_str()],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                item["historicalTargets"] = serde_json::from_str(&goals)?;
            }
        }
        if item["acceptance"].is_null() || (!manager && item["runner"].as_str() != member) {
            item.as_object_mut().unwrap().remove("acceptance");
        }
        if item["reason"] == "withdrawn" {
            item["state"] = json!("withdrawn");
        }
        if manager || item["runner"].as_str() == member {
            let mut q = c.prepare(
                "SELECT a.decision, count(*) FROM work_audit a WHERE a.work=? GROUP BY a.decision",
            )?;
            let mut actual = json!({});
            for pair in q.query_map([item["id"].as_str()], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })? {
                let (key, n) = pair?;
                actual[key] = json!(n);
            }
            if actual != json!({}) {
                item["operations"] = actual;
            }
            proof::decorate(c, sid, item)?;
            let mut q=c.prepare("SELECT r.seq,g.member FROM work_reports r JOIN work_grants g ON g.execution=r.execution
                JOIN messages m ON m.session_id=? AND m.seq=r.seq AND m.visibility='public'
                WHERE g.work=? AND (?3 IS NULL OR g.scope=?3) ORDER BY r.seq")?;
            let reports = q
                .query_map(params![sid, item["id"].as_str(), scope], |r| {
                    Ok(json!({"seq":r.get::<_,i64>(0)?,"author":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !reports.is_empty() {
                item["reports"] = json!(reports);
            }
        }
    }
    // A successor can close orphaned work without reading pre-join content.
    if manager && let Some(who) = member {
        let mut limited=c.prepare("SELECT w.id,w.state,w.updated FROM group_work w
           WHERE w.sid=?1 AND (?2 IS NULL OR w.id=?2) AND w.state IN ('open','active') AND
        (?4 IS NULL OR w.request_id=?4 OR EXISTS(SELECT 1 FROM work_grants WHERE work=w.id AND scope=?4)) AND
           NOT EXISTS(SELECT 1 FROM automatic_work a WHERE a.work=w.id)
           AND coalesce(w.published_seq,0)<=coalesce(
             (SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?3 AND removed_at IS NULL),
             (SELECT after_seq FROM external_participants WHERE target=?1 AND id=?3 AND revoked IS NULL AND can_delegate),-1)")?;
        for v in limited.query_map(params![sid,id,who,scope],|r|Ok(json!({"id":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"updatedAt":r.get::<_,i64>(2)?,"restricted":true})))?{
            rows.push(v?);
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

// Only an actual public terminal answer by the authorized holder is a
// report. It neither asserts success nor changes the assignment.
pub(super) fn report(c: &Connection, t: &Turn, seq: i64) -> Result<bool, RpcError> {
    let Some(member) = t.member() else {
        return Ok(false);
    };
    let Some((id, exec)) = active(c, t, member)? else {
        return Ok(false);
    };
    if c.execute(
        "INSERT OR IGNORE INTO work_reports(execution,seq)
        SELECT ?1,?2 WHERE NOT EXISTS(SELECT 1 FROM automatic_work WHERE execution=?1)",
        params![exec, seq],
    )? == 0
    {
        return Ok(false);
    }
    c.execute(
        "UPDATE group_work SET updated=max(updated+1,?) WHERE id=?",
        params![now_ms(), id],
    )?;
    Ok(c.execute("INSERT OR IGNORE INTO participation_events(participant,kind,ref,version,request)
        SELECT e.id,'delivery',?1,?2,d.id FROM external_participants e JOIN sessions s ON s.id=e.target
        JOIN delegations d ON d.participant=e.id AND d.target=s.id
        WHERE e.target=?3 AND e.id=s.owner_member_id AND e.revoked IS NULL AND e.can_read AND e.can_delegate
        AND e.after_seq<?2 AND d.id=?4 AND d.status IN ('accepted','running')",
        params![id,seq,t.sid,t.lease["requestId"].as_str()])?>0)
}

fn active(c: &Connection, turn: &Turn, member: &str) -> Result<Option<(String, String)>, RpcError> {
    Ok(c.query_row(
        "SELECT w.id,w.execution FROM group_work w JOIN temp.usable_work_grants g
         ON w.execution=g.execution AND g.work=w.id AND g.member=w.runner
         WHERE w.sid=? AND w.runner=? AND w.state='active' AND g.scope=?
         AND (g.step IS ? OR ?='job-settled')",
        params![turn.sid, member, turn.lease["requestId"].as_str(),turn.lease["stepId"].as_str().unwrap_or(&turn.run_id),turn.lease["source"].as_str()],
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
        "workId":job["id"], "title":job["title"].as_str().unwrap_or("早期任务"), "action":action, "state":job["state"],
        "clientSendId":send, "stepId":step, "attemptId":attempt, "actor":actor, "createdAt":now,
        "runner":job["runner"]
    });
    if action == "publish" && job["invited"].is_string() {
        record["invited"] = job["invited"].clone();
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
    c.execute(
        "UPDATE sessions SET updated_at=? WHERE id=?",
        params![now, sid],
    )?;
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
    ledger::evidence(
        c,
        a.sid,
        a.send,
        "publicMessages",
        Some(&seq.to_string()),
        Some(
            &json!({"source":"claim","stepId":a.step,"attemptId":a.attempt,"workId":input["id"],"author":a.member,"call":a.request,"attention":input["attention"],"audience":input["audience"]}),
        ),
    )?;
    Ok(
        json!({"id":id,"sessionId":a.sid,"author":a.member,"role":"assistant","visibility":"public",
        "content":text,"seq":seq,"createdAt":now,"attachments":[],"isFinal":false}),
    )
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
    transition_for(c, a, input, None)
}

fn transition_for(
    c: &Connection,
    a: Actor<'_>,
    input: &Value,
    turn: Option<&Turn>,
) -> Result<(Value, Vec<Value>), RpcError> {
    let sid = a.sid;
    let actor = a.member.unwrap_or("@operator");
    let host = owner(c, sid)?;
    if a.member.is_some() && host.is_none() {
        return Err(invalid("owner_required"));
    }
    let can_publish = host.as_deref() == Some(actor);
    let action = required(input, "action")?;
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
        let result: Value = serde_json::from_str(&stored)?;
        if a.member.is_some()
            && !can_publish
            && matches!(
                action,
                "confirm"
                    | "publish"
                    | "approve"
                    | "reject"
                    | "reopen"
                    | "delete"
                    | "complete"
                    | "withdraw"
            )
        {
            return Err(invalid(if matches!(action, "complete" | "withdraw") {
                CLOSE_ROLE_DENIED
            } else {
                "work_role_denied"
            }));
        }
        if let Some(member) = a.member
            && action != "delete"
        {
            for item in result
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&result))
            {
                if can_publish
                    && matches!(action, "complete" | "withdraw")
                    && item.as_object().is_some_and(|o| {
                        o.keys()
                            .all(|k| matches!(k.as_str(), "id" | "state" | "updatedAt"))
                    })
                {
                    continue;
                }
                let now = list_for(c, sid, Some(required(item, "id")?), false, Some(member))?;
                if now["restricted"] == true {
                    return Err(invalid("work_role_denied"));
                }
            }
        }
        return Ok((result, Vec::new()));
    }
    if (a.member.is_some() && !ACTIONS.contains(&action))
        || (a.member.is_none() && !matches!(action, "cancel" | "resolve"))
    {
        return Err(invalid("work_action_denied"));
    }
    // Reject removed constraints after looking up idempotent legacy receipts.
    if (action != "publish" && (input.get("task").is_some() || input.get("tasks").is_some()))
        || input.get("acceptance").is_some()
        || input.get("requiredResults").is_some()
        || input["tasks"].as_array().into_iter().flatten().any(|task| {
            task.as_object().is_some_and(|o| {
                o.keys()
                    .any(|k| !matches!(k.as_str(), "title" | "inviteMember"))
            })
        })
    {
        return Err(invalid("工作只需填写 title 描述，旧验收字段已移除。"));
    }
    // A retry changes attemptId but retains the scheduled stepId. Publishing
    // still blocks claiming later in the same turn, including across work
    // orders; claiming an existing work order first does not block publishing a
    // new open work order in that same turn.
    if host.as_deref() == Some(actor) && action == "claim" {
        let conflict: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action='publish')",
            params![sid, actor, a.turn_key],
            |row| row.get(0),
        )?;
        if conflict {
            return Err(invalid("work_turn_conflict"));
        }
    }
    // Operator actions may have no live lease. Only use the actual
    // publication record, never an adjacent chat utterance, for attribution.
    let origin = if a.send.is_none() && a.member.is_none() {
        c.query_row(
            "SELECT json_extract(m.content,'$.clientSendId') FROM group_work w
            JOIN messages m ON m.session_id=w.sid AND m.seq=w.published_seq
            WHERE w.sid=? AND w.id=? AND m.visibility='work-event'",
            params![sid, input["id"].as_str()],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten()
    } else {
        None
    };
    let mut result = if action == "publish" {
        if !can_publish {
            return Err(invalid("work_role_denied"));
        }
        let tasks = input["tasks"]
            .as_array()
            .filter(|tasks| !tasks.is_empty())
            .ok_or_else(|| {
                invalid("work_tasks_required: publish 请填写 title，批量用非空 tasks 数组")
            })?;
        let mut jobs = Vec::with_capacity(tasks.len());
        for (index, task) in tasks.iter().enumerate() {
            let field = |key: &str| {
                task[key]
                    .as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| invalid(format!("tasks[{index}].{key} 需要非空文字")))
            };
            field("title")?;
            let invited = dispatch::recipient(c, turn, task, index)?;
            let mut job = create(c, sid, actor, task, "open").map_err(|mut e| {
                if e.code == -32602 {
                    e.message = format!("tasks[{index}].{}", e.message);
                }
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
        create(c, sid, actor, input, "proposed")?
    } else {
        update(c, &a, actor, host.as_deref(), action, input)?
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
    let internal = a.member.is_none()
        && c.query_row(
            "SELECT EXISTS(SELECT 1 FROM automatic_work WHERE work=? AND ticket LIKE 'direct:%')",
            [result["id"].as_str()],
            |r| r.get::<_, bool>(0),
        )?;
    let mut messages = jobs
        .iter()
        .filter(|_| !internal)
        .map(|job| {
            notice(
                c,
                sid,
                a.member,
                a.send.or(origin.as_deref()),
                job,
                action,
                a.step,
                a.attempt,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(jobs) = result.as_array_mut() {
        for job in jobs {
            job.as_object_mut().unwrap().remove("invited");
        }
    }
    if action == "claim" {
        c.execute(
            "UPDATE work_grants SET claim_seq=? WHERE execution=?",
            params![messages[0]["seq"].as_i64(), result["executionId"].as_str()],
        )?;
        // 固定静态运行事实：不含任何动态计数或时间戳，对 KV Cache 静态前缀零影响。
        result["executionGuidance"] = json!(EXECUTION_GUIDANCE);
        if let (Some(t), Some(member)) = (turn, a.member) {
            let unlocked = surface::unlocked_tools(c, t, member)?;
            result["unlockedTools"] = json!(unlocked);
        }
    }
    if let Some(text) = message.filter(|text| !text.trim().is_empty()) {
        let note = claim_note(c, &a, text, input)?;
        result["messageDelivery"] = json!({"status":"published","seq":note["seq"]});
        messages.push(note);
    } else if action == "claim" && opt(input, "message")?.is_some() {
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

fn create(c: &Connection, sid: &str, actor: &str, task: &Value, state: &str) -> RpcResult {
    let title = required(task, "title")?.trim();
    let id = format!("W{}", new_id());
    if title.is_empty() {
        return Err(invalid("title_required"));
    }
    c.execute(
        "INSERT INTO group_work(id,sid,title,publisher,state,updated) VALUES(?,?,?,?,?,?)",
        params![id, sid, title, actor, state, now_ms()],
    )?;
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
    let visible = list_for(c, sid, Some(id), false, a.member)?;
    let restricted = visible["restricted"] == true;
    let manager = host == Some(actor);
    if restricted && !(manager && matches!(action, "complete" | "withdraw")) {
        return Err(invalid("work_role_denied"));
    }
    let old = if restricted {
        list(c, sid, Some(id), false)?
    } else {
        visible
    };
    let state = required(&old, "state")?;
    if let Some(through) = a.through
        && let Some((seq, event)) = handoff::latest(c, sid, id)?
        && seq > through
        && event["stepId"].as_str() != a.step
    {
        return Err(invalid("work_version_changed"));
    }
    let next = match action {
        "claim" if state == "open" && a.member.is_some() => {
            if grants::blocked(c, sid, actor)? {
                return Err(invalid("member_busy"));
            }
            grants::issue(
                c,
                a.scope.ok_or_else(|| invalid("work_scope_required"))?,
                a.step,
                id,
                actor,
                None,
            )?;
            "active"
        }
        "claim" => return Err(invalid("work_unavailable")),
        "approve" | "reject" if state == "proposed" && manager => {
            c.execute(
                "UPDATE group_work SET publisher=?,request_id=? WHERE id=?",
                params![actor, a.scope, id],
            )?;
            if action == "approve" {
                "open"
            } else {
                "rejected"
            }
        }
        "complete" | "withdraw" if !manager => return Err(invalid(CLOSE_ROLE_DENIED)),
        "complete" | "withdraw" if matches!(state, "open" | "active") => {
            if let Some(exec) = old["executionId"].as_str() {
                grants::revoke(c, exec, action)?;
            }
            if action == "complete" {
                "done"
            } else {
                c.execute("UPDATE group_work SET reason='withdrawn' WHERE id=?", [id])?;
                "cancelled"
            }
        }
        "release" if grants::owns(c, id, actor)? => {
            grants::revoke(c, required(&old, "executionId")?, action)?;
            c.execute("UPDATE group_work SET state='open',runner=NULL,execution=NULL,reason=NULL WHERE id=?",[id])?;
            "open"
        }
        "cancel" if a.member.is_none() && state == "active" => {
            grants::revoke(c, required(&old, "executionId")?, "operator_stop")?;
            state
        }
        "resolve" if a.member.is_none() => {
            // Do not consume an unknown audit or change stopping -> failed
            // while the grant still needs its original assignment to recover.
            if c.query_row(
                "SELECT EXISTS(SELECT 1 FROM work_cleanup_pending WHERE sid=? AND work=?)",
                params![sid,id], |r| r.get::<_, bool>(0),
            )? {
                return Err(invalid("work_cleanup_pending: 请先调用 group.work.list 恢复工作授权清理，再核销"));
            }
            if c.execute("UPDATE work_audit SET decision='operator_reconciled' WHERE work=? AND (decision='unknown' OR (decision='started'
                AND execution IN (SELECT execution FROM work_grants WHERE live=0 AND ended='core_restarted')))",[id])?==0{
                return Err(invalid("work_not_pending_stop"));
            }
            if state == "stopping" {
                "failed"
            } else if state == "withdrawn" {
                "cancelled"
            } else {
                state
            }
        }
        _ => return Err(invalid("work_action_denied")),
    };
    c.execute(
        "UPDATE group_work SET state=?,updated=max(updated+1,?) WHERE sid=? AND id=?",
        params![next, now_ms(), sid, id],
    )?;
    let mut job = list(c, sid, Some(id), false)?;
    if restricted {
        job.as_object_mut()
            .unwrap()
            .retain(|k, _| matches!(k.as_str(), "id" | "state" | "updatedAt"));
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
pub(super) fn cancellation(
    c: &Connection,
    sid: &str,
    actor: Option<&str>,
    input: &Value,
) -> Result<Option<ActiveTurn>, RpcError> {
    if !matches!(
        input["action"].as_str(),
        Some("cancel" | "withdraw" | "complete" | "release")
    ) {
        return Ok(None);
    }
    let target: Option<(String,Option<String>)> = c
        .query_row(
            "SELECT runner,g.scope FROM group_work w JOIN work_grants g ON g.execution=w.execution AND g.live=1 WHERE sid=? AND id=? AND state='active'",
            params![sid, required(input, "id")?],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(target
        .filter(|(m, _)| Some(m.as_str()) != actor)
        .and_then(|(m, scope)| {
            slot(sid)
                .active
                .lock()
                .unwrap()
                .get(&m)
                .filter(|active| scope.is_none() || active.request == scope)
                .cloned()
        }))
}

pub(super) fn notify(
    core: &Core,
    sid: &str,
    actor: Option<&str>,
    stop: Option<ActiveTurn>,
    messages: Vec<Value>,
) {
    if let Some(turn) = stop {
        turn.cancel(core);
    }
    for row in messages {
        let public_seq = (row["visibility"] == "public").then(|| row["seq"].as_i64()).flatten();
        let kind = if row["visibility"] == "public" {
            "assistant.message"
        } else {
            "group.work"
        };
        event(core, sid, true, actor, kind, row);
        if let Some(seq) = public_seq {
            core.notify_session_activity(sid, json!({"latestPublicSeq": seq}));
        }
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
            let messages = if store::archived_at(&conn, sid)?.is_some() {
                Vec::new()
            } else {
                recover_cleanup(&mut conn, sid)?
            };
            if !messages.is_empty() {
                drop(conn);
                for (actor, message) in messages {
                    notify(core, sid, Some(&actor), None, vec![message]);
                }
                conn = db(core)?;
            }
            let mut jobs = list(&conn, sid, None, false)?;
            if let Some(client) = opt(p, "clientSendId")? {
                let mut q = conn.prepare("SELECT DISTINCT json_extract(m.content,'$.workId')
                    FROM group_task_evidence e JOIN messages m ON m.session_id=e.group_id AND m.seq=e.ref
                    WHERE e.group_id=? AND e.client_send_id=? AND e.kind='workEvents' AND m.visibility='work-event'")?;
                let ids = q
                    .query_map(params![sid, client], |r| r.get::<_, String>(0))?
                    .collect::<rusqlite::Result<BTreeSet<_>>>()?;
                jobs.as_array_mut()
                    .unwrap()
                    .retain(|job| job["id"].as_str().is_some_and(|id| ids.contains(id)));
            }
            let mut q=conn.prepare("SELECT DISTINCT w.id FROM group_work w JOIN automatic_work a ON w.id=a.work
              JOIN work_audit x ON x.execution=a.execution WHERE w.sid=? AND ?2 IS NULL AND x.decision IN ('unknown','started','exempt_running')")?;
            let pending = q
                .query_map(params![sid, opt(p, "clientSendId")?], |r| {
                    r.get::<_, String>(0)
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(json!({"groupId":sid,"work":jobs,"pendingDirectOperations":pending}))
        }
        "group.work.get" => {
            let id = required(p, "id")?;
            let mut job = list(&conn, sid, Some(id), false)?;
            job["executions"] = grants::log(&conn, id)?;
            Ok(job)
        }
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
        "group.work.cancel" | "group.work.resolve" => {
            let action = name.rsplit('.').next().unwrap();
            let tx = conn.transaction()?;
            let input = json!({"action":action,"id":required(p,"id")?});
            let replay:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor='@operator' AND request=?)",
                params![sid,required(p,"requestId")?],|r|r.get(0))?;
            let stop = if replay {
                None
            } else {
                cancellation(&tx, sid, None, &input)?
            };
            let (job, msg) = transition(
                &tx,
                Actor {
                    sid,
                    scope: None,
                    member: None,
                    turn_key: None,
                    step: None,
                    attempt: None,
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

// The same grants must be covered by the fatal stop and by receipt settlement.
const OUTSTANDING_GRANTS: &str = "live=1 AND scope=? AND work IN (SELECT id FROM group_work WHERE sid=?)
        AND NOT EXISTS(SELECT 1 FROM temp.work_cleanup_blocked b WHERE b.execution=work_grants.execution
            AND b.work=work_grants.work AND b.member=work_grants.member AND b.scope=work_grants.scope)
        AND NOT EXISTS(SELECT 1 FROM work_cleanup_pending p JOIN group_work w ON w.id=p.work
            WHERE p.execution=work_grants.execution AND p.work=work_grants.work AND p.member=work_grants.member
              AND w.sid=p.sid AND w.execution=p.execution AND w.runner=p.member AND w.state='stopping')
        AND NOT EXISTS(SELECT 1 FROM group_work w WHERE w.id=work_grants.work
            AND w.execution=work_grants.execution AND w.runner=work_grants.member
            AND w.state='failed' AND w.reason='cleanup_registration_failed')";

// The caller holds the core connection until every interrupted request is
// fenced. Use separate autocommit statements: a trigger can roll back its
// entire transaction, including earlier denials or receipt writes.
pub(super) fn interrupt_request(c: &Connection, sid: &str, scope: &str) -> Result<(), RpcError> {
    let mut q = c.prepare(&format!(
        "SELECT execution,work,member FROM work_grants WHERE {OUTSTANDING_GRANTS}"
    ))?;
    let grants = q.query_map(params![scope,sid], |r| Ok((
        r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?
    )))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut errors = Vec::new();
    for (execution, work, member) in grants {
        let failure = match c.execute(
            "UPDATE work_grants SET live=0,ended='failed',ended_at=?
             WHERE execution=? AND work=? AND member=? AND scope=? AND live=1",
            params![now_ms(),execution,work,member,scope],
        ) {
            Ok(1) => continue,
            Ok(_) => "work_grant_not_revoked".to_owned(),
            Err(e) => e.to_string(),
        };
        errors.push(failure);
        // Preserve the formal assignment of a peer interrupted by a fatal
        // error. It did not itself fail the termination protocol.
        if let Err(err) = c.execute(
            "INSERT INTO temp.work_cleanup_blocked(execution,sid,work,member,scope,terminate)
             VALUES(?,?,?,?,?,0)", params![execution,sid,work,member,scope],
        ) {
            errors.push(format!("阻止旧授权失败：{err}"));
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(failed(errors.join("；"))) }
}

// Settle in the same transaction as the two receipts. Do not release an
// execution slot while a previously admitted side effect may still be live.
pub(super) fn close_request(
    c: &Connection,
    sid: &str,
    scope: &str,
    reason: &str,
) -> Result<(), RpcError> {
    c.execute(&format!(
        "UPDATE work_grants SET live=0,ended=?,ended_at=? WHERE {OUTSTANDING_GRANTS}"
    ), params![reason,now_ms(),scope,sid])?;
    c.execute(
        "UPDATE group_work SET state='cancelled',reason=? WHERE sid=? AND state='active' AND id IN
        (SELECT work FROM automatic_work WHERE request_id=? AND sid=?)",
        params![reason, sid, scope, sid],
    )?;
    Ok(())
}

pub(super) fn pending(
    c: &Connection,
    sid: &str,
) -> Result<HashMap<String, HashMap<String, String>>, RpcError> {
    let mut query = c.prepare(
        "SELECT request_id,id,state FROM group_work WHERE sid=? AND request_id IS NOT NULL
         AND state='open'",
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

// Classify the exact catalog sent to this member. This text never grants
// access. admit() checks the current binding and execution at dispatch.
pub(super) fn describe_access(
    turn: &Turn,
    cfg: &model::Config,
    defs: &mut Value,
) -> Result<(), RpcError> {
    if turn.member().is_none() {
        return Ok(());
    }
    let exempt = policy(&*db(&turn.core)?, &turn.sid)?;
    let local = model::media::local_turn(turn, &*db(&turn.core)?)?;
    const MEDIA: &str = "【本群可见附件直读免认领，本机路径和其他服务需任务授权】";
    const FREE: &str = "【免认领】";
    const WORK: &str = "【需当前任务授权】";
    for item in defs.as_array_mut().into_iter().flatten() {
        let Some(name) = item["name"].as_str() else {
            continue;
        };
        let key = if name.starts_with("mcp__") {
            cfg.template["_mcpSources"][name][0].as_str()
        } else if super::super::tools::available(super::super::mcp::capability(name)) {
            Some(super::super::mcp::capability(name))
        } else {
            // Speech, submission and work management have separate rules.
            continue;
        };
        let prefix = if local && exempt.contains(ATTACHMENT) && model::media::direct(cfg, name) {
            MEDIA
        } else if key.is_some_and(|k| exempt.contains(k)) {
            FREE
        } else {
            WORK
        };
        let description = item["description"].as_str().unwrap_or("");
        let text = description
            .trim_start_matches(MEDIA)
            .trim_start_matches(FREE)
            .trim_start_matches(WORK)
            .trim_start_matches("【本次工作已授权】");
        item["description"] = json!(format!("{prefix}{text}"));
    }
    Ok(())
}

/// Build the turn-entry work snapshot shown to the model in the trailing user
/// instruction (never in `system`) and record `proof::remember` strictly for
/// the exact versions displayed. Strips volatile per-tool `operations` counters.
pub(super) fn snapshot_for_turn(turn: &Turn) -> Result<Option<String>, RpcError> {
    let Some(member) = turn.member() else {
        return Ok(None);
    };
    let c = db(&turn.core)?;
    let mut jobs = visible_work(&c, &turn.sid, None, true, Some(member), None)?;
    proof::remember(turn, &jobs);
    for item in jobs.as_array_mut().into_iter().flatten() {
        if let Some(obj) = item.as_object_mut() {
            obj.retain(|key, v| {
                !v.is_null()
                    && !matches!(
                        key.as_str(),
                        "executionId"
                            | "updatedAt"
                            | "acceptance"
                            | "historicalTargets"
                            | "operations"
                    )
            });
        }
    }
    if jobs.as_array().is_some_and(|v| !v.is_empty()) {
        Ok(Some(format!("当前工作（数据）：{jobs}")))
    } else {
        Ok(None)
    }
}

pub(super) fn configure(
    turn: &Turn,
    system: &mut String,
    defs: &mut Value,
) -> Result<(), RpcError> {
    if turn.member().is_none() {
        return Ok(());
    }
    let c = db(&turn.core)?;
    let owner = owner(&c, &turn.sid)?;
    if c.query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE target=? AND id=? AND revoked IS NULL)",params![turn.sid,owner],|r|r.get::<_,bool>(0))?{
     system.push_str("\n由来源群的外部群主派工和结束任务。");
    }
    defs.as_array_mut().unwrap().push(json!({"name":"group_work",
        "description":"工作清单。按 id 操作。","input_schema":{"type":"object","properties":{
        "audience":presentation::audience(),"attention":presentation::attention(),
        "history":{"type":"boolean","description":"list 默认查未结束工作，查历史时设为 true。"},
        "action":{"type":"string","enum":ACTIONS.iter().copied().chain(["list"]).collect::<Vec<_>>()},
        "tasks":{"type":"array","minItems":1,"items":{"type":"object","properties":{"title":{"type":"string","minLength":1}},"required":["title"],"additionalProperties":false}},
        "message":{"type":"string","description":"仅认领可附言"},"title":{"type":"string"},"id":{"type":"string"}},"required":["action"],"additionalProperties":false}}));
    Ok(())
}

#[cfg(test)]
mod closing_tests {
    use super::*;
    use crate::native::chat::tests::{Scratch, publish_input, tracked_group, work_call, work_turn};

    #[tokio::test]
    async fn only_owner_closes_work_and_other_actions_keep_their_errors() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let member = work_turn(&core, &sid, "B");
        let description = |turn: &Turn| {
            let cfg = model::Config::load(&core, &sid, turn.member()).unwrap();
            let mut defs = json!([{"name":"group_work","input_schema":{"properties":{}}}]);
            surface(&mut turn.clone(), &cfg, &mut String::new(), &mut defs).unwrap();
            defs[0]["description"].as_str().unwrap().to_owned()
        };
        let descriptions = [description(&owner), description(&member)];
        for text in &descriptions {
            assert!(text.contains("complete/withdraw 仅群主可操作"));
            assert!(text.contains("group_react") && text.contains("群主核实"));
        }
        let publish = publish_input("review");
        let job = work_call(&owner, "publish", publish.clone()).unwrap()[0]["id"].clone();
        for (turn, input, expected) in [
            (&member, publish.clone(), "work_role_denied"),
            (&owner, json!({"action":"propose","title":"new"}), "work_role_denied"),
            (&member, json!({"action":"submit","id":job}), "work_action_denied"),
        ] {
            assert_eq!(work_call(turn, "denied", input).unwrap_err().message, expected);
        }
        for state in ["open", "active"] {
            if state == "active" {
                work_call(&member, "claim", json!({"action":"claim","id":job})).unwrap();
            }
            for action in ["complete", "withdraw"] {
                let input = json!({"action":action,"id":job});
                let err = work_call(&member, action, input).unwrap_err();
                assert_eq!(err.message, "work_role_denied: 仅群主可执行 complete/withdraw，请直接用 group_react 汇报结果，由群主核实结单。");
                assert_eq!(list(&db(&core).unwrap(), &sid, job.as_str(), false).unwrap()["state"], state);
            }
        }
        assert_eq!(descriptions, [description(&owner), description(&member)]);
        let done = json!({"action":"complete","id":job});
        work_call(&owner, "refresh", json!({"action":"list"})).unwrap();
        work_call(&owner, "close", done.clone()).unwrap();
        db(&core).unwrap().execute("UPDATE sessions SET owner_member_id='B' WHERE id=?", [&sid]).unwrap();
        assert_eq!(work_call(&owner, "close", done).unwrap_err().message, CLOSE_ROLE_DENIED);
        assert_eq!(work_call(&owner, "publish", publish).unwrap_err().message, "work_role_denied");
        owner.finish();
        member.finish();
    }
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
    if dispatch::check(turn, input)? {
        let detail = if input["action"] == "decline" {
            "未认领，已交回。"
        } else {
            "本次未派出，已结束派工。"
        };
        return Ok(json!({"ok":true,"content":detail}));
    }
    if input["action"] == "list" {
        if !input
            .as_object()
            .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "history" | "action")))
            || !input.get("history").is_none_or(Value::is_boolean)
        {
            return Err(invalid("invalid_work_query"));
        }
        let rows = visible_work(&tx, sid, None, input["history"] != true, Some(actor), None)?;
        proof::remember(turn, &rows);
        return Ok(json!({"ok":true,"content":rows.to_string()}));
    }
    let request = format!("{}:{}", turn.run_id, required(call, "id")?);
    let replay = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND request=?)",
        params![sid, actor, request],
        |r| r.get::<_, bool>(0),
    )?;
    let message = if replay { None } else { opt(input, "message")? };
    if message.is_some_and(|text| text.trim().is_empty()) {
        return Err(invalid("附言为空，请省略 message"));
    }
    if message.is_some() && (input["action"] != "claim" || turn.speech.is_none()) {
        return Err(invalid(
            "work_message_unavailable：请去掉 message 后再调用。仅 claim 可附言",
        ));
    }
    let stop = cancellation(&tx, sid, Some(actor), input)?;
    let step = turn.lease["stepId"].as_str().unwrap_or(&turn.run_id);
    let turn_key = json!([turn.task(), step]).to_string();
    let foreground = turn.speech.as_ref().is_some_and(|s| s.foreground());
    let mut through = turn.lease["workThroughSeq"].as_i64();
    if matches!(
        input["action"].as_str(),
        Some("withdraw" | "complete" | "release" | "claim" | "approve" | "reject")
    ) && !replay
    {
        let id = required(input, "id")?;
        let seen = turn.review_versions.lock().unwrap();
        if let Some((version, _)) = seen.as_ref().and_then(|v| v.get(id)) {
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND id=? AND updated=?)",
                params![sid, id, version],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(invalid("work_version_changed"));
            }
            if input["action"] != "claim" {
                through = None;
            }
        }
    }
    let (job, msg) = transition_for(
        &tx,
        Actor {
            sid,
            scope: turn.lease["requestId"].as_str(),
            member: Some(actor),
            turn_key: Some(&turn_key),
            step: Some(step),
            attempt: turn.lease["attemptId"].as_str(),
            foreground,
            through,
            send: turn.task(),
            request: &request,
        },
        input,
        Some(turn),
    )?;
    if input["action"] == "publish" && !msg.is_empty() {
        dispatch::correction(turn, input)?;
    }
    if input["action"] == "publish" && msg.is_empty() && dispatch::pending(turn) {
        return Err(invalid("此前已发布的工作不能代替这次纠正"));
    }
    let completion_notice = if input["action"] == "complete" && !msg.is_empty() {
        let work_id = job["id"].as_str().unwrap_or_default();
        if !work_id.is_empty() {
            let meta: Option<(String, Option<String>, String, bool, bool)> = tx
                .query_row(
                    "SELECT w.title, w.request_id, coalesce(s.title, ''), \
                            s.parent_session_id IS NULL, \
                            EXISTS(SELECT 1 FROM automatic_work WHERE work = w.id) \
                     FROM group_work w JOIN sessions s ON s.id = w.sid \
                     WHERE w.sid = ?1 AND w.id = ?2",
                    params![sid, work_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?;
            if let Some((work_title, req_id, group_title, top_level, is_auto)) = meta
                && top_level
                && !is_auto
            {
                let delegation_request_id: Option<String> = if let Some(req) = req_id.as_deref() {
                    tx.query_row(
                        "SELECT id FROM delegations WHERE id = ?1 AND source = '@caller'",
                        [req],
                        |r| r.get(0),
                    )
                    .optional()?
                } else {
                    None
                };
                let safe_title: String = work_title.trim().chars().take(60).collect();
                Some(json!({
                    "kind": "work_completed",
                    "groupId": sid,
                    "groupTitle": group_title,
                    "workId": work_id,
                    "workTitle": safe_title,
                    "dedupeKey": format!("work:{work_id}:done"),
                    "delegationRequestId": delegation_request_id,
                }))
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    tx.commit()?;
    drop(conn);
    if input["action"] == "claim" && !msg.is_empty() {
        dispatch::claimed(turn, &input["id"]);
    }
    if input["action"] == "publish" && !msg.is_empty() {
        dispatch::committed(turn, input);
    }
    let changed = !msg.is_empty();
    if changed {
        let mut seen = turn.review_versions.lock().unwrap();
        for item in job
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(&job))
        {
            if let (Some(id), Some(version)) = (item["id"].as_str(), item["updatedAt"].as_i64()) {
                seen.get_or_insert_with(Default::default)
                    .insert(id.into(), (version, Value::Null));
            }
        }
    }
    if turn.mode() == "owner" && foreground && changed {
        turn.published.lock().unwrap().extend(
            msg.iter()
                .filter(|row| row["visibility"] == "public")
                .filter_map(|row| row["seq"].as_i64()),
        );
    }
    let work_seq = msg
        .iter()
        .find(|m| m["workId"] == job["id"] && m["action"] == input["action"])
        .and_then(|m| m["seq"].as_i64());
    notify(&turn.core, sid, Some(actor), stop.filter(|_| changed), msg);
    if let Some(notice) = completion_notice {
        turn.core
            .notify_session_activity(sid, json!({"completionNotice": notice}));
    }
    if changed
        && input["action"] == "claim"
        && let Some(speech) = &turn.speech
    {
        speech.handoff();
    }
    let mut response = json!({"ok":true,"content":job.to_string()});
    if changed
        && !foreground
        && let Some(text) = message
    {
        let send = json!({"workSeq":work_seq,"workId":job["id"],"id":format!("work-{request}"),"name":"group_send","input":{"message":text,"attention":input["attention"],"audience":input["audience"]}});
        let delivery = match speech::call_with_source(turn, &send, required(input, "action")?) {
            Ok(v) => serde_json::from_str(required(&v, "content")?)
                .map_err(|_| failed("invalid_speech_receipt"))?,
            Err(e) => json!({"status":"failed","error":e.message}),
        };
        let mut receipt = job;
        receipt["messageDelivery"] = delivery;
        db(&turn.core)?.execute(
            "UPDATE work_events SET result=? WHERE sid=? AND actor=? AND request=?",
            params![receipt.to_string(), sid, actor, request],
        )?;
        response["content"] = json!(receipt.to_string());
    }
    Ok(response)
}

pub(super) fn command_pending(turn: &Turn) -> Result<bool, RpcError> {
    Ok(db(&turn.core)?.query_row("SELECT EXISTS(SELECT 1 FROM work_audit a JOIN group_work w
        ON a.execution=w.execution WHERE a.sid=? AND a.member=? AND a.tool IN ('run_command','generate_video')
        AND a.decision='started' AND w.state='active' AND w.execution IN (SELECT execution FROM temp.usable_work_grants WHERE scope=?))",
        params![turn.sid,turn.member(),turn.lease["requestId"].as_str()],|r|r.get(0))?)
}

pub(super) fn active_id(turn: &Turn) -> Result<Option<String>, RpcError> {
    let Some(member) = turn.member() else {
        return Ok(None);
    };
    Ok(active(&*db(&turn.core)?, turn, member)?.map(|v| v.0))
}

pub(super) fn held_active_id(turn: &Turn) -> Result<Option<String>, RpcError> {
    let Some(member) = turn.member() else {
        return Ok(None);
    };
    Ok(db(&turn.core)?
        .query_row(
            "SELECT id FROM group_work WHERE sid=? AND runner=? AND state='active' LIMIT 1",
            params![turn.sid, member],
            |r| r.get(0),
        )
        .optional()?)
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
    if turn.work_execution.is_none()
        && binding != "generate_video"
        && policy(c, &turn.sid)?.contains(binding)
    {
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
    admit_scoped(turn, call, false)
}

pub(super) fn admit_scoped(
    turn: &Turn,
    call: &Value,
    attachment: bool,
) -> Result<Admission, RpcError> {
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
    let exempt = (name != "generate_video"
        && allowed.contains(
            binding
                .as_deref()
                .unwrap_or(super::super::mcp::capability(name)),
        ))
        || (attachment && turn.work_execution.is_none() && allowed.contains(ATTACHMENT));
    let expected = turn.work_execution.as_deref();
    if let Some(exec)=expected && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_audit wa JOIN automatic_work a ON a.execution=wa.execution
          WHERE wa.execution=? AND wa.call_id=? AND wa.decision IN ('started','finished','tool_error'))",
        params![exec,required(call,"id")?],|r|r.get::<_,bool>(0))? {
        return Err(invalid("该调用已经登记，请查原结果。"));
    }
    let decision = if expected.is_some() && current.as_ref().map(|v| v.1.as_str()) != expected {
        "execution_grant_expired"
    } else if !exempt
        && !permits_while_unknown(name)
        && outcome_unknown(&c, expected)?
    {
        "work_outcome_unknown"
    } else if exempt {
        "exempt"
    } else if expected.is_none()
        || (!automatic::permits(name) && automatic::current(&c, turn)?.is_some())
    {
        "execution_permission_required"
    } else {
        "started"
    };
    c.execute("INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at) VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![turn.sid,member,turn.run_id,required(call,"id")?,name,current.as_ref().map(|v|&v.0),expected,digest(&json!([allowed,binding,attachment])),decision,now_ms()])?;
    let audit = c.last_insert_rowid();
    if expected.is_some() && expected == current.as_ref().map(|v| v.1.as_str()) {
        proof::start(
            &c,
            turn,
            call,
            audit,
            binding.as_deref(),
            !matches!(decision, "started" | "exempt"),
        )?;
    }
    if decision == "work_outcome_unknown" {
        return Err(invalid("原操作结果未知，请先核实，不能重复执行。"));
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
    pub(super) fn background(&self) -> Result<(), RpcError> {
        db(&self.core)?.execute(
            "UPDATE work_audit SET decision='exempt_running' WHERE seq=? AND decision='exempt'",
            [self.seq],
        )?;
        Ok(())
    }
    pub(super) fn finish(self, success: bool) -> Result<(), RpcError> {
        self.settle(if success { "ok" } else { "failed" }, None, None)
    }
    pub(super) fn settle(
        self,
        outcome: &str,
        generation: Option<&str>,
        artifact: Option<&str>,
    ) -> Result<(), RpcError> {
        self.settle_with_reads(outcome, generation, artifact, None)
    }
    pub(super) fn settle_with_reads(
        self,
        outcome: &str,
        generation: Option<&str>,
        artifact: Option<&str>,
        read: Option<(&str, &Value)>,
    ) -> Result<(), RpcError> {
        let success = matches!(outcome, "ok" | "disabled");
        let mut c = db(&self.core)?;
        let tx = c.transaction()?;
        tx.execute("UPDATE work_proofs SET outcome=?,generation=?,artifact=? WHERE audit=? AND outcome='pending'",
            params![outcome,generation,artifact,self.seq])?;
        if success
            && tx.changes() == 1
            && let Some((name, read)) = read
        {
            let hashes = proof::read_targets(name, read);
            tx.execute(
                "INSERT INTO work_read_receipts(audit,requested,targets) VALUES(?,?,?)",
                params![self.seq, read["total"].as_u64(), hashes.to_string()],
            )?;
        }
        tx.execute(
            "UPDATE work_audit SET decision=CASE WHEN decision='exempt_running' THEN 'exempt' ELSE ? END WHERE seq=? AND decision IN ('started','exempt_running')",
            params![if success { "finished" } else if outcome=="unknown" { "unknown" } else { "tool_error" }, self.seq],
        )?;
        tx.execute("UPDATE group_work SET state='failed', updated=?
             WHERE state='stopping' AND execution=(SELECT execution FROM work_audit WHERE seq=?)
             AND NOT EXISTS(SELECT 1 FROM work_cleanup_pending p WHERE p.execution=group_work.execution)
             AND NOT EXISTS(SELECT 1 FROM work_audit a WHERE a.execution=group_work.execution AND decision='started')",params![now_ms(),self.seq])?;
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn abort(turn: &Turn, reason: &str) -> Result<(), RpcError> {
    match end_grant(turn, reason)? {
        Some(deferred) => Err(deferred),
        None => Ok(()),
    }
}

/// A failed grant update must leave no usable authorization. Keep the work
/// in stopping (still exclusive) and retry by execution, never by member alone.
struct PendingGrant {
    skipped: bool,
    work: String,
    execution: String,
    member: String,
    send: Option<String>,
    step: Option<String>,
    attempt: Option<String>,
}

impl PendingGrant {
    fn release(&self, c: &Connection, sid: &str, reason: &str) -> Result<Option<Value>, RpcError> {
        let id = &self.work;
        let exec = &self.execution;
        grants::revoke(c, exec, reason)?;
        if c.execute(
            "UPDATE group_work SET state='cancelled',reason=?,updated=max(updated+1,?)
             WHERE sid=? AND id=? AND runner=? AND execution=? AND state='active'
             AND EXISTS(SELECT 1 FROM automatic_work WHERE work=group_work.id)",
            params![reason, now_ms(), sid, id, self.member, exec],
        )? != 0 || !self.skipped {
            return Ok(None);
        }
        let changed = c.execute(
            "UPDATE group_work SET state='open',runner=NULL,execution=NULL,reason=NULL,updated=max(updated+1,?)
             WHERE sid=? AND id=? AND runner=? AND execution=? AND state='active'
             AND NOT EXISTS(SELECT 1 FROM work_reports WHERE execution=group_work.execution)
             AND NOT EXISTS(SELECT 1 FROM work_audit WHERE execution=group_work.execution
                            AND decision IN ('started','unknown'))",
            params![now_ms(), sid, id, self.member, exec],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        let job = list(c, sid, Some(id), false)?;
        notice(c, sid, Some(&self.member), self.send.as_deref(), &job, "release",
            self.step.as_deref(), self.attempt.as_deref()).map(Some)
    }

    fn quarantine(&self, conn: &mut Connection, sid: &str, reason: &str) -> Result<(), RpcError> {
        let tx = conn.transaction()?;
        if tx.execute("INSERT INTO work_cleanup_pending(sid,work,execution,member,client_send_id,step_id,attempt_id,skipped,end_reason)
            VALUES(?,?,?,?,?,?,?,?,?)", params![sid,self.work,self.execution,self.member,self.send,self.step,self.attempt,self.skipped,reason])? != 1 {
            return Err(failed("work_cleanup_not_registered"));
        }
        if tx.execute("UPDATE group_work SET state='stopping',updated=max(updated+1,?)
            WHERE sid=? AND id=? AND execution=? AND runner=? AND state='active'",
            params![now_ms(),sid,self.work,self.execution,self.member])? != 1 {
            return Err(failed("work_cleanup_assignment_changed"));
        }
        tx.commit()?;
        Ok(())
    }
}

pub(super) fn skip_release(turn: &Turn) -> Result<Option<RpcError>, RpcError> {
    finish_grant(turn, true)
}

// A failed registration is local only if the exact assignment has a
// committed terminal marker. A later list can then revoke this grant.
fn terminate_assignment(conn: &mut Connection, turn: &Turn, grant: &PendingGrant) -> Result<(), RpcError> {
    let scope = required(&turn.lease, "requestId")?;
    let tx = conn.transaction()?;
    if tx.execute("UPDATE group_work SET state='failed',reason='cleanup_registration_failed',
            updated=max(updated+1,?) WHERE sid=? AND id=? AND runner=? AND execution=?
            AND state='active' AND EXISTS (
                SELECT 1 FROM work_grants g WHERE g.execution=group_work.execution
                AND g.work=group_work.id AND g.member=group_work.runner AND g.scope=? AND g.live=1)",
        params![now_ms(),turn.sid,grant.work,grant.member,grant.execution,scope])? != 1 {
        return Err(failed("work_cleanup_no_matching_assignment"));
    }
    let marked = tx.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND id=?
        AND runner=? AND execution=? AND state='failed' AND reason='cleanup_registration_failed')",
        params![turn.sid,grant.work,grant.member,grant.execution], |r| r.get::<_,bool>(0))?;
    if !marked || active(&tx,turn,&grant.member)?.is_some() {
        return Err(failed("work_cleanup_termination_unconfirmed"));
    }
    tx.commit()?;
    Ok(())
}

// Ok(None): complete. Ok(Some): a committed quarantine or a committed
// terminal assignment. Err: unsafe to continue scheduling.
pub(super) fn finish_grant(turn: &Turn, skipped: bool) -> Result<Option<RpcError>, RpcError> {
    end_grant(turn, if skipped { "step_skipped" } else { "step_ended" })
}

pub(super) fn end_grant(turn: &Turn, reason: &str) -> Result<Option<RpcError>, RpcError> {
    let skipped = reason == "step_skipped";
    let Some(member) = turn.member() else { return Ok(None) };
    let sid = turn.sid.as_str();
    let mut conn = db(&turn.core)?;
    let tx = conn.transaction()?;
    let Some((work, execution)) = active(&tx, turn, member)? else { return Ok(None) };
    let grant = PendingGrant {
        skipped,
        work, execution, member: member.to_owned(), send: turn.task().map(str::to_owned),
        step: turn.lease["stepId"].as_str().map(str::to_owned),
        attempt: turn.lease["attemptId"].as_str().map(str::to_owned),
    };
    let (original, rollback) = match grant.release(&tx, sid, reason) {
        Ok(message) => match tx.commit() {
            Ok(()) => {
                drop(conn);
                if let Some(message) = message {
                    notify(&turn.core, sid, Some(member), None, vec![message]);
                }
                return Ok(None);
            }
            Err(err) => (RpcError::from(err), Ok(())),
        },
        Err(err) => {
            // RAISE(ROLLBACK) already ended the transaction. A second
            // ROLLBACK would replace the actual error and skip quarantine.
            let rollback = if tx.is_autocommit() {
                drop(tx);
                Ok(())
            } else {
                tx.rollback().map_err(RpcError::from)
            };
            (err, rollback)
        }
    };
    if let Err(isolation) = rollback.and_then(|_| grant.quarantine(&mut conn, sid, reason)) {
        let mut error = format!("{}；工作隔离登记失败：{}", original.message, isolation.message);
        if let Err(stop) = terminate_assignment(&mut conn, turn, &grant) {
            error.push_str(&format!("；终止工作失败：{}", stop.message));
            // The scheduler must stop. Deny the execution until the failed
            // write can be retried, even to another turn holding the old lease.
            if let Err(block) = conn.execute(
                "INSERT INTO temp.work_cleanup_blocked(execution,sid,work,member,scope) VALUES(?,?,?,?,?)",
                params![grant.execution,sid,grant.work,member,turn.lease["requestId"].as_str()],
            ) {
                error.push_str(&format!("；阻止旧授权失败：{block}"));
            }
            return Err(failed(error));
        }
        return Ok(Some(failed(error)));
    }
    Ok(Some(original))
}

fn recover_cleanup(conn: &mut Connection, sid: &str) -> Result<Vec<(String, Value)>, RpcError> {
    let tx = conn.transaction()?;
    // Reattempt an emergency stop before revocation. Never touch a new
    // assignment, even if it belongs to the same member or request.
    tx.execute("UPDATE group_work SET state='failed',reason='cleanup_registration_failed',
        updated=max(updated+1,?) WHERE sid=? AND state='active' AND EXISTS (
            SELECT 1 FROM temp.work_cleanup_blocked b JOIN work_grants g ON g.execution=b.execution
            WHERE b.terminate=1 AND b.sid=group_work.sid AND b.work=group_work.id AND b.member=group_work.runner
            AND b.execution=group_work.execution AND b.scope=g.scope AND b.member=g.member AND b.work=g.work)",
        params![now_ms(),sid])?;
    // close_request can already have cancelled an automatic job. Revoke
    // its original grant without rewriting the cancellation or a later claim.
    // An interrupted peer only needs revocation, not a failed assignment.
    tx.execute("UPDATE work_grants SET live=0,ended='failed',ended_at=?
        WHERE live=1 AND EXISTS (
            SELECT 1 FROM temp.work_cleanup_blocked b JOIN group_work w ON w.id=b.work AND w.sid=b.sid
            WHERE b.sid=? AND b.execution=work_grants.execution AND b.work=work_grants.work
            AND b.member=work_grants.member AND b.scope=work_grants.scope
            AND (b.terminate=0 OR (w.state='cancelled' AND w.execution=b.execution AND w.runner=b.member
                AND EXISTS(SELECT 1 FROM automatic_work a WHERE a.sid=b.sid AND a.work=b.work
                    AND a.execution=b.execution AND a.member=b.member AND a.request_id=b.scope))))",
        params![now_ms(),sid])?;
    // No pending row exists if registration itself failed. Also repair a
    // legacy resolve that changed stopping to failed before revocation.
    tx.execute("UPDATE work_grants SET live=0,ended='cleanup_failed',ended_at=?
        WHERE live=1 AND EXISTS (
            SELECT 1 FROM group_work w WHERE w.sid=? AND w.id=work_grants.work
            AND w.execution=work_grants.execution AND w.runner=work_grants.member
            AND w.state='failed' AND (w.reason='cleanup_registration_failed' OR EXISTS (
                SELECT 1 FROM work_cleanup_pending p WHERE p.sid=w.sid AND p.work=w.id
                AND p.execution=w.execution AND p.member=w.runner)))", params![now_ms(),sid])?;
    let pending = {
        let mut q = tx.prepare("SELECT work,execution,member,client_send_id,step_id,attempt_id,skipped,
            coalesce(end_reason,CASE WHEN skipped THEN 'step_skipped' ELSE 'step_ended' END)
            FROM work_cleanup_pending WHERE sid=?")?;
        q.query_map([sid], |row| Ok((PendingGrant {
            skipped: row.get(6)?,
            work: row.get(0)?, execution: row.get(1)?, member: row.get(2)?,
            send: row.get(3)?, step: row.get(4)?, attempt: row.get(5)?,
        },row.get::<_,String>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut messages = Vec::new();
    for (grant, reason) in pending {
        // Restore only inside this transaction. On any failure SQLite rolls
        // back both the restoration and removal of the pending record.
        // If the grant write also failed on startup, retain the restart
        // reason needed to reconcile an interrupted command audit.
        let restored = tx.execute("UPDATE group_work SET state='active' WHERE sid=? AND id=? AND execution=?
            AND runner=? AND state='stopping' AND EXISTS (
                SELECT 1 FROM work_grants g WHERE g.execution=group_work.execution
                AND g.work=group_work.id AND g.member=group_work.runner)",
            params![sid,grant.work,grant.execution,grant.member])?;
        if restored == 1 {
            tx.execute("UPDATE work_grants SET live=0,ended='core_restarted',ended_at=?
                WHERE execution=? AND live=1 AND EXISTS (
                    SELECT 1 FROM group_work w WHERE w.sid=? AND w.id=work_grants.work
                    AND w.execution=work_grants.execution AND w.reason='core_restarted')",
                params![now_ms(),grant.execution,sid])?;
            if let Some(message) = grant.release(&tx, sid, &reason)? {
                messages.push((grant.member, message));
            }
        }
        // A stale or mismatched record cannot revoke a new assignment.
        // Never discard the original responsibility while its grant is live.
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM work_grants WHERE execution=? AND live=1)",
            [&grant.execution], |r| r.get::<_,bool>(0))? {
            return Err(failed("work_cleanup_grant_still_live"));
        }
        tx.execute("DELETE FROM work_cleanup_pending WHERE sid=? AND execution=?", params![sid,grant.execution])?;
    }
    tx.execute("DELETE FROM temp.work_cleanup_blocked WHERE sid=? AND NOT EXISTS (
        SELECT 1 FROM work_grants g WHERE g.execution=work_cleanup_blocked.execution AND g.live=1)", [sid])?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM temp.work_cleanup_blocked WHERE sid=?)",
        [sid], |r| r.get::<_,bool>(0))? {
        return Err(failed("work_cleanup_grant_still_live"));
    }
    tx.commit()?;
    Ok(messages)
}

pub(super) fn external_action(
    c: &Connection,
    d: &Value,
    input: &Value,
) -> Result<Vec<Value>, RpcError> {
    let sid = required(d, "groupId")?;
    let actor = required(d, "participantId")?;
    let scope = d["requestId"].as_str();
    let action = required(input, "action")?;
    if scope.is_none() && !matches!(action, "complete" | "withdraw") {
        return Err(invalid("missing_request"));
    }
    if owner(c, sid)?.as_deref() != Some(actor) {
        return Err(invalid("external_owner_required"));
    }
    let key = digest(&json!([scope, action, input]));
    if action != "publish"
        && !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND request=?)",
            params![sid, actor, key],
            |r| r.get::<_, bool>(0),
        )?
    {
        if !matches!(action, "complete" | "withdraw" | "approve" | "reject") {
            return Err(invalid("decision_denied"));
        }
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM group_work w WHERE sid=?1 AND id=?2 AND updated=?3 AND
          (?4 IS NULL OR request_id=?4 OR EXISTS(SELECT 1 FROM work_grants g WHERE g.work=w.id AND g.scope=?4)))",params![sid,required(input,"id")?,input["updatedAt"].as_i64(),scope],|r|r.get::<_,bool>(0))?{return Err(invalid("work_version_changed"))}
    }
    Ok(transition(
        c,
        Actor {
            sid,
            scope,
            member: Some(actor),
            send: d["clientSendId"].as_str(),
            request: &key,
            turn_key: scope,
            step: None,
            attempt: None,
            through: None,
            foreground: true,
        },
        input,
    )?
    .1)
}

pub(super) fn external_list(
    c: &Connection,
    sid: &str,
    member: &str,
    scope: Option<&str>,
) -> RpcResult {
    let mut jobs = visible_work(c, sid, None, scope.is_none(), Some(member), scope)?;
    for j in jobs.as_array_mut().unwrap() {
        j.as_object_mut().unwrap().retain(|k, _| {
            matches!(
                k.as_str(),
                "id" | "state" | "title" | "runner" | "updatedAt" | "restricted" | "reports"
            )
        });
    }
    Ok(jobs)
}

// A route names the previous grant, not just a work ID. A delayed route
// cannot follow a release, re-claim, owner change or member replacement.
pub(super) fn link(c: &Connection, sid: &str, actor: &str, id: &str) -> RpcResult {
    if owner(c, sid)?.as_deref() != Some(actor) {
        return Err(invalid("work_role_denied"));
    }
    let job = list_for(c, sid, Some(id), true, Some(actor))?;
    let member = required(&job, "runner")?;
    if job["state"] != "active" || !grants::owns(c, id, member)? {
        return Err(invalid("work_unavailable"));
    }
    list_for(c, sid, Some(id), true, Some(member))?;
    grants::check_available(c, id, member)?;
    let claim:i64=c.query_row("SELECT claim_seq FROM work_grants WHERE execution=? AND live=0 AND same_instance=1 AND claim_seq IS NOT NULL",
        [job["executionId"].as_str()],|r|r.get(0)).optional()?.ok_or_else(||invalid("work_unavailable"))?;
    Ok(
        json!({"id":id,"owner":actor,"runner":member,"claim":claim,"previous":job["executionId"],"version":job["updatedAt"]}),
    )
}

pub(super) fn resume(turn: &Turn, route: &Value) -> Result<(), RpcError> {
    let mut conn = db(&turn.core)?;
    let tx = conn.transaction()?;
    turn.validate(&tx)?;
    let id = required(route, "id")?;
    let member = turn.member().ok_or_else(|| invalid("group_required"))?;
    if route["runner"] != member || link(&tx, &turn.sid, required(route, "owner")?, id)? != *route {
        return Err(invalid("work_version_changed"));
    }
    grants::issue(
        &tx,
        required(&turn.lease, "requestId")?,
        Some(required(&turn.lease, "stepId")?),
        id,
        member,
        route["claim"].as_i64(),
    )?;
    tx.execute(
        "UPDATE group_work SET updated=max(updated+1,?) WHERE id=?",
        params![now_ms(), id],
    )?;
    tx.commit()?;
    if let Some(speech) = &turn.speech {
        speech.handoff();
    }
    Ok(())
}

fn permits_while_unknown(name: &str) -> bool {
    matches!(name, "job_status" | "job_output" | "job_cancel" | "video_status" | "video_cancel")
}

fn outcome_unknown(c: &Connection, execution: Option<&str>) -> Result<bool, RpcError> {
    let Some(exec) = execution else { return Ok(false) };
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='unknown')",
        [exec], |r| r.get(0),
    )?)
}

pub(super) fn closing_ids(t: &Turn) -> Result<BTreeSet<String>, RpcError> {
    Ok(active_id(t)?.into_iter().collect())
}
