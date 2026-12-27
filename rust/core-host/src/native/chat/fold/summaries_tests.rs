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
