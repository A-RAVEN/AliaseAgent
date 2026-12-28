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
        let receipt_before = receipt(&c, &json!({"id":a}), Some("k"), None).unwrap();
        assert_eq!(receipt_before.get("deadline"), Some(&Value::Null));
        c.execute("UPDATE delegations SET created=?", [now_ms() - 300_000]).unwrap();
        cross::live(&c, &t).unwrap();
        c.execute("UPDATE delegations SET status='cancelled',deadline=1", [])
            .unwrap();
        assert!(cross::live(&c, &t).is_err());
        // Old receipts remain readable and replay never resurrects a cancelled request.
        let old = receipt(&c, &json!({"id":a}), Some("k"), None).unwrap();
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

#[tokio::test]
async fn explicit_receipt_delivery_respects_can_read_and_preserves_replay_and_text_free_events() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    {
        let c = db(&core).unwrap();
        c.execute(
            "INSERT INTO independent_callers VALUES('reader','reader',1,NULL),('blind','blind',1,NULL)",
            [],
        )
        .unwrap();
        // Pre-grant public message and pre-grant work (must stay excluded by historyAfterSeq).
        c.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES('pre-msg',?,'assistant','PRE_GRANT_SECRET',1,'A','public')",
            [&sid],
        )
        .unwrap();
        let pre_seq = ledger::assign_inserted_seq(&c).unwrap();
        c.execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,updated,published_seq) VALUES('W-pre',?,'PRE_WORK','A','open',1,?)",
            params![&sid, pre_seq],
        )
        .unwrap();
    }
    let reader_pid = grant(&core, &sid, "reader", true).await;
    let blind_pid = store::handle(
        &core,
        "group.participant.grant",
        &json!({"groupId": sid, "callerId": "blind", "read": false, "send": true, "delegate": true}),
    )
    .await
    .unwrap()
    .unwrap()["participantId"]
        .clone();

    // 1) Reader delegates a request that produces a formal work, a public reply, and a private member tool record.
    let p_reader = json!({"participantId": reader_pid, "groupId": sid, "text": "implement feature X", "clientRequestId": "req-reader"});
    let (d_reader, is_replay) = prepare(&db(&core).unwrap(), "reader", "delegate", &p_reader).unwrap();
    assert!(!is_replay);
    let req_id = d_reader["requestId"].as_str().unwrap().to_owned();
    let send_id = d_reader["clientSendId"].as_str().unwrap().to_owned();
    let rec = Receipt::from(&d_reader, "group", d_reader.clone()).unwrap();
    ledger::accept(
        &core,
        &sid,
        Some("implement feature X"),
        &[],
        false,
        rec.as_ref(),
        ledger::Target::External(None, &d_reader),
    )
    .unwrap();
    let reply_seq: i64;
    {
        let c = db(&core).unwrap();
        // Formal work associated with this delegation after historyAfterSeq
        c.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES('we-1',?,'assistant','{}',2,'A','work-event')",
            [&sid],
        )
        .unwrap();
        let work_pub_seq = ledger::assign_inserted_seq(&c).unwrap();
        c.execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,updated,published_seq,request_id) VALUES('W-f3',?,'Build F3 module','A','done',2,?,?)",
            params![&sid, work_pub_seq, &req_id],
        )
        .unwrap();
        // Private member tool call (must NEVER leak into receipt delivery)
        c.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES('priv-1',?,'assistant','PRIVATE_SECRET_TOOL_OUTPUT',3,'A','private-to-author')",
            [&sid],
        )
        .unwrap();
        let _ = ledger::assign_inserted_seq(&c).unwrap();
        // Public reply attributed to this delegation
        c.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES('pub-1',?,'assistant','F3_PUBLIC_REPLY_TEXT',4,'A','public')",
            [&sid],
        )
        .unwrap();
        reply_seq = ledger::assign_inserted_seq(&c).unwrap();
        ledger::evidence(
            &c,
            &sid,
            Some(&send_id),
            "publicMessages",
            Some(&reply_seq.to_string()),
            None,
        )
        .unwrap();
        c.execute(
            "UPDATE delegations SET status='completed' WHERE id=?",
            [&req_id],
        )
        .unwrap();
        c.execute(
            "INSERT INTO participation_events(participant,kind,ref,version,request,outcome) VALUES(?,'result',?,1,?,'completed')",
            params![reader_pid.as_str().unwrap(), &req_id, &req_id],
        )
        .unwrap();
    }

    // Explicit `receipt` for caller with can_read=true includes `delivery.{publicSeqs, works}` and zero private leaks.
    let explicit = invoke(
        &core,
        "reader",
        "receipt",
        &json!({"groupId": sid, "clientRequestId": "req-reader"}),
    )
    .await
    .unwrap();
    assert_eq!(explicit["delivery"]["publicSeqs"], json!([reply_seq]));
    assert_eq!(
        explicit["delivery"]["works"],
        json!([{"id": "W-f3", "state": "done", "title": "Build F3 module"}])
    );
    let explicit_str = explicit.to_string();
    assert!(!explicit_str.contains("PRIVATE_SECRET_TOOL_OUTPUT"));
    assert!(!explicit_str.contains("PRE_WORK"));
    assert!(!explicit_str.contains("PRE_GRANT_SECRET"));

    // Idempotent `delegate` replay returns exact base receipt WITHOUT mutable `delivery`.
    let (replayed, was_replay) = prepare(&db(&core).unwrap(), "reader", "delegate", &p_reader).unwrap();
    assert!(was_replay);
    assert!(replayed.get("delivery").is_none());
    let base_from_result = result(&db(&core).unwrap(), "reader", &d_reader).unwrap();
    assert!(base_from_result.get("delivery").is_none());
    assert_eq!(replayed, base_from_result);

    // `participant events` remains strictly text-free (no work title or reply text).
    let ev = invoke(&core, "reader", "events", &json!({"groupId": sid}))
        .await
        .unwrap();
    let ev_str = ev.to_string();
    assert!(!ev_str.contains("Build F3 module"));
    assert!(!ev_str.contains("F3_PUBLIC_REPLY_TEXT"));
    assert!(!ev_str.contains("PRIVATE_SECRET_TOOL_OUTPUT"));

    // 2) Caller WITHOUT `can_read` receives base receipt with NO `delivery`.
    let p_blind = json!({"participantId": blind_pid, "groupId": sid, "text": "blind req", "clientRequestId": "req-blind"});
    let (d_blind, _) = prepare(&db(&core).unwrap(), "blind", "delegate", &p_blind).unwrap();
    ledger::accept(
        &core,
        &sid,
        Some("blind req"),
        &[],
        false,
        None,
        ledger::Target::External(None, &d_blind),
    )
    .unwrap();
    let blind_receipt = invoke(
        &core,
        "blind",
        "receipt",
        &json!({"groupId": sid, "clientRequestId": "req-blind"}),
    )
    .await
    .unwrap();
    assert_eq!(blind_receipt["clientRequestId"], "req-blind");
    assert!(blind_receipt.get("delivery").is_none());
}

