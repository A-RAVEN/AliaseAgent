use super::*;
use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};

fn message(c: &Connection, sid: &str, id: &str, seq: i64, body: &str) {
    c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES(?1,?2,?3,'user',?4,?2)",params![id,seq,sid,body]).unwrap();
}

pub(in crate::native::chat) fn seed_node(
    c: &Connection,
    sid: &str,
    mid: &str,
    level: i64,
    rows: &[Value],
) -> i64 {
    c.execute("INSERT INTO summary_nodes(session_id,member_id,level,start_seq,end_seq,node_type,summary_json,token_cost,covered_min_seq,covered_max_seq,source_proof)
        VALUES(?1,?2,?3,?4,?5,'summary',?6,8,?4,?5,?7)",params![sid,mid,level,rows.first().unwrap()["seq"].as_i64(),rows.last().unwrap()["seq"].as_i64(),
        json!({"content":[{"type":"text","text":"已有摘要"}]}).to_string(),fold::proof(rows)]).unwrap();
    c.last_insert_rowid()
}

#[tokio::test]
async fn recall_versions_visibility_atomicity_and_rejoin() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    let sid = tracked_group(core);
    {
        let c = db(core).unwrap();
        message(&c, &sid, "pin", 10, "原\n话");
        c.execute(
            "UPDATE group_members SET history_after_seq=10 WHERE id='B'",
            [],
        )
        .unwrap();
    }
    let mut p = json!({"sessionId":sid,"memberId":"A","messageId":"pin","expectedVersion":0,"retained":true});
    let get = |p: &Value| rpc(core, "context.retention.get", p, None);
    let set = |p: &Value| rpc(core, "context.retention.set", p, Some("test-device"));
    p["contentVersion"] = get(&p).unwrap()["contentVersion"].clone();
    let mut batch = p.clone();
    batch["targets"] =
        json!([p,{"memberId":"B","expectedVersion":0,"contentVersion":p["contentVersion"]}]);
    assert!(set(&batch).is_err());
    assert_eq!(get(&p).unwrap()["version"], 0);
    assert_eq!(set(&p).unwrap()["items"][0]["version"], 1);
    assert_eq!(set(&p).unwrap()["items"][0]["version"], 1);
    let old = p.clone();
    p["expectedVersion"] = json!(1);
    p["retained"] = json!(false);
    assert_eq!(set(&p).unwrap()["items"][0]["version"], 2);
    assert!(set(&old).is_err());
    p["expectedVersion"] = json!(2);
    p["retained"] = json!(true);
    set(&p).unwrap();
    {
        let c = db(core).unwrap();
        c.execute("UPDATE group_members SET name='改名' WHERE id='A'", [])
            .unwrap();
        assert_eq!(retained(&c, &sid, "A").unwrap()[0]["valid"], true);
        c.execute("UPDATE messages SET content='修订' WHERE id='pin'", [])
            .unwrap();
        assert_eq!(retained(&c, &sid, "A").unwrap()[0]["valid"], false);
        c.execute("UPDATE group_members SET removed_at=5 WHERE id='A'", [])
            .unwrap();
        c.execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('new',?,'改名','general',10)",[&sid]).unwrap();
        assert!(retained(&c, &sid, "new").unwrap().is_empty());
    }
    assert!(get(&p).is_err());
}

#[tokio::test]
async fn recall_blocks_excess_before_generation() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    let sid = tracked_group(core);
    let mut turn = work_turn(core, &sid, "A");
    turn.lease["visibilitySeq"] = json!(11);
    let cfg = model::Config::load(core, &sid, Some("A")).unwrap();
    message(
        &db(core).unwrap(),
        &sid,
        "over",
        10,
        &"超长原文".repeat(cfg.window as usize + 1),
    );
    let mut p = json!({"sessionId":sid,"memberId":"A","messageId":"over","expectedVersion":0,"retained":true});
    p["contentVersion"] =
        rpc(core, "context.retention.get", &p, None).unwrap()["contentVersion"].clone();
    let preview = rpc(core, "context.retention.set", &p, None).unwrap();
    assert!(preview["preview"][0]["excessTokens"].as_i64().unwrap() > 0);
    let error = fold::project(&turn, &cfg, &cfg.system, &json!([]), false)
        .await
        .err()
        .unwrap();
    assert!(
        error.message.contains("over") && error.message.contains("tokens"),
        "{}",
        error.message
    );
}

