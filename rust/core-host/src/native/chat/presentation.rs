//! Reading projection only. Never change the public transcript or scheduling.
use super::*;

#[path="delivery.rs"]
mod delivery;
pub(super) fn attention() -> Value {
    json!({"type":"string","enum":["question","risk","correction"],"description":"仅在本次工作确有问题需用户回答、风险或纠错时附上。提醒合并显示，原话仍在过程里。"})
}
pub(super) fn audience() -> Value {
    json!({"type":"string","enum":["user","group"],"description":"两种发言都公开，工作期间由实际交付记录决定展示位置。给用户的结论、提问、纠错、风险、阻塞或需决定的事项选 user。仅成员间分工、交接或同步进展选 group，可在过程里查看。"})
}
pub(super) fn detail(turn: &Turn, call: &Value, source: &str) -> Value {
    json!({"source":source,"author":turn.member(),"stepId":turn.lease["stepId"].as_str().unwrap_or(&turn.run_id),
        "attemptId":turn.lease["attemptId"],"attention":call["input"]["attention"],"workSeq":call["workSeq"],"workId":if matches!(source,"claim"|"submit"){&call["workId"]}else{&Value::Null},"call":call["id"],"audience":call["input"]["audience"]})
}

// Old receipts must identify exactly one delivered message and its original work step.
// Queue tickets are deliberately not receipts.
const PUBLIC: &str = "
WITH sends(client) AS (
 SELECT e.client_send_id FROM json_each(?2) j JOIN group_task_evidence e
 ON e.group_id=?1 AND e.kind='publicMessages' AND e.ref=CAST(j.value AS TEXT)
 UNION SELECT value FROM json_each(?3) WHERE type='text'
)
SELECT e.client_send_id,e.id,m.seq,m.author,m.attachments,e.detail,t.status,
 CASE WHEN e.detail IS NULL THEN (
 SELECT CASE WHEN count(*)=1 THEN json_object('author',w.actor,'source',w.action,'stepId',json_extract(w.turn_key,'$[1]')) END
 FROM work_events w WHERE w.sid=?1 AND json_valid(w.turn_key) AND json_valid(w.result) AND w.actor=m.author AND w.action IN ('claim','submit')
 AND json_extract(w.turn_key,'$[0]')=e.client_send_id AND json_extract(w.result,'$.messageDelivery.status')='published'
 AND json_extract(w.result,'$.messageDelivery.seq')=m.seq
 AND EXISTS(SELECT 1 FROM group_task_evidence x JOIN messages r ON r.session_id=x.group_id AND r.seq=CAST(x.ref AS INTEGER)
 WHERE x.group_id=?1 AND x.client_send_id=e.client_send_id AND x.kind='workEvents' AND r.visibility='work-event'
 AND json_valid(r.content) AND r.author=m.author AND json_extract(r.content,'$.stepId')=json_extract(w.turn_key,'$[1]')
 AND json_extract(r.content,'$.action')=w.action AND json_extract(r.content,'$.workId')=json_extract(w.result,'$.id'))
 ) END,
 (SELECT count(*) FROM group_task_evidence x WHERE x.group_id=?1 AND x.kind='publicMessages' AND x.ref=e.ref),
 (SELECT r.client_send_id FROM send_receipts r WHERE r.session_id=?1 AND r.kind='group'
  AND r.user_seq=CASE WHEN json_valid(e.detail) THEN json_extract(e.detail,'$.answeredSeq') END LIMIT 1)
 FROM sends JOIN group_tasks t ON t.group_id=?1 AND t.client_send_id=sends.client
 JOIN group_task_evidence e ON e.group_id=?1 AND e.client_send_id=sends.client AND e.kind='publicMessages'
 JOIN messages m ON m.session_id=?1 AND m.seq=CAST(e.ref AS INTEGER) AND m.visibility='public' AND m.role='assistant'
 WHERE m.author IS NOT NULL ORDER BY e.id";

fn classify(detail: &Value, attachments: bool) -> &'static str {
    if attachments {
        return "attachment";
    }
    if detail["forced"] == true {
        return "forced";
    }
    if detail["answeredSeq"].is_i64() {
        return "answer";
    }
    match detail["audience"].as_str() {
        Some("user") => "user",
        Some("group") => "collaboration",
        _ if detail["audience"].is_null()
            && detail["edited"] != true
            && matches!(detail["source"].as_str(), Some("submit" | "claim")) =>
        {
            "note"
        }
        _ => "ordinary",
    }
}

