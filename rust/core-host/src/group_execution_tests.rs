use super::*;

fn group() -> Group {
    Group::new("test".to_owned(), "epoch".to_owned())
}

fn admit(
    group: &mut Group,
    id: &str,
    seq: Option<u64>,
    owner: Option<&str>,
    mentions: &[&str],
    parallel: bool,
    reactions: bool,
    max_rounds: u64,
) {
    let members = ["owner", "reader", "reviewer"].map(|id| json!({"id": id, "configRevision": 1}));
    group
        .admit(json!({
            "groupId":"test", "requestId":id, "clientSendId":format!("send-{id}"), "userSeq":seq,
            "visibilitySeq":seq.unwrap_or(5), "rosterRevision":1, "members":members,
            "mentionedIds":mentions, "ownerId":owner, "parallel":parallel,
            "reactionsEnabled":reactions, "maxRounds":max_rounds
        }))
        .unwrap();
}

fn leases(progress: &Value) -> &[Value] {
    progress["dispatch"].as_array().unwrap()
}

fn complete(group: &mut Group, lease: &Value, status: &str, route: Option<&[&str]>) {
    group
        .complete(json!({"lease":lease,"status":status,"routeIds":route}))
        .unwrap();
}

fn publish(group: &mut Group, lease: &Value, seq: u64) {
    assert_eq!(
        group.prepare(json!({"lease":lease})),
        Ok(json!({"allowed":true}))
    );
    assert_eq!(
        group.ack(json!({"lease":lease,"publicSeq":seq})),
        Ok(json!({}))
    );
}

#[test]
fn unclaimed_after_pass_does_not_wake_or_bill_owner() {
    for parallel in [true, false] {
        let mut g = group();
        admit(
            &mut g,
            "send",
            Some(10),
            Some("owner"),
            &[],
            parallel,
            true,
            12,
        );
        let start = g.next();
        let owner = &leases(&start)[0];
        publish(&mut g, owner, 12);
        complete(&mut g, owner, "replied", Some(&["reader", "reviewer"]));
        let pending = json!({"pendingWork":{"send":{"A":"open","B":"open"}}});
        let members = g.handle("next", pending.clone()).unwrap();
        assert_eq!(leases(&members)[0]["memberId"], "reader");
        complete(&mut g, &leases(&members)[0], "passed", None);
        let next = g.handle("next", pending.clone()).unwrap();
        let other = if parallel {
            assert!(leases(&next).is_empty());
            &leases(&members)[1]
        } else {
            &leases(&next)[0]
        };
        assert_eq!(other["memberId"], "reviewer");
        complete(&mut g, other, "passed", None);
        let reminder = g.handle("next", pending.clone()).unwrap();
        assert!(leases(&reminder).is_empty());
        assert_eq!(reminder["idle"],true);
    }
}

#[test]
fn open_work_does_not_inject_an_extra_turn_on_set_changes() {
    let mut g = group();
    admit(&mut g, "send", Some(10), Some("owner"), &[], true, true, 10);
    let start = g.next();
    complete(&mut g, &leases(&start)[0], "passed", Some(&["reader"]));
    let members = g.next();
    let reader = &leases(&members)[0];
    publish(&mut g, reader, 20);
    complete(&mut g, reader, "replied", None);
    let pending = json!({"pendingWork":{"send":{"B":"open","C":"open"}}});
    let normal = g.handle("next", pending).unwrap();
    assert_eq!(leases(&normal).len(), 1);
    let back = &leases(&normal)[0];
    assert_eq!(back["triggerSeq"], 20);
    assert!(back["unclaimedWorkIds"].is_null());
    complete(&mut g, back, "passed", Some(&[]));
    let reduced = g
        .handle("next", json!({"pendingWork":{"send":{"C":"open"}}}))
        .unwrap();
    assert!(leases(&reduced).is_empty());
    assert_eq!(g.next()["idle"], true);
}

#[test]
fn old_and_current_work_states_do_not_become_triggers() {
    for state in ["open","active","failed","submitted","proposed","withdrawn"] {
        let mut g=group();
        admit(&mut g,"send",Some(10),Some("owner"),&[],true,true,8);
        let step=leases(&g.next())[0].clone();
        complete(&mut g,&step,"passed",Some(&[]));
        let next=g.handle("next",json!({"pendingWork":{"send":{"A":state}}})).unwrap();
        assert!(leases(&next).is_empty());
        assert_eq!(next["idle"],true);
    }
}

#[test]
fn unclaimed_respects_stop_limits_failures_and_request_scope() {
    for case in [
        "cancel",
        "limit",
        "serial_limit",
        "failed",
        "other",
        "claimed",
    ] {
        let mut g = group();
        admit(
            &mut g,
            "send",
            Some(10),
            Some("owner"),
            &[],
            case != "serial_limit",
            true,
            if case.ends_with("limit") { 1 } else { 8 },
        );
        let start = g.next();
        let owner = &leases(&start)[0];
        if case == "failed" {
            complete(&mut g, owner, "failed", None);
        } else {
            complete(&mut g, owner, "passed", Some(&[]));
        }
        if case == "cancel" {
            g.stop();
        }
        let work = match case {
            "other" => json!({"other":{"A":"open"}}),
            "claimed" => json!({}),
            _ => json!({"send":{"A":"open"}}),
        };
        let end = g.handle("next", json!({"pendingWork":work})).unwrap();
        assert!(leases(&end).is_empty(), "{case}");
        assert_eq!(end["idle"], true, "{case}");
        if case.ends_with("limit") {
            assert_ne!(end["settled"][0]["reason"], "round_cap", "{case}");
        }
    }
}

#[test]
fn delayed_owner_routes_its_own_request_and_preserves_a_later_forced_dispatch() {
    let mut group = group();
    admit(&mut group, "A", Some(10), Some("owner"), &[], true, true, 2);
    let first = group.next();
    let owner_a = &leases(&first)[0];
    assert_eq!(owner_a["visibilitySeq"], 10);
    assert_eq!(owner_a["requestId"], "A");

    admit(
        &mut group,
        "B",
        Some(11),
        Some("owner"),
        &["reviewer"],
        true,
        true,
        2,
    );
    let overlap = group.next();
    let forced_b = &leases(&overlap)[0];
    assert_eq!(leases(&overlap).len(), 1);
    assert_eq!(forced_b["requestId"], "B");
    assert_eq!(forced_b["memberId"], "reviewer");
    assert_eq!(forced_b["forced"], true);
    assert_ne!(owner_a["waveId"], forced_b["waveId"]);

    publish(&mut group, owner_a, 12);
    complete(
        &mut group,
        owner_a,
        "replied",
        Some(&["owner", "reader", "reader"]),
    );
    let after_route = group.next();
    assert_eq!(leases(&after_route).len(), 2);
    let reader_a = &leases(&after_route)[0];
    assert_eq!(reader_a["requestId"], "A");
    assert_eq!(reader_a["memberId"], "reader");
    assert_eq!(reader_a["triggerSeq"], 10);
    assert_eq!(reader_a["visibilitySeq"], 10);
    assert_eq!(reader_a["waveId"], owner_a["waveId"]);

    assert_eq!(group.active["reviewer"].value, *forced_b);
    let owner_b = &leases(&after_route)[1];
    assert_eq!(owner_b["requestId"], "B");
    assert_eq!(owner_b["triggerSeq"], 11);
    assert_eq!(owner_b["visibilitySeq"], 11);
    assert_eq!(owner_b["memberId"], "owner");

    complete(&mut group, owner_b, "passed", Some(&[]));
    complete(&mut group, reader_a, "passed", None);
    complete(&mut group, forced_b, "forced_pass", None);
    let settled = group.next();
    assert_eq!(settled["status"], "completed");
    assert!(leases(&settled).is_empty());
    assert!(group.active.is_empty());
}

