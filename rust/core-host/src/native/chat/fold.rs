//! The migration's pure Rust planner operates on this member's projected
//! sequence. A frozen node is usable only for its exact visible source.
use super::*;
use model::Config;
use std::collections::HashSet;
mod checkpoint;
mod speakers;
mod summaries;
pub(super) use summaries::verify_route as verify_summary_route;

// Diagnose a rejected checkpoint without exposing its private text or tags.
// An empty author map makes the normal parser stop at the first actual marker,
// skipping quoted examples and code fences even for pre-diagnostic checkpoints.
pub(super) fn first_marker_kind(text: &str) -> &'static str {
    match speakers::Speakers::default().parts(text) {
        Ok(_) => "none",
        Err(tag) if tag == "missing_delimiter" => "unterminated",
        Err(tag) if tag.trim().eq_ignore_ascii_case("A") => "self",
        Err(tag) if tag.trim().starts_with('M') => "member",
        Err(_) => "other",
    }
}

struct Progress<'a> {
    turn: &'a Turn,
    background: bool,
    active: bool,
}
impl Progress<'_> {
    fn stage(&mut self, name: &str, segment: usize, total: Option<usize>) {
        let mut slots = self.turn.state.folding.lock().unwrap();
        if self.turn.cancelled() {
            return;
        }
        slots.insert(
            self.turn.member().unwrap_or("").into(),
            self.turn.run_id.clone(),
        );
        self.active = true;
        let mut label = match name {
            "level1" => format!("正在压缩较早的对话：正在生成第 {segment} 段摘要"),
            "level2" => format!("正在把一级摘要合成二级摘要：正在生成第 {segment} 段"),
            _ => "正在挑选分段主题".into(),
        };
        if let Some(total) = total {
            label.push_str(&format!("，共 {total} 段"))
        }
        self.turn.event(
            "compaction.status",
            json!({"stage":name,"segment":segment,"total":total,
            "background":self.background,"isIdle":false,"label":label,
            "note":self.background.then_some("新消息可继续，已开始的压缩会保留进度")}),
        );
    }
}
impl Drop for Progress<'_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut slots = self.turn.state.folding.lock().unwrap();
        let member = self.turn.member().unwrap_or("");
        if slots.get(member) == Some(&self.turn.run_id) {
            slots.remove(member);
            self.turn.event(
                "compaction.status",
                json!({"stage":null,"segment":0,"total":null,
                "background":false,"isIdle":true,"label":null,"note":null}),
            );
        }
    }
}

fn plan(method: &str, args: &Value) -> RpcResult {
    crate::compaction_plan::decide(method, args).map_err(failed)
}
fn units(s: &str) -> usize {
    s.encode_utf16().count()
}
fn tokens(s: &str) -> i64 {
    units(s).div_ceil(4).max(1) as i64
}
fn raw_cost(row: &Value) -> i64 {
    let mut cost = tokens(row["content"].as_str().unwrap_or_default()) + 4;
    if let Some(calls) = row["toolCalls"].as_array() {
        let mut normalized = calls.clone();
        for call in &mut normalized {
            if let Some(o) = call.as_object_mut() {
                o.remove("hunks");
            }
            if call["videoRead"]["delivery"]=="extracted" && call["videoRead"]["attempt"]["uploaded"]==true {
                cost+=1024*call["videoRead"]["imageCount"].as_i64().unwrap_or(0);
            }
            if !call["image"].is_null() {
                cost += 1024
            }
        }
        cost += tokens(&json!(normalized).to_string()) + 8;
    }
    if let Some(t) = row["proof"][5].as_str() {
        cost += tokens(t) + 4
    }
    for k in ["attachments", "attachment_ids"] {
        cost += 1024 * row[k].as_array().into_iter().flatten().filter(|v|!v.as_str().is_some_and(|s|s.starts_with("vid_"))).count() as i64;
    }
    cost
}
fn measure(blocks: &mut Value, images: &mut usize) {
    for block in blocks.as_array_mut().into_iter().flatten() {
        if block["type"] == "image" {
            *block = json!({"type":"image"});
            *images += 1;
        } else if matches!(block["type"].as_str(),Some("video"|"audio")){
            *block=json!({"type":block["type"],"reserve":block["_video"]["reserve"]});
        } else if block["type"] == "tool_result" && block["content"].is_array() {
            measure(&mut block["content"], images)
        }
    }
}
pub(super) fn budget(
    cfg: &Config,
    system: &str,
    messages: &[Value],
    tools: &Value,
    mode: &str,
    adjustment: i64,
) -> RpcResult {
    let mut normalized = messages.to_vec();
    let mut images = 0;
    for msg in &mut normalized {
        measure(&mut msg["content"], &mut images)
    }
    let reserve:i64=normalized.iter().flat_map(|m|m["content"].as_array().into_iter().flatten())
        .filter(|b|matches!(b["type"].as_str(),Some("video"|"audio"))).filter_map(|b|b["reserve"].as_i64()).sum();
    let mut result=plan(
        "plan.budget",
        &json!({"contextWindow":cfg.window,"thinkingMode":mode,"catalogMaxOutputTokens":cfg.catalog_output(),"systemUnits":units(system),
        "toolUnits":units(&tools.to_string()),"messageUnits":units(&serde_json::to_string(&normalized)?),"imageCount":images,
        "imageTokensPerImage":1024,"measuredSummaryAdjustment":adjustment}),
    )?;
    if reserve>0{
        result["videoReserveTokens"]=json!(reserve);
        result["actualVideoTokens"]=Value::Null;
        let input=result["inputTokens"].as_i64().unwrap()+reserve;
        result["inputTokens"]=json!(input);
        let excess=(input+result["reservedOutputTokens"].as_i64().unwrap()-cfg.window).max(0);
        result["fits"]=json!(excess==0);
        result["excessTokens"]=json!(excess);
    }
    Ok(result)
}

pub(super) fn overflow(error: &str) -> bool {
    let lower = error.to_lowercase();
    if !lower.contains("400") && !lower.contains("413") {
        return false;
    }
    [
        "context_length_exceeded",
        "maximum context length",
        "prompt is too long",
        "input exceeds the maximum context",
        "request_too_large",
    ]
    .iter()
    .any(|term| lower.contains(term))
}

struct Marker {
    index: usize,
    block: usize,
    level: i64,
    node_id: i64,
}

