use super::*;
use crate::native::chat::tests::{Scratch, publish_input, tracked_group, work_call, work_turn};
use crate::native::{fixture, resources::incoming};
use crate::resources::{self, Resources};
use axum::{body::Body, extract::State, http::Request};
use futures_util::StreamExt;
use std::time::Duration;
use tokio::time::timeout;

fn setup(core: &Core) -> Turn {
    let sid = tracked_group(core);
    let mut data = store::load_config(core).unwrap();
    data["agent_types"]["general"]["tools"] = json!([
        "read_file",
        "write_file",
        "edit_file",
        "run_command",
        "get_current_time",
        "job_output"
    ]);
    std::fs::write(&core.config, data.to_string()).unwrap();
    work::rpc(
        core,
        "group.work.policy",
        &json!({"groupId":sid,"exemptions":[]}),
    )
    .unwrap();
    let mut turn = work_turn(core, &sid, "A");
    turn.lease["mode"] = json!("owner");
    turn.lease["stepId"] = json!("owner-call");
    turn
}

fn register(turn: &Turn) -> Guard {
    let cfg = model::Config::load(&turn.core, &turn.sid, turn.member()).unwrap();
    let (mut system, mut defs) = cfg.surface(turn);
    work::configure(turn, &mut system, &mut defs).unwrap();
    let guard = Guard::register(turn, &cfg, &defs);
    guard.start();
    guard
}

fn publish(turn: &Turn) -> Value {
    let mut prior = turn.clone();
    prior.lease["stepId"] = json!("publish");
    work_call(&prior, "publish", publish_input("test")).unwrap()[0]["id"].clone()
}

fn has(list: &Value, name: &str) -> bool {
    list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["name"] == name)
}

fn deferred(list: &Value, name: &str) -> bool {
    let tool = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["name"] == name)
        .unwrap_or_else(|| panic!("missing {name}"));
    tool["description"]
        .as_str()
        .unwrap()
        .starts_with("【需先通过 group_work(claim) 认领工单授权】")
}

fn standalone_guard(turn: &Turn) -> Guard {
    let mut config = store::load_config(&turn.core).unwrap();
    config["providers"]["P"]["kind"] = json!("codex");
    config["agent_types"]["general"]["tools"] =
        json!(["get_current_time", "mcp_list", "mcp_register"]);
    std::fs::write(&turn.core.config, config.to_string()).unwrap();
    let mut cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
    let (_, mut defs) = cfg.surface(turn);
    crate::native::mcp::refresh(&mut cfg.names, &mut cfg.template, &mut defs);
    defs.as_array_mut()
        .unwrap()
        .push(continuation::definition());
    let guard = Guard::register(turn, &cfg, &defs);
    guard.start();
    guard
}

async fn bridge_request(guard: &Guard, id: u64, tool: Option<&str>) -> Value {
    let request = match tool {
        Some(name) => json!({"method":"tools/call","params":{"name":name,"arguments":{}}}),
        None => json!({"method":"tools/list"}),
    };
    guard.binding.dispatch(&json!(id), &request).await.unwrap()
}

async fn assert_standalone_revoked(guard: &Guard, revoked: &str, retained: &str) {
    // Use the original binding and call before re-listing, as a caching client would.
    let denied = bridge_request(guard, 3, Some(revoked)).await;
    let retained_result = bridge_request(guard, 4, Some(retained)).await;
    let listed = bridge_request(guard, 5, None).await;
    assert!(
        !has(&listed, revoked)
            && denied["isError"] == true
            && denied.to_string().contains("execution_permission_required"),
        "{revoked}: still listed={}, call={denied}",
        has(&listed, revoked)
    );
    assert_eq!(retained_result["isError"], false, "{retained_result}");
    assert!(has(&listed, retained));
    assert!(has(&listed, "load_skill"));
    assert!(has(&listed, "read_tool_result"));
    assert!(!listed.to_string().contains("group_work(claim)"));
    for name in [
        "group_work",
        "group_route",
        "group_react",
        "group_send",
        "group_read",
    ] {
        assert!(!has(&listed, name));
    }
}