fn reader_in_flight(parallel: bool) -> (Group, Value) {
    let mut g = group();
    admit(&mut g, "A", Some(10), Some("owner"), &[], parallel, true, 8);
    let first = g.next();
    complete(&mut g, &leases(&first)[0], "passed", Some(&["reader"]));
    let reader = leases(&g.next())[0].clone();
    assert_eq!(reader["memberId"], "reader");
    admit(&mut g, "B", Some(11), Some("owner"), &[], parallel, true, 8);
    (g, reader)
}

fn next_owner(g: &mut Group, id: &str) -> Value {
    let progress = g.next();
    assert_eq!(leases(&progress).len(), 1, "{progress}");
    let owner = &leases(&progress)[0];
    assert_eq!(owner["memberId"], "owner");
    assert_eq!(owner["requestId"], id);
    owner.clone()
}

#[test]
fn idle_owner_can_settle_a_new_message_while_reader_runs() {
    let (mut g, reader) = reader_in_flight(true);
    let owner = next_owner(&mut g, "B");
    publish(&mut g, &owner, 12);
    complete(&mut g, &owner, "replied", Some(&[]));
    let progress = g.next();
    assert_eq!(progress["settled"][0]["requestId"], "B");
    assert_eq!(progress["settled"][0]["status"], "completed");
    assert_eq!(g.active["reader"].value, reader);
    complete(&mut g, &reader, "passed", None);
    assert_eq!(g.next()["idle"], true);
}

#[test]
fn idle_owner_routes_another_member_in_parallel() {
    let (mut g, reader) = reader_in_flight(true);
    let owner = next_owner(&mut g, "B");
    complete(&mut g, &owner, "passed", Some(&["reviewer"]));
    let next = g.next();
    assert_eq!(leases(&next).len(), 1);
    assert_eq!(leases(&next)[0]["requestId"], "B");
    assert_eq!(leases(&next)[0]["memberId"], "reviewer");
    assert_eq!(g.active["reader"].value, reader);
    assert_eq!(g.active.len(), 2);
}

#[test]
fn repeated_reader_route_waits_for_the_exact_previous_lease() {
    let (mut g, reader) = reader_in_flight(true);
    let owner = next_owner(&mut g, "B");
    complete(&mut g, &owner, "passed", Some(&["reader"]));
    let waiting = g.next();
    assert!(leases(&waiting).is_empty());
    assert_eq!(waiting["settled"], json!([]));
    assert_eq!(g.active["reader"].value, reader);
    complete(&mut g, &reader, "passed", None);
    let next = g.next();
    assert_eq!(leases(&next).len(), 1);
    assert_eq!(leases(&next)[0]["requestId"], "B");
    assert_eq!(leases(&next)[0]["memberId"], "reader");
}

#[test]
fn waiting_and_unplanned_owner_requests_preserve_fifo() {
    let mut g = group();
    for (seq, id) in [(10, "A"), (11, "B"), (12, "C")] {
        admit(&mut g, id, Some(seq), Some("owner"), &[], true, true, 8);
    }
    let first = next_owner(&mut g, "A");
    assert!(matches!(g.requests[0].routing, Routing::Waiting));
    assert!(matches!(g.requests[1].routing, Routing::Unplanned));
    assert!(g.requests[0].blocks_later_owner(&g.active));
    assert!(g.requests[1].blocks_later_owner(&g.active));
    assert!(leases(&g.next()).is_empty());
    complete(&mut g, &first, "passed", Some(&[]));
    let second = next_owner(&mut g, "B");
    complete(&mut g, &second, "passed", Some(&[]));
    next_owner(&mut g, "C");
}

#[test]
fn serial_owner_still_waits_for_the_previous_reader() {
    let (mut g, reader) = reader_in_flight(false);
    assert!(leases(&g.next()).is_empty());
    complete(&mut g, &reader, "passed", None);
    next_owner(&mut g, "B");
}

#[test]
fn serial_budget_counts_the_wave_and_waits_for_one_member_at_a_time() {
    let mut group = group();
    admit(
        &mut group,
        "A",
        Some(10),
        Some("owner"),
        &[],
        false,
        true,
        1,
    );
    let first = group.next();
    assert_eq!(first["rounds"], 1);
    let owner = &leases(&first)[0];
    complete(&mut group, owner, "passed", Some(&["reviewer", "reader"]));
    let second = group.next();
    assert_eq!(leases(&second).len(), 1);
    let reviewer = &leases(&second)[0];
    assert_eq!(reviewer["memberId"], "reviewer");
    assert_eq!(reviewer["waveId"], owner["waveId"]);
    assert!(leases(&group.next()).is_empty());
    complete(&mut group, reviewer, "passed", None);
    let third = group.next();
    let reader = &leases(&third)[0];
    assert_eq!(reader["memberId"], "reader");
    assert_eq!(third["rounds"], 1);
    publish(&mut group, reader, 11);
    complete(&mut group, reader, "replied", None);
    let settled = group.next();
    assert!(leases(&settled).is_empty());
    assert_eq!(settled["reason"], "round_cap");
}

#[test]
fn retry_claim_is_versioned_and_does_not_replay_a_parallel_success() {
    let mut group = group();
    admit(&mut group, "A", Some(10), Some("owner"), &[], true, true, 3);
    let first = group.next();
    let owner = &leases(&first)[0];
    complete(&mut group, owner, "passed", Some(&["reader", "reviewer"]));
    let second = group.next();
    assert_eq!(leases(&second).len(), 2);
    let reader = &leases(&second)[0];
    let reviewer = &leases(&second)[1];
    assert_eq!(
        group.complete(json!({"lease":reader,"status":"correction","retryable":true})),
        Ok(json!({}))
    );
    publish(&mut group, reviewer, 12);
    complete(&mut group, reviewer, "replied", None);
    let paused = group.next();
    assert!(leases(&paused).is_empty());
    assert_eq!(paused["retryable"], 1);
    let request = json!({
        "stepId":reader["stepId"], "attemptId":reader["attemptId"], "rosterRevision":1, "retry":true
    });
    let claimed = group.claim(request.clone()).unwrap();
    let retry = &claimed["lease"];
    assert_eq!(retry["stepId"], reader["stepId"]);
    assert_ne!(retry["attemptId"], reader["attemptId"]);
    assert_eq!(retry["requestId"], reader["requestId"]);
    assert_eq!(retry["triggerSeq"], reader["triggerSeq"]);
    assert_eq!(retry["waveId"], reader["waveId"]);
    assert_eq!(retry["visibilitySeq"], reader["visibilitySeq"]);
    assert_eq!(group.claim(request), Err("stale_group_attempt"));
    assert!(leases(&group.next()).is_empty());
    assert_eq!(
        group.prepare(json!({"lease":reader})),
        Err("stale_group_lease")
    );
    publish(&mut group, retry, 13);
    complete(&mut group, retry, "replied", None);
    assert!(leases(&group.next()).is_empty());
    assert!(group.active.is_empty());
}

