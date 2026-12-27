#[path = "route_contract.rs"]
mod route_contract;
use super::*;
use std::path::PathBuf;

fn args(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

#[tokio::test(start_paused = true)]
async fn provider_probe_waits_for_supervised_catalog_without_reissuing() {
    use tokio_tungstenite::tungstenite::protocol::Role;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (client, peer) = tokio::join!(
        TcpStream::connect(listener.local_addr().unwrap()),
        listener.accept()
    );
    let mut client = Socket::from_raw_socket(MaybeTlsStream::Plain(client.unwrap()), Role::Client, None).await;
    let mut peer = WebSocketStream::from_raw_socket(peer.unwrap().0, Role::Server, None).await;
    let params = json!({"name":"catalog"});
    let serve = async {
        let frame = peer.next().await.unwrap().unwrap();
        let req: Value = serde_json::from_slice(&frame.into_data()).unwrap();
        assert_eq!(req["method"], "provider.probe");
        tokio::time::advance(Duration::from_secs(301)).await;
        peer.send(Message::Text(json!({"jsonrpc":"2.0","id":req["id"],"result":{"ok":true}})
            .to_string().into())).await.unwrap();
    };
    let (result, ()) = tokio::join!(request(&mut client, 2, "provider.probe", &params), serve);
    assert_eq!(result.unwrap()["ok"], true);
}

#[test]
fn workspace_editor_catalog() {
    let catalog = methods();
    let show = catalog.iter().find(|m|m["method"]=="workspace.show").unwrap();
    let inspect = catalog.iter().find(|m|m["method"]=="workspace.inspect").unwrap();
    for target in ["templateEditor","groupCreate","groupInvite","groupComposer"] {
        assert!(show["parameters"]["focus"].as_str().unwrap().contains(target));
        assert!(inspect["parameters"]["target"].as_str().unwrap().contains(target));
    }
    assert!(catalog.iter().all(|m| m["method"] != "workspace.report" && m["method"] != "workspace.attach"));
}

#[test]
fn group_create_does_not_silently_downgrade_on_legacy_core() {
    let legacy = json!({});
    let current = json!({"atomicGroupCreate": true});
    let owner = json!({"name":"甲","templateName":"general"});
    let mut params = json!({"owner":owner});
    assert!(check_creation_capability("group.create", &params, &legacy).is_ok());
    params["clientRequestId"] = json!("request-1");
    assert!(check_creation_capability("group.create", &params, &legacy).is_err());
    params["members"] = json!([{"name":"乙","templateName":"general"}]);
    assert!(check_creation_capability("group.create", &params, &current).is_ok());
    assert!(check_creation_capability("group.list", &params, &legacy).is_ok());
    let batch = json!({"owner":owner,"members":params["members"]});
    assert!(check_creation_capability("group.create", &batch, &legacy).is_err());
}

#[test]
fn offline_discovery_matches_the_frozen_public_contract() {
    let catalog = methods();
    // Independent v1 wire contract frozen before retiring the previous runtime.
    let mut expected = include_str!("../../../tests/fixtures/public_methods_v1.txt")
        .lines()
        .collect::<Vec<_>>();
    let actual = catalog
        .iter()
        .map(|e| e["method"].as_str().unwrap())
        .collect::<Vec<_>>();
    let extensions: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/public_extensions_v1.json"
    )).unwrap();
    for row in &extensions {
        let anchor = row["anchor"].as_str().unwrap();
        let index = expected.iter().position(|m| *m == anchor).unwrap()
            + usize::from(row["after"].as_bool().unwrap());
        expected.splice(index..index, row["methods"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()));
    }
    #[cfg(feature = "mobile-fixture")]
    expected.push("workspace.paired");
    assert_eq!(expected.iter().collect::<std::collections::HashSet<_>>().len(), expected.len());
    assert_eq!(actual, expected);
    // Parameter names and required sets frozen from the v1 revision ceacc43.
    let v1: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/public_parameters_v1.json"
    )).unwrap();
    for name in include_str!("../../../tests/fixtures/public_methods_v1.txt").lines() {
        let entry = catalog.iter().find(|entry| entry["method"] == name).unwrap();
        assert_eq!(entry["required"], v1[name]["required"], "{name}");
        for key in v1[name]["parameters"].as_array().unwrap() {
            assert!(entry["parameters"].get(key.as_str().unwrap()).is_some(), "{name} lost {key}");
        }
    }
    for entry in &catalog {
        assert!(entry["parameters"].is_object());
        assert!(entry["paramsExample"].is_object());
        assert!(entry["conditions"].is_array());
        assert!(entry["required"].is_array());
        assert!(entry.get("resultExample").is_some());
    }
    assert!(usage().contains("task wait"));
}