#[tokio::test]
async fn standalone_template_revocation_rejects_cached_call_and_removes_tool() {
    let fixture = crate::native::chat::tests::SingleDisplay::new().await;
    let turn = &fixture.turn;
    let guard = standalone_guard(turn);
    let initial = bridge_request(&guard, 1, None).await;
    assert!(has(&initial, "get_current_time"));
    assert!(has(&initial, "mcp_register_http"));
    assert!(has(&initial, "mcp_register_stdio"));
    assert_eq!(
        bridge_request(&guard, 2, Some("get_current_time")).await["isError"],
        false
    );
    let mut config = store::load_config(&turn.core).unwrap();
    config["agent_types"]["general"]["tools"] = json!(["mcp_list", "write_file"]);
    std::fs::write(&turn.core.config, config.to_string()).unwrap();
    assert_standalone_revoked(&guard, "get_current_time", "mcp_list").await;
    let listed = bridge_request(&guard, 6, None).await;
    for name in ["mcp_register_http", "mcp_register_stdio", "write_file"] {
        assert!(!has(&listed, name));
    }
    turn.finish();
}

#[tokio::test]
async fn standalone_mcp_disconnect_rejects_cached_call_and_removes_tool() {
    let fixture = crate::native::chat::tests::SingleDisplay::new().await;
    let turn = &fixture.turn;
    let (guard, name) = crate::native::mcp::transport_probe(false, 1, |name| async move {
        let guard = standalone_guard(turn);
        let initial = bridge_request(&guard, 1, None).await;
        assert!(has(&initial, &name));
        let result = bridge_request(&guard, 2, Some(&name)).await;
        assert_eq!(result["isError"], false, "{result}");
        (guard, name)
    })
    .await;
    assert_standalone_revoked(&guard, &name, "get_current_time").await;

    // Same service and schema, new generation: only a fresh binding can use it.
    crate::native::mcp::transport_probe(false, 1, |reconnected| async move {
        assert_eq!(reconnected, name);
        let stale = bridge_request(&guard, 6, Some(&name)).await;
        assert!(
            stale.to_string().contains("execution_permission_required"),
            "{stale}"
        );
        assert!(!has(&bridge_request(&guard, 7, None).await, &name));
        let fresh = standalone_guard(turn);
        assert!(has(&bridge_request(&fresh, 1, None).await, &name));
        let result = bridge_request(&fresh, 2, Some(&name)).await;
        assert_eq!(result["isError"], false, "{result}");
    })
    .await;
    turn.finish();
}

async fn check_group_mcp_reconnect(claimed: bool) {
    use crate::native::mcp::{refresh, transport_probe};

    let scratch = Scratch::new();
    let (core, _output) = fixture::with_pipe(&scratch.0);
    let turn = setup(&core);
    work::rpc(
        &core,
        "group.work.policy",
        &json!({"groupId":turn.sid,"exemptions":["get_current_time"]}),
    )
    .unwrap();
    let job = publish(&turn);
    if claimed {
        work_call(&turn, "claim", json!({"action":"claim","id":job})).unwrap();
    }
    let bind = || {
        let mut cfg = model::Config::load(&core, &turn.sid, turn.member()).unwrap();
        let (mut system, mut defs) = cfg.surface(&turn);
        refresh(&mut cfg.names, &mut cfg.template, &mut defs);
        work::configure(&turn, &mut system, &mut defs).unwrap();
        work::describe_access(&turn, &cfg, &mut defs).unwrap();
        let guard = Guard::register(&turn, &cfg, &defs);
        guard.start();
        guard
    };

    let (old, name) = transport_probe(true, usize::from(claimed), |name| async move {
        let guard = bind();
        let listed = bridge_request(&guard, 1, None).await;
        assert_eq!(deferred(&listed, &name), !claimed);
        if claimed {
            let result = bridge_request(&guard, 2, Some(&name)).await;
            assert_eq!(result["isError"], false, "{result}");
        }
        (guard, name)
    })
    .await;

    transport_probe(true, 1, |reconnected| async move {
        let fresh = bind();
        assert_eq!(name, reconnected);
        let previous = &old.binding.cfg.template["_mcpSources"][&name];
        let current = &fresh.binding.cfg.template["_mcpSources"][&name];
        assert_eq!(previous[0], current[0]);
        assert_ne!(previous[1], current[1]);

        // The old client calls its cached name before requesting an updated list.
        let denied = bridge_request(&old, 3, Some(&name)).await;
        let listed = bridge_request(&old, 4, None).await;
        assert!(
            denied["isError"] == true
                && denied.to_string().contains("execution_permission_required")
                && !has(&listed, &name),
            "claimed={claimed}, still listed={}, call={denied}",
            has(&listed, &name)
        );
        assert!(has(&listed, "get_current_time"));
        let retained = bridge_request(&old, 5, Some("get_current_time")).await;
        assert_eq!(retained["isError"], false, "{retained}");

        let listed = bridge_request(&fresh, 6, None).await;
        assert_eq!(deferred(&listed, &name), !claimed);
        if !claimed {
            let denied = bridge_request(&fresh, 7, Some(&name)).await;
            assert!(
                denied.to_string().contains("execution_permission_required"),
                "{denied}"
            );
            let claim = json!({"name":"group_work","arguments":{"action":"claim","id":job}});
            let result = fresh.binding.call(&json!(8), &claim).await.unwrap();
            assert_eq!(result["isError"], false, "{result}");
        }
        let result = bridge_request(&fresh, 9, Some(&name)).await;
        assert_eq!(result["isError"], false, "{result}");
    })
    .await;
    crate::native::chat::forget(&turn.sid);
}

