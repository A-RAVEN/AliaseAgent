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
    let core = open();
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
    let again = l2(&t, &cfg, &children, None).await.unwrap();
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
async fn truncated_parent_reuses_children_and_only_recomputes_changed_piece() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let (url, server) = crate::gateway::tests::sequence("split-carrier", false, 5, None).await;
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
    let (updated, _) = l1(&t, &cfg, &rows, &[], None).await.unwrap();
    assert_eq!(updated.text, first.text);
    server.await.unwrap();
    let report = usage::list(&core, &json!({"sessionId":sid,"memberId":"A"})).unwrap();
    let a = report["attempts"].as_array().unwrap();
    assert_eq!(a.len(), 5);
    assert_eq!(a[0]["compaction"]["outcome"], "truncated");
    assert_eq!(a[0]["compaction"]["reuseCount"], 1);
    assert_eq!(a[1]["compaction"]["reuseCount"], 2);
    assert_eq!(a[2]["compaction"]["reuseCount"], 1);
    assert_eq!(a[3]["compaction"]["outcome"], "truncated");
    assert_eq!(a[4]["compaction"]["reuseCount"], 0);
    assert_eq!(
        a.iter()
            .map(|r| r["bodySha256"].as_str().unwrap())
            .collect::<HashSet<_>>()
            .len(),
        5
    );
    t.finish();
    forget(&sid);
}
