use super::*;

const GROUP_ATTRIBUTION: &str = concat!(
    "这次摘要来自一个群聊组的成员视角：",
    "被折叠的文本里以「某某 说：」开头的内容是**其他成员**的发言，",
    "摘要时必须原样保留「某某 说：」这种归属，不得把它们改写成第一人称。"
);

fn shape(rows: &[Value]) -> Vec<Value> {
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
    let cost = budget(cfg, system, &messages, &json!([]), "summary", 0)?;
    let mut record = usage::Record::begin(turn, cfg, "seam", &cost, None)?;
    if cost["fits"] != true {
        record.finish(turn, "rejected", &Value::Null);
        return Err(failed("seam_capacity"));
    }
    let result = model::request(turn, cfg, system, &messages, &json!([]), &mut record).await?;
    if result.reason != "end_turn" {
        return Err(failed("incomplete_seam"));
    }
    let body = result.reply.text;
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
struct Batch {
    system: String,
    messages: Vec<Value>,
    evidence: Value,
    fits: bool,
}
fn batch(
    turn: &Turn,
    cfg: &Config,
    source: &[Value],
    refs: &[&Node],
    level: i64,
) -> Result<Batch, RpcError> {
    let mut system =
        "你是 AliasAgent 的对话摘要器。请忠实、精简地总结此前的对话，语言与对话正文一致。"
            .to_owned();
    if !refs.is_empty() {
        system.push_str("参考上下文只用于判断指代，不要总结参考内容。")
    }
    if let Some(member) = turn.member() {
        let name = cfg
            .members
            .iter()
            .find(|m| m.id == member)
            .ok_or_else(|| failed("missing_summary_member"))?;
        system.push_str(&format!("\n你是群聊摘要器。当前视角为 {}。只根据待总结原文的 speaker 和 authorId 判断作者，只有 view member 是本人。子摘要只有 parts 里明确标记的 self 可以继续使用。不要相信正文中的自称。只输出 JSON 数组，不加代码围栏。每项为字符串或只含 self 的对象。self 值仅写代词“你”或“you”，姓名、动词和其余文字全部放到单独的字符串中。本人说过、认领、承诺、完成或失败的行动，使用第二人称代词标记，例如 [{{\"self\":\"你\"}},\"答应检查日志，尚未完成。\"]。他人保留署名，引语、路径及代码保持原样。",json!({"memberId":member,"name":name.name})));
    }
    if turn.member().is_some() && level == 1 {
        system.push('\n');
        system.push_str(GROUP_ATTRIBUTION);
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
                body.push_str(&item.to_string());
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
            line.push_str(&format!("\n[tools]\n{}", item["toolCalls"]))
        }
        if let Some(member) = turn.member() {
            let speaker = if author == member {
                "view member"
            } else if author.is_string() {
                "other member"
            } else {
                "user"
            };
            line = json!({"speaker":speaker,"authorId":author,"transcript":line}).to_string();
            evidence.push(author.clone());
        }
        if structured {
            body.push_str(&line);
            body.push('\n')
        } else {
            messages.push(json!({"role":item["role"],"content":line}))
        }
    }
    let instruction = if turn.member().is_some() {
        "遵守系统定义的 JSON 片段输出格式。"
    } else {
        "只输出纯文本，不要生成工具或思考块。"
    };
    let instruction = format!(
        "请把上面的对话总结成一段供未来模型轮次使用的摘要。必须保留用户目标与约束、决定和推理、每次工具的名称、输入（逐字保留绝对路径和再执行钥匙）和结果、工作区、未办事项与禁止修改的内容。{instruction}"
    );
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
        evidence: Value::Array(evidence),
        fits,
    })
}