#[tokio::test]
async fn group_mcp_reconnect_removes_deferred_tool_from_idle_bridge() {
    check_group_mcp_reconnect(false).await;
}

#[tokio::test]
async fn group_mcp_reconnect_rejects_cached_call_on_claimed_bridge() {
    check_group_mcp_reconnect(true).await;
}

async fn post(
    host: &Arc<Resources>,
    token: &str,
    id: u64,
    method: &str,
    params: Value,
) -> (axum::http::HeaderMap, Value) {
    let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    let request = Request::post("/mcp/codex")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = resources::mcp(State(host.clone()), request).await;
    assert_eq!(response.status(), 200);
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1024 * 1024).await.unwrap();
    let message: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(message["id"], id);
    assert!(message.get("error").is_none(), "{message}");
    (parts.headers, message["result"].clone())
}

#[tokio::test(start_paused = true)]
async fn mcp_http_claim_relist_call_release_and_disconnect_over_worker_pipe() {
    let scratch = Scratch::new();
    let (core, mut output) = fixture::with_pipe(&scratch.0);
    let turn = setup(&core);
    let job = publish(&turn);
    let guard = register(&turn);
    let token = guard.token.clone();
    let (host, mut outbound) = Resources::new();
    let worker = core.clone();
    let peer = host.clone();
    // Exercise both production endpoints, serializing the actual private frames.
    let pump = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(frame) = outbound.frames.recv() => incoming(&worker, json!(frame)),
                Some(frame) = outbound.controls.recv() => incoming(&worker, json!(frame)),
                Some(bytes) = output.recv() => {
                    let frame: Value = serde_json::from_slice(&bytes).unwrap();
                    if frame["kind"].as_str().unwrap().starts_with("resource.") {
                        peer.dispatch(frame["rid"].as_u64().unwrap(), serde_json::from_value(frame).unwrap()).unwrap();
                    }
                }
            }
        }
    });
    let get = async || {
        let request = Request::get("/mcp/codex")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap();
        resources::mcp(State(host.clone()), request).await
    };
    let (headers, init) = post(&host, &token, 1, "initialize", json!({})).await;
    assert_eq!(init["capabilities"]["tools"]["listChanged"], true);
    let session = headers["mcp-session-id"].to_str().unwrap();
    assert!(!session.is_empty() && session != token);
    let response = get().await;
    assert_eq!(response.headers()["mcp-session-id"], session);
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(stream.next().await.unwrap().unwrap(), ": ping\n\n");
    tokio::time::advance(Duration::from_secs(1)).await;
    let list = async |id| post(&host, &token, id, "tools/list", json!({})).await.1;
    let call = async |id, name: &str, args: Value| {
        post(
            &host,
            &token,
            id,
            "tools/call",
            json!({"name":name,"arguments":args}),
        )
        .await
        .1
    };
    let initial = list(2).await;
    for name in [
        "write_file",
        "edit_file",
        "run_command",
        "get_current_time",
        "load_skill",
    ] {
        assert!(deferred(&initial, name), "{name}");
    }
    assert!(!has(&initial, "web_fetch"));
    let denied = call(3, "write_file", json!({"path":"blocked","content":"no"})).await;
    assert_eq!(denied["isError"], true);
    assert!(denied.to_string().contains("execution_permission_required"));
    let claimed = call(4, "group_work", json!({"action":"claim","id":job})).await;
    assert_eq!(claimed["isError"], false, "{claimed}");
    let event = stream.next().await.unwrap().unwrap();
    assert_eq!(event.as_ref(), b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n");
    // A client that caches the initial list can call immediately, without relisting.
    let time = call(5, "get_current_time", json!({})).await;
    assert_eq!(time["isError"], false, "{time}");
    let unlocked = list(50).await;
    for name in ["write_file", "edit_file", "run_command", "get_current_time"] {
        assert!(!deferred(&unlocked, name), "{name}");
    }
    assert!(
        timeout(Duration::from_millis(10), stream.next())
            .await
            .is_err()
    );
    let released = call(6, "group_work", json!({"action":"release","id":job})).await;
    assert_eq!(released["isError"], false, "{released}");
    assert_eq!(
        stream.next().await.unwrap().unwrap().as_ref(),
        TOOLS_CHANGED
    );
    let stale = call(7, "write_file", json!({"path":"blocked","content":"no"})).await;
    assert_eq!(stale["isError"], true);
    assert!(stale.to_string().contains("execution_permission_required"));
    assert!(deferred(&list(8).await, "write_file"));
    drop(stream);
    tokio::task::yield_now().await;
    assert_eq!(core.resources.pending_count(), 0);
    let mut reconnected = get().await.into_body().into_data_stream();
    drop(guard);
    assert!(reconnected.next().await.is_none());
    assert_eq!(core.resources.pending_count(), 0);
    assert_eq!(get().await.status(), 403);
    pump.abort();
    assert!(pump.await.unwrap_err().is_cancelled());
    crate::native::chat::forget(&turn.sid);
}