#[derive(Default)]
pub(super) struct Projection {
    pub messages: Vec<Value>,
    markers: Vec<Marker>,
    retention: Option<String>,
    retained_ids: Vec<String>,
    wait: Value,
}
impl Projection {
    fn measure(&self, cfg: &Config, system: &str, messages: &[Value], defs: &Value) -> RpcResult {
        let mut result = budget(cfg, system, messages, defs, &cfg.thinking, 0)?;
        // Attribute only the text blocks that actually reached this projection.
        // Generation cost can include identity metadata the member never sees.
        let message = result["messageTokens"].as_i64().unwrap();
        let mut units_by_level = [0usize; 3];
        let mut seen = 0;
        for m in &self.markers {
            if let Some(block) = messages
                .get(m.index)
                .and_then(|msg| msg["content"].get(m.block))
            {
                units_by_level[m.level as usize] += units(&block.to_string());
                seen += 1;
            }
        }
        let summary_only = seen > 0
            && messages
                .iter()
                .map(|msg| msg["content"].as_array().map_or(1, Vec::len))
                .sum::<usize>()
                == seen;
        let mut left = message;
        for level in [2, 1] {
            let cost = if summary_only && (level == 1 || units_by_level[1] == 0) {
                left
            } else {
                (units_by_level[level].div_ceil(4) as i64).min(left)
            };
            result[if level == 1 { "level1" } else { "level2" }] = json!(cost);
            left -= cost;
        }
        result["raw"] = json!(left + result["imageTokens"].as_i64().unwrap()+result["videoReserveTokens"].as_i64().unwrap_or(0));
        Ok(result)
    }
    pub fn fit(
        &mut self,
        turn: &Turn,
        cfg: &Config,
        system: &str,
        messages: &mut Vec<Value>,
        defs: &Value,
        rejected: Option<i64>,
        purpose: &str,
        retry: Option<&str>,
    ) -> RpcResult {
        loop {
            let mut result = self.measure(cfg, system, messages, defs)?;
            usage::forecast::prepare(
                turn,
                cfg,
                system,
                messages,
                defs,
                &mut result,
                purpose,
                retry.is_some(),
            );
            cfg.resolve_output(&mut result, false);
            continuation::check_wire(cfg, system, messages, defs, &mut result)?;
            if !self.wait.is_null() {
                result["waitGate"] = self.wait.take();
            }
            if result["fits"] == true
                && rejected.is_none_or(|before| {
                    result["inputTokens"]
                        .as_i64()
                        .is_some_and(|input| input < before)
                })
            {
                return Ok(result);
            }
            let mut record = usage::Record::begin(turn, cfg, purpose, &result, retry)?;
            record.finish(turn, "rejected", &Value::Null);
            {
                if let Some(bytes)=result["excessBytes"].as_i64(){
                    return Err(failed(format!("请求超出传输上限 {bytes} 字节，已保留全部工具结果，请缩小请求范围。")))
                }
                if !self.retained_ids.is_empty() {
                    return Err(failed(format!(
                        "上下文容量不足，超出 {} tokens，可解除保留的消息 {}。请减少保留内容后再发送。",
                        result["excessTokens"],
                        self.retained_ids.join("、")
                    )));
                }
                return Err(failed(format!("上下文容量不足，预计超出 {} tokens。已保留原文和摘要，请改用更大上下文的模型再发送。",result["excessTokens"].as_i64().unwrap_or_default())));
            }
        }
    }
    pub fn activate(&self, turn: &Turn) -> Result<(), RpcError> {
        if self.retention.is_some() {
            recall::activate(
                turn,
                &self.markers.iter().map(|m| m.node_id).collect::<Vec<_>>(),
            )?;
        }
        Ok(())
    }
    pub fn check(&self, turn: &Turn) -> Result<(), RpcError> {
        let conn = db(&turn.core)?;
        turn.validate(&conn)?;
        if let (Some(member), Some(stamp)) = (turn.member(), self.retention.as_ref()) {
            let current = recall::retained(&conn, &turn.sid, member)?;
            if digest(&Value::Array(current)) != *stamp {
                return Err(failed("保留状态已改变，请重新发送"));
            }
        }
        check_nodes(
            &conn,
            turn,
            &self.markers.iter().map(|m| m.node_id).collect::<Vec<_>>(),
        )
    }
}