#[test]
fn profile_and_json_are_validated_before_connecting() {
    for invalid in [
        "--profile daily --profile test",
        "--profile production",
        "--port -1",
        "--port 65536",
        "--port",
        "--lock file",
        "--data-root path",
        "--web-root web",
    ] {
        assert!(matches!(
            profile::Options::parse(&args(invalid)),
            Err(Error::Input(_))
        ));
    }
    assert_eq!(stdin_object(b" \n").unwrap(), json!({}));
    assert_eq!(
        stdin_object("\u{feff}{\"text\":\"测试 😀\"}".as_bytes()).unwrap()["text"],
        "测试 😀"
    );
    for bad in [b"[]".as_slice(), b"null", b"{", b"\xff"] {
        assert!(matches!(stdin_object(bad), Err(Error::Input(_))));
    }
}

#[test]
fn matching_service_profile_protocol_and_root_are_all_required() {
    let root = std::env::temp_dir().join("aliasagent-test-示例");
    let endpoint = Endpoint {
        profile: "test".into(),
        port: 10002,
        root: Some(root.clone()),
    };
    let identity = json!({"ok":true,"protocolVersion":1,"service":"alias-agent-headless-core",
        "profile":"test","dataRoot":root});
    endpoint.verify(&identity).unwrap();
    for (key, bad) in [
        ("ok", json!(false)),
        ("profile", json!("dev")),
        ("service", json!("other")),
        ("protocolVersion", json!(2)),
        ("dataRoot", json!(PathBuf::from("elsewhere"))),
    ] {
        let mut reply = identity.clone();
        reply[key] = bad;
        assert!(matches!(endpoint.verify(&reply), Err(Error::Connection(_))));
    }
}