fn live_member(core: &Core, sid: &str) -> Turn {
    let mut turn = work_turn(core, sid, "B");
    turn.lease["mode"] = json!("reaction");
    turn.lease["stepId"] = json!("live-member");
    turn.lease["attemptId"] = json!("attempt-live");
    turn.running = group::RunningStep::register(core, sid, &turn).unwrap();
    turn
}

#[tokio::test]
async fn bridge_counts_only_dispatched_tools_and_guides_after_submission() {
    let scratch = Scratch::new();
    let (core, _frames) = fixture::with_pipe(&scratch.0);
    let owner = setup(&core);
    let job = publish(&owner);
    let turn = live_member(&core, &owner.sid);
    let guard = register(&turn);
    let binding = &guard.binding;
    let step = turn.running.as_ref().unwrap();
    let offered = binding.offered(&mut turn.clone()).unwrap();
    for (name, input) in [
        ("group_work", Value::Null),
        ("get_current_time", json!([])),
        ("run_command", json!({"command":"private"})),
        ("read/private", json!({})),
    ] {
        let call = json!({"name":name,"input":input});
        let denied = binding.invoke(turn.clone(), &offered, &call).await.unwrap();
        assert_eq!(denied["isError"], true, "{denied}");
        assert_eq!(step.progress(true)["progressSeq"], 0);
    }
    let claim = json!({"name":"group_work","arguments":{"action":"claim","id":job}});
    let result = binding.call(&json!(1), &claim).await.unwrap();
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(binding.call(&json!(1), &claim).await.unwrap(), result);
    assert_eq!(step.progress(true)["toolCallsCompleted"], 1);
    let ordinary = json!({"name":"get_current_time","arguments":{}});
    let result = binding.call(&json!(2), &ordinary).await.unwrap();
    assert_eq!(result["isError"], false, "{result}");
    let submit = json!({"name":"group_react","arguments":{"message":"已检查","pass":false}});
    let result = binding.call(&json!(3), &submit).await.unwrap();
    assert_eq!(result["isError"], false, "{result}");
    let release = json!({"name":"group_work","arguments":{"action":"release","id":job}});
    let late = binding.call(&json!(4), &release).await.unwrap();
    assert_eq!(late["content"][0]["text"], "本轮已提交，无需再调用其他工具；如需后续操作请等待下一轮。");
    let retry = json!({"name":"group_work","input":release["arguments"]});
    assert_eq!(binding.invoke(turn.clone(), &offered, &retry).await.unwrap(), late);
    assert!(work::snapshot(&turn).unwrap().is_some());
    let end = step.progress(true);
    assert_eq!(end["progressSeq"], 4);
    assert_eq!(end["toolCallsCompleted"], 2);
    assert!(end["activeTool"].is_null());
    turn.finish();
    owner.finish();
}

