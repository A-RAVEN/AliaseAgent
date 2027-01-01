use super::*;
#[cfg(all(test, windows))]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn checkpoint_resume_after_third_segment_fails() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let (url, server) = crate::gateway::tests::sequence("summary-carrier", false, 4, Some(3)).await;
    let open = || {
        let mut core = fixture::core(&root.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
            .unwrap()
            .into();
        core
    };
    let configure = |core: &Core, sid: &str| {
        let mut cfg = Config::load(core, sid, Some("A")).unwrap();
        cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
        cfg.model = "summary-carrier".into();
        cfg.window = 2000;
        cfg
    };
    let rows=(1..=3).map(|n|json!({"role":"user","seq":n,"id":n,"proof":n,"content":format!("piece {n} {}","a".repeat(4200))})).collect::<Vec<_>>();
    let sid;
    {
        let core = open();
        sid = tracked_group(&core);
        let t = work_turn(&core, &sid, "A");
        let cfg = configure(&core, &sid);
        let rows = saved_inputs(&t, &rows);
        assert_eq!(batches(&t, &cfg, &rows, &mut vec![], 1).unwrap().len(), 3);
        let result = l1(&t, &cfg, &rows, &[], None).await;
        assert!(result.is_err(), "third request must fail");
        let c = db(&core).unwrap();
        let counts:(i64,i64,i64)=c.query_row("SELECT (SELECT count(*) FROM compaction_parts),(SELECT count(*) FROM summary_nodes),(SELECT count(*) FROM gateway_attempts WHERE status='failed')",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(counts, (2, 0, 1));
        drop(c);
        t.finish();
        forget(&sid);
    }
    let (mut core, mut commands) = fixture::with_pipe(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let t = work_turn(&core, &sid, "A");
    let cfg = configure(&core, &sid);
    let rows = model::history(&t, &db(&core).unwrap()).unwrap();
    let (node, _) = l1(&t, &cfg, &rows, &[], None).await.unwrap();
    assert_eq!(
        node.text,
        "summary-carrier\n\nsummary-carrier\n\nsummary-carrier"
    );
    server.await.unwrap();
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    let a = report["attempts"].as_array().unwrap();
    assert_eq!(a.len(), 4);
    assert_eq!(a[0]["compaction"]["reuseCount"], 1);
    assert_eq!(a[1]["compaction"]["reuseCount"], 1);
    assert_eq!(a[2]["status"], "failed");
    assert_eq!(a[2]["bodySha256"], a[3]["bodySha256"]);
    assert_eq!(a[3]["retryOf"], a[2]["attemptId"]);
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM history_events WHERE kind='request'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        4
    );
    assert_eq!(a[3]["compaction"]["outcome"], "validated");
    assert!(!report.to_string().contains("piece 1"));
    let b = work_turn(&core, &sid, "B");
    let fingerprint = |turn: &Turn, config: &Config, source: &Value| {
        checkpoint::key(turn, config, "l1", source, "prompt", &[])
    };
    let key = fingerprint(&t, &cfg, &json!(1));
    assert_ne!(key, fingerprint(&b, &cfg, &json!(1)));
    assert_ne!(key, fingerprint(&t, &cfg, &json!(2)));
    let mut other = cfg.clone();
    other.model = "other".into();
    assert_ne!(key, fingerprint(&t, &other, &json!(1)));
    b.finish();
    // The real cache and publish path below runs after the HTTP fixture has
    // stopped. The simulated host only acknowledges the publish protocol.
    let mut tree = json!({"segments":[{"summary":true,"start":0,"end":rows.len(),"reuse":null}]});
    separate_claims(&mut tree, &rows, &reservations(&t, "l1").unwrap()).unwrap();
    let ranges = spans(&tree, &[]);
    assert_eq!(ranges.len(), 3);
    let host = async {
        let mut published = 0;
        while let Some(frame) = commands.recv().await {
            let cmd: Value = serde_json::from_slice(&frame).unwrap();
            let send = |sequence: i64, event: Value| {
                core.event(json!({"generation":core.generation,"run":cmd["run"],"sequence":sequence,"event":event}))
            };
            match cmd["action"].as_str() {
                Some("start") if cmd["payload"]["operation"] == "compaction.publish" => {
                    send(1, json!({"kind":"compactionPermit","permit":"p"}))
                }
                Some("published") => {
                    send(
                        2,
                        json!({"kind":"compactionPublished","permit":cmd["payload"]["permit"],"nodeId":cmd["payload"]["nodeId"]}),
                    );
                    send(3, json!({"kind":"complete"}));
                    published += 1;
                    if published == ranges.len() {
                        break;
                    }
                }
                _ => {}
            }
        }
    };
    let use_parts = async {
        let mut current = vec![];
        for segment in &ranges {
            let slice = &rows[segment.start..segment.end];
            let (mut item, dependencies) = l1(&t, &other, slice, &current, None).await.unwrap();
            assert!(dependencies.is_empty());
            assert_eq!(item.generation["model"], "summary-carrier");
            if current.is_empty() {
                item.identity["videoReferences"] = json!("\n[媒体引用 vid_saved]");
            }
            publish(&t, &other, slice, item, &dependencies)
                .await
                .unwrap();
            current = load(&t, &other, &db(&core).unwrap(), &rows).unwrap().0;
            assert_eq!(
                current[0].identity["videoReferences"],
                "\n[媒体引用 vid_saved]"
            );
        }
        assert_eq!(current.len(), 3);
        assert_eq!(media_sources(&current), "\n[媒体引用 vid_saved]");
        assert_eq!(
            db(&core)
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM history_events WHERE kind='request'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
            4
        );
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::join!(host, use_parts);
    })
    .await
    .unwrap();
    t.finish();
    forget(&sid);
}

