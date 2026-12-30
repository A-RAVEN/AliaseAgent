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
    assert!(!has(&list(2).await, "write_file"));
    let claimed = call(3, "group_work", json!({"action":"claim","id":job})).await;
    assert_eq!(claimed["isError"], false, "{claimed}");
    let event = stream.next().await.unwrap().unwrap();
    assert_eq!(event.as_ref(), b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n");
    let unlocked = list(4).await;
    for name in ["write_file", "edit_file", "run_command", "get_current_time"] {
        assert!(has(&unlocked, name), "{name}");
    }
    let time = call(5, "get_current_time", json!({})).await;
    assert_eq!(time["isError"], false, "{time}");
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
    assert!(!has(&list(8).await, "write_file"));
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

#[tokio::test]
async fn automatic_work_exposes_job_output_and_refreshes_the_execution() {
    let scratch = Scratch::new();
    let (core, _output) = fixture::with_pipe(&scratch.0);
    let mut turn = setup(&core);
    db(&core)
        .unwrap()
        .execute("UPDATE group_members SET removed_at=1 WHERE id='B'", [])
        .unwrap();
    turn.direct_owner = true;
    let floor = Arc::new(tokio::sync::Mutex::new(()));
    let front = speech::reserve(floor.clone()).await;
    turn.speech = Some(Arc::new(speech::Speech::new(floor, front, 0)));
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
    assert!(!has(&list().await, "job_output"));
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
    assert!(has(&list().await, "job_output"));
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