#[tokio::test]
async fn cancelled_bridge_clears_inflight_tool_and_rejects_both_dispatch_paths() {
    let scratch = Scratch::new();
    let (core, mut frames) = fixture::with_pipe(&scratch.0);
    crate::native::rpc::incoming(&core, json!({"id":7,"kind":"open"}));
    let owner = setup(&core);
    let mut turn = live_member(&core, &owner.sid);
    // This fixture has no exempt tools. Acquire a real grant before testing cancellation.
    work_call(&turn, "take", json!({"action":"claim","id":publish(&owner)})).unwrap();
    let guard = register(&turn);
    let binding = &guard.binding;
    let offered = binding.offered(&mut turn).unwrap();
    assert!(offered.as_array().unwrap().iter().any(|tool| tool["name"] == "get_current_time"));
    let step = turn.running.as_ref().unwrap();
    let call = json!({"id":"time","name":"get_current_time","input":{}});
    let pending = binding.invoke(turn.clone(), &offered, &call);
    tokio::pin!(pending);
    // The admitted task cannot run until this current-thread test yields.
    tokio::select! {
        biased;
        _ = &mut pending => panic!("expected a pending tool"),
        _ = std::future::ready(()) => {}
    }
    assert_eq!(step.progress(true)["activeTool"], "get_current_time");
    while frames.try_recv().is_ok() {}
    let skipped = group::handle(&core, "group.step.skip",
        &json!({"groupId":owner.sid,"stepId":"live-member","attemptId":"attempt-live"})).await.unwrap();
    assert_eq!(skipped["skipped"], true);
    // The pinned invocation has not been polled again. Both public surfaces
    // must already show the cancellation without waiting for its guard.
    let snapshot = running_step_values(&owner.sid, None, true);
    assert_eq!(snapshot[0]["activeTool"], Value::Null);
    assert_eq!(snapshot[0]["progressSeq"], 2);
    assert_eq!(snapshot[0]["toolCallsCompleted"], 0);
    let mut updates = Vec::new();
    while let Ok(raw) = frames.try_recv() {
        let frame: Value = serde_json::from_slice(&raw).unwrap();
        if let Some(text) = frame["text"].as_str() {
            let msg: Value = serde_json::from_str(text).unwrap();
            if msg["params"]["type"] == "group.step.progress" {
                updates.push(msg["params"]["data"].clone());
            }
        }
    }
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0]["progressSeq"], 2);
    assert!(updates[0]["activeTool"].is_null());
    assert_eq!(updates[0]["toolCallsCompleted"], 0);
    let _ = pending.await;
    for request in [&call, &json!({"name":"group_work","input":{"action":"list"}})] {
        let denied = binding.invoke(turn.clone(), &offered, request).await.unwrap();
        assert_eq!(denied["content"][0]["text"], "本轮已结束或已提交。");
    }
    let end = step.progress(true);
    assert_eq!(end["progressSeq"], 2);
    assert_eq!(end["toolCallsCompleted"], 0);
    assert!(end["activeTool"].is_null());
    turn.finish();
    owner.finish();
}