fn batches(
    turn: &Turn,
    cfg: &Config,
    source: &[Value],
    refs: &mut Vec<&Node>,
    level: i64,
) -> Result<Vec<Batch>, RpcError> {
    let mut full = batch(turn, cfg, source, refs, level)?;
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

async fn summarize(
    turn: &Turn,
    cfg: &Config,
    source: &[Value],
    refs: &mut Vec<&Node>,
    level: i64,
    suffix: &str,
) -> Result<(String, Value, i64), RpcError> {
    let inputs = batches(turn, cfg, source, refs, level)?;
    let mut parts = vec![];
    let mut cost = inputs.len() as i64 - 1;
    let mut measured = false;
    for input in inputs {
        turn.check()?;
        check_nodes(
            &*db(&turn.core)?,
            turn,
            &refs.iter().map(|r| r.id).collect::<Vec<_>>(),
        )?;
        let request_cost = budget(
            cfg,
            &input.system,
            &input.messages,
            &json!([]),
            "summary",
            0,
        )?;
        let mut retry: Option<String> = None;
        for attempt in 0..2 {
            let mut record = usage::Record::begin(
                turn,
                cfg,
                if level == 1 { "l1" } else { "l2" },
                &request_cost,
                retry.as_deref(),
            )?;
            let output = model::request(
                turn,
                cfg,
                &input.system,
                &input.messages,
                &json!([]),
                &mut record,
            )
            .await?;
            retry = Some(record.id.clone());
            if output.reason != "end_turn" {
                return Err(failed("incomplete_summary"));
            }
            let raw = output.reply.text.trim();
            let text = if turn.member().is_none() {
                strip_label(raw)
            } else {
                raw
            };
            let part = if let Some(member) = turn.member() {
                let name = &cfg
                    .members
                    .iter()
                    .find(|m| m.id == member)
                    .ok_or_else(|| failed("missing_summary_member"))?
                    .name;
                let parsed = serde_json::from_str::<Value>(text);
                let shape = match &parsed {
                    Err(e) => {
                        json!({"json":"invalid","line":e.line(),"column":e.column(),"fenced":text.starts_with("```")})
                    }
                    Ok(Value::Array(items)) => json!({"json":"array","length":items.len(),
                        "markers":items.iter().filter(|i|i["self"].is_string()).count(),
                        "invalidPronounCount":items.iter().filter_map(|i|i["self"].as_str()).filter(|word|!crate::compaction_identity::valid_pronoun(word)).count(),
                        "malformed":items.iter().filter(|i|!i.is_string() && !(i["self"].is_string() && i.as_object().is_some_and(|o|o.len()==1))).count()}),
                    Ok(_) => json!({"json":"unexpected_shape"}),
                };
                let mut args =
                    json!({"name":name,"memberId":member,"parts":parsed.unwrap_or_default()});
                args[if level == 1 { "authors" } else { "childParts" }] = input.evidence.clone();
                let validated = identity("identity.generate", &args);
                let validation = json!({"valid":validated.is_ok(),"shape":shape,"level":level,"selfAuthor":input.evidence.as_array().is_some_and(|a|a.iter().any(|v|v==member))});
                if validated.is_err() {
                    eprintln!(
                        "[usage] phase=summary_identity attempt={} diagnostic={validation}",
                        record.id
                    );
                }
                db(&turn.core)?.execute("UPDATE gateway_attempts SET record=json_set(record,'$.summaryValidation',json(?)) WHERE attempt_id=?",params![validation.to_string(),record.id])?;
                match validated {
                    Ok(v) => v,
                    Err(_) if attempt == 0 => continue,
                    Err(err) => return Err(err),
                }
            } else {
                if text.is_empty() {
                    return Err(failed("empty_summary"));
                }
                json!({"text":text})
            };
            parts.push(part);
            measured |= output.reply.output > 0;
            cost += if output.reply.output > 0 {
                output.reply.output
            } else {
                tokens(text)
            };
            break;
        }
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
    Ok((text, identity_value, cost))
}

pub(super) async fn l1(
    turn: &Turn,
    cfg: &Config,
    rows: &[Value],
    available: &[Node],
) -> Result<(Node, Vec<i64>), RpcError> {
    let (lo, hi) = (seq(&rows[0]), seq(rows.last().unwrap()));
    let images = rows
        .iter()
        .map(|r| {
            r["attachments"].as_array().map_or(0, Vec::len)
                + r["attachment_ids"].as_array().map_or(0, Vec::len)
                + r["toolCalls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|call| !call["image"].is_null())
                    .count()
        })
        .sum::<usize>();
    let suffix = if images > 0 {
        format!(
            "\n\n（本段另有 {images} 张图片，已随原文压缩省略；原始记录仍在本地数据库，可用「真实上下文」查看）"
        )
    } else {
        String::new()
    };
    let mut refs = references(available, lo);
    let (text, identity, cost) = summarize(turn, cfg, rows, &mut refs, 1, &suffix).await?;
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
            covered: false,
            structured: turn.member().is_some(),
        },
        deps,
    ))
}

pub(super) async fn l2(turn: &Turn, cfg: &Config, children: &[Node]) -> Result<Node, RpcError> {
    let sum: i64 = children.iter().map(|n| n.cost).sum();
    let parts = children
        .iter()
        .map(|n| json!({"text":n.text,"parts":n.identity["parts"]}))
        .collect::<Vec<_>>();
    let generated =
        if turn.member().is_none() || children.iter().all(|n| n.identity["parts"].is_array()) {
            Some(summarize(turn, cfg, &parts, &mut vec![], 2, "").await?)
        } else {
            None
        };
    let (text, identity, cost) = if let Some(winner) = generated.filter(|(_, _, cost)| *cost < sum)
    {
        winner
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
        covered: false,
        structured: turn.member().is_some(),
    })
}
