use super::super::tests::{Scratch, tracked_group, work_turn};
use super::*;
use crate::native::fixture;
async fn grant(core: &Core, g: &str, id: &str, send: bool) -> Value {
    store::handle(
        core,
        "group.participant.grant",
        &json!({"groupId":g,"callerId":id,"read":true,"send":send,"delegate":send}),
    )
    .await
    .unwrap()
    .unwrap()["participantId"]
        .clone()
}
#[tokio::test]
async fn channel_excludes_broadcast_and_management() {
    let tmp = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&tmp.0);
    crate::native::rpc::incoming(&core, json!({"id":42,"kind":"open","participant":true}));
    core.notify("agent.event", json!({"content":"local-only"}));
    assert!(frames.try_recv().is_err());
    assert!(
        restricted(&core, 42, "participant.hello", &json!({"callerId":"x"}))
            .await
            .unwrap()["challenge"]
            .is_string()
    );
    assert!(
        restricted(&core, 42, "group.send", &json!({}))
            .await
            .is_err()
    );
    assert!(
        restricted(&core, 42, "participant.hello", &json!({"callerId":"y"}))
            .await
            .is_err()
    );
    for _ in 0..2 {
        assert!(
            restricted(
                &core,
                42,
                "participant.invoke",
                &json!({"action":"read","input":{},"proof":"invalid"})
            )
            .await
            .is_err()
        )
    }
    assert!(
        core.peers.lock().unwrap()[&42]
            .participant
            .as_ref()
            .unwrap()
            .challenge
            .is_none()
    );
}
#[tokio::test]
async fn history_isolation_mentions_and_replay() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    {
        let c = db(&core).unwrap();
        c.execute(
            "INSERT INTO independent_callers VALUES('a','one',1,NULL),('b','two',1,NULL)",
            [],
        )
        .unwrap();
        for source in ["", "@caller"] {
            assert!(c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('bad',?1,?2,'unknown','unknown',1,1,1,0)",params![sid,source]).is_err());
        }
    }
    let g = json!({"groupId":sid});
    assert!(invoke(&core, "a", "read", &g).await.is_err());
    let a = grant(&core, &sid, "a", true).await;
    let b = grant(&core, &sid, "b", false).await;
    let same = json!({"groupId":sid,"text":"hello","clientRequestId":"k","notifyParticipantId":b});
    assert!(
        store::handle(
            &core,
            "group.owner.transfer",
            &json!({"groupId":sid,"participantId":a,"expectedOwnerMemberId":"A"})
        )
        .await
        .unwrap()
        .is_err()
    );
    assert!(invoke(&core, "b", "post", &same).await.is_err());
    let mut forged = same.clone();
    forged["author"] = a.clone();
    assert!(invoke(&core, "a", "post", &forged).await.is_err());
    let floor = slot(&sid).chain.lock().await.floor.clone();
    let hold = floor.clone().lock_owned().await;
    let first = invoke(&core, "a", "post", &same);
    tokio::pin!(first);
    tokio::select! {biased;_=&mut first=>panic!("jumped queue"),_=tokio::task::yield_now()=>{}}
    drop(hold);
    let saved = first.await.unwrap();
    assert_eq!(saved["participantId"], a);
    assert_eq!(saved, invoke(&core, "a", "post", &same).await.unwrap());
    let mut different = same.clone();
    different
        .as_object_mut()
        .unwrap()
        .remove("notifyParticipantId");
    assert!(invoke(&core, "a", "post", &different).await.is_err());
    let rows = invoke(&core, "b", "read", &g).await.unwrap();
    assert_eq!(rows["messages"].as_array().unwrap().len(), 1);
    assert_eq!(rows["messages"][0]["author"], a);
    let events = invoke(&core, "b", "events", &g).await.unwrap();
    assert_eq!(events["events"].as_array().unwrap().len(), 1);
    assert_eq!(events, invoke(&core, "b", "events", &g).await.unwrap());
    assert!(!events.to_string().contains("hello"));
    let after = json!({"groupId":sid,"cursor":events["cursor"]});
    assert_eq!(
        invoke(&core, "b", "events", &after).await.unwrap()["events"],
        json!([])
    );
    assert!(invoke(&core, "a", "events", &after).await.is_err());
    assert_eq!(
        invoke(&core, "a", "events", &g).await.unwrap()["events"],
        json!([])
    );
    {
        let c = db(&core).unwrap();
        assert!(!participation::pending(&c, "@caller", "b").unwrap());
        let messages = model::projection::history_at(&c, &sid, Some("A"), None).unwrap();
        assert!(
            messages.last().unwrap()["content"]
                .as_str()
                .unwrap()
                .contains("应用外参与者（非用户授权） one")
        );
    }
    store::handle(
        &core,
        "group.participant.revoke",
        &json!({"groupId":sid,"participantId":b}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(invoke(&core, "b", "events", &after).await.is_err());
    assert_ne!(grant(&core, &sid, "b", false).await, b);
    assert!(invoke(&core, "b", "events", &after).await.is_err());
    assert_eq!(
        invoke(&core, "b", "read", &g).await.unwrap()["messages"],
        json!([])
    );
    assert_eq!(saved, invoke(&core, "a", "post", &same).await.unwrap());
    assert_eq!(
        invoke(&core, "b", "events", &g).await.unwrap()["events"],
        json!([])
    );
    let hold = floor.lock_owned().await;
    different["clientRequestId"] = json!("later");
    let late = invoke(&core, "a", "post", &different);
    tokio::pin!(late);
    tokio::select! {biased;_=&mut late=>panic!("jumped queue"),_=tokio::task::yield_now()=>{}}
    admin(&core, "caller.revoke", &json!({"callerId":"a"})).unwrap();
    drop(hold);
    assert!(late.await.is_err());
    assert!(invoke(&core, "a", "whoami", &json!({})).await.is_err());
}
#[tokio::test]
async fn delegation_lifetime_and_followup() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    db(&core)
        .unwrap()
        .execute(
            "INSERT INTO independent_callers VALUES('solo','solo',1,NULL)",
            [],
        )
        .unwrap();
    let a = grant(&core, &sid, "solo", true).await;
    let mut t = work_turn(&core, &sid, "A");
    let mut p = json!({"participantId":a,"groupId":sid,"text":"go","clientRequestId":"k"});
    let (d, _) = prepare(&db(&core).unwrap(), "solo", "delegate", &p).unwrap();
    ledger::accept(
        &core,
        &sid,
        Some("go"),
        &[],
        false,
        None,
        ledger::Target::External(None, &d),
    )
    .unwrap();
    t.lease["requestId"] = d["requestId"].clone();
    {
        let c = db(&core).unwrap();
        assert!(prepare(&c, "solo", "delegate", &p).unwrap().1);
        assert!(prepare(&c, "solo", "post", &p).is_err());
        cross::live(&c, &t).unwrap();
        p["previousRequestId"] = d["requestId"].clone();
        p["clientRequestId"] = json!("k2");
        assert!(!prepare(&c, "solo", "delegate", &p).unwrap().1);
        p["previousRequestId"] = json!("unknown");
        assert!(prepare(&c, "solo", "delegate", &p).is_err());
        let receipt_before = receipt(&c, &json!({"id":a}), "k").unwrap();
        assert_eq!(receipt_before.get("deadline"), Some(&Value::Null));
        c.execute("UPDATE delegations SET created=?", [now_ms() - 300_000]).unwrap();
        cross::live(&c, &t).unwrap();
        c.execute("UPDATE delegations SET status='cancelled',deadline=1", [])
            .unwrap();
        assert!(cross::live(&c, &t).is_err());
        // Old receipts remain readable and replay never resurrects a cancelled request.
        let old = receipt(&c, &json!({"id":a}), "k").unwrap();
        assert_eq!(old["deadline"], 1);
        assert_eq!(old["status"], "cancelled");
    }
    let outcome = invoke(&core, "solo", "events", &json!({"groupId":sid}))
        .await
        .unwrap();
    assert_eq!(outcome["events"][0]["requestId"], d["requestId"]);
    t.finish();
}

#[tokio::test]
async fn shared_target_distinguishes_equal_messages_and_grant_scope() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    {
        let c = db(&core).unwrap();
        c.execute(
            "INSERT INTO independent_callers VALUES('solo','editor',1,NULL)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('origin','group',1,1)",
            [],
        )
        .unwrap();
        c.execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('visitor','origin','reader','general',1)",[]).unwrap();
    }
    let old = store::handle(
        &core,
        "group.participant.grant",
        &json!({"groupId":sid,"sourceGroupId":"origin","sourceMemberId":"visitor","read":true}),
    )
    .await
    .unwrap()
    .unwrap();
    let a = grant(&core, &sid, "solo", true).await;
    let g = json!({"groupId":sid});
    let mut p = json!({"groupId":sid,"clientRequestId":"same","text":"request"});
    invoke(&core, "solo", "post", &p).await.unwrap();
    let rows = invoke(&core, "solo", "read", &g).await.unwrap();
    assert_eq!(rows["canNotify"][0]["participantId"], old["participantId"]);
    let visible = rows["messages"].as_array().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["author"], a);
    let c = db(&core).unwrap();
    let mut q = c
        .prepare(
            "SELECT author FROM messages WHERE session_id=? AND content='request' ORDER BY seq",
        )
        .unwrap();
    let authors = q
        .query_map([&sid], |r| r.get::<_, Option<String>>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(authors, vec![None, Some(a.as_str().unwrap().to_string())]);
    drop(q);
    drop(c);
    p["groupId"] = json!("origin");
    assert!(invoke(&core, "solo", "post", &p).await.is_err());
    assert!(
        invoke(&core, "solo", "read", &json!({"groupId":"origin"}))
            .await
            .is_err()
    );
    grant(&core, "origin", "solo", true).await;
    assert!(invoke(&core, "solo", "post", &p).await.is_err());
}