#[tokio::test]
async fn ordinary_directed_member_receives_claim_notification() {
    let scratch = Scratch::new();
    let (core, _output) = fixture::with_pipe(&scratch.0);
    let owner = setup(&core);
    let job = publish(&owner);
    let member = work_turn(&core, &owner.sid, "B");
    assert_eq!(member.mode(), "ordinary");
    let guard = register(&member);
    let mut events = mcp(&core, &guard.token, "GET", &[])
        .await
        .sse
        .unwrap()
        .events;
    let p = json!({"name":"group_work","arguments":{"action":"claim","id":job}});
    let result = guard.binding.call(&json!(1), &p).await.unwrap();
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(events.try_recv().unwrap(), TOOLS_CHANGED);
    let tools = guard
        .binding
        .dispatch(&json!(2), &json!({"method":"tools/list"}))
        .await
        .unwrap();
    assert!(has(&tools, "run_command"));
    let work = tools["tools"].as_array().unwrap().iter()
        .find(|item| item["name"] == "group_work").unwrap();
    let description = work["description"].as_str().unwrap();
    assert!(description.contains("普通轮直接回复"));
    assert!(description.contains("反应轮用 group_react"));
    let refused = guard.binding.call(&json!(5),
        &json!({"name":"group_react","arguments":{"pass":false,"message":"结果"}})).await.unwrap();
    assert_eq!(refused["content"][0]["text"], "普通轮不接受群聊提交。");
    assert!(guard.decision().is_none());
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_members SET overrides_json=? WHERE group_session_id=? AND id='B'",
            [
                json!({"toolsSubset":["read_file"]}).to_string(),
                owner.sid.clone(),
            ],
        )
        .unwrap();
    let narrowed = guard
        .binding
        .dispatch(&json!(3), &json!({"method":"tools/list"}))
        .await
        .unwrap();
    assert!(!has(&narrowed, "run_command"));
    assert!(has(&narrowed, "read_file"));
    // Editing the member override also invalidates the original lease before dispatch.
    let denied = guard
        .binding
        .call(&json!(4), &json!({"name":"run_command","arguments":{}}))
        .await
        .unwrap_err();
    assert_eq!(denied.message, "成员配置已变更，拒绝迟到的结果");
    crate::native::chat::forget(&owner.sid);
}

#[tokio::test]
async fn ending_claim_refreshes_tools_and_rejects_late_writes() {
    for action in ["withdraw", "complete"] {
        let scratch = Scratch::new();
        let (core, _output) = fixture::with_pipe(&scratch.0);
        let turn = setup(&core);
        let job = publish(&turn);
        let guard = register(&turn);
        let mut events = mcp(&core, &guard.token, "GET", &[])
            .await
            .sse
            .unwrap()
            .events;
        let manage = async |id, action: &str| {
            let p = json!({"name":"group_work","arguments":{"action":action,"id":job}});
            let result = guard.binding.call(&json!(id), &p).await.unwrap();
            assert_eq!(result["isError"], false, "{result}");
        };
        manage(1, "claim").await;
        assert_eq!(events.try_recv().unwrap(), TOOLS_CHANGED);
        manage(2, action).await;
        assert_eq!(events.try_recv().unwrap(), TOOLS_CHANGED);
        let p = json!({"name":"edit_file","arguments":{}});
        let result = guard.binding.call(&json!(3), &p).await.unwrap();
        assert!(
            result.to_string().contains("execution_permission_required"),
            "{result}"
        );
        let listed = guard
            .binding
            .dispatch(&json!(4), &json!({"method":"tools/list"}))
            .await
            .unwrap();
        assert!(deferred(&listed, "edit_file"));
        crate::native::chat::forget(&turn.sid);
    }
}

#[tokio::test]
async fn matching_tool_names_do_not_inherit_a_replaced_execution() {
    let scratch = Scratch::new();
    let (core, _output) = fixture::with_pipe(&scratch.0);
    let turn = setup(&core);
    let job = publish(&turn);
    let claim = json!({"action":"claim","id":job});
    work_call(&turn, "first", claim.clone()).unwrap();
    let guard = register(&turn);
    let listed = guard
        .binding
        .dispatch(&json!(0), &json!({"method":"tools/list"}))
        .await
        .unwrap();
    assert!(has(&listed, "write_file"));
    work_call(&turn, "release", json!({"action":"release","id":job})).unwrap();
    work_call(&turn, "second", claim).unwrap();
    let p = json!({"name":"write_file","arguments":{}});
    let result = guard.binding.call(&json!(1), &p).await.unwrap();
    assert!(result.to_string().contains("执行授权已变更"), "{result}");
    crate::native::chat::forget(&turn.sid);
}

