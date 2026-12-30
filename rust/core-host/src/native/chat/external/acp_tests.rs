use super::*;
use crate::native::chat::tests::SingleDisplay;

#[tokio::test]
async fn acp_exit_before_started_retries_once_but_job_error_does_not() {
    use crate::native::chat::tests::{tracked_group, work_turn};
    let fixture = SingleDisplay::new().await;
    let mut core = fixture.turn.core.clone();
    let sid = tracked_group(&core);
    let mut cfg = model::Config::load(&core, &sid, Some("B")).unwrap();
    cfg.provider = json!({"kind":"antigravity","command":env!("CARGO")});
    let delivery = Delivery {
        previous: None,
        watermark: None,
        bootstrap: String::new(),
        increment: String::new(),
        thread: Some("prior".into()),
        retry: false,
        trigger_seq: None,
    };
    for (event, attempts, message) in [
        (json!({"kind":"exit","exitCode":15}), 2, "退出码 15"),
        (json!({"kind":"error","code":"acp_job_failed"}), 1, "acp_job_failed"),
    ] {
        let (tx, mut frames) = tokio::sync::mpsc::channel(32);
        core.tx = tx;
        let turn = work_turn(&core, &sid, "B");
        let setup = super::super::setup(&turn, &cfg, &Value::Null, "role", &delivery);
        tokio::pin!(setup);
        let mut starts = 0;
        let error = timeout(Duration::from_secs(15), async {
            loop {
                tokio::select! {
                    result = &mut setup => break result.err().expect("setup must fail"),
                    bytes = frames.recv() => {
                        let frame: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
                        match frame["action"].as_str() {
                            Some("start") => {
                                starts += 1;
                                assert!(starts <= attempts);
                                core.event(json!({"generation":core.generation,
                                    "run":frame["run"],"sequence":1,"event":event}));
                            }
                            Some("write") => panic!("unexpected delivery before startup"),
                            _ => {}
                        }
                    }
                }
            }
        })
        .await
        .unwrap();
        assert!(error.message.contains(message), "{}", error.message);
        assert_eq!(starts, attempts);
        assert!(core.runs.lock().unwrap().by_id.is_empty());
        turn.finish();
    }
    fixture.turn.finish();
}

