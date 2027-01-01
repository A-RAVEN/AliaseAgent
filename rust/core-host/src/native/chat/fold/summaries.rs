use super::*;

const GROUP_ATTRIBUTION: &str = concat!(
    "这次摘要来自一个群聊组的成员视角：",
    "被折叠的文本里以「某某 说：」开头的内容是**其他成员**的发言，",
    "摘要时必须原样保留「某某 说：」这种归属，不得把它们改写成第一人称。"
);

pub(super) fn shape(rows: &[Value]) -> Vec<Value> {
    rows.iter().map(|row|json!({"seq":row["seq"],"raw":0,"role":row["role"],"tools":row["toolCalls"].is_array()})).collect()
}

#[tokio::test]
async fn member_summary_preserves_other_speakers_without_public_reply_rules() {
    let fixture = crate::native::chat::tests::SingleDisplay::new().await;
    let mut turn = fixture.turn.clone();
    let mut cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
    let source = [json!({"role":"user","content":"乙 说：我负责交付","attachmentAuthor":"b"})];
    assert!(
        !batch(&turn, &cfg, &source, &[], 1)
            .unwrap()
            .system
            .contains(GROUP_ATTRIBUTION)
    );
    turn.lease = json!({"memberId":"a"});
    cfg.members.push(group::Member {
        id: "a".into(),
        name: "甲".into(),
        revision: "1".into(),
        template_name: "general".into(),
        overrides_json: None,
        peer_notes: None,
    });
    let input = batch(&turn, &cfg, &source, &[], 1).unwrap();
    assert!(input.system.ends_with(GROUP_ATTRIBUTION));
    assert!(input.system.contains("不得把它们改写成第一人称"));
    assert!(!input.system.contains("自包含"));
    assert!(
        input
            .messages
            .iter()
            .any(|message| message.to_string().contains("乙 说：我负责交付"))
    );
    assert_eq!(input.evidence, json!(["b"]));
    drop(turn);
    fixture.turn.finish();
    forget(&fixture.turn.sid);
}

pub(super) async fn seam(turn: &Turn, cfg: &Config, rows: &[Value], choice: &Value) -> RpcResult {
    let start = choice["start"].as_u64().unwrap() as usize;
    let end = choice["end"].as_u64().unwrap() as usize;
    let rows = &rows[start..end];
    let count = choice["k"].as_u64().unwrap() as usize - 1;
    let safe = plan("plan.safe", &json!({"history":shape(rows)}))?;
    if safe["indexes"].as_array().map_or(0, Vec::len) < count {
        return Err(failed("insufficient_safe_boundaries"));
    }
    let system =
        "你是 AliasAgent 的对话分缝器。给定一段消息区间和一组安全边界下标，请挑选话题分缝。";
    let mut text = format!(
        "请从安全下标 {} 按递增顺序选出恰好 {count} 个内部边界，将对话切成话题连贯的片段。只输出 JSON，例如 {{\"seams\":[2,7]}}。\n",
        safe["indexes"]
    );
    for (i, row) in rows.iter().enumerate() {
        text.push_str(&format!(
            "[{i}] {}: {}\n",
            row["role"].as_str().unwrap_or(""),
            row["content"].as_str().unwrap_or("")
        ));
    }
    let messages = [json!({"role":"user","content":text})];
    let part = checkpoint::request(
        turn,
        cfg,
        "seam",
        &json!([rows.iter().map(|r|(&r["id"],&r["proof"])).collect::<Vec<_>>(),count]),
        system,
        &messages,
        None,
        || validate_source(turn, rows, &[], 1),
    )
    .await?;
    if part.truncated {
        return Err(failed("incomplete_seam"));
    }
    let result = parse_seams(&part.text, count);
    checkpoint::outcome(
        turn,
        &part.id,
        if result.is_ok() {
            "seams"
        } else {
            "invalid_seams"
        },
    )?;
    result
}

fn parse_seams(body: &str, count: usize) -> RpcResult {
    let start = body.find('{').ok_or_else(|| failed("invalid_seam"))?;
    let end = body.rfind('}').ok_or_else(|| failed("invalid_seam"))?;
    let parsed: Value = serde_json::from_str(
        body.get(start..=end)
            .ok_or_else(|| failed("invalid_seam"))?,
    )?;
    let seams = parsed["seams"]
        .as_array()
        .ok_or_else(|| failed("invalid_seam"))?;
    if seams.len() != count || seams.iter().any(|v| v.as_i64().is_none()) {
        return Err(failed("invalid_seam_count"));
    }
    Ok(json!(seams))
}