async fn enable_automatic_work(turn: &mut Turn) {
    db(&turn.core)
        .unwrap()
        .execute(
            "UPDATE group_members SET removed_at=1 WHERE group_session_id=? AND id='B'",
            [&turn.sid],
        )
        .unwrap();
    turn.direct_owner = true;
    let floor = Arc::new(tokio::sync::Mutex::new(()));
    let front = speech::reserve(floor.clone()).await;
    turn.speech = Some(Arc::new(speech::Speech::new(floor, front, 0)));
}

#[tokio::test]
async fn unknown_outcome_hides_restricted_tools_for_formal_and_automatic_work() {
    for automatic in [false, true] {
        let scratch = Scratch::new();
        let (core, _output) = fixture::with_pipe(&scratch.0);
        let mut turn = setup(&core);
        let trigger = if automatic {
            enable_automatic_work(&mut turn).await;
            json!({"name":"get_current_time","arguments":{}})
        } else {
            json!({"name":"group_work","arguments":{"action":"claim","id":publish(&turn)}})
        };
        let guard = register(&turn);
        let result = guard.binding.call(&json!(1), &trigger).await.unwrap();
        assert_eq!(result["isError"], false, "{result}");
        let list = async || {
            guard
                .binding
                .dispatch(&json!(2), &json!({"method":"tools/list"}))
                .await
                .unwrap()
        };
        let before = list().await;
        assert!(!deferred(&before, "write_file"));
        assert_eq!(deferred(&before, "load_skill"), automatic);
        let execution = guard
            .binding
            .offered_turn
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .work_execution
            .clone()
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO work_audit(sid,member,run,call_id,tool,execution,policy,decision,at)
             VALUES(?1,'A','r','c','run_command',?2,'p','unknown',1)",
                [&turn.sid, &execution],
            )
            .unwrap();
        let after = list().await;
        assert!(has(&after, "job_output"));
        for tool in ["write_file", "run_command", "load_skill"] {
            assert!(!has(&after, tool), "{tool}, automatic={automatic}");
        }
        let denied = guard
            .binding
            .call(&json!(3), &json!({"name":"write_file","arguments":{}}))
            .await
            .unwrap();
        assert!(
            denied.to_string().contains("execution_permission_required"),
            "{denied}"
        );
        crate::native::chat::forget(&turn.sid);
    }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires the matching locally built DLL"]
async fn claim_allows_write_and_command_without_relisting() {
    let scratch = Scratch::new();
    let (mut core, _output) = fixture::with_pipe(&scratch.0);
    core.sidecar = std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL")
        .unwrap()
        .into();
    let mut turn = setup(&core);
    turn.lease["attemptId"] = json!("command-attempt");
    turn.running = group::RunningStep::register(&core, &turn.sid, &turn).unwrap();
    let job = publish(&turn);
    let guard = register(&turn);
    let initial = guard
        .binding
        .dispatch(&json!(0), &json!({"method":"tools/list"}))
        .await
        .unwrap();
    assert!(deferred(&initial, "write_file"));
    assert!(deferred(&initial, "run_command"));
    let path = guard.binding.cfg.workspace.join("claimed.txt");
    for (id, name, args) in [
        (1, "group_work", json!({"action":"claim","id":job})),
        (
            2,
            "write_file",
            json!({"path":path,"content":"same-turn-write"}),
        ),
        (
            3,
            "run_command",
            json!({"command":"Get-Content -Raw -LiteralPath claimed.txt"}),
        ),
    ] {
        let call = json!({"name":name,"arguments":args});
        let result = guard.binding.call(&json!(id), &call).await.unwrap();
        assert_eq!(result["isError"], false, "{name}: {result}");
        if name == "run_command" {
            assert!(result.to_string().contains("same-turn-write"), "{result}");
        }
    }
    assert_eq!(std::fs::read_to_string(path).unwrap(), "same-turn-write");
    let step = turn.running.as_ref().unwrap();
    assert_eq!(step.progress(true)["toolCallsCompleted"], 3);
    let failed = guard.binding.call(&json!(4),
        &json!({"name":"run_command","arguments":{"command":"exit 7"}})).await.unwrap();
    let body = failed["content"][0]["text"].as_str().unwrap();
    assert!(body.contains("exit code: 7") || body.contains("\"exit_code\":7"), "{failed}");
    let progress = step.progress(true);
    assert_eq!(progress["toolCallsCompleted"], 4);
    assert_eq!(progress["progressSeq"], 8);
    assert!(progress["activeTool"].is_null());
    drop(guard);
    turn.finish();
    crate::native::tools::contexts::stop(&core).await.unwrap();
    crate::native::chat::forget(&turn.sid);
}

