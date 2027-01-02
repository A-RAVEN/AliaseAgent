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

/// Release `summary_inputs` held by a confirmed HTTP `400/413/422` `overflow` attempt
/// (never releases timeouts, cancellations, or completed checkpoints).
pub(super) fn release_overflow_attempt(turn: &Turn, attempt_id: &str) -> Result<bool, RpcError> {
    let conn = db(&turn.core)?;
    let changed = conn.execute(
        "UPDATE summary_inputs SET incomplete=1 WHERE attempt=?1 AND
         EXISTS(SELECT 1 FROM gateway_attempts WHERE attempt_id=?1 AND status='overflow')
         AND NOT EXISTS(SELECT 1 FROM compaction_parts WHERE attempt_id=?1)
         AND EXISTS(SELECT 1 FROM history_events h JOIN history_bytes b ON h.payload=b.id
             WHERE h.session_id=?2 AND h.owner=?3 AND h.attempt_id=?1 AND h.kind='http.status' AND b.codec='plain'
               AND CAST(b.data AS TEXT) IN ('400','413','422'))",
        params![attempt_id, &turn.sid, turn.member().unwrap_or("")],
    )?;
    Ok(changed > 0)
}

/// Count how many `overflow` attempts have already claimed any source row in `basis`
/// for this `(session, member, purpose)` — used to allow a single recovery on an
/// indivisible unit while locking it on a second failure to prevent infinite retry loops.
pub(super) fn overflow_attempt_count(
    turn: &Turn,
    purpose: &str,
    basis: &Value,
) -> Result<i64, RpcError> {
    let sources: Vec<String> = basis[0]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.get(0))
        .filter(|v| !v.is_null())
        .map(Value::to_string)
        .collect();
    if sources.is_empty() {
        return Ok(0);
    }
    let conn = db(&turn.core)?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT si.attempt)
         FROM summary_inputs si
         JOIN gateway_attempts g ON g.attempt_id = si.attempt
         WHERE si.session_id=?1 AND si.member=?2 AND si.purpose=?3
           AND g.status='overflow'
           AND si.source IN (SELECT value FROM json_each(?4))",
        params![
            &turn.sid,
            turn.member().unwrap_or(""),
            purpose,
            json!(sources).to_string()
        ],
        |r| r.get(0),
    )?;
    Ok(count)
}

pub(super) fn publish_error(turn: &Turn, ids: &[String], message: &str) {
    let Ok(conn) = db(&turn.core) else {
        return;
    };
    for id in ids {
        let _ = conn.execute(
            "UPDATE gateway_attempts SET record=json_set(record,'$.compaction.publishError',?1)
             WHERE attempt_id=?2 AND session_id=?3 AND member_id IS ?4",
            params![message, id, turn.sid, turn.member()],
        );
    }
}