fn references<'a>(nodes: &'a [Node], oldest: i64) -> Vec<&'a Node> {
    let eligible: Vec<_> = nodes.iter().filter(|n| n.hi < oldest).collect();
    let latest = eligible
        .iter()
        .copied()
        .filter(|n| n.level == 1)
        .max_by_key(|n| n.hi);
    let coarsest = eligible.iter().copied().max_by_key(|n| (n.level, n.hi));
    match (latest, coarsest) {
        (Some(a), Some(b)) if a.lo <= b.lo && a.hi >= b.hi => vec![a],
        (Some(a), Some(b)) if a.hi < b.lo => vec![a, b],
        (Some(a), Some(b)) if b.hi < a.lo => vec![b, a],
        (_, Some(b)) => vec![b],
        _ => vec![],
    }
}
fn identity(method: &str, args: &Value) -> RpcResult {
    let v = crate::compaction_identity::decide(method, args).map_err(failed)?;
    if v["invalid"] == true {
        return Err(failed("invalid_summary_identity"));
    }
    Ok(v)
}
struct Batch<'a> {
    source: &'a [Value],
    authors: speakers::Speakers,
    basis: Value,
    system: String,
    messages: Vec<Value>,
    evidence: Value,
    fits: bool,
}
fn batch<'a>(
    turn: &Turn,
    cfg: &Config,
    source: &'a [Value],
    refs: &[&Node],
    level: i64,
) -> Result<Batch<'a>, RpcError> {
    let mut system = store::compaction::INTRO.to_owned();
    if let Ok(Some(ref snapshot)) = cfg.compaction {
        system.push_str(&snapshot.prompts[(level - 1) as usize]);
    }
    if !refs.is_empty() {
        system.push_str("参考上下文只用于判断指代，不要总结参考内容。")
    }
    if let Some(member) = turn.member() {
        let name = cfg
            .members
            .iter()
            .find(|m| m.id == member)
            .ok_or_else(|| failed("missing_summary_member"))?;
        system.push_str(&format!(
            "\n你是群聊摘要器。当前成员为 {}。",
            json!({"memberId":member,"name":name.name})
        ));
    }
    let mut messages = vec![];
    if !refs.is_empty() {
        let mut text = "【参考上下文 · 不要总结】\n".to_owned();
        for r in refs {
            text.push_str(&format!(
                "[第 {}..{} 段摘要（层级 {}）]\n{}\n",
                r.lo, r.hi, r.level, r.text
            ))
        }
        messages.push(json!({"role":"user","content":text}));
    }
    let mut body = String::new();
    let mut evidence = vec![];
    let structured = level == 2 || turn.member().is_some() || !refs.is_empty();
    if structured && level == 1 {
        body.push_str("【待压缩原文 · 只总结这一段】\n")
    }
    for item in source {
        if level == 2 {
            if !body.is_empty() {
                body.push_str("\n\n")
            }
            if turn.member().is_some() {
                body.push_str(&json!({"text":item["text"],"parts":item["parts"]}).to_string());
                evidence.push(item["parts"].clone());
            } else {
                body.push_str(item["text"].as_str().unwrap_or_default())
            }
            continue;
        }
        let author = if item["author"].is_null() {
            &item["attachmentAuthor"]
        } else {
            &item["author"]
        };
        let mut line = format!(
            "{}: {}",
            item["role"].as_str().unwrap_or("").to_uppercase(),
            item["content"].as_str().unwrap_or_default()
        );
        if !item["thinking"].is_null() {
            line.push_str(&format!("\n[thinking]\n{}", item["thinking"]))
        }
        if !item["toolCalls"].is_null() {
            let bounded_calls = bounded_tool_calls_for_summary(cfg, &item["toolCalls"]);
            line.push_str(&format!("\n[tools]\n{bounded_calls}"))
        }
        if let Some(member) = turn.member() {
            let speaker = if author == member {
                "view member"
            } else if author.is_string() {
                "other member"
            } else {
                "user"
            };
            let alias = if author == member {
                Some("A".into())
            } else if cfg.members.iter().any(|m| author == m.id.as_str()) {
                Some(speakers::Speakers::alias(author))
            } else {
                None
            };
            line =
                json!({"speaker":speaker,"authorId":author,"speakerAlias":alias,"transcript":line})
                    .to_string();
            evidence.push(author.clone());
        }
        if structured {
            body.push_str(&line);
            body.push('\n')
        } else {
            messages.push(json!({"role":item["role"],"content":line}))
        }
    }
    let evidence = Value::Array(evidence);
    let authors = turn
        .member()
        .map(|m| speakers::Speakers::from_batch(cfg, m, &evidence, level))
        .unwrap_or_default();
    let instruction = if turn.member().is_some() {
        system.push('\n');
        if !authors.names.contains_key("A") {
            system.push_str("输出简洁 Markdown，禁止 JSON 和外层代码围栏。本段没有经确认的本人行动。禁止使用任何作者标记。其他人保留原署名，用户写用户，不得把用户决定归给成员。引语、路径及代码保持原样。");
        } else {
            system.push_str(&authors.instructions());
        }
        if level == 1 {
            system.push('\n');
            system.push_str(GROUP_ATTRIBUTION);
        }
        "遵守 Markdown 署名规则。只输出摘要。"
    } else {
        "只输出纯文本，不要生成工具或思考块。"
    };
    let instruction = format!("{}{instruction}", store::compaction::REQUIRED);
    if level == 2 {
        messages.push(json!({"role":"user","content":format!("{body}\n\n{instruction}")}))
    } else {
        if structured {
            messages.push(json!({"role":"user","content":body.trim_end()}))
        }
        messages.push(json!({"role":"user","content":instruction}));
    }
    let fits = budget(cfg, &system, &messages, &json!([]), "summary", 0)?["fits"] == true;
    Ok(Batch {
        system,
        messages,
        source,
        authors,
        evidence,
        basis: json!([
            source
                .iter()
                .map(|r| (&r["id"], &r["proof"]))
                .collect::<Vec<_>>(),
            refs.iter().map(|r| r.id).collect::<Vec<_>>()
        ]),
        fits,
    })
}