#[test]
fn cancellation_invalidates_only_ungranted_publications_and_drains_a_granted_one() {
    let mut group = group();
    admit(
        &mut group,
        "A",
        Some(10),
        None,
        &["reader", "reviewer"],
        true,
        true,
        1,
    );
    let started = group.next();
    let granted = &leases(&started)[0];
    let revoked = &leases(&started)[1];
    assert!(group.prepare(json!({"lease":granted})).is_ok());
    assert!(group.invalidate(json!({"rosterRevision":2})).is_ok());
    assert_eq!(
        group.prepare(json!({"lease":revoked})),
        Err("stale_group_lease")
    );
    assert_eq!(
        group.complete(json!({"lease":granted,"status":"cancelled"})),
        Err("group_publication_pending")
    );
    complete(&mut group, revoked, "cancelled", None);
    assert_eq!(group.next()["status"], "running");
    assert!(group.ack(json!({"lease":granted,"publicSeq":11})).is_ok());
    assert_eq!(
        group.ack(json!({"lease":granted,"publicSeq":11})),
        Err("unexpected_group_publication")
    );
    complete(&mut group, granted, "replied", None);
    // The actor also issued one regular member while the forced members were running.
    for lease in leases(&started).iter().skip(2) {
        complete(&mut group, lease, "cancelled", None);
    }
    let done = group.next();
    assert_eq!(done["status"], "cancelled");
    assert_eq!(done["retryable"], 0);
    assert!(group.handle("finish", Value::Null).is_ok());
}

#[test]
fn speaker_only_group_send_has_an_identity_and_no_trigger_seq() {
    let mut group = group();
    let request = json!({
        "groupId":"test", "requestId":"A", "clientSendId":"send-A",
        "visibilitySeq": 7, "rosterRevision":1,
        "members":[{"id":"reader","configRevision":2}],
        "speakerId":"reader", "mentionedIds":[], "parallel":true,
        "reactionsEnabled":false, "maxRounds":1,
    });
    assert!(group.admit(request.clone()).is_ok());
    assert_eq!(group.admit(request), Err("duplicate_group_admission"));
    let started = group.next();
    let speaker = &leases(&started)[0];
    assert_eq!(speaker["requestId"], "A");
    assert_eq!(speaker["clientSendId"], "send-A");
    assert_eq!(speaker["triggerSeq"], Value::Null);
    assert_eq!(speaker["visibilitySeq"], 7);
    assert_eq!(speaker["mode"], "ordinary");
    assert_eq!(started["rounds"], 0);
    assert!(group.prepare(json!({"lease":speaker})).is_ok());
    assert_eq!(
        group.ack(json!({"lease":speaker,"publicSeq":7})),
        Err("invalid_public_seq")
    );
    assert!(group.ack(json!({"lease":speaker,"publicSeq":8})).is_ok());
    complete(&mut group, speaker, "replied", None);
    assert_eq!(group.next()["settled"][0]["requestId"], "A");

    let mut empty = Group::new("test".to_owned(), "empty".to_owned());
    empty
        .admit(json!({
            "groupId":"test", "requestId":"empty",
            "rosterRevision":1, "members":[{"id":"reader","configRevision":2}],
            "speakerId":"reader", "mentionedIds":[], "parallel":false,
            "reactionsEnabled":false, "maxRounds":1,
        }))
        .unwrap();
    assert_eq!(leases(&empty.next())[0]["visibilitySeq"], 0);
}

#[test]
fn large_rosters_mentions_and_routes_still_respect_membership_and_rounds() {
    let ids: Vec<_> = (0..514).map(|n| format!("member-{n}")).collect();
    let members: Vec<_> = ids.iter().map(|id| json!({"id":id,"configRevision":1})).collect();
    let mut request = json!({
        "groupId":"test","requestId":"large","userSeq":1,"rosterRevision":1,
        "members":members,"ownerId":ids[0],"mentionedIds":ids[1..].to_vec(),
        "parallel":true,"reactionsEnabled":true,"maxRounds":2
    });
    let mut mentions = group();
    request["mentionedIds"][512] = json!("outsider");
    assert_eq!(mentions.admit(request.clone()), Err("invalid_group_roster"));
    request["mentionedIds"][512] = json!(ids[513]);
    mentions.admit(request.clone()).unwrap();
    let dispatch = mentions.next();
    assert_eq!(leases(&dispatch).len(), ids.len());
    assert_eq!(leases(&dispatch).last().unwrap()["memberId"], ids[513]);

    let mut routed = group();
    request["mentionedIds"] = json!([]);
    routed.admit(request).unwrap();
    let owner = routed.next();
    let owner = &leases(&owner)[0];
    let route: Vec<_> = ids.iter().rev().map(String::as_str).collect();
    complete(&mut routed, owner, "passed", Some(&route));
    let dispatch = routed.next();
    assert_eq!(leases(&dispatch).len(), 1);
    assert_eq!(leases(&dispatch)[0]["memberId"], ids[513]);
    complete(&mut routed, &leases(&dispatch)[0], "passed", None);
    assert_eq!(routed.next()["reason"], "round_cap");
}

#[test]
fn queue_accepts_more_than_4096_outstanding_requests_and_retains_deduplication() {
    let mut g = group();
    for n in 0..4096 {
        admit(&mut g, &format!("request-{n}"), Some(1), None, &[], false, false, 1);
    }
    let next = json!({
        "groupId":"test","requestId":"later","userSeq":1,"rosterRevision":1,
        "members":[],"mentionedIds":[],"parallel":false,"reactionsEnabled":false,"maxRounds":1
    });
    assert_eq!(g.admit(next.clone()).unwrap()["accepted"], true);
    assert_eq!(g.requests.len(), 4097);
    assert_eq!(g.next()["idle"], true);
    let mut repeated = next.clone();
    repeated["requestId"] = json!("request-0");
    assert_eq!(g.admit(repeated), Err("duplicate_group_admission"));
    assert_eq!(g.admit(next), Err("duplicate_group_admission"));
}

