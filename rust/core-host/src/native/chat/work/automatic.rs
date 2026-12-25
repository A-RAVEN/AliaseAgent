//! Only a direct, locally hosted solo request can create a grant implicitly.
//! The work, execution, and published result retain their regular ledger identities.
use super::*;

pub(in crate::native::chat) fn supports(name: &str) -> bool {
    // Third-party capabilities, cross-group effects and delegation require
    // an explicit work item. Discovery alone never enables automatic admission.
    matches!(
        name,
        "run_command"
            | "read_file"
            | "write_file"
            | "edit_file"
            | "list_dir"
            | "glob_file"
            | "grep_file"
            | "read_image"
            | "music_notes"|"music_parts"|"music_overview"|"read_music_section"|"compare_music"
            | "audio_overview" | "read_audio_section" | "read_audio"
            | "video_overview"
            | "read_video_frames"
            | "read_video"
            | "generate_video"
            | "generate_image"
            | "get_current_time"
    )
}

pub(super) fn permits(name: &str) -> bool {
    supports(name)
        || matches!(
            name,
            "video_status" | "video_cancel" | "job_status" | "job_output" | "job_cancel"
        )
}

pub(super) fn eligible(c: &Connection, t: &Turn) -> Result<bool, RpcError> {
    let (Some(member), Some(scope)) = (t.member(), t.lease["requestId"].as_str()) else {
        return Ok(false);
    };
    if !t.direct_owner
        || t.delegated_by.is_some()
        || t.speech.is_none()
        || t.lease["source"] == "job-settled"
        || owner(c, &t.sid)?.as_deref() != Some(member)
    {
        return Ok(false);
    }
    Ok(c.query_row("SELECT
        (SELECT count(*) FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL)=1
        AND NOT EXISTS(SELECT 1 FROM automatic_work WHERE sid=?1 AND request_id=?2)
        AND NOT EXISTS(SELECT 1 FROM group_work WHERE sid=?1 AND (request_id=?2 OR state IN ('open','active','submitted','stopping','proposed')))
        AND NOT EXISTS(SELECT 1 FROM delegations WHERE target=?1 AND id=?2)",
        params![t.sid,scope], |r|r.get(0))?)
}

fn actor<'a>(t: &'a Turn, request: &'a str) -> Actor<'a> {
    Actor {
        sid: &t.sid,
        scope: t.lease["requestId"].as_str(),
        member: t.member(),
        send: t.task(),
        request,
        turn_key: None,
        step: t.lease["stepId"].as_str(),
        attempt: t.lease["attemptId"].as_str(),
        foreground: false,
        through: None,
    }
}

fn record(
    c: &Connection,
    t: &Turn,
    mut job: Value,
    action: &str,
    delivery: Option<i64>,
) -> RpcResult {
    job["automatic"] = json!(true);
    job["deliverySeq"] = json!(delivery);
    let row = notice(
        c,
        &t.sid,
        t.member(),
        t.task(),
        &job,
        action,
        t.lease["stepId"].as_str(),
        t.lease["attemptId"].as_str(),
    )?;
    c.execute(
        "INSERT INTO work_events(sid,actor,request,fingerprint,result,action) VALUES(?,?,?,?,?,?)",
        params![
            t.sid,
            t.member(),
            format!("host:{}:{action}", job["id"]),
            digest(&job),
            job.to_string(),
            action
        ],
    )?;
    Ok(row)
}