fn batches<'a>(
    turn: &Turn,
    cfg: &Config,
    source: &'a [Value],
    refs: &mut Vec<&Node>,
    level: i64,
) -> Result<Vec<Batch<'a>>, RpcError> {
    let mut full = batch(turn, cfg, source, refs, level)?;
    if !full.fits && checkpoint::completed(turn,if level==1 {"l1"} else {"l2"},&full.basis)? {
        return Ok(vec![full]);
    }
    if !full.fits && !refs.is_empty() {
        if refs.len() > 1 {
            for r in refs.clone().into_iter().rev() {
                let candidate = batch(turn, cfg, source, &[r], level)?;
                if candidate.fits {
                    *refs = vec![r];
                    return Ok(vec![candidate]);
                }
            }
        }
        refs.clear();
        full = batch(turn, cfg, source, refs, level)?;
    }
    if full.fits {
        return Ok(vec![full]);
    }
    let mut ends: Vec<usize> = if level == 2 {
        (1..source.len()).collect()
    } else {
        serde_json::from_value(
            plan("plan.safe", &json!({"history":shape(source)}))?["indexes"].clone(),
        )?
    };
    ends.push(source.len());
    let mut result = vec![];
    let (mut start, mut first) = (0, 0);
    while first < ends.len() {
        turn.check()?;
        let mut best = batch(turn, cfg, &source[start..ends[first]], &[], level)?;
        if !best.fits {
            let cost = budget(cfg, &best.system, &best.messages, &json!([]), "summary", 0)?;
            usage::Record::begin(turn, cfg, if level == 1 { "l1" } else { "l2" }, &cost, None)?
                .finish(turn, "rejected", &Value::Null);
            return Err(failed("summary_capacity_exceeded"));
        }
        let (mut lo, mut hi) = (first + 1, ends.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let candidate = batch(turn, cfg, &source[start..ends[mid]], &[], level)?;
            if candidate.fits {
                best = candidate;
                lo = mid + 1
            } else {
                hi = mid
            }
        }
        result.push(best);
        start = ends[lo - 1];
        first = lo;
    }
    Ok(result)
}