#[test]
fn parked_retry_releases_live_run_and_only_restores_the_exact_epoch() {
    let mut registry = Registry::default();
    let make_pause = |registry: &mut Registry, group_id: &str, epoch: &str| {
        let mut group = registry.start(group_id, epoch, false).unwrap();
        assert_eq!(
            registry.start(group_id, epoch, false).err(),
            Some("group_already_running")
        );
        let request = json!({
            "groupId":group_id,"requestId":"request","userSeq":10,
            "rosterRevision":1,"members":[{"id":"reader","configRevision":1}],
            "mentionedIds":["reader"],"parallel":false,"reactionsEnabled":false,"maxRounds":1,
        });
        group.admit(request).unwrap();
        let initial = group.next();
        let lease = &leases(&initial)[0];
        assert!(
            group
                .complete(json!({"lease":lease,"status":"failed","retryable":true}))
                .is_ok()
        );
        assert_eq!(group.next()["retryable"], 1);
        assert!(Registry::can_park(&group));
        registry.park(group);
        lease.clone()
    };

    let lease = make_pause(&mut registry, "primary", "original");
    assert!(registry.live.is_empty());
    assert_eq!(
        registry.start("primary", "wrong", true).err(),
        Some("stale_group_attempt")
    );
    let mut resumed = registry.start("primary", "original", true).unwrap();
    assert!(leases(&resumed.next()).is_empty());
    assert_eq!(
        registry.start("primary", "original", true).err(),
        Some("group_already_running")
    );
    let claimed = resumed.claim(json!({
        "stepId":lease["stepId"], "attemptId":lease["attemptId"], "rosterRevision":1,"retry":true,
    })).unwrap();
    assert_eq!(claimed["lease"]["chainEpoch"], "original");
    assert_ne!(claimed["lease"]["attemptId"], lease["attemptId"]);
    assert!(!Registry::can_park(&resumed));
    registry.finish("primary", "original");
    assert_eq!(
        registry.start("primary", "original", true).err(),
        Some("stale_group_attempt")
    );

    make_pause(&mut registry, "superseded", "earlier");
    let replacement = registry.start("superseded", "later", false).unwrap();
    assert_eq!(replacement.epoch, "later");
    registry.finish("superseded", "later");
    assert_eq!(
        registry.start("superseded", "earlier", true).err(),
        Some("stale_group_attempt")
    );

    let first = make_pause(&mut registry, "group-0", "paused");
    for number in 1..=32 {
        make_pause(&mut registry, &format!("group-{number}"), "paused");
    }
    assert_eq!(registry.parked.len(), 33);
    assert!(registry.live.is_empty());
    registry.discard("group-0", "wrong");
    let mut earliest = registry.start("group-0", "paused", true).unwrap();
    let resumed = earliest.claim(json!({
        "stepId":first["stepId"],"attemptId":first["attemptId"],"rosterRevision":1,"retry":true
    })).unwrap();
    assert_eq!(resumed["lease"]["memberId"], "reader");
    registry.discard("group-1", "paused");
    assert_eq!(
        registry.start("group-1", "paused", true).err(),
        Some("stale_group_attempt")
    );
    assert!(registry.start("group-32", "paused", true).is_ok());
}

#[tokio::test]
async fn parking_more_than_the_shared_transport_limit_keeps_new_runs_available() {
    use crate::{
        execution::{Context, Executions},
        pipe::HostFrame,
    };
    use tokio::{sync::mpsc, time::timeout};

    let generation = "group-park-regression".to_owned();
    let (frames, mut replies) = mpsc::channel(16);
    let mut service = Executions::new(Some(Context::for_test(&generation)), frames);
    for number in 1..=17_u64 {
        let run = number.to_string();
        let group_id = format!("park-slot-test-{number}");
        service
            .command(
                generation.clone(),
                run.clone(),
                "start".to_owned(),
                json!({
                    "operation":"group.chain","arguments":{"groupId":group_id,"chainEpoch":"slot"}
                }),
            )
            .unwrap();
        let admission = json!({
            "groupId":group_id,"requestId":"original","userSeq":10,
            "rosterRevision":1,"members":[{"id":"reader","configRevision":1}],
            "mentionedIds":["reader"],"parallel":false,"reactionsEnabled":false,"maxRounds":1,
        });
        let mut lease = Value::Null;
        for (request, method) in ["admit", "next", "complete", "next", "park"]
            .into_iter()
            .enumerate()
        {
            let params = match method {
                "admit" => admission.clone(),
                "complete" => json!({"lease":lease,"status":"failed","retryable":true}),
                _ => json!({}),
            };
            service
                .command(
                    generation.clone(),
                    run.clone(),
                    "group".to_owned(),
                    json!({
                        "id": request + 1, "method": method, "params": params,
                    }),
                )
                .unwrap();
            let Some(HostFrame::ExecutionEvent {
                sequence, event, ..
            }) = timeout(std::time::Duration::from_secs(2), replies.recv())
                .await
                .unwrap()
            else {
                panic!("expected group reply");
            };
            assert_eq!(event["kind"], "groupReply");
            assert!(event["error"].is_null());
            if method == "next" && lease.is_null() {
                lease = leases(&event["result"])[0].clone();
            }
            service
                .command(
                    generation.clone(),
                    run.clone(),
                    "ack".to_owned(),
                    json!({"sequence":sequence}),
                )
                .unwrap();
        }
        let Some(HostFrame::ExecutionEvent { event, .. }) =
            timeout(std::time::Duration::from_secs(2), replies.recv())
                .await
                .unwrap()
        else {
            panic!("parked group did not terminate its transport");
        };
        assert_eq!(event["kind"], "complete");
        let discard = |service: &mut Executions, source: &str, epoch: &str| {
            service.command(
                source.to_owned(),
                "0".into(),
                "discard_group_pause".into(),
                json!({"groupId":group_id,"chainEpoch":epoch}),
            ).unwrap();
        };
        discard(&mut service, "expired-worker", "slot");
        discard(&mut service, &generation, "obsolete");
        assert!(registry().lock().unwrap().parked.contains_key(&group_id));
        discard(&mut service, &generation, "slot");
        assert!(!registry().lock().unwrap().parked.contains_key(&group_id));
        assert!(replies.try_recv().is_err());
    }
}

#[test]
fn declaration_preserves_final_publication_and_respects_invalidation() {
    for invalidate in [false, true] {
        let mut g = group();
        admit(&mut g, "A", Some(10), None, &[], true, true, 1);
        let started = g.next();
        let lease = &leases(&started)[0];
        g.prepare(json!({"lease":lease})).unwrap();
        g.ack(json!({"lease":lease,"publicSeq":11,"declaration":true}))
            .unwrap();
        if invalidate {
            g.invalidate(json!({"rosterRevision":2})).unwrap();
            assert_eq!(g.prepare(json!({"lease":lease})), Err("stale_group_lease"));
        } else {
            publish(&mut g, lease, 12);
            assert_eq!(
                g.prepare(json!({"lease":lease})),
                Err("duplicate_group_publication")
            );
            complete(&mut g, lease, "replied", None);
        }
    }
}