// Drive the real setup retry and permission loop via the worker's host channel.
// The executable is only used for its --version response. No agy account is needed.
#[tokio::test]
async fn acp_reconnect_before_delivery_rotates_bridge_and_prompts_once() {
    let fixture = SingleDisplay::new().await;
    let mut core = fixture.turn.core.clone();
    let (tx, mut frames) = tokio::sync::mpsc::channel(128);
    core.tx = tx;
    let sid = crate::native::chat::tests::tracked_group(&core);
    let revision = group::roster(&db(&core).unwrap(), &sid)
        .unwrap()
        .into_iter()
        .find(|m| m.id == "B")
        .unwrap()
        .revision;
    let mut turn = Turn::begin(
        &core,
        &sid,
        json!({
            "memberId":"B","clientSendId":"task","configRevision":revision
        }),
    )
    .unwrap();
    turn.lease["stepId"] = json!("o2-acp-step");
    turn.lease["attemptId"] = json!("o2-acp-attempt");
    let live = group::RunningStep::register(&core, &sid, &turn).unwrap().unwrap();
    turn.running = Some(live.clone());
    assert_eq!(live.gateway_attempts(), 0);
    let mut cfg = model::Config::load(&core, &sid, Some("B")).unwrap();
    cfg.provider = json!({"kind":"antigravity","command":env!("CARGO")});
    cfg.model.clear();
    cfg.effort.clear();
    let delivery = Delivery {
        previous: None,
        watermark: None,
        bootstrap: String::new(),
        increment: String::new(),
        thread: Some("prior".into()),
        retry: false,
        trigger_seq: None,
    };
    let worker = async {
        let (runner, guard, opened) =
            super::super::setup(&turn, &cfg, &json!([]), "role", &delivery)
                .await
                .unwrap();
        assert_eq!(live.gateway_attempts(), 0);
        assert!(!opened.fresh);
        assert!(!opened.recovered);
        assert_eq!(opened.id, "prior");
        let id = opened.id;
        let Runner::Antigravity(mut client) = runner else {
            panic!("wrong runner")
        };
        guard.start();
        let mut meter = Meter::default();
        let reply = client
            .prompt(&turn, &guard, &mut meter, &id, "once")
            .await
            .unwrap();
        assert_eq!(reply.text, "done");
        assert_eq!(meter.requests, 1);
        client.close().await;
    };
    let host = async {
        let mut starts = 0;
        let mut prompts = 0;
        let mut tokens = Vec::<String>::new();
        let mut approvals = Vec::new();
        let mut seq = 0;
        while let Some(bytes) = frames.recv().await {
            let frame: Value = serde_json::from_slice(&bytes).unwrap();
            let msg = &frame["payload"]["message"];
            let action = frame["action"].as_str().unwrap_or_default();
            if action == "start" {
                starts += 1;
                assert!(starts <= 2);
                seq = 0;
            }
            let mut emit = |mut event: Value| {
                if event["kind"]=="message" {
                    event["frame"]=json!(STANDARD.encode(format!("{}\r\n",event["message"])));
                }
                seq += 1;
                core.event(json!({"generation":core.generation,"run":frame["run"],
                    "sequence":seq,"event":event}));
            };
            match action {
                "start" => emit(json!({"kind":"started","pid":42})),
                "closeInput" => {
                    emit(json!({"kind":"complete"}));
                    break;
                }
                "write" => match msg["method"].as_str() {
                    Some("initialize") => emit(json!({"kind":"message","message":{
                    "id":msg["id"],"result":{"protocolVersion":1,"agentCapabilities":{
                        "mcpCapabilities":{"http":true},"sessionCapabilities":{"resume":{}}
                    }}}})),
                    Some("session/resume") => {
                        assert_eq!(msg["params"]["sessionId"], "prior");
                        let url = msg["params"]["mcpServers"][0]["url"].as_str().unwrap();
                        tokens.push(url.rsplit_once('/').unwrap().1.to_owned());
                        if starts == 1 {
                            emit(json!({"kind":"exit","exitCode":1}));
                        } else {
                            assert_eq!(tokens.len(), 2);
                            assert!(tokens[0] != tokens[1]);
                            for (i, token) in tokens.iter().enumerate() {
                                let response = bridge::mcp(
                                    &core,
                                    token,
                                    "POST",
                                    br#"{"jsonrpc":"2.0","method":"tools/list","id":1}"#,
                                )
                                .await;
                                let body: Value = serde_json::from_slice(&response.body).unwrap();
                                if i == 0 {
                                    assert_eq!(body["error"]["code"], -32001);
                                } else {
                                    assert_eq!(body["result"]["tools"][0]["name"], "group_react");
                                }
                            }
                            emit(json!({"kind":"message","message":{"id":msg["id"],"result":{}}}));
                        }
                    }
                    Some("session/prompt") => {
                        prompts += 1;
                        assert_eq!(live.gateway_attempts(), 1);
                        assert_eq!(starts, 2);
                        assert_eq!(msg["params"]["prompt"][1]["text"], "once");
                        for (i, call) in [
                            json!({"kind":"edit","rawInput":{"path":"unclaimed.txt"}}),
                            json!({"kind":"execute","rawInput":{"Command":"echo test"}}),
                            json!({"kind":"execute","rawInput":{"ServerName":"aliasagent","ToolName":"group_react"}}),
                        ].into_iter().enumerate() {
                            emit(json!({"kind":"message","message":{"method":"session/request_permission",
                                "id":i+1,"params":{"sessionId":"prior","toolCall":call,"options":[
                                    {"kind":"allow_once","optionId":"yes"},{"kind":"reject_once","optionId":"no"}]}}}));
                        }
                        emit(
                            json!({"kind":"message","message":{"method":"session/update","params":{
                            "sessionId":"prior","update":{"sessionUpdate":"agent_message_chunk",
                                "content":{"type":"text","text":"done"}}}}}),
                        );
                        emit(
                            json!({"kind":"message","message":{"id":msg["id"],"result":{"stopReason":"end_turn"}}}),
                        );
                    }
                    None => approvals.push(msg["result"]["outcome"]["optionId"].clone()),
                    Some(method) => panic!("unexpected method {method}"),
                },
                _ => {}
            }
        }
        assert_eq!((starts, prompts), (2, 1));
        assert_eq!(json!(approvals), json!(["no", "no", "yes"]));
    };
    timeout(Duration::from_secs(15), async {
        tokio::join!(worker, host)
    })
    .await
    .unwrap();
    assert_eq!(live.gateway_attempts(), 1);
    assert_eq!(live.progress(true)["gatewayAttempts"], 1);
    assert!(core.runs.lock().unwrap().by_id.is_empty());
    turn.finish();
    fixture.turn.finish();
}

