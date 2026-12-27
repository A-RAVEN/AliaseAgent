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
        return Err(failed("摘要原件校验失败，已保留现场，禁止重生成"));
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
    // A confirmed output-limit stop proves that this unit did not
    // finish. Only its smaller, unfinished child ranges may now proceed.
    if part.truncated {
        tx.execute(
            "UPDATE summary_inputs SET incomplete=1 WHERE attempt=?",
            [&part.id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn outcome(turn: &Turn, id: &str, status: &str) -> Result<(), RpcError> {
    let conn = db(&turn.core)?;
    history::Origin::turn(turn, id).put(&conn, "summary.validation", None, status.as_bytes())?;
    conn.execute("UPDATE gateway_attempts SET record=json_set(record,'$.compaction.outcome',?) WHERE attempt_id=? AND session_id=? AND member_id IS ?",
        params![status,id,turn.sid,turn.member()])?;
    Ok(())
}

pub(super) fn prior_references(turn: &Turn, rows: &[Value]) -> Result<Option<Vec<i64>>, RpcError> {
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let conn = db(&turn.core)?;
    let mut q=conn.prepare("SELECT b.data,b.codec,h.bytes,h.original_digest FROM summary_inputs i
      JOIN history_events h ON h.attempt_id=i.attempt AND h.owner=i.member AND h.session_id=i.session_id
      JOIN history_bytes b ON b.id=h.payload AND b.owner=h.owner AND b.session_id=h.session_id
      WHERE i.session_id=? AND i.member=? AND i.purpose='l1' AND i.source=? AND i.incomplete=0
      AND h.kind='summary.sources'")?;
    let mut result = q.query(params![
        turn.sid,
        turn.member().unwrap_or(""),
        first["id"].to_string()
    ])?;
    if let Some(r) = result.next()? {
        let bytes = history::decode(
            r.get(0)?,
            &r.get::<_, String>(1)?,
            r.get(2)?,
            &r.get::<_, String>(3)?,
        )?;
        let basis: Value = serde_json::from_slice(&bytes)?;
        if basis[0]
            == json!(
                rows.iter()
                    .map(|r| (&r["id"], &r["proof"]))
                    .collect::<Vec<_>>()
            )
        {
            return Ok(Some(serde_json::from_value(basis[1].clone())?));
        }
    }
    Ok(None)
}

fn reserve(
    turn: &Turn,
    purpose: &str,
    source: &Value,
    key: &str,
    id: &str,
) -> Result<(), RpcError> {
    if !matches!(purpose, "l1" | "l2" | "seam") {
        return Err(invalid("摘要层级无效"));
    }
    let mut conn = db(&turn.core)?;
    let tx = conn.transaction()?;
    turn.validate(&tx)?;
    let items = source[0]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| failed("摘要缺少来源"))?;
    let stable = digest(&json!([turn.sid, turn.member(), purpose, source]));
    let ceiling: Option<i64> = tx
        .query_row(
            "SELECT high FROM summary_legacy_ranges WHERE sid=? AND owner=? AND purpose=?",
            params![turn.sid, turn.member().unwrap_or(""), purpose],
            |r| r.get(0),
        )
        .optional()?;
    for item in items {
        let value = &item[0];
        if value.is_null() {
            return Err(failed("摘要缺少稳定来源编号"));
        }
        let member = turn.member().unwrap_or("");
        // Legacy published nodes may predate input reservations. Even
        // invalidated ranges must not be fed to a fresh model.
        if let Some(high) = ceiling {
            let covered = if purpose == "l2" {
                value.as_i64().is_none_or(|n| n <= high)
            } else {
                tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=? AND id=? AND seq<=?)",
                    params![turn.sid, value.as_str(), high],
                    |r| r.get(0),
                )?
            };
            if covered {
                return Err(failed("旧摘要缺少来源清单，已保留原文，禁止重生成"));
            }
        }
        let occupied: bool = if purpose != "l2" {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM summary_nodes n JOIN messages m ON m.session_id=n.session_id
                AND m.seq BETWEEN n.covered_min_seq AND n.covered_max_seq WHERE n.session_id=? AND n.member_id IS ?
                AND n.level=1 AND m.id=?)",params![turn.sid,turn.member(),value.as_str()],|r|r.get(0))?
        } else {
            tx.query_row("SELECT EXISTS(SELECT 1 FROM summary_nodes n JOIN summary_dependencies d ON d.node_id=n.id
                WHERE n.session_id=? AND n.member_id IS ? AND n.level=2 AND d.source_id=?)",
                params![turn.sid,turn.member(),value.as_i64()],|r|r.get(0))?
        };
        if occupied || tx.execute("INSERT OR IGNORE INTO summary_inputs(session_id,member,purpose,source,fingerprint,attempt,manifest) VALUES(?,?,?,?,?,?,?)",
          params![turn.sid,member,purpose,value.to_string(),key,id,stable])?!=1 {
            return Err(failed("已有摘要或生成结果尚未确认，保留原文，禁止重新摘要"))
        }
    }
    history::Origin::turn(turn, id).put(
        &tx,
        "summary.sources",
        None,
        &serde_json::to_vec(source)?,
    )?;
    tx.commit()?;
    Ok(())
}

