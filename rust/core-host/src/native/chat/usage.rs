//! One durable record per attempted gateway call. Neither the message body
//! nor provider credentials belong in this ledger.
use super::*;
pub(super) mod forecast;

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
// against an independently reported total from this same successful request.
// Only allow-listed counters have reached this point.
pub(super) fn confirmed(fields: &Value) -> Result<(i64, &'static str), &'static str> {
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
        return Err("unverified_split");
    }
    Ok((total, source))
}

pub(super) struct Record {
    pub id: String,
    pub data: Value,
    pub main: bool,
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
        let id = new_id();
        let main = !matches!(
            purpose,
            "seam" | "l1" | "l2" | "summary_repair" | "video_analysis"
        );
        let mut data = json!({"historyVersion":1,"attemptId":id,"sessionId":turn.sid,"memberId":turn.member(),
          "runId":turn.run_id,"clientSendId":turn.task(),"purpose":purpose,"retryOf":retry,
          "startedAt":now_ms(),"model":cfg.model,"provider":cfg.template["provider"],
          "protocol":"messages","version":1,"window":cfg.window,"budget":budget,
          "configHash":digest(&json!([cfg.model,cfg.window,cfg.thinking,cfg.effort,cfg.names,cfg.template_name,cfg.provider["base_url"]])),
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
        self.data["reason"] = json!(if status != "completed" {
            status
        } else if self.data["uploaded"] != true {
            "upload_unconfirmed"
        } else {
            match confirmed(&fields) {
                Ok((total, source)) => {
                    self.data["actualInputTokens"] = json!(total);
                    self.data["source"] = json!(source);
                    "confirmed"
                }
                Err(reason) => reason,
            }
        });
        self.data["counts"] = fields;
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
            for k in ["actualInputTokens", "source", "reason"] {
                snapshot["breakdown"][k] = self.data[k].clone();
            }
            snapshot.clone()
        };
        turn.event("context.snapshot", updated);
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
        "reason":if status=="interrupted"{json!("interrupted")}else{v["reason"].clone()},"source":v["source"]}),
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