fn strip_label(content: &str) -> &str {
    for role in ["USER", "ASSISTANT", "SYSTEM"] {
        if let Some(rest) = content.strip_prefix(role) {
            if let Some(text) = rest.trim_start().strip_prefix([':', '：']) {
                return text.trim();
            }
            if rest
                .chars()
                .next()
                .is_some_and(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
            {
                return rest;
            }
        }
    }
    content
}

fn validate_source(turn: &Turn, source: &[Value], refs: &[&Node], level: i64) -> Result<(), RpcError> {
    let conn = db(&turn.core)?;
    let mut deps = refs.iter().map(|n| n.id).collect::<Vec<_>>();
    if level == 2 {
        deps.extend(
            source
                .iter()
                .filter_map(|v| v["id"].as_i64())
                .filter(|&id| id > 0),
        );
    } else if let (Some(first), Some(last)) = (source.first(), source.last()) {
        let fresh = model::history(turn, &conn)?;
        let visible: Vec<_> = fresh
            .into_iter()
            .filter(|v| (seq(first)..=seq(last)).contains(&seq(v)))
            .collect();
        if proof(&visible) != proof(source) {
            return Err(failed("摘要来源已变化"));
        }
    }
    check_nodes(&conn, turn, &deps)
}

// A completed draft is immutable. Only resolve one unambiguous tag locally.
fn member_part(
    cfg: &Config,
    input: &Batch<'_>,
    output: &checkpoint::Part,
    member: &str,
    level: i64,
) -> RpcResult {
    let name = &cfg
        .members
        .iter()
        .find(|m| m.id == member)
        .ok_or_else(|| failed("missing_summary_member"))?
        .name;
    let parts = match input.authors.parts(&output.text) {
        Ok(v) => v,
        Err(bad) => {
            let invalid = || failed("invalid_summary_speaker");
            if bad.len() > 128 || !bad.contains([':', '：', '/', '|']) {
                return Err(invalid());
            }
            let mut ids = bad
                .split([':', '：', '/', '|'])
                .map(str::trim)
                .filter(|id| input.authors.names.contains_key(*id));
            let id = ids.next().ok_or_else(invalid)?;
            if ids.next().is_some() {
                return Err(invalid());
            }
            input
                .authors
                .parts_with_fix(&output.text, Some((&bad, id)))
                .map_err(|_| invalid())?
        }
    };
    speakers::project(member, name, &input.evidence, level, parts)
}

fn split_at_safe_boundary(source: &[Value], level: i64) -> Result<usize, RpcError> {
    if source.len() < 2 {
        return Err(failed("truncated_unsplittable_summary"));
    }
    if level == 2 {
        return Ok(source.len() / 2);
    }
    let safe = plan("plan.safe", &json!({"history":shape(source)}))?;
    safe["indexes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .map(|n| n as usize)
        .filter(|n| *n > 0 && *n < source.len())
        .min_by_key(|n| n.abs_diff(source.len() / 2))
        .ok_or_else(|| failed("truncated_unsplittable_summary"))
}

pub(in crate::native::chat) fn verify_route(turn: &Turn, cfg: &Config) -> Result<(), RpcError> {
    match &cfg.compaction {
        Ok(Some(snapshot)) => {
            snapshot.verify(&store::load_config(&turn.core)?)?;
        }
        Err(reason) => return Err(invalid(reason)),
        _ => {}
    }
    Ok(())
}

// All batches of this fold share the instance's frozen prompts and window.
// Credentials are fetched only from the checked destination at dispatch.
fn generation_config(cfg: &Config) -> Config {
    let mut generator = cfg.clone();
    if let Ok(Some(snapshot)) = &cfg.compaction {
        generator.template = json!({"provider":snapshot.provider});
        generator.provider = Value::Null;
        generator.model = snapshot.model.clone();
        generator.window = snapshot.window;
    }
    generator.names.clear();
    generator.system.clear();
    generator.images = false;
    generator.thinking = "summary".into();
    generator.effort.clear();
    generator
}

async fn summarize(
    turn: &Turn,
    cfg: &Config,
    source: &[Value],
    refs: &mut Vec<&Node>,
    level: i64,
    suffix: &str,
) -> Result<(String, Value, i64, Vec<String>), RpcError> {
    let mut generator = generation_config(cfg);
    let purpose = if level == 1 { "l1" } else { "l2" };
    if let Err(e) = verify_route(turn, cfg) {
        usage::Record::begin(
            turn,
            &generator,
            purpose,
            &json!({"fits":false,"reason":"target_changed","detail":e.message}),
            None,
        )?
        .finish(turn, "rejected", &Value::Null);
        return Err(e);
    }
    if let Ok(Some(snapshot)) = &cfg.compaction {
        generator.provider = snapshot.verify(&store::load_config(&turn.core)?)?.clone();
    }
    let cfg = &generator;
    let mut inputs = batches(turn, cfg, source, refs, level)?;
    inputs.reverse();
    let mut parts = vec![];
    let mut cost = 0;
    let mut measured = false;
    let mut ids = vec![];
    while let Some(input) = inputs.pop() {
        turn.check()?;
        let validate = || validate_source(turn, source, refs, level);
        validate()?;
        let output = match checkpoint::request(
            turn,
            cfg,
            purpose,
            &input.basis,
            &input.system,
            &input.messages,
            None,
            validate,
        )
        .await
        {
            Ok(out) => out,
            Err(err) => {
                if let Some(attempt_id) = err
                    .data
                    .as_ref()
                    .and_then(|d| d["overflowAttemptId"].as_str())
                {
                    // Confirm strictly smaller valid sub-slices BEFORE releasing parent claim.
                    if let Ok(cut) = split_at_safe_boundary(input.source, level) {
                        let (left, right) = input.source.split_at(cut);
                        if !left.is_empty() && !right.is_empty() {
                            let _ = checkpoint::release_overflow_attempt(turn, attempt_id)?;
                            for slice in [right, left] {
                                let part = batch(turn, cfg, slice, refs, level)?;
                                if !part.fits {
                                    return Err(failed("split_summary_capacity"));
                                }
                                inputs.push(part);
                            }
                            continue;
                        }
                    }
                    // Indivisible unit: release once on first overflow; lock on second failure.
                    let first = err
                        .data
                        .as_ref()
                        .is_some_and(|d| d["firstAttempt"] == true);
                    if first
                        && checkpoint::overflow_attempt_count(turn, purpose, &input.basis)? <= 1
                    {
                        let _ = checkpoint::release_overflow_attempt(turn, attempt_id)?;
                    }
                }
                return Err(err);
            }
        };
        if output.truncated {
            let cut = split_at_safe_boundary(input.source, level)?;
            let (left, right) = input.source.split_at(cut);
            // Stack order keeps the original chronology. A partial response
            // is never used. Each replacement contains strictly less source.
            for slice in [right, left] {
                let part = batch(turn, cfg, slice, refs, level)?;
                if !part.fits {
                    return Err(failed("split_summary_capacity"));
                }
                inputs.push(part);
            }
            continue;
        }
        let text = if turn.member().is_some() {
            output.text.as_str()
        } else {
            strip_label(&output.text)
        };
        let result = if text.trim().is_empty() {
            Err(failed("empty_summary"))
        } else if let Some(member) = turn.member() {
            member_part(cfg, &input, &output, member, level)
        } else {
            Ok(json!({"text":text}))
        };
        let status = match &result {
            Ok(_) => "validated",
            Err(e) if e.message == "empty_summary" => "empty",
            Err(e) if e.message == "invalid_summary_speaker" => "unsafe_tag",
            Err(e) if e.message == "invalid_summary_identity" => "invalid_identity",
            Err(_) => "repair_failed",
        };
        checkpoint::outcome(turn, &output.id, status)?;
        let part = result?;
        if !parts.is_empty() {
            cost += 1
        }
        parts.push(part);
        ids.push(output.id);
        measured |= output.cost > 0;
        cost += if output.cost > 0 {
            output.cost
        } else {
            tokens(text)
        };
    }
    let mut identity_value = Value::Null;
    if !suffix.is_empty() {
        cost += tokens(suffix)
    }
    let text = if let Some(member) = turn.member() {
        let mut children = vec![];
        for part in parts {
            if !children.is_empty() {
                children.push(json!({"text":"\n\n"}))
            }
            children.push(part);
        }
        if !suffix.is_empty() {
            children.push(json!({"text":suffix}))
        }
        identity_value = identity(
            "identity.concatenate",
            &json!({"memberId":member,"children":children,"separator":""}),
        )?;
        required(&identity_value, "text")?.to_owned()
    } else {
        parts
            .iter()
            .filter_map(|v| v["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
            + suffix
    };
    if !measured && turn.member().is_none() {
        cost = tokens(&text)
    }
    Ok((text, identity_value, cost, ids))
}

pub(super) fn summary_block(text: &str, level: i64) -> Value {
    let marker = summary_marker(level);
    json!({"type":"text","text":format!("{marker}\n\n{text}")})
}

/// Pure, non-DB-writing bounded tool-call projection for L1 summary assembly.
fn bounded_tool_calls_for_summary(cfg: &Config, calls: &Value) -> Value {
    let Some(arr) = calls.as_array() else {
        return calls.clone();
    };
    let total = arr.len();
    if total == 0 {
        return calls.clone();
    }
    let per_call = continuation::per_call_budget(cfg);
    let per_turn = continuation::per_turn_budget(cfg);
    let min_floor = (per_turn / total.max(1)).clamp(64, 256);
    let mut remaining = per_turn;
    let mut out = Vec::with_capacity(total);
    for (idx, call) in arr.iter().enumerate() {
        let mut cloned = call.clone();
        if let Some(obj) = cloned.as_object_mut() {
            obj.remove("hunks");
            let siblings_left = total.saturating_sub(idx + 1);
            let reserved = siblings_left.saturating_mul(min_floor);
            let budget = remaining
                .saturating_sub(reserved)
                .min(per_call)
                .max(min_floor);
            for key in ["result", "resultPreview"] {
                if let Some(raw) = obj.get(key).and_then(Value::as_str) {
                    let bounded = continuation::pure_bounded_text(raw, budget);
                    let used = continuation::serialized_text_bytes(&bounded);
                    remaining = remaining.saturating_sub(used);
                    obj.insert(key.into(), json!(bounded));
                    break;
                }
            }
        }
        out.push(cloned);
    }
    Value::Array(out)
}

fn projected(cfg: &Config, messages: &[Value]) -> Result<i64, RpcError> {
    let cost = budget(
        cfg,
        &cfg.system,
        messages,
        &tools::definitions(&cfg.names),
        &cfg.thinking,
        0,
    )?;
    Ok(cost["inputTokens"].as_i64().unwrap_or_default())
}

// A sourceRef is a UUID. Its UTF-16 length is known before the node ID
// exists. Never allocate an active reference for an unaccepted candidate.
pub(super) fn candidate_blocks(
    turn: &Turn,
    cfg: &Config,
    text: &str,
    level: i64,
    lo: i64,
    hi: i64,
    pins: &[Value],
) -> Result<Vec<Value>, RpcError> {
    let mut reference = None;
    if let Some(mid) = turn.member()
        && cfg.names.iter().any(|name| name == "read_context_source")
    {
        let c = db(&turn.core)?;
        let visible=c.query_row("SELECT EXISTS(SELECT 1 FROM messages m JOIN group_members g ON g.group_session_id=m.session_id AND g.id=?2 AND g.removed_at IS NULL
            WHERE m.session_id=?1 AND m.seq BETWEEN ?3 AND ?4 AND m.seq>coalesce(g.history_after_seq,-1) AND m.visibility='public' AND length(trim(m.content))>0)",
            params![turn.sid,mid,lo,hi],|r|r.get::<_,bool>(0))?;
        if visible {
            reference = Some("00000000-0000-0000-0000-000000000000")
        }
    }
    Ok(summary_blocks(cfg, text, level, lo, hi, pins, reference))
}

type Comparison<'a> = (&'a Consumer<'a>, &'a [Span], std::ops::Range<usize>);

fn assess(
    turn: &Turn,
    cfg: &Config,
    level: i64,
    lo: i64,
    hi: i64,
    generated: &(String, Value, i64, Vec<String>),
    prior: i64,
    before: i64,
    mixed: bool,
    comparison: Option<Comparison<'_>>,
) -> RpcResult {
    let (text, identity, cost, ids) = generated;
    let snap = cfg.compaction.as_ref().ok().and_then(Option::as_ref);
    let (before, after) = if let Some((consumer, table, range)) = comparison {
        let candidate = Node {
            id: 0,
            lo,
            hi,
            level,
            cost: *cost,
            text: text.clone(),
            identity: identity.clone(),
            generation: Value::Null,
            covered: false,
            structured: turn.member().is_some(),
        };
        consumer.compare(turn, cfg, table, range, &candidate)?
    } else {
        let pins = visible_pins(turn, &mut Projection::default())?;
        let blocks = candidate_blocks(
            turn,
            cfg,
            identity["actionText"].as_str().unwrap_or(text),
            level,
            lo,
            hi,
            &pins,
        )?;
        (
            before,
            projected(cfg, &[json!({"role":"user","content":blocks})])?,
        )
    };
    let cross = mixed || snap.is_some_and(|s| s.cross_model);
    let accepted = *cost < prior && after < before;
    let db = db(&turn.core)?;
    let measured:Option<i64>=db.query_row(
        "SELECT CASE WHEN count(*)=?1 AND count(*)>0 AND min(coalesce(json_extract(record,'$.counts.output_tokens'),0))>0
         THEN sum(json_extract(record,'$.counts.output_tokens')) END FROM gateway_attempts
         WHERE session_id=?2 AND member_id IS ?3 AND attempt_id IN (SELECT value FROM json_each(?4))",
         params![ids.len(),turn.sid,turn.member(),json!(ids).to_string()],|r|r.get(0))?;
    let mut generation = json!({"actualOutputTokens":measured,"template":snap.map(|s|s.target.as_str()).filter(|n|!n.is_empty()).unwrap_or(&cfg.template_name),
        "version":snap.map_or("builtin",|s|s.version.as_str()),"model":snap.map_or(&cfg.model,|s|&s.model),
        "provider":snap.map(|s|json!(s.provider)).unwrap_or_else(||cfg.template["provider"].clone()),
        "consumerModel":cfg.model,"consumerWindow":cfg.window,"crossModel":cross,"level":level,"lo":lo,"hi":hi,
        "generationTokens":cost,"projectionBefore":before,"projectionAfter":after,"accepted":accepted});
    let mut sources=Vec::new();
    for id in ids {
        let raw:String=db.query_row("SELECT record FROM gateway_attempts WHERE attempt_id=? AND session_id=? AND member_id IS ?",
            params![id,turn.sid,turn.member()],|r|r.get(0))?;
        let prior:Value=serde_json::from_str(&raw)?;
        // Publication may be interrupted before generation metadata exists.
        // Each completed shard already carries its own immutable request identity.
        let template=&prior["summaryTemplate"];
        sources.push(json!({"id":id,"template":template["template"],"version":template["version"],
           "provider":prior["provider"],"model":prior["model"]}));
    }
    if let Some(first)=sources.first(){
        for field in ["template","model","version","provider"]{
            generation[field]=first[field].clone();
        }
    }
    if sources.iter().any(|v|v["model"]!=cfg.model || v["provider"]!=cfg.template["provider"]) {
        generation["crossModel"]=json!(true);
    }
    generation["origins"]=json!(sources);
    for id in ids {
        history::Origin::turn(turn,id).put(&db,"summary.decision",None,&serde_json::to_vec(&generation)?)?;
        db.execute("UPDATE gateway_attempts SET record=json_set(record,'$.compaction.generation',coalesce(json_extract(record,'$.compaction.generation'),json(?)),'$.compaction.outcome',?)
            WHERE attempt_id=? AND session_id=? AND member_id IS ?",
            params![generation.to_string(),if accepted {"validated"} else {"no_gain"},id,turn.sid,turn.member()])?;
    }
    generation["attemptIds"] = json!(ids);
    Ok(generation)
}

fn video_suffix(rows:&[Value])->String{
    let mut suffix=String::new();
    for row in rows {
        for id in row["attachment_ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s|s.starts_with("vid_")){
            suffix.push_str(&format!("\n[媒体引用 {id}]"));
        }
        for call in row["toolCalls"].as_array().into_iter().flatten(){
            if call["audioRead"].is_object(){
                let mut info=call["audioRead"].clone();
                info.as_object_mut().unwrap().remove("measurements");
                suffix.push_str(&format!("\n[音轨读取记录 {info}]"));
            }
            if call["videoRead"].is_object(){
                let mut info=call["videoRead"].clone();
                info.as_object_mut().unwrap().remove("cursor");
                suffix.push_str(&format!("\n[视频提取记录 {info}]"));
            }
        }
    }
    suffix
}
#[test]
fn video_summary_keeps_discrete_and_continuous_ranges(){
    let result=video_suffix(&[json!({"attachment_ids":["vid_sample"],"toolCalls":[
      {"audioRead":{"audioId":"vid_sound","firstSample":5513,"frames":11025,"source":"local","measurements":"omit-me"}},
      {"videoRead":{"mode":"overview","hasAudio":true,"audio":"not_read","samples":[{"frame":2},{"frame":7}],"cursor":"omit-me"}},
      {"videoRead":{"mode":"continuous","samples":[{"frame":3},{"frame":4}],"pixelRect":[0,0,80,96],"attempt":{"uploaded":false,"status":"failed"}}}
    ]})]);
    for part in ["vid_sample","vid_sound","5513","11025","overview","not_read","continuous","pixelRect","failed",r#""uploaded":false"#,r#""frame":7"#]{
        assert!(result.contains(part));
    }
    assert!(!result.contains("omit-me"));
}

pub(super) async fn l1(
    turn: &Turn,
    cfg: &Config,
    rows: &[Value],
    available: &[Node],
    comparison: Option<Comparison<'_>>,
) -> Result<(Node, Vec<i64>), RpcError> {
    let (lo, hi) = (seq(&rows[0]), seq(rows.last().unwrap()));
    let images = rows
        .iter()
        .map(|r| {
            r["attachments"].as_array().map_or(0, Vec::len)
                + r["attachment_ids"].as_array().into_iter().flatten().filter(|s|!s.as_str().is_some_and(|s|s.starts_with("vid_"))).count()
                + r["toolCalls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|call|if call["videoRead"]["delivery"]=="extracted" && call["videoRead"]["attempt"]["uploaded"]==true{call["videoRead"]["imageCount"].as_u64().unwrap_or(0) as usize}else{usize::from(!call["image"].is_null())})
                    .sum::<usize>()
        })
        .sum::<usize>();
    let mut suffix=video_suffix(rows);
    let media_references=suffix.clone();
    suffix+=&if images > 0 {
        format!(
            "\n\n（本段另有 {images} 张图片，已随原文压缩省略；原始记录仍在本地数据库，可用「真实上下文」查看）"
        )
    } else {
        String::new()
    };
    // A previous shard may have completed before a newly available
    // neighbouring reference existed. Only restore its original dependencies.
    let mut refs = if let Some(ids)=checkpoint::prior_references(turn,rows)?{
        ids.into_iter().map(|id|available.iter().find(|n|n.id==id && n.hi<lo)
            .ok_or_else(||failed("原摘要依赖已不可用，保留原文"))).collect::<Result<Vec<_>,_>>()?
    }else{references(available, lo)};
    let generated = summarize(turn, cfg, rows, &mut refs, 1, &suffix).await?;
    let raw = rows.iter().map(raw_cost).sum();
    let before = if comparison.is_some() {
        0
    } else {
        let mut messages = vec![];
        for row in rows {
            messages.extend(model::render_row(turn, cfg, row)?);
        }
        projected(cfg, &messages)?
    };
    let generation = assess(
        turn, cfg, 1, lo, hi, &generated, raw, before, false, comparison,
    )?;
    let (text, mut identity, cost, _) = generated;
    if !media_references.is_empty(){identity["videoReferences"]=json!(media_references);}
    let deps = refs.iter().map(|n| n.id).collect();
    Ok((
        Node {
            id: 0,
            lo,
            hi,
            level: 1,
            cost,
            text,
            identity,
            generation,
            covered: false,
            structured: turn.member().is_some(),
        },
        deps,
    ))
}

fn media_sources(children:&[Node])->String{
    children.iter().filter_map(|n|n.identity["videoReferences"].as_str()).collect()
}

pub(super) async fn l2(
    turn: &Turn,
    cfg: &Config,
    children: &[Node],
    comparison: Option<Comparison<'_>>,
) -> Result<Node, RpcError> {
    let sum: i64 = children.iter().map(|n| n.cost).sum();
    let parts = children
        .iter()
        .map(|n| json!({"id":n.id,"text":n.text,"parts":n.identity["parts"]}))
        .collect::<Vec<_>>();
    let generated =
        if turn.member().is_none() || children.iter().all(|n| n.identity["parts"].is_array()) {
            let refs=media_sources(children);
            Some(summarize(turn, cfg, &parts, &mut vec![], 2, &refs).await?)
        } else {
            None
        };
    let generation = if let Some(result) = &generated {
        let before = if comparison.is_some() {
            0
        } else {
            let pins = visible_pins(turn, &mut Projection::default())?;
            let mut blocks = Vec::new();
            for child in children {
                blocks.extend(candidate_blocks(
                    turn,
                    cfg,
                    child.action(),
                    1,
                    child.lo,
                    child.hi,
                    &pins,
                )?);
            }
            projected(cfg, &[json!({"role":"user","content":blocks})])?
        };
        let mixed = children.iter().any(|n| {
            n.generation["crossModel"] == true
                || n.generation["model"]
                    .as_str()
                    .is_some_and(|m| m != cfg.model)
        });
        assess(
            turn,
            cfg,
            2,
            children[0].lo,
            children.last().unwrap().hi,
            result,
            sum,
            before,
            mixed,
            comparison,
        )?
    } else {
        Value::Null
    };
    let (text, identity, cost) = if let Some((text, identity, cost, _)) =
        generated.filter(|_| generation["accepted"] == true)
    {
        (text, identity, cost)
    } else {
        let identity = if let Some(member) = turn.member() {
            let input = children
                .iter()
                .map(|n| json!({"text":n.text,"metadata":n.identity["metadata"]}))
                .collect::<Vec<_>>();
            identity(
                "identity.concatenate",
                &json!({"memberId":member,"children":input,"separator":"\n\n"}),
            )?
        } else {
            Value::Null
        };
        (
            children
                .iter()
                .map(|n| n.text.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
            identity,
            sum + children.len() as i64 - 1,
        )
    };
    Ok(Node {
        id: 0,
        lo: children[0].lo,
        hi: children.last().unwrap().hi,
        level: 2,
        cost,
        text,
        identity,
        generation,
        covered: false,
        structured: turn.member().is_some(),
    })
}

// These protocol tests also pass the production source checks. Materialize
// their isolated inputs and obtain the same row proofs as normal history.
#[cfg(all(test, windows))]
fn saved_inputs(t: &Turn, input: &[Value]) -> Vec<Value> {
    let c = db(&t.core).unwrap();
    for row in input {
        if c.execute(
            "UPDATE messages SET content=? WHERE session_id=? AND seq=?",
            params![row["content"].as_str(), t.sid, seq(row)],
        )
        .unwrap()
            == 0
        {
            c.execute("INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES(?,?,?,'user',?,1)",
                params![new_id(),t.sid,seq(row),row["content"].as_str()]).unwrap();
        }
    }
    model::history(t, &c).unwrap()
}

#[cfg(test)]
#[path = "summaries_tests.rs"]
mod recovery_tests;

#[cfg(test)]
#[path = "template_tests.rs"]
mod template_tests;

#[tokio::test]
async fn recall_candidate_charges_pins_and_source_metadata() {
    use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
    let f = SingleDisplay::new().await;
    let core = &f.turn.core;
    let sid = tracked_group(core);
    let mut turn = work_turn(core, &sid, "A");
    turn.lease["visibilitySeq"] = json!(100);
    let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
    cfg.names.push("read_context_source".into());
    let raw = "x".repeat(10000);
    db(core).unwrap().execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES('p',100,?1,'user',?2,1)",params![sid,raw]).unwrap();
    let mut p =
        json!({"sessionId":sid,"memberId":"A","messageId":"p","expectedVersion":0,"retained":true});
    p["contentVersion"] =
        recall::rpc(core, "context.retention.get", &p, None).unwrap()["contentVersion"].clone();
    let generated = ("short".to_string(), Value::Null, 2, vec![]);
    let before = projected(
        &cfg,
        &[json!({"role":"user","content":[{"type":"text","text":raw}]})],
    )
    .unwrap();
    let short = assess(
        &turn, &cfg, 1, 100, 100, &generated, 2500, before, true, None,
    )
    .unwrap();
    assert_eq!(short["accepted"], true);
    recall::rpc(core, "context.retention.set", &p, None).unwrap();
    let pinned = assess(
        &turn, &cfg, 1, 100, 100, &generated, 2500, before, true, None,
    )
    .unwrap();
    assert_eq!(pinned["accepted"], false);
    assert!(pinned["projectionAfter"].as_i64().unwrap() > before);
}