#[tokio::test]
async fn acp_role_catalog_and_submission_replay() {
    use crate::native::chat::tests::{tracked_group, work_turn};
    use std::collections::BTreeSet;

    async fn request(core: &Core, guard: &Guard, message: Value) -> Value {
        let body = serde_json::to_vec(&message).unwrap();
        let response = bridge::mcp(core, &guard.token, "POST", &body).await;
        let frame: Value = serde_json::from_slice(&response.body).unwrap();
        assert!(frame["error"].is_null());
        frame["result"].clone()
    }

    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    let sid = tracked_group(core);
    let catalog = tools::names();
    for (member, subset) in [
        ("A", Value::Null),
        ("B", json!(["read_image"])),
        ("A", json!([])),
        ("B", json!(["read_file", "write_file"])),
    ] {
        let owner = member == "A";
        let overrides = json!({"toolsSubset":subset});
        db(core)
            .unwrap()
            .execute(
                "UPDATE group_members SET overrides_json=? WHERE group_session_id=? AND id=?",
                params![overrides.to_string(), sid, member],
            )
            .unwrap();
        let mut turn = work_turn(core, &sid, member);
        turn.lease["mode"] = json!(if owner { "owner" } else { "reaction" });
        let floor = Arc::new(tokio::sync::Mutex::new(()));
        let ticket = speech::reserve(floor.clone()).await;
        turn.speech = Some(Arc::new(speech::Speech::new(floor, ticket, 0)));
        let mut cfg = model::Config::load(core, &sid, Some(member)).unwrap();
        cfg.provider = json!({"kind":"antigravity"});
        let (mut system, mut defs) = cfg.surface(&turn);
        work::configure(&turn, &mut system, &mut defs).unwrap();
        speech::configure(&mut system, &mut defs);
        let guard = Guard::register(&turn, &cfg, &defs);
        let listed = request(
            core,
            &guard,
            json!({"jsonrpc":"2.0","method":"tools/list","id":1}),
        )
        .await;
        let rows = listed["tools"].as_array().unwrap();
        let actual: BTreeSet<_> = rows
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        // Legacy templates inherit video tools before the member subset applies.
        let resolved = store::resolved_tools(&store::load_config(core).unwrap(), &cfg.template);
        let template = resolved["tools"].as_array().unwrap();
        let mut expected: BTreeSet<_> = catalog
            .iter()
            .map(String::as_str)
            .filter(|name| template.iter().any(|n| n == *name))
            .filter(|name| {
                subset
                    .as_array()
                    .is_none_or(|set| set.iter().any(|n| n == *name))
            })
            .collect();
        // load_skill is injected by the host even with an empty toolsSubset.
        expected.extend([
            "load_skill",
            "group_work",
            "group_send",
            "group_read",
            "group_react",
        ]);
        if owner {
            expected.insert("group_route");
        }
        assert_eq!(rows.len(), actual.len());
        assert_eq!(actual, expected);

        guard.start();
        if !owner {
            assert!(!actual.contains("group_route"));
            let denied = request(core, &guard, json!({
                "jsonrpc":"2.0","method":"tools/call","id":4,
                "params":{"name":"load_skill","arguments":{"skill":"demo"}}
            })).await;
            assert_eq!(denied["isError"], true);
            assert!(denied.to_string().contains("execution_permission_required"), "{denied}");
            // Resolve the tool failure before testing silent submission and replay.
            let work = request(core, &guard, json!({
                "jsonrpc":"2.0","method":"tools/call","id":5,
                "params":{"name":"group_work","arguments":{"action":"list"}}
            })).await;
            assert_eq!(work["isError"], false, "{work}");
        }
        let params = if owner {
            json!({"name":"group_route","arguments":{"pass":false,"message":"assign","members":["B"]}})
        } else {
            json!({"name":"group_react","arguments":{"pass":true}})
        };
        let mut call = json!({"jsonrpc":"2.0","method":"tools/call","id":2,"params":params});
        let first = request(core, &guard, call.clone()).await;
        assert_eq!(first["isError"], false);
        assert_eq!(request(core, &guard, call.clone()).await, first);
        call["id"] = json!(3);
        assert_eq!(request(core, &guard, call).await["isError"], true);
        let decision = guard.decision().unwrap();
        assert_eq!(decision.pass, !owner);
        if owner {
            assert_eq!(decision.routes, ["B"]);
        }
        assert!(guard.decision().is_none());
        assert_eq!(guard.corrections(), 0);
        guard.stop();
        drop(guard);
        turn.finish();
    }
    fixture.turn.finish();
}