#[tokio::test]
async fn receipt_matches_client_or_server_id_within_current_participant_only() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    db(&core)
        .unwrap()
        .execute(
            "INSERT INTO independent_callers VALUES('one','one',1,NULL),('two','two',1,NULL)",
            [],
        )
        .unwrap();
    let a = grant(&core, &sid, "one", true).await;
    let b = grant(&core, &sid, "two", true).await;
    assert_ne!(a, b);
    // Delegate as caller `one` so a `delegations` row and a caller receipt exist.
    let p = json!({"participantId":a,"groupId":sid,"text":"go","clientRequestId":"k-one"});
    let (d, _) = prepare(&db(&core).unwrap(), "one", "delegate", &p).unwrap();
    let req = d["requestId"].as_str().unwrap().to_owned();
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
    // Positive: clientRequestId, server requestId, and both together hit the same receipt,
    // and the returned clientRequestId is the real table value.
    let by_key = invoke(
        &core,
        "one",
        "receipt",
        &json!({"groupId":sid,"clientRequestId":"k-one"}),
    )
    .await
    .unwrap();
    let by_req = invoke(
        &core,
        "one",
        "receipt",
        &json!({"groupId":sid,"requestId":req}),
    )
    .await
    .unwrap();
    let both = invoke(
        &core,
        "one",
        "receipt",
        &json!({"groupId":sid,"clientRequestId":"k-one","requestId":req}),
    )
    .await
    .unwrap();
    assert_eq!(by_req, by_key);
    assert_eq!(both, by_key);
    assert_eq!(by_req["clientRequestId"], "k-one");
    assert_eq!(by_req["requestId"], req);
    assert_eq!(by_req["participantId"], a);
    // Neither key is an input error, not a lookup.
    let missing = invoke(&core, "one", "receipt", &json!({"groupId":sid}))
        .await
        .unwrap_err();
    assert_eq!(missing.code, -32602);
    // Negative: another caller cannot read `one`'s receipt by either id.
    for query in [
        json!({"groupId":sid,"requestId":req}),
        json!({"groupId":sid,"clientRequestId":"k-one"}),
        json!({"groupId":sid,"clientRequestId":"k-one","requestId":req}),
    ] {
        let err = invoke(&core, "two", "receipt", &query).await.unwrap_err();
        assert_eq!(err.code, -32602);
        assert!(err.message.contains("找不到这条回执"));
    }
    // Negative: both ids must hit the SAME row of the same participant.
    let mut p2 = p.clone();
    p2["clientRequestId"] = json!("k-two");
    p2["text"] = json!("go again");
    let (d2, _) = prepare(&db(&core).unwrap(), "one", "delegate", &p2).unwrap();
    let req2 = d2["requestId"].as_str().unwrap().to_owned();
    ledger::accept(
        &core,
        &sid,
        Some("go again"),
        &[],
        false,
        None,
        ledger::Target::External(None, &d2),
    )
    .unwrap();
    let mismatch = invoke(
        &core,
        "one",
        "receipt",
        &json!({"groupId":sid,"clientRequestId":"k-one","requestId":req2}),
    )
    .await
    .unwrap_err();
    assert_eq!(mismatch.code, -32602);
    assert!(mismatch.message.contains("找不到这条回执"));
    // Negative: a plain `post` receipt has no server requestId (published), so requestId never matches it.
    invoke(
        &core,
        "one",
        "post",
        &json!({"groupId":sid,"text":"hello","clientRequestId":"k-post"}),
    )
    .await
    .unwrap();
    let posted = invoke(
        &core,
        "one",
        "receipt",
        &json!({"groupId":sid,"clientRequestId":"k-post"}),
    )
    .await
    .unwrap();
    assert_eq!(posted["status"], "published");
    assert!(posted["requestId"].is_null());
    for query in [
        json!({"groupId":sid,"requestId":"k-post"}),
        json!({"groupId":sid,"clientRequestId":"k-post","requestId":req}),
    ] {
        let err = invoke(&core, "one", "receipt", &query).await.unwrap_err();
        assert_eq!(err.code, -32602);
        assert!(err.message.contains("找不到这条回执"));
    }
    // Negative: revoking and re-granting yields a new participantId that cannot read old receipts.
    store::handle(
        &core,
        "group.participant.revoke",
        &json!({"groupId":sid,"participantId":a}),
    )
    .await
    .unwrap()
    .unwrap();
    let a2 = grant(&core, &sid, "one", true).await;
    assert_ne!(a2, a);
    for query in [
        json!({"groupId":sid,"requestId":req}),
        json!({"groupId":sid,"clientRequestId":"k-one"}),
        json!({"groupId":sid,"clientRequestId":"k-one","requestId":req}),
    ] {
        let err = invoke(&core, "one", "receipt", &query).await.unwrap_err();
        assert_eq!(err.code, -32602);
        assert!(err.message.contains("找不到这条回执"));
    }
    // The other participant is unaffected by that revoke.
    let other = invoke(
        &core,
        "two",
        "receipt",
        &json!({"groupId":sid,"clientRequestId":"k-two"}),
    )
    .await
    .unwrap_err();
    assert_eq!(other.code, -32602);
    assert!(other.message.contains("找不到这条回执"));
}