#[test]
fn checkpoint_safe_split_preserves_tools() {
    let row = |role: &str, tools: bool| json!({"role":role,"toolCalls":if tools{json!([1])}else{Value::Null}});
    let rows = [
        row("user", false),
        row("assistant", true),
        row("user", false),
    ];
    assert_eq!(split_at_safe_boundary(&rows, 1).unwrap(), 2);
    assert!(split_at_safe_boundary(&rows[..2], 1).is_err());
    assert!(split_at_safe_boundary(&rows[..1], 2).is_err());
}

#[cfg(all(test, windows))]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn reuse_no_gain_and_foreground_join() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let (url, server) = crate::gateway::tests::sequence("summary-carrier", false, 1, None).await;
    let mut core = fixture::core(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
    cfg.model = "summary-carrier".into();
    // The response is longer than the
    // original. Keep the verified child on every subsequent projection.
    // Exercise the merge directly, independently of planner thresholds.
    let own = identity(
        "identity.generate",
        &json!({"memberId":"A","name":"A","authors":["A"],"parts":[{"self":"你"},"来"]}),
    )
    .unwrap();
    let rows = model::history(&t, &db(&core).unwrap()).unwrap();
    let id = recall::tests::seed_node(&db(&core).unwrap(), &sid, "A", 1, &rows);
    let child = Node {
        id,
        lo: 1,
        hi: 3,
        level: 1,
        cost: 2,
        generation: Value::Null,
        text: own["text"].as_str().unwrap().into(),
        identity: own,
        covered: false,
        structured: true,
    };
    let children = [child];
    let first = l2(&t, &cfg, &children, None).await.unwrap();
    server.await.unwrap();
    assert_eq!(first.action(), "你来");
    let mut switched = cfg.clone();
    switched.model = "different-route".into();
    switched.window = 1;
    let again = l2(&t, &switched, &children, None).await.unwrap();
    assert_eq!(first.text, again.text);
    let result = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    let a = result["attempts"].as_array().unwrap();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0]["compaction"]["outcome"], "no_gain");
    assert_eq!(a[0]["compaction"]["reuseCount"], 1);
    // Hold exactly the same lock as an in-flight background generation.
    let gate = t
        .state
        .generating
        .lock()
        .unwrap()
        .entry("A".into())
        .or_default()
        .clone();
    let guard = gate.lock().await;
    let defs = json!([]);
    cfg.window = 128000;
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            crate::native::chat::fold::project(&t, &cfg, "", &defs, false)
        )
        .await
        .unwrap()
        .is_ok()
    );
    let wait = crate::native::chat::fold::project(&t, &cfg, "", &defs, true);
    tokio::pin!(wait);
    tokio::select! {biased;
        _=&mut wait=>panic!("second generator did not join"),
        _=std::future::ready(())=>{}
    }
    drop(guard);
    assert!(wait.await.is_ok());
    t.finish();
    forget(&sid);
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn truncated_parent_reuses_children_and_never_rewrites_after_edit() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let (url, server) = crate::gateway::tests::sequence("split-carrier", false, 3, None).await;
    let mut core = fixture::core(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
    cfg.model = "split-carrier".into();
    let rows = [
        json!({"seq":1,"role":"user","content":"cold-left"}),
        json!({"seq":2,"role":"user","content":"cold-right"}),
    ];
    let mut rows = saved_inputs(&t, &rows);
    let (first, _) = l1(&t, &cfg, &rows, &[], None).await.unwrap();
    assert_eq!(first.text, "split-carrier\n\nsplit-carrier");
    let (unchanged, _) = l1(&t, &cfg, &rows, &[], None).await.unwrap();
    assert_eq!(first.text, unchanged.text);
    rows[1]["content"] = json!("cold-right edited");
    let rows = saved_inputs(&t, &rows);
    let result = l1(&t, &cfg, &rows, &[], None).await;
    assert!(result.err().unwrap().message.contains("禁止重新摘要"));
    server.await.unwrap();
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    let a = report["attempts"].as_array().unwrap();
    assert_eq!(a.len(), 4);
    assert_eq!(a[0]["compaction"]["outcome"], "truncated");
    assert_eq!(a[0]["compaction"]["reuseCount"], 1);
    assert_eq!(a[1]["compaction"]["reuseCount"], 1);
    assert_eq!(a[2]["compaction"]["reuseCount"], 1);
    assert_eq!(a[3]["status"], "rejected");
    assert!(a[3]["bodySha256"].is_null());
    let conn = db(&core).unwrap();
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM history_events WHERE kind='request'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        3
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM history_messages WHERE content='cold-right'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    drop(conn);
    t.finish();
    forget(&sid);
}

