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
        explicit_port: None,
        explicit_config: None,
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

    // Default mode exposes exact 12 canonical tools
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
            "aliasagent_dev_group_status",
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
        (
            "aliasagent_dev_group_status",
            json!({"groupId":"g1"}),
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
    assert_eq!(
        wait_args.key,
        dev_group::ReceiptKey::Probe("creq-1".to_owned())
    );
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
        &dev_group::ReceiptKey::Explicit {
            client_request_id: Some("creq-target".into()),
            request_id: None,
        },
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
                                "clientRequestId": "creq-target",
                                "requestId": "req-target",
                                "clientSendId": "send-1"
                            }))
                        } else {
                            Ok(json!({
                                "status": "completed",
                                "clientRequestId": "creq-target",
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
    assert_eq!(out["clientRequestId"], "creq-target");
    assert_eq!(out["delivery"]["publicSeqs"], json!([12]));
    assert_eq!(out["messages"][0]["content"], "ok");

    // 2) Non-delegation `post` receipt (`status: "published"`, `requestId: null`) fails immediately with Error::Input
    let err = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Explicit {
            client_request_id: Some("creq-post".into()),
            request_id: None,
        },
        None,
        5000,
        || {},
        |action, _| async move {
            assert_eq!(action, "receipt");
            Ok(json!({"status": "published", "requestId": null, "clientRequestId": "creq-post"}))
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::Input(_)));

    // 3) Matched failed event derives exit code 6 instead of forcing 0
    let (fail_code, _) = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Explicit {
            client_request_id: Some("creq-fail".into()),
            request_id: None,
        },
        Some("req-fail".into()),
        5000,
        || {},
        |action, _| async move {
            match action {
                "receipt" => Ok(json!({"status": "running", "clientRequestId": "creq-fail", "requestId": "req-fail"})),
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
        explicit_port: None,
        explicit_config: None,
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

#[test]
fn dev_group_delegate_wait_text_sources_and_resolution() {
    // --text - is stdin, --text-file is File, inline stays Inline.
    let stdin = dev_group::parse_delegate_wait_args(&args("--group g1 --text -")).unwrap();
    assert_eq!(stdin.text, dev_group::DelegateTextSource::Stdin);
    let file = dev_group::parse_delegate_wait_args(&args("--group g1 --text-file C:/tmp/text.txt"))
        .unwrap();
    assert_eq!(
        file.text,
        dev_group::DelegateTextSource::File(PathBuf::from("C:/tmp/text.txt"))
    );
    let inline = dev_group::parse_delegate_wait_args(&args("--group g1 --text 内联正文")).unwrap();
    assert_eq!(
        inline.text,
        dev_group::DelegateTextSource::Inline("内联正文".into())
    );
    // --text and --text-file are strictly exclusive; repeating either is rejected.
    for bad in [
        "--group g1 --text hi --text-file f.txt",
        "--group g1 --text-file f.txt --text hi",
        "--group g1 --text a --text b",
        "--group g1 --text-file a.txt --text-file b.txt",
        "--group g1",
    ] {
        assert!(
            matches!(
                dev_group::parse_delegate_wait_args(&args(bad)),
                Err(Error::Input(_))
            ),
            "{bad}"
        );
    }
    // Inline: optional BOM is stripped, BOM/blank-only bodies are input errors.
    assert_eq!(
        dev_group::resolve_delegate_text(&dev_group::DelegateTextSource::Inline(
            "\u{feff}第一行\n\"quoted\"".into()
        ))
        .unwrap(),
        "第一行\n\"quoted\""
    );
    for blank in ["", "   \n", "\u{feff}", "\u{feff}  \n"] {
        assert!(matches!(
            dev_group::resolve_delegate_text(&dev_group::DelegateTextSource::Inline(blank.into())),
            Err(Error::Input(_))
        ));
    }
    // File: UTF-8 BOM stripped, quotes and newlines preserved; missing/non-UTF-8/blank are input errors.
    let dir = std::env::temp_dir().join("aliasagent-dev-group-text-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.txt");
    std::fs::write(&good, "\u{feff}第一行\n\"double quoted\" 文本").unwrap();
    assert_eq!(
        dev_group::resolve_delegate_text(&dev_group::DelegateTextSource::File(good)).unwrap(),
        "第一行\n\"double quoted\" 文本"
    );
    let blank_file = dir.join("blank.txt");
    std::fs::write(&blank_file, "\u{feff}   \n").unwrap();
    let bad_utf8 = dir.join("bad-utf8.txt");
    std::fs::write(&bad_utf8, [0xff, 0xfe, 0x41]).unwrap();
    for path in [blank_file, bad_utf8, dir.join("missing.txt")] {
        assert!(matches!(
            dev_group::resolve_delegate_text(&dev_group::DelegateTextSource::File(path)),
            Err(Error::Input(_))
        ));
    }
}

#[tokio::test]
async fn dev_group_wait_request_id_fallback_only_on_precise_not_found() {
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));

    // A) CLI single id that is actually a server requestId: probe clientRequestId,
    //    precise -32602 not-found falls back to requestId once, then stays on that key.
    let c = calls.clone();
    let (code, out) = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Probe("server-req-1".into()),
        None,
        5000,
        || {},
        move |action, input| {
            let c = c.clone();
            async move {
                c.lock().unwrap().push((action.to_owned(), input.clone()));
                match action {
                    "receipt" => {
                        if input.get("clientRequestId").and_then(Value::as_str)
                            == Some("server-req-1")
                        {
                            Err(Error::Method(json!({
                                "code": -32602,
                                "message": "当前参与身份下找不到这条回执"
                            })))
                        } else {
                            assert_eq!(input["requestId"], "server-req-1");
                            assert!(input.get("clientRequestId").is_none());
                            Ok(json!({
                                "status": "completed",
                                "clientRequestId": "canonical-key",
                                "requestId": "server-req-1",
                                "clientSendId": "send-1"
                            }))
                        }
                    }
                    "read" => Ok(json!({"messages": [{"seq": 7, "content": "done"}]})),
                    other => panic!("unexpected {other}"),
                }
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(code, 0);
    // Canonical ids come from the latest receipt, never echoed from the probe input.
    assert_eq!(out["clientRequestId"], "canonical-key");
    assert_eq!(out["requestId"], "server-req-1");
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(recorded.len(), 3);
    assert_eq!(recorded[0].0, "receipt");
    assert_eq!(recorded[0].1["clientRequestId"], "server-req-1");
    assert!(recorded[0].1.get("requestId").is_none());
    assert_eq!(recorded[1].0, "receipt");
    assert_eq!(recorded[1].1["requestId"], "server-req-1");
    assert!(recorded[1].1.get("clientRequestId").is_none());
    assert_eq!(recorded[2].0, "read");

    // B) Permission denials and other -32602 must never trigger the requestId retry.
    for message in [
        "此身份没有有效授权，请核对调用环境和群权限",
        "调用者不能执行此操作",
        "缺少有效字符串 clientRequestId 或 requestId",
    ] {
        calls.lock().unwrap().clear();
        let c = calls.clone();
        let err = dev_group::wait_for_delegation_with(
            "g1",
            "caller-1",
            &dev_group::ReceiptKey::Probe("k".into()),
            None,
            5000,
            || {},
            move |action, input| {
                let c = c.clone();
                async move {
                    c.lock().unwrap().push((action.to_owned(), input));
                    Err(Error::Method(json!({"code": -32602, "message": message})))
                }
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, Error::Method(_)));
        assert_eq!(calls.lock().unwrap().len(), 1, "must not retry for {message}");
    }

    // C) Both the client key and the server id miss: exactly one fallback, then exit 4 error.
    calls.lock().unwrap().clear();
    let c = calls.clone();
    let err = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Probe("missing".into()),
        None,
        5000,
        || {},
        move |action, input| {
            let c = c.clone();
            async move {
                c.lock().unwrap().push((action.to_owned(), input));
                Err(Error::Method(json!({
                    "code": -32602,
                    "message": "当前参与身份下找不到这条回执"
                })))
            }
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::Method(_)));
    assert_eq!(calls.lock().unwrap().len(), 2);

    // D) MCP dual ids: both fields go out together and a mismatch is never retried.
    calls.lock().unwrap().clear();
    let c = calls.clone();
    let err = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Explicit {
            client_request_id: Some("ck".into()),
            request_id: Some("rq".into()),
        },
        None,
        5000,
        || {},
        move |action, input| {
            let c = c.clone();
            async move {
                c.lock().unwrap().push((action.to_owned(), input));
                Err(Error::Method(json!({
                    "code": -32602,
                    "message": "当前参与身份下找不到这条回执"
                })))
            }
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::Method(_)));
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].1["clientRequestId"], "ck");
    assert_eq!(recorded[0].1["requestId"], "rq");

    // E) MCP requestId only: query by requestId directly.
    calls.lock().unwrap().clear();
    let c = calls.clone();
    let (code, out) = dev_group::wait_for_delegation_with(
        "g1",
        "caller-1",
        &dev_group::ReceiptKey::Explicit {
            client_request_id: None,
            request_id: Some("rq-only".into()),
        },
        None,
        5000,
        || {},
        move |action, input| {
            let c = c.clone();
            async move {
                c.lock().unwrap().push((action.to_owned(), input.clone()));
                match action {
                    "receipt" => {
                        assert_eq!(input["requestId"], "rq-only");
                        assert!(input.get("clientRequestId").is_none());
                        Ok(json!({
                            "status": "completed",
                            "clientRequestId": "derived-key",
                            "requestId": "rq-only"
                        }))
                    }
                    "read" => Ok(json!({"messages": []})),
                    other => panic!("unexpected {other}"),
                }
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(code, 0);
    assert_eq!(out["clientRequestId"], "derived-key");
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn dev_group_status_report_diagnostics_and_resolve_hint() {
    let chain = json!({
        "groupId": "g1", "status": "running", "rounds": 2, "triggerSeq": 9,
        "stopReason": null, "error": null, "runningMemberIds": ["m-coder"],
        "steps": [{"memberId":"m-coder"},{"memberId":"m-reviewer"}]
    });
    let work_list = json!({
        "groupId": "g1",
        "work": [
            {"id":"W-restart","title":"重启阻塞","state":"active","runner":"m-coder","executionId":"E-old","updatedAt":10,"operations":{"started":1}},
            {"id":"W-history","title":"历史已核销+新执行","state":"active","runner":"m-coder","executionId":"E-new","updatedAt":20,"operations":{"started":1}},
            {"id":"W-unknown","title":"视频未知操作","state":"stopping","runner":"m-coder","executionId":"E-unknown","updatedAt":30,"operations":{"unknown":1}},
            {"id":"W-clean","title":"无异常","state":"open","runner":null,"executionId":null,"updatedAt":40}
        ],
        "pendingDirectOperations": ["W-direct"]
    });
    let details = vec![
        json!({"id":"W-restart","executions":[
            {"executionId":"E-old","memberId":"m-coder","live":false,"endReason":"core_restarted","decision":"started"}
        ]}),
        json!({"id":"W-history","executions":[
            {"executionId":"E-old","memberId":"m-coder","live":false,"endReason":"core_restarted","decision":"operator_reconciled"},
            {"executionId":"E-new","memberId":"m-coder","live":true,"endReason":null,"decision":"started"}
        ]}),
        json!({"id":"W-unknown","executions":[
            {"executionId":"E-unknown","memberId":"m-coder","live":false,"endReason":"core_restarted","decision":"unknown"}
        ]}),
        // Cross-row guard: a started-not-restarted row plus an exempt-core_restarted row must NOT report restartBlocked.
        json!({"id":"W-clean","executions":[
            {"executionId":"E-a","memberId":"m-coder","live":false,"endReason":"released","decision":"started"},
            {"executionId":"E-b","memberId":"m-coder","live":false,"endReason":"core_restarted","decision":"exempt"}
        ]})
    ];
    let delegation = json!({
        "requestId":"req-1","clientRequestId":"ck-1","clientSendId":"send-1","groupId":"g1",
        "participantId":"p-1","status":"running","operation":"send","callerId":"caller-1",
        "sourceKind":"independent","createdAt":123
    });
    let task = json!({
        "clientSendId":"send-1","status":"running","pages":2,
        "publicMessageCount":3,"toolSummaryCount":4,"workEventCount":5,
        "nextCursor":null,"truncated":false
    });
    let report = dev_group::build_status_report(&dev_group::StatusReportInput {
        group: "g1",
        chain: &chain,
        work_list: &work_list,
        work_details: &details,
        requested_request_id: Some("ck-1"),
        delegation: Some(&delegation),
        task: Some(&task),
    });
    assert_eq!(report["groupId"], "g1");
    assert_eq!(report["chain"]["status"], "running");
    assert_eq!(report["chain"]["rounds"], 2);
    assert_eq!(report["chain"]["triggerSeq"], 9);
    assert_eq!(report["chain"]["stepCount"], 2);
    assert_eq!(report["chain"]["runningMemberIds"][0], "m-coder");
    assert_eq!(report["pendingDirectOperations"], json!(["W-direct"]));
    assert_eq!(report["requestedRequestId"], "ck-1");
    assert_eq!(report["delegation"]["clientSendId"], "send-1");
    assert_eq!(report["task"]["publicMessageCount"], 3);
    let works = report["works"].as_array().unwrap();
    assert_eq!(works.len(), 4);
    // Restart blocked: hint uses exactly {groupId, id, requestId} plus read-only executionIds.
    assert_eq!(works[0]["restartBlocked"], true);
    assert_eq!(works[0]["hasUnknownOperation"], false);
    assert_eq!(works[0]["resolveHint"]["method"], "group.work.resolve");
    assert_eq!(works[0]["resolveHint"]["params"]["groupId"], "g1");
    assert_eq!(works[0]["resolveHint"]["params"]["id"], "W-restart");
    assert!(works[0]["resolveHint"]["params"]["requestId"].is_string());
    let keys: std::collections::BTreeSet<String> = works[0]["resolveHint"]["params"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        keys,
        ["groupId", "id", "requestId"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    );
    assert_eq!(works[0]["resolveHint"]["executionIds"], json!(["E-old"]));
    // Reconciled history + current live execution: must not false-positive.
    assert_eq!(works[1]["restartBlocked"], false);
    assert_eq!(works[1]["hasUnknownOperation"], false);
    assert!(works[1].get("resolveHint").is_none());
    // Unknown video operation.
    assert_eq!(works[2]["restartBlocked"], false);
    assert_eq!(works[2]["hasUnknownOperation"], true);
    assert_eq!(works[2]["resolveHint"]["params"]["id"], "W-unknown");
    // Cross-row guard.
    assert_eq!(works[3]["restartBlocked"], false);
    assert_eq!(works[3]["hasUnknownOperation"], false);
    assert!(works[3].get("resolveHint").is_none());
    // Without a task/delegation the report still carries null placeholders.
    let bare = dev_group::build_status_report(&dev_group::StatusReportInput {
        group: "g1",
        chain: &chain,
        work_list: &work_list,
        work_details: &[],
        requested_request_id: None,
        delegation: None,
        task: None,
    });
    assert_eq!(bare["delegation"], Value::Null);
    assert_eq!(bare["task"], Value::Null);
    assert!(bare.get("requestedRequestId").is_none());
    assert_eq!(bare["works"][0]["restartBlocked"], false);
}

#[tokio::test]
async fn dev_group_status_collects_needed_details_and_paginates_task() {
    use std::sync::{Arc, Mutex};
    let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let c = calls.clone();
    let report = dev_group::collect_status_with(
        "g1",
        Some("ck-1"),
        None,
        Some("caller-1"),
        move |method, input| {
            let c = c.clone();
            async move {
                c.lock().unwrap().push((method.to_owned(), input.clone()));
                match method {
                    "group.chain" => {
                        Ok(json!({"status":"idle","rounds":0,"triggerSeq":0,"steps":[]}))
                    }
                    "group.work.list" => Ok(json!({
                        "work": [
                            {"id":"W1","title":"t1","state":"active","runner":"m1","executionId":"e1","updatedAt":1,"operations":{"started":2}},
                            {"id":"W2","title":"t2","state":"done","runner":"m1","executionId":"e2","updatedAt":2,"operations":{"exempt":3}},
                            {"id":"W3","title":"t3","state":"active","runner":"m1","executionId":"e3","updatedAt":3,"operations":{"unknown":1}}
                        ],
                        "pendingDirectOperations": []
                    })),
                    "group.work.get" => {
                        let id = input["id"].as_str().unwrap();
                        Ok(json!({"id": id, "executions": []}))
                    }
                    "group.delegation.get" => {
                        if input.get("requestId").is_some() {
                            Ok(json!({"requests": [], "audit": []}))
                        } else {
                            assert_eq!(input["sourceGroupId"], "@caller");
                            assert_eq!(input["clientRequestId"], "ck-1");
                            Ok(json!({"requests": [
                                {"requestId":"r-other","groupId":"g-other","clientSendId":"s-other","callerId":"caller-1"},
                                {"requestId":"r-2","groupId":"g1","clientSendId":"s-wrong","callerId":"other-caller"},
                                {"requestId":"r-1","groupId":"g1","clientSendId":"s-right","callerId":"caller-1"}
                            ], "audit": []}))
                        }
                    }
                    "group.task.get" => {
                        assert_eq!(input["pageSize"], 100);
                        assert_eq!(input["clientSendId"], "s-right");
                        match input.get("cursor").and_then(Value::as_i64) {
                            None => Ok(json!({
                                "status":"running","publicMessages":[{},{}],"toolSummaries":[{}],"workEvents":[],
                                "nextCursor": 50
                            })),
                            Some(50) => Ok(json!({
                                "status":"running","publicMessages":[{}],"toolSummaries":[],"workEvents":[{},{}],
                                "nextCursor": null
                            })),
                            other => panic!("unexpected cursor {other:?}"),
                        }
                    }
                    other => panic!("unexpected method {other}"),
                }
            }
        },
    )
    .await
    .unwrap();
    let recorded = calls.lock().unwrap().clone();
    // Only works with operations.started > 0 or operations.unknown > 0 trigger group.work.get.
    let gets: Vec<_> = recorded
        .iter()
        .filter(|(m, _)| m == "group.work.get")
        .collect();
    assert_eq!(gets.len(), 2);
    assert_eq!(gets[0].1["id"], "W1");
    assert_eq!(gets[1].1["id"], "W3");
    // Direct requestId lookup missed, then the @caller fallback was used and filtered by groupId + caller.
    let delegations: Vec<_> = recorded
        .iter()
        .filter(|(m, _)| m == "group.delegation.get")
        .collect();
    assert_eq!(delegations.len(), 2);
    assert!(delegations[0].1.get("requestId").is_some());
    assert_eq!(delegations[1].1["sourceGroupId"], "@caller");
    assert_eq!(report["delegation"]["requestId"], "r-1");
    assert_eq!(report["delegation"]["clientSendId"], "s-right");
    assert_eq!(report["task"]["pages"], 2);
    assert_eq!(report["task"]["publicMessageCount"], 3);
    assert_eq!(report["task"]["toolSummaryCount"], 1);
    assert_eq!(report["task"]["workEventCount"], 2);
    assert_eq!(report["task"]["truncated"], false);
    assert_eq!(report["requestedRequestId"], "ck-1");
}

#[tokio::test]
async fn dev_group_status_task_pagination_caps_and_marks_truncated() {
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    let pages = Arc::new(AtomicUsize::new(0));
    let p = pages.clone();
    let summary = dev_group::fetch_task_summary_with("g1", "send-1", move |method, input| {
        let p = p.clone();
        async move {
            assert_eq!(method, "group.task.get");
            assert_eq!(input["pageSize"], 100);
            let n = p.fetch_add(1, Ordering::SeqCst);
            Ok(json!({
                "status": "running",
                "publicMessages": [{}],
                "toolSummaries": [],
                "workEvents": [{}],
                "nextCursor": 1000 + n as i64
            }))
        }
    })
    .await
    .unwrap();
    assert_eq!(pages.load(Ordering::SeqCst), 20);
    assert_eq!(summary["pages"], 20);
    assert_eq!(summary["truncated"], true);
    assert_eq!(summary["publicMessageCount"], 20);
    assert_eq!(summary["toolSummaryCount"], 0);
    assert_eq!(summary["workEventCount"], 20);
    assert_eq!(summary["nextCursor"], 1019);

    // A fully drained pagination ends with nextCursor null and truncated false.
    let pages = Arc::new(AtomicUsize::new(0));
    let p = pages.clone();
    let summary = dev_group::fetch_task_summary_with("g1", "send-1", move |_, _| {
        let p = p.clone();
        async move {
            let n = p.fetch_add(1, Ordering::SeqCst);
            Ok(json!({"status": "completed", "nextCursor": if n == 0 { json!(7) } else { Value::Null }}))
        }
    })
    .await
    .unwrap();
    assert_eq!(pages.load(Ordering::SeqCst), 2);
    assert_eq!(summary["truncated"], false);
    assert_eq!(summary["status"], "completed");
}

#[tokio::test]
async fn mcp_server_status_catalog_and_dual_id_validation() {
    let ep = Endpoint {
        profile: "dev".into(),
        port: 1,
        root: None,
        explicit_port: None,
        explicit_config: None,
    };
    let catalog = mcp_server::tools_catalog(false);
    let tools = catalog.as_array().unwrap();
    assert_eq!(tools.len(), 12);
    let status = tools
        .iter()
        .find(|t| t["name"] == "aliasagent_dev_group_status")
        .unwrap();
    assert_eq!(status["inputSchema"]["required"], json!(["groupId"]));
    for field in ["groupId", "requestId", "clientSendId"] {
        assert_eq!(status["inputSchema"]["properties"][field]["type"], "string");
    }
    let wait = tools
        .iter()
        .find(|t| t["name"] == "aliasagent_dev_group_wait")
        .unwrap();
    assert_eq!(wait["inputSchema"]["required"], json!(["groupId"]));
    assert_eq!(wait["inputSchema"]["properties"]["clientRequestId"]["type"], "string");
    assert_eq!(wait["inputSchema"]["properties"]["requestId"]["type"], "string");
    let receipt = tools
        .iter()
        .find(|t| t["name"] == "aliasagent_participant_receipt")
        .unwrap();
    assert!(receipt["inputSchema"].get("required").is_none());
    assert_eq!(receipt["inputSchema"]["properties"]["requestId"]["type"], "string");
    // --participant-only stays strictly 6 tools and hides all 6 dev_group tools.
    let restricted = mcp_server::tools_catalog(true);
    let names: Vec<_> = restricted
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 6);
    assert!(names.iter().all(|n| n.starts_with("aliasagent_participant_")));
    assert!(
        names
            .iter()
            .all(|n| !n.starts_with("aliasagent_dev_group_"))
    );

    // dev_group_wait with neither id is an input error before any connection.
    let neither = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"aliasagent_dev_group_wait","arguments":{"groupId":"g1"}}}),
    )
    .await
    .unwrap();
    let text = neither["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(neither["result"]["isError"], true);
    assert!(text.contains("clientRequestId"), "{text}");
    // requestId alone passes id validation and reaches the timeout validation.
    let request_only = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"aliasagent_dev_group_wait","arguments":{"groupId":"g1","requestId":"rq-1","timeoutMs":0}}}),
    )
    .await
    .unwrap();
    assert!(
        request_only["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("timeoutMs")
    );
    // Non-string or blank ids are input errors too.
    for bad in [
        json!({"callerId":"caller-1","groupId":"g1","requestId":7}),
        json!({"callerId":"caller-1","groupId":"g1","requestId":"  "}),
        json!({"callerId":"caller-1","groupId":"g1","clientRequestId":""}),
    ] {
        let reply = mcp_server::handle_rpc(
            Some(&ep),
            false,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"aliasagent_participant_receipt","arguments":bad}}),
        )
        .await
        .unwrap();
        assert_eq!(reply["result"]["isError"], true, "{bad}");
    }
    // participant_receipt with neither id fails before any connection.
    let receipt_none = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"aliasagent_participant_receipt","arguments":{"callerId":"caller-1","groupId":"g1"}}}),
    )
    .await
    .unwrap();
    assert_eq!(receipt_none["result"]["isError"], true);
    assert!(
        receipt_none["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("clientRequestId")
    );
    // status requires groupId.
    let status_missing = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"aliasagent_dev_group_status","arguments":{}}}),
    )
    .await
    .unwrap();
    assert_eq!(status_missing["result"]["isError"], true);
    assert!(
        status_missing["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("groupId")
    );
    // status argument validation accepts requestId/clientSendId without connecting.
    let status_bad = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"aliasagent_dev_group_status","arguments":{"groupId":"g1","clientSendId":"  "}}}),
    )
    .await
    .unwrap();
    assert_eq!(status_bad["result"]["isError"], true);
    assert!(
        status_bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("clientSendId")
    );
}