// Concurrent calls in one response share only the execution minted for that
// response. A late response cannot attach itself to a newer claim.
pub(in crate::native::chat) fn prepare(
    t: &mut Turn,
    call: &Value,
    attachment: bool,
) -> Result<(), RpcError> {
    let name = required(call, "name")?;
    let Some(ticket) = t.auto_ticket.as_ref() else {
        return Ok(());
    };
    if !supports(name) || t.work_execution.is_some() {
        return Ok(());
    }
    let scope = required(&t.lease, "requestId")?;
    let member = t.member().ok_or_else(|| invalid("group_required"))?;
    let mut conn = db(&t.core)?;
    let tx = conn.transaction()?;
    t.validate(&tx)?;
    let exempt = policy(&tx, &t.sid)?;
    if (name != "generate_video" && exempt.contains(name))
        || (attachment && exempt.contains(ATTACHMENT))
    {
        return Ok(());
    }
    if !call["input"].is_object() {
        return Err(invalid("invalid_tool_arguments"));
    }
    let mut events = Vec::new();
    let execution = if let Some((id, execution)) = active(&tx, t, member)? {
        let same:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM automatic_work WHERE sid=? AND request_id=? AND member=? AND work=? AND execution=? AND ticket=?)",
            params![t.sid,scope,member,id,execution,ticket],|r|r.get(0))?;
        if !same {
            return Err(invalid("execution_grant_expired"));
        }
        execution
    } else {
        if !eligible(&tx, t)? {
            return Err(invalid("execution_permission_required"));
        }
        let title = match name {
            "generate_video" => "生成视频",
            "generate_image" => "生成图片",
            "run_command" => "执行命令",
            "write_file" | "edit_file" => "更新文件",
            _ => "核对资料",
        };
        let job = create(
            &tx,
            &t.sid,
            member,
            &json!({"title":title}),
            Some("核对本次工具结果并交付给用户"),
        )?;
        let id = required(&job, "id")?;
        tx.execute(
            "UPDATE group_work SET request_id=? WHERE id=?",
            params![scope, id],
        )?;
        events.push(record(&tx, t, job.clone(), "publish", None)?);
        let claim = update(
            &tx,
            &actor(t, ticket),
            member,
            Some(member),
            "claim",
            &json!({"id":id}),
        )?;
        let execution = required(&claim, "executionId")?.to_string();
        tx.execute("INSERT INTO automatic_work(sid,request_id,member,work,execution,ticket) VALUES(?,?,?,?,?,?)",
            params![t.sid,scope,member,id,execution,ticket])?;
        events.push(record(&tx, t, claim, "claim", None)?);
        execution
    };
    tx.commit()?;
    drop(conn);
    notify(&t.core, &t.sid, Some(member), None, events);
    t.work_execution = Some(execution);
    if let Some(s) = &t.speech {
        s.handoff();
    }
    Ok(())
}

pub(super) fn current(c: &Connection, t: &Turn) -> Result<Option<(String, String)>, RpcError> {
    let Some(member) = t.member() else {
        return Ok(None);
    };
    Ok(c.query_row("SELECT a.work,a.execution FROM automatic_work a JOIN group_work w ON w.sid=a.sid AND w.id=a.work AND w.execution=a.execution
      WHERE a.sid=? AND a.request_id=? AND a.member=? AND w.runner=a.member AND w.state='active' AND a.delivered IS NULL",
      params![t.sid,t.lease["requestId"].as_str(),member],|r|Ok((r.get(0)?,r.get(1)?))).optional()?)
}

pub(super) fn needs_review(c: &Connection, exec: &str) -> Result<bool, RpcError> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision<>'not_executed' AND tool IN ('write_file','edit_file'))",[exec], |r|r.get(0))?)
}

pub(in crate::native::chat) fn active_auto(t: &Turn) -> Result<bool, RpcError> {
    let c = db(&t.core)?;
    let Some((_, exec)) = current(&c, t)? else {
        return Ok(false);
    };
    Ok(!needs_review(&c, &exec)?)
}

// Host-only proof for this live turn. No raw inputs in the audit log. Missing
// proof (including a restart) cannot turn a failed operation into a success.
#[derive(Default)]
pub(in crate::native::chat) struct ReadEvidence(HashMap<i64, (String, String)>);

pub(super) fn remember_read(t: &Turn, seq: i64, name: &str, input: &Value) {
    let Some(response) = &t.response_id else { return };
    if matches!(name, "read_file" | "list_dir" | "glob_file" | "grep_file" | "read_image"
        | "read_video" | "read_audio" | "video_overview" | "read_video_frames" | "audio_overview" | "read_audio_section"
        | "music_overview" | "read_music_section" | "compare_music" | "music_notes" | "music_parts")
    {
        let key = digest(&json!([name, input]));
        t.read_evidence.lock().unwrap().0.insert(seq, (key, response.clone()));
    }
}