#[derive(Clone)]
struct Node {
    id: i64,
    lo: i64,
    hi: i64,
    level: i64,
    cost: i64,
    text: String,
    identity: Value,
    generation: Value,
    covered: bool,
    structured: bool,
}
impl Node {
    fn descriptor(&self) -> Value {
        json!({"lo":self.lo,"hi":self.hi,"level":self.level,"cost":self.cost})
    }
    fn action(&self) -> &str {
        self.identity["actionText"].as_str().unwrap_or(&self.text)
    }
}
#[derive(Clone)]
struct Span {
    start: usize,
    end: usize,
    node: Option<Node>,
    attempted: bool,
}
impl Span {
    fn selected(&self, bands: &Value) -> bool {
        self.node.as_ref().is_some_and(|n| {
            if n.level == 2 {
                bands["level2"][self.end - 1] == true
            } else {
                bands["level1"][self.start] == true
            }
        })
    }
}
pub(super) fn proof(rows: &[Value]) -> String {
    digest(&Value::Array(
        rows.iter().map(|r| r["proof"].clone()).collect(),
    ))
}
fn seq(row: &Value) -> i64 {
    row["seq"].as_i64().unwrap_or_default()
}
fn load(
    turn: &Turn,
    cfg: &Config,
    conn: &Connection,
    history: &[Value],
) -> Result<(Vec<Node>, i64), RpcError> {
    let tampered:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM summary_nodes n LEFT JOIN summary_originals o ON o.node=n.id
      WHERE n.session_id=?1 AND n.member_id IS ?2 AND (o.node IS NULL OR n.summary_json IS NOT o.document OR
      (n.source_proof IS NOT NULL AND n.source_proof IS NOT o.proof)))",params![turn.sid,turn.member()],|r|r.get(0))?;
    if tampered {return Err(failed("摘要与保存的原件不一致，已停止发送"))}
    let mut occupied_l1_floor: i64 = conn
        .query_row(
            "SELECT high FROM summary_legacy_ranges WHERE sid=?1 AND owner=?2 AND purpose='l1'",
            params![turn.sid, turn.member().unwrap_or("")],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(-1);
    let mut stmt=conn.prepare("SELECT id,covered_min_seq,covered_max_seq,level,token_cost,summary_json,source_proof,summary_prompt_version FROM summary_nodes
        WHERE session_id=?1 AND member_id IS ?2 AND level IN (1,2) ORDER BY level,start_seq")?;
    let mut stored = stmt.query(params![turn.sid, turn.member()])?;
    let mut nodes: Vec<Node> = vec![];
    while let Some(r) = stored.next()? {
        let lo: i64 = r.get(1)?;
        let hi: i64 = r.get(2)?;
        let level: i64 = r.get(3)?;
        if lo < 1 || hi < lo {
            continue;
        }
        let start = history.partition_point(|v| seq(v) < lo);
        let end = history.partition_point(|v| seq(v) <= hi);
        let evidence: Option<String> = r.get(6)?;
        if evidence.is_none() || matches!(r.get_ref(5)?, rusqlite::types::ValueRef::Null) {
            // Invalidated/unusable L1 rows remain permanently occupied and MUST NOT be re-summarized.
            if level == 1 {
                occupied_l1_floor = occupied_l1_floor.max(hi);
            }
            continue;
        }
        history::check_summary(conn,&turn.sid,turn.member().unwrap_or_default(),r.get(0)?)?;
        if start >= end
            || seq(&history[start]) != lo
            || seq(&history[end - 1]) != hi
            || evidence != Some(proof(&history[start..end]))
        {
            if level == 1 {
                occupied_l1_floor = occupied_l1_floor.max(hi);
            }
            continue;
        }
        let doc = parse(r.get(5)?);
        let Some(text) = doc["content"][0]["text"].as_str().filter(|s| !s.is_empty()) else {
            if level == 1 {
                occupied_l1_floor = occupied_l1_floor.max(hi);
            }
            continue;
        };
        let mut identity = Value::Null;
        if let Some(member) = turn.member()
            && !doc["perspective"].is_null()
        {
            let validated = crate::compaction_identity::decide(
                "identity.restore",
                &json!({"memberId":member,"text":text,"metadata":doc["perspective"]}),
            )
            .map_err(failed)?;
            if validated["invalid"] != true {
                identity = validated
            }
        }
        let version = r.get::<_, Option<i64>>(7)?;
        let structured = turn.member().is_some()
            && (!doc["perspective"].is_null() || matches!(version, Some(2 | 3)));
        // Early Markdown results could contain an extra list bullet. Only
        // recover verified literal-only drafts with original author evidence.
        // Never reinterpret old-format text or modify the stored node.
        if version == Some(3)
            && text.contains("- - <@A>")
            && identity["parts"]
                .as_array()
                .is_some_and(|a| a.iter().all(Value::is_string))
            && let Some(member) = turn.member()
        {
            let level = r.get::<_, i64>(3)?;
            let evidence = if level == 1 {
                Value::Array(
                    history[start..end]
                        .iter()
                        .map(|row| row["author"].clone())
                        .collect(),
                )
            } else {
                let mut q =
                    conn.prepare("SELECT source_id FROM summary_dependencies WHERE node_id=?")?;
                let deps = q
                    .query_map([r.get::<_, i64>(0)?], |row| row.get(0))?
                    .collect::<Result<HashSet<i64>, _>>()?;
                Value::Array(
                    nodes
                        .iter()
                        .filter(|n| n.level == 1 && deps.contains(&n.id))
                        .map(|n| n.identity["parts"].clone())
                        .collect(),
                )
            };
            if let Some(recovered) = speakers::recover(cfg, member, &evidence, level, text) {
                identity = recovered;
            }
        }
        if doc["videoReferences"].is_string(){
            identity["videoReferences"]=doc["videoReferences"].clone();
        }
        nodes.push(Node {
            id: r.get(0)?,
            lo,
            hi,
            level: r.get(3)?,
            cost: r
                .get::<_, Option<i64>>(4)?
                .filter(|n| *n > 0)
                .unwrap_or_else(|| tokens(text)),
            text: identity["text"].as_str().unwrap_or(text).to_owned(),
            identity,
            generation: doc["generation"].clone(),
            covered: false,
            structured,
        });
    }
    Ok((nodes, occupied_l1_floor))
}

fn check_nodes(conn: &Connection, turn: &Turn, ids: &[i64]) -> Result<(), RpcError> {
    if ids.is_empty() {
        return Ok(());
    }
    let n:usize=conn.query_row("SELECT count(*) FROM summary_nodes WHERE session_id=?1 AND member_id IS ?2 AND source_proof IS NOT NULL AND id IN (SELECT value FROM json_each(?3))",
        params![turn.sid,turn.member(),json!(ids).to_string()],|r|r.get(0))?;
    if n != ids.len() {
        return Err(failed("摘要已失效"));
    }
    if turn.member().is_none() {
        for id in ids { history::check_summary(conn,&turn.sid,"",*id)?; }
    }
    recall::validate_nodes(conn, turn, ids)
}
async fn publish(
    turn: &Turn,
    cfg: &Config,
    rows: &[Value],
    mut node: Node,
    dependencies: &[i64],
) -> Result<Node, RpcError> {
    turn.check()?;
    let sid = &turn.sid;
    let member = turn.member();
    let seqs: Vec<_> = rows.iter().map(seq).collect();
    let mut run=turn.core.start("compaction.publish",json!({"sessionId":sid,"memberId":member,"level":node.level,"seqs":seqs,
        "dependencies":dependencies,"tokens":node.cost,"digest":format!("{:x}",Sha256::digest(node.text.as_bytes()))}))?;
    let event = run
        .next()
        .await?
        .ok_or_else(|| failed("missing_compaction_permit"))?;
    if event["kind"] != "compactionPermit" {
        return Err(failed("invalid_compaction_permit"));
    }
    let permit = required(&event, "permit")?;
    let expected = proof(rows);
    {
        summaries::verify_route(turn, cfg)?;
        let mut conn = db(&turn.core)?;
        let tx = conn.transaction()?;
        turn.validate(&tx)?;
        let mut full = turn.clone();
        if full.member().is_some() {
            full.lease["visibilitySeq"] = Value::Null;
        }
        let current = model::history(&full, &tx)?;
        let visible = current
            .into_iter()
            .filter(|v| (node.lo..=node.hi).contains(&seq(v)))
            .collect::<Vec<_>>();
        if proof(&visible) != expected {
            return Err(failed("摘要覆盖范围已变更"));
        }
        check_nodes(&tx, turn, dependencies)?;
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM summary_nodes WHERE session_id=?1 AND member_id IS ?2 AND level=?3 AND source_proof IS NOT NULL AND covered_min_seq<=?4 AND covered_max_seq>=?5)",
            params![sid,member,node.level,node.hi,node.lo],|r|r.get::<_,bool>(0))?{return Err(failed("已有同级摘要覆盖该区间"))}
        let mut doc = json!({"generation":node.generation,"dependencyIds":dependencies,"role":"user","token_cost_includes_local_note":true,"content":[{"type":"text","text":node.text}]});
        if node.identity["videoReferences"].is_string(){
            doc["videoReferences"]=node.identity["videoReferences"].clone();
        }
        if node.structured {
            doc["perspective"] = node.identity["metadata"].clone()
        }
        tx.execute("INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,summary_json,token_cost,summary_prompt_version,model,covered_min_seq,covered_max_seq,source_proof)
            VALUES(?1,?2,?3,?4,?5,'summary',?6,?7,?8,?9,?4,?5,?10)",
            params![sid,member,node.level,node.lo,node.hi,doc.to_string(),node.cost,if node.structured{3}else{1},node.generation["model"].as_str().unwrap_or(&cfg.model),expected])?;
        node.id = tx.last_insert_rowid();
        for source in dependencies {
            tx.execute(
                "INSERT INTO summary_dependencies(node_id,source_id) VALUES(?1,?2)",
                params![node.id, source],
            )?;
        }
        history::check_summary(&tx,sid,member.unwrap_or_default(),node.id)?;
        tx.execute(
            "UPDATE sessions SET tree_version=tree_version+1 WHERE id=?1",
            [sid],
        )?;
        turn.check()?;
        tx.commit()?;
    }
    run.send("published",json!({"permit":permit,"sessionId":sid,"memberId":member,"nodeId":node.id,"level":node.level,"lo":node.lo,"hi":node.hi}))?;
    let confirmation = run
        .next()
        .await?
        .ok_or_else(|| failed("missing_compaction_receipt"))?;
    if confirmation["kind"] != "compactionPublished"
        || confirmation["permit"] != permit
        || confirmation["nodeId"] != node.id
        || run.next().await?.is_some()
    {
        return Err(failed("invalid_compaction_receipt"));
    }
    turn.check()?;
    Ok(node)
}

fn summary_marker(level: i64) -> &'static str {
    if level == 1 {
        "## 更早上下文(压缩xN,非用户发言)"
    } else {
        "## 更早上下文(压缩xN,层级2,非用户发言)"
    }
}

fn visible_pins(turn: &Turn, output: &mut Projection) -> Result<Vec<Value>, RpcError> {
    let pins = if let Some(mid) = turn.member() {
        let c = db(&turn.core)?;
        let all = recall::retained(&c, &turn.sid, mid)?;
        output.retention = Some(digest(&json!(all)));
        let valid = all
            .into_iter()
            .filter(|v| {
                v["valid"] == true
                    && turn.lease["visibilitySeq"]
                        .as_i64()
                        .is_none_or(|limit| seq(v) <= limit || v["authorId"] == mid)
            })
            .collect::<Vec<_>>();
        output.retained_ids = valid
            .iter()
            .filter_map(|v| v["messageId"].as_str().map(str::to_owned))
            .collect();
        valid
    } else {
        vec![]
    };
    Ok(pins)
}

// Keep the quote blocks outside the marker so L2 eviction cannot delete them.
// Both generation assessment and actual rendering use this exact layout.
fn summary_blocks(
    cfg: &Config,
    text: &str,
    level: i64,
    lo: i64,
    hi: i64,
    pins: &[Value],
    reference: Option<&str>,
) -> Vec<Value> {
    let mut block = summaries::summary_block(text, level);
    if let Some(reference) = reference
        && cfg.names.iter().any(|name| name == "read_context_source")
    {
        block["text"] = json!(format!(
            "{}\n[查回历史原话 · read_context_source · sourceRef={reference}]",
            block["text"].as_str().unwrap_or_default()
        ));
    }
    let mut blocks = vec![block];
    for pin in pins.iter().filter(|v| (lo..=hi).contains(&seq(v))) {
        blocks.push(json!({"type":"text","text":recall::quote(pin)}));
    }
    blocks
}