#[tokio::test]
async fn automatic_work_exposes_job_output_and_refreshes_the_execution() {
    let scratch = Scratch::new();
    let (core, _output) = fixture::with_pipe(&scratch.0);
    let mut turn = setup(&core);
    enable_automatic_work(&mut turn).await;
    let guard = register(&turn);
    let mut events = mcp(&core, &guard.token, "GET", &[])
        .await
        .sse
        .unwrap()
        .events;
    let list = async || {
        guard
            .binding
            .dispatch(&json!(0), &json!({"method":"tools/list"}))
            .await
            .unwrap()
    };
    assert!(deferred(&list().await, "job_output"));
    let output = json!({"name":"job_output","arguments":{"job_id":"missing"}});
    let denied = guard.binding.call(&json!(10), &output).await.unwrap();
    assert_eq!(denied["isError"], true);
    assert!(denied.to_string().contains("execution_permission_required"));
    let p = json!({"name":"get_current_time","arguments":{}});
    let result = guard.binding.call(&json!(1), &p).await.unwrap();
    assert_eq!(result["isError"], false, "{result}");
    assert!(work::automatic::active_auto(&turn).unwrap());
    assert_eq!(events.try_recv().unwrap(), TOOLS_CHANGED);
    assert!(
        guard
            .binding
            .offered_turn
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .work_execution
            .is_some()
    );
    assert!(!deferred(&list().await, "job_output"));
    let admitted = guard.binding.call(&json!(11), &output).await.unwrap();
    // The job lookup runs and reports the missing job, rather than a grant denial.
    assert!(
        admitted
            .to_string()
            .contains("找不到该上下文和执行授权下的作业"),
        "{admitted}"
    );
    crate::native::chat::forget(&turn.sid);
}

#[tokio::test(start_paused = true)]
async fn lagged_events_coalesce_and_guard_closes_even_when_out_of_credit() {
    let scratch = Scratch::new();
    let (core, mut pipe) = fixture::with_pipe(&scratch.0);
    let turn = setup(&core);
    let guard = register(&turn);
    let binding = guard.binding.clone();
    incoming(
        &core,
        json!({"kind":"resource.open","rid":1,"route":"mcp","method":"GET",
        "metadata":{"token":guard.token}}),
    );
    incoming(&core, json!({"kind":"resource.requestEnd","rid":1}));
    let mut frame = async || {
        let bytes = timeout(Duration::from_secs(1), pipe.recv())
            .await
            .unwrap()
            .unwrap();
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    assert_eq!(frame().await["mode"], "sse");
    incoming(&core, json!({"kind":"resource.credit","rid":1,"chunks":2}));
    let change = || {
        binding
            .notifications
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .send(TOOLS_CHANGED.to_vec())
            .unwrap();
    };
    for _ in 0..50 {
        change();
    }
    let first = frame().await;
    assert_eq!(first["kind"], "resource.responseChunk");
    assert_eq!(first["data"], STANDARD.encode(TOOLS_CHANGED));
    assert!(timeout(Duration::from_millis(10), frame()).await.is_err());
    change();
    assert_eq!(frame().await, first);
    change();
    tokio::task::yield_now().await;
    assert_eq!(core.resources.pending_count(), 1);
    drop(guard);
    assert_eq!(frame().await["kind"], "resource.end");
    assert!(binding.notifications.lock().unwrap().is_none());
    assert_eq!(core.resources.pending_count(), 0);
    crate::native::chat::forget(&turn.sid);
}
