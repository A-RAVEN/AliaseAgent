use super::*;

// Work events already have a monotonically increasing sequence in the same
// transaction as the state change. A timestamp is not an opening identity.
pub(super) fn latest(
    c: &Connection,
    sid: &str,
    id: &str,
) -> Result<Option<(i64, Value)>, RpcError> {
    let row = c
        .query_row(
            "SELECT m.seq,m.content FROM messages m
        WHERE m.session_id=?1 AND m.visibility='work-event'
        AND m.seq >= coalesce((SELECT published_seq FROM group_work WHERE sid=?1 AND id=?2),0)
        AND json_extract(m.content,'$.workId')=?2 ORDER BY m.seq DESC LIMIT 1",
            params![sid, id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    Ok(row.map(|(seq, text)| (seq, parse(Some(text)))))
}

pub(super) fn check_opening(c: &Connection, a: &Actor<'_>, id: &str) -> Result<(), RpcError> {
    if let Some(through) = a.through
        && let Some((seq, event)) = latest(c, a.sid, id)?
        && event["action"] == "reopen"
        && seq > through
        && !(a.step.is_some()
            && a.step == event["stepId"].as_str()
            && a.member == event["actor"].as_str())
    {
        return Err(invalid("work_opening_changed"));
    }
    Ok(())
}

pub(in crate::native::chat) fn offers(turn: &Turn) -> Result<Vec<Value>, RpcError> {
    let c = db(&turn.core)?;
    let mut out = Vec::new();
    let mut jobs=c.prepare("SELECT id,published_seq FROM group_work WHERE sid=? AND request_id=? AND state='open' ORDER BY rowid")?;
    let mut members=c.prepare("SELECT m.id,coalesce(m.history_after_seq,-1),
        EXISTS(SELECT 1 FROM group_work w WHERE w.sid=m.group_session_id AND w.runner=m.id AND w.state IN ('active','stopping'))
        FROM group_members m WHERE m.group_session_id=? AND m.removed_at IS NULL")?;
    let roster = members
        .query_map([&turn.sid], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for item in jobs.query_map(params![turn.sid, turn.lease["requestId"].as_str()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?))
    })? {
        let (id, published) = item?;
        let Some((seq, event)) = latest(&c, &turn.sid, &id)? else {
            continue;
        };
        let mut unavailable = json!({});
        for (member, after, busy) in &roster {
            if published.unwrap_or(0) <= *after {
                unavailable[member] = json!("unavailable");
            } else if *busy {
                unavailable[member] = json!("busy");
            }
        }
        // A later owner pass must not silently invite the same person again.
        let previous = if event["action"] == "reopen" && event["stepId"] == turn.lease["stepId"] {
            event["previousRunner"].as_str()
        } else {
            None
        };
        let invited = event["invited"].as_str().filter(|_|matches!(event["action"].as_str(),Some("publish"|"reopen"))
            && event["stepId"]==turn.lease["stepId"] && event["actor"]==turn.lease["memberId"]);
        if let Some(id)=invited && !roster.iter().any(|(m,_,_)|m==id) {
            unavailable[id]=json!("unavailable");
        }
        out.push(json!({"id":id,"seq":seq,"previous":previous,"invited":invited,"unavailable":unavailable}));
    }
    Ok(out)
}

// Keep the supplemental material outside compressible history. The original
// cursor still owns the range, including any interleaved messages.
pub(in crate::native::chat) fn assignment(turn: &Turn) -> Result<String, RpcError> {
    let Some(mid) = turn.member() else {
        return Ok(String::new());
    };
    if ![
        "assignmentSeq",
        "assignmentSeqs",
        "offeredWork",
        "handoffResults",
    ]
    .iter()
    .any(|k| turn.lease.get(k).is_some())
    {
        return Ok(String::new());
    }
    let c = db(&turn.core)?;
    let mut body = String::new();
    let floor = turn.lease["visibilitySeq"].as_i64().unwrap_or_default();
    for seq in assignment_seqs(turn) {
        if seq <= floor {
            continue;
        }
        let text=c.query_row("SELECT m.content,m.attachments,g.name FROM messages m
            JOIN group_members r ON r.group_session_id=m.session_id AND r.id=?3 AND r.removed_at IS NULL
            JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
            WHERE m.session_id=?1 AND m.seq=?2 AND m.author=?4 AND m.visibility='public'
            AND m.seq>coalesce(r.history_after_seq,-1)",
            params![turn.sid,seq,mid,turn.lease["assignmentAuthor"].as_str()],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,String>(2)?))).optional()?;
        if let Some((text, links, name)) = text {
            body.push_str(&format!("\n群主{name}的本次说明：{text}"));
            for link in parse(links).as_array().into_iter().flatten() {
                if let Some(id) = link["id"].as_str() {
                    body.push_str(&format!(" [附件 {id}]"));
                }
            }
        }
    }
    for (id, opening) in turn.lease["offeredWork"].as_object().into_iter().flatten() {
        if let Some((seq, event)) = latest(&c, &turn.sid, id)?
            && Some(seq) == opening.as_i64()
            && accessible(&c, turn, mid, id)?
        {
            body.push_str(&format!("\n本次请你考虑接手 {id}，须先认领再执行。"));
            if let Some(previous) = event["previousRunner"].as_str() {
                body.push_str(&format!(
                    "上次由 {previous} 提交，交付记录 {}。",
                    event["submissionSeq"]
                ));
                if let Some(note) = event["reason"].as_str() {
                    body.push_str(&format!("修改意见：{note}"));
                }
            }
        }
    }
    for result in turn.lease["handoffResults"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(id) = result["workId"].as_str()
            && accessible(&c, turn, mid, id)?
        {
            let label = match result["outcome"].as_str() {
                Some("busy") => "正在执行其他工作",
                Some("owner") => "上次由你提交，可重新认领",
                Some("unavailable") => "当前无法接手",
                Some("claim_rejected") => "认领被拒",
                Some("failed" | "correction") => "执行步骤失败",
                Some("passed") => "跳过，未认领",
                _ => "本轮未接手",
            };
            body.push_str(&format!(
                "\n工作 {id} 仍待接手，{}（{}）。请改派给其他人、自领或明确结清。",
                result["memberId"], label
            ));
        }
    }
    Ok(body)
}

fn accessible(c: &Connection, turn: &Turn, mid: &str, id: &str) -> Result<bool, RpcError> {
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM group_work w JOIN group_members m ON m.group_session_id=w.sid
        WHERE w.sid=? AND w.id=? AND w.request_id=? AND w.state='open' AND m.id=? AND m.removed_at IS NULL
        AND coalesce(w.published_seq,0)>coalesce(m.history_after_seq,-1))",
        params![turn.sid,id,turn.lease["requestId"].as_str(),mid],|r|r.get(0))?)
}

pub(in crate::native::chat) fn assignment_seqs(turn: &Turn) -> BTreeSet<i64> {
    turn.lease["assignmentSeq"]
        .as_i64()
        .into_iter()
        .chain(
            turn.lease["assignmentSeqs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64),
        )
        .collect()
}