// Provider IDs can repeat across requests. Rebind only the wire pair,
// after resolving the original result, keeping all stored IDs intact.
fn unique_pairs(messages:&mut [Value],seen:&mut HashSet<String>,row:&Value)->Result<(),RpcError>{
    let mut pairs=HashMap::new();
    for message in messages {
        for block in message["content"].as_array_mut().into_iter().flatten(){
            if block["type"]=="tool_use"{
                let id=required(block,"id")?.to_string();
                if pairs.contains_key(&id){return Err(failed("同一消息内的工具编号重复，未发送"))}
                let mut wire=id.clone();
                if !seen.insert(wire.clone()){
                    let mut n=0;
                    loop{
                        let hash=digest(&json!([row["id"],row["seq"],id,n]));
                        wire=format!("call_{}",&hash[..32]);
                        if seen.insert(wire.clone()){break}
                        n+=1;
                    }
                }
                pairs.insert(id,wire.clone());
                block["id"]=json!(wire);
            }else if block["type"]=="tool_result" {
                let id=required(block,"tool_use_id")?;
                let wire=pairs.remove(id).ok_or_else(||failed("找不到工具结果对应的调用，未发送"))?;
                block["tool_use_id"]=json!(wire);
            }
        }
    }
    if !pairs.is_empty(){return Err(failed("工具结果不完整，未发送"))}
    Ok(())
}

fn render(
    turn: &Turn,
    cfg: &Config,
    rows: &[Value],
    spans: &[Span],
    bands: &Value,
) -> Result<Projection, RpcError> {
    let mut output = Projection::default();
    let mut blocks = vec![];
    let mut ids = HashSet::new();
    let pins = visible_pins(turn, &mut output)?;
    for span in spans {
        if let Some(node) = span.node.as_ref().filter(|_| span.selected(bands)) {
            output.markers.push(Marker {
                index: output.messages.len(),
                block: blocks.len(),
                level: node.level,
                node_id: node.id,
            });
            if node.id == 0 {
                blocks.extend(summaries::candidate_blocks(
                    turn,
                    cfg,
                    node.action(),
                    node.level,
                    node.lo,
                    node.hi,
                    &pins,
                )?);
                continue;
            }
            let reference = if let Some(mid) = turn.member() {
                let c = db(&turn.core)?;
                recall::handle(&c, &turn.sid, mid, node.id, rows)?
            } else {
                None
            };
            blocks.extend(summary_blocks(
                cfg,
                node.action(),
                node.level,
                node.lo,
                node.hi,
                &pins,
                reference.as_deref(),
            ));
            continue;
        }
        for row in &rows[span.start..span.end] {
            let mut projected=model::render_row(turn, cfg,row)?;
            unique_pairs(&mut projected,&mut ids,row)?;
            for mut msg in projected {
                if !blocks.is_empty() {
                    if msg["role"] == "user" && msg["content"].is_array() {
                        blocks.append(msg["content"].as_array_mut().unwrap());
                        msg["content"] = Value::Array(std::mem::take(&mut blocks));
                    } else {
                        output
                            .messages
                            .push(json!({"role":"user","content":std::mem::take(&mut blocks)}))
                    }
                }
                output.messages.push(msg);
            }
        }
    }
    if !blocks.is_empty() {
        output
            .messages
            .push(json!({"role":"user","content":blocks}))
    }
    Ok(output)
}

fn spans(tree: &Value, closed: &[Node]) -> Vec<Span> {
    tree["segments"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| Span {
            start: s["start"].as_u64().unwrap() as usize,
            end: s["end"].as_u64().unwrap() as usize,
            node: s["reuse"]
                .as_u64()
                .and_then(|n| closed.get(n as usize))
                .cloned(),
            attempted: false,
        })
        .collect()
}