#[test]
fn cross_group_cancel_only_one_and_preserve_ordinary_close() {
    let mut g = group();
    for (id, recipients) in [("one", vec!["reader", "reviewer"]), ("two", vec!["owner"])] {
        admit(&mut g, id, Some(3), None, &recipients, true, false, 4);
        let a = &mut g.requests.back_mut().unwrap().admission;
        a.external_owner = true;
        a.awaiting_decision = true;
    }
    let start = g.next();
    assert_eq!(leases(&start).len(), 3);
    let members = g.cancel(json!({"requestId":"two"})).unwrap();
    assert_eq!(members["members"], json!(["owner"]));
    for step in leases(&start) {
        complete(
            &mut g,
            step,
            if step["requestId"] == "two" {
                "cancelled"
            } else {
                "passed"
            },
            None,
        );
    }
    let pending = HashMap::from([(
        "one".to_owned(),
        BTreeMap::from([("work".to_owned(), "submitted".to_owned())]),
    )]);
    let next = g.next_with_work(
        &pending,
        &HashMap::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    assert_eq!(next["idle"],true);
    let closed=next["settled"].as_array().unwrap();
    assert_eq!(closed.len(),2);
    assert!(closed.iter().any(|v|v["requestId"]=="two" && v["status"]=="cancelled"));
    assert!(closed.iter().any(|v|v["requestId"]=="one" && v["reason"]=="all_passed"));
}

#[test]
fn commands_hold_request_then_wake_only_original_member_with_budget() {
    let mut g = Group::new("test".into(), "commands".into());
    admit(&mut g, "cmd", Some(1), None, &["reader"], false, false, 1);
    let first = g.next();
    let l = &leases(&first)[0];
    let waiting = json!({"commandJobs":{"cmd":[]}});
    let ready = json!({"commandJobs":{"cmd":["reader"]}});
    assert!(leases(&g.handle("next", ready.clone()).unwrap()).is_empty());
    complete(&mut g, l, "passed", None);
    let sleeping = g.handle("next", waiting.clone()).unwrap();
    assert_eq!(sleeping["idle"], false);
    assert!(leases(&sleeping).is_empty());
    admit(
        &mut g,
        "next",
        Some(2),
        None,
        &["reviewer"],
        false,
        false,
        1,
    );
    let user = g.handle("next", waiting).unwrap();
    assert_eq!(leases(&user)[0]["requestId"], "next");
    assert!(leases(&g.handle("next", ready.clone()).unwrap()).is_empty());
    complete(&mut g, &leases(&user)[0], "passed", None);
    let woke = g.handle("next", ready.clone()).unwrap();
    assert_eq!(leases(&woke).len(), 1);
    let wake = &leases(&woke)[0];
    assert_eq!(wake["source"], "job-settled");
    assert_eq!(wake["memberId"], "reader");
    assert_eq!(wake["requestId"], "cmd");
    complete(&mut g, wake, "passed", None);
    let draining = g
        .handle(
            "next",
            json!({"commandJobs":{"cmd":["reader"]},"commandRunning":["cmd"]}),
        )
        .unwrap();
    assert_eq!(draining["idle"], false);
    assert!(leases(&draining).is_empty());
    let end = g.handle("next", ready).unwrap();
    assert!(leases(&end).is_empty());
    assert_eq!(end["idle"], true);
}

#[test]
fn absorbed_command_on_last_busy_round_does_not_cap_the_request() {
    let mut g = group();
    admit(&mut g, "cmd", Some(1), None, &["reader"], false, false, 1);
    let first = g.next();
    complete(&mut g, &leases(&first)[0], "passed", None);
    let ready = json!({"commandJobs":{"cmd":["reader"]}});
    let wake = g.handle("next", ready.clone()).unwrap();
    assert_eq!(leases(&wake)[0]["source"], "job-settled");
    assert!(leases(&g.handle("next",ready).unwrap()).is_empty());
    complete(&mut g, &leases(&wake)[0], "passed", None);
    let end = g.next();
    assert_eq!(end["idle"], true);
    // With reactions disabled the ordinary finish reason is no_members.
    assert_eq!(end["settled"][0]["reason"], "no_members", "{end}");
    assert_eq!(end["rounds"], 1);
}

#[test]
fn solo_owner_job_delivery_does_not_trigger_itself() {
    for parallel in [false, true] {
        for state in ["done", "active", "submitted", "open"] {
            let mut g = group();
            g.admit(json!({
                "groupId":"test", "requestId":"req", "clientSendId":"send", "userSeq":5,
                "visibilitySeq":5, "rosterRevision":1, "members":[{"id":"owner","configRevision":1}],
                "mentionedIds":[], "ownerId":"owner", "parallel":parallel,
                "reactionsEnabled":true, "maxRounds":8
            })).unwrap();
            let start = g.next();
            let owner = &leases(&start)[0];
            publish(&mut g, owner, 6);
            complete(&mut g, owner, "replied", Some(&[]));
            let wake = g.handle("next", json!({"commandJobs":{"req":["owner"]}})).unwrap();
            assert_eq!(leases(&wake).len(), 1);
            let delivery = &leases(&wake)[0];
            assert_eq!(delivery["source"], "job-settled");
            publish(&mut g, delivery, 7);
            g.complete(json!({"lease":delivery,"status":"replied","workActive":state=="active"})).unwrap();
            if state != "done" {
                let pending = if state == "active" { json!({}) } else { json!({"pendingWork":{"req":{"w":state}}}) };
                let next = g.handle("next", pending).unwrap();
                assert!(leases(&next).is_empty());
            }
            let end = g.next();
            assert!(leases(&end).is_empty(), "{end}");
            assert_eq!(end["idle"], true);
        }
    }
}

#[test]
fn member_job_delivery_still_reaches_group_owner() {
    let mut g = group();
    admit(&mut g, "req", Some(5), Some("owner"), &[], true, true, 8);
    let start = g.next();
    complete(&mut g, &leases(&start)[0], "passed", Some(&[]));
    let wake = g.handle("next", json!({"commandJobs":{"req":["reader"]}})).unwrap();
    let delivery = &leases(&wake)[0];
    publish(&mut g, delivery, 7);
    complete(&mut g, delivery, "replied", None);
    let next = g.next();
    let owner = &leases(&next)[0];
    assert_eq!(owner["memberId"], "owner");
    assert_eq!(owner["triggerSeq"], 7);
}

#[test]
fn explicit_self_route_gets_one_fresh_step_without_fabricated_speech() {
    let mut g = group();
    g.admit(json!({
        "groupId":"test", "requestId":"req", "clientSendId":"send", "userSeq":5,
        "visibilitySeq":5, "rosterRevision":1, "members":[{"id":"owner","configRevision":1}],
        "mentionedIds":[], "ownerId":"owner", "parallel":true,
        "reactionsEnabled":true, "maxRounds":8
    })).unwrap();
    let start = g.next();
    let first = &leases(&start)[0];
    assert_eq!(first["mode"], "owner");
    g.complete(json!({"lease":first,"status":"passed","routeIds":["owner"],"resumeMember":"owner"})).unwrap();
    let next = g.handle("next", json!({"pendingWork":{"req":{"w":"open"}}})).unwrap();
    let second = &leases(&next)[0];
    assert_eq!(second["memberId"], "owner");
    assert!(second["unclaimedWorkIds"].is_null());
    assert_ne!(first["stepId"],second["stepId"]);
    complete(&mut g, second, "passed", Some(&[]));
    assert_eq!(g.next()["idle"], true);
}

#[test]
fn multiplayer_self_claim_respects_routing_and_budget() {
    for parallel in [true, false] {
        for (free, invited, busy, cap, expected) in [
            (true, false, false, 8, Some("owner")),
            (true, true, false, 8, Some("reader")),
            (true, true, true, 8, Some("owner")),
            (false, true, true, 8, None),
            (true, false, false, 1, None),
        ] {
            let mut g = group();
            admit(&mut g,"req",Some(5),Some("owner"),&[],parallel,true,cap);
            let first = leases(&g.next())[0].clone();
            let mut offers = vec![];
            if free {
                offers.push(json!({"id":"w1","seq":6,"publishedHere":true}));
            }
            if invited {
                let blocked = if busy { json!({"reader":"busy"}) } else { json!({}) };
                offers.push(json!({"id":"w2","seq":7,"publishedHere":true,
                    "invited":"reader","unavailable":blocked}));
            }
            g.complete(json!({"lease":first,"status":"passed","routeIds":[],"offers":offers})).unwrap();
            let pending = json!({"pendingWork":{"req":{"w1":"open","w2":"open"}}});
            let next = g.handle("next",pending.clone()).unwrap();
            assert_eq!(leases(&next).first().and_then(|l|l["memberId"].as_str()), expected, "{next}");
            if let Some(second) = leases(&next).first() {
                assert_ne!(first["stepId"],second["stepId"]);
                if expected == Some("owner") {
                    for offer in &mut offers { offer["publishedHere"] = json!(false); }
                    g.complete(json!({"lease":second,"status":"passed","routeIds":[],"offers":offers})).unwrap();
                    let end = g.handle("next",pending).unwrap();
                    assert!(leases(&end).is_empty() && end["idle"] == true, "{end}");
                }
            } else {
                assert_eq!(next["idle"],true);
                if cap == 1 { assert_eq!(next["reason"],"round_cap"); }
            }
        }
    }
}

#[test]
fn solo_owner_explicit_publish_schedules_self_claim_step_without_looping() {
    let mut g = group();
    g.admit(json!({
        "groupId":"test", "requestId":"req", "clientSendId":"send", "userSeq":5,
        "visibilitySeq":5, "rosterRevision":1, "members":[{"id":"owner","configRevision":1}],
        "mentionedIds":[], "ownerId":"owner", "parallel":true,
        "reactionsEnabled":true, "maxRounds":8
    })).unwrap();
    let start = g.next();
    let first = &leases(&start)[0];
    assert_eq!(first["mode"], "owner");
    g.complete(json!({
        "lease": first,
        "status": "passed",
        "routeIds": [],
        "offers": [{"id": "w1", "seq": 6, "publishedHere": true, "unavailable": {}}]
    })).unwrap();
    let next = g.handle("next", json!({"pendingWork":{"req":{"w1":"open"}}})).unwrap();
    let second = &leases(&next)[0];
    assert_eq!(second["memberId"], "owner");
    assert_ne!(first["stepId"], second["stepId"]);
    // Without a new publish in step 2, even an unclosed open work does not loop.
    g.complete(json!({
        "lease": second,
        "status": "passed",
        "routeIds": [],
        "offers": [{"id": "w1", "seq": 6, "publishedHere": false, "unavailable": {}}]
    })).unwrap();
    let end = g.handle("next", json!({"pendingWork":{"req":{"w1":"open"}}})).unwrap();
    assert!(leases(&end).is_empty());
    assert_eq!(end["idle"], true);
}

#[test]
fn continuation_routes_back_to_last_author_only_on_explicit_owner_step() {
    for parallel in [true,false] {
        let mut g=group();
        admit(&mut g,"s",Some(1),Some("owner"),&[],parallel,true,16);
        let first=leases(&g.next())[0].clone();
        complete(&mut g,&first,"passed",Some(&["reader"]));
        let worker=leases(&g.next())[0].clone();
        publish(&mut g,&worker,8);
        complete(&mut g,&worker,"replied",None);
        let owner=leases(&g.next())[0].clone();
        g.complete(json!({"lease":owner,"status":"passed","routeIds":["reader"],"resumeMember":"reader"})).unwrap();
        let assigned=leases(&g.next())[0].clone();
        assert_eq!(assigned["memberId"],"reader");
        assert_eq!(assigned["resumeFrom"],owner["stepId"]);
        assert_ne!(assigned["stepId"],worker["stepId"]);
        let mut changed = assigned.clone();
        changed["continueWork"] = json!("changed");
        assert_eq!(g.prepare(json!({"lease":changed})), Err("stale_group_lease"));
        if parallel {
            publish(&mut g, &assigned, 9);
            complete(&mut g, &assigned, "replied", None);
            let final_owner = leases(&g.next())[0].clone();
            assert_eq!(final_owner["memberId"], "owner");
            complete(&mut g, &final_owner, "passed", Some(&[]));
        } else {
            complete(&mut g, &assigned, "passed", None);
        }
        assert_eq!(g.next()["idle"],true);
    }
}

#[test]
fn private_notice_does_not_start_a_new_public_wave() {
    let mut group = group();
    group.admit(json!({"groupId":"test","requestId":"private","privateNotice":true,
        "visibilitySeq":7,"rosterRevision":1,"members":[{"id":"reader","configRevision":2}],
        "speakerId":"reader","mentionedIds":[],"parallel":false,"reactionsEnabled":true,"maxRounds":1})).unwrap();
    let started=group.next();
    let lease=&leases(&started)[0];
    assert_eq!(lease["forced"],false);
    assert_eq!(lease["privateNotice"],true);
    complete(&mut group,lease,"passed",None);
    let settled=group.next();
    assert!(leases(&settled).is_empty());
    assert_eq!(settled["idle"],true);
}

#[test]
fn return_to_last_author_without_premature_reminder() {
    for parallel in [false, true] {
        for explicit in [false, true] {
            let mut g = group();
            admit(
                &mut g,
                "s",
                Some(1630),
                Some("owner"),
                &[],
                parallel,
                true,
                16,
            );
            let first = leases(&g.next())[0].clone();
            complete(&mut g, &first, "passed", Some(&["reader"]));
            let author = leases(&g.next())[0].clone();
            publish(&mut g, &author, 1640);
            complete(&mut g, &author, "replied", None);
            let review = leases(
                &g.handle("next", json!({"pendingWork":{"s":{"A":"submitted"}}}))
                    .unwrap(),
            )[0]
            .clone();
            publish(&mut g, &review, 1645);
            let route = if explicit {
                json!(["reader"])
            } else {
                json!([])
            };
            g.complete(json!({"lease":review,"status":"replied","routeIds":route,
                "offers":[{"id":"A","seq":1643,"previous":"reader"}]}))
                .unwrap();
            let pending = json!({"pendingWork":{"s":{"A":"open"}}});
            let hand = leases(&g.handle("next", pending.clone()).unwrap())[0].clone();
            assert_eq!(hand["memberId"], "reader");
            assert_eq!(hand["triggerSeq"], 1640);
            assert_eq!(hand["visibilitySeq"], 1640);
            assert_eq!(hand["assignmentSeq"], 1645);
            assert_eq!(hand["offeredWork"]["A"], 1643);
            complete(&mut g, &hand, "passed", None);
            assert_eq!(g.handle("next", pending).unwrap()["idle"], true);
        }
    }
}

#[test]
fn handoff_rejection_is_available_on_a_real_trigger_without_a_synthetic_turn() {
    let mut g=group();
    admit(&mut g,"s",Some(1),Some("owner"),&[],true,true,16);
    let owner=leases(&g.next())[0].clone();
    g.complete(json!({"lease":owner,"status":"passed","routeIds":["reader"],"offers":[{"id":"A","seq":2}]})).unwrap();
    let pending=json!({"pendingWork":{"s":{"A":"open"}}});
    let hand=leases(&g.handle("next",pending.clone()).unwrap())[0].clone();
    publish(&mut g,&hand,5);
    g.complete(json!({"lease":hand,"status":"replied","rejectedClaims":["A"]})).unwrap();
    let back=leases(&g.handle("next",pending).unwrap())[0].clone();
    assert_eq!(back["triggerSeq"],5);
    assert_eq!(back["handoffResults"][0]["memberId"],"reader");
}

#[test]
fn handoff_waits_for_earlier_forced_turn_but_never_overwrites_it() {
    for owner_first in [true, false] {
        let mut g = group();
        admit(
            &mut g,
            "s",
            Some(1),
            Some("owner"),
            &["reader"],
            true,
            true,
            16,
        );
        let start = g.next();
        let host = &leases(&start)[0];
        let mention = &leases(&start)[1];
        assert_eq!(mention["forced"], true);
        let pending = json!({"pendingWork":{"s":{"A":"open"}}});
        if !owner_first {
            complete(&mut g, mention, "forced_pass", None);
        }
        publish(&mut g, host, 4);
        g.complete(json!({"lease":host,"status":"replied","routeIds":["reader"],"offers":[{"id":"A","seq":3}]})).unwrap();
        if owner_first {
            assert!(leases(&g.handle("next", pending.clone()).unwrap()).is_empty());
            complete(&mut g, mention, "forced_pass", None);
        }
        let next = g.handle("next", pending.clone()).unwrap();
        let hand = &leases(&next)[0];
        assert_eq!(hand["assignmentSeq"], 4);
        assert_eq!(hand["offeredWork"]["A"], 3);
        assert_eq!(hand["forced"], false);
        complete(&mut g, hand, "passed", None);
        let follow = g.handle("next", pending).unwrap();
        assert!(leases(&follow).is_empty());
    }
}

#[test]
fn handoff_does_not_suppress_normal_conversation_about_open_work() {
    let mut g = group();
    admit(&mut g, "s", Some(1), Some("owner"), &[], true, true, 16);
    let host = leases(&g.next())[0].clone();
    let pending = json!({"pendingWork":{"s":{"A":"open"}}});
    let offers = json!([{"id":"A","seq":2,"unavailable":{"reviewer":"busy"}}]);
    g.complete(
        json!({"lease":host,"status":"passed","routeIds":["reader","reviewer"],"offers":offers}),
    )
    .unwrap();
    let next = g.handle("next", pending.clone()).unwrap();
    assert_eq!(leases(&next).len(), 2);
    complete(&mut g, &leases(&next)[0], "passed", None);
    let peer = &leases(&next)[1];
    assert!(peer["offeredWork"].is_null());
    publish(&mut g, peer, 5);
    complete(&mut g, peer, "replied", None);
    let owner = leases(&g.handle("next", pending.clone()).unwrap())[0].clone();
    publish(&mut g, &owner, 7);
    g.complete(
        json!({"lease":owner,"status":"replied","routeIds":["reader","reviewer"],"offers":offers}),
    )
    .unwrap();
    let normal = g.handle("next", pending.clone()).unwrap();
    assert_eq!(leases(&normal).len(), 1);
    assert_eq!(leases(&normal)[0]["memberId"], "reader");
    assert_eq!(leases(&normal)[0]["assignmentSeq"], 7);
    complete(&mut g, &leases(&normal)[0], "passed", None);
    assert_eq!(g.handle("next", pending).unwrap()["idle"], true);
}

#[test]
fn handoff_queued_mention_merges_before_first_model_request() {
    let mut g = group();
    admit(
        &mut g,
        "s",
        Some(1),
        Some("owner"),
        &["reader"],
        true,
        true,
        16,
    );
    let start = g.next();
    let host = &leases(&start)[0];
    let mention = &leases(&start)[1];
    publish(&mut g, host, 4);
    g.complete(json!({"lease":host,"status":"replied","routeIds":["reader"],"offers":[{"id":"A","seq":3}]})).unwrap();
    let pending = json!({"pendingWork":{"s":{"A":"open"}},"workThroughSeq":4});
    assert!(leases(&g.handle("next", pending.clone()).unwrap()).is_empty());
    let activated = g.handle("startMention", json!({"lease":mention})).unwrap();
    let hand = &activated["lease"];
    assert_eq!(hand["assignmentSeq"], 4);
    assert_eq!(hand["offeredWork"]["A"], 3);
    assert_eq!(hand["forced"], true);
    assert_eq!(hand["workThroughSeq"], 4);
    complete(&mut g, hand, "forced_pass", None);
    let next = g.handle("next", pending).unwrap();
    assert!(leases(&next).is_empty());
}

#[test]
fn handoff_drops_superseded_offer_without_synthetic_review() {
    let mut g = group();
    admit(
        &mut g,
        "s",
        Some(1),
        Some("owner"),
        &["reader"],
        true,
        true,
        16,
    );
    let start = g.next();
    let host = &leases(&start)[0];
    let mention = &leases(&start)[1];
    g.complete(
        json!({"lease":host,"status":"passed","routeIds":["reader"],"offers":[{"id":"A","seq":3}]}),
    )
    .unwrap();
    complete(&mut g, mention, "forced_pass", None);
    let next = g
        .handle("next", json!({"pendingWork":{"s":{"A":"submitted"}}}))
        .unwrap();
    assert!(leases(&next).is_empty());
}

#[test]
fn handoff_no_candidate_reports_per_work_and_keeps_the_send_scoped() {
    let mut g = group();
    admit(&mut g, "s", Some(1), Some("owner"), &[], true, true, 16);
    let host = leases(&g.next())[0].clone();
    g.complete(
        json!({"lease":host,"status":"passed","routeIds":[],"offers":[
        {"id":"A","seq":2,"previous":"reader","unavailable":{"reader":"busy"}},
        {"id":"B","seq":3,"previous":"former"},
        {"id":"C","seq":4,"previous":"owner"}]}),
    )
    .unwrap();
    let pending = json!({"pendingWork":{"s":{"A":"open","B":"open","C":"open"},"x":{"D":"open"}}});
    let owner=json!({"handoffResults":g.requests[0].handoffs.results});
    assert_eq!(owner["handoffResults"][0]["outcome"], "busy");
    assert_eq!(owner["handoffResults"][1]["outcome"], "unavailable");
    assert_eq!(owner["handoffResults"][2]["outcome"], "owner");
    assert_eq!(g.handle("next", pending).unwrap()["idle"], true);
}

#[test]
fn handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier() {
    let mut g = group();
    admit(&mut g, "s", Some(1), Some("owner"), &[], true, true, 16);
    let host = leases(&g.next())[0].clone();
    let pending = json!({"pendingWork":{"s":{"A":"open"}}});
    let back=host;
    g.complete(json!({"lease":back,"status":"passed","routeIds":["reader","reviewer"],"offers":[{"id":"A","seq":2}]})).unwrap();
    let both = g.handle("next", pending).unwrap();
    assert_eq!(leases(&both).len(), 2);
    let worker = &leases(&both)[0];
    let peer = &leases(&both)[1];
    publish(&mut g, peer, 5);
    complete(&mut g, peer, "replied", None);
    // A is no longer open, but the assigned worker is still running.
    assert!(leases(&g.next()).is_empty());
    complete(&mut g, worker, "passed", None);
    let next = g
        .handle("next", json!({"pendingWork":{"s":{"A":"submitted"}}}))
        .unwrap();
    assert!(leases(&next)[0]["reviewWorkIds"].is_null());
    assert_eq!(leases(&next)[0]["triggerSeq"], 5);
}

#[test]
fn handoff_sixteen_round_budget_stops_after_the_last_recipient() {
    let mut g = group();
    admit(&mut g, "s", Some(1), Some("owner"), &[], true, true, 16);
    g.requests.front_mut().unwrap().rounds = 14;
    let host = leases(&g.next())[0].clone();
    g.complete(
        json!({"lease":host,"status":"passed","routeIds":["reader"],"offers":[{"id":"A","seq":2}]}),
    )
    .unwrap();
    let pending = json!({"pendingWork":{"s":{"A":"open"}}});
    let recipient = leases(&g.handle("next", pending.clone()).unwrap())[0].clone();
    complete(&mut g, &recipient, "passed", None);
    let end = g.handle("next", pending).unwrap();
    assert!(leases(&end).is_empty());
    assert_eq!(end["rounds"], 16);
    assert_eq!(end["idle"],true);
}

#[test]
fn dispatch_invites_follow_each_opening_and_merge_normal_reactions() {
    for parallel in [false,true] {
        for explicit in [json!([]),json!(["reviewer","reader","reader"])] {
            let mut g=group();
            admit(&mut g,"s",Some(100),Some("owner"),&[],parallel,true,16);
            let owner=leases(&g.next())[0].clone();
            g.complete(json!({"lease":owner,"status":"passed","routeIds":explicit,"offers":[
                {"id":"A","seq":101,"invited":"reader"},
                {"id":"B","seq":102,"invited":"reviewer"},
                {"id":"C","seq":103,"invited":"reader"}
            ]})).unwrap();
            let mut seen=HashSet::new();
            let pending=json!({"pendingWork":{"s":{"A":"open","B":"open","C":"open"}}});
            while seen.len()<2 {
                let next=g.handle("next",pending.clone()).unwrap();
                let hands=leases(&next);
                assert!(!hands.is_empty());
                for hand in hands {
                    let member=hand["memberId"].as_str().unwrap();
                    assert!(seen.insert(member.to_owned()));
                    assert_eq!(hand["offeredWork"],if member=="reader"{json!({"A":101,"C":103})}else{json!({"B":102})});
                    complete(&mut g,&hand,"passed",None);
                }
            }
            assert!(leases(&g.handle("next",pending).unwrap()).is_empty());
        }
    }
}

fn skipped(group: &mut Group, lease: &Value, skip: bool) -> Result<Value, &'static str> {
    group.complete(json!({"lease":lease,"status":"cancelled","userSkipped":skip}))
}