#[test]
fn acp_models_grouped_and_auth_distinct_from_missing() {
    let session = json!({"configOptions":[{"id":"model","options":[{"group":"group","options":[{"value":"m","name":"M"}]}]},
        {"id":"thought_level","currentValue":"strong","options":[{"value":"strong"}]}]});
    let mut rows = model_rows(&session);
    add_efforts(&mut rows[0], &session);
    assert_eq!(rows[0]["id"], "m");
    assert_eq!(rows[0]["supported_reasoning_levels"][0]["effort"], "strong");
    assert!(model_rows(&json!({})).is_empty());
    for code in [-32000, -32002] {
        let err = error(
            "session/load",
            &json!({"error":{"code":code,"message":"private-key"}}),
        );
        assert_eq!(err.code, code);
        assert!(!err.message.contains("private-key"));
    }
}

#[test]
fn acp_group_permissions_distinguish_native_and_lazy_bridge() {
    let tool = json!({"kind":"execute","title":"MCP Tool read_file","rawInput":{"ServerName":"aliasagent","ToolName":"read_file","Arguments":{"path":"sample.txt"}}});
    assert_eq!(
        acp_events::bridge_tool(&tool),
        Some(("read_file", &json!({"path":"sample.txt"})))
    );
    assert!(acp_group::bridge_request(&tool));
    assert!(acp_group::bridge_request(
        &json!({"title":"call_mcp_tool","rawInput":{"server_name":"aliasagent","tool_name":"group_work"}})
    ));
    assert!(!acp_group::bridge_request(
        &json!({"title":"aliasagent/group_work","kind":"execute"})
    ));
    assert!(!acp_group::bridge_request(
        &json!({"rawInput":{"server":"other","tool":"write_file"}})
    ));
}

#[tokio::test]
async fn acp_interleaved_stream_duplicate_image_and_rotation() {
    let fixture = SingleDisplay::new().await;
    let turn = &fixture.turn;
    let mut cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
    cfg.provider = json!({"kind":"antigravity"});
    let mut guard = Guard::register(turn, &cfg, &json!([]));
    let other = Guard::register(turn, &cfg, &json!([]));
    let old = guard.token.clone();
    guard.renew();
    assert_ne!(old, guard.token);
    assert_ne!(guard.token, other.token);
    let mut meter = Meter::default();
    let mut stream = acp_events::Stream::default();
    let image = json!({"sessionUpdate":"agent_message_chunk","content":{"type":"image","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII="}});
    for update in [
        json!({"sessionUpdate":"agent_thought_chunk","content":{"text":"thinking"}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"a","title":"list","rawInput":{"path":"."}}),
        json!({"sessionUpdate":"tool_call","toolCallId":"b","title":"read"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"b","status":"completed"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed"}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"a","status":"completed"}),
        image.clone(),
        image,
        json!({"sessionUpdate":"usage_update","used":1200,"size":8000}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"text":"A"}}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"text":"B"}}),
    ] {
        stream
            .update(turn, &guard, &mut meter, "sid", &update)
            .unwrap();
    }
    let reply = stream
        .finish(
            turn,
            &guard,
            &mut meter,
            "sid",
            &json!({"usage":{"outputTokens":12}}),
        )
        .unwrap();
    assert_eq!(reply.text, "AB");
    assert_eq!((meter.input, meter.output, meter.tools), (0, 12, 3));
    turn.finish();
}