// Separate previously claimed leaves from fresh work, without breaking a
// tool exchange. A complete old shard may still be reused from its checkpoint.
fn reservations(turn:&Turn,level:&str)->Result<HashMap<String,String>,RpcError>{
    let conn=db(&turn.core)?;
    let mut stmt=conn.prepare("SELECT source,attempt FROM summary_inputs WHERE session_id=? AND member=? AND purpose=? AND incomplete=0")?;
    let mut used=stmt.query_map(params![turn.sid,turn.member().unwrap_or(""),level],|r|Ok((r.get(0)?,r.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String,String>>>()?;
    let mut legacy=conn.prepare(if level=="l1"{
      "SELECT json_quote(id) FROM messages WHERE session_id=?1 AND seq<=(SELECT high FROM summary_legacy_ranges WHERE sid=?1 AND owner=?2 AND purpose='l1')"
    }else{
      "SELECT json_quote(id) FROM summary_nodes WHERE session_id=?1 AND id<=(SELECT high FROM summary_legacy_ranges WHERE sid=?1 AND owner=?2 AND purpose='l2')"
    })?;
    for id in legacy.query_map(params![turn.sid,turn.member().unwrap_or("")],|r|r.get::<_,String>(0))?{
        used.entry(id?).or_default();
    }
    Ok(used)
}
fn separate_claims(tree:&mut Value,rows:&[Value],used:&HashMap<String,String>)->Result<(),RpcError>{
    if used.is_empty(){return Ok(())}
    let safe=plan("plan.safe",&json!({"history":summaries::shape(rows)}))?;
    let safe:std::collections::HashSet<usize>=serde_json::from_value(safe["indexes"].clone())?;
    let mut segments=vec![];
    for s in tree["segments"].as_array().into_iter().flatten(){
        if s["summary"]!=true || !s["reuse"].is_null(){segments.push(s.clone());continue}
        let mut start=s["start"].as_u64().unwrap() as usize;
        let end=s["end"].as_u64().unwrap() as usize;
        let mut piece=s.clone();
        // Treat each indivisible group as one unit. An old tool and its
        // following result keep their shared boundary even after an edit.
        let mut first=start;
        let mut previous=None;
        for i in start+1..=end {
            if i!=end && !safe.contains(&i){continue}
            let key=rows[first..i].iter().find_map(|row|used.get(&row["id"].to_string()));
            if first!=start && key!=previous{
                piece["start"]=json!(start);piece["end"]=json!(first);
                segments.push(piece.clone());
                start=first;
            }
            first=i;
            previous=key;
        }
        piece["start"]=json!(start);piece["end"]=json!(end);
        segments.push(piece);
    }
    tree["segments"]=json!(segments);
    Ok(())
}

fn rollup_candidate(spans: &[Span], bands: &Value) -> RpcResult {
    let entries:Vec<_>=spans.iter().map(|s|json!({
            "level":s.node.as_ref().map_or(0,|n|n.level),"summary":s.node.is_some(),"verbatim":s.node.is_none(),
            "covered":s.node.as_ref().is_some_and(|n|n.covered),"attempted":s.attempted,
            "oldest":s.start,"newest":s.end-1,"tokens":s.node.as_ref().map_or(0,|n|n.cost)
        })).collect();
    let candidate = plan(
        "plan.l2",
        &json!({"entries":entries,"threshold":bands["threshold"]}),
    )?;
    Ok(candidate)
}

// Compare the same request twice. Only substitute the candidate range.
// This keeps adjacent blocks, tool deduplication and the actual tool surface.
struct Consumer<'a> {
    rows: &'a [Value],
    bands: &'a Value,
    system: &'a str,
    defs: &'a Value,
    finish: &'a (dyn Fn(Projection) -> Projection + Sync),
}
impl Consumer<'_> {
    fn compare(
        &self,
        turn: &Turn,
        cfg: &Config,
        table: &[Span],
        range: std::ops::Range<usize>,
        candidate: &Node,
    ) -> Result<(i64, i64), RpcError> {
        let mut bands = self.bands.clone();
        let start = table[range.start].start;
        let end = table[range.end - 1].end;
        // Even an early cached candidate must be assessed in its selected form.
        if candidate.level == 1 {
            bands["level1"][start] = json!(true);
        } else {
            bands["level2"][end - 1] = json!(true);
        }
        let measure = |spans: &[Span]| -> Result<(i64, Option<String>), RpcError> {
            let p = (self.finish)(render(turn, cfg, self.rows, spans, &bands)?);
            let cost = p.measure(cfg, self.system, &p.messages, self.defs)?;
            Ok((
                cost["inputTokens"]
                    .as_i64()
                    .ok_or_else(|| failed("缺少投影成本"))?,
                p.retention,
            ))
        };
        let (before, stamp) = measure(table)?;
        let mut changed = table.to_vec();
        changed.splice(
            range,
            [Span {
                start,
                end,
                node: Some(candidate.clone()),
                attempted: true,
            }],
        );
        let (after, second) = measure(&changed)?;
        if stamp != second {
            return Err(failed("保留状态已变化"));
        }
        Ok((before, after))
    }
}
async fn roll_up(
    turn: &Turn,
    cfg: &Config,
    consumer: &Consumer<'_>,
    spans: &mut Vec<Span>,
    bands: &Value,
    progress: &mut Progress<'_>,
) -> Result<(), RpcError> {
    let used=reservations(turn,"l2")?;
    let mut segment = 0;
    loop {
        turn.check()?;
        let candidate = rollup_candidate(spans, bands)?;
        let Some(start) = candidate["group"]["start"].as_u64().map(|n| n as usize) else {
            break;
        };
        let end = start + candidate["group"]["count"].as_u64().unwrap() as usize;
        let children: Vec<_> = spans[start..end]
            .iter()
            .map(|s| s.node.as_ref().unwrap().clone())
            .collect();
        if children.iter().any(|n|used.contains_key(&n.id.to_string())) &&
           children.iter().any(|n|!used.contains_key(&n.id.to_string())){
            for span in &mut spans[start..end] {
                if span.node.as_ref().is_some_and(|n|used.contains_key(&n.id.to_string())){
                    span.attempted=true;
                }
            }
            continue;
        }
        let (lo, hi) = (spans[start].start, spans[end - 1].end);
        let deps: Vec<_> = children.iter().map(|n| n.id).collect();
        let result = async {
            check_nodes(&*db(&turn.core)?, turn, &deps)?;
            segment += 1;
            progress.stage("level2", segment, None);
            let parent =
                summaries::l2(turn, cfg, &children, Some((consumer, spans, start..end))).await?;
            if parent.generation["accepted"] == false {
                return Ok(None);
            }
            publish(turn, cfg, &consumer.rows[lo..hi], parent, &deps)
                .await
                .map(Some)
        }
        .await;
        match result {
            Ok(Some(node)) if bands["level2"][hi - 1] == true => {
                spans.splice(
                    start..end,
                    [Span {
                        start: lo,
                        end: hi,
                        node: Some(node),
                        attempted: true,
                    }],
                );
            }
            other => {
                if let Err(err) = other {
                    eprintln!(
                        "[rust-worker] compaction stage=l2 sid={} error={}",
                        turn.sid, err
                    )
                }
                for span in &mut spans[start..end] {
                    span.attempted = true;
                }
            }
        }
    }
    Ok(())
}

pub(super) async fn project(
    turn: &Turn,
    cfg: &Config,
    system: &str,
    defs: &Value,
    background: bool,
) -> Result<Projection, RpcError> {
    // Authorized tool checks reload Config too. Report once per actual
    // projection, outside both the fast path and the recheck under the gate.
    for (key, default) in &cfg.percentage_defaults {
        eprintln!("[compaction] invalid_percentage field={key} using_default={default}");
    }
    let gate = turn
        .state
        .generating
        .lock()
        .unwrap()
        .entry(turn.member().unwrap_or("").to_owned())
        .or_default()
        .clone();
    // A busy worker must never delay a foreground turn below the wait gate.
    // If we do need generation, reread the published tree after acquiring it.
    let _guard = match gate.try_lock() {
        Ok(guard) => guard,
        Err(_) => {
            if !background
                && let Some(ready) = project_inner(turn, cfg, system, defs, false, false).await?
            {
                return Ok(ready);
            }
            let mut stop = turn.stop.clone();
            turn.check()?;
            tokio::select! {biased;
                _=stop.changed()=>return Err(failed("cancelled")),
                guard=gate.lock()=>guard,
            }
        }
    };
    turn.check()?;
    project_inner(turn, cfg, system, defs, background, true)
        .await?
        .ok_or_else(|| failed("missing_compaction_projection"))
}

async fn project_inner(
    turn: &Turn,
    cfg: &Config,
    system: &str,
    defs: &Value,
    background: bool,
    generate: bool,
) -> Result<Option<Projection>, RpcError> {
    let (rows, mut available, occupied_l1_floor) = {
        let conn = db(&turn.core)?;
        let rows = model::history(turn, &conn)?;
        let (available, occupied_l1_floor) = load(turn, cfg, &conn, &rows)?;
        (rows, available, occupied_l1_floor)
    };
    let history=rows.iter().map(|r|json!({"seq":r["seq"],"role":r["role"],"tools":r["toolCalls"].is_array(),"raw":raw_cost(r)})).collect::<Vec<_>>();
    let mut args = json!({"history":history,"window":cfg.window,"percent":cfg.template["compaction_threshold_percent"],
        "closed":available.iter().map(Node::descriptor).collect::<Vec<_>>(),"stale":[],"generate":false});
    let bands = plan("plan.bands", &args)?;
    let chosen = plan("plan.closed", &args)?;
    let mut closed = vec![];
    for pick in chosen["picked"].as_array().into_iter().flatten() {
        let mut node = available[pick["index"].as_u64().unwrap() as usize].clone();
        node.covered = pick["covered"] == true;
        closed.push(node);
    }
    let floor = chosen["coveredThrough"].as_i64().unwrap_or(-1).max(occupied_l1_floor);
    args["closed"] = json!(closed.iter().map(Node::descriptor).collect::<Vec<_>>());
    args["floor"] = json!(floor);
    args["rebuild"] = json!([]);
    let initial = plan("plan.tree", &args)?;
    let assignment = if background { String::new() } else { work::assignment(turn)? };
    let finish = |mut projection: Projection| {
        if !background && turn.mode() != "ordinary" {
            let instruction = if participation::waking(turn) {
                "本轮只处理接下来的跨群提醒。无需回答历史问题，用 group_react 私下收尾。".to_owned()
            } else {"请根据当前可见消息和可用工具完成本轮。".to_owned()};
            let instruction = if assignment.is_empty() { instruction }
                else { format!("{assignment}\n{instruction}") };
            projection.messages.push(json!({"role":"user","content":instruction}));
        }
        projection
    };
    let mut baseline = finish(render(turn, cfg, &rows, &spans(&initial, &closed), &bands)?);
    if rows.iter().any(|r| seq(r) <= 0) {
        return Ok(Some(baseline));
    }
    if !background {
        if !baseline.retained_ids.is_empty()
            && let Some(mid) = turn.member()
        {
            let c = db(&turn.core)?;
            let mandatory = recall::retained(&c, &turn.sid, mid)?
                .into_iter()
                .filter(|v| baseline.retained_ids.iter().any(|id| v["messageId"] == *id))
                .map(|v| json!({"role":"user","content":v["text"]}))
                .collect::<Vec<_>>();
            let mut bound = budget(cfg, system, &mandatory, defs, &cfg.thinking, 0)?;
            cfg.resolve_output(&mut bound, false);
            if bound["fits"] != true {
                return Err(failed(format!(
                    "上下文容量不足，必需原文已超出 {} tokens，可解除保留的消息 {}。",
                    bound["excessTokens"],
                    baseline.retained_ids.join("、")
                )));
            }
        }
        let mut cost = baseline.measure(cfg, system, &baseline.messages, defs)?;
        usage::forecast::prepare(
            turn,
            cfg,
            system,
            &baseline.messages,
            defs,
            &mut cost,
            "main",
            false,
        );
        let wait = plan(
            "plan.wait",
            &json!({"window":cfg.window,"projected":cost["inputTokens"],"percent":cfg.template["compaction_wait_threshold_percent"]}),
        )?;
        args["generate"] = json!(true);
        let eligible = plan("plan.tree", &args)?["shouldCompact"] == true;
        baseline.wait = json!({"eligible":eligible,"above":wait["wait"],"inputTokens":cost["inputTokens"],"localInputTokens":cost["localInputTokens"],"candidateTokens":cost["candidateTokens"],"batchThreshold":bands["threshold"],"waitThreshold":wait["threshold"]});
        if wait["wait"] != true && cost["fits"] == true {
            return Ok(Some(baseline));
        }
    }
    args["generate"] = json!(true);
    let mut tree = plan("plan.tree", &args)?;
    if tree["shouldCompact"] != true {
        return Ok(Some(baseline));
    }
    if !generate {
        return Ok(None);
    }
    let mut progress = Progress {
        turn,
        background,
        active: false,
    };
    let mut proposals = vec![];
    for choice in tree["choices"].as_array().into_iter().flatten() {
        progress.stage("seamSelection", 0, None);
        if let Ok(cuts) = summaries::seam(turn, cfg, &rows, choice).await {
            proposals.push(json!({"start":choice["start"],"cuts":cuts}))
        }
        turn.check()?;
    }
    if !proposals.is_empty() {
        args["proposals"] = json!(proposals);
        tree = plan("plan.tree", &args)?;
    }
    separate_claims(&mut tree,&rows,&reservations(turn,"l1")?)?;
    let mut table = spans(&tree, &closed);
    let total = table
        .iter()
        .enumerate()
        .filter(|(index, s)| s.node.is_none() && tree["segments"][*index]["summary"] == true)
        .count();
    let mut segment = 0;
    let consumer = Consumer {
        rows: &rows,
        bands: &bands,
        system,
        defs,
        finish: &finish,
    };
    for index in 0..table.len() {
        let span = &table[index];
        if span.node.is_some() || tree["segments"][index]["summary"] != true {
            continue;
        }
        turn.check()?;
        segment += 1;
        progress.stage("level1", segment, Some(total));
        let batch = &rows[span.start..span.end];
        let result = async {
            let (node, deps) = summaries::l1(
                turn,
                cfg,
                batch,
                &available,
                Some((&consumer, &table, index..index + 1)),
            )
            .await?;
            if node.generation["accepted"] != true {
                return Ok(None);
            }
            publish(turn, cfg, batch, node, &deps).await.map(Some)
        }
        .await;
        match result {
            Ok(Some(node)) => {
                available.push(node.clone());
                table[index].node = Some(node);
            }
            Ok(None) => {}
            Err(err) => eprintln!(
                "[rust-worker] compaction stage=l1 sid={} lo={} error={}",
                turn.sid,
                seq(&batch[0]),
                err
            ),
        }
    }
    roll_up(turn, cfg, &consumer, &mut table, &bands, &mut progress).await?;
    turn.check()?;
    let mut output = finish(render(turn, cfg, &rows, &table, &bands)?);
    output.wait = baseline.wait;
    output.check(turn)?;
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compaction_identity;

    #[tokio::test]
    async fn usage_projection_nested_images_and_capacity_recovery() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        let turn = &fixture.turn;
        let mut cfg = Config::load(&turn.core, &turn.sid, None).unwrap();
        let image = json!({"type":"image","source":{"data":"Z".repeat(8192)}});
        let mut messages = vec![
            json!({"role":"user","content":[{"type":"text","text":"L2".repeat(100)},{"type":"text","text":"L1"},image]}),
            json!({"role":"assistant","content":[{"type":"tool_use","id":"one","name":"read_image","input":{}}]}),
            json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"one","content":[image]}]}),
        ];
        let mut projection = Projection {
            markers: vec![
                Marker {
                    index: 0,
                    block: 0,
                    level: 2,
                    node_id: 55,
                },
                Marker {
                    index: 0,
                    block: 1,
                    level: 1,
                    node_id: 56,
                },
            ],
            ..Default::default()
        };
        let defs = json!([{"name":"read_image"}]);
        let before = projection
            .measure(&cfg, "system", &messages, &defs)
            .unwrap();
        assert_eq!(before["imageTokens"], 2048);
        assert_eq!(
            before["messageTokens"].as_i64().unwrap() + 2048,
            ["raw", "level1", "level2"]
                .iter()
                .map(|k| before[*k].as_i64().unwrap())
                .sum::<i64>()
        );
        let tail = messages[1..].to_vec();
        cfg.provider["base_url"] = json!("https://api.anthropic.com");
        cfg.window = before["inputTokens"].as_i64().unwrap();
        let original = messages.clone();
        let error = projection.fit(turn,&cfg,"system",&mut messages,&defs,None,"tool",None).unwrap_err();
        assert!(error.message.contains("容量不足"),"{}",error.message);
        assert_eq!(messages,original);
        assert_eq!(messages[1..], tail);
        cfg.images = false;
        let degraded = model::render_row(
            turn,
            &cfg,
            &json!({"role":"user","attachments":["missing.png"]}),
        )
        .unwrap();
        assert_eq!(degraded[0]["content"][0]["type"], "text");
        assert_eq!(
            Projection::default()
                .measure(&cfg, "", &degraded, &json!([]))
                .unwrap()["imageTokens"],
            0
        );
        turn.finish();
        forget(&turn.sid);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
    async fn queued_projection_cannot_send_after_retention_removed() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let mut fixture = SingleDisplay::new().await;
        fixture.turn.core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap().into();
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let mut turn = work_turn(core, &sid, "A");
        turn.lease["visibilitySeq"] = json!(101);
        let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
        cfg.provider = json!({"base_url":"http://127.0.0.1:0","api_key":"synthetic-gateway-test"});
        db(core).unwrap().execute(
            "INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES('pin',100,?,'user','retained',1)", [&sid]).unwrap();
        let mut p = json!({"sessionId":sid,"memberId":"A","messageId":"pin","expectedVersion":0,"retained":true});
        p["contentVersion"] = recall::rpc(core, "context.retention.get", &p, None).unwrap()["contentVersion"].clone();
        recall::rpc(core, "context.retention.set", &p, None).unwrap();
        let stamp = digest(&Value::Array(recall::retained(&db(core).unwrap(), &sid, "A").unwrap()));
        let projection = Projection { retention:Some(stamp), ..Default::default() };
        projection.check(&turn).unwrap();
        let gate = crate::gateway::Gateway::open(&core.sidecar).unwrap();
        let held = gate.hold_all_slots().await;
        let messages = vec![json!({"role":"user","content":"retained"})];
        let defs = json!([]);
        let mut cost = budget(&cfg, "", &messages, &defs, "disabled", 0).unwrap();
        cfg.resolve_output(&mut cost, false);
        let mut record = usage::Record::begin(&turn, &cfg, "main", &cost, None).unwrap();
        {
            let pending = model::request(&turn, &cfg, "", &messages, &defs, &mut record,
                || projection.check(&turn));
            tokio::pin!(pending);
            tokio::select! {
                biased;
                _ = &mut pending => panic!("request did not wait for capacity"),
                _ = std::future::ready(()) => {}
            }
            p["expectedVersion"] = json!(1);
            p["retained"] = json!(false);
            recall::rpc(core, "context.retention.set", &p, None).unwrap();
            drop(held);
            let error = pending.await.err().unwrap();
            assert!(error.message.contains("保留状态已改变"), "{}", error.message);
        }
        assert_eq!(record.data["uploaded"], false);
        turn.finish();
        forget(&sid);
        fixture.turn.finish();
        forget(&fixture.turn.sid);
    }

    #[tokio::test]
    async fn recall_persists_one_verbatim_copy_with_or_without_summary() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let mut turn = work_turn(core, &sid, "A");
        turn.lease["visibilitySeq"] = json!(101);
        let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
        cfg.names.push("read_context_source".into());
        let (rows, id, level1, level2) = {
            let c = db(core).unwrap();
            c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES ('key',100,?,'user','约定：P-54321',1)",[&sid]).unwrap();
            let rows = model::history(&turn, &c).unwrap();
            let id = rows.last().unwrap()["id"].clone();
            let leaf = recall::tests::seed_node(&c, &sid, "A", 1, &rows);
            let parent = recall::tests::seed_node(&c, &sid, "A", 2, &rows);
            c.execute(
                "INSERT INTO summary_dependencies VALUES (?,?)",
                params![parent, leaf],
            )
            .unwrap();
            (rows, id, leaf, parent)
        };
        let mut p = json!({"sessionId":sid,"memberId":"A","messageId":id,"expectedVersion":0,"retained":true});
        p["contentVersion"] =
            recall::rpc(core, "context.retention.get", &p, None).unwrap()["contentVersion"].clone();
        recall::rpc(core, "context.retention.set", &p, None).unwrap();
        let bands = json!({"level1":vec![true;rows.len()],"level2":vec![true;rows.len()]});
        let nodes = load(&turn, &cfg, &db(core).unwrap(), &rows).unwrap().0;
        let render_with = |id: i64| {
            render(
                &turn,
                &cfg,
                &rows,
                &[Span {
                    start: 0,
                    end: rows.len(),
                    node: nodes.iter().find(|n| n.id == id).cloned(),
                    attempted: false,
                }],
                &bands,
            )
            .unwrap()
        };
        for id in [0, level1, level2] {
            let view = render_with(id);
            let serialized = json!(view.messages).to_string();
            assert_eq!(serialized.matches("P-54321").count(), 1);
            assert_eq!(serialized.contains("sourceRef="), id != 0);
        }
        let view = render_with(level2);
        assert!(json!(view.messages).to_string().contains("sourceRef="));
        p["retained"] = json!(false);
        p["expectedVersion"] = json!(1);
        recall::rpc(core, "context.retention.set", &p, None).unwrap();
        assert!(view.check(&turn).is_err());
        assert!(
            !json!(render_with(level2).messages)
                .to_string()
                .contains("P-54321")
        );
        assert!(
            json!(render_with(0).messages)
                .to_string()
                .contains("P-54321")
        );
    }

    #[tokio::test]
    async fn recall_only_current_accepted_response_changes_source() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let mut old = work_turn(core, &sid, "A");
        old.lease["mode"] = json!("owner");
        let (node, token) = {
            let c = db(core).unwrap();
            c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES ('proof',100,?,'user','protected',1)",[&sid]).unwrap();
            let rows = model::history(&old, &c).unwrap();
            let node = recall::tests::seed_node(&c, &sid, "A", 1, &rows);
            (
                node,
                recall::handle(&c, &sid, "A", node, &rows).unwrap().unwrap(),
            )
        };
        let still_active = || {
            db(core)
                .unwrap()
                .query_row(
                    "SELECT active FROM context_sources WHERE source_ref=?",
                    [&token],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap()
        };
        let view = Projection {
            retention: Some(digest(&json!([]))),
            ..Default::default()
        };
        let ok = || {
            Ok(model::Output {
                reason: "end_turn".into(),
                reply: Reply {
                    text: "ok".into(),
                    ..Default::default()
                },
                calls: vec![],
                refused: vec![],
            })
        };
        recall::activate(&old, &[node]).unwrap();
        assert!(model::confirm_response(&old, &view, 0, false, Err(failed("HTTP 0"))).is_err());
        assert!(still_active());
        assert!(
            model::confirm_response(
                &old,
                &view,
                0,
                false,
                Ok(model::Output {
                    reason: "end_turn".into(),
                    reply: Reply::default(),
                    calls: vec![],
                    refused: vec![]
                })
            )
            .is_err()
        );
        assert!(still_active());
        old.finish();
        let next = work_turn(core, &sid, "A");
        assert!(!old.cancelled());
        assert!(model::confirm_response(&old, &view, 0, false, ok()).is_err());
        assert!(still_active());
        next.state
            .active
            .lock()
            .unwrap()
            .get("A")
            .unwrap()
            .send(true)
            .unwrap();
        assert!(model::confirm_response(&next, &view, 0, false, ok()).is_err());
        assert!(still_active());
        next.finish();
        let final_turn = work_turn(core, &sid, "A");
        model::confirm_response(&final_turn, &view, 0, false, ok()).unwrap();
        assert!(!still_active());
    }

    #[tokio::test]
    async fn recall_large_windows_keep_original_across_strict_boundaries() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let f = SingleDisplay::new().await;
        let core = &f.turn.core;
        let sid = tracked_group(core);
        let mut turn = work_turn(core, &sid, "A");
        turn.lease["visibilitySeq"] = json!(1000);
        let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
        cfg.names.push("read_context_source".into());
        let (mut rows, node_id) = {
            let c = db(core).unwrap();
            c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES('bound',100,?,'user','PIN-WINDOW',1)",[&sid]).unwrap();
            let rows = model::history(&turn, &c).unwrap();
            let last = rows.last().unwrap().clone();
            let id = recall::tests::seed_node(&c, &sid, "A", 1, std::slice::from_ref(&last));
            (vec![last], id)
        };
        let mut p = json!({"sessionId":sid,"memberId":"A","messageId":"bound","expectedVersion":0,"retained":true});
        p["contentVersion"] =
            recall::rpc(core, "context.retention.get", &p, None).unwrap()["contentVersion"].clone();
        recall::rpc(core, "context.retention.set", &p, None).unwrap();
        for window in [500_000, 1_000_000] {
            cfg.window = window;
            let t = window / 4;
            rows.truncate(1);
            rows.push(json!({"role":"user","seq":101,"content":"x".repeat(((t-4)*4) as usize)}));
            assert_eq!(raw_cost(&rows[1]), t);
            for crossed in [false, true] {
                if crossed {
                    rows.push(json!({"role":"user","seq":102,"content":"new turn"}))
                }
                let history:Vec<_>=rows.iter().map(|row|json!({"seq":row["seq"],"raw":raw_cost(row),"tools":false,"role":"user"})).collect();
                let bands =
                    plan("plan.bands", &json!({"window":window,"history":history})).unwrap();
                let mut spans = vec![Span {
                    start: 0,
                    end: 1,
                    attempted: false,
                    node: Some(Node {
                        id: node_id,
                        lo: 100,
                        hi: 100,
                        cost: 8,
                        level: 1,
                        covered: false,
                        generation: Value::Null,
                        identity: Value::Null,
                        structured: true,
                        text: "L1-0".into(),
                    }),
                }];
                spans.push(Span {
                    start: 1,
                    end: rows.len(),
                    node: None,
                    attempted: false,
                });
                let view = render(&turn, &cfg, &rows, &spans, &bands).unwrap();
                let out = json!(view.messages).to_string();
                assert_eq!(out.matches("PIN-WINDOW").count(), 1);
                assert_eq!(out.contains("L1-0"), crossed);
                assert_eq!(out.contains("sourceRef="), crossed);
            }
        }
    }

    #[tokio::test]
    async fn recall_large_windows_distinct_l1_and_protected_tool_round() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        for window in [500_000i64, 1_000_000] {
            let f = SingleDisplay::new().await;
            let core = &f.turn.core;
            let sid = tracked_group(core);
            let mut turn = work_turn(core, &sid, "A");
            turn.lease["visibilitySeq"] = json!(1000);
            let mut cfg = Config::load(core, &sid, Some("A")).unwrap();
            cfg.window = window;
            cfg.names.push("read_context_source".into());
            let t = window / 4;
            let cost = t / 25;
            let mut rows = Vec::new();
            let mut spans = Vec::new();
            for i in 0..26 {
                let seq = i + 100;
                let id = format!("{sid}-{seq}");
                let (row, node_id) = {
                    let c = db(core).unwrap();
                    c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES(?1,?2,?3,'user',?4,1)",params![id,seq,sid,if i==0{"PIN-ONE"}else{"other"}]).unwrap();
                    let row = model::history(&turn, &c).unwrap().pop().unwrap();
                    let node_id =
                        recall::tests::seed_node(&c, &sid, "A", 1, std::slice::from_ref(&row));
                    (row, node_id)
                };
                if i == 0 {
                    let mut p = json!({"sessionId":sid,"memberId":"A","messageId":id,"retained":true,"expectedVersion":0});
                    p["contentVersion"] = recall::rpc(core, "context.retention.get", &p, None)
                        .unwrap()["contentVersion"]
                        .clone();
                    recall::rpc(core, "context.retention.set", &p, None).unwrap();
                }
                let text = format!("L1-{i:02} {}", "x".repeat((cost * 4 - 6) as usize));
                assert_eq!(tokens(&text), cost);
                spans.push(Span {
                    start: rows.len(),
                    end: rows.len() + 1,
                    attempted: false,
                    node: Some(Node {
                        id: node_id,
                        level: 1,
                        lo: seq,
                        hi: seq,
                        cost,
                        text,
                        covered: false,
                        structured: true,
                        identity: Value::Null,
                        generation: Value::Null,
                    }),
                });
                rows.push(row);
                if i < 24 {
                    continue;
                }
                let mut request = rows.clone();
                request.push(json!({"seq":150,"role":"user","content":"y".repeat((t*4) as usize)}));
                request.push(json!({"seq":151,"role":"assistant","content":"","toolCalls":[{"name":"read_file","id":"protected","input":{},"status":"done","result":"TOOL-END"}]}));
                let history:Vec<_>=request.iter().map(|v|json!({"seq":v["seq"],"raw":raw_cost(v),"tools":v["toolCalls"].is_array(),"role":v["role"]})).collect();
                let bands =
                    plan("plan.bands", &json!({"window":window,"history":history})).unwrap();
                let mut table = spans.clone();
                table.push(Span {
                    start: rows.len(),
                    end: request.len(),
                    node: None,
                    attempted: false,
                });
                let before = render(&turn, &cfg, &request, &table, &bands).unwrap();
                let out = json!(before.messages).to_string();
                assert_eq!(out.matches("sourceRef=").count(), rows.len());
                assert_eq!(out.matches("PIN-ONE").count(), 1);
                assert_eq!(out.matches("TOOL-END").count(), 1);
                assert_eq!(out.matches("protected").count(), 2);
                assert_eq!(
                    rollup_candidate(&table, &bands).unwrap()["group"].is_object(),
                    i == 25
                );
            }
        }
    }

    #[test]
    fn recall_does_not_change_strict_l2_window_boundaries() {
        for window in [500000i64, 1000000] {
            let t = window / 4;
            let size = if window == 500000 { 5000 } else { 10000 };
            let mut entries = vec![];
            for i in 0..26 {
                entries.push(json!({"level":1,"summary":true,"covered":false,"verbatim":false,"attempted":false,"oldest":i,"newest":i,"tokens":size}));
                let result = plan("plan.l2", &json!({"entries":entries,"threshold":t})).unwrap();
                assert_eq!(result["group"].is_object(), i == 25);
            }
        }
    }

    #[test]
    fn persisted_member_summary_is_substituted_only_beyond_the_recency_floor() {
        // The first two rows together justify publication, but the first
        // row's own cost must never be added to its recency distance.
        let row = |seq: i64, role: &str, content: String| {
            let cost = raw_cost(&json!({"content":content}));
            json!({"seq":seq,"role":role,"raw":cost,"tools":false})
        };
        let mut history = vec![
            row(
                1,
                "user",
                format!("请核对清单。{}", "保留原始依据。".repeat(74)),
            ),
            row(
                2,
                "assistant",
                format!("我负责核对清单，待确认。{}", "核验资料。".repeat(72)),
            ),
            row(3, "user", "还有哪些未办事项？".into()),
        ];
        let plan_args = |history: &[Value]| json!({"window":20000,"percent":1,"generate":true,"history":history});
        let tree = plan("plan.tree", &plan_args(&history)).unwrap();
        assert_eq!(
            tree["segments"][0],
            json!({"start":0,"end":2,"summary":true,"reuse":null})
        );
        let generated = compaction_identity::decide(
            "identity.generate",
            &json!({"memberId":"a","name":"阿岚","authors":[null,"a"],
                "parts":[{"self":"你"},"负责核对清单，待确认。"]}),
        )
        .unwrap();
        let identity = compaction_identity::decide(
            "identity.restore",
            &json!({"memberId":"a","text":generated["text"],"metadata":generated["metadata"]}),
        )
        .unwrap();
        let node = Node {
            id: 1,
            lo: 1,
            hi: 2,
            level: 1,
            cost: 24,
            generation: Value::Null,
            text: generated["text"].as_str().unwrap().to_owned(),
            identity,
            structured: true,
            covered: false,
        };
        let check = |history: &[Value], expected: i64| {
            let distance = history
                .iter()
                .skip(1)
                .map(|r| r["raw"].as_i64().unwrap())
                .sum::<i64>();
            assert_eq!(distance, expected);
            let mut args = plan_args(history);
            args["closed"] = json!([node.descriptor()]);
            let bands = plan("plan.bands", &args).unwrap();
            let table = spans(
                &plan("plan.tree", &args).unwrap(),
                std::slice::from_ref(&node),
            );
            assert_eq!(table[0].selected(&bands), distance > 200);
            let reused = table[0].node.as_ref().unwrap();
            assert_eq!(reused.text, "你[阿岚]负责核对清单，待确认。");
            assert_eq!(reused.action(), "你负责核对清单，待确认。");
        };
        check(&history, 104);
        history.push(row(4, "assistant", "我负责核对清单，待确认。".into()));
        history.push(row(5, "user", "问".repeat(340)));
        check(&history, 200);
        history[4] = row(5, "user", "问".repeat(341));
        check(&history, 201);
    }
}