#[test]
fn responses_distinguish_events_null_results_wrong_id_and_missing_methods() {
    let method = "group.task.get";
    assert!(
        response(2, method, r#"{"jsonrpc":"2.0","method":"event"}"#)
            .unwrap()
            .is_none()
    );
    assert!(
        response(2, method, r#"{"jsonrpc":"2.0","id":1,"result":{}}"#)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        response(2, method, r#"{"jsonrpc":"2.0","id":2,"result":null}"#).unwrap(),
        Some(Value::Null)
    );
    assert!(matches!(
        response(2, method, r#"{"jsonrpc":"2.0","id":2}"#),
        Err(Error::Connection(_))
    ));
    let reply = r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32601}}"#;
    let Err(Error::Method(error)) = response(2, method, reply) else {
        panic!()
    };
    assert_eq!(error["method"], method);
    assert!(error["hint"].is_string());
}

#[test]
fn task_syntax_and_all_receipt_states() {
    let query = task(&args("wait --group G --send-id K --timeout 17")).unwrap();
    assert_eq!(query.params, json!({"groupId":"G","clientSendId":"K"}));
    assert_eq!(query.wait, Some(Duration::from_secs(17)));
    assert!(
        task(&args("status --send-id K --group G"))
            .unwrap()
            .wait
            .is_none()
    );
    for invalid in [
        "wait --group G",
        "wait --group G --group G --send-id K",
        "status --group G --send-id K --timeout 1",
        "wait --group G --send-id K --timeout 0",
        "wait --group G --send-id K --timeout 99999999999999999",
    ] {
        assert!(matches!(task(&args(invalid)), Err(Error::Input(_))));
    }
    for status in ["unknown", "accepted", "running"] {
        assert_eq!(task_exit(&json!({"status":status})).unwrap(), None);
    }
    for status in [
        "failed",
        "superseded",
        "cancelled",
        "interrupted",
        "indeterminate",
    ] {
        assert_eq!(task_exit(&json!({"status":status})).unwrap(), Some(6));
    }
    assert_eq!(task_exit(&json!({"status":"completed"})).unwrap(), Some(0));
    assert!(matches!(
        task_exit(&json!({"status":"other"})),
        Err(Error::Method(_))
    ));
}

#[test]
fn dev_group_parsing_composition_and_defaults() {
    let open = dev_group::parse_open_args(&args(
        "--title 代码群 --workspace E:/Proj --owner 群主:general --member 编码:general --member 审查:general --caller-id caller-1 --client-request-id req-open-1",
    ))
    .unwrap();
    assert_eq!(open.title, "代码群");
    assert_eq!(open.workspace.as_deref(), Some("E:/Proj"));
    assert_eq!(open.owner.name, "群主");
    assert_eq!(open.owner.template_name, "general");
    assert_eq!(open.members.len(), 2);
    assert_eq!(open.caller_id.as_deref(), Some("caller-1"));
    assert_eq!(open.client_request_id, "req-open-1");

    let create_params = dev_group::build_create_params(&open);
    assert_eq!(create_params["clientRequestId"], "req-open-1");
    assert_eq!(create_params["owner"]["name"], "群主");
    assert_eq!(create_params["members"].as_array().unwrap().len(), 2);
    // Capability guard enforces atomicGroupCreate on legacy core
    assert!(check_creation_capability("group.create", &create_params, &json!({})).is_err());
    assert!(
        check_creation_capability("group.create", &create_params, &json!({"atomicGroupCreate": true}))
            .is_ok()
    );

    let grant_params = dev_group::build_grant_params("g-1", "caller-1");
    assert_eq!(
        grant_params,
        json!({"groupId": "g-1", "callerId": "caller-1", "read": true, "send": true, "delegate": true})
    );

    // Default wait timeout matches task wait 60s = 60000 ms
    let wait_default = dev_group::parse_delegate_wait_args(&args(
        "--group g-1 --text 请实现功能 --caller-id caller-1",
    ))
    .unwrap();
    assert_eq!(wait_default.timeout_ms, 60_000);
    assert!(!wait_default.client_request_id.is_empty());

    let wait_custom = dev_group::parse_delegate_wait_args(&args(
        "--group g-1 --text 复核 --request-id k-1 --timeout-ms 15000 --caller-id caller-1",
    ))
    .unwrap();
    assert_eq!(wait_custom.timeout_ms, 15_000);
    assert_eq!(wait_custom.client_request_id, "k-1");

    let summary = dev_group::parse_summary_args(&args(
        "--group g-1 --request-id req-9 --limit 10",
    ))
    .unwrap();
    assert_eq!(summary.group, "g-1");
    assert_eq!(summary.request_id.as_deref(), Some("req-9"));
    assert_eq!(summary.limit, 10);

    for bad in [
        "--title 缺owner",
        "--title 坏格式 --owner 无冒号",
        "--title 重名 --owner a:b --owner c:d",
    ] {
        assert!(matches!(dev_group::parse_open_args(&args(bad)), Err(Error::Input(_))));
    }
    assert!(matches!(
        dev_group::parse_delegate_wait_args(&args("--group g-1 --text hi --timeout-ms 0")),
        Err(Error::Input(_))
    ));
    assert!(usage().contains("dev-group open"));
    assert!(usage().contains("mcp-server [--participant-only]"));
}

fn input_error(err: Error) -> String {
    match err {
        Error::Input(message) => message,
        other => panic!("期望输入错误，实际为 {other:?}"),
    }
}

fn template_listing() -> Value {
    json!({
        "rolePresets": [
            {
                "name": "dev-owner",
                "label": "开发群主（统筹与验收）",
                "systemPrompt": "你是开发群主",
                "tools": ["read_file", "list_dir", "glob_file", "run_command"]
            },
            {
                "name": "dev-coder",
                "label": "开发编码员（实现与自测）",
                "systemPrompt": "你是开发编码员",
                "tools": ["read_file", "write_file", "edit_file", "run_command"]
            },
            {
                "name": "dev-reviewer",
                "label": "代码审查员（只读核查）",
                "systemPrompt": "你是代码审查员",
                "tools": ["read_file", "list_dir", "glob_file", "run_command"]
            }
        ],
        "templates": [
            {
                "name": "general",
                "tools": ["read_file", "write_file", "edit_file", "list_dir", "glob_file", "run_command"]
            },
            { "name": "readonly", "tools": ["read_file", "list_dir"] },
            { "name": "restricted", "tools": ["other_tool"] }
        ]
    })
}

#[test]
fn dev_group_member_spec_accepts_optional_role_preset_only() {
    // 2 段：向后兼容，与旧调用完全一致。
    let two = dev_group::parse_open_args(&args(
        "--title 代码群 --owner 群主:general --member 编码:general --client-request-id req-1",
    ))
    .unwrap();
    assert_eq!(two.owner.role_preset, None);
    assert!(two.members.iter().all(|m| m.role_preset.is_none()));
    let params = dev_group::build_create_params(&two);
    assert!(params["owner"].get("overrides").is_none());
    assert!(params["members"][0].get("overrides").is_none());

    // 3 段：第三段为角色预设（可只给部分成员）。
    let three = dev_group::parse_open_args(&args(
        "--title 代码群 --owner 群主:general:dev-owner --member 编码:general:dev-coder --member 审查:general:dev-reviewer --member 观察者:general",
    ))
    .unwrap();
    assert_eq!(three.owner.role_preset.as_deref(), Some("dev-owner"));
    assert_eq!(three.members[0].role_preset.as_deref(), Some("dev-coder"));
    assert_eq!(three.members[1].role_preset.as_deref(), Some("dev-reviewer"));
    assert_eq!(three.members[2].role_preset, None);

    // 少段、超段、任一空段均报错，错误文案带完整语法。
    for bad in [
        "--title t --owner 无冒号",
        "--title t --owner a:b:c:d",
        "--title t --owner a:b:",
        "--title t --owner :general",
        "--title t --owner a::dev-coder",
        "--title t --owner a:b:c --member 单段",
        "--title t --owner a:b:c --member x:y:",
        "--title 缺owner",
    ] {
        let message = input_error(dev_group::parse_open_args(&args(bad)).unwrap_err());
        assert!(
            message.contains("<名称>:<模板>[:<角色预设>]"),
            "{bad} 的错误文案缺少格式提示：{message}"
        );
    }
}

#[test]
fn dev_group_preset_resolution_rejects_unknown_and_narrows_only() {
    let listing = template_listing();

    // 未知预设：在建群前拦截，错误列出可用预设名。
    let unknown = input_error(
        dev_group::resolve_preset_overrides(&listing, "general", "not-a-preset").unwrap_err(),
    );
    for preset in ["dev-owner", "dev-coder", "dev-reviewer"] {
        assert!(unknown.contains(preset), "错误文案应列出 {preset}：{unknown}");
    }

    // 缺失模板：在建群前拦截。
    let missing = input_error(
        dev_group::resolve_preset_overrides(&listing, "missing", "dev-owner").unwrap_err(),
    );
    assert!(missing.contains("missing"), "{missing}");

    // 全交集：toolsSubset 保持预设顺序且附带角色提示词。
    let full = dev_group::resolve_preset_overrides(&listing, "general", "dev-coder").unwrap();
    assert_eq!(
        full.tools_subset,
        vec!["read_file", "write_file", "edit_file", "run_command"]
    );
    assert!(full.omitted_tools.is_empty());
    assert_eq!(
        full.overrides,
        json!({
            "toolsSubset": ["read_file", "write_file", "edit_file", "run_command"],
            "systemPromptAppend": "你是开发编码员",
        })
    );

    // 部分交集：只收紧不越权，未命中项进 omittedTools。
    let partial = dev_group::resolve_preset_overrides(&listing, "readonly", "dev-reviewer").unwrap();
    assert_eq!(partial.tools_subset, vec!["read_file", "list_dir"]);
    assert_eq!(partial.omitted_tools, vec!["glob_file", "run_command"]);
    assert_eq!(
        partial.overrides["toolsSubset"],
        json!(["read_file", "list_dir"])
    );
    assert_eq!(partial.overrides["systemPromptAppend"], "你是代码审查员");

    // 空交集：仍如实写入 toolsSubset: []，并在 omittedTools 中列全部预设工具。
    let empty = dev_group::resolve_preset_overrides(&listing, "restricted", "dev-owner").unwrap();
    assert!(empty.tools_subset.is_empty());
    assert_eq!(
        empty.omitted_tools,
        vec!["read_file", "list_dir", "glob_file", "run_command"]
    );
    assert_eq!(empty.overrides["toolsSubset"], json!([]));

    // 核心未提供 rolePresets、tools 缺失或非数组均报错，不静默产出空数组。
    let no_presets = json!({"templates": [{"name": "general", "tools": ["read_file"]}]});
    assert!(dev_group::resolve_preset_overrides(&no_presets, "general", "dev-owner").is_err());
    let empty_presets = json!({"rolePresets": [], "templates": [{"name": "general", "tools": ["read_file"]}]});
    assert!(dev_group::resolve_preset_overrides(&empty_presets, "general", "dev-owner").is_err());
    let preset_tools_not_array = json!({
        "rolePresets": [{"name": "dev-owner", "tools": "read_file"}],
        "templates": [{"name": "general", "tools": ["read_file"]}]
    });
    assert!(dev_group::resolve_preset_overrides(&preset_tools_not_array, "general", "dev-owner").is_err());
    let template_tools_missing = json!({
        "rolePresets": [{"name": "dev-owner", "tools": ["read_file"]}],
        "templates": [{"name": "general"}]
    });
    assert!(dev_group::resolve_preset_overrides(&template_tools_missing, "general", "dev-owner").is_err());
}

#[test]
fn dev_group_open_params_embed_overrides_and_order_applied_presets() {
    let listing = template_listing();
    let with_presets = dev_group::parse_open_args(&args(
        "--title 代码群 --owner 群主:general:dev-owner --member 编码:general:dev-coder --member 审查:general:dev-reviewer --member 观察者:general --client-request-id req-2",
    ))
    .unwrap();
    let applied = dev_group::resolve_open_presets(&with_presets, &listing).unwrap();
    // owner 优先，其余按 members 传入顺序，且仅含指定预设的成员。
    assert_eq!(applied.len(), 3);
    assert_eq!(
        applied.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
        vec!["群主", "编码", "审查"]
    );

    let params = dev_group::build_create_params_with_presets(&with_presets, &applied);
    assert_eq!(params["clientRequestId"], "req-2");
    assert_eq!(
        params["owner"]["overrides"],
        json!({
            "toolsSubset": ["read_file", "list_dir", "glob_file", "run_command"],
            "systemPromptAppend": "你是开发群主",
        })
    );
    assert_eq!(
        params["members"][0]["overrides"]["toolsSubset"],
        json!(["read_file", "write_file", "edit_file", "run_command"])
    );
    assert_eq!(
        params["members"][1]["overrides"]["toolsSubset"],
        json!(["read_file", "list_dir", "glob_file", "run_command"])
    );
    // 未指定预设的成员不输出 overrides。
    assert!(params["members"][2].get("overrides").is_none());

    let presets = applied
        .iter()
        .map(dev_group::AppliedPreset::to_json)
        .collect::<Vec<_>>();
    assert_eq!(presets[0]["rolePreset"], "dev-owner");
    assert_eq!(presets[1]["templateName"], "general");
    assert_eq!(presets[1]["omittedTools"], json!([]));
    for index in [0, 2] {
        let tools = presets[index]["toolsSubset"].as_array().unwrap();
        assert!(
            !tools.iter().any(|t| t == "write_file" || t == "edit_file"),
            "只读角色不应拿到 write_file/edit_file：{tools:?}"
        );
    }
    let coder = presets[1]["toolsSubset"].as_array().unwrap();
    assert!(coder.iter().any(|t| t == "write_file") && coder.iter().any(|t| t == "edit_file"));

    // 未指定任何预设时不产生 overrides（零额外 template.list 调用路径）。
    let plain = dev_group::parse_open_args(&args("--title 代码群 --owner 群主:general --member 编码:general")).unwrap();
    assert!(dev_group::resolve_open_presets(&plain, &listing).unwrap().is_empty());
    let plain_params = dev_group::build_create_params_with_presets(&plain, &[]);
    assert!(!plain_params.to_string().contains("overrides"));
    assert!(plain_params["owner"].get("overrides").is_none());
    assert!(plain_params["members"].as_array().unwrap().iter().all(|m| m.get("overrides").is_none()));

    // 部分成员指定预设：未指定者不产生 overrides，输出只包含指定者。
    let mixed = dev_group::parse_open_args(&args("--title 代码群 --owner 群主:general --member 审查:readonly:dev-reviewer")).unwrap();
    let mixed_applied = dev_group::resolve_open_presets(&mixed, &listing).unwrap();
    assert_eq!(mixed_applied.len(), 1);
    let mixed_params = dev_group::build_create_params_with_presets(&mixed, &mixed_applied);
    assert!(mixed_params["owner"].get("overrides").is_none());
    assert_eq!(
        mixed_params["members"][0]["overrides"],
        json!({
            "toolsSubset": ["read_file", "list_dir"],
            "systemPromptAppend": "你是代码审查员",
        })
    );
    assert_eq!(mixed_applied[0].omitted_tools, vec!["glob_file", "run_command"]);

    assert!(usage().contains("<名称>:<模板>[:<角色预设>]"));
    assert!(usage().contains("appliedPresets"));
}

#[tokio::test]
async fn mcp_server_handshake_and_participant_only_filtering() {
    let init = mcp_server::handle_rpc(
        None,
        false,
        &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}),
    )
    .await
    .unwrap();
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "aliasagent-cli");

    // Notification produces no reply
    assert!(
        mcp_server::handle_rpc(
            None,
            false,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .await
        .is_none()
    );

    // Default mode exposes exact 11 canonical tools
    let full = mcp_server::handle_rpc(
        None,
        false,
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    )
    .await
    .unwrap();
    let full_names: Vec<_> = full["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        full_names,
        vec![
            "aliasagent_dev_group_open",
            "aliasagent_dev_group_list",
            "aliasagent_dev_group_delegate_wait",
            "aliasagent_dev_group_wait",
            "aliasagent_dev_group_summary",
            "aliasagent_participant_whoami",
            "aliasagent_participant_read",
            "aliasagent_participant_post",
            "aliasagent_participant_delegate",
            "aliasagent_participant_receipt",
            "aliasagent_participant_events",
        ]
    );

    // --participant-only exposes strictly the 6 restricted participant tools
    let restricted = mcp_server::handle_rpc(
        None,
        true,
        &json!({"jsonrpc":"2.0","id":3,"method":"tools/list","params":{}}),
    )
    .await
    .unwrap();
    let restricted_names: Vec<_> = restricted["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        restricted_names,
        vec![
            "aliasagent_participant_whoami",
            "aliasagent_participant_read",
            "aliasagent_participant_post",
            "aliasagent_participant_delegate",
            "aliasagent_participant_receipt",
            "aliasagent_participant_events",
        ]
    );

    // Calling any dev_group tool under --participant-only is rejected with -32601
    for (idx, (tool, arguments)) in [
        (
            "aliasagent_dev_group_open",
            json!({"title":"x","owner":{"name":"a","templateName":"general"}}),
        ),
        ("aliasagent_dev_group_list", json!({})),
        (
            "aliasagent_dev_group_wait",
            json!({"groupId":"g1","clientRequestId":"r1"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let denied = mcp_server::handle_rpc(
            None,
            true,
            &json!({"jsonrpc":"2.0","id":4 + idx,"method":"tools/call","params":{"name":tool,"arguments":arguments}}),
        )
        .await
        .unwrap();
        assert_eq!(denied["error"]["code"], -32601, "expected -32601 for {tool}");
    }
}

#[test]
fn dev_group_list_and_wait_parsing_and_workspace_filtering() {
    let list_default = dev_group::parse_list_args(&[]).unwrap();
    assert_eq!(list_default.workspace, None);
    assert_eq!(list_default.limit, 20);

    let list_custom = dev_group::parse_list_args(&args("--workspace E:\\Projects\\AliasAgent\\ --limit 5")).unwrap();
    assert_eq!(list_custom.workspace.as_deref(), Some("E:\\Projects\\AliasAgent\\"));
    assert_eq!(list_custom.limit, 5);
    assert!(dev_group::parse_list_args(&args("--limit 0")).is_err());
    assert!(dev_group::parse_list_args(&args("--limit 201")).is_err());
    assert!(dev_group::parse_list_args(&args("--unknown x")).is_err());

    let wait_args = dev_group::parse_wait_args(&args(
        "--group g1 --request-id creq-1 --caller-id c1 --timeout-ms 12000",
    ))
    .unwrap();
    assert_eq!(wait_args.group, "g1");
    assert_eq!(wait_args.client_request_id, "creq-1");
    assert_eq!(wait_args.caller_id.as_deref(), Some("c1"));
    assert_eq!(wait_args.timeout_ms, 12000);
    assert!(dev_group::parse_wait_args(&args("--group g1")).is_err());
    assert!(dev_group::parse_wait_args(&args("--request-id creq-1")).is_err());
    assert!(dev_group::parse_wait_args(&args("--group g1 --request-id creq-1 --timeout-ms 0")).is_err());

    // Windows drive roots, repeated slashes, trailing slashes, case-insensitivity.
    assert_eq!(dev_group::normalize_workspace_path("E:\\"), "e:/");
    assert_eq!(dev_group::normalize_workspace_path("e://"), "e:/");
    assert_eq!(dev_group::normalize_workspace_path("E:"), "e:/");
    assert_eq!(
        dev_group::normalize_workspace_path("E:\\Projects\\\\AliasAgent\\"),
        dev_group::normalize_workspace_path("e:/projects/aliasagent")
    );

    let raw = json!({
        "groups": [
            {
                "id": "g-old",
                "title": "旧群",
                "workspace": "e:/projects/aliasagent/",
                "ownerMemberId": "m1",
                "updatedAt": 100,
                "members": [
                    {"id": "m1", "removedAt": null},
                    {"id": "m2", "removedAt": 50}
                ]
            },
            {
                "id": "g-new",
                "title": "新群",
                "workspace": "E:\\Projects\\AliasAgent",
                "ownerMemberId": "m3",
                "updatedAt": 300,
                "members": [
                    {"id": "m3", "removedAt": null},
                    {"id": "m4", "removedAt": null}
                ]
            },
            {
                "id": "g-null",
                "title": "无工作区",
                "workspace": null,
                "ownerMemberId": "m5",
                "updatedAt": 400,
                "members": [{"id": "m5"}]
            },
            {
                "id": "g-other",
                "title": "他处",
                "workspace": "D:\\Other",
                "ownerMemberId": "m6",
                "updatedAt": 500,
                "members": [{"id": "m6"}]
            }
        ]
    });
    let filtered = dev_group::filter_and_sort_groups(&raw, Some("E:\\Projects\\AliasAgent\\"), 1);
    assert_eq!(filtered["totalMatched"], 2);
    let rows = filtered["groups"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["groupId"], "g-new");
    assert_eq!(rows[0]["memberCount"], 2);

    let filtered_all = dev_group::filter_and_sort_groups(&raw, Some("e:/projects/aliasagent"), 10);
    assert_eq!(filtered_all["totalMatched"], 2);
    assert_eq!(filtered_all["groups"][1]["groupId"], "g-old");
    assert_eq!(filtered_all["groups"][1]["memberCount"], 1);
}

#[tokio::test]
async fn dev_group_wait_backfills_request_id_ignores_unrelated_results_and_avoids_spam() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    // 1) Multi-poll resume (initial_request_id = None):
    //    - First receipt has status=running & requestId=req-target
    //    - First events poll contains an unrelated historical result (req-old) -> must NOT finish early
    //    - Second events poll contains req-target result -> receipt returns completed -> read returns messages
    //    - Wait notice callback fires at most once across 2 polls
    let receipt_calls = Arc::new(AtomicUsize::new(0));
    let events_calls = Arc::new(AtomicUsize::new(0));
    let notices = Arc::new(AtomicUsize::new(0));
    let r_c = receipt_calls.clone();
    let e_c = events_calls.clone();
    let n_c = notices.clone();

    let (code, out) = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        "creq-target",
        None,
        5000,
        move || {
            n_c.fetch_add(1, Ordering::SeqCst);
        },
        move |action, input| {
            let r_c = r_c.clone();
            let e_c = e_c.clone();
            async move {
                match action {
                    "receipt" => {
                        let n = r_c.fetch_add(1, Ordering::SeqCst);
                        if n < 2 {
                            Ok(json!({
                                "status": "running",
                                "requestId": "req-target",
                                "clientSendId": "send-1"
                            }))
                        } else {
                            Ok(json!({
                                "status": "completed",
                                "requestId": "req-target",
                                "clientSendId": "send-1",
                                "delivery": {"publicSeqs": [12], "works": [{"id": "W1", "state": "done"}]}
                            }))
                        }
                    }
                    "events" => {
                        let n = e_c.fetch_add(1, Ordering::SeqCst);
                        if n == 0 {
                            Ok(json!({
                                "cursor": "c1",
                                "events": [{"event": "result", "requestId": "req-old", "status": "completed"}]
                            }))
                        } else {
                            Ok(json!({
                                "cursor": "c2",
                                "events": [{"event": "result", "requestId": "req-target", "status": "completed"}]
                            }))
                        }
                    }
                    "read" => {
                        assert_eq!(input["requestId"], "req-target");
                        Ok(json!({"messages": [{"seq": 12, "content": "ok"}]}))
                    }
                    other => panic!("unexpected action {other}"),
                }
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(code, 0);
    assert_eq!(notices.load(Ordering::SeqCst), 1);
    assert_eq!(events_calls.load(Ordering::SeqCst), 2);
    assert_eq!(out["requestId"], "req-target");
    assert_eq!(out["delivery"]["publicSeqs"], json!([12]));
    assert_eq!(out["messages"][0]["content"], "ok");

    // 2) Non-delegation `post` receipt (`status: "published"`, `requestId: null`) fails immediately with Error::Input
    let err = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        "creq-post",
        None,
        5000,
        || {},
        |action, _| async move {
            assert_eq!(action, "receipt");
            Ok(json!({"status": "published", "requestId": null}))
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::Input(_)));

    // 3) Matched failed event derives exit code 6 instead of forcing 0
    let (fail_code, _) = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        "creq-fail",
        Some("req-fail".into()),
        5000,
        || {},
        |action, _| async move {
            match action {
                "receipt" => Ok(json!({"status": "running", "requestId": "req-fail"})),
                "events" => Ok(json!({
                    "cursor": "c1",
                    "events": [{"event": "result", "requestId": "req-fail", "status": "failed"}]
                })),
                "read" => Ok(json!({"messages": []})),
                other => panic!("unexpected {other}"),
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(fail_code, 6);
}

#[tokio::test]
async fn mcp_server_validates_list_and_wait_numeric_arguments() {
    let ep = Endpoint {
        profile: "dev".into(),
        port: 1,
        root: None,
    };
    let bad_limit = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"aliasagent_dev_group_list","arguments":{"limit":0}}}),
    )
    .await
    .unwrap();
    assert_eq!(bad_limit["result"]["isError"], true);
    assert!(
        bad_limit["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("limit")
    );

    let bad_timeout = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"aliasagent_dev_group_wait","arguments":{"groupId":"g1","clientRequestId":"r1","timeoutMs":0}}}),
    )
    .await
    .unwrap();
    assert_eq!(bad_timeout["result"]["isError"], true);
    assert!(
        bad_timeout["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("timeoutMs")
    );
}