#[tokio::test]
async fn invalidated_summary_never_requeues_rejected_compaction_loop() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.window = 2000;
    cfg.template["compaction_threshold_percent"] = json!(10);
    cfg.template["compaction_wait_threshold_percent"] = json!(10);
    {
        let conn = db(&core).unwrap();
        let big = "alpha ".repeat(150);
        for (i, id) in [(1, "m1"), (2, "m2")] {
            conn.execute(
                "INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES(?1,?2,?3,'user',?4,0)",
                params![id, sid, i, big],
            ).unwrap();
        }
        // Insert a valid L1 node (trigger populates summary_originals) then invalidate source_proof = NULL.
        let doc = json!({"content":[{"type":"text","text":"old summary"}]}).to_string();
        conn.execute(
            "INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,covered_min_seq,covered_max_seq,token_cost,summary_json,source_proof)
             VALUES(?1,'A',1,1,2,'summary',1,2,20,?2,'orig-proof')",
            params![sid, doc],
        ).unwrap();
        let nid = conn.last_insert_rowid();
        conn.execute("UPDATE summary_nodes SET source_proof=NULL WHERE id=?1", [nid]).unwrap();
    }
    let defs = json!([]);
    // Running background & foreground projection must fall back to raw without creating any rejected gateway attempts.
    let proj = crate::native::chat::fold::project(&t, &cfg, "", &defs, true).await.unwrap();
    assert!(!proj.messages.is_empty());
    let rejected: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM gateway_attempts WHERE session_id=?1 AND status='rejected'",
            [&sid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rejected, 0, "invalidated L1 must not trigger rejected compaction attempts");
    t.finish();
    forget(&sid);
}