fn verified_calls(c: &Connection, t: &Turn, exec: &str) -> Result<bool, RpcError> {
    let evidence = t.read_evidence.lock().unwrap();
    let mut successes = HashMap::new();
    let mut finished = false;
    let mut stmt = c.prepare("SELECT a.seq,CASE WHEN a.decision='exempt' AND p.outcome='ok' THEN 'finished' ELSE a.decision END,a.tool
        FROM work_audit a LEFT JOIN work_proofs p ON p.audit=a.seq
        WHERE a.execution=? ORDER BY a.seq DESC")?;
    let mut rows = stmt.query([exec])?;
    while let Some(row) = rows.next()? {
        let proof = evidence.0.get(&row.get::<_, i64>(0)?);
        match row.get::<_, String>(1)?.as_str() {
            "finished" => {
                finished = true;
                if let Some((key, response)) = proof {
                    successes.entry(key).or_insert(response);
                }
            }
            "not_executed" | "exempt" => continue,
            "tool_error" if proof::auxiliary(&row.get::<_,String>(2)?) => continue,
            "tool_error" => {
                // Only an identical read in a later response counts. Siblings
                // can be admitted in either order, even for the same resource.
                let Some((key, response)) = proof else { return Ok(false) };
                if !successes.get(key).is_some_and(|later| *later != response) {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
    }
    Ok(finished)
}

// Only an explicit terminal reply has a delivery receipt. The caller owns
// the transaction inserting that reply: no intermediate successful state leaks.
pub(in crate::native::chat) fn settle(
    c: &Connection,
    t: &Turn,
    reply: &Reply,
    seq: i64,
) -> Result<Vec<Value>, RpcError> {
    let Some((id, exec)) = current(c, t)? else {
        return Ok(Vec::new());
    };
    let member = t.member().unwrap();
    if owner(c, &t.sid)?.as_deref() != Some(member) {
        return Err(invalid("execution_grant_expired"));
    }
    if needs_review(c, &exec)? || outstanding(c, &list(c, &t.sid, Some(&id), false)?)? {
        return Err(invalid("工作仍需核实或验收"));
    }
    let args = json!({"id":id});
    let mut records = Vec::new();
    let videos_ok = if c.table_exists(None, "video_jobs")? {
        c.query_row("SELECT NOT EXISTS(SELECT 1 FROM video_jobs WHERE sid=? AND json_extract(target,'$.execution')=?
            AND (status<>'ready' OR video IS NULL OR video NOT IN (SELECT value FROM json_each(?))))",
            params![t.sid,exec,json!(reply.attachments).to_string()], |r|r.get::<_,bool>(0))?
    } else {
        true
    };
    let images_ok: bool = c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM automatic_artifacts
        WHERE execution=? AND attachment NOT IN (SELECT value FROM json_each(?)))",
        params![exec, json!(reply.attachments).to_string()],
        |r| r.get(0),
    )?;
    let verified = videos_ok && images_ok && verified_calls(c, t, &exec)?
        && list(c, &t.sid, Some(&id), false)?["verification"]["ready"] == true;
    if !verified
        || reply.presentation["audience"] == "group"
        || reply.presentation["attention"].is_string()
    {
        let failed = update(
            c,
            &actor(t, &exec),
            member,
            Some(member),
            "fail",
            &json!({"id":id,"reason":"未核实本次工具结果或交付"}),
        )?;
        records.push(record(c, t, failed, "fail", Some(seq))?);
    } else {
        for action in ["submit", "confirm"] {
            let job = update(c, &actor(t, &exec), member, Some(member), action, &args)?;
            records.push(record(c, t, job, action, Some(seq))?);
        }
    }
    c.execute(
        "UPDATE automatic_work SET delivered=? WHERE execution=?",
        params![seq, exec],
    )?;
    Ok(records)
}