// Caller owns the session/member generation lock. No DB lock spans the request.
// Incomplete outputs never enter the cache as text. Remember a truncation only
// as a decision to split. Transport uncertainty never releases ownership.
// Reuse an exact completed manifest before applying a new generator's input limit.
pub(super) fn completed(turn: &Turn, purpose: &str, source: &Value) -> Result<bool, RpcError> {
    let stable = digest(&json!([turn.sid, turn.member(), purpose, source]));
    Ok(db(&turn.core)?.query_row("SELECT EXISTS(SELECT 1 FROM summary_inputs i
       JOIN compaction_parts p ON p.fingerprint=i.fingerprint AND p.session_id=i.session_id AND coalesce(p.member_id,'')=i.member
       JOIN gateway_attempts a ON a.attempt_id=p.attempt_id AND a.status='completed'
       WHERE i.session_id=? AND i.member=? AND i.purpose=? AND i.manifest=? AND i.incomplete=0)",
       params![turn.sid,turn.member().unwrap_or(""),purpose,stable], |r|r.get(0))?)
}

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
    // Ordered leaf identity is independent of route and style.
    let stable = digest(&json!([turn.sid, turn.member(), purpose, source]));
    let prior: Option<(String, String)> = db(&turn.core)?
        .query_row(
            "SELECT fingerprint,attempt FROM summary_inputs
        WHERE session_id=? AND member=? AND purpose=? AND manifest=? ORDER BY rowid DESC LIMIT 1",
            params![turn.sid, turn.member().unwrap_or(""), purpose, stable],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((old, _)) = &prior
        && let Some(part) = load(turn, old)?
    {
        return Ok(part);
    }
    let parent = parent.or_else(|| prior.as_ref().map(|(_, attempt)| attempt.as_str()));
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
    if let Err(e) = reserve(turn, purpose, source, &key, &record.id) {
        record.finish(turn, "rejected", &Value::Null);
        return Err(e);
    }
    let output = match model::request(
        turn,
        cfg,
        system,
        messages,
        &json!([]),
        &mut record,
        validate_source,
    )
    .await
    {
        Ok(out) => out,
        Err(err) => {
            // A terminal HTTP rejection is explicit. Missing records, timeouts
            // and cancellations never release the claim. Stop on a second failure.
            if parent.is_none() {
                let conn = db(&turn.core)?;
                conn.execute("UPDATE summary_inputs SET incomplete=1 WHERE attempt=?1 AND
                  EXISTS(SELECT 1 FROM gateway_attempts WHERE attempt_id=?1 AND status='failed')
                  AND EXISTS(SELECT 1 FROM history_events h JOIN history_bytes b ON h.payload=b.id
                      WHERE h.session_id=?2 AND h.owner=?3 AND h.attempt_id=?1 AND h.kind='http.status' AND b.codec='plain'
                        AND CAST(b.data AS TEXT) IN ('400','401','403','404','413','415','422','429'))",
                    params![&record.id, &turn.sid, turn.member().unwrap_or("")])?;
            }
            return Err(err);
        }
    };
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

#[cfg(test)]
mod exclusivity {
    use super::*;
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    #[tokio::test]
    async fn ownership_survives_rebatching_and_unknown_outcomes() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        for purpose in ["l1", "l2"] {
            let t = work_turn(&core, &sid, "A");
            let key = |i| {
                if purpose == "l1" {
                    json!(format!("row-{i}"))
                } else {
                    json!(i)
                }
            };
            let source = |a, b| json!([[[key(a), "p"], [key(b), "p"]]]);
            reserve(&t, purpose, &source(3, 4), "before", "attempt-1").unwrap();
            assert!(reserve(&t, purpose, &source(2, 3), "changed", "attempt-2").is_err());
            reserve(&t, purpose, &source(1, 2), "after", "attempt-3").unwrap();
            assert!(reserve(&t, purpose, &source(4, 5), "changed", "attempt-4").is_err());
            t.finish();
            let b = work_turn(&core, &sid, "B");
            reserve(&b, purpose, &source(3, 4), "independent", "attempt-5").unwrap();
            b.finish();
        }
    }
}
