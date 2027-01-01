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
        restricted(&core, 42, &json!(1), "participant.hello", &json!({"callerId":"x"}))
            .await
            .unwrap()
            .unwrap()["challenge"]
            .is_string()
    );
    assert!(
        restricted(&core, 42, &json!(2), "group.send", &json!({}))
            .await
            .is_err()
    );
    assert!(
        restricted(&core, 42, &json!(3), "participant.hello", &json!({"callerId":"y"}))
            .await
            .is_err()
    );
    for _ in 0..2 {
        assert!(
            restricted(
                &core,
                42,
                &json!(4),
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
async fn delegation_label_survives_revocation_and_never_applies_to_posts() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let sid = tracked_group(&core);
    db(&core).unwrap().execute(
        "INSERT INTO independent_callers VALUES('a','one',1,NULL),('b','two',1,NULL)", [],
    ).unwrap();
    let a = grant(&core, &sid, "a", true).await;
    let b = store::handle(&core, "group.participant.grant",
        &json!({"groupId":sid,"callerId":"b","read":true,"send":true,"delegate":false}))
        .await.unwrap().unwrap()["participantId"].clone();
    let request = |id: &Value, key: &str| {
        json!({"groupId":sid,"participantId":id,"clientRequestId":key,"text":key})
    };
    let (d, _) = prepare(&db(&core).unwrap(), "a", "delegate", &request(&a, "go")).unwrap();
    ledger::accept(&core, &sid, Some("go"), &[], false, None, ledger::Target::External(None, &d)).unwrap();
    for caller in ["a", "b"] {
        invoke(&core, caller, "post", &json!({"groupId":sid,"text":caller,"clientRequestId":"post"}))
            .await.unwrap();
    }
    let labels = || {
        let c = db(&core).unwrap();
        c.prepare("SELECT h.label,h.at_upgrade FROM messages m JOIN history_labels h ON h.message=m.id
                   WHERE m.session_id=?1 AND m.author IN (?2,?3) ORDER BY m.seq")
            .unwrap().query_map(params![sid,a.as_str(),b.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            }).unwrap().collect::<Result<Vec<_>, _>>().unwrap()
    };
    let expected = vec![
        (format!("应用外委托方（已获本群委托权限） one [{}]", a.as_str().unwrap()), 0),
        (format!("应用外参与者（非用户授权） one [{}]", a.as_str().unwrap()), 0),
        (format!("应用外参与者（非用户授权） two [{}]", b.as_str().unwrap()), 0),
    ];
    assert_eq!(labels(), expected);
    assert!(prepare(&db(&core).unwrap(), "b", "delegate", &request(&b, "no")).is_err());
    let next = request(&a, "next");
    let (pending, _) = prepare(&db(&core).unwrap(), "a", "delegate", &next).unwrap();
    store::handle(&core, "group.participant.revoke", &json!({"groupId":sid,"participantId":a}))
        .await.unwrap().unwrap();
    assert!(prepare(&db(&core).unwrap(), "a", "delegate", &next).is_err());
    assert!(ledger::accept(&core, &sid, Some("next"), &[], false, None,
        ledger::Target::External(None, &pending)).is_err());
    assert_eq!(labels(), expected);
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

fn canonical(path: &std::path::Path) -> String {
    let text = std::fs::canonicalize(path).unwrap().to_string_lossy().into_owned();
    text.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(text)
}
async fn register(core: &Core, name: &str, policy: Value) -> String {
    let created = admin(core, "caller.register", &json!({"name": name})).unwrap();
    let id = created["callerId"].as_str().unwrap().to_owned();
    if !policy.is_null() {
        let mut p = policy;
        p["callerId"] = json!(id);
        admin(core, "caller.policy.set", &p).unwrap();
    }
    id
}
fn add_template(core: &Core, name: &str, tools: Value) {
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
    let mut template = settings["agent_types"]["general"].clone();
    template["tools"] = tools;
    settings["agent_types"][name] = template;
    std::fs::write(&core.config, settings.to_string()).unwrap();
}
#[tokio::test]
async fn participant_lifecycle_needs_explicit_policy_and_narrow_templates() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let ws = tmp.0.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let id = register(&core, "Codex", Value::Null).await;
    // Zero default rights: every lifecycle action refuses with one message and no detail.
    for (action, payload) in [
        ("templates", json!({})),
        ("create", json!({"clientRequestId":"k","workspace":ws.to_string_lossy(),"owner":{"name":"甲","templateName":"general"}})),
        ("archive", json!({"groupId":"any"})),
    ] {
        let err = invoke(&core, &id, action, &payload).await.unwrap_err();
        assert!(err.message.contains("没有有效授权"), "{action}: {}", err.message);
    }
    admin(
        &core,
        "caller.policy.set",
        &json!({"callerId":id,"canCreateGroup":true,"allowedTemplates":["general"],
            "allowedWorkspaces":[ws.to_string_lossy()]}),
    )
    .unwrap();
    // `templates` accepts no fields at all.
    let extra = invoke(&core, &id, "templates", &json!({"group":"x"})).await.unwrap_err();
    assert!(extra.message.contains("额外参数"), "{}", extra.message);
    let listed = invoke(&core, &id, "templates", &json!({})).await.unwrap();
    let names: Vec<_> = listed["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["general"]);
    let summary = listed["templates"][0].as_object().unwrap();
    let keys: Vec<_> = summary.keys().cloned().collect();
    assert_eq!(keys, vec!["external", "name", "tools"]);
    assert_eq!(listed["maxActiveGroups"], 20);
    assert_eq!(listed["activeOwnedGroups"], 0);
    assert_eq!(listed["allowedWorkspaces"], json!([canonical(&ws)]));
    assert_eq!(listed["rolePresets"].as_array().unwrap().len(), 6);
    // Zero secret leakage: the fixture config holds an api_key, a base URL and a prompt.
    let text = listed.to_string();
    for secret in ["example.invalid", "\"test\"", "api_key", "base_url", "fixture", "provider", "system_prompt"] {
        assert!(!text.contains(secret), "templates leaked {secret}: {text}");
    }
    // A template that disappears from the config drops out of the live view.
    let mut settings: Value = serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
    settings["agent_types"].as_object_mut().unwrap().remove("general");
    std::fs::write(&core.config, settings.to_string()).unwrap();
    let emptied = invoke(&core, &id, "templates", &json!({})).await.unwrap();
    assert_eq!(emptied["templates"], json!([]));
}
#[tokio::test]
async fn participant_create_validates_allowlists_names_quota_and_replays() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    add_template(&core, "other", json!(["read_file"]));
    let repo = tmp.0.join("repo");
    let repo2 = tmp.0.join("repo2");
    for dir in [&repo, &repo2] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let a = register(
        &core,
        "Codex",
        json!({"canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":1,
            "allowedTemplates":["general"],"allowedWorkspaces":[repo.to_string_lossy()]}),
    )
    .await;
    let valid = |key: &str| {
        json!({"clientRequestId":key,"title":"隔离群","workspace":repo.to_string_lossy(),
            "owner":{"name":"甲","templateName":"general"},
            "members":[{"name":"乙","templateName":"general"}]})
    };
    // Strict top-level whitelist: no privileged or forged field is accepted.
    for (key, value) in [
        ("_createScope", json!("local")),
        ("parentGroupId", json!("other")),
        ("sourceGroupId", json!("other")),
        ("sourceMemberId", json!("m")),
        ("participantId", json!("p")),
        ("ownerKind", json!("external")),
        ("externalParticipants", json!([])),
        ("parentSessionId", json!("other")),
        ("callerId", json!(a)),
        ("author", json!("甲")),
    ] {
        let mut payload = valid("k-forged");
        payload[key] = value;
        let err = invoke(&core, &a, "create", &payload).await.unwrap_err();
        assert!(err.message.contains("额外参数"), "{key}: {}", err.message);
    }
    // Member objects accept only name/templateName/rolePreset/overrides.
    for (key, value) in [
        ("id", json!("m1")),
        ("memberId", json!("m1")),
        ("overrides", json!({"model":"other"})),
    ] {
        let mut payload = valid("k-member");
        if key == "overrides" {
            payload["members"][0]["overrides"] = value;
        } else {
            payload["members"][0][key] = value;
        }
        assert!(invoke(&core, &a, "create", &payload).await.is_err(), "{key}");
    }
    let mut extra_member = valid("k-extra");
    extra_member["members"][0]["author"] = json!("甲");
    assert!(invoke(&core, &a, "create", &extra_member).await.is_err());
    // A member may not take the caller's own name, nor repeat another member's name.
    let mut same_as_caller = valid("k-name");
    same_as_caller["owner"]["name"] = json!("Codex");
    let err = invoke(&core, &a, "create", &same_as_caller).await.unwrap_err();
    assert!(err.message.contains("同名"), "{}", err.message);
    let mut duplicate = valid("k-dup");
    duplicate["members"][0]["name"] = json!("甲");
    let err = invoke(&core, &a, "create", &duplicate).await.unwrap_err();
    assert!(err.message.contains("重名") || err.message.contains("重复"), "{}", err.message);
    // Template allowlist and live config both gate the template.
    let mut outside_template = valid("k-template");
    outside_template["owner"]["templateName"] = json!("other");
    let err = invoke(&core, &a, "create", &outside_template).await.unwrap_err();
    assert!(err.message.contains("template_not_allowed"), "{}", err.message);
    // Workspace escapes: sibling prefix collision, parent traversal, missing directory.
    for (label, workspace) in [
        ("prefix", repo2.to_string_lossy().into_owned()),
        ("parent", format!("{}\\..\\repo2", repo.to_string_lossy())),
        ("missing", tmp.0.join("nope").to_string_lossy().into_owned()),
        ("relative", "repo".to_owned()),
    ] {
        let mut payload = valid("k-ws");
        payload["workspace"] = json!(workspace);
        assert!(invoke(&core, &a, "create", &payload).await.is_err(), "{label}");
    }
    let mut no_key = valid("");
    no_key.as_object_mut().unwrap().remove("clientRequestId");
    assert!(invoke(&core, &a, "create", &no_key).await.is_err());
    let mut no_workspace = valid("k-ws-missing");
    no_workspace.as_object_mut().unwrap().remove("workspace");
    assert!(invoke(&core, &a, "create", &no_workspace).await.is_err());
    // None of the refusals above created anything.
    {
        let c = db(&core).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    // The first real create is atomic: group, ownership, receipt and one grant.
    let created = invoke(&core, &a, "create", &valid("k1")).await.unwrap();
    assert_eq!(created["replayed"], false);
    assert_eq!(created["createdByCallerId"], a);
    assert_eq!(created["clientRequestId"], "k1");
    assert_eq!(created["title"], "隔离群");
    assert_eq!(created["workspace"], json!(canonical(&repo)));
    assert!(created["ownerMemberId"].is_string());
    assert_eq!(created["members"].as_array().unwrap().len(), 2);
    let group = created["groupId"].as_str().unwrap().to_owned();
    let participant = created["participantId"].as_str().unwrap().to_owned();
    {
        let c = db(&core).unwrap();
        assert_eq!(c.query_row("SELECT created_by_caller_id FROM session_ownership WHERE session_id=?", [&group], |r| r.get::<_, String>(0)).unwrap(), a);
        let row: (String, String, String, bool, bool, bool, i64) = c.query_row(
            "SELECT id,source,member,can_read,can_send,can_delegate,after_seq FROM external_participants WHERE target=?",
            [&group], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).unwrap();
        assert_eq!(row, (participant.clone(), "@caller".into(), a.clone(), true, true, true, 0));
        assert_eq!(c.query_row("SELECT count(*) FROM external_participants WHERE target=?", [&group], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
    // Quota: one active owned group fills maxActiveGroups = 1, but a replay is free.
    let mut second = valid("k2");
    second["title"] = json!("第二个群");
    let quota = invoke(&core, &a, "create", &second).await.unwrap_err();
    assert!(quota.message.contains("group_quota_exceeded"), "{}", quota.message);
    let replayed = invoke(&core, &a, "create", &valid("k1")).await.unwrap();
    assert_eq!(replayed["replayed"], true);
    assert_eq!(replayed["groupId"], json!(group));
    assert_eq!(replayed["participantId"], json!(participant));
    assert_eq!(replayed["createdByCallerId"], json!(a));
    {
        let c = db(&core).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
    let mut conflict = valid("k1");
    conflict["title"] = json!("另一个标题");
    let conflict = invoke(&core, &a, "create", &conflict).await.unwrap_err();
    assert!(conflict.message.contains("request_conflict"), "{}", conflict.message);
    // The idempotency domain is per caller: the same key for caller B is a new group.
    let b = register(
        &core,
        "Claude",
        json!({"canCreateGroup":true,"allowedTemplates":["general"],
            "allowedWorkspaces":[repo.to_string_lossy()]}),
    )
    .await;
    let mut other = valid("k1");
    other["owner"]["name"] = json!("丙");
    other["members"][0]["name"] = json!("丁");
    let created_b = invoke(&core, &b, "create", &other).await.unwrap();
    assert_ne!(created_b["groupId"], json!(group));
    assert_eq!(created_b["createdByCallerId"], json!(b));
    assert_eq!(created_b["replayed"], false);
    // The caller's own view flags own groups and reports the quota in use.
    let who = invoke(&core, &a, "whoami", &json!({})).await.unwrap();
    assert_eq!(who["capabilities"], json!({"canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":1,"activeOwnedGroups":1}));
    assert_eq!(who["groups"].as_array().unwrap().len(), 1);
    assert_eq!(who["groups"][0]["createdBySelf"], true);
    // A revoked in-group grant is never re-created by a replay.
    store::handle(&core, "group.participant.revoke", &json!({"groupId":group,"participantId":participant})).await.unwrap().unwrap();
    let denied = invoke(&core, &a, "create", &valid("k1")).await.unwrap_err();
    assert!(denied.message.contains("没有有效授权"), "{}", denied.message);
    // A deleted group is reported, never rebuilt.
    store::handle(&core, "group.delete", &json!({"groupId":group})).await.unwrap().unwrap();
    let deleted = invoke(&core, &a, "create", &valid("k1")).await.unwrap_err();
    assert!(deleted.message.contains("group_deleted") || deleted.message.contains("没有有效授权"), "{}", deleted.message);
    {
        let c = db(&core).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM sessions WHERE id=?", [&group], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
#[tokio::test]
async fn participant_create_presets_only_narrow_tools_and_append_the_prompt() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let ws = tmp.0.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let id = register(
        &core,
        "Codex",
        json!({"canCreateGroup":true,"maxActiveGroups":20,"allowedTemplates":["general"],
            "allowedWorkspaces":[ws.to_string_lossy()]}),
    )
    .await;
    let base = json!({"clientRequestId":"k-preset","workspace":ws.to_string_lossy()});
    // Template `general` carries read_file/read_image; dev-coder may only keep read_file.
    let mut payload = base.clone();
    payload["owner"] = json!({"name":"甲","templateName":"general","rolePreset":"dev-coder",
        "overrides":{"systemPromptAppend":"补充要求"}});
    payload["members"] = json!([{"name":"乙","templateName":"general","rolePreset":"dev-reviewer"}]);
    let created = invoke(&core, &id, "create", &payload).await.unwrap();
    let presets = created["appliedPresets"].as_array().unwrap();
    assert_eq!(presets.len(), 2);
    assert_eq!(presets[0]["member"], "甲");
    assert_eq!(presets[0]["preset"], "dev-coder");
    assert_eq!(presets[0]["tools"], json!(["read_file"]));
    assert_eq!(presets[1]["member"], "乙");
    assert_eq!(presets[1]["preset"], "dev-reviewer");
    let group = created["groupId"].as_str().unwrap().to_owned();
    let owner = created["ownerMemberId"].as_str().unwrap().to_owned();
    let owner_row = store::handle(&core, "group.view", &json!({"groupId":group,"memberId":owner})).await.unwrap();
    assert!(owner_row.is_ok());
    let members = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    let row = members["groups"].as_array().unwrap().iter().find(|g| g["id"] == json!(group)).unwrap().clone();
    let owner_view = row["members"].as_array().unwrap().iter().find(|m| m["id"] == json!(owner)).unwrap().clone();
    assert_eq!(owner_view["overrides"]["toolsSubset"], json!(["read_file"]));
    let prompt = owner_view["overrides"]["systemPromptAppend"].as_str().unwrap();
    assert!(prompt.contains("你是软件开发群的编码员"), "{prompt}");
    assert!(prompt.ends_with("补充要求"), "{prompt}");
    assert_eq!(owner_view["effective"]["tools"], json!(["read_file"]));
    // The caller's own toolsSubset narrows further and never widens the preset.
    let mut narrowed = base.clone();
    narrowed["clientRequestId"] = json!("k-narrow");
    narrowed["owner"] = json!({"name":"甲","templateName":"general","rolePreset":"dev-owner",
        "overrides":{"toolsSubset":["read_image"]}});
    let created = invoke(&core, &id, "create", &narrowed).await.unwrap();
    assert_eq!(created["appliedPresets"][0]["tools"], json!([]));
    // An unknown preset is refused, never silently ignored.
    let mut unknown = base.clone();
    unknown["clientRequestId"] = json!("k-unknown");
    unknown["owner"] = json!({"name":"甲","templateName":"general","rolePreset":"dev-nobody"});
    let err = invoke(&core, &id, "create", &unknown).await.unwrap_err();
    assert!(err.message.contains("rolePreset"), "{}", err.message);
    // Forbidden override fields are still rejected by the shared validator.
    let mut forbidden = base.clone();
    forbidden["clientRequestId"] = json!("k-forbidden");
    forbidden["owner"] = json!({"name":"甲","templateName":"general","overrides":{"model":"other"}});
    assert!(invoke(&core, &id, "create", &forbidden).await.is_err());
    // Malformed override types or unknown tools with rolePreset are rejected, never silently dropped.
    for (req_id, overrides) in [
        ("k-bad-tools-type", json!({"toolsSubset": "read_file"})),
        ("k-unknown-tool", json!({"toolsSubset": ["no_such_tool"]})),
        ("k-bad-prompt-type", json!({"systemPromptAppend": 123})),
    ] {
        let mut bad = base.clone();
        bad["clientRequestId"] = json!(req_id);
        bad["owner"] = json!({"name":"甲","templateName":"general","rolePreset":"dev-coder","overrides":overrides});
        assert!(invoke(&core, &id, "create", &bad).await.is_err(), "{req_id} must be rejected");
    }
    // coordinator-planner preset inherits default writablePaths via prepare_member().
    let mut planner_req = base.clone();
    planner_req["clientRequestId"] = json!("k-coord-planner");
    planner_req["owner"] = json!({"name":"规划员","templateName":"general","rolePreset":"coordinator-planner"});
    let planner_created = invoke(&core, &id, "create", &planner_req).await.unwrap();
    let planner_gid = planner_created["groupId"].as_str().unwrap().to_owned();
    let planner_mid = planner_created["ownerMemberId"].as_str().unwrap().to_owned();
    let groups_after = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    let p_row = groups_after["groups"].as_array().unwrap().iter().find(|g| g["id"] == planner_gid).unwrap();
    let p_member = p_row["members"].as_array().unwrap().iter().find(|m| m["id"] == planner_mid).unwrap();
    assert_eq!(
        p_member["overrides"]["writablePaths"],
        json!(["openspec/**", "Docs/**", "docs/**", "*.md"])
    );
}
#[tokio::test]
async fn participant_archive_is_owner_only_idempotent_and_blocks_every_write() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let ws = tmp.0.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let policy = json!({"canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":20,
        "allowedTemplates":["general"],"allowedWorkspaces":[ws.to_string_lossy()]});
    let a = register(&core, "Codex", policy.clone()).await;
    let b = register(&core, "Claude", policy).await;
    let created = invoke(
        &core,
        &a,
        "create",
        &json!({"clientRequestId":"k1","title":"自建群","workspace":ws.to_string_lossy(),
            "owner":{"name":"甲","templateName":"general"}}),
    )
    .await
    .unwrap();
    let group = created["groupId"].as_str().unwrap().to_owned();
    let owner_member = created["ownerMemberId"].as_str().unwrap().to_owned();
    // A receipt for a post that happened while the group was still active.
    invoke(&core, &a, "post", &json!({"groupId":group,"text":"归档前的发言","clientRequestId":"p1"})).await.unwrap();
    // `archive` accepts one field only.
    let extra = invoke(&core, &a, "archive", &json!({"groupId":group,"archivedByKind":"user"})).await.unwrap_err();
    assert!(extra.message.contains("额外参数"), "{}", extra.message);
    // Foreign group, user group and missing group all answer with the same denial.
    let foreign = invoke(&core, &b, "archive", &json!({"groupId":group})).await.unwrap_err();
    assert!(foreign.message.contains("没有有效授权"), "{}", foreign.message);
    let missing = invoke(&core, &a, "archive", &json!({"groupId":"no-such-group"})).await.unwrap_err();
    assert_eq!(foreign.message, missing.message);
    let user_group = store::handle(
        &core,
        "group.create",
        &json!({"title":"用户群","owner":{"name":"甲","templateName":"general"},"workspace":ws.to_string_lossy()}),
    )
    .await
    .unwrap()
    .unwrap()["group"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let user_err = invoke(&core, &a, "archive", &json!({"groupId":user_group})).await.unwrap_err();
    assert_eq!(user_err.message, foreign.message);
    // Caller B is refused on every entry with the very same denial, so neither
    // the group's existence nor its content leaks, and nothing on it changes.
    let messages_before: i64 = db(&core)
        .unwrap()
        .query_row("SELECT count(*) FROM messages WHERE session_id=?", [&group], |r| r.get(0))
        .unwrap();
    assert!(messages_before > 0);
    for (action, payload) in [
        ("read", json!({"groupId":group})),
        ("post", json!({"groupId":group,"text":"越权发言","clientRequestId":"b1"})),
        ("delegate", json!({"groupId":group,"text":"越权委托","clientRequestId":"b2"})),
    ] {
        let err = invoke(&core, &b, action, &payload).await.unwrap_err();
        assert_eq!(err.message, DENIED, "{action}: {}", err.message);
    }
    assert_eq!(foreign.message, DENIED);
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row("SELECT count(*) FROM messages WHERE session_id=?", [&group], |r| r.get::<_, i64>(0))
            .unwrap(),
        messages_before
    );
    let after_foreign = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    assert!(after_foreign["groups"].as_array().unwrap().iter().any(|g| g["id"] == json!(group)));
    assert_eq!(after_foreign["archivedCount"], 0);
    // Idle preconditions: a locked chain and a busy group are both refused, never awaited.
    {
        let state = slot(&group);
        let held = state.chain.lock().await;
        let busy = invoke(&core, &a, "archive", &json!({"groupId":group})).await.unwrap_err();
        assert!(busy.message.starts_with("busy:"), "{}", busy.message);
        drop(held);
    }
    core.set_busy(&group, true);
    let busy = invoke(&core, &a, "archive", &json!({"groupId":group})).await.unwrap_err();
    assert!(busy.message.starts_with("busy:"), "{}", busy.message);
    core.set_busy(&group, false);
    // An unarchived child group blocks the parent until it is archived itself.
    {
        let c = db(&core).unwrap();
        c.execute("INSERT INTO sessions(id,title,kind,created_at,updated_at,parent_group_id,owner_member_id) VALUES('child','子群','group',1,1,?1,'m-child')", [&group]).unwrap();
    }
    let child = invoke(&core, &a, "archive", &json!({"groupId":group})).await.unwrap_err();
    assert!(child.message.starts_with("has_children"), "{}", child.message);
    {
        let c = db(&core).unwrap();
        c.execute("DELETE FROM sessions WHERE id='child'", []).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM session_archives", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
    let archived = invoke(&core, &a, "archive", &json!({"groupId":group})).await.unwrap();
    assert_eq!(archived["archived"], true);
    assert_eq!(archived["alreadyArchived"], false);
    let again = invoke(&core, &a, "archive", &json!({"groupId":group})).await.unwrap();
    assert_eq!(again["alreadyArchived"], true);
    assert_eq!(again["archivedAt"], archived["archivedAt"]);
    {
        let c = db(&core).unwrap();
        let row: (String, Option<String>) = c.query_row(
            "SELECT archived_by_kind,archived_by_id FROM session_archives WHERE session_id=?", [&group],
            |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(row, ("caller".to_owned(), Some(a.clone())));
    }
    // Archiving released the quota and hid the group from the active views.
    let who = invoke(&core, &a, "whoami", &json!({})).await.unwrap();
    assert_eq!(who["capabilities"]["activeOwnedGroups"], 0);
    assert_eq!(who["groups"], json!([]));
    let listed = store::handle(&core, "session.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(listed["archivedCount"], 1);
    assert!(listed["sessions"].as_array().unwrap().iter().all(|s| s["id"] != json!(group)));
    // Every write and model-launch path is refused with the same message.
    for (action, payload) in [
        ("post", json!({"groupId":group,"text":"再来一句","clientRequestId":"p2"})),
        ("delegate", json!({"groupId":group,"text":"请回复","clientRequestId":"d1"})),
    ] {
        let err = invoke(&core, &a, action, &payload).await.unwrap_err();
        assert!(err.message.contains("该群已归档"), "{action}: {}", err.message);
    }
    for (method, payload) in [
        ("group.send", json!({"groupId":group,"text":"hi"})),
        ("agent.send", json!({"sessionId":group,"text":"hi"})),
        ("group.step.retry", json!({"groupId":group,"stepId":"s","attemptId":"a"})),
        ("group.step.end", json!({"groupId":group,"stepId":"s","attemptId":"a"})),
    ] {
        let err = crate::native::chat::handle(&core, method, &payload).await.unwrap().unwrap_err();
        assert!(err.message.contains("该群已归档"), "{method}: {}", err.message);
    }
    let child_err = store::handle(
        &core,
        "group.child.create",
        &json!({"parentGroupId":group,"sourceMemberId":owner_member,"clientRequestId":"c1","members":[{"templateName":"general"}]}),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(child_err.message.contains("该群已归档"), "{}", child_err.message);
    let parent_err = store::handle(
        &core,
        "group.parent.set",
        &json!({"groupId":user_group,"expectedParentGroupId":null,"parentGroupId":group}),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(parent_err.message.contains("该群已归档"), "{}", parent_err.message);
    // Explicit groupId read-only access still works for an authorized caller.
    let read = invoke(&core, &a, "read", &json!({"groupId":group})).await.unwrap();
    assert!(read["messages"].as_array().unwrap().iter().any(|m| m["text"] == "归档前的发言"));
    let receipt = invoke(&core, &a, "receipt", &json!({"groupId":group,"clientRequestId":"p1"})).await.unwrap();
    assert_eq!(receipt["clientRequestId"], "p1");
    let view = store::handle(&core, "group.view", &json!({"groupId":group,"memberId":owner_member})).await.unwrap();
    assert!(view.is_ok());
    let messages = store::handle(&core, "message.query", &json!({"sessionId":group,"pageSize":50})).await.unwrap();
    assert!(messages.is_ok());
}
#[tokio::test]
async fn restore_returns_the_group_without_regranting_and_ignores_the_quota() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let ws = tmp.0.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    let a = register(
        &core,
        "Codex",
        json!({"canCreateGroup":true,"canArchiveOwnGroup":true,"maxActiveGroups":2,
            "allowedTemplates":["general"],"allowedWorkspaces":[ws.to_string_lossy()]}),
    )
    .await;
    let mut groups = Vec::new();
    for key in ["k1", "k2"] {
        let created = invoke(
            &core,
            &a,
            "create",
            &json!({"clientRequestId":key,"title":format!("群{key}"),"workspace":ws.to_string_lossy(),
                "owner":{"name":"甲","templateName":"general"}}),
        )
        .await
        .unwrap();
        groups.push(created);
    }
    let first = groups[0]["groupId"].as_str().unwrap().to_owned();
    let second = groups[1]["groupId"].as_str().unwrap().to_owned();
    let participant = groups[0]["participantId"].as_str().unwrap().to_owned();
    // Revoke the caller's in-group grant, then let the user archive and restore.
    store::handle(&core, "group.participant.revoke", &json!({"groupId":first,"participantId":participant})).await.unwrap().unwrap();
    assert!(invoke(&core, &a, "read", &json!({"groupId":first})).await.is_err());
    store::handle(&core, "group.archive", &json!({"groupId":first})).await.unwrap().unwrap();
    // Restoring ignores the caller's quota: it may exceed maxActiveGroups again.
    admin(&core, "caller.policy.set", &json!({"callerId":a,"maxActiveGroups":1})).unwrap();
    store::handle(&core, "group.archive", &json!({"groupId":second})).await.unwrap().unwrap();
    let who = invoke(&core, &a, "whoami", &json!({})).await.unwrap();
    assert_eq!(who["capabilities"]["activeOwnedGroups"], 0);
    for group in [&first, &second] {
        let restored = store::handle(&core, "group.restore", &json!({"groupId":group})).await.unwrap().unwrap();
        assert_eq!(restored["restored"], true);
        assert_eq!(restored["alreadyActive"], false);
    }
    let who = invoke(&core, &a, "whoami", &json!({})).await.unwrap();
    assert_eq!(who["capabilities"]["activeOwnedGroups"], 2);
    assert_eq!(who["groups"].as_array().unwrap().len(), 1);
    assert_eq!(who["groups"][0]["groupId"], json!(second));
    // The revoked grant stays revoked after the restore.
    assert!(invoke(&core, &a, "read", &json!({"groupId":first})).await.is_err());
    assert!(invoke(&core, &a, "post", &json!({"groupId":first,"text":"x","clientRequestId":"p1"})).await.is_err());
    let listed = store::handle(&core, "session.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(listed["archivedCount"], 0);
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 2);
}

/// `participant create` forwards `loadWorkspaceInstructions` instead of letting
/// the whitelist swallow it: the group reads back `false` and L1 stays skipped,
/// and a non-boolean value is an error rather than a silent default.
#[tokio::test]
async fn participant_create_forwards_load_workspace_instructions() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let ws = tmp.0.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::write(ws.join("AGENTS.md"), "项目规则正文").unwrap();
    let a = register(
        &core,
        "Codex",
        json!({"canCreateGroup":true,"allowedTemplates":["general"],
            "allowedWorkspaces":[ws.to_string_lossy()]}),
    )
    .await;
    let input = |key: &str, flag: Value| {
        json!({"clientRequestId":key,"workspace":ws.to_string_lossy(),
            "owner":{"name":"甲","templateName":"general"},"loadWorkspaceInstructions":flag})
    };
    let created = invoke(&core, &a, "create", &input("k-off", json!(false)))
        .await
        .unwrap();
    let group = created["groupId"].as_str().unwrap().to_owned();
    let member = created["ownerMemberId"].as_str().unwrap().to_owned();
    assert_eq!(created["loadWorkspaceInstructions"], false);
    let view = store::handle(&core, "group.view", &json!({"groupId":group,"memberId":member}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view["loadWorkspaceInstructions"], false);
    let skipped = view["promptLayers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["layer"] == "L1")
        .unwrap();
    assert_eq!(skipped["status"], "skipped");
    assert_eq!(skipped["reason"], "workspace_instructions_disabled");
    // The default stays `true`, so an omitted field keeps loading L1.
    let mut default_input = input("k-default", Value::Null);
    default_input.as_object_mut().unwrap().remove("loadWorkspaceInstructions");
    let on = invoke(&core, &a, "create", &default_input).await.unwrap();
    assert_eq!(on["loadWorkspaceInstructions"], true);
    let on_group = on["groupId"].as_str().unwrap().to_owned();
    let on_member = on["ownerMemberId"].as_str().unwrap().to_owned();
    let on_view = store::handle(&core, "group.view", &json!({"groupId":on_group,"memberId":on_member}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(on_view["loadWorkspaceInstructions"], true);
    assert!(on_view["promptLayers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["layer"] == "L1" && l["status"] == "loaded"));
    // A non-boolean must be refused, never coerced to the default.
    let error = invoke(&core, &a, "create", &input("k-bad", json!("off")))
        .await
        .unwrap_err();
    assert_eq!(error.code, -32602, "{}", error.message);
    // The replayed receipt reports the same stored switch.
    let replay = invoke(&core, &a, "create", &input("k-off", json!(false)))
        .await
        .unwrap();
    assert_eq!(replay["replayed"], true);
    assert_eq!(replay["groupId"], json!(group));
    assert_eq!(replay["loadWorkspaceInstructions"], false);
}

fn contains_key_recursive(v: &Value, needle: &str) -> bool {
    match v {
        Value::Object(map) => {
            if map.contains_key(needle) {
                return true;
            }
            map.values().any(|child| contains_key_recursive(child, needle))
        }
        Value::Array(arr) => arr.iter().any(|child| contains_key_recursive(child, needle)),
        _ => false,
    }
}

#[tokio::test]
async fn direct_room_open_idempotency_archive_reopen_and_fixed_boundaries() {
    let tmp = Scratch::new();
    let core = fixture::core(&tmp.0);
    let cid = register(&core, "ClaudeCode", json!({})).await;

    // 1. Open direct room idempotently.
    let opened = admin(&core, "caller.direct.open", &json!({"callerId": cid})).unwrap();
    assert_eq!(opened["created"], true);
    let gid = opened["groupId"].as_str().unwrap().to_owned();
    let pid = opened["participantId"].as_str().unwrap().to_owned();
    assert_eq!(opened["group"]["directExternal"], true);
    assert_eq!(opened["group"]["ownerRequired"], false);
    assert_eq!(opened["group"]["ownerKind"], "none");
    assert_eq!(opened["group"]["directParticipant"]["id"], pid);
    assert!(opened["group"].get("availableCallers").is_none());

    let reopened = admin(&core, "caller.direct.open", &json!({"callerId": cid})).unwrap();
    assert_eq!(reopened["created"], false);
    assert_eq!(reopened["groupId"], gid);

    // caller.list exposes online=false and directGroupId.
    let listed = admin(&core, "caller.list", &json!({})).unwrap();
    let row = listed["callers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["callerId"] == cid)
        .unwrap();
    assert_eq!(row["online"], false);
    assert_eq!(row["directGroupId"], gid);

    // 2. Fixed boundaries reject mutations while session.rename succeeds.
    assert!(store::handle(&core, "group.member.add", &json!({"groupId":gid,"name":"甲","templateName":"general"})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.member.remove", &json!({"groupId":gid,"memberId":"m1"})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.member.update", &json!({"groupId":gid,"memberId":"m1","name":"乙"})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.owner.transfer", &json!({"groupId":gid,"expectedOwnerMemberId":"","participantId":pid})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.update", &json!({"groupId":gid,"reactionsEnabled":true})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.participant.grant", &json!({"groupId":gid,"callerId":cid,"read":true})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.participant.revoke", &json!({"groupId":gid,"participantId":pid})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.parent.set", &json!({"groupId":gid,"expectedParentGroupId":null,"parentGroupId":"other"})).await.unwrap().is_err());
    assert!(store::handle(&core, "group.child.create", &json!({"parentGroupId":gid,"sourceMemberId":"m1","clientRequestId":"c1","members":[]})).await.unwrap().is_err());
    assert!(invoke(&core, &cid, "delegate", &json!({"groupId":gid,"text":"nope","clientRequestId":"d1"})).await.is_err());

    let renamed = store::handle(&core, "session.rename", &json!({"sessionId":gid,"title":"我的直聊"})).await.unwrap().unwrap();
    assert_eq!(renamed["session"]["title"], "我的直聊");
    assert_eq!(renamed["session"]["directExternal"], true);

    // 3. Archiving direct room lets caller.direct.open create a brand-new active room.
    store::handle(&core, "group.archive", &json!({"groupId":gid})).await.unwrap().unwrap();
    let fresh = admin(&core, "caller.direct.open", &json!({"callerId": cid, "title": "新直聊"})).unwrap();
    assert_eq!(fresh["created"], true);
    let gid2 = fresh["groupId"].as_str().unwrap().to_owned();
    assert_ne!(gid2, gid);

    // 4. Revoking caller turns direct room read-only.
    admin(&core, "caller.revoke", &json!({"callerId": cid})).unwrap();
    assert!(
        crate::native::chat::group::handle(
            &core,
            "group.send",
            &json!({"groupId": gid2, "text": "after revoke"}),
        )
        .await
        .is_err()
    );
    assert!(admin(&core, "caller.direct.open", &json!({"callerId": cid})).is_err());
}

#[tokio::test]
async fn direct_room_text_and_attachments_zero_model_and_read_isolation() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let tmp = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&tmp.0);
    crate::native::rpc::incoming(&core, json!({"id":10,"kind":"open","participant":false}));
    let cid = register(&core, "ClaudeCode", json!({})).await;
    let opened = admin(&core, "caller.direct.open", &json!({"callerId": cid})).unwrap();
    let gid = opened["groupId"].as_str().unwrap().to_owned();

    // Generic .txt rejected without allowAnyFile, accepted with allowAnyFile=true.
    let txt_b64 = STANDARD.encode(b"hello direct attachment\n");
    assert!(
        crate::native::resources::files::handle(
            &core,
            None,
            "attachment.upload",
            &json!({"filename":"notes.txt","base64":txt_b64})
        )
        .is_err()
    );
    let uploaded_txt = crate::native::resources::files::handle(
        &core,
        None,
        "attachment.upload",
        &json!({"filename":"notes.txt","base64":txt_b64,"allowAnyFile":true}),
    )
    .unwrap();
    let txt_path = uploaded_txt["path"].as_str().unwrap().to_owned();

    // 1x1 PNG image upload with allowAnyFile=true.
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
        0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
        0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let png_b64 = STANDARD.encode(png_bytes);
    let uploaded_png = crate::native::resources::files::handle(
        &core,
        None,
        "attachment.upload",
        &json!({"filename":"pixel.png","base64":png_b64,"allowAnyFile":true}),
    )
    .unwrap();
    let png_path = uploaded_png["path"].as_str().unwrap().to_owned();

    // Send text + both attachments in direct room -> delivered, zero model calls, replay preserves status="delivered".
    let res = crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({
            "groupId": gid,
            "text": "请查收附件",
            "attachments": [png_path, txt_path],
            "clientSendId": "direct-send-1"
        }),
    )
    .await
    .unwrap();
    assert_eq!(res["status"], "delivered");
    let seq1 = res["triggerSeq"].as_i64().unwrap();

    let replay = crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({
            "groupId": gid,
            "text": "请查收附件",
            "attachments": [png_path, txt_path],
            "clientSendId": "direct-send-1"
        }),
    )
    .await
    .unwrap();
    assert_eq!(replay["status"], "delivered");
    assert_eq!(replay["triggerSeq"], seq1);

    // Pure attachment-only message (empty text) also succeeds in direct room.
    let res_only = crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({
            "groupId": gid,
            "text": "",
            "attachments": [txt_path],
            "clientSendId": "direct-send-2"
        }),
    )
    .await
    .unwrap();
    assert_eq!(res_only["status"], "delivered");

    // Zero gateway attempts.
    {
        let c = db(&core).unwrap();
        let attempts: i64 = c
            .query_row("SELECT count(*) FROM gateway_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(attempts, 0);
    }

    // participant read returns both messages including pure-attachment message with metadata.
    let read = invoke(&core, &cid, "read", &json!({"groupId": gid}))
        .await
        .unwrap();
    let msgs = read["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    let atts0 = msgs[0]["attachments"].as_array().unwrap();
    assert_eq!(atts0.len(), 2);
    assert_eq!(atts0[0]["mime"], "image/png");
    assert!(atts0[0]["path"].as_str().unwrap().ends_with(".png"));
    assert_eq!(atts0[1]["mime"], "text/plain");
    assert_eq!(atts0[1]["size"], 24);
    assert_eq!(msgs[1]["text"], "");
    assert_eq!(msgs[1]["attachments"].as_array().unwrap().len(), 1);

    // group_external_read (include_attachments = false) NEVER returns attachment paths or pure-attachment rows.
    {
        let c = db(&core).unwrap();
        let pid = opened["participantId"].as_str().unwrap();
        let cross_view = crate::native::chat::cross::public_read(
            &c,
            &json!({"id": pid, "after": 0, "delegate": false}),
            &json!({"groupId": gid, "limit": 20}),
            false,
            false,
        )
        .unwrap();
        let cross_msgs = cross_view["messages"].as_array().unwrap();
        assert_eq!(cross_msgs.len(), 1);
        assert!(cross_msgs[0].get("attachments").is_none());
        assert!(!cross_view.to_string().contains(&txt_path));
    }

    // Missing attachment file is reported with missing: true.
    std::fs::remove_file(&txt_path).unwrap();
    let read_after_rm = invoke(&core, &cid, "read", &json!({"groupId": gid}))
        .await
        .unwrap();
    let atts_rm = read_after_rm["messages"][0]["attachments"].as_array().unwrap();
    assert_eq!(atts_rm[1]["missing"], true);

    // Drain prior notifications, then participant post emits completionNotice(kind="external_message").
    while frames.try_recv().is_ok() {}
    invoke(
        &core,
        &cid,
        "post",
        &json!({"groupId": gid, "text": "收到，我来修", "clientRequestId": "post-1"}),
    )
    .await
    .unwrap();
    let mut saw_external_notice = false;
    while let Ok(raw) = frames.try_recv() {
        if let Ok(frame) = serde_json::from_slice::<Value>(&raw)
            && let Some(text) = frame.get("text").and_then(Value::as_str)
            && let Ok(msg) = serde_json::from_str::<Value>(text)
            && msg["method"] == "agent.event"
            && msg["params"]["type"] == "session.activity"
            && msg["params"]["data"]["completionNotice"]["kind"] == "external_message"
        {
            assert_eq!(
                msg["params"]["data"]["completionNotice"]["senderName"],
                "ClaudeCode"
            );
            saw_external_notice = true;
        }
    }
    assert!(saw_external_notice, "participant post must broadcast completionNotice.kind=external_message");
}

#[tokio::test]
async fn normal_group_external_only_mention_short_circuits_and_mixed_mention_triggers_both() {
    let tmp = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&tmp.0);
    let sid = tracked_group(&core);
    let cid = register(&core, "ExtHelper", json!({})).await;
    let ext_pid = grant(&core, &sid, &cid, true).await;
    let ext_pid_str = ext_pid.as_str().unwrap().to_owned();

    // Drain setup frames.
    while frames.try_recv().is_ok() {}

    // Disable spontaneous reactions AND verify external-only @ExtHelper short-circuits with zero internal replies.
    {
        let c = db(&core).unwrap();
        c.execute("UPDATE sessions SET reactions_enabled=0 WHERE id=?", [&sid]).unwrap();
    }
    let only_res = crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({"groupId": sid, "text": "@ExtHelper 请单独确认一下", "clientSendId": "ext-only-1"}),
    )
    .await
    .unwrap();
    assert_eq!(only_res["status"], "delivered");
    let evs = invoke(&core, &cid, "events", &json!({"groupId": sid})).await.unwrap();
    assert!(
        evs["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event"] == "mention" && e["groupId"] == sid),
        "external-only mention must record mention event: {evs}"
    );
    // Verify ZERO group_host execution commands were dispatched for external-only mention.
    while let Ok(raw) = frames.try_recv() {
        if let Ok(frame) = serde_json::from_slice::<Value>(&raw) {
            assert_ne!(
                frame["kind"], "execution.command",
                "external-only mention must never start internal group_host: {frame}"
            );
        }
    }
    {
        let c = db(&core).unwrap();
        let attempts: i64 = c
            .query_row("SELECT count(*) FROM gateway_attempts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(attempts, 0);
    }

    // Even when the group has an external owner (cross-group member), external-only @ExtHelper still short-circuits cleanly!
    let _ = ext_pid_str;
    {
        let c = db(&core).unwrap();
        c.execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('parent-g','group',1,1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES('parent-m','parent-g','ParentOwner','general',1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('ext-owner-p',?1,'parent-g','parent-m','ParentOwner',1,1,1,0)",
            params![sid],
        )
        .unwrap();
        c.execute(
            "UPDATE sessions SET owner_member_id='ext-owner-p' WHERE id=?1",
            params![sid],
        )
        .unwrap();
    }
    let ext_owner_res = crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({"groupId": sid, "text": "@ExtHelper 外部群主场景验证", "clientSendId": "ext-only-2"}),
    )
    .await
    .unwrap();
    assert_eq!(ext_owner_res["status"], "delivered");
    while let Ok(raw) = frames.try_recv() {
        if let Ok(frame) = serde_json::from_slice::<Value>(&raw) {
            assert_ne!(
                frame["kind"], "execution.command",
                "external-owner external-only mention must not start internal group_host: {frame}"
            );
        }
    }

    // Restore internal owner and verify mixed @ExtHelper @A triggers BOTH external mention AND internal group_host chain.
    let (_first_member, first_name) = {
        let c = db(&core).unwrap();
        let fm: String = c
            .query_row(
                "SELECT id FROM group_members WHERE group_session_id=? ORDER BY rowid LIMIT 1",
                [&sid],
                |r| r.get(0),
            )
            .unwrap();
        let fnm: String = c
            .query_row(
                "SELECT name FROM group_members WHERE id=?",
                [&fm],
                |r| r.get(0),
            )
            .unwrap();
        c.execute(
            "UPDATE sessions SET owner_member_id=?1 WHERE id=?2",
            params![fm, sid],
        )
        .unwrap();
        (fm, fnm)
    };
    let evs_before = invoke(&core, &cid, "events", &json!({"groupId": sid})).await.unwrap();
    let cursor_before = evs_before["cursor"].as_str().unwrap().to_owned();
    let mixed_core = core.clone();
    let mixed_sid = sid.clone();
    let mixed_task = tokio::spawn(async move {
        crate::native::chat::group::handle(
            &mixed_core,
            "group.send",
            &json!({
                "groupId": mixed_sid,
                "text": format!("@ExtHelper @{first_name} 一起看下"),
                "clientSendId": "mixed-1"
            }),
        )
        .await
    });
    // Wait for internal chain dispatch command (`execution.command`).
    let mut saw_group_host = false;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline && !saw_group_host {
        if let Ok(Some(raw)) = tokio::time::timeout(std::time::Duration::from_millis(100), frames.recv()).await
            && let Ok(frame) = serde_json::from_slice::<Value>(&raw)
            && frame["kind"] == "execution.command"
        {
            saw_group_host = true;
        }
    }
    mixed_task.abort();
    let _ = mixed_task.await;
    assert!(saw_group_host, "mixed mention must dispatch internal execution.command chain");
    let evs2 = invoke(
        &core,
        &cid,
        "events",
        &json!({"groupId": sid, "cursor": cursor_before}),
    )
    .await
    .unwrap();
    assert!(
        evs2["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event"] == "mention"),
        "mixed mention must also wake external participant: {evs2}"
    );
    *slot(&sid).chain.lock().await = Default::default();
    drop(frames);
    drop(core);
}

#[tokio::test]
async fn participant_listen_streaming_timeout_refcount_revoke_and_mobile_strip() {
    let tmp = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&tmp.0);
    // Open peer 1 (desktop) and peer 2 (paired mobile) to verify desktop/mobile caller.presence split & strip_internal.
    crate::native::rpc::incoming(&core, json!({"id":1,"kind":"open","participant":false}));
    crate::native::rpc::incoming(&core, json!({"id":2,"kind":"open","participant":false}));
    let phone_hash = core.mobile.grant_test_session(&tmp.0);
    core.peers.lock().unwrap().get_mut(&2).unwrap().device = Some(phone_hash.clone());

    let cid = register(&core, "ClaudeCode", json!({})).await;
    let opened = admin(&core, "caller.direct.open", &json!({"callerId": cid})).unwrap();
    let gid = opened["groupId"].as_str().unwrap().to_owned();

    // Mobile group.list & session.rename must strip ALL callerId recursively.
    let mut list_val = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    crate::native::rpc::strip_internal(&mut list_val);
    assert!(!contains_key_recursive(&list_val, "callerId"), "mobile group.list leaked callerId: {list_val}");
    let mut rename_val = store::handle(&core, "session.rename", &json!({"sessionId": gid, "title": "直聊测试"})).await.unwrap().unwrap();
    crate::native::rpc::strip_internal(&mut rename_val);
    assert!(!contains_key_recursive(&rename_val, "callerId"), "mobile session.rename leaked callerId: {rename_val}");

    // Helper to open & authenticate a participant peer.
    let open_and_listen = |core: Core, peer_id: u64, input: Value| {
        let cid = cid.clone();
        async move {
            crate::native::rpc::incoming(&core, json!({"id": peer_id, "kind": "open", "participant": true}));
            let hello = restricted(&core, peer_id, &json!(1), "participant.hello", &json!({"callerId": cid}))
                .await
                .unwrap()
                .unwrap();
            let nonce = hello["challenge"].as_str().unwrap();
            let proof = crate::caller_key::sign(&core.profile, &cid, nonce, "listen", &input).unwrap();
            restricted(
                &core,
                peer_id,
                &json!(2),
                "participant.invoke",
                &json!({"action": "listen", "input": input, "proof": proof}),
            )
            .await
        }
    };

    // 1. One-shot maxWaitMs timeout returns empty events cleanly.
    let timeout_res = open_and_listen(core.clone(), 50, json!({"maxWaitMs": 80}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(timeout_res["events"].as_array().unwrap().len(), 0);
    assert!(timeout_res["cursor"].as_str().unwrap().starts_with(&format!("caller:{cid}:")));
    assert!(!core.is_caller_online(&cid));

    // 2. Streaming listener 1 goes online, broadcasts caller.presence (desktop has callerId, mobile strips callerId).
    while frames.try_recv().is_ok() {}
    let listen1 = tokio::spawn(open_and_listen(core.clone(), 51, json!({})));
    // Wait for initial id=2 ack and caller.presence.
    let mut saw_ack = false;
    let mut saw_desktop_presence = false;
    let mut saw_mobile_presence_stripped = false;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline && !(saw_ack && saw_desktop_presence && saw_mobile_presence_stripped) {
        if let Ok(Some(raw)) = tokio::time::timeout(std::time::Duration::from_millis(100), frames.recv()).await
            && let Ok(frame) = serde_json::from_slice::<Value>(&raw)
        {
            let pid = frame["id"].as_u64().unwrap_or(0);
            if let Some(text) = frame.get("text").and_then(Value::as_str)
                && let Ok(msg) = serde_json::from_str::<Value>(text)
            {
                if pid == 51 && msg["id"] == 2 && msg["result"]["listening"] == true {
                    saw_ack = true;
                }
                if pid == 1
                    && msg["method"] == "agent.event"
                    && msg["params"]["type"] == "caller.presence"
                    && msg["params"]["data"]["online"] == true
                {
                    assert_eq!(msg["params"]["data"]["callerId"], cid);
                    assert_eq!(msg["params"]["data"]["name"], "ClaudeCode");
                    assert_eq!(msg["params"]["data"]["directGroupId"], gid);
                    saw_desktop_presence = true;
                }
                if pid == 2
                    && msg["method"] == "agent.event"
                    && msg["params"]["type"] == "caller.presence"
                    && msg["params"]["data"]["online"] == true
                {
                    assert!(!contains_key_recursive(&msg["params"], "callerId"));
                    assert_eq!(msg["params"]["data"]["name"], "ClaudeCode");
                    assert_eq!(msg["params"]["data"]["directGroupId"], gid);
                    saw_mobile_presence_stripped = true;
                }
            }
        }
    }
    assert!(saw_ack, "listener must receive initial id=2 listening=true ack");
    assert!(saw_desktop_presence, "desktop must receive caller.presence with callerId");
    assert!(saw_mobile_presence_stripped, "mobile must receive caller.presence without callerId");
    assert!(core.is_caller_online(&cid));

    // Paired mobile group.list & session.list must preserve online=true and valid avatarSeed while stripping callerId.
    let mobile_groups = crate::native::rpc::route(
        &core,
        2,
        Some(phone_hash.as_str()),
        "group.list",
        &json!({}),
    )
    .await
    .unwrap();
    assert!(!contains_key_recursive(&mobile_groups, "callerId"), "mobile group.list leaked callerId");
    let m_direct = mobile_groups["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == gid)
        .unwrap();
    assert_eq!(m_direct["directParticipant"]["online"], true);
    assert_eq!(m_direct["externalParticipants"][0]["online"], true);
    assert_eq!(
        m_direct["directParticipant"]["avatarSeed"],
        json!(crate::native::rpc::scope_seed(&cid))
    );
    assert_eq!(
        m_direct["externalParticipants"][0]["avatarSeed"],
        json!(crate::native::rpc::scope_seed(&cid))
    );
    let mobile_sessions = crate::native::rpc::route(
        &core,
        2,
        Some(phone_hash.as_str()),
        "session.list",
        &json!({}),
    )
    .await
    .unwrap();
    assert!(!contains_key_recursive(&mobile_sessions, "callerId"), "mobile session.list leaked callerId");
    let m_sess = mobile_sessions["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == gid)
        .unwrap();
    assert_eq!(m_sess["directParticipant"]["online"], true);
    assert_eq!(
        m_sess["directParticipant"]["avatarSeed"],
        json!(crate::native::rpc::scope_seed(&cid))
    );

    // Send a direct room message -> listener 51 immediately receives participant.events push!
    crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({"groupId": gid, "text": "实时推送验证", "clientSendId": "push-1"}),
    )
    .await
    .unwrap();
    let mut saw_push = false;
    let deadline2 = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    while tokio::time::Instant::now() < deadline2 && !saw_push {
        if let Ok(Some(raw)) = tokio::time::timeout(std::time::Duration::from_millis(100), frames.recv()).await
            && let Ok(frame) = serde_json::from_slice::<Value>(&raw)
        {
            if frame["id"] == 51
                && let Some(text) = frame.get("text").and_then(Value::as_str)
                && let Ok(msg) = serde_json::from_str::<Value>(text)
                && msg["method"] == "participant.events"
            {
                assert_eq!(msg["params"]["events"][0]["groupId"], gid);
                assert_eq!(msg["params"]["events"][0]["event"], "mention");
                saw_push = true;
            }
        }
    }
    assert!(saw_push, "streaming listener must receive pushed participant.events");

    // 3. Second conflicting global listener is rejected with caller_listener_conflict;
    //    takeover: true replaces peer 51 cleanly without offline flicker, and two distinct group-filtered
    //    listeners keep refcount=2 until both close or caller.revoke kicks them.
    let conflict_err = open_and_listen(core.clone(), 52, json!({}))
        .await
        .unwrap_err();
    assert!(
        conflict_err.message.contains("caller_listener_conflict"),
        "{conflict_err}"
    );
    assert_eq!(core.caller_connection_count(&cid), 1);

    let listen_takeover = tokio::spawn(open_and_listen(core.clone(), 53, json!({"takeover": true})));
    tokio::time::timeout(std::time::Duration::from_secs(2), listen1)
        .await
        .expect("evicted peer 51 must exit promptly on takeover")
        .unwrap()
        .unwrap();
    assert_eq!(core.caller_connection_count(&cid), 1);
    assert!(core.is_caller_online(&cid));
    crate::native::rpc::incoming(&core, json!({"id": 53, "kind": "close"}));
    listen_takeover.await.unwrap().unwrap();
    assert!(!core.is_caller_online(&cid));

    // Distinct single-group listeners coexist (refcount=2) and keep online=true when first closes.
    let g2 = tracked_group(&core);
    grant(&core, &g2, &cid, false).await;
    let listen_g1 = tokio::spawn(open_and_listen(core.clone(), 54, json!({"groupId": gid})));
    let listen_g2 = tokio::spawn(open_and_listen(core.clone(), 55, json!({"groupId": g2})));
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(core.caller_connection_count(&cid), 2);
    crate::native::rpc::incoming(&core, json!({"id": 54, "kind": "close"}));
    listen_g1.await.unwrap().unwrap();
    assert_eq!(core.caller_connection_count(&cid), 1);
    assert!(core.is_caller_online(&cid));

    admin(&core, "caller.revoke", &json!({"callerId": cid})).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), listen_g2)
        .await
        .expect("revoked caller listener must exit promptly")
        .unwrap()
        .unwrap();
    assert!(!core.is_caller_online(&cid));
}

#[tokio::test]
async fn multi_listener_broadcast_wakes_second_group_filtered_listener_immediately() {
    let tmp = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&tmp.0);
    let cid = register(&core, "MultiListener", json!({})).await;
    let g1 = tracked_group(&core);
    let g2 = new_id();
    {
        let conn = db(&core).unwrap();
        conn.execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at,owner_member_id) VALUES(?1,'group',1,1,'C')",
            [&g2],
        )
        .unwrap();
        for member in ["C", "D"] {
            conn.execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'general',1)",
                params![member, g2],
            )
            .unwrap();
        }
    }
    grant(&core, &g1, &cid, true).await;
    grant(&core, &g2, &cid, true).await;

    let open_and_listen = |core: Core, peer_id: u64, input: Value| {
        let cid = cid.clone();
        async move {
            crate::native::rpc::incoming(&core, json!({"id": peer_id, "kind": "open", "participant": true}));
            let hello = restricted(&core, peer_id, &json!(1), "participant.hello", &json!({"callerId": cid}))
                .await
                .unwrap()
                .unwrap();
            let nonce = hello["challenge"].as_str().unwrap();
            let proof = crate::caller_key::sign(&core.profile, &cid, nonce, "listen", &input).unwrap();
            restricted(
                &core,
                peer_id,
                &json!(2),
                "participant.invoke",
                &json!({"action": "listen", "input": input, "proof": proof}),
            )
            .await
        }
    };

    // Peer 61 listens on G1 (streaming); Peer 62 listens on G2 (one-shot 3s wait).
    let l1 = tokio::spawn(open_and_listen(core.clone(), 61, json!({"groupId": g1})));
    let l2 = tokio::spawn(open_and_listen(
        core.clone(),
        62,
        json!({"groupId": g2, "maxWaitMs": 3000}),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    assert_eq!(core.caller_connection_count(&cid), 2);

    // Mention MultiListener ONLY in G2 -> notify_waiters() MUST wake Peer 62 promptly (not consumed by Peer 61).
    crate::native::chat::group::handle(
        &core,
        "group.send",
        &json!({"groupId": g2, "text": "@MultiListener 请看 G2", "clientSendId": "g2-wake-1"}),
    )
    .await
    .unwrap();
    let res2 = tokio::time::timeout(std::time::Duration::from_secs(1), l2)
        .await
        .expect("Peer 62 filtering G2 must wake immediately via notify_waiters")
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(res2["timedOut"], false);
    assert_eq!(res2["events"][0]["groupId"], g2);
    assert_eq!(res2["events"][0]["event"], "mention");

    crate::native::rpc::incoming(&core, json!({"id": 61, "kind": "close"}));
    l1.await.unwrap().unwrap();
    while frames.try_recv().is_ok() {}
    drop(frames);
    drop(core);
}

#[tokio::test]
async fn caller_ensure_workspace_scope_enforcement_and_event_scan_no_starvation() {
    let tmp = Scratch::new();
    let repo_a = tmp.0.join("RepoA");
    let repo_a2 = tmp.0.join("RepoA2");
    let repo_b = tmp.0.join("RepoB");
    let worktree_a = tmp.0.join("RepoA-worktrees").join("wt1");
    std::fs::create_dir_all(&repo_a).unwrap();
    std::fs::create_dir_all(&repo_a2).unwrap();
    std::fs::create_dir_all(&repo_b).unwrap();
    std::fs::create_dir_all(&worktree_a).unwrap();

    let (core, _frames) = fixture::with_pipe(&tmp.0);

    // 1. caller.ensure idempotent for RepoA, separate for RepoB, and boundWorkspace visible in caller.list
    let ensured_a1 = admin(&core, "caller.ensure", &json!({"workspace": repo_a})).unwrap();
    assert_eq!(ensured_a1["created"], true);
    let cid_a = ensured_a1["callerId"].as_str().unwrap().to_owned();
    assert_eq!(ensured_a1["policy"]["canCreateGroup"], false);
    assert_eq!(
        ensured_a1["policy"]["allowedWorkspaces"].as_array().unwrap().len(),
        1
    );

    let ensured_a2 = admin(
        &core,
        "caller.ensure",
        &json!({"workspace": repo_a, "name": "IgnoredNewName"}),
    )
    .unwrap();
    assert_eq!(ensured_a2["created"], false);
    assert_eq!(ensured_a2["callerId"], cid_a);
    assert_eq!(ensured_a2["name"], ensured_a1["name"]);

    let ensured_b = admin(&core, "caller.ensure", &json!({"workspace": repo_b})).unwrap();
    assert_eq!(ensured_b["created"], true);
    assert_ne!(ensured_b["callerId"], cid_a);

    let listed = admin(&core, "caller.list", &json!({})).unwrap();
    let row_a = listed["callers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["callerId"] == cid_a)
        .unwrap();
    assert!(row_a["boundWorkspace"].as_str().is_some());

    // 2. Create groups in RepoA, RepoA2 (prefix trap!), RepoB, and reclaimed worktree of RepoA
    let make_group = |ws: Option<&std::path::Path>| -> String {
        let gid = new_id();
        let mid = new_id();
        let conn = db(&core).unwrap();
        conn.execute(
            "INSERT INTO sessions(id,title,kind,created_at,updated_at,owner_member_id,workspace) VALUES(?1,'G','group',1,1,?2,?3)",
            params![gid, mid, ws.map(|p| p.to_string_lossy().into_owned())],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,'A','general',1)",
            params![mid, gid],
        )
        .unwrap();
        gid
    };
    let g_a = make_group(Some(&repo_a));
    let g_a2 = make_group(Some(&repo_a2));
    let g_b = make_group(Some(&repo_b));
    let g_wt = make_group(Some(&worktree_a));
    {
        let conn = db(&core).unwrap();
        conn.execute(
            "INSERT INTO group_workspaces(session_id,mode,source_root,workspace_path,branch,base_ref,state,created_at,reclaimed_at)
             VALUES(?1,'git_worktree',?2,?3,'aliasagent/wt1','master','active',1,NULL)",
            params![
                g_wt,
                repo_a.to_string_lossy().into_owned(),
                worktree_a.to_string_lossy().into_owned()
            ],
        )
        .unwrap();
    }

    // Granting CallerA to RepoA and RepoA's worktree succeeds; RepoA2 & RepoB fail with caller_workspace_mismatch
    let p_a = store::handle(
        &core,
        "group.participant.grant",
        &json!({"groupId": g_a, "callerId": cid_a, "read": true, "send": true, "delegate": true}),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(p_a["participantId"].as_str().is_some());

    store::handle(
        &core,
        "group.participant.grant",
        &json!({"groupId": g_wt, "callerId": cid_a, "read": true, "send": true, "delegate": false}),
    )
    .await
    .unwrap()
    .unwrap();

    for foreign in [&g_a2, &g_b] {
        let err = store::handle(
            &core,
            "group.participant.grant",
            &json!({"groupId": foreign, "callerId": cid_a, "read": true, "send": true, "delegate": true}),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert!(
            err.message.contains("caller_workspace_mismatch"),
            "expected workspace mismatch for foreign group, got {err}"
        );
    }

    // 3. Unauthorized probe of RepoB returns unified DENIED (never leaks workspace path!)
    let probe_err = invoke(&core, &cid_a, "read", &json!({"groupId": g_b}))
        .await
        .unwrap_err();
    assert_eq!(probe_err.message, DENIED);

    // 4. Reclaimed worktree (directory deleted on disk, source_root still RepoA) still allows read!
    std::fs::remove_dir_all(&worktree_a).unwrap();
    let wt_read = invoke(&core, &cid_a, "read", &json!({"groupId": g_wt}))
        .await
        .unwrap();
    assert_eq!(wt_read["groupId"], g_wt);

    // 5. Caller's own 1-on-1 direct room (workspace=NULL) is allowed
    let direct = admin(&core, "caller.direct.open", &json!({"callerId": cid_a})).unwrap();
    let g_direct = direct["groupId"].as_str().unwrap().to_owned();
    let direct_read = invoke(&core, &cid_a, "read", &json!({"groupId": g_direct}))
        .await
        .unwrap();
    assert_eq!(direct_read["groupId"], g_direct);

    // 6. Changing a previously granted group's workspace to RepoB blocks runtime access AND
    //    >= 105 mismatched events in that group do NOT starve subsequent valid RepoA events!
    let g_moved = make_group(Some(&repo_a));
    let p_moved = store::handle(
        &core,
        "group.participant.grant",
        &json!({"groupId": g_moved, "callerId": cid_a, "read": true, "send": true, "delegate": false}),
    )
    .await
    .unwrap()
    .unwrap();
    let pid_moved = p_moved["participantId"].as_str().unwrap().to_owned();
    let pid_a = p_a["participantId"].as_str().unwrap().to_owned();
    {
        let conn = db(&core).unwrap();
        conn.execute(
            "UPDATE sessions SET workspace=?1 WHERE id=?2",
            params![repo_b.to_string_lossy().into_owned(), g_moved],
        )
        .unwrap();
        for i in 1..=105i64 {
            conn.execute(
                "INSERT INTO participation_events(participant,kind,ref) VALUES(?1,'mention',?2)",
                params![pid_moved, i.to_string()],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO participation_events(participant,kind,ref) VALUES(?1,'mention','999')",
            params![pid_a],
        )
        .unwrap();
    }
    let moved_err = invoke(&core, &cid_a, "read", &json!({"groupId": g_moved}))
        .await
        .unwrap_err();
    assert!(
        moved_err.message.contains("caller_workspace_mismatch"),
        "{moved_err}"
    );
    // Regression: events and listen with groupId on (read=true, delegate=false) MUST also return
    // caller_workspace_mismatch rather than swallowing it into DENIED.
    let events_moved_err = invoke(&core, &cid_a, "events", &json!({"groupId": g_moved}))
        .await
        .unwrap_err();
    assert!(
        events_moved_err.message.contains("caller_workspace_mismatch"),
        "{events_moved_err}"
    );
    let listen_moved_err = listen(
        &core,
        901,
        &json!(1),
        &cid_a,
        &json!({"groupId": g_moved, "maxWaitMs": 50}),
    )
    .await
    .unwrap_err();
    assert!(
        listen_moved_err.message.contains("caller_workspace_mismatch"),
        "{listen_moved_err}"
    );
    // Non-boolean takeover MUST be rejected with -32602.
    let bad_takeover = listen(
        &core,
        902,
        &json!(2),
        &cid_a,
        &json!({"takeover": "yes", "maxWaitMs": 50}),
    )
    .await
    .unwrap_err();
    assert_eq!(bad_takeover.code, -32602);

    // Same-peer duplicate listen(takeover=true) must NOT self-kick.
    let reg1 = core
        .register_caller_listener(&cid_a, 910, None, false)
        .unwrap();
    let self_err = core
        .register_caller_listener(&cid_a, 910, None, true)
        .err()
        .expect("same-peer duplicate listen must fail");
    assert!(self_err.message.contains("请勿重复发起 listen"));
    assert!(!reg1.cancel.is_cancelled());

    // Latched cancel regression: takeover fired BEFORE the evicted listener polls cancel.cancelled()
    // must still resolve immediately (no lost-wakeup race / task hang).
    let reg2 = core
        .register_caller_listener(&cid_a, 911, None, true)
        .unwrap();
    assert_eq!(reg2.evicted_peers, vec![910]);
    assert!(reg1.cancel.is_cancelled());
    tokio::time::timeout(std::time::Duration::from_millis(200), reg1.cancel.cancelled())
        .await
        .expect("latched cancel must resolve immediately even when polled after eviction");
    core.unregister_caller_listener(&cid_a, 911);

    // Drive-root fallback & name collision suffix tests for derive_workspace_caller_name.
    {
        let conn = db(&core).unwrap();
        let root_name = derive_workspace_caller_name(&conn, r"E:\").unwrap();
        assert!(root_name.starts_with("Agent-"), "got {root_name}");
        assert!(!root_name.ends_with('-'), "got {root_name}");
        // Collide with existing RepoA caller name ("Agent-RepoA") -> deterministic suffix
        let dup_name = derive_workspace_caller_name(&conn, &repo_a.to_string_lossy()).unwrap();
        assert_ne!(dup_name, "Agent-RepoA");
        assert!(dup_name.starts_with("Agent-RepoA-"), "got {dup_name}");
    }

    let (ev_rows, _next) = query_caller_events(&db(&core).unwrap(), &cid_a, None, 0).unwrap();
    assert_eq!(ev_rows.len(), 1);
    assert_eq!(ev_rows[0]["groupId"], g_a);
    assert_eq!(ev_rows[0]["ref"], "999");

    // 7. Revoking CallerA allows caller.ensure to cleanly re-bind RepoA to a fresh callerId
    admin(&core, "caller.revoke", &json!({"callerId": cid_a})).unwrap();
    let ensured_a3 = admin(&core, "caller.ensure", &json!({"workspace": repo_a})).unwrap();
    assert_eq!(ensured_a3["created"], true);
    assert_ne!(ensured_a3["callerId"], cid_a);
}
