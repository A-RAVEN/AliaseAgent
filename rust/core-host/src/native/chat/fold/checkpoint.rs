//! Private, content-addressed intermediate output. Only the normal publish
//! transaction may turn a collection of these into a visible summary.
use super::*;

pub(super) struct Part {
    pub id: String,
    pub text: String,
    pub cost: i64,
    pub truncated: bool,
}

pub(super) fn key(
    turn: &Turn,
    cfg: &Config,
    purpose: &str,
    source: &Value,
    system: &str,
    messages: &[Value],
) -> String {
    let mut basis = json!([
        3,
        turn.sid,
        turn.member(),
        purpose,
        cfg.template_name,
        cfg.template["provider"],
        cfg.provider["base_url"],
        cfg.model,
        cfg.window,
        source,
        system,
        messages
    ]);
    if purpose != "seam"
        && let Ok(Some(s)) = &cfg.compaction
    {
        basis
            .as_array_mut()
            .unwrap()
            .push(json!([s.target, s.version]));
    }
    digest(&basis)
}

fn load(turn: &Turn, key: &str) -> Result<Option<Part>, RpcError> {
    let db = db(&turn.core)?;
    turn.validate(&db)?;
    let row = db
        .query_row(
            "SELECT p.attempt_id,p.payload,p.checksum FROM compaction_parts p
        JOIN gateway_attempts a ON a.attempt_id=p.attempt_id
        WHERE p.fingerprint=? AND p.session_id=? AND p.member_id IS ?
        AND a.session_id=p.session_id AND a.member_id IS p.member_id AND a.status='completed'",
            params![key, turn.sid, turn.member()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((id, raw, checksum)) = row else {
        return Ok(None);
    };
    if checksum != digest(&json!([key, id, raw])) {
        eprintln!("[compaction] phase=checkpoint_corrupt attempt={id}");
        db.execute("DELETE FROM compaction_parts WHERE fingerprint=?", [key])?;
        return Ok(None);
    }
    let payload: Value = serde_json::from_str(&raw)?;
    db.execute(
        "UPDATE gateway_attempts SET record=json_set(record,
      '$.compaction.reuseCount',coalesce(json_extract(record,'$.compaction.reuseCount'),0)+1,
      '$.compaction.lastReuseRunId',?,'$.compaction.lastReuseAt',?) WHERE attempt_id=?",
        params![turn.run_id, now_ms(), id],
    )?;
    Ok(Some(Part {
        id,
        text: payload["text"].as_str().unwrap_or_default().into(),
        cost: payload["cost"].as_i64().unwrap_or_default(),
        truncated: payload["truncated"] == true,
    }))
}

fn save(turn: &Turn, key: &str, part: &Part) -> Result<(), RpcError> {
    let payload = json!({"text":part.text,"cost":part.cost,"truncated":part.truncated}).to_string();
    let checksum = digest(&json!([key, part.id, payload]));
    let mut db = db(&turn.core)?;
    let tx = db.transaction()?;
    turn.validate(&tx)?;
    if tx.execute("UPDATE gateway_attempts SET record=json_set(record,'$.compaction',json(?))
         WHERE attempt_id=? AND status='completed' AND session_id=? AND member_id IS ?",
         params![json!({"fingerprint":key,"reuseCount":0,"outcome":if part.truncated{"truncated"}else{"received"}}).to_string(),part.id,turn.sid,turn.member()])?!=1 {
        return Err(failed("missing_completed_compaction_attempt"))
    }
    tx.execute("INSERT INTO compaction_parts(fingerprint,session_id,member_id,attempt_id,payload,checksum) VALUES (?,?,?,?,?,?)",
        params![key,turn.sid,turn.member(),part.id,payload,checksum])?;
    tx.commit()?;
    Ok(())
}

pub(super) fn outcome(turn: &Turn, id: &str, status: &str) -> Result<(), RpcError> {
    db(&turn.core)?.execute("UPDATE gateway_attempts SET record=json_set(record,'$.compaction.outcome',?) WHERE attempt_id=? AND session_id=? AND member_id IS ?",
        params![status,id,turn.sid,turn.member()])?;
    Ok(())
}

// Caller owns the session/member generation lock. No DB lock spans the request.
// Incomplete outputs never enter the cache as text. Remember a truncation only
// as a decision to split; transient transport errors are retryable.
pub(super) async fn request(
    turn: &Turn,
    cfg: &Config,
    purpose: &str,
    source: &Value,
    system: &str,
    messages: &[Value],
    parent: Option<&str>,
    validate_source: impl FnOnce() -> Result<(), RpcError>,
) -> Result<Part, RpcError> {
    let key = key(turn, cfg, purpose, source, system, messages);
    if let Some(part) = load(turn, &key)? {
        return Ok(part);
    }
    let mut cost = budget(cfg, system, messages, &json!([]), "summary", 0)?;
    cfg.resolve_output(&mut cost, true);
    cost["compactionKey"] = json!(key);
    let mut record = usage::Record::begin(turn, cfg, purpose, &cost, parent)?;
    if purpose != "seam"
        && let Err(e) = summaries::verify_route(turn, cfg)
    {
        record.data["stage"] = json!("target_changed");
        record.finish(turn, "rejected", &Value::Null);
        return Err(e);
    }
    if cost["fits"] != true {
        record.finish(turn, "rejected", &Value::Null);
        return Err(failed("compaction_capacity_exceeded"));
    }
    let output = model::request(turn, cfg, system, messages, &json!([]), &mut record, validate_source).await?;
    if !output.calls.is_empty() {
        outcome(turn, &record.id, "forbidden_tool")?;
        return Err(failed("forbidden_summary_tool"));
    }
    let truncated = crate::execution::truncated(&output.reason);
    if !truncated && output.reason != "end_turn" {
        outcome(turn, &record.id, "incomplete")?;
        return Err(failed("incomplete_summary"));
    }
    let text = if truncated {
        String::new()
    } else {
        output.reply.text.trim().to_owned()
    };
    let part = Part {
        id: record.id,
        text,
        cost: output.reply.output,
        truncated,
    };
    save(turn, &key, &part).map_err(|e| {
        eprintln!(
            "[compaction] phase=checkpoint_save attempt={} error={}",
            part.id, e.message
        );
        e
    })?;
    Ok(part)
}