#[test]
fn reuse_of_provider_tool_id_preserves_both_pairs(){
    let mut seen=HashSet::new();
    for id in ["first","second"]{
        let mut msgs=vec![
            json!({"content":[{"type":"tool_use","id":"shared","name":"file"}]}),
            json!({"content":[{"type":"tool_result","tool_use_id":"shared","content":id}]})
        ];
        unique_pairs(&mut msgs,&mut seen,&json!({"id":id})).unwrap();
        assert_eq!(msgs[0]["content"][0]["id"],msgs[1]["content"][0]["tool_use_id"]);
        assert_eq!(msgs[1]["content"][0]["content"],id);
    }
    assert_eq!(seen.len(),2);
}

#[test]
fn old_reservation_only_separates_complete_exchanges(){
    let rows=vec![
        json!({"id":"one","seq":2,"role":"user"}),
        json!({"id":"two","seq":3,"role":"assistant"}),
        json!({"id":"next","seq":5,"role":"user"}),
        json!({"id":"reply","seq":7,"role":"assistant"})];
    let mut tree=json!({"segments":[{"summary":true,"start":0,"end":4,"reuse":null}]});
    let used=HashMap::from([(json!("one").to_string(),"prior".into()),(json!("two").to_string(),"prior".into())]);
    separate_claims(&mut tree,&rows,&used).unwrap();
    let spans=spans(&tree,&[]);
    assert_eq!(spans.iter().map(|s|(s.start,s.end)).collect::<Vec<_>>(),vec![(0,2),(2,4)]);
    let mut mixed=json!({"segments":[{"summary":true,"start":0,"end":4,"reuse":null}]});
    let mut rows=rows;
    rows[1]["toolCalls"]=json!([{"id":"tool"}]);
    separate_claims(&mut mixed,&rows,&HashMap::from([(json!("one").to_string(),"old".into())])).unwrap();
    assert_eq!(mixed["segments"][1]["start"],2);
}