fn place(rows: &mut [Value], status: &str) {
    let running = matches!(status, "accepted" | "running" | "queued");
    let last_answer = rows
        .iter()
        .filter(|v| v["answeredSeq"].is_null())
        .filter(|v| {
            matches!(v["reason"].as_str(), Some("attachment" | "forced"))
                || (v["reason"] == "user" && v["source"] == "reply")
        })
        .filter_map(|v| v["order"].as_i64())
        .max();
    let has_other = rows
        .iter()
        .any(|v| v["source"] != "claim" || v["edited"] == true || v["reason"] == "user");
    for v in rows {
        let candidate = matches!(v["reason"].as_str(), Some("note" | "collaboration"));
        let claim = v["source"] == "claim" && v["edited"] != true;
        let covered = status == "completed"
            && last_answer
                .zip(v["order"].as_i64())
                .is_some_and(|(end, n)| n < end);
        let fold = candidate && (running || covered || claim && has_other);
        if candidate && !fold {
            v["reason"] = json!("preserve_result")
        }
        v["position"] = json!(if fold { "process" } else { "main" });
        v["pending"] = json!(running);
    }
}

pub(in crate::native) fn annotate(
    db: &Connection,
    sid: &str,
    page: &mut [Value],
    refresh: &Value,
) -> Value {
    match project(db, sid, page, refresh) {
        Ok(value) => value,
        Err(e) => {
            eprintln!("group presentation unavailable (code {})", e.code);
            json!({})
        }
    }
}
pub(in crate::native) fn has_folded(db: &Connection, sid: &str, send: &str) -> bool {
    annotate(db, sid, &mut [], &json!([send]))
        .as_object()
        .is_some_and(|map| map.values().any(|v| v["position"] == "process"))
}

