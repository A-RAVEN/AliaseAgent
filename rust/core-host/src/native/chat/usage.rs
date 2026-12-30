//! One durable record per attempted gateway call. Neither the message body
//! nor provider credentials belong in this ledger.
use super::*;
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
pub(super) mod forecast;

pub(super) type EndpointKey = (String, i64, String, String, String);

static PROVEN_EXCLUSIVE_MESSAGES: OnceLock<Mutex<HashSet<EndpointKey>>> = OnceLock::new();

pub(super) fn prefix_hash(tools: &Value, system: &str) -> String {
    let mut h = Sha256::new();
    h.update(tools.to_string().as_bytes());
    h.update([0]);
    h.update(system.as_bytes());
    format!("{h:x}", h = h.finalize())
}

pub(super) fn endpoint_key(cfg: &model::Config, protocol: &str) -> Option<EndpointKey> {
    forecast::binding(&cfg.provider).map(|(pid, rev, base)| {
        (
            pid.to_owned(),
            rev,
            base.to_ascii_lowercase(),
            cfg.model.clone(),
            protocol.to_owned(),
        )
    })
}

pub(super) struct PrefixInput<'a> {
    pub system: &'a str,
    pub defs: &'a Value,
    pub closing: bool,
    pub reviews: u8,
}

pub(super) fn counts(raw: &Value) -> Value {
    let mut out = json!({});
    for path in [
        "/input_tokens",
        "/output_tokens",
        "/prompt_tokens",
        "/completion_tokens",
        "/cache_read_input_tokens",
        "/cache_creation_input_tokens",
        "/cache_creation/ephemeral_5m_input_tokens",
        "/cache_creation/ephemeral_1h_input_tokens",
        "/prompt_tokens_details/cached_tokens",
        "/prompt_cache_hit_tokens",
        "/prompt_cache_miss_tokens",
        "/input_tokens_details/cached_tokens",
    ] {
        if let Some(n) = raw.pointer(path) {
            out[&path[1..]] = if n.is_number() {
                n.clone()
            } else {
                Value::Null
            };
        }
    }
    out
}