#[tokio::test]
async fn stage_n_bounded_visibility_splits_l1_and_builtin_zero_self_speaker_and_group_view_error() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture, store,
    };

    // 1) first_marker_kind accurately reports empty_action / other / member even after a valid <@A>.
    assert_eq!(first_marker_kind("- <@A> 合法行动\n- <@A>"), "empty_action");
    assert_eq!(first_marker_kind("- <@A> 合法行动\n- <@B> 伪造"), "other");
    assert_eq!(first_marker_kind("- <@A> 合法行动\n- <@M123456> 成员"), "member");
    assert_eq!(first_marker_kind("- <@A> 下达了审核决定"), "self");
    assert_eq!(first_marker_kind("> <@A> 引文"), "none");

    // 2) Built-in compaction (cfg.compaction == Ok(None)) with zero self-authored messages forbids author tags
    //    and validates a clean tag-free summary through member_part().
    let root = Scratch::new();
    let (core, mut commands) = fixture::with_pipe(&root.0);
    let sid = tracked_group(&core);
    let mut b = work_turn(&core, &sid, "B");
    let cfg_b = Config::load(&core, &sid, Some("B")).unwrap();
    assert!(matches!(cfg_b.compaction, Ok(None)));
    let peer_only = [
        json!({"id":"r1","seq":1,"role":"user","content":"请检查","author":null,"attachmentAuthor":null,"proof":"p1"}),
        json!({"id":"r2","seq":2,"role":"assistant","content":"甲 说：我来改","author":"A","attachmentAuthor":null,"proof":"p2"}),
    ];
    let built = batch(&b, &cfg_b, &peer_only, &[], 1).unwrap();
    assert!(!built.authors.names.contains_key("A"));
    assert!(built.system.contains("禁止使用任何作者标记"), "system was: {}", built.system);
    assert!(!built.system.contains("以 - <@A> 开头"), "must not ask for <@A>: {}", built.system);
    assert!(built.authors.instructions().contains("禁止使用任何作者标记"));
    let clean_part = checkpoint::Part {
        id: "att-clean".into(),
        text: "用户请求检查；甲表示将负责修改。".into(),
        cost: 12,
        truncated: false,
    };
    let validated = member_part(&cfg_b, &built, &clean_part, "B", 1)
        .expect("zero-self built-in summary without author tags must pass validation");
    assert!(validated["text"].as_str().unwrap().contains("用户请求检查"));

    // 3) Bounded visibilitySeq split: settled_end keeps seq > V verbatim while planning L1 strictly inside seq <= V,
    //    publish() commits once without 摘要覆盖范围已变更 despite concurrent peer public seq 7 & private seq 8,
    //    and background fold clears visibilitySeq so seq 7 & seq 8 are both visible afterward.
    {
        let conn = db(&core).unwrap();
        let big = "settled-content ".repeat(120);
        // tracked_group already seeded seq=1; insert seq 2..=7 as settled prefix.
        for seq_i in 2..=7 {
            let (role, author, vis) = if seq_i % 2 == 0 {
                ("user", None, "public")
            } else {
                ("assistant", Some("A"), "public")
            };
            conn.execute(
                "INSERT INTO messages(id,session_id,seq,role,content,visibility,author,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,0)",
                params![format!("m-{seq_i}"), sid, seq_i, role, big, vis, author],
            )
            .unwrap();
        }
        // Concurrent peer public row at seq 8 (> visibilitySeq=7) and B's private tool turn at seq 9 (> visibilitySeq=7).
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,author,created_at) VALUES('m-8',?1,8,'assistant','peer concurrent public','public','A',0)",
            [&sid],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,author,created_at) VALUES('m-9',?1,9,'assistant',?2,'private-to-author','B',0)",
            params![sid, "private-tool ".repeat(120)],
        )
        .unwrap();
    }
    b.lease["visibilitySeq"] = json!(7);
    let mut cfg_small = cfg_b.clone();
    cfg_small.window = 3000;
    cfg_small.template["compaction_threshold_percent"] = json!(15);
    cfg_small.template["compaction_wait_threshold_percent"] = json!(15);

    let view = {
        let conn = db(&core).unwrap();
        let rows = model::history(&b, &conn).unwrap();
        // B sees seq 1..=7 and own private seq 9, NOT concurrent peer seq 8.
        let seqs: Vec<i64> = rows.iter().map(seq).collect();
        assert_eq!(seqs, vec![1, 2, 3, 4, 5, 6, 7, 9]);
        rows
    };
    let history_vals: Vec<Value> = view
        .iter()
        .map(|row| json!({"seq":row["seq"],"role":row["role"],"tools":row["toolCalls"].is_array(),"raw":raw_cost(row)}))
        .collect();
    let settled_end = view.iter().position(|r| seq(r) > 7).unwrap();
    assert_eq!(settled_end, 7);
    let args = json!({
        "history": history_vals,
        "window": cfg_small.window,
        "percent": cfg_small.template["compaction_threshold_percent"],
        "closed": [],
        "stale": [],
        "floor": -1,
        "rebuild": [],
        "generate": true
    });
    let tree = plan_bounded_tree(&args, view.len(), Some(settled_end), &[]).unwrap();
    let segs = tree["segments"].as_array().unwrap();
    // Every summary segment MUST end at or before settled_end (seq <= 6), and tail seq 8 MUST be verbatim!
    let mut first_l1_range: Option<(usize, usize)> = None;
    for s in segs {
        if s["summary"] == true {
            let st = s["start"].as_u64().unwrap() as usize;
            let en = s["end"].as_u64().unwrap() as usize;
            assert!(en <= settled_end);
            first_l1_range.get_or_insert((st, en));
        }
    }
    let (l1_start, l1_end) = first_l1_range.expect("expected L1 inside settled prefix <= visibilitySeq");
    let last_seg = segs.last().unwrap();
    assert_eq!(last_seg["start"], settled_end);
    assert_eq!(last_seg["end"], view.len());
    assert_eq!(last_seg["summary"], false);

    // Publish the settled L1 batch [l1_start..l1_end] through the real publish() proof check!
    let settled_slice = &view[l1_start..l1_end];
    let candidate_node = Node {
        id: 0,
        lo: seq(&settled_slice[0]),
        hi: seq(settled_slice.last().unwrap()),
        level: 1,
        cost: 20,
        text: "已落定前缀摘要".into(),
        identity: json!({"text":"已落定前缀摘要","actionText":"已落定前缀摘要","parts":["已落定前缀摘要"]}),
        generation: json!({"accepted":true,"model":"test","attemptIds":[]}),
        covered: false,
        structured: true,
    };
    let host = async {
        while let Some(frame) = commands.recv().await {
            let cmd: Value = serde_json::from_slice(&frame).unwrap();
            let send = |sequence: i64, event: Value| {
                core.event(json!({"generation":core.generation,"run":cmd["run"],"sequence":sequence,"event":event}))
            };
            match cmd["action"].as_str() {
                Some("start") if cmd["payload"]["operation"] == "compaction.publish" => {
                    send(1, json!({"kind":"compactionPermit","permit":"p-stage-n"}))
                }
                Some("published") => {
                    send(
                        2,
                        json!({"kind":"compactionPublished","permit":cmd["payload"]["permit"],"nodeId":cmd["payload"]["nodeId"]}),
                    );
                    send(3, json!({"kind":"complete"}));
                    break;
                }
                _ => {}
            }
        }
    };
    let do_publish = async {
        publish(&b, &cfg_small, settled_slice, candidate_node, &[])
            .await
            .expect("publish of settled prefix <= visibilitySeq must succeed without 摘要覆盖范围已变更")
    };
    let (published_node, ()) = tokio::join!(do_publish, host);
    assert!(published_node.id > 0);
    assert!(published_node.hi <= 7);

    // Background fold (simulating Turn::fold_when_idle) clears stale visibilitySeq=6 and sees seq 7 + seq 8.
    let mut cfg_large = cfg_b.clone();
    cfg_large.window = 200_000;
    let bg_proj = crate::native::chat::fold::project(&b, &cfg_large, "", &json!([]), true)
        .await
        .unwrap();
    let bg_rendered = json!(bg_proj.messages).to_string();
    assert!(
        bg_rendered.contains("peer concurrent public"),
        "background fold must clear stale visibilitySeq and see seq 7"
    );
    assert!(
        bg_rendered.contains("private-tool"),
        "background fold must include B's seq 8 private tool turn"
    );

    // 4) group.view exposes compactionLastError when latest l1 attempt recorded publishError / unsafe_tag.
    {
        let conn = db(&core).unwrap();
        let failed_rec = json!({
            "purpose": "l1",
            "reason": "confirmed",
            "finishedAt": 99999,
            "compaction": {
                "outcome": "validated",
                "publishError": "摘要覆盖范围已变更"
            }
        });
        conn.execute(
            "INSERT INTO gateway_attempts(attempt_id,session_id,member_id,client_send_id,run_id,status,record)
             VALUES('l1-err-1',?1,'B','cs-1','run-1','completed',?2)",
            params![sid, failed_rec.to_string()],
        )
        .unwrap();
    }
    let gv = store::handle(&core, "group.view", &json!({"groupId": sid, "memberId": "B"}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(gv["compactionLastError"]["attemptId"], "l1-err-1");
    assert_eq!(gv["compactionLastError"]["purpose"], "l1");
    assert_eq!(gv["compactionLastError"]["reason"], "摘要覆盖范围已变更");

    // 5) plan_bounded_tree preserves a published closed node that straddles or lies beyond settled_end
    //    without duplicating tail rows or losing `reuse`.
    let straddle_node = Node {
        id: 99,
        lo: 5,
        hi: 9,
        level: 1,
        cost: 20,
        text: "跨界已发布摘要".into(),
        identity: json!({}),
        generation: json!({}),
        covered: false,
        structured: true,
    };
    let straddle_closed = [straddle_node.clone()];
    let straddle_args = json!({
        "history": history_vals,
        "window": cfg_small.window,
        "percent": cfg_small.template["compaction_threshold_percent"],
        "closed": [straddle_node.descriptor()],
        "stale": [],
        "floor": 9,
        "rebuild": [],
        "generate": true
    });
    let straddle_initial_spans = vec![
        Span { start: 0, end: 4, node: None, attempted: false },
        Span { start: 4, end: view.len(), node: Some(straddle_node), attempted: false },
    ];
    let straddle_tree =
        plan_bounded_tree(&straddle_args, view.len(), Some(settled_end), &straddle_initial_spans)
            .unwrap();
    let straddle_spans = spans(&straddle_tree, &straddle_closed);
    // Must cover 0..view.len() contiguously with no duplicate tail and keep reuse of node 99.
    assert_eq!(straddle_spans.last().unwrap().end, view.len());
    assert!(
        straddle_spans.iter().any(|s| s.node.as_ref().is_some_and(|n| n.id == 99) && s.end == view.len()),
        "straddling published node must remain reused without duplicating tail rows"
    );

    b.finish();
    forget(&sid);
}

#[cfg(all(test, windows))]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn l1_overflow_splits_multi_row_batch_and_locks_indivisible_second_overflow() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let root = Scratch::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");

    // Mock HTTP gateway:
    // Req 1 (2-row multi-row batch) -> HTTP 400 maximum context length exceeded
    // Req 2 & 3 (split 1-row sub-slices) -> HTTP 200 valid SSE summary
    // Req 4 & 5 (indivisible single row, 1st & 2nd attempt) -> HTTP 422 context_length_exceeded
    let server = tokio::spawn(async move {
        for req_idx in 1..=5u32 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let _ = sock.read(&mut buf).await;
            let resp = match req_idx {
                1 => {
                    let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 2067992 tokens > 1000000 maximum"}}"#;
                    format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                }
                2 | 3 => {
                    let sse = concat!(
                        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"m\",\"usage\":{\"input_tokens\":50,\"output_tokens\":0}}}\n\n",
                        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"子切片摘要已成功生成。\"}}\n\n",
                        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":12}}\n\n",
                        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    )
                }
                _ => {
                    let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"context_length_exceeded"}}"#;
                    format!(
                        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                }
            };
            sock.write_all(resp.as_bytes()).await.unwrap();
        }
    });

    let mut core = fixture::core(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
    cfg.model = "mock-overflow-model".into();
    cfg.window = 20_000;

    // 1) Multi-row L1 batch (2 rows) overflows once, splits cleanly, and succeeds in one call!
    let multi = saved_inputs(
        &t,
        &[
            json!({"role":"user","seq":1,"id":"row-1","proof":1,"content":"用户需求第一段"}),
            json!({"role":"user","seq":2,"id":"row-2","proof":2,"content":"用户需求第二段"}),
        ],
    );
    let (node, _) = l1(&t, &cfg, &multi, &[], None).await.unwrap();
    assert!(node.text.contains("子切片摘要已成功生成"));
    // Verify parent overflow claim was released (incomplete=1) and both sub-slices succeeded.
    let parent_incomplete: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM summary_inputs si JOIN gateway_attempts g ON g.attempt_id=si.attempt
             WHERE g.status='overflow' AND si.incomplete=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(parent_incomplete >= 2, "parent multi-row overflow claims should be released");

    // 2) Indivisible single-row batch overflows twice -> 1st released once, 2nd stays locked!
    let all_rows = saved_inputs(
        &t,
        &[json!({"role":"user","seq":3,"id":"row-single","proof":3,"content":"不可切分单条"})],
    );
    let single = &all_rows[all_rows.len() - 1..];
    let single_src = single[0]["id"].to_string();
    assert!(l1(&t, &cfg, single, &[], None).await.is_err());
    let locked_after_first: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM summary_inputs WHERE source=?1 AND incomplete=0",
            params![&single_src],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(locked_after_first, 0, "first overflow on indivisible unit released once");

    assert!(l1(&t, &cfg, single, &[], None).await.is_err());
    let locked_after_second: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM summary_inputs WHERE source=?1 AND incomplete=0",
            params![&single_src],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(locked_after_second, 1, "second overflow on indivisible unit must stay locked");
    let used = reservations(&t, "l1").unwrap();
    assert!(used.contains_key(&single_src));

    server.await.unwrap();
    t.finish();
    forget(&sid);
}