fn project(db: &Connection, sid: &str, page: &mut [Value], refresh: &Value) -> RpcResult {
    let seqs: Vec<_> = page.iter().filter_map(|m| m["seq"].as_i64()).collect();
    let mut extra = refresh.as_array().cloned().unwrap_or_default();
    extra.extend(
        page.iter()
            .filter(|m| m["role"] == "user" && m["clientSendId"].is_string())
            .map(|m| m["clientSendId"].clone()),
    );
    let mut sends: HashMap<String, (String, Vec<Value>)> = HashMap::new();
    let mut query = db.prepare_cached(PUBLIC)?;
    let mut cursor = query.query(params![
        sid,
        json!(seqs).to_string(),
        json!(extra).to_string()
    ])?;
    while let Some(r) = cursor.next()? {
        let send: String = r.get(0)?;
        let author: String = r.get(3)?;
        let mut d: Value = r
            .get::<_, Option<String>>(5)?
            .or(r.get(7)?)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if r.get::<_, i64>(8)? != 1 {
            continue;
        }
        if d["author"] != author
            || d["stepId"].as_str().is_none_or(str::is_empty)
            || !matches!(
                d["source"].as_str(),
                Some("claim" | "submit" | "progress" | "reply")
            )
        {
            d = Value::Null;
        }
        let attachments = r.get::<_, Option<String>>(4)?.is_some_and(|s| s != "[]");
        let v = json!({"clientSendId":send,"order":r.get::<_,i64>(1)?,"seq":r.get::<_,i64>(2)?,
            "answeredClientSendId":r.get::<_,Option<String>>(9)?,"source":d["source"],"audience":d["audience"].as_str().filter(|s|matches!(*s,"user"|"group")),"forced":d["forced"]==true,"stepId":d["stepId"],"answeredSeq":d["answeredSeq"],"edited":d["edited"]==true,
            "actor":author,"workId":d["workId"],"workSeq":d["workSeq"],"attemptId":d["attemptId"],"notice":d["attention"],"reason":classify(&d,attachments)});
        sends.entry(send).or_insert((r.get(6)?, vec![])).1.push(v);
    }
    let mut processes = std::collections::HashSet::new();
    let mut by_seq = json!({});
    let mut updates = json!({});
    for (send, (status, mut rows)) in sends {
        place(&mut rows, &status);
        delivery::apply(db,sid,&send,&mut rows)?;
        let requested = refresh
            .as_array()
            .is_some_and(|a| a.iter().any(|s| s == &send));
        let mut reminders=Vec::new();
        for v in &rows{
            if v["position"]=="process" && v["attention"].is_string() && !reminders.contains(&v["actor"]){
                reminders.push(v["actor"].clone());
            }
        }
        let first = rows
            .iter()
            .filter(|v| v["position"] == "process")
            .filter_map(|v| v["seq"].as_i64())
            .min();
        if first.is_some() {
            processes.insert(send.clone());
        }
        for mut v in rows {
            v.as_object_mut().unwrap().retain(|k,_| !matches!(k.as_str(),"actor"|"notice"|"workId"));
            if !reminders.is_empty(){v["reminders"]=json!(reminders)}
            if let Some(seq) = first {
                v["firstFolded"] = json!(seq);
            }
            let key = v["seq"].to_string();
            if requested {
                updates[&key] = v.clone()
            }
            by_seq[&key] = v;
        }
    }
    for m in page {
        if m["role"]=="user" && let Some(send)=m["clientSendId"].as_str()
            && !by_seq.as_object().unwrap().values().any(|v|v["clientSendId"]==send && v["position"]=="main" && v["source"]!="claim")
            && db.query_row("SELECT EXISTS(SELECT 1 FROM group_tasks t
               JOIN group_task_evidence e ON t.group_id=e.group_id AND t.client_send_id=e.client_send_id
               JOIN messages a ON a.session_id=t.group_id AND a.seq=CAST(e.ref AS INTEGER)
               JOIN group_work w ON w.sid=t.group_id AND w.id=CASE WHEN json_valid(a.content) THEN json_extract(a.content,'$.workId') END
               WHERE t.group_id=?1 AND t.client_send_id=?2 AND t.status='completed' AND e.kind='workEvents'
               AND a.visibility='work-event' AND w.state='done' AND json_extract(a.content,'$.action')='confirm'
               AND NOT EXISTS(SELECT 1 FROM group_task_evidence p WHERE p.group_id=?1 AND p.client_send_id=?2 AND p.kind='publicMessages'
                  AND coalesce(CASE WHEN json_valid(p.detail) THEN json_extract(p.detail,'$.source') END,'')!='claim'))",
               params![sid,send],|r|r.get::<_,bool>(0))?{
                m["missingDelivery"]=json!(true);
        }
        if m["role"] == "user"
            && m["clientSendId"]
                .as_str()
                .is_some_and(|s| processes.contains(s))
        {
            m["hasProcess"] = json!(true);
        }
        let key = m["seq"].to_string();
        if by_seq[&key].is_object() {
            m["presentation"] = by_seq[&key].take()
        }
    }
    Ok(updates)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protect_answers_and_ambiguous_deliveries() {
        let cases = [
            (json!({"source":"claim"}), "note"),
            (json!({"source":"submit","edited":true}), "ordinary"),
            (json!({"source":"submit","audience":"oops"}), "ordinary"),
            (
                json!({"source":"reply","audience":"group","forced":true}),
                "forced",
            ),
            (
                json!({"source":"reply","audience":"group","answeredSeq":99}),
                "answer",
            ),
            (json!({"source":"progress","audience":"user"}), "user"),
            (json!({"source":"reply"}), "ordinary"),
            (
                json!({"source":"reply","edited":true,"audience":"group"}),
                "collaboration",
            ),
        ];
        for (d, expected) in cases {
            assert_eq!(classify(&d, false), expected);
            assert_eq!(classify(&d, true), "attachment");
        }
        let mut rows = vec![json!({"source":"claim","order":1,"reason":"note"})];
        place(&mut rows, "completed");
        assert_eq!(rows[0]["position"], "main");
        let mut threaded = vec![
            json!({"source":"submit","reason":"note","order":1}),
            json!({"source":"reply","reason":"forced","answeredSeq":32,"order":2}),
        ];
        place(&mut threaded, "completed");
        assert!(threaded.iter().all(|m| m["position"] == "main"));
        for status in ["completed", "failed", "cancelled", "running"] {
            let mut rows = vec![
                json!({"source":"reply","order":1,"reason":"user"}),
                json!({"source":"submit","order":2,"reason":"note"}),
                json!({"source":"reply","order":3,"reason":"ordinary"}),
                json!({"source":"reply","order":4,"reason":"collaboration"}),
            ];
            let mut complete = rows.clone();
            place(&mut rows, status);
            assert_eq!(rows[2]["position"], "main");
            assert_eq!(rows[1]["position"] == "process", status == "running");
            complete.push(json!({"source":"reply","order":5,"reason":"user"}));
            place(&mut complete, status);
            assert_eq!(
                complete[3]["position"] == "process",
                matches!(status, "running" | "completed")
            );
        }
    }
}