#[test]
fn dev_group_auto_start_background_flag_parses_all_six_subcommands_and_rejects_duplicates() {
    let open = dev_group::parse_open_args(&args(
        "--auto-start-background --title T --owner 甲:general",
    ))
    .unwrap();
    assert!(open.auto_start_background);
    assert!(matches!(
        dev_group::parse_open_args(&args(
            "--title T --owner 甲:general --auto-start-background --auto-start-background"
        )),
        Err(Error::Input(_))
    ));

    let list = dev_group::parse_list_args(&args("--auto-start-background --limit 5")).unwrap();
    assert!(list.auto_start_background);
    assert_eq!(list.limit, 5);
    assert!(matches!(
        dev_group::parse_list_args(&args("--auto-start-background --auto-start-background")),
        Err(Error::Input(_))
    ));

    let delegate = dev_group::parse_delegate_wait_args(&args(
        "--group g1 --text 你好 --auto-start-background",
    ))
    .unwrap();
    assert!(delegate.auto_start_background);
    assert!(matches!(
        dev_group::parse_delegate_wait_args(&args(
            "--group g1 --text 你好 --auto-start-background --auto-start-background"
        )),
        Err(Error::Input(_))
    ));

    let wait = dev_group::parse_wait_args(&args(
        "--group g1 --request-id k1 --auto-start-background",
    ))
    .unwrap();
    assert!(wait.auto_start_background);
    assert!(matches!(
        dev_group::parse_wait_args(&args(
            "--group g1 --request-id k1 --auto-start-background --auto-start-background"
        )),
        Err(Error::Input(_))
    ));

    let status = dev_group::parse_status_args(&args(
        "--group g1 --auto-start-background",
    ))
    .unwrap();
    assert!(status.auto_start_background);
    assert!(matches!(
        dev_group::parse_status_args(&args(
            "--group g1 --auto-start-background --auto-start-background"
        )),
        Err(Error::Input(_))
    ));

    let summary = dev_group::parse_summary_args(&args(
        "--auto-start-background --group g1 --limit 10",
    ))
    .unwrap();
    assert!(summary.auto_start_background);
    assert_eq!(summary.limit, 10);
    assert!(matches!(
        dev_group::parse_summary_args(&args(
            "--group g1 --auto-start-background --auto-start-background"
        )),
        Err(Error::Input(_))
    ));
}