/// Checks whether a previously reserved L1 batch still has a valid, publishable
/// local checkpoint (so transient publish failures keep 0-token local reuse),
/// while permanently unpublishable/orphaned/terminal-rejected reservations are
/// skipped during planning without relaxing Stage A `summary_inputs` exclusivity.
pub(super) fn can_publish_reserved(
    turn: &Turn,
    purpose: &str,
    rows: &[Value],
) -> Result<bool, RpcError> {
    if rows.is_empty() {
        return Ok(false);
    }
    let conn = db(&turn.core)?;
    let member = turn.member().unwrap_or("");
    let mut attempt_id: Option<String> = None;
    let mut fingerprint: Option<String> = None;
    for row in rows {
        let source = row["id"].to_string();
        let entry: Option<(String, String)> = conn
            .query_row(
                "SELECT attempt, fingerprint FROM summary_inputs
                 WHERE session_id=?1 AND member=?2 AND purpose=?3 AND source=?4 AND incomplete=0",
                params![turn.sid, member, purpose, source],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((att, fp)) = entry else {
            return Ok(false);
        };
        if let Some(ref prev_att) = attempt_id {
            if prev_att != &att || fingerprint.as_deref() != Some(fp.as_str()) {
                return Ok(false);
            }
        } else {
            attempt_id = Some(att);
            fingerprint = Some(fp);
        }
    }
    let (Some(att), Some(fp)) = (attempt_id, fingerprint) else {
        return Ok(false);
    };
    let reserved_count: i64 = conn.query_row(
        "SELECT count(*) FROM summary_inputs
         WHERE session_id=?1 AND member=?2 AND purpose=?3 AND attempt=?4 AND incomplete=0",
        params![turn.sid, member, purpose, att],
        |r| r.get(0),
    )?;
    if reserved_count as usize != rows.len() {
        return Ok(false);
    }
    let status_and_outcome: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT a.status, json_extract(a.record,'$.compaction.outcome')
             FROM compaction_parts p
             JOIN gateway_attempts a ON a.attempt_id=p.attempt_id
             WHERE p.fingerprint=?1 AND p.session_id=?2 AND p.member_id IS ?3
               AND p.attempt_id=?4 AND a.session_id=p.session_id AND a.member_id IS p.member_id",
            params![fp, turn.sid, turn.member(), att],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((status, outcome)) = status_and_outcome else {
        return Ok(false);
    };
    if status != "completed" {
        return Ok(false);
    }
    Ok(!matches!(
        outcome.as_deref(),
        Some(
            "unsafe_tag"
                | "invalid_identity"
                | "empty"
                | "forbidden_tool"
                | "no_gain"
                | "repair_failed"
                | "incomplete"
        )
    ))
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
    validate_source: impl Fn() -> Result<(), RpcError>,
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
    let mut active_parent: Option<String> = parent
        .map(str::to_owned)
        .or_else(|| prior.as_ref().map(|(_, attempt)| attempt.clone()));
    let mut retried = false;
    let (record, output) = loop {
        let mut cost = budget(cfg, system, messages, &json!([]), "summary", 0)?;
        cfg.resolve_output(&mut cost, true);
        let omitted_output_limit = cost["requestedMaxTokens"].is_null();
        cost["compactionKey"] = json!(key);
        let mut record = usage::Record::begin(turn, cfg, purpose, &cost, active_parent.as_deref())?;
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
        match model::request(
            turn,
            cfg,
            system,
            messages,
            &json!([]),
            &mut record,
            &validate_source,
        )
        .await
        {
            Ok(out) => break (record, out),
            Err(err) => {
                if !retried && omitted_output_limit {
                    let conn = db(&turn.core)?;
                    let owner = turn.member().unwrap_or("");
                    let (http_status, raw_response) =
                        model::attempt_http_response(&conn, &turn.sid, owner, &record.id);
                    if model::should_retry_summary_with_output_limit(
                        http_status,
                        raw_response.as_deref(),
                        &err.message,
                    ) {
                        model::remember_summary_output_limit(&cfg.provider, &cfg.model);
                        let mut probe = budget(cfg, system, messages, &json!([]), "summary", 0)?;
                        cfg.resolve_output(&mut probe, true);
                        if probe["requestedMaxTokens"].is_number() {
                            // Release only this initial omitted-max_tokens attempt so the
                            // chained fallback retry can run even if an earlier prior row existed.
                            conn.execute(
                                "UPDATE summary_inputs SET incomplete=1 WHERE attempt=?1 AND
                                 EXISTS(SELECT 1 FROM gateway_attempts WHERE attempt_id=?1 AND status='failed')",
                                params![&record.id],
                            )?;
                            active_parent = Some(record.id);
                            retried = true;
                            continue;
                        }
                    }
                }
                // A terminal HTTP rejection is explicit. Missing records, timeouts
                // and cancellations never release the claim. Stop on a second failure.
                // For `overflow`, defer parent claim release to `summaries.rs` so multi-row
                // batches only release after `split_at_safe_boundary()` confirms strictly smaller
                // legal sub-slices (indivisible units lock on their second overflow).
                let is_overflow = {
                    let conn = db(&turn.core)?;
                    let status: Option<String> = conn
                        .query_row(
                            "SELECT status FROM gateway_attempts WHERE attempt_id=?1",
                            params![&record.id],
                            |r| r.get(0),
                        )
                        .optional()?;
                    status.as_deref() == Some("overflow")
                };
                if is_overflow {
                    return Err(err.with_data(json!({
                        "overflowAttemptId": record.id,
                        "firstAttempt": active_parent.is_none()
                    })));
                }
                if active_parent.is_none() {
                    let conn = db(&turn.core)?;
                    conn.execute("UPDATE summary_inputs SET incomplete=1 WHERE attempt=?1 AND
                      EXISTS(SELECT 1 FROM gateway_attempts WHERE attempt_id=?1 AND status='failed')
                      AND EXISTS(SELECT 1 FROM history_events h JOIN history_bytes b ON h.payload=b.id
                          WHERE h.session_id=?2 AND h.owner=?3 AND h.attempt_id=?1 AND h.kind='http.status' AND b.codec='plain'
                            AND CAST(b.data AS TEXT) IN ('400','401','402','403','404','413','415','422','429'))",
                        params![&record.id, &turn.sid, turn.member().unwrap_or("")])?;
                }
                return Err(err);
            }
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

    #[tokio::test]
    async fn can_publish_reserved_distinguishes_reusable_checkpoint_from_orphaned_or_rejected() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let t = work_turn(&core, &sid, "A");
        let rows = [json!({"id": "row-10"}), json!({"id": "row-11"})];
        let source = json!([[["row-10", "p1"], ["row-11", "p2"]]]);

        // 1) Orphaned reservation (no compaction_parts row): MUST return false.
        reserve(&t, "l1", &source, "fp-orphan", "att-orphan").unwrap();
        assert!(!can_publish_reserved(&t, "l1", &rows).unwrap());

        // 2) Valid completed checkpoint (transient publish failure): MUST return true for exact slice, false for partial slice.
        let rows_ok = [json!({"id": "row-20"}), json!({"id": "row-21"})];
        let source_ok = json!([[["row-20", "p1"], ["row-21", "p2"]]]);
        reserve(&t, "l1", &source_ok, "fp-ok", "att-ok").unwrap();
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
                 VALUES('att-ok',?1,'A','cs','run','completed',?2)",
                params![sid, json!({"purpose":"l1","compaction":{"outcome":"validated","publishError":"transient"}}).to_string()],
            )
            .unwrap();
            let payload = json!({"text":"valid summary","cost":10,"truncated":false}).to_string();
            let checksum = digest(&json!(["fp-ok", "att-ok", payload]));
            conn.execute(
                "INSERT INTO compaction_parts(fingerprint,session_id,member_id,attempt_id,payload,checksum)
                 VALUES('fp-ok',?1,'A','att-ok',?2,?3)",
                params![sid, payload, checksum],
            )
            .unwrap();
        }
        assert!(can_publish_reserved(&t, "l1", &rows_ok).unwrap());
        assert!(!can_publish_reserved(&t, "l1", &rows_ok[..1]).unwrap());

        // 3) Terminal rejected checkpoint (unsafe_tag): MUST return false.
        {
            let conn = db(&core).unwrap();
            conn.execute(
                "UPDATE gateway_attempts SET record=json_set(record,'$.compaction.outcome','unsafe_tag') WHERE attempt_id='att-ok'",
                [],
            )
            .unwrap();
        }
        assert!(!can_publish_reserved(&t, "l1", &rows_ok).unwrap());
        t.finish();
    }

    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn proxied_summary_retries_once_with_dynamic_max_tokens_and_caches() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let sidecar_dll = PathBuf::from(
            std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
                .expect("set ALIASAGENT_TEST_GATEWAY_DLL to sidecar.dll"),
        );
        assert!(sidecar_dll.is_file(), "sidecar.dll missing: {}", sidecar_dll.display());

        // Start a strict Anthropic proxy mock (rejects omitted max_tokens with Kimi-like 400)
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let seen_max_tokens = Arc::new(std::sync::Mutex::new(Vec::<Option<i64>>::new()));
        let hits_bg = hits.clone();
        let seen_bg = seen_max_tokens.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { break };
                let hits_c = hits_bg.clone();
                let seen_c = seen_bg.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    let mut content_len = 0usize;
                    let mut header_end = None;
                    loop {
                        let Ok(n) = sock.read(&mut tmp).await else { return };
                        if n == 0 { break; }
                        buf.extend_from_slice(&tmp[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                            let headers = String::from_utf8_lossy(&buf[..pos]);
                            for line in headers.lines() {
                                if let Some(rest) = line.strip_prefix("Content-Length:")
                                    .or_else(|| line.strip_prefix("content-length:"))
                                {
                                    content_len = rest.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                        if let Some(end) = header_end && buf.len() >= end + content_len {
                            break;
                        }
                    }
                    let body = header_end
                        .map(|end| &buf[end..buf.len().min(end + content_len)])
                        .unwrap_or(&[]);
                    let parsed: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
                    let mt = parsed.get("max_tokens").and_then(Value::as_i64);
                    hits_c.fetch_add(1, Ordering::SeqCst);
                    seen_c.lock().unwrap().push(mt);

                    if parsed["model"] == "auth-fail-model" {
                        let err_body = r#"{"type":"error","error":{"type":"authentication_error","message":"bad key"}}"#;
                        let resp = format!(
                            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            err_body.len(),
                            err_body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    if mt.is_none() {
                        let err_body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Kimi Code: Invalid request Error"}}"#;
                        let resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            err_body.len(),
                            err_body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }
                    let sse = concat!(
                        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":100}}}\n\n",
                        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"简洁摘要\"}}\n\n",
                        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":8}}\n\n",
                        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let root = Scratch::new();
        let mut core = fixture::core(&root.0);
        core.sidecar = sidecar_dll;
        let base_url = format!("http://{addr}");
        let mut settings = store::load_config(&core).unwrap();
        settings["providers"]["local"] = json!({
            "api_key": "test-key",
            "base_url": base_url,
            "models": [
                {"id": "kimi/kimi-for-coding-highspeed", "context_window": 262144, "max_output_tokens": 32768},
                {"id": "auth-fail-model", "context_window": 262144, "max_output_tokens": 32768}
            ]
        });
        settings["agent_types"]["general"]["provider"] = json!("local");
        settings["agent_types"]["general"]["model"] = json!("kimi/kimi-for-coding-highspeed");
        settings["agent_types"]["general"]["max_context_tokens"] = json!(262144);
        std::fs::write(&core.config, settings.to_string()).unwrap();
        *core.config_guard.lock().unwrap() = None;

        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let cfg = Config::load(&core, &sid, Some("A")).unwrap();
        let msgs = [json!({"role": "user", "content": "请总结这段对话"})];

        // 1st summary: omits max_tokens -> HTTP 400 -> learns & retries once with dynamic 32768 -> OK
        let part1 = request(&turn, &cfg, "l1", &json!([[["r1", "p1"]]]), "sys", &msgs, None, || Ok(()))
            .await
            .expect("first summary should recover via dynamic max_tokens fallback");
        assert_eq!(part1.text, "简洁摘要");
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(*seen_max_tokens.lock().unwrap(), vec![None, Some(32768)]);

        // Both attempts must remain in lossless gateway_attempts (1 failed + 1 succeeded)
        let attempt_statuses: Vec<String> = {
            let conn = db(&core).unwrap();
            let mut stmt = conn
                .prepare("SELECT status FROM gateway_attempts WHERE session_id=? ORDER BY rowid ASC")
                .unwrap();
            stmt.query_map(params![&sid], |r| r.get::<_, String>(0))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(attempt_statuses, vec!["failed", "completed"]);

        // 2nd summary (new source, same proxy+model): sends dynamic 32768 on 1st attempt (no 400!)
        let part2 = request(&turn, &cfg, "l1", &json!([[["r2", "p2"]]]), "sys", &msgs, None, || Ok(()))
            .await
            .expect("second summary should succeed on first attempt using cached requirement");
        assert_eq!(part2.text, "简洁摘要");
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(*seen_max_tokens.lock().unwrap(), vec![None, Some(32768), Some(32768)]);

        // 3rd summary against HTTP 401 model: MUST fail immediately with 0 retries & not learn
        let mut bad_cfg = cfg.clone();
        bad_cfg.model = "auth-fail-model".into();
        let err = request(&turn, &bad_cfg, "l1", &json!([[["r3", "p3"]]]), "sys", &msgs, None, || Ok(()))
            .await;
        assert!(err.is_err());
        assert_eq!(hits.load(Ordering::SeqCst), 4);
        assert!(!model::summary_output_limit_required(&bad_cfg.provider, "auth-fail-model"));

        turn.finish();
        server.abort();
    }
}