#[tokio::test]
async fn mcp_server_open_schema_exposes_role_preset_and_validates_it() {
    let full = mcp_server::handle_rpc(
        None,
        false,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}),
    )
    .await
    .unwrap();
    let tools = full["result"]["tools"].as_array().unwrap();
    let open = tools
        .iter()
        .find(|t| t["name"] == "aliasagent_dev_group_open")
        .unwrap();
    assert_eq!(
        open["inputSchema"]["properties"]["owner"]["properties"]["rolePreset"]["type"],
        "string"
    );
    assert_eq!(
        open["inputSchema"]["properties"]["members"]["items"]["properties"]["rolePreset"]["type"],
        "string"
    );
    // rolePreset 是可选的：必填集不变。
    assert_eq!(
        open["inputSchema"]["properties"]["owner"]["required"],
        json!(["name", "templateName"])
    );
    assert_eq!(
        open["inputSchema"]["properties"]["members"]["items"]["required"],
        json!(["name", "templateName"])
    );
    let description = open["description"].as_str().unwrap();
    for preset in ["dev-owner", "dev-coder", "dev-reviewer"] {
        assert!(description.contains(preset), "工具描述应点名 {preset}");
    }

    // 合法 rolePreset（含两端空白）被 trim 后接受。
    let accepted = mcp_server::parse_member_obj(
        &json!({"name":"代码审查员","templateName":"general","rolePreset":" dev-reviewer "}),
        "members[1]",
    )
    .unwrap();
    assert_eq!(accepted.role_preset.as_deref(), Some("dev-reviewer"));

    // 缺省或 null 均为 None（向后兼容）。
    for value in [
        json!({"name":"代码审查员","templateName":"general"}),
        json!({"name":"代码审查员","templateName":"general","rolePreset":null}),
    ] {
        let parsed = mcp_server::parse_member_obj(&value, "owner").unwrap();
        assert_eq!(parsed.role_preset, None);
        assert_eq!(parsed.name, "代码审查员");
        assert_eq!(parsed.template_name, "general");
    }

    // 空白字符串或非字符串均拒绝为输入错误。
    for bad in [
        json!({"name":"a","templateName":"general","rolePreset":""}),
        json!({"name":"a","templateName":"general","rolePreset":"   "}),
        json!({"name":"a","templateName":"general","rolePreset":7}),
        json!({"name":"a","templateName":"general","rolePreset":["dev-owner"]}),
        json!({"name":"a","templateName":"general","rolePreset":{"name":"dev-owner"}}),
        json!({"name":"a","templateName":"general","rolePreset":true}),
    ] {
        let message = input_error(mcp_server::parse_member_obj(&bad, "members[0]").unwrap_err());
        assert!(message.contains("members[0].rolePreset"), "{message}");
    }

    // --participant-only 严格只列 6 个受限工具，rolePreset 未泄漏管理工具。
    let restricted = mcp_server::tools_catalog(true);
    let names = restricted
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 6);
    assert!(names.iter().all(|n| n.starts_with("aliasagent_participant_")));
    assert!(!names.contains(&"aliasagent_dev_group_open"));
    assert!(!names.iter().any(|n| n.starts_with("aliasagent_dev_group_")));
    let listing = mcp_server::handle_rpc(
        None,
        true,
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    )
    .await
    .unwrap();
    assert_eq!(listing["result"]["tools"].as_array().unwrap().len(), 6);
}