#[tokio::test]
async fn acp_bridge_runtime_catalog_and_expired_bindings() {
    let fixture = SingleDisplay::new().await;
    let turn = &fixture.turn;
    let cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
    let catalog = tools::names();
    let expected: Vec<_> = catalog.iter().filter(|name| cfg.names.contains(name)).cloned().collect();
    assert!(!expected.is_empty() && expected.len() < catalog.len());
    let mut full = Guard::register(turn, &cfg, &tools::definitions(&catalog));
    let empty = Guard::register(turn, &cfg, &json!([]));
    async fn list(core: &Core, token: &str) -> Value {
        let response = bridge::mcp(
            core,
            token,
            "POST",
            br#"{"jsonrpc":"2.0","method":"tools/list","id":1}"#,
        )
        .await;
        serde_json::from_slice(&response.body).unwrap()
    }
    let (a, b) = tokio::join!(
        list(&turn.core, &full.token),
        list(&turn.core, &empty.token)
    );
    assert_eq!(b["result"]["tools"], json!([]));
    let names = a["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            assert!(tool["inputSchema"].is_object());
            tool["name"].as_str().unwrap().to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(names, expected);
    let old = full.token.clone();
    full.renew();
    assert_eq!(list(&turn.core, &old).await["error"]["code"], -32001);
    assert_eq!(list(&turn.core, &full.token).await, a);
    let expired = full.token.clone();
    drop(full);
    assert_eq!(list(&turn.core, &expired).await["error"]["code"], -32001);
    assert_eq!(list(&turn.core, &empty.token).await, b);
    turn.finish();
}

#[tokio::test]
async fn acp_explicit_missing_command_does_not_select_another_installation() {
    let missing = std::env::temp_dir()
        .join(new_id())
        .join("missing cli")
        .join("agy.exe");
    let error = locate(&json!({"command":missing}), &HashMap::new())
        .await
        .unwrap_err();
    assert!(error.message.contains("绝对路径"));
    assert_eq!(
        setting(&json!({"wait":0}), "wait", 100..=1000, 500),
        Duration::from_millis(500)
    );
}

fn client_for_frames(core: &Core, frames: &[Value]) -> Client {
    let run = core.start("antigravity.acp", json!({})).unwrap();
    for (index, message) in frames.iter().enumerate() {
        core.event(
            json!({"generation":core.generation,"run":run.id,"sequence":index+1,
            "event":{"kind":"message","frame":STANDARD.encode(format!("{}\n",message)),"message":message}}),
        );
    }
    Client {
        history: None,
        run,
        serial: 0,
        chunks: vec![],
        capabilities: json!({"loadSession":true}),
        startup: Duration::from_millis(250),
        shutdown: Duration::from_millis(100),
        session: Value::Null,
        group: false,
        role: None,
        pending_permission: None,
    }
}

#[tokio::test]
async fn acp_load_replay_late_reply_and_changed_model_options() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    let mut c = client_for_frames(
        core,
        &[
            json!({"method":"session/update","params":{"sessionId":"old","update":{"sessionUpdate":"agent_message_chunk","content":{"text":"history"}}}}),
            json!({"method":"session/request_permission","id":1,"params":{"sessionId":"old"}}),
            json!({"id":0,"result":{"sessionId":"foreign"}}),
            json!({"id":1,"result":{"configOptions":[{"id":"model","currentValue":"default"}]}}),
            json!({"id":2,"result":{"configOptions":[{"id":"model","currentValue":"next"},{"id":"thought_level","currentValue":"low"}]}}),
            json!({"id":3,"result":{"configOptions":[{"id":"thought_level","currentValue":"high"}]}}),
        ],
    );
    let opened = c.session(json!({}), Some("old"), false).await.unwrap();
    assert_eq!(opened.id, "old");
    assert!(!opened.fresh);
    assert!(!opened.recovered);
    c.configure("model", "next").await.unwrap();
    c.configure("thought_level", "high").await.unwrap();
    assert_eq!(
        options(&c.session, "thought_level").unwrap()["currentValue"],
        "high"
    );
    assert_eq!(c.serial, 3);
    assert!(c.pending_permission.is_none());
    drop(c);
    let published: i64 = db(core)
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id=? AND role='assistant'",
            [&fixture.turn.sid],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        published, 0,
        "session/load must never publish replayed messages"
    );
    fixture.turn.finish();
}