#[test]
fn locate_desktop_exe_is_strictly_same_origin_and_forwards_explicit_overrides() {
    let base = std::env::temp_dir().join(format!("aliasagent-locate-{}", uuid::Uuid::new_v4()));
    let pkg_dir = base.join("pkg");
    let dev_repo = base.join("repo");
    let dev_cli_dir = dev_repo.join("rust").join("target").join("debug");
    let dev_shell_dist = dev_repo.join("shell").join("dist");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::create_dir_all(&dev_cli_dir).unwrap();
    std::fs::create_dir_all(&dev_shell_dist).unwrap();
    std::fs::write(pkg_dir.join("AliasAgent.Desktop.exe"), b"").unwrap();
    std::fs::write(pkg_dir.join("release-manifest.json"), b"{}").unwrap();
    std::fs::write(dev_repo.join("rust").join("Cargo.toml"), b"").unwrap();
    std::fs::write(dev_shell_dist.join("AliasAgent.Desktop.exe"), b"").unwrap();

    // Packaged layout resolves sibling exe for both daily and dev, rejects test.
    let pkg_cli = pkg_dir.join("aliasagent.exe");
    assert_eq!(
        dev_group::locate_desktop_exe(&pkg_cli, "daily").unwrap(),
        pkg_dir.join("AliasAgent.Desktop.exe")
    );
    assert_eq!(
        dev_group::locate_desktop_exe(&pkg_cli, "dev").unwrap(),
        pkg_dir.join("AliasAgent.Desktop.exe")
    );
    assert!(matches!(
        dev_group::locate_desktop_exe(&pkg_cli, "test"),
        Err(Error::Input(_))
    ));

    // Dev source layout resolves repo shell/dist for dev only, never falls back for daily!
    let dev_cli = dev_cli_dir.join("aliasagent.exe");
    assert_eq!(
        dev_group::locate_desktop_exe(&dev_cli, "dev").unwrap(),
        dev_shell_dist.join("AliasAgent.Desktop.exe")
    );
    assert!(matches!(
        dev_group::locate_desktop_exe(&dev_cli, "daily"),
        Err(Error::Connection(_))
    ));

    // Explicit --port and --config are forwarded; --exit-stdin is never added.
    let ep = Endpoint {
        profile: "dev".into(),
        port: 17777,
        root: Some(base.clone()),
        explicit_port: Some(17777),
        explicit_config: Some(base.join("custom.json")),
    };
    let launch_args: Vec<String> = dev_group::build_background_launch_args(&ep)
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        launch_args,
        vec![
            "--profile",
            "dev",
            "--background",
            "--port",
            "17777",
            "--config",
            &base.join("custom.json").display().to_string(),
        ]
    );
    assert!(!launch_args.iter().any(|a| a == "--exit-stdin"));
    #[cfg(windows)]
    {
        assert_eq!(dev_group::quote_windows_arg("--background"), "--background");
        assert_eq!(
            dev_group::quote_windows_arg(r"C:\Program Files\Alias Agent\config.json"),
            r#""C:\Program Files\Alias Agent\config.json""#
        );
        assert_eq!(
            dev_group::quote_windows_arg(r#"a"b\"#),
            r#""a\"b\\""#
        );
    }

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn ensure_background_ready_rejects_test_and_never_spawns_on_occupied_port() {
    let test_ep = Endpoint {
        profile: "test".into(),
        port: 1,
        root: None,
        explicit_port: None,
        explicit_config: None,
    };
    assert!(matches!(
        dev_group::ensure_background_ready(&test_ep, true).await,
        Err(Error::Input(_))
    ));

    // Occupied non-AliasAgent TCP port: ensure_background_ready returns Ok(()) without spawning,
    // letting normal WS verification fail with Error::Connection (exit code 3).
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let occupied_port = listener.local_addr().unwrap().port();
    let ep = Endpoint {
        profile: "daily".into(),
        port: occupied_port,
        root: None,
        explicit_port: Some(occupied_port),
        explicit_config: None,
    };
    // Because daily has no packaged manifest next to the test runner binary, spawning would fail;
    // returning Ok(()) proves TCP probe short-circuited without spawning.
    dev_group::ensure_background_ready(&ep, true).await.unwrap();
    drop(listener);
}

#[tokio::test]
async fn mcp_server_exposes_auto_start_background_only_on_dev_group_tools() {
    let full = mcp_server::tools_catalog(false);
    let tools = full.as_array().unwrap();
    assert_eq!(tools.len(), 12);
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let prop = tool["inputSchema"]["properties"].get("autoStartBackground");
        if name.starts_with("aliasagent_dev_group_") {
            assert_eq!(prop.unwrap()["type"], "boolean", "{name}");
        } else {
            assert!(prop.is_none(), "{name} must not expose autoStartBackground");
        }
    }

    let restricted = mcp_server::tools_catalog(true);
    let rtools = restricted.as_array().unwrap();
    assert_eq!(rtools.len(), 6);
    assert!(rtools
        .iter()
        .all(|t| t["inputSchema"]["properties"].get("autoStartBackground").is_none()));

    // Non-boolean autoStartBackground is rejected as input error before connecting.
    let ep = Endpoint {
        profile: "dev".into(),
        port: 1,
        root: None,
        explicit_port: None,
        explicit_config: None,
    };
    let bad_bool = mcp_server::handle_rpc(
        Some(&ep),
        false,
        &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"aliasagent_dev_group_list","arguments":{"autoStartBackground":"yes"}}}),
    )
    .await
    .unwrap();
    assert_eq!(bad_bool["result"]["isError"], true);
    assert!(
        bad_bool["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("autoStartBackground")
    );
}