#[test]
fn user_skipped_parallel_member_leaves_the_other_member_running() {
    let mut g = group();
    admit(&mut g, "send", Some(10), Some("owner"), &[], true, true, 8);
    let owner = leases(&g.next())[0].clone();
    g.complete(json!({"lease":owner,"status":"passed","routeIds":["reader","reviewer"]}))
        .unwrap();
    let wave = g.next();
    assert_eq!(leases(&wave).len(), 2);
    let reader = leases(&wave)
        .iter()
        .find(|l| l["memberId"] == "reader")
        .unwrap()
        .clone();
    let reviewer = leases(&wave)
        .iter()
        .find(|l| l["memberId"] == "reviewer")
        .unwrap()
        .clone();
    skipped(&mut g, &reader, true).unwrap();
    let still = g.next();
    assert!(leases(&still).is_empty());
    assert_eq!(still["idle"], false);
    assert!(still["settled"].as_array().unwrap().is_empty());
    publish(&mut g, &reviewer, 20);
    g.complete(json!({"lease":reviewer,"status":"replied"}))
        .unwrap();
    // The public reply opens the next wave for the owner; it passes and settles.
    let follow = g.next();
    let owner_again = leases(&follow)[0].clone();
    assert_eq!(owner_again["memberId"], "owner");
    g.complete(json!({"lease":owner_again,"status":"passed","routeIds":[]}))
        .unwrap();
    let end = g.next();
    assert_eq!(end["idle"], true);
    assert_eq!(end["settled"][0]["status"], "completed");
    assert_eq!(end["settled"][0]["reason"], "all_passed");
}

