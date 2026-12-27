//! Join immutable host receipts. Never classify by body, clock or self-reported audience.
use super::*;

#[derive(Default)]
struct History {
    events: Vec<Value>,
    steps: Vec<Value>,
    routes: Vec<Value>,
}

pub(super) fn apply(
    db: &Connection,
    sid: &str,
    send: &str,
    rows: &mut [Value],
) -> Result<(), RpcError> {
    let mut stmt=db.prepare_cached("
        SELECT e.kind,e.id,e.ref,coalesce(m.content,e.detail),m.author,w.state,w.title,
          CASE WHEN json_valid(m.content) AND json_extract(m.content,'$.action') IN ('confirm','complete') THEN
            NOT EXISTS (SELECT 1 FROM messages newer WHERE newer.session_id=e.group_id
              AND newer.seq>m.seq AND newer.visibility='work-event'
              AND CASE WHEN json_valid(newer.content) THEN json_extract(newer.content,'$.workId') END=json_extract(m.content,'$.workId'))
          END
        FROM group_task_evidence e
        LEFT JOIN messages m ON e.kind='workEvents' AND m.session_id=e.group_id
          AND m.seq=CAST(e.ref AS INTEGER) AND m.visibility='work-event'
        LEFT JOIN group_work w ON w.sid=e.group_id AND w.id=CASE WHEN json_valid(m.content) THEN json_extract(m.content,'$.workId') END
        WHERE e.group_id=?1 AND e.client_send_id=?2 AND e.kind IN ('workEvents','steps','routingDecisions')
        ORDER BY e.id")?;
    let mut cursor = stmt.query(params![sid, send])?;
    let mut h = History::default();
    while let Some(r) = cursor.next()? {
        let Some(mut obj) = r
            .get::<_, Option<String>>(3)?
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .filter(Value::is_object)
        else {
            continue;
        };
        obj["order"] = json!(r.get::<_, i64>(1)?);
        match r.get::<_, String>(0)?.as_str() {
            "workEvents"
                if obj["clientSendId"] == send
                    && obj["workId"].is_string()
                    && obj["actor"] == json!(r.get::<_, Option<String>>(4)?) =>
            {
                obj["seq"] = json!(r.get::<_, String>(2)?.parse::<i64>().ok());
                obj["current"] = json!(r.get::<_, Option<String>>(5)?);
                obj["title"] = json!(r.get::<_, Option<String>>(6)?);
                obj["latest"] = json!(r.get::<_, Option<bool>>(7)?);
                h.events.push(obj);
            }
            "steps"
                if obj["clientSendId"] == send && obj["attemptId"] == r.get::<_, String>(2)? =>
            {
                h.steps.push(obj)
            }
            "routingDecisions" => h.routes.push(obj),
            _ => {}
        }
    }
    // A current completion is an owner decision, not a legacy confirmation.
    // Link it only to an earlier report by the current execution, from this
    // very send. The owner reply must never replace that report.
    if h.events.iter().any(|e| e["action"] == "complete") {
        let mut evidence=db.prepare_cached("SELECT r.seq,g.member,g.scope FROM group_work w
          JOIN work_grants g ON g.execution=w.execution AND g.work=w.id AND g.member=w.runner
          JOIN work_reports r ON r.execution=g.execution
          JOIN messages m ON m.session_id=w.sid AND m.seq=r.seq AND m.visibility='public' AND m.author=g.member
          JOIN group_tasks t ON t.group_id=w.sid AND t.client_send_id=?2 AND t.status='completed'
          JOIN group_task_evidence e ON e.group_id=t.group_id AND e.client_send_id=t.client_send_id
            AND e.kind='publicMessages' AND e.ref=CAST(r.seq AS TEXT)
          WHERE w.sid=?1 AND w.id=?3 AND w.state='done' AND g.live=0 AND g.same_instance=1
            AND g.claim_seq IS NOT NULL AND g.claim_seq<r.seq AND r.seq<?4 AND e.id<?5
            AND NOT EXISTS(SELECT 1 FROM work_audit a LEFT JOIN work_proofs p ON p.audit=a.seq
               WHERE a.execution=g.execution AND (a.sid<>w.sid OR a.member<>g.member
                 OR a.decision NOT IN ('finished','exempt') OR p.outcome IS NOT 'ok'))")?;
        for event in h.events.iter_mut().filter(|e| e["action"] == "complete") {
            let mut found = evidence.query(params![
                sid,
                send,
                event["workId"].as_str(),
                event["seq"].as_i64(),
                order(event)
            ])?;
            event["reported"] = json!(false);
            while let Some(record) = found.next()? {
                let seq = record.get::<_, i64>(0)?;
                let runner = record.get::<_, String>(1)?;
                let scope = record.get::<_, String>(2)?;
                if event["runner"] == runner
                    && unique(h.steps.iter().filter(|s| s["publicSeq"] == seq)).is_some_and(|s| {
                        s["memberId"] == runner
                            && s["requestId"] == scope
                            && s["status"] == "replied"
                            && order(s) < order(event)
                    })
                {
                    event["reported"] = json!(true);
                    break;
                }
            }
        }
    }
    h.assign(rows);
    // New reports are anchored to the actual public message, not a later
    // decision about the task. The legacy path above only reads old events.
    let mut reports=db.prepare_cached("SELECT g.work,r.seq,g.member,
            t.status='completed' AND g.live=0 AND g.claim_seq IS NOT NULL AND NOT EXISTS(
                SELECT 1 FROM work_audit a WHERE a.execution=g.execution AND a.decision IN ('started','unknown'))
        FROM work_reports r
        JOIN work_grants g ON g.execution=r.execution JOIN group_work w ON w.id=g.work
        JOIN group_tasks t ON t.group_id=w.sid AND t.client_send_id=?2
        JOIN group_task_evidence e ON e.group_id=t.group_id AND e.client_send_id=t.client_send_id
          AND e.kind='publicMessages' AND e.ref=CAST(r.seq AS TEXT)
        WHERE w.sid=?1")?;
    let mut matches = reports.query(params![sid, send])?;
    while let Some(record) = matches.next()? {
        let seq = record.get::<_, i64>(1)?;
        let Some(v) = rows.iter_mut().find(|v| v["seq"] == seq) else {
            continue;
        };
        if v["source"] != "reply" || v["actor"] != record.get::<_, String>(2)? {
            continue;
        }
        // The claim may have been folded with its step. Restore the actual
        // delivered answer, independently of the model's audience hint.
        v["position"] = json!("main");
        if !record.get::<_, bool>(3)?
            || protected(v)
            || v["notice"].is_string()
            || v["audience"] == "group"
            || !h
                .step(v)
                .is_some_and(|s| s["publicSeq"] == seq && s["status"] == "replied")
        {
            continue;
        }
        v["delivery"] = json!([{"workId":record.get::<_,String>(0)?,"report":seq}]);
        v["reason"] = json!("delivery");
    }
    Ok(())
}

fn unique<T>(mut it: impl Iterator<Item = T>) -> Option<T> {
    it.next().filter(|_| it.next().is_none())
}
fn order(v: &Value) -> i64 {
    v["order"].as_i64().unwrap_or_default()
}
fn same(a: &Value, b: &Value) -> bool {
    a["stepId"].is_string()
        && a["stepId"] == b["stepId"]
        && a["actor"] == b["actor"]
        && a["actor"].is_string()
        && a["attemptId"] == b["attemptId"]
}
fn protected(v: &Value) -> bool {
    v["forced"] == true || v["answeredSeq"].is_number() || v["reason"] == "attachment"
}
impl History {
    fn step(&self, v: &Value) -> Option<&Value> {
        unique(self.steps.iter().filter(|s| {
            s["stepId"] == v["stepId"]
                && s["memberId"] == v["actor"]
                && (v["attemptId"].is_null() || v["attemptId"] == s["attemptId"])
        }))
    }
    fn valid_confirmation(&self, c: &Value) -> bool {
        c["action"] == "confirm"
            && c["state"] == "done"
            && c["seq"].is_i64()
            && c["current"] == "done"
            && c["latest"] == true
            && !self
                .events
                .iter()
                .any(|e| e["workId"] == c["workId"] && order(e) > order(c))
    }
    fn closing(&self, s: &Value, reply_order: i64) -> bool {
        if let Some(r) = s["routed"].as_bool() {
            return !r;
        }
        // Older owner routes were recorded directly before the completed step.
        let routes = self.routes.iter().filter(|r| {
            r["ownerMemberId"] == s["memberId"]
                && r["triggerSeq"] == s["triggerSeq"]
                && (r["stepId"].is_null() || r["attemptId"] == s["attemptId"])
        });
        let related: Vec<_> = routes
            .filter(|r| order(r) > reply_order && order(r) < order(s))
            .collect();
        related.len() == 1
            && related[0]["selectedMemberIds"]
                .as_array()
                .is_some_and(Vec::is_empty)
    }
    fn assign(&self, rows: &mut [Value]) {
        let mut missing = Vec::new();
        for v in rows.iter_mut() {
            let related: Vec<_> = self.events.iter().filter(|e| same(v, e)).collect();
            if related.is_empty() {
                if v["attemptId"].is_string() {
                    v["position"] = json!("main")
                }
                let routed = self.step(v).is_some_and(|s| {
                    s["status"] == "replied"
                        && s["publicSeq"] == v["seq"]
                        && s["routed"] == true
                        && work::FOLLOWUP_KEYS.iter().any(|key| {
                            s[*key].as_array().is_some_and(|ids| {
                                self.events
                                    .iter()
                                    .any(|e| ids.contains(&e["workId"]) && order(e) < order(v))
                            })
                        })
                });
                if !routed {
                    continue;
                }
            }
            v["position"] = json!("main");
            if protected(v) {
                continue;
            }
            if v["attemptId"].is_null() && self.step(v).is_none() {
                continue;
            }
            if matches!(
                v["notice"].as_str(),
                Some("risk" | "question" | "correction")
            ) {
                v["attention"] = v["notice"].clone();
            }
            if related
                .iter()
                .any(|e| matches!(e["action"].as_str(), Some("fail" | "cancel" | "reject")))
                || self
                    .step(v)
                    .is_some_and(|s| matches!(s["status"].as_str(), Some("failed" | "cancelled")))
            {
                continue;
            }
            if v["source"] == "reply"
                && v["attention"].is_null()
                && related.iter().any(|e| {
                    matches!(
                        e["action"].as_str(),
                        Some("confirm" | "complete" | "withdraw")
                    )
                })
            {
                // Mixed-purpose answers are readable, but cannot cover another delivery.
                let confirmed_elsewhere = self.step(v).is_some_and(|s| s["routed"] == true)
                    && related
                        .iter()
                        .all(|e| self.valid_confirmation(e) && order(e) < order(v));
                let reported = !related.is_empty()
                    && self.step(v).is_some_and(|s| {
                        s["publicSeq"] == v["seq"]
                            && s["status"] == "replied"
                            && s["routed"] == false
                    })
                    && related.iter().all(|e| {
                        e["action"] == "complete"
                            && e["state"] == "done"
                            && e["latest"] == true
                            && e["current"] == "done"
                            && e["reported"] == true
                            && order(e) < order(v)
                            && e["seq"]
                                .as_i64()
                                .zip(v["seq"].as_i64())
                                .is_some_and(|(a, b)| a < b)
                    });
                v["reason"] = if confirmed_elsewhere || reported {
                    json!("reply")
                } else {
                    json!("unverified")
                };
                continue;
            }
            v["position"] = json!("process");
            v["reason"] = json!("work");
        }
        for (i, c) in self
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| e["action"] == "confirm" && e["state"] == "done")
        {
            let id = &c["workId"];
            let final_row = self
                .step(c)
                .filter(|s| s["status"] == "replied" && s["answeredSeq"].is_null())
                .filter(|_| {
                    self.events.iter().filter(|e| same(e, c)).all(|e| {
                        (matches!(e["action"].as_str(), Some("confirm" | "claim" | "submit"))
                            || (e["automatic"] == true
                                && e["action"] == "publish"
                                && e["workId"] == c["workId"]))
                            && self.events.iter().any(|other| {
                                same(other, c)
                                    && other["workId"] == e["workId"]
                                    && other["action"] == "confirm"
                            })
                    })
                })
                .and_then(|s| {
                    unique(
                        rows.iter()
                            .enumerate()
                            .filter(|(_, v)| {
                                same(v, c)
                                    && v["seq"] == s["publicSeq"]
                                    && v["source"] == "reply"
                                    && v["answeredSeq"].is_null()
                                    && v["attention"].is_null()
                                    && self.closing(s, order(v))
                                    && (order(c) < order(v)
                                        || (c["automatic"] == true
                                            && c["deliverySeq"].is_i64()
                                            && c["deliverySeq"] == v["seq"]
                                            && order(c) < order(s)))
                                    && order(v) < order(s)
                            })
                            .map(|(k, _)| k),
                    )
                });
            if !self.valid_confirmation(c) {
                // A new lifecycle supersedes a pure closing answer. Keep mixed,
                // protected and partially valid answers where they are.
                if let Some(k) = final_row
                    && !protected(&rows[k])
                    && self
                        .events
                        .iter()
                        .filter(|e| same(e, c) && e["action"] == "confirm")
                        .all(|e| {
                            e["latest"] == false
                                || self.events.iter().any(|next| {
                                    next["workId"] == e["workId"] && order(next) > order(e)
                                })
                        })
                {
                    rows[k]["position"] = json!("process");
                    rows[k]["reason"] = json!("superseded");
                }
                continue;
            }
            // A confirm can commit while its owner is still writing the answer.
            // Until speech has drained, there is no basis for a fallback.
            if self.step(c).is_none() && rows.iter().any(|v| v["pending"] == true) {
                continue;
            }
            let Some(sub) = self.events[..i]
                .iter()
                .rev()
                .find(|e| &e["workId"] == id)
                .filter(|e| e["action"] == "submit" && e["state"] == "submitted")
            else {
                missing.push(id);
                continue;
            };
            let selected = final_row.or_else(|| {
                unique(
                    rows.iter()
                        .enumerate()
                        .filter(|(_, v)| {
                            same(v, sub)
                                && v["source"] == "submit"
                                && order(v) > order(sub)
                                && v["answeredSeq"].is_null()
                                && v["attention"].is_null()
                                && self.step(sub).is_some_and(|s| {
                                    matches!(s["status"].as_str(), Some("passed" | "replied"))
                                        && order(v) < order(s)
                                })
                                && (v["workId"].is_null() || v["workId"] == *id)
                                && (if let Some(n) = v["workSeq"].as_i64() {
                                    sub["seq"] == n
                                } else {
                                    self.events
                                        .iter()
                                        .filter(|e| {
                                            same(e, sub)
                                                && e["action"] == "submit"
                                                && (v["workId"].is_null()
                                                    || v["workId"] == e["workId"])
                                        })
                                        .count()
                                        == 1
                                })
                        })
                        .map(|(k, _)| k),
                )
            });
            if let Some(k) = selected {
                let v = &mut rows[k];
                v["position"] = json!("main");
                v["reason"] = json!("delivery");
                if !v["delivery"].is_array() {
                    v["delivery"] = json!([])
                }
                v["delivery"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"workId":id,"submit":sub["seq"],"confirm":c["seq"]}));
                if final_row.is_some()
                    && self.events.iter().any(|e| {
                        same(e, c) && e["action"] == "confirm" && !self.valid_confirmation(e)
                    })
                {
                    v["partial"] = json!(true);
                    v["validTitles"] = json!(
                        self.events
                            .iter()
                            .filter(|e| same(e, c) && self.valid_confirmation(e))
                            .filter_map(|e| e["title"].as_str())
                            .collect::<Vec<_>>()
                    );
                }
            } else {
                missing.push(id)
            }
        }
        for v in rows.iter_mut() {
            if v["reason"] == "work"
                && v["source"] != "claim"
                && self.events.iter().any(|e| {
                    same(v, e)
                        && (missing.contains(&&e["workId"])
                            || (v["pending"] != true
                                && matches!(
                                    e["current"].as_str(),
                                    Some("failed" | "cancelled") | None
                                )))
                })
            {
                v["position"] = json!("main");
                v["reason"] = json!("unverified");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(action: &str, id: &str, step: &str, n: i64) -> Value {
        json!({"workId":id,"action":action,"actor":step,"stepId":step,"seq":n,"order":n,"current":"done","latest":true,"title":id,
            "state":match action{"confirm"=>"done","submit"=>"submitted","claim"=>"active",_=>"open"}})
    }
    fn step(id: &str, seq: i64) -> Value {
        json!({"stepId":id,"memberId":id,"publicSeq":seq,"status":"replied","order":seq+1,"triggerSeq":924,"routed":false})
    }
    fn row(id: &str, n: i64, source: &str) -> Value {
        json!({"actor":id,"stepId":id,"seq":n,"order":n,"source":source,"audience":"user","position":"main","reason":"user"})
    }
    #[test]
    fn current_summary_requires_all_prior_reports_and_a_unique_closing_step() {
        let mut h = History::default();
        h.steps.push(step("leader", 25));
        let render = |h: &History| {
            let mut rows = vec![row("leader", 25, "reply")];
            h.assign(&mut rows);
            assert!(rows[0]["delivery"].is_null());
            rows.remove(0)["reason"].clone()
        };
        for (n, id) in [(10, "red"), (14, "blue"), (21, "green")] {
            let mut e = event("complete", id, "leader", n);
            e["state"] = json!("done");
            e["reported"] = json!(true);
            h.events.push(e);
            assert_eq!(render(&h), "reply");
        }
        let old = h.events[1].clone();
        for (key, val) in [
            ("reported", json!(false)),
            ("action", json!("withdraw")),
            ("latest", json!(false)),
            ("current", json!("active")),
            ("seq", json!(27)),
            ("order", json!(26)),
        ] {
            h.events[1][key] = val;
            assert_eq!(render(&h), "unverified");
            h.events[1] = old.clone();
        }
        h.steps[0]["routed"] = json!(true);
        assert_eq!(render(&h), "unverified");
        h.steps[0]["routed"] = json!(false);
        h.steps.push(step("leader", 25));
        let mut tagged = row("leader", 25, "reply");
        tagged["attemptId"] = json!("A");
        for e in &mut h.events {
            e["attemptId"] = json!("A");
        }
        for s in &mut h.steps {
            s["attemptId"] = json!("A");
        }
        h.assign(std::slice::from_mut(&mut tagged));
        assert_eq!(tagged["reason"], "unverified");
    }
    #[test]
    fn reports_bind_to_the_current_grant_public_member_and_send() {
        use crate::native::{
            chat::tests::{Scratch, tracked_group},
            fixture,
        };
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = tracked_group(&core);
        let mut conn = db(&core).unwrap();
        conn.execute(
            "UPDATE group_tasks SET status='completed' WHERE group_id=?",
            [&sid],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
           VALUES('job',?,'review','A','done','B','exec',1)",
            [&sid],
        )
        .unwrap();
        conn.execute_batch("INSERT INTO work_grants(execution,work,member,claim_seq,scope,live,started_at,ended_at) VALUES('exec','job','B',2,'scope',0,1,3);
           INSERT INTO work_reports VALUES('exec',3);").unwrap();
        let mut completion = event("complete", "job", "A", 4);
        completion["state"] = json!("done");
        completion["clientSendId"] = json!("task");
        completion["runner"] = json!("B");
        completion["attemptId"] = json!("A");
        for (seq, role, body, visibility) in [
            (3, "B", "result".into(), "public"),
            (4, "A", completion.to_string(), "work-event"),
            (5, "A", "summary".into(), "public"),
        ] {
            conn.execute(
                "INSERT INTO messages(id,seq,session_id,role,author,content,visibility,created_at)
              VALUES(?,?,?,'assistant',?,?,?,1)",
                params![new_id(), seq, sid, role, body, visibility],
            )
            .unwrap();
        }
        let detail = |who: &str, n: i64| {
            let mut s = step(who, n);
            s["clientSendId"] = json!("task");
            s["attemptId"] = json!(who);
            s["requestId"] = json!("scope");
            s.to_string()
        };
        for (kind, key, value) in [
            ("publicMessages", "3", None),
            ("steps", "B", Some(detail("B", 3))),
            ("workEvents", "4", None),
            ("publicMessages", "5", None),
            ("steps", "A", Some(detail("A", 5))),
        ] {
            conn.execute(
                "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail)
              VALUES(?,'task',?,?,?)",
                params![sid, kind, key, value],
            )
            .unwrap();
        }
        let reason = |db: &Connection| {
            let mut answer = row("A", 5, "reply");
            answer["attemptId"] = json!("A");
            answer["order"] = json!(
                db.query_row(
                    "SELECT id FROM group_task_evidence WHERE kind='publicMessages' AND ref='5'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap()
            );
            apply(db, &sid, "task", std::slice::from_mut(&mut answer)).unwrap();
            answer["reason"].clone()
        };
        assert_eq!(reason(&conn), "reply");
        conn.execute_batch(
            "INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
            SELECT sid,'B','run','read','read_file',id,'exec','work','finished',2 FROM group_work;
            INSERT INTO work_proofs(audit,kind,target,source,batch,outcome)
            SELECT seq,'read','document','local','batch','ok' FROM work_audit;",
        )
        .unwrap();
        assert_eq!(reason(&conn), "reply");
        conn.execute("UPDATE work_audit SET decision='exempt'", [])
            .unwrap();
        assert_eq!(reason(&conn), "reply");
        for bad in [
            "UPDATE work_grants SET same_instance=0",
            "UPDATE work_audit SET decision='started'",
            "UPDATE work_audit SET decision='exempt_running'",
            "UPDATE work_proofs SET outcome='pending'",
            "UPDATE work_proofs SET outcome='failed'",
            "DELETE FROM work_proofs",
            "UPDATE group_work SET execution='reassigned'",
            "UPDATE work_grants SET live=1",
            "UPDATE work_grants SET scope='another-send'",
            "UPDATE messages SET author='A' WHERE seq=3",
            "DELETE FROM group_task_evidence WHERE kind='publicMessages' AND ref='3'",
            "DELETE FROM work_reports",
            "UPDATE group_tasks SET status='failed'",
            "INSERT INTO work_audit(sid,member,run,call_id,tool,execution,policy,decision,at)
             SELECT sid,'B','r','call','read_file','exec','work','unknown',10 FROM group_work",
            "INSERT INTO work_audit(sid,member,run,call_id,tool,execution,policy,decision,at)
             SELECT sid,'B','r','call','read_file','exec','work','tool_error',10 FROM group_work",
        ] {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(bad).unwrap();
            assert_eq!(reason(&tx), "unverified", "{bad}");
        }
    }

    fn sample() -> (History, Vec<Value>) {
        let h = History {
            events: vec![
                event("publish", "a", "p", 930),
                event("publish", "b", "p", 931),
                event("claim", "a", "A", 934),
                event("claim", "b", "B", 938),
                event("submit", "a", "A", 944),
                event("submit", "b", "B", 958),
                event("confirm", "a", "C", 967),
                event("confirm", "b", "C", 969),
            ],
            steps: vec![
                step("p", 933),
                step("A", 946),
                step("B", 961),
                step("C", 971),
            ],
            routes: vec![],
        };
        let rows = vec![
            row("p", 933, "reply"),
            row("B", 939, "claim"),
            row("A", 945, "submit"),
            row("B", 959, "submit"),
            row("B", 961, "reply"),
            row("C", 971, "reply"),
        ];
        (h, rows)
    }
    fn mains(rows: &[Value]) -> Vec<i64> {
        rows.iter()
            .filter(|v| v["position"] == "main")
            .map(|v| v["seq"].as_i64().unwrap())
            .collect()
    }
    #[test]
    fn confirm_before_owner_answer_does_not_flash_dispatch_or_handoffs() {
        // ux-9b949fc-stage2 after 1110 and before 1112. One submit had
        // no note, the other member posted both a note and a separate reply.
        let (mut h, mut rows) = sample();
        h.steps.pop();
        rows.pop();
        rows.remove(2);
        rows.push(row("A", 946, "reply"));
        for row in &mut rows {
            row["pending"] = json!(true)
        }
        h.assign(&mut rows);
        assert!(mains(&rows).is_empty());
        assert!(rows.iter().all(|r| r["delivery"].is_null()));
        h.steps.push(step("C", 971));
        rows.push(row("C", 971, "reply"));
        for row in &mut rows {
            row["pending"] = json!(false)
        }
        h.assign(&mut rows);
        assert_eq!(mains(&rows), [971]);
        assert_eq!(
            rows.last().unwrap()["delivery"].as_array().unwrap().len(),
            2
        );
    }
    #[test]
    fn dispatch_and_unlabelled_handoff_follow_host_receipts() {
        for a in [json!("user"), json!("group"), Value::Null] {
            let (h, mut rows) = sample();
            rows[0]["audience"] = a;
            rows[0]["content"] = json!("答复".repeat(1000));
            rows[4]["audience"] = Value::Null;
            rows[5]["audience"] = Value::Null;
            rows.push(row("discussion", 972, "reply"));
            h.assign(&mut rows);
            assert_eq!(mains(&rows), [971, 972]);
            assert_eq!(rows[5]["delivery"].as_array().unwrap().len(), 2);
            assert_eq!(rows[5]["delivery"][1]["submit"], 958);
        }
    }
    #[test]
    fn no_cover_for_route_followup_different_attempt_wrong_actor_or_late_confirmation() {
        for case in 0..7 {
            let (mut h, mut rows) = sample();
            match case {
                0 => h.steps[3]["routed"] = json!(true),
                1 => rows[5]["answeredSeq"] = json!(950),
                2 => rows[5]["attemptId"] = json!("other"),
                3 => rows[5]["actor"] = json!("A"),
                4 => {
                    h.events[6]["order"] = json!(973);
                    h.events[7]["order"] = json!(974)
                }
                5 => h.events.push(event("publish", "c", "C", 970)),
                _ => h.steps[3]["status"] = json!("failed"),
            }
            h.assign(&mut rows);
            assert!(rows[5]["delivery"].is_null());
            if case == 0 {
                assert_eq!(rows[5]["reason"], "reply");
            }
            assert_eq!(mains(&rows), [945, 959, 971]);
        }
    }
    #[test]
    fn entirely_superseded_closing_answer_is_process_only() {
        let (mut h, mut rows) = sample();
        h.events[6]["latest"] = json!(false);
        h.events[7]["latest"] = json!(false);
        h.assign(&mut rows);
        assert_eq!(rows[5]["position"], "process");
        assert_eq!(rows[5]["reason"], "superseded");
        assert!(rows[5]["delivery"].is_null());
    }
    #[test]
    fn reopened_work_does_not_regain_an_old_shared_confirmation() {
        for cross_send in [true, false] {
            let (mut h, mut rows) = sample();
            if cross_send {
                h.events[6]["latest"] = json!(false)
            } else {
                h.events.push(event("reopen", "a", "D", 980));
                h.events.push(event("submit", "a", "D", 981));
                h.events.push(event("confirm", "a", "E", 985))
            }
            h.assign(&mut rows);
            assert_eq!(rows[5]["partial"], true);
            assert_eq!(rows[5]["validTitles"], json!(["b"]));
            assert_eq!(rows[5]["delivery"].as_array().unwrap().len(), 1);
        }
    }
    #[test]
    fn legacy_owner_needs_an_explicit_empty_route_between_reply_and_step() {
        let (mut h, mut rows) = sample();
        h.steps[3]["routed"] = Value::Null;
        h.steps[3]["order"] = json!(974);
        h.assign(&mut rows);
        assert!(rows[5]["delivery"].is_null());
        assert_eq!(mains(&rows), [945, 959, 971]);
        h.routes
            .push(json!({"ownerMemberId":"C","order":972,"selectedMemberIds":[],"triggerSeq":924}));
        let (_, mut fresh) = sample();
        h.assign(&mut fresh);
        assert_eq!(mains(&fresh), [971]);
    }
    #[test]
    fn protect_attachments_mentions_reports_and_uncovered_text() {
        let (mut h, mut rows) = sample();
        rows[0]["notice"] = json!("question");
        rows[1]["forced"] = json!(true);
        rows[2]["reason"] = json!("attachment");
        rows[3]["answeredSeq"] = json!(955);
        h.events[6]["current"] = json!("open");
        h.assign(&mut rows);
        assert_eq!(rows[0]["attention"], "question");
        assert_eq!(rows[0]["position"], "process");
        assert_eq!(mains(&rows), [939, 945, 959, 971]);
        assert_eq!(rows[5]["partial"], true);
        assert_eq!(rows[5]["delivery"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn same_step_confirmation_without_a_new_turn_and_no_fabricated_delivery() {
        let mut h = History {
            events: vec![
                event("claim", "v", "A", 980),
                event("submit", "v", "A", 991),
                event("confirm", "v", "A", 996),
            ],
            steps: vec![step("A", 999)],
            routes: vec![],
        };
        let mut rows = vec![
            row("A", 981, "claim"),
            row("A", 992, "submit"),
            row("A", 999, "reply"),
        ];
        h.assign(&mut rows);
        assert_eq!(mains(&rows), [999]);
        rows.pop();
        h.steps[0]["status"] = json!("passed");
        h.assign(&mut rows);
        assert_eq!(mains(&rows), [992]);
        assert_eq!(rows[1]["delivery"][0]["confirm"], 996);
    }
    #[test]
    fn queued_note_from_earlier_submission_is_not_a_new_delivery() {
        for n in [json!(3), Value::Null, json!(6)] {
            let h = History {
                events: vec![
                    event("submit", "q", "A", 3),
                    event("reopen", "q", "A", 4),
                    event("claim", "q", "A", 5),
                    event("submit", "q", "A", 6),
                    event("confirm", "q", "A", 9),
                ],
                steps: vec![step("A", 10)],
                routes: vec![],
            };
            let mut v = row("A", 8, "submit");
            v["workId"] = json!("q");
            v["workSeq"] = n.clone();
            h.assign(std::slice::from_mut(&mut v));
            assert_eq!(v["delivery"].is_array(), n == 6);
            assert_eq!(v["position"], "main");
        }
    }
    #[test]
    fn current_discussion_is_not_folded_by_audience_but_host_routing_is() {
        let mut v = row("D", 955, "reply");
        v["attemptId"] = json!("D");
        v["audience"] = json!("group");
        let mut rows = vec![v, row("E", 958, "reply")];
        place(&mut rows, "running");
        History::default().assign(&mut rows);
        assert_eq!(mains(&rows), [955, 958]);
        let (mut h, _) = sample();
        place(&mut rows, "completed");
        h.assign(&mut rows);
        assert_eq!(mains(&rows), [955, 958]);
        let mut route = step("D", 955);
        route["routed"] = json!(true);
        route["attemptId"] = json!("D");
        route["reviewWorkIds"] = json!(["a"]);
        h.steps.push(route);
        rows[0]["audience"] = json!("user");
        h.assign(&mut rows);
        assert_eq!(mains(&rows), [958]);
    }
}