#[cfg(all(test, windows))]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn mid_turn_compaction_respects_unseen_public_boundary_and_preserves_tail_and_notices() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let root = Scratch::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");

    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = vec![0u8; 65536];
            let _ = sock.read(&mut buf).await;
            let sse = concat!(
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"m\",\"usage\":{\"input_tokens\":80,\"output_tokens\":0}}}\n\n",
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"- <@A> 已完成前期只读检索并定位关键模块。\"}}\n\n",
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":20}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let (mut core, mut commands) = fixture::with_pipe(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    let mut t = work_turn(&core, &sid, "A");
    t.lease["visibilitySeq"] = json!(2);
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
    cfg.model = "midturn-model".into();
    // Small window so seq 1..4 exceeds 25% L1 threshold cleanly.
    cfg.window = 4000;
    cfg.template["compaction_threshold_percent"] = json!(25);

    {
        let conn = db(&core).unwrap();
        let big = "分析细节".repeat(1200);
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at)
             VALUES('m1',?1,1,'user','原始任务开始','public',1)",
            params![&sid],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,author,visibility,created_at)
             VALUES('m2',?1,2,'assistant','前期结论确认','A','public',2)",
            params![&sid],
        )
        .unwrap();
        // Member A's in-turn private tool row at seq=3 BEFORE B's unseen public message at seq=5!
        let tc3 = json!([{"id":"tc-3","name":"read_file","toolName":"read_file","input":{"path":"a.rs"},"status":"done","result":format!("FILE3_{big}")}]).to_string();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,tool_calls,author,visibility,created_at)
             VALUES('m3',?1,3,'assistant','',?2,'A','private-to-author',3)",
            params![&sid, tc3],
        )
        .unwrap();
        // Unseen public message from member B at seq=5 (MUST act as ceiling so publish() passes).
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,author,visibility,created_at)
             VALUES('m5',?1,5,'assistant','B 的并发新公开消息','B','public',5)",
            params![&sid],
        )
        .unwrap();
        // Latest private tool exchange of A at seq=6 (MUST stay verbatim in tail).
        let tc6 = json!([{"id":"tc-6","name":"read_file","toolName":"read_file","input":{"path":"b.rs"},"status":"done","result":format!("LATEST_RESULT_{big}")}]).to_string();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,tool_calls,author,visibility,created_at)
             VALUES('m6',?1,6,'assistant','',?2,'A','private-to-author',6)",
            params![&sid, tc6],
        )
        .unwrap();
    }

    // Respond to compaction.publish permit/published protocol on the pipe.
    let core_for_host = core.clone();
    let publisher = tokio::spawn(async move {
        while let Some(frame) = commands.recv().await {
            let cmd: Value = serde_json::from_slice(&frame).unwrap();
            let send = |sequence: i64, event: Value| {
                core_for_host.event(json!({
                    "generation": core_for_host.generation,
                    "run": cmd["run"],
                    "sequence": sequence,
                    "event": event
                }))
            };
            match cmd["action"].as_str() {
                Some("start") if cmd["payload"]["operation"] == "compaction.publish" => {
                    send(1, json!({"kind":"compactionPermit","permit":"p-1"}));
                }
                Some("published") => {
                    send(
                        2,
                        json!({
                            "kind": "compactionPublished",
                            "permit": cmd["payload"]["permit"],
                            "nodeId": cmd["payload"]["nodeId"]
                        }),
                    );
                    send(3, json!({"kind":"complete"}));
                }
                _ => {}
            }
        }
    });

    // Simulate attempt state at tool-loop step: initial DB prefix (seq 1..2) + turn instruction
    // + loop tool round tc-3 (with notice) + latest tool round tc-6 (with media block).
    let mut projection = Projection {
        initial_db_messages: 2,
        initial_max_seq: 2,
        ..Default::default()
    };
    let mut messages = vec![
        json!({"role":"user","content":"原始任务"}),
        json!({"role":"assistant","content":"前期结论"}),
        json!({"role":"user","content":"请根据当前可见消息和可用工具完成本轮。"}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"tc-3","name":"read_file","input":{"path":"a.rs"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tc-3","content":"FILE3"},{"type":"text","text":"跨群提醒：务必保留"}]}),
        json!({"role":"assistant","content":[{"type":"tool_use","id":"tc-6","name":"read_file","input":{"path":"b.rs"}}]}),
        json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tc-6","content":"LATEST_RESULT"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AAAA"}}]}),
    ];

    let compacted = compact_mid_turn(&t, &cfg, "sys", &json!([]), false, &mut projection, &mut messages)
        .await
        .unwrap();
    assert!(compacted, "mid-turn compaction should publish L1 cleanly before unseen public seq=5");

    // Verify published L1 node did NOT cross unseen public seq=5.
    let hi: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT MAX(covered_max_seq) FROM summary_nodes WHERE session_id=?1 AND member_id='A'",
            [&sid],
            |r| r.get(0),
        )
        .unwrap();
    assert!(hi < 5, "L1 must stop strictly before unseen public seq=5, got hi={hi}");

    let rendered = json!(messages).to_string();
    assert!(rendered.contains("请根据当前可见消息和可用工具完成本轮。"), "must keep turn instruction");
    assert!(rendered.contains("跨群提醒：务必保留"), "must keep notice appended to covered tool_result user msg");
    assert!(rendered.contains("LATEST_RESULT"), "must keep last tool exchange verbatim");
    assert!(rendered.contains("AAAA"), "must keep pending media block");
    assert!(!rendered.contains("B 的并发新公开消息"), "must never leak unseen public message");
    assert!(!rendered.contains("\"id\":\"tc-3\""), "covered loop tool_use tc-3 should be replaced by L1");
    assert!(
        projection.initial_db_tail_blocks.is_some(),
        "tail blocks merged into trailing prefix user msg must be tracked for subsequent mid-turn compactions"
    );

    // 2nd mid-turn compaction in the same step (after removing unseen seq=5 and adding another
    // heavy loop tool round seq=7 + tail seq=8): MUST keep turn instruction & notice AND have
    // ZERO duplicate tool_use.id across messages!
    {
        let conn = db(&core).unwrap();
        let big = "分析细节".repeat(1200);
        conn.execute("DELETE FROM messages WHERE id='m5'", []).unwrap();
        let tc7 = json!([{"id":"tc-7","name":"read_file","toolName":"read_file","input":{"path":"c.rs"},"status":"done","result":format!("FILE7_{big}")}]).to_string();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,tool_calls,author,visibility,created_at)
             VALUES('m7',?1,7,'assistant','',?2,'A','private-to-author',7)",
            params![&sid, tc7],
        )
        .unwrap();
        let tc8 = json!([{"id":"tc-8","name":"read_file","toolName":"read_file","input":{"path":"d.rs"},"status":"done","result":"FINAL_TAIL_RESULT"}]).to_string();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,tool_calls,author,visibility,created_at)
             VALUES('m8',?1,8,'assistant','',?2,'A','private-to-author',8)",
            params![&sid, tc8],
        )
        .unwrap();
    }
    messages.push(json!({"role":"assistant","content":[{"type":"tool_use","id":"tc-7","name":"read_file","input":{"path":"c.rs"}}]}));
    messages.push(json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tc-7","content":"FILE7"}]}));
    messages.push(json!({"role":"assistant","content":[{"type":"tool_use","id":"tc-8","name":"read_file","input":{"path":"d.rs"}}]}));
    messages.push(json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"tc-8","content":"FINAL_TAIL_RESULT"}]}));

    let compacted2 = compact_mid_turn(&t, &cfg, "sys", &json!([]), false, &mut projection, &mut messages)
        .await
        .unwrap();
    assert!(compacted2, "second mid-turn compaction should publish new L1 cleanly");
    let rendered2 = json!(messages).to_string();
    assert!(
        rendered2.contains("请根据当前可见消息和可用工具完成本轮。"),
        "2nd mid-turn compaction MUST NOT lose turn-start instruction"
    );
    assert!(
        rendered2.contains("跨群提醒：务必保留"),
        "2nd mid-turn compaction MUST NOT lose preserved cross-group notice"
    );
    assert!(rendered2.contains("FINAL_TAIL_RESULT"), "must keep newest tool exchange verbatim");
    // Verify zero duplicate tool_use.id across all messages.
    let mut seen_tool_ids = std::collections::HashSet::new();
    for msg in &messages {
        for block in msg["content"].as_array().into_iter().flatten() {
            if block["type"] == "tool_use"
                && let Some(id) = block["id"].as_str()
            {
                assert!(
                    seen_tool_ids.insert(id.to_owned()),
                    "duplicate tool_use.id={id} after mid-turn compaction"
                );
            }
        }
    }

    // Verify pure non-DB bounded_tool_calls_for_summary caps a 2.6 MB tool output without writing DB.
    let giant_raw = "M".repeat(2_600_000);
    let giant_calls = json!([{"id":"big-1","name":"grep_file","result":giant_raw}]);
    let bounded_calls = bounded_tool_calls_for_summary(&cfg, &giant_calls);
    let bounded_str = bounded_calls[0]["result"].as_str().unwrap();
    assert!(
        continuation::serialized_text_bytes(bounded_str) <= continuation::per_call_budget(&cfg),
        "L1 pure bounded tool projection must cap 2.6MB payload to per_call_budget"
    );
    assert!(bounded_str.contains("truncated, total 2600000 bytes"));

    publisher.abort();
    server.abort();
    let _ = publisher.await;
    let _ = server.await;
    t.finish();
    forget(&sid);
    drop(core);
}