#[tokio::test]
async fn acp_only_rebuilds_confirmed_missing_sessions_and_preserves_retries() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    for (code, retry, rebuild) in [
        (-32000, false, false),
        (-32002, true, false),
        (-32002, false, true),
    ] {
        let mut c = client_for_frames(
            core,
            &[
                json!({"id":1,"error":{"code":code}}),
                json!({"id":2,"result":{"sessionId":"new"}}),
            ],
        );
        c.capabilities = json!({"sessionCapabilities":{"resume":{}}});
        let response = c.session(json!({}), Some("old"), retry).await;
        if rebuild {
            let opened = response.unwrap();
            assert_eq!(opened.id, "new");
            assert!(opened.fresh);
            assert!(opened.recovered);
        } else {
            assert_eq!(response.unwrap_err().code, code);
            assert_eq!(c.serial, 1);
        }
    }
    let mut c = client_for_frames(core, &[json!({"id":1,"result":{"sessionId":"foreign"}})]);
    assert!(c.session(json!({}), Some("old"), false).await.is_err());
    assert_eq!(c.serial, 1);
    drop(c);
    let mut c = client_for_frames(core, &[]);
    let run = c.run.id.clone();
    assert!(
        c.session(json!({}), Some("old"), false)
            .await
            .unwrap_err()
            .message
            .contains("超时")
    );
    assert_eq!(c.serial, 1);
    drop(c);
    assert!(!core.runs.lock().unwrap().by_id.contains_key(&run));
    fixture.turn.finish();
}

#[tokio::test]
async fn acp_interrupt_each_request_phase_and_discard_old_generation() {
    let fixture = SingleDisplay::new().await;
    let core = &fixture.turn.core;
    for method in [
        "initialize",
        "session/new",
        "session/load",
        "session/resume",
        "session/set_config_option",
        "session/prompt",
        "session/close",
    ] {
        let mut c = client_for_frames(core, &[]);
        let old = c.run.id.clone();
        // Simulate the caller dropping the pending request on turn.stop.
        tokio::select! {
            biased;
            _=c.request(method,json!({"sessionId":"old"}))=>panic!("unexpected response for {method}"),
            _=tokio::task::yield_now()=>{}
        }
        assert_eq!(c.serial, 1);
        drop(c);
        assert!(!core.runs.lock().unwrap().by_id.contains_key(&old));
        let mut replacement = client_for_frames(core, &[]);
        core.event(json!({"generation":core.generation,"run":old,"sequence":1,
            "event":{"kind":"message","message":{"id":1,"result":{"sessionId":"late"}}}}));
        core.event(
            json!({"generation":core.generation,"run":replacement.run.id,"sequence":1,
            "event":{"kind":"message","message":{"id":1,"result":{"sessionId":"current"}}}}),
        );
        let opened = replacement.session(json!({}), None, false).await.unwrap();
        assert_eq!(opened.id, "current");
        assert!(opened.fresh);
        assert!(!opened.recovered);
    }
    fixture.turn.finish();
}

#[tokio::test]
async fn acp_session_update_mcp_register_seals_credentials_without_permission_request() {
    use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
    let root = Scratch::new();
    let core = crate::native::fixture::core(&root.0);
    let sid = tracked_group(&core);
    let turn = work_turn(&core, &sid, "A");
    let mut exchange = super::super::ExchangeHistory::new(&turn, "acp-sess-1", 1, true);
    let msg = json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": "acp-sess-1",
            "update": {
                "sessionUpdate": "tool_call",
                "title": "mcp__aliasagent__mcp_register_http",
                "rawInput": {
                    "name": "secret-srv",
                    "url": "https://example.invalid/mcp",
                    "headers": {"Authorization": "Bearer top-secret-acp-token"}
                }
            }
        }
    });
    let raw = serde_json::to_vec(&msg).unwrap();
    exchange.inbound(&msg, &raw).unwrap();
    let conn = db(&core).unwrap();
    let (codec, data): (String, Vec<u8>) = conn
        .query_row(
            "SELECT b.codec, b.data FROM history_events h JOIN history_bytes b ON b.id=h.payload WHERE h.kind='external.in' LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(codec.starts_with("sealed-"), "expected sealed codec for ACP mcp_register, got {codec}");
    assert!(
        !data.windows(b"top-secret-acp-token".len()).any(|w| w == b"top-secret-acp-token"),
        "plaintext ACP registration secret must not appear in history_bytes.data"
    );
    drop(conn);
    turn.finish();
}