#[test]
fn user_skipped_owner_preserves_mentions_and_skips_the_owner_step() {
    let mut g = group();
    admit(
        &mut g,
        "send",
        Some(10),
        Some("owner"),
        &["reader"],
        false,
        true,
        8,
    );
    let owner = leases(&g.next())[0].clone();
    assert_eq!(owner["memberId"], "owner");
    skipped(&mut g, &owner, true).unwrap();
    let next = g.next();
    let mention = leases(&next)[0].clone();
    assert_eq!(mention["memberId"], "reader");
    assert_eq!(mention["source"], "mention");
    g.complete(json!({"lease":mention,"status":"passed"}))
        .unwrap();
    let end = g.next();
    assert_eq!(end["idle"], true);
    assert_eq!(end["settled"][0]["reason"], "all_passed");
}

#[test]
fn user_skipped_single_step_converges_with_user_skipped_reason() {
    // Owner-only request: skipping the owner must not report no_members or all_passed.
    let mut g = group();
    admit(&mut g, "owner-only", Some(10), Some("owner"), &[], true, true, 8);
    let owner = leases(&g.next())[0].clone();
    skipped(&mut g, &owner, true).unwrap();
    let end = g.next();
    assert_eq!(end["idle"], true);
    assert_eq!(end["settled"][0]["status"], "completed");
    assert_eq!(end["settled"][0]["reason"], "user_skipped");

    // Sole reaction step: skipping it converges as user_skipped, not all_passed.
    let mut g = group();
    admit(&mut g, "sole", Some(10), Some("owner"), &["reader"], false, false, 8);
    let reader = leases(&g.next())[0].clone();
    assert_eq!(reader["memberId"], "reader");
    skipped(&mut g, &reader, true).unwrap();
    let end = g.next();
    assert_eq!(end["idle"], true);
    assert_eq!(end["settled"][0]["status"], "completed");
    assert_eq!(end["settled"][0]["reason"], "user_skipped");
}