#[cfg(all(test, windows))]
#[tokio::test]
#[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
async fn layer4_upstream_overflow_recovers_once_with_retry_of_and_updates_budget() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let root = Scratch::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{addr}");

    let req_bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let req_bodies_srv = req_bodies.clone();
    let req_counter = Arc::new(AtomicUsize::new(0));
    let req_counter_srv = req_counter.clone();

    // Mock HTTP gateway:
    // Req 1 (main request) -> HTTP 422 context_length_exceeded
    // Req 2 (L1 compaction) -> HTTP 200 valid L1 summary
    // Req 3 (Layer 4 retry with retryOf) -> HTTP 200 end_turn reply
    let server = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let mut raw = Vec::new();
            let mut buf = [0u8; 8192];
            let mut content_len: Option<usize> = None;
            let mut header_end: Option<usize> = None;
            loop {
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if header_end.is_none()
                    && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let hdr = String::from_utf8_lossy(&raw[..pos]);
                    for line in hdr.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse::<usize>().ok();
                        }
                    }
                }
                if let (Some(he), Some(cl)) = (header_end, content_len)
                    && raw.len() >= he + cl
                {
                    break;
                }
            }
            let body_str = header_end
                .map(|he| String::from_utf8_lossy(&raw[he..]).into_owned())
                .unwrap_or_default();
            req_bodies_srv.lock().unwrap().push(body_str);
            let idx = req_counter_srv.fetch_add(1, Ordering::SeqCst) + 1;
            let resp = match idx {
                1 => {
                    let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"context_length_exceeded: prompt too long"}}"#;
                    format!(
                        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                }
                2 => {
                    let sse = concat!(
                        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m-l1\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"m\",\"usage\":{\"input_tokens\":50,\"output_tokens\":0}}}\n\n",
                        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"历史已压缩为简短摘要。\"}}\n\n",
                        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":10}}\n\n",
                        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    )
                }
                _ => {
                    let sse = concat!(
                        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m-retry\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"model\":\"m\",\"usage\":{\"input_tokens\":40,\"output_tokens\":0}}}\n\n",
                        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"LAYER4_RECOVERED_OK\"}}\n\n",
                        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
                        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":10}}\n\n",
                        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                    );
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        sse.len(),
                        sse
                    )
                }
            };
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let (mut core, mut commands) = fixture::with_pipe(&root.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL")
        .unwrap()
        .into();
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = Config::load(&core, &sid, Some("A")).unwrap();
    cfg.provider = json!({"api_key":"synthetic-gateway-test","base_url":url});
    cfg.model = "layer4-model".into();
    // Window 6000: initial ~2400 tokens is below 75% waitThreshold (4500) so pre-loop doesn't
    // compact; upstream rejects HTTP 422 -> Layer 4 force_compact triggers and shrinks payload!
    cfg.window = 6000;
    cfg.template["compaction_threshold_percent"] = json!(25);
    cfg.template["compaction_wait_threshold_percent"] = json!(75);

    {
        let conn = db(&core).unwrap();
        let big = "详细背景数据".repeat(1500);
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at)
             VALUES('l4-1',?1,1,'user',?2,'public',1)",
            params![&sid, format!("首轮超长背景：{big}")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,author,visibility,created_at)
             VALUES('l4-2',?1,2,'assistant','已收到超长背景并记录要点。','A','public',2)",
            params![&sid],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at)
             VALUES('l4-3',?1,3,'user','请直接简短回复确认','public',3)",
            params![&sid],
        )
        .unwrap();
    }

    let core_for_host = core.clone();
    let publisher = tokio::spawn(async move {
        while let Some(frame) = commands.recv().await {
            let cmd: Value = serde_json::from_slice(&frame).unwrap();
            let send = |sequence: i64, event: Value| {
                core_for_host.event(json!({
                    "generation": core_for_host.generation,
                    "run": cmd["run"],
                    "sequence": sequence,
                    "event": event
                }))
            };
            match cmd["action"].as_str() {
                Some("start") if cmd["payload"]["operation"] == "compaction.publish" => {
                    send(1, json!({"kind":"compactionPermit","permit":"p-l4"}));
                }
                Some("published") => {
                    send(
                        2,
                        json!({
                            "kind": "compactionPublished",
                            "permit": cmd["payload"]["permit"],
                            "nodeId": cmd["payload"]["nodeId"]
                        }),
                    );
                    send(3, json!({"kind":"complete"}));
                }
                _ => {}
            }
        }
    });

    let mut attempt = model::Attempt::default();
    let mut meter = crate::native::chat::Meter::default();
    let mut t_ord = t.clone();
    t_ord.lease["mode"] = json!("ordinary");
    let reply = model::execute(&t_ord, &cfg, &mut meter, Some(&mut attempt)).await.unwrap();
    assert!(reply.text.contains("LAYER4_RECOVERED_OK"), "got: {}", reply.text);

    // Verify 3 requests occurred: initial HTTP 422 overflow -> L1 summary -> retry strictly smaller!
    let bodies = req_bodies.lock().unwrap().clone();
    assert_eq!(bodies.len(), 3, "expected 3 gateway requests (overflow -> L1 -> retry)");
    assert!(
        bodies[2].len() < bodies[0].len(),
        "retry payload ({}) must be strictly smaller than overflowed request ({})",
        bodies[2].len(),
        bodies[0].len()
    );

    // Verify first failed attempt has status='overflow' and retry record links via retryOf.
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    let attempts = report["attempts"].as_array().unwrap();
    let first = attempts.iter().find(|a| a["status"] == "overflow").expect("first overflow record");
    let retry = attempts
        .iter()
        .find(|a| a["retryOf"] == first["attemptId"])
        .expect("Layer 4 retry must record retryOf pointing to first overflow attempt");
    assert_eq!(retry["status"], "completed");

    publisher.abort();
    server.abort();
    let _ = publisher.await;
    let _ = server.await;
    t.finish();
    forget(&sid);
    drop(core);
}