#[tokio::test]
async fn recall_proven_contributions_paging_and_permissions() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    let sid = tracked_group(core);
    let turn = work_turn(core, &sid, "A");
    let (node, reference) = {
        let c = db(core).unwrap();
        message(&c, &sid, "ref", 10, "参考材料");
        message(&c, &sid, "one", 11, "第一条");
        message(&c, &sid, "hidden", 12, "B的私密信息");
        c.execute(
            "UPDATE messages SET author='B',visibility='private-to-author' WHERE id='hidden'",
            [],
        )
        .unwrap();
        message(&c, &sid, "two", 13, &"长原文😀".repeat(500));
        let history = model::history(&turn, &c).unwrap();
        let rows = &history[history.len() - 3..];
        assert_eq!(rows[0]["id"], "ref");
        let other = seed_node(&c, &sid, "A", 1, &rows[..1]);
        let a = seed_node(&c, &sid, "A", 1, &rows[1..2]);
        let b = seed_node(&c, &sid, "A", 1, &rows[2..]);
        let parent = seed_node(&c, &sid, "A", 2, &rows[1..]);
        for (x, y) in [(a, other), (parent, a), (parent, b)] {
            c.execute(
                "INSERT INTO summary_dependencies VALUES(?,?)",
                params![x, y],
            )
            .unwrap();
        }
        let token = handle(&c, &sid, "A", parent, &history).unwrap().unwrap();
        assert!(sources::read(&c, &sid, "A", &json!({"sourceRef":token}), 8192).is_err());
        (parent, token)
    };
    activate(&turn, &[node]).unwrap();
    let mut args = json!({"sourceRef":reference});
    let mut cfg = model::Config::load(core, &sid, Some("A")).unwrap();
    let call =
        json!({"name":"read_context_source","id":"tool","input":args,"sourceBudgetBytes":1024});
    assert!(model::tool(&turn, &cfg, &call).await.is_err());
    cfg.names.push("read_context_source".into());
    assert!(
        model::tool(&turn, &cfg, &call)
            .await
            .unwrap_err()
            .message
            .contains("execution_permission_required")
    );
    let mut settings: Value =
        serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
    settings["agent_types"]["general"]["tools"] = json!(["read_context_source"]);
    std::fs::write(&core.config, settings.to_string()).unwrap();
    crate::native::chat::tests::publish_then_claim(&turn, "check", "review source");
    let mut authorized = turn.clone();
    authorized.work_execution = work::snapshot(&turn).unwrap();
    let mut second = call.clone();
    second["id"] = json!("authorized");
    let result = model::tool(&authorized, &cfg, &second).await.unwrap();
    let body = result["content"].as_str().unwrap();
    assert!(body.contains("仅供查证") && body.contains("第一条"));
    assert!(!body.contains("参考材料") && !body.contains("私密信息"));
    let c = db(core).unwrap();
    assert!(sources::read(&c, &sid, "B", &args, 1024).is_err());
    assert!(sources::read(&c, "other", "A", &args, 1024).is_err());
    assert!(sources::read(&c, &sid, "A", &args, 8).is_err());
    let mut text = String::new();
    for _ in 0..30 {
        let result = sources::read(&c, &sid, "A", &args, 1024).unwrap();
        assert!(result.to_string().len() <= 1024);
        for item in result["items"].as_array().unwrap() {
            text.push_str(item["text"].as_str().unwrap());
        }
        if result["nextCursor"].is_null() {
            break;
        }
        args["cursor"] = result["nextCursor"].clone();
    }
    assert_eq!(text, format!("第一条{}", "长原文😀".repeat(500)));
    assert!(
        sources::read(
            &c,
            &sid,
            "A",
            &json!({"sourceRef":reference,"cursor":"fake"}),
            1024
        )
        .is_err()
    );
    c.execute("INSERT INTO summary_dependencies VALUES(?1,?1)", [node])
        .unwrap();
    assert!(sources::read(&c, &sid, "A", &args, 1024).is_err());
    c.execute("DELETE FROM summary_dependencies WHERE node_id=?", [node])
        .unwrap();
    assert!(sources::read(&c, &sid, "A", &args, 1024).is_err());
    c.execute(
        "UPDATE summary_nodes SET source_proof=NULL WHERE id=?",
        [node],
    )
    .unwrap();
    assert!(
        handle(&c, &sid, "A", node, &model::history(&turn, &c).unwrap())
            .unwrap()
            .is_none()
    );
}