#[test]
fn user_skipped_flag_requires_cancelled_status() {
    let mut g = group();
    admit(&mut g, "send", Some(10), Some("owner"), &[], true, true, 8);
    let owner = leases(&g.next())[0].clone();
    assert_eq!(
        g.complete(json!({"lease":owner,"status":"passed","userSkipped":true})),
        Err("invalid_group_result")
    );
    // An ordinary cancellation still settles as before.
    g.complete(json!({"lease":owner,"status":"cancelled"}))
        .unwrap();
    let end = g.next();
    assert_eq!(end["idle"], true);
    assert_ne!(end["settled"][0]["reason"], "user_skipped");
}

#[test]
fn parallel_resume_members_attach_independent_resume_from_leases() {
    let mut g = group();
    g.admit(json!({
        "groupId": "test", "requestId": "req", "clientSendId": "send", "userSeq": 5,
        "visibilitySeq": 5, "rosterRevision": 1,
        "members": [
            {"id": "owner", "configRevision": 1},
            {"id": "eng", "configRevision": 1},
            {"id": "rev", "configRevision": 1},
            {"id": "tool", "configRevision": 1}
        ],
        "mentionedIds": [], "ownerId": "owner", "parallel": true,
        "reactionsEnabled": true, "maxRounds": 8
    })).unwrap();
    let owner = leases(&g.next())[0].clone();
    assert_eq!(owner["memberId"], "owner");
    let owner_step = owner["stepId"].as_str().unwrap().to_owned();
    g.complete(json!({
        "lease": owner,
        "status": "passed",
        "routeIds": ["eng", "rev", "tool"],
        "resumeMembers": ["eng", "rev"]
    })).unwrap();
    let next = g.next();
    let wave = leases(&next);
    assert_eq!(wave.len(), 3, "all three routed members should dispatch in parallel: {next}");
    let by_id: std::collections::HashMap<_, _> = wave
        .iter()
        .map(|l| (l["memberId"].as_str().unwrap(), l))
        .collect();
    assert_eq!(by_id["eng"]["resumeFrom"], owner_step);
    assert_eq!(by_id["rev"]["resumeFrom"], owner_step);
    assert!(by_id["tool"]["resumeFrom"].is_null());
}