pub(super) fn normalize(v: &Value) -> Result<(i64, &'static str), &'static str> {
    if v.as_object()
        .unwrap()
        .values()
        .any(|x| x.as_i64().is_none_or(|n| n < 0))
    {
        return Err("invalid_counter");
    }
    let get = |k: &str| v[k].as_i64();
    let input = get("input_tokens");
    let prompt = get("prompt_tokens");
    let read = get("cache_read_input_tokens");
    let write = get("cache_creation_input_tokens");
    let hit = get("prompt_cache_hit_tokens");
    let miss = get("prompt_cache_miss_tokens");
    let cached = get("prompt_tokens_details/cached_tokens");
    let cached_input = get("input_tokens_details/cached_tokens");
    let add = |a: i64, b: i64| a.checked_add(b).ok_or("counter_overflow");
    let short = get("cache_creation/ephemeral_5m_input_tokens");
    let long = get("cache_creation/ephemeral_1h_input_tokens");
    if short.is_some() || long.is_some() {
        let sum = add(short.unwrap_or(0), long.unwrap_or(0))?;
        if write.is_none_or(|w| sum > w || (short.is_some() && long.is_some() && sum != w)) {
            return Err("cache_breakdown_conflict");
        }
    }
    let (total, source) = match (input, read, write, prompt) {
        (Some(i), Some(r), Some(w), _) => (add(add(i, r)?, w)?, "messages.split.v1"),
        (_, None, None, Some(p)) => (p, "prompt.total.v1"),
        (Some(i), None, None, None) if cached_input.is_some() => (i, "input.total.v1"),
        _ => return Err("incomplete_usage"),
    };
    if prompt.is_some_and(|p| p != total)
        || (read.is_none() && input.is_some_and(|i| i != total))
        || [cached, cached_input, hit, miss]
            .into_iter()
            .flatten()
            .any(|n| n > total)
        || [read, cached, cached_input, hit]
            .into_iter()
            .flatten()
            .collect::<std::collections::HashSet<_>>()
            .len()
            > 1
        || read
            .or(cached)
            .or(cached_input)
            .or(hit)
            .zip(miss)
            .is_some_and(|(r, m)| r.checked_add(m) != Some(total))
        || get("completion_tokens")
            .zip(get("output_tokens"))
            .is_some_and(|(a, b)| a != b)
    {
        return Err("counter_conflict");
    }
    if total == 0 {
        return Err("empty_input");
    }
    Ok((total, source))
}

// A split is not self-authenticating on a forwarding endpoint. Verify it
// against an independently reported total from this same successful request,
// or prove mutual exclusion mathematically (`cache_read > 0 && input < cache_read`,
// plus in-process credential-bound continuity within a sane estimate band).
// Only allow-listed counters have reached this point.
pub(super) fn confirmed(fields: &Value) -> Result<(i64, &'static str), &'static str> {
    confirmed_for(fields, "messages", None, None)
}

pub(super) fn confirmed_for(
    fields: &Value,
    protocol: &str,
    key: Option<&EndpointKey>,
    local_estimate: Option<i64>,
) -> Result<(i64, &'static str), &'static str> {
    let (total, source) = normalize(fields)?;
    if source == "messages.split.v1" {
        if fields["prompt_tokens"].as_i64() == Some(total) {
            return Ok((total, "prompt.total.v1"));
        }
        if let (Some(hit), Some(miss)) = (
            fields["prompt_cache_hit_tokens"].as_i64(),
            fields["prompt_cache_miss_tokens"].as_i64(),
        ) {
            if hit.checked_add(miss) == Some(total) {
                return Ok((total, "prompt.hit_miss.v1"));
            }
        }
        if protocol == "messages" {
            let input = fields["input_tokens"].as_i64().unwrap_or(0);
            let read = fields["cache_read_input_tokens"].as_i64().unwrap_or(0);
            // Condition A: single-response mathematical proof of mutual exclusion.
            // If `input_tokens` already included cached tokens, `input_tokens >= cache_read_input_tokens`
            // would necessarily hold; `input < cache_read` proves disjointness with 100% certainty.
            if read > 0 && input < read {
                if let Some(k) = key {
                    PROVEN_EXCLUSIVE_MESSAGES
                        .get_or_init(|| Mutex::new(HashSet::new()))
                        .lock()
                        .unwrap()
                        .insert(k.clone());
                }
                return Ok((total, "messages.exclusive_proven.v1"));
            }
            // Condition B: same-process, same-credential binding already proven exclusive via
            // Condition A, guarded by a 0.25x..4.0x sanity band against local estimate.
            if let Some(k) = key
                && PROVEN_EXCLUSIVE_MESSAGES
                    .get_or_init(|| Mutex::new(HashSet::new()))
                    .lock()
                    .unwrap()
                    .contains(k)
                && let Some(est) = local_estimate.filter(|&e| e > 0)
            {
                let total_128 = i128::from(total);
                let est_128 = i128::from(est);
                if total_128 * 4 >= est_128 && total_128 <= est_128 * 4 {
                    return Ok((total, "messages.exclusive_proven.v1"));
                }
            }
        }
        return Err("unverified_split");
    }
    Ok((total, source))
}

pub(super) fn cache_metrics(fields: &Value, actual_total: Option<i64>) -> Value {
    let get = |k: &str| fields[k].as_i64().filter(|&n| n >= 0);
    let input = get("input_tokens");
    let prompt = get("prompt_tokens");
    let read_raw = get("cache_read_input_tokens");
    let hit = get("prompt_cache_hit_tokens");
    let miss = get("prompt_cache_miss_tokens");
    let cached = get("prompt_tokens_details/cached_tokens");
    let cached_input = get("input_tokens_details/cached_tokens");
    let creation = get("cache_creation_input_tokens");
    let cache_read = read_raw.or(hit).or(cached).or(cached_input);
    let has_cache_field = cache_read.is_some() || creation.is_some() || miss.is_some();

    if !has_cache_field {
        let uncached = actual_total.or(prompt).or(input);
        return json!({
            "uncachedInputTokens": uncached,
            "cacheReadInputTokens": Value::Null,
            "cacheCreationInputTokens": Value::Null,
            "cacheHitRatio": Value::Null,
        });
    }

    let read = cache_read.unwrap_or(0);
    let write = creation.unwrap_or(0);
    let messages_split = input.is_some() && read_raw.is_some() && creation.is_some();
    let (uncached, total_for_ratio) = if messages_split {
        let u = input.unwrap_or(0);
        let t = actual_total.unwrap_or_else(|| u.saturating_add(read).saturating_add(write));
        (Some(u), t)
    } else if let Some(p) = prompt {
        let u = miss.unwrap_or_else(|| p.saturating_sub(read));
        (Some(u), actual_total.unwrap_or(p))
    } else if let Some(i) = input {
        let u = i.saturating_sub(read);
        (Some(u), actual_total.unwrap_or(i))
    } else if let (Some(h), Some(m)) = (hit, miss) {
        let t = actual_total.unwrap_or_else(|| h.saturating_add(m));
        (Some(m), t)
    } else {
        let t = actual_total.unwrap_or_else(|| read.saturating_add(write));
        (None, t)
    };
    let ratio = if total_for_ratio > 0 {
        (read as f64 / total_for_ratio as f64).clamp(0.0, 1.0)
    } else {
        0.0
    };
    json!({
        "uncachedInputTokens": uncached,
        "cacheReadInputTokens": read,
        "cacheCreationInputTokens": creation,
        "cacheHitRatio": ratio,
    })
}

pub(super) struct Record {
    pub id: String,
    pub data: Value,
    pub main: bool,
    endpoint: Option<EndpointKey>,
    persisted: bool,
}
impl Record {
    pub fn begin(
        turn: &Turn,
        cfg: &model::Config,
        purpose: &str,
        budget: &Value,
        retry: Option<&str>,
    ) -> Result<Self, RpcError> {
        Self::begin_inner(turn, cfg, purpose, budget, retry, None)
    }

    pub fn begin_with_prefix(
        turn: &Turn,
        cfg: &model::Config,
        purpose: &str,
        budget: &Value,
        retry: Option<&str>,
        prefix: PrefixInput<'_>,
    ) -> Result<Self, RpcError> {
        Self::begin_inner(turn, cfg, purpose, budget, retry, Some(prefix))
    }

    fn begin_inner(
        turn: &Turn,
        cfg: &model::Config,
        purpose: &str,
        budget: &Value,
        retry: Option<&str>,
        prefix: Option<PrefixInput<'_>>,
    ) -> Result<Self, RpcError> {
        let id = new_id();
        let main = !matches!(
            purpose,
            "seam" | "l1" | "l2" | "summary_repair" | "video_analysis"
        );
        let config_hash = digest(&json!([
            cfg.model,
            cfg.window,
            cfg.thinking,
            cfg.effort,
            cfg.names,
            cfg.template_name,
            cfg.provider["base_url"],
            cfg.template["_mcpSources"]
        ]));
        let computed_prefix = prefix
            .as_ref()
            .map(|p| prefix_hash(p.defs, p.system))
            .or_else(|| budget["prefixHash"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let auth_key = match &prefix {
            Some(p) => json!([
                turn.mode(),
                turn.work_execution.is_some(),
                p.closing,
                p.reviews > 0
            ])
            .to_string(),
            None => json!([turn.mode(), turn.work_execution.is_some(), false, false]).to_string(),
        };
        let constrained =
            work::dispatch::pending(turn) || turn.dispatch.lock().unwrap().publish_disabled;
        let prompt_layers_hash = cfg.prompt_layers_hash.clone();
        let (prefix_changed, prefix_change_reason): (bool, Option<&'static str>) =
            if main && !computed_prefix.is_empty() {
                let prev_map = turn.state.previous.lock().unwrap();
                match prev_map.get(turn.member().unwrap_or("")) {
                    None => (false, Some("initial")),
                    Some(prev) if prev.prefix_hash.is_empty() => (false, Some("initial")),
                    Some(prev) if prev.prefix_hash == computed_prefix => (false, None),
                    Some(prev) if prev.config_hash != config_hash => (true, Some("config_changed")),
                    // Rule files and group fragments change between turns by
                    // design: this is not an unexpected prefix mutation.
                    Some(prev) if prev.prompt_layers_hash != prompt_layers_hash => {
                        (true, Some("prompt_layers_changed"))
                    }
                    Some(prev) if prev.auth_key != auth_key => {
                        (true, Some("auth_state_transition"))
                    }
                    Some(prev) if prev.constrained != constrained => {
                        (true, Some("dispatch_constraint"))
                    }
                    Some(_) => (true, Some("unexpected_mutation")),
                }
            } else {
                (false, None)
            };
        let mut data = json!({"historyVersion":1,"attemptId":id,"sessionId":turn.sid,"memberId":turn.member(),
          "runId":turn.run_id,"clientSendId":turn.task(),"purpose":purpose,"retryOf":retry,
          "startedAt":now_ms(),"model":cfg.model,"provider":cfg.template["provider"],
          "protocol":"messages","version":1,"window":cfg.window,"budget":budget,
          "configHash":config_hash,
          "promptLayersHash":prompt_layers_hash,
          "prefixHash": if computed_prefix.is_empty() { Value::Null } else { json!(computed_prefix) },
          "prefixChanged": prefix_changed,
          "prefixChangeReason": prefix_change_reason,
          "stage":"preflight","uploaded":false,"actualInputTokens":null,"reason":"pending"});
        if !main && !matches!(purpose, "seam" | "video_analysis") {
            let snapshot = cfg.compaction.as_ref().ok().and_then(Option::as_ref);
            data["summaryTemplate"] = json!({
                "consumer":cfg.template_name,
                "template":snapshot.map(|s|s.target.as_str()).filter(|t|!t.is_empty()).unwrap_or(&cfg.template_name),
                "version":snapshot.map_or("builtin",|s|s.version.as_str()),
                "route":snapshot.map(|s|&s.route)
            });
        }
        if main {
            turn.state.previous.lock().unwrap().insert(
                turn.member().unwrap_or("").into(),
                forecast::Previous {
                    id: id.clone(),
                    total: None,
                    comparable: false,
                    base: budget["localInputTokens"].as_i64().unwrap_or(0),
                    scope: budget["scope"].as_str().unwrap_or_default().into(),
                    length: budget["messageCount"].as_u64().unwrap_or_default() as usize,
                    hash: budget["messageHash"].as_str().unwrap_or_default().into(),
                    prefix_hash: computed_prefix,
                    config_hash,
                    prompt_layers_hash,
                    auth_key,
                    constrained,
                },
            );
        }
        db(&turn.core)?.execute("INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record) VALUES (?,?,?,?,?,'pending',?)",
          params![id,turn.sid,turn.member(),turn.task(),turn.run_id,data.to_string()]).map_err(|e|{
          eprintln!("[usage] phase=preflight attempt={id} run={} error={e}",turn.run_id);
          failed(format!("usage_preflight {id}: {e}"))
        })?;
        if main { *turn.active_attempt.lock().unwrap()=Some(id.clone()); }
        Ok(Self {
            id,
            data,
            main,
            endpoint: endpoint_key(cfg, "messages"),
            persisted: true,
        })
    }
    fn persist(&self, turn: &Turn, status: &str) -> bool {
        let res=db(&turn.core).and_then(|c|Ok(c.execute("UPDATE gateway_attempts SET status=?,record=? WHERE attempt_id=? AND status='pending'",params![status,self.data.to_string(),self.id])?));
        match res {
            Ok(1) => true,
            other => {
                eprintln!(
                    "[usage] phase={status} run={} attempt={} update={other:?}",
                    turn.run_id, self.id
                );
                false
            }
        }
    }
    pub fn ensure_saved(&self)->Result<(),RpcError>{
        if !self.persisted{return Err(failed("请求状态保存失败，已停止后续操作，请检查存储空间及历史记录"))}
        Ok(())
    }
    pub fn media_dispatch(&mut self, turn: &Turn, items: Vec<Value>) -> Result<(), RpcError> {
        self.data["videoDeliveries"] = json!(items);
        self.data["stage"] = json!("media_assembled");
        self.data["triggerSeq"] = turn.lease["triggerSeq"].clone();
        if !self.persist(turn, "pending") {
            return Err(failed("视频投递记录写入失败，未提交"));
        }
        Ok(())
    }
    pub fn uploaded(&mut self, turn: &Turn, sha: String, bytes: usize) {
        if let Some(items) = self
            .data
            .get_mut("videoDeliveries")
            .and_then(Value::as_array_mut)
        {
            for item in items {
                item["delivery"] = json!("uploaded");
            }
        }
        self.data["uploaded"] = json!(true);
        self.data["uploadedAt"] = json!(now_ms());
        self.data["bodySha256"] = json!(sha);
        self.data["bodyBytes"] = json!(bytes);
        self.data["stage"] = json!("uploaded");
        self.persisted &= self.persist(turn, "pending");
    }
    pub fn finish(&mut self, turn: &Turn, status: &str, raw: &Value) {
        let fields = counts(raw);
        let finished = now_ms();
        self.data["finishedAt"] = json!(finished);
        self.data["durationMs"] =
            json!((finished - self.data["startedAt"].as_i64().unwrap_or(finished)).max(0));
        let protocol = self.data["protocol"].as_str().unwrap_or("messages");
        let local_estimate = self.data["budget"]["localInputTokens"]
            .as_i64()
            .or_else(|| self.data["budget"]["inputTokens"].as_i64());
        self.data["reason"] = json!(if status != "completed" {
            status
        } else if self.data["uploaded"] != true {
            "upload_unconfirmed"
        } else {
            match confirmed_for(&fields, protocol, self.endpoint.as_ref(), local_estimate) {
                Ok((total, source)) => {
                    self.data["actualInputTokens"] = json!(total);
                    self.data["source"] = json!(source);
                    "confirmed"
                }
                Err(reason) => reason,
            }
        });
        self.data["counts"] = fields.clone();
        self.data["cacheMetrics"] =
            cache_metrics(&fields, self.data["actualInputTokens"].as_i64());
        self.persisted &= self.persist(turn,status);
        if !self.persisted || !self.main || self.data["uploaded"] != true {
            return;
        }
        if let Some(prev) = turn
            .state
            .previous
            .lock()
            .unwrap()
            .get_mut(turn.member().unwrap_or(""))
            && prev.id == self.id
        {
            if self.persisted {
                prev.total = self.data["actualInputTokens"].as_i64();
                prev.comparable = prev.total.is_some()
                    && forecast::text_only(&self.data["budget"])
                    && self.data["counts"]["cache_creation_input_tokens"]
                        .as_i64()
                        .is_none_or(|v| v == 0)
                    && self.data["retryOf"].is_null()
                    && matches!(self.data["purpose"].as_str(), Some("main" | "tool"));
            }
        }
        let updated = {
            let mut latest = turn.state.latest.lock().unwrap();
            let Some(snapshot) = latest.get_mut(turn.member().unwrap_or("")) else {
                return;
            };
            if snapshot["attemptId"] != self.id {
                return;
            }
            for k in [
                "actualInputTokens",
                "source",
                "reason",
                "cacheMetrics",
                "prefixHash",
                "prefixChanged",
                "prefixChangeReason",
            ] {
                snapshot["breakdown"][k] = self.data[k].clone();
            }
            snapshot.clone()
        };
        turn.event("context.snapshot", updated);
    }

    pub fn record_cache_anomaly(&mut self, turn: &Turn, anomaly: Value) {
        self.data["cacheAnomaly"] = anomaly.clone();
        let _ = db(&turn.core).and_then(|c| {
            Ok(c.execute(
                "UPDATE gateway_attempts SET record=json_set(record,'$.cacheAnomaly',json(?1)) WHERE attempt_id=?2",
                params![anomaly.to_string(), self.id],
            )?)
        });
        let updated = {
            let mut latest = turn.state.latest.lock().unwrap();
            if let Some(snapshot) = latest.get_mut(turn.member().unwrap_or(""))
                && snapshot["attemptId"] == self.id
            {
                snapshot["breakdown"]["cacheAnomaly"] = anomaly;
                Some(snapshot.clone())
            } else {
                None
            }
        };
        if let Some(snapshot) = updated {
            turn.event("context.snapshot", snapshot);
        }
    }
}

// Only display counters, never reconstruct a prompt after restart.
pub(in crate::native) fn last_usage(conn: &Connection, sid: &str, member: &str) -> RpcResult {
    let row = conn
        .query_row(
            "SELECT record,status FROM gateway_attempts
        WHERE session_id=? AND member_id=? AND json_extract(record,'$.uploaded')=1
        AND json_extract(record,'$.purpose') IN ('main','tool','correction')
        ORDER BY ordinal DESC LIMIT 1",
            params![sid, member],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((raw, status)) = row else {
        return Ok(Value::Null);
    };
    let v: Value = serde_json::from_str(&raw)?;
    let b = &v["budget"];
    Ok(
        json!({"attemptId":v["attemptId"],"uploadedAt":v["uploadedAt"],
        "level1Tokens":b["level1"],"level2Tokens":b["level2"],"rawTokens":b["raw"],"windowTokens":v["window"],
        "conversationTokens":b["messageTokens"].as_i64().unwrap_or(0)+b["imageTokens"].as_i64().unwrap_or(0),
        "fixedOverheadTokens":b["systemTokens"].as_i64().unwrap_or(0)+b["toolTokens"].as_i64().unwrap_or(0),
        "usedTokens":b["localInputTokens"].as_i64().or(b["inputTokens"].as_i64()),
        "calibrationSource":b["decision"],"estimatedInputTokens":b["inputTokens"],"calibrationTokens":b["adjustment"].as_i64().unwrap_or(0),
        "reservedOutputTokens":b["reservedOutputTokens"],"actualInputTokens":v["actualInputTokens"],
        "reason":if status=="interrupted"{json!("interrupted")}else{v["reason"].clone()},"source":v["source"],
        "cacheMetrics":v["cacheMetrics"],"prefixChanged":v["prefixChanged"],"prefixChangeReason":v["prefixChangeReason"],"cacheAnomaly":v["cacheAnomaly"]}),
    )
}

pub(super) fn list(core: &Core, p: &Value) -> RpcResult {
    let sid = required(p, "sessionId")?;
    let member = required(p, "memberId")?;
    let int = |k: &str, default: i64| match p.get(k) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_i64().ok_or_else(|| invalid(format!("invalid {k}"))),
    };
    let cursor = int("cursor", 0)?;
    let limit = int("limit", 20)?;
    if !(1..=100).contains(&limit) || cursor < 0 {
        return Err(invalid("invalid usage page"));
    }
    let conn = db(core)?;
    if !conn.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=? AND id=?)",params![sid,member],|r|r.get::<_,bool>(0))?{
        return Err(invalid("usage_scope_unavailable"))
    }
    let mut q=conn.prepare("SELECT ordinal,status,record FROM gateway_attempts
        WHERE session_id=?1 AND member_id=?2 AND ordinal>?3
        AND (?4 IS NULL OR client_send_id=?4) AND (?5 IS NULL OR run_id=?5) AND (?6 IS NULL OR attempt_id=?6)
        ORDER BY ordinal LIMIT ?7")?;
    let mut items = vec![];
    let mut cursor = cursor;
    let mut rows = q.query(params![
        sid,
        member,
        cursor,
        opt(p, "clientSendId")?,
        opt(p, "runId")?,
        opt(p, "attemptId")?,
        limit + 1
    ])?;
    while let Some(row) = rows.next()? {
        if items.len() == limit as usize {
            return Ok(json!({"attempts":items,"nextCursor":cursor}));
        }
        cursor = row.get(0)?;
        let status: String = row.get(1)?;
        let mut v: Value = serde_json::from_str(&row.get::<_, String>(2)?)?;
        v["ordinal"] = json!(cursor);
        v["status"] = json!(status);
        if v["compaction"]["outcome"] == "unsafe_tag" {
            let body: Option<String> = conn
                .query_row(
                    "SELECT json_extract(payload,'$.text') FROM compaction_parts
                 WHERE session_id=? AND member_id=? AND attempt_id=? AND fingerprint=?",
                    params![
                        sid,
                        member,
                        v["attemptId"].as_str(),
                        v["compaction"]["fingerprint"].as_str()
                    ],
                    |r| r.get(0),
                )
                .optional()?;
            v["compaction"]["firstMarkerKind"] =
                json!(body.as_deref().map(fold::first_marker_kind));
        }
        if status == "interrupted" {
            v["reason"] = json!("interrupted")
        }
        items.push(v)
    }
    Ok(
        json!({"attempts":items,"nextCursor":null,"reason":items.is_empty().then_some("no_records")}),
    )
}

#[test]
fn usage_counter_contract() {
    let a = |v: Value| normalize(&counts(&v)).map(|v| v.0);
    assert_eq!(
        a(
            json!({"input_tokens":5,"cache_read_input_tokens":7,"cache_creation_input_tokens":11,
        "cache_creation":{"ephemeral_5m_input_tokens":9,"ephemeral_1h_input_tokens":2}})
        ),
        Ok(23)
    );
    assert_eq!(
        a(json!({"prompt_tokens":23,"prompt_cache_hit_tokens":7,"prompt_cache_miss_tokens":16})),
        Ok(23)
    );
    for v in [
        json!({"input_tokens":35}),
        json!({}),
        json!({"input_tokens":-1,"prompt_tokens":1}),
        json!({"input_tokens":2,"prompt_tokens":4}),
        json!({"prompt_tokens":4,"prompt_cache_hit_tokens":5}),
        json!({"input_tokens":i64::MAX,"cache_read_input_tokens":1,"cache_creation_input_tokens":0}),
        json!({"prompt_tokens":0}),
        json!({"prompt_tokens":"21"}),
    ] {
        assert!(a(v).is_err());
    }
}

#[test]
fn usage_disjoint_needs_corroboration() {
    let mut raw =
        json!({"input_tokens":19,"cache_read_input_tokens":7,"cache_creation_input_tokens":3});
    assert_eq!(confirmed(&counts(&raw)), Err("unverified_split"));
    raw["prompt_tokens"] = json!(29);
    assert_eq!(confirmed(&counts(&raw)), Ok((29, "prompt.total.v1")));
    raw["prompt_tokens"] = json!(26);
    assert_eq!(confirmed(&counts(&raw)), Err("counter_conflict"));
    for conflict in [
        json!({"prompt_tokens":29,"prompt_tokens_details":{"cached_tokens":7},"prompt_cache_miss_tokens":1}),
        json!({"prompt_tokens":29,"input_tokens":22,"cache_read_input_tokens":7,"cache_creation_input_tokens":0,"prompt_cache_miss_tokens":1}),
    ] {
        assert_eq!(confirmed(&counts(&conflict)), Err("counter_conflict"));
    }
    raw.as_object_mut().unwrap().remove("prompt_tokens");
    raw["prompt_cache_hit_tokens"] = json!(7);
    raw["prompt_cache_miss_tokens"] = json!(22);
    assert_eq!(confirmed(&counts(&raw)), Ok((29, "prompt.hit_miss.v1")));
    raw["prompt_cache_hit_tokens"] = json!(6);
    assert_eq!(confirmed(&counts(&raw)), Err("counter_conflict"));
}

#[test]
fn stage_n_messages_exclusive_proven_and_non_caching_metrics() {
    let key_a: EndpointKey = (
        "prov-stage-n-a".into(),
        1,
        "http://127.0.0.1:3425".into(),
        "claude-sonnet-stage-n".into(),
        "messages".into(),
    );
    let key_cold: EndpointKey = (
        "prov-stage-n-cold".into(),
        1,
        "http://127.0.0.1:3425".into(),
        "claude-cold-stage-n".into(),
        "messages".into(),
    );

    // Cold-start first request with cache_read == 0 on unproven endpoint MUST stay unverified_split.
    let cold_fields = counts(&json!({
        "input_tokens": 5000,
        "cache_read_input_tokens": 0,
        "cache_creation_input_tokens": 0
    }));
    assert_eq!(
        confirmed_for(&cold_fields, "messages", Some(&key_cold), Some(4900)),
        Err("unverified_split")
    );

    // Condition A: input_tokens (184) < cache_read_input_tokens (222208) proves mutual exclusion.
    let hit_fields = counts(&json!({
        "input_tokens": 184,
        "cache_read_input_tokens": 222208,
        "cache_creation_input_tokens": 0
    }));
    assert_eq!(
        confirmed_for(&hit_fields, "messages", Some(&key_a), Some(200000)),
        Ok((222392, "messages.exclusive_proven.v1"))
    );
    let hit_metrics = cache_metrics(&hit_fields, Some(222392));
    assert_eq!(hit_metrics["uncachedInputTokens"], 184);
    assert_eq!(hit_metrics["cacheReadInputTokens"], 222208);
    assert_eq!(hit_metrics["cacheCreationInputTokens"], 0);
    assert!(hit_metrics["cacheHitRatio"].as_f64().unwrap() > 0.99);

    // Condition B: same credential/model/base_url binding with cache_read == 0 confirms within 0.25x..4.0x band.
    let follow_fields = counts(&json!({
        "input_tokens": 5000,
        "cache_read_input_tokens": 0,
        "cache_creation_input_tokens": 0
    }));
    assert_eq!(
        confirmed_for(&follow_fields, "messages", Some(&key_a), Some(4800)),
        Ok((5000, "messages.exclusive_proven.v1"))
    );
    // Outside 0.25x..4.0x sanity band stays unverified_split.
    assert_eq!(
        confirmed_for(&follow_fields, "messages", Some(&key_a), Some(500)),
        Err("unverified_split")
    );

    // Non-caching local model (no cache counter fields returned): cacheHitRatio MUST be null, NOT 0.0.
    let local_fields = counts(&json!({"input_tokens": 3000, "output_tokens": 120}));
    let local_metrics = cache_metrics(&local_fields, None);
    assert_eq!(local_metrics["uncachedInputTokens"], 3000);
    assert_eq!(local_metrics["cacheReadInputTokens"], Value::Null);
    assert_eq!(local_metrics["cacheCreationInputTokens"], Value::Null);
    assert_eq!(local_metrics["cacheHitRatio"], Value::Null);
}
