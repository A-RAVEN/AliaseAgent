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
    for method in [show, inspect] {
        for key in ["action", "id"] {
            assert!(method["parameters"][key].as_str().unwrap().contains("create"));
        }
        assert_eq!(method["required"], json!(["target"]));
    }
    let provider = show["parameters"]["provider"].as_str().unwrap();
    for value in ["create", "@local/codex", "@local/antigravity"] {
        assert!(provider.contains(value));
    }
    assert!(show["parameters"]["focus"].as_str().unwrap().contains("toolSearch"));
    assert!(inspect["parameters"].get("provider").is_none());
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
    let skip = catalog
        .iter()
        .find(|m| m["method"] == "group.step.skip")
        .expect("group.step.skip must be registered");
    assert_eq!(skip["required"], json!(["groupId"]));
    for key in ["groupId", "stepId", "memberId", "attemptId"] {
        assert!(skip["parameters"].get(key).is_some(), "missing {key}");
    }
    assert_eq!(skip["paramsExample"].as_object().unwrap().len(), 3);
    assert_eq!(skip["resultExample"]["skipped"], true);
    let kill = catalog.iter().find(|m| m["method"] == "group.job.kill").unwrap();
    assert_eq!(kill["required"], json!(["groupId", "jobId"]));
    assert_eq!(kill["parameters"]["memberId"], "string");
    assert_eq!(kill["resultExample"]["killing"], true);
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
}

#[test]
fn dev_group_open_group_fragments_and_workspace_switch() {
    let open = dev_group::parse_open_args(&args(
        "--title 片段群 --owner 群主:general --group-fragment shared:F1:1 --group-fragment dev:F2:3 --no-workspace-instructions",
    ))
    .unwrap();
    assert_eq!(open.group_fragments.len(), 2);
    assert_eq!(open.group_fragments[0].scene_id, "shared");
    assert_eq!(open.group_fragments[0].item_id, "F1");
    assert_eq!(open.group_fragments[1].revision, 3);
    assert!(!open.load_workspace_instructions);
    let params = dev_group::build_create_params(&open);
    assert_eq!(
        params["sharedFragments"],
        json!([
            {"sceneId":"shared","id":"F1","revision":1},
            {"sceneId":"dev","id":"F2","revision":3}
        ])
    );
    assert_eq!(params["loadWorkspaceInstructions"], false);
    // Defaults keep the old payload shape untouched.
    let plain = dev_group::parse_open_args(&args("--title 群 --owner 群主:general")).unwrap();
    assert!(plain.group_fragments.is_empty() && plain.load_workspace_instructions);
    let defaults = dev_group::build_create_params(&plain);
    assert!(defaults.get("sharedFragments").is_none());
    assert!(defaults.get("loadWorkspaceInstructions").is_none());
    for bad in [
        "--title 群 --owner 群主:general --group-fragment a:b",
        "--title 群 --owner 群主:general --group-fragment a:b:c:d",
        "--title 群 --owner 群主:general --group-fragment :b:1",
        "--title 群 --owner 群主:general --group-fragment a:b:0",
        "--title 群 --owner 群主:general --group-fragment a:b:x",
        "--title 群 --owner 群主:general --no-workspace-instructions --no-workspace-instructions",
    ] {
        assert!(
            matches!(dev_group::parse_open_args(&args(bad)), Err(Error::Input(_))),
            "{bad}"
        );
    }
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

    // D) Explicit dual ids: both fields go out together and a mismatch is never retried.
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

    // E) Explicit requestId only: query by requestId directly.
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
        "backgroundJobs": [{"jobId":"j","kind":"command","silentMs":500,"canKill":true}],
        "runningSteps": [{
            "stepId": "S-live", "attemptId": "A-live", "memberId": "m-coder",
            "memberName": "编码员", "correctionsUsed": 2, "gatewayAttempts": 3,
            "startedAt": 1000, "elapsedMs": 1500,
            "progressSeq": 11, "phase": "tool", "phaseLabel": "正在执行工具",
            "activeTool": "run_command", "toolCallsCompleted": 2, "lastActivityAt": 2400,
            "lastCorrectionReason": "成员未按约定提交本轮回复", "canSkip": true
        }],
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
    assert_eq!(report["runningSteps"][0]["stepId"], "S-live");
    assert_eq!(report["runningSteps"][0]["attemptId"], "A-live");
    assert_eq!(report["runningSteps"][0]["memberId"], "m-coder");
    assert_eq!(report["runningSteps"][0]["memberName"], "编码员");
    assert_eq!(report["runningSteps"][0]["correctionsUsed"], 2);
    assert_eq!(report["runningSteps"][0]["gatewayAttempts"], 3);
    assert_eq!(report["runningSteps"][0]["startedAt"], 1000);
    assert_eq!(report["runningSteps"][0]["elapsedMs"], 1500);
    assert_eq!(
        report["runningSteps"][0]["lastCorrectionReason"],
        "成员未按约定提交本轮回复"
    );
    assert_eq!(report["runningSteps"], chain["runningSteps"]);
    assert_eq!(report["backgroundJobs"], chain["backgroundJobs"]);
    let old_step = json!({"stepId":"S-old","attemptId":"A-old","gatewayAttempts":1});
    let old = dev_group::build_status_report(&dev_group::StatusReportInput {
        group: "g1",
        chain: &json!({"status":"running","runningSteps":[old_step]}),
        work_list: &json!({"work":[]}),
        work_details: &[],
        requested_request_id: None,
        delegation: None,
        task: None,
    });
    assert_eq!(old["runningSteps"], json!([old_step]));
    // A chain from an older core without runningSteps still reports an empty list.
    let legacy_chain = json!({"status":"idle","rounds":0,"triggerSeq":0,"steps":[]});
    let legacy = dev_group::build_status_report(&dev_group::StatusReportInput {
        group: "g1",
        chain: &legacy_chain,
        work_list: &json!({"work":[]}),
        work_details: &[],
        requested_request_id: None,
        delegation: None,
        task: None,
    });
    assert_eq!(legacy["runningSteps"], json!([]));
    assert_eq!(legacy["backgroundJobs"], json!([]));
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
async fn dev_group_status_surfaces_live_metering_and_cache_anomaly() {
    let summary = dev_group::fetch_task_summary_with("g1", "send-live", move |method, _| async move {
        assert_eq!(method, "group.task.get");
        Ok(json!({
            "status": "running",
            "publicMessages": [],
            "toolSummaries": [],
            "workEvents": [],
            "nextCursor": Value::Null,
            "metering": {
                "requests": 4,
                "uncached_input_tokens": 500,
                "cache_read_input_tokens": 99500,
                "cache_creation_input_tokens": 0,
                "cache_hit_ratio": 0.995,
                "prefix_changes": 1,
                "cacheAnomaly": {"kind": "low_cache_hit_streak", "consecutiveLowHit": 3, "stopped": false}
            }
        }))
    })
    .await
    .unwrap();
    assert_eq!(summary["metering"]["requests"], 4);
    assert_eq!(summary["metering"]["uncached_input_tokens"], 500);
    assert_eq!(summary["metering"]["cache_read_input_tokens"], 99500);
    assert_eq!(summary["metering"]["prefix_changes"], 1);
    assert_eq!(summary["cacheAnomaly"]["kind"], "low_cache_hit_streak");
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

#[test]
fn usage_documents_only_the_pure_cli_surface() {
    let text = usage();
    for retired in ["mcp-server", "--participant-only", "autoStartBackground"] {
        assert!(!text.contains(retired), "usage() 不应再出现 {retired}");
    }
    // 纯 CLI 说明逐字保留，防止误删。
    for kept in [
        "dev-group open",
        "dev-group list",
        "dev-group delegate-wait",
        "dev-group wait",
        "dev-group status",
        "dev-group summary",
        "--auto-start-background",
        "participant whoami",
        "participant read | post | delegate | receipt | events",
        "runningSteps",
        "group.step.skip",
        "backgroundJobs",
        "group.job.kill",
    ] {
        assert!(text.contains(kept), "usage() 缺少「{kept}」");
    }
}

#[tokio::test]
async fn mcp_server_subcommand_is_rejected_as_input_error() {
    let mut target: Option<String> = None;
    let plain = run(&["mcp-server".to_owned()], &mut target).await.unwrap_err();
    assert!(matches!(plain, Error::Input(_)), "{plain:?}");
    let participant_only = run(
        &[
            "--profile".to_owned(),
            "dev".to_owned(),
            "mcp-server".to_owned(),
            "--participant-only".to_owned(),
        ],
        &mut target,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(participant_only, Error::Input(_)),
        "{participant_only:?}"
    );
    // 未知子命令不得解析出连接目标（退出码 2 之前不碰网络）。
    assert!(target.is_none());
}

#[test]
fn dev_group_status_argument_negatives_are_input_errors() {
    for bad in [
        "",
        "--request-id k1",
        "--group g1 --group g2",
        "--group g1 --request-id k1 --request-id k2",
        "--group g1 --send-id s1 --send-id s2",
        "--group g1 --bogus x",
        "--group",
        "--group g1 --request-id",
    ] {
        assert!(
            matches!(
                dev_group::parse_status_args(&args(bad)),
                Err(Error::Input(_))
            ),
            "{bad}"
        );
    }
    assert!(matches!(
        dev_group::parse_status_args(&["--group".to_owned(), "  ".to_owned()]),
        Err(Error::Input(_))
    ));
    let ok =
        dev_group::parse_status_args(&args("--group g1 --request-id k1 --send-id s1")).unwrap();
    assert_eq!(ok.group, "g1");
    assert_eq!(ok.request_id.as_deref(), Some("k1"));
    assert_eq!(ok.send_id.as_deref(), Some("s1"));
    assert!(!ok.auto_start_background);
}

#[tokio::test]
async fn participant_actions_cover_templates_create_and_archive_without_connecting() {
    for action in [
        "whoami",
        "templates",
        "read",
        "post",
        "delegate",
        "receipt",
        "events",
        "create",
        "archive",
    ] {
        assert!(participant::allowed_action(action), "{action} 应在纯 CLI 白名单内");
    }
    for bad in ["", "list", "delete", "templates ", "WHOAMI", "mcp-server"] {
        assert!(!participant::allowed_action(bad), "{bad} 不应通过白名单");
    }
    // 未知动作与参数个数错误属于输入错误：退出码 2，且在连接核心之前返回。
    let mut target: Option<String> = None;
    for bad in ["mcp-server".to_owned(), "list".to_owned()] {
        let error = run(
            &[
                "--profile".to_owned(),
                "dev".to_owned(),
                "participant".to_owned(),
                bad.clone(),
            ],
            &mut target,
        )
        .await
        .unwrap_err();
        assert!(matches!(error, Error::Input(_)), "{bad}: {error:?}");
    }
    assert!(target.is_none(), "未知动作不得解析出连接目标");
    let endpoint = Endpoint {
        profile: "dev".into(),
        port: 1,
        root: None,
        explicit_port: Some(1),
        explicit_config: None,
    };
    let too_many = participant::execute(&endpoint, &args("templates extra"))
        .await
        .unwrap_err();
    assert!(matches!(too_many, Error::Input(_)), "{too_many:?}");
    let bogus = participant::execute(&endpoint, &args("publish"))
        .await
        .unwrap_err();
    assert!(matches!(&bogus, Error::Input(message) if message.contains("participant whoami |")), "{bogus:?}");
}

#[test]
fn participant_stdin_payloads_are_objects_or_input_errors() {
    assert_eq!(stdin_object(b"").unwrap(), json!({}));
    assert_eq!(stdin_object(br#"  {"groupId":"g"} "#).unwrap(), json!({"groupId": "g"}));
    for bad in [b"not json".as_slice(), b"[]".as_slice(), b"\"text\"".as_slice()] {
        assert!(
            matches!(stdin_object(bad), Err(Error::Input(_))),
            "{bad:?}"
        );
    }
    // 纯 CLI 帮助覆盖新动作，且仍不出现已下线的 mcp-server。
    let text = usage();
    assert!(text.contains("participant templates"));
    assert!(text.contains("participant create | archive"));
    assert!(text.contains("caller.policy.set"));
    assert!(text.contains("guide external-agent"));
    assert!(text.contains("feedback prepare"));
    assert!(text.contains("feedback submit"));
    assert!(text.contains("feedback auth status"));
    assert!(text.contains("feedback auth login"));
    assert!(text.contains("--client-id"));
    assert!(text.contains("--timeout-sec"));
    assert!(text.contains("feedback auth import-gh"));
    assert!(text.contains("feedback auth logout"));
    assert!(!text.contains("mcp-server"));
}

#[test]
fn feedback_auth_cli_parses_subcommands_and_rejects_bad_arguments() {
    use feedback_cli::{AuthCommand, parse_auth};
    assert_eq!(parse_auth(&args("status")).unwrap(), AuthCommand::Status);
    assert_eq!(parse_auth(&args("import-gh")).unwrap(), AuthCommand::ImportGh);
    assert_eq!(parse_auth(&args("logout")).unwrap(), AuthCommand::Logout);
    assert_eq!(
        parse_auth(&args("login")).unwrap(),
        AuthCommand::Login {
            client_id: None,
            timeout_secs: 900,
        }
    );
    assert_eq!(
        parse_auth(&args("login --client-id Iv1.public --timeout-sec 15")).unwrap(),
        AuthCommand::Login {
            client_id: Some("Iv1.public".into()),
            timeout_secs: 15,
        }
    );
    for bad in [
        "",
        "bogus",
        "status extra",
        "import-gh extra",
        "logout extra",
        "login --client-id",
        "login --client-id a --client-id b",
        "login --client-id  ",
        "login --timeout-sec",
        "login --timeout-sec 0",
        "login --timeout-sec abc",
        "login --timeout-sec 3601",
        "login --unknown value",
    ] {
        assert!(
            matches!(parse_auth(&args(bad)), Err(Error::Input(_))),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn guide_and_feedback_cli_work_offline_and_validate_inputs() {
    // 1. Offline guide works for daily, dev, and test without needing a running core or --port.
    for cmd in [
        "guide external-agent",
        "--profile dev guide external-agent --json",
        "--profile test guide external-agent",
    ] {
        let mut target = None;
        let code = run(&args(cmd), &mut target).await.unwrap();
        assert_eq!(code, 0, "{cmd}");
        assert!(target.is_none());
    }
    let mut target = None;
    assert!(matches!(
        run(&args("guide unknown-topic"), &mut target).await,
        Err(Error::Input(_))
    ));

    // 2. Offline feedback prepare & submit --dry-run (with BOM file and inline body).
    let tmp = std::env::temp_dir().join(format!("aa-fb-cli-{}.txt", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, "\u{feff}中文反馈正文\n含多行说明").unwrap();
    let prep_args = vec![
        "--profile".into(),
        "test".into(),
        "feedback".into(),
        "prepare".into(),
        "--title".into(),
        "离线测试标题".into(),
        "--body-file".into(),
        tmp.to_string_lossy().into_owned(),
        "--category".into(),
        "external-agent".into(),
    ];
    let code = run(&prep_args, &mut target).await.unwrap();
    assert_eq!(code, 0);

    let dry_args = vec![
        "--profile".into(),
        "test".into(),
        "feedback".into(),
        "submit".into(),
        "--title".into(),
        "预览提交".into(),
        "--body".into(),
        "描述问题".into(),
        "--dry-run".into(),
    ];
    let code = run(&dry_args, &mut target).await.unwrap();
    assert_eq!(code, 0);

    // 3. Reject mutual-exclusion violation, missing title, unknown category.
    let bad_mix = vec![
        "feedback".into(),
        "prepare".into(),
        "--title".into(),
        "t".into(),
        "--body".into(),
        "a".into(),
        "--body-file".into(),
        tmp.to_string_lossy().into_owned(),
    ];
    assert!(matches!(run(&bad_mix, &mut target).await, Err(Error::Input(_))));
    assert!(matches!(
        run(&args("feedback prepare --body hi"), &mut target).await,
        Err(Error::Input(_))
    ));
    assert!(matches!(
        run(&args("feedback prepare --title t --body b --category bogus"), &mut target).await,
        Err(Error::Input(_))
    ));
    assert!(matches!(
        run(&args("feedback auth"), &mut target).await,
        Err(Error::Input(_))
    ));
    assert!(matches!(
        run(&args("feedback auth bogus"), &mut target).await,
        Err(Error::Input(_))
    ));
    assert!(matches!(
        run(&args("feedback auth login --timeout-sec 0"), &mut target).await,
        Err(Error::Input(_))
    ));
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn dev_group_resume_argument_parsing_and_help_sync() {
    let parsed = dev_group::parse_resume_args(&args(
        "--group g-1 --caller-id c-1 --client-request-id req-9 --previous-request-id prev-1 --note 继续单测 --timeout-ms 90000 --dry-run --auto-start-background",
    ))
    .unwrap();
    assert_eq!(parsed.group, "g-1");
    assert_eq!(parsed.caller_id.as_deref(), Some("c-1"));
    assert_eq!(parsed.client_request_id, "req-9");
    assert_eq!(parsed.previous_request_id.as_deref(), Some("prev-1"));
    assert_eq!(parsed.note.as_deref(), Some("继续单测"));
    assert_eq!(parsed.timeout_ms, 90_000);
    assert!(parsed.dry_run);
    assert!(parsed.auto_start_background);

    for bad in [
        "",
        "--group g-1 --dry-run --dry-run",
        "--group g-1 --timeout-ms 0",
        "--group g-1 --request-id a --client-request-id b",
        "--group g-1 --bogus x",
    ] {
        assert!(dev_group::parse_resume_args(&args(bad)).is_err(), "{bad}");
    }

    let help = usage();
    assert!(help.contains("dev-group resume"));
    assert!(help.contains("dev-group workspace-status"));
    assert!(help.contains("dev-group workspace-merge"));
    assert!(help.contains("dev-group workspace-reclaim"));
    assert!(help.contains("全部 10 个子命令"));
    assert!(!help.contains("mcp-server"));
    let guide = crate::external_guide::render_external_agent_prompt("1.8.9", "dev");
    assert!(guide.contains("dev-group resume"));
    assert!(guide.contains("dev-group workspace-status"));
    assert!(guide.contains("dev-group workspace-merge"));
    assert!(guide.contains("dev-group workspace-reclaim"));
    assert!(!guide.contains("mcp-server"));
}

#[test]
fn dev_group_resume_guards_running_background_restart_and_terminal_states() {
    // Guard 1a: chain running
    let running_chain = json!({
        "groupId": "g-1",
        "chain": {"status": "running", "runningMemberIds": [], "error": null},
        "runningSteps": [],
        "backgroundJobs": [],
        "works": [],
        "pendingDirectOperations": []
    });
    match dev_group::evaluate_resume_plan(&running_chain, None) {
        Err(Error::Method(v)) => assert_eq!(v["code"], "group_still_running"),
        other => panic!("expected group_still_running, got {other:?}"),
    }

    // Guard 1b: live backgroundJobs even when runningSteps is empty
    let running_bg = json!({
        "groupId": "g-1",
        "chain": {"status": "idle", "runningMemberIds": [], "error": null},
        "runningSteps": [],
        "backgroundJobs": [{"jobId": "job-1", "memberId": "m-1"}],
        "works": [{"id": "W1", "title": "build", "state": "active", "runner": "m-1"}],
        "pendingDirectOperations": []
    });
    match dev_group::evaluate_resume_plan(&running_bg, None) {
        Err(Error::Method(v)) => {
            assert_eq!(v["code"], "group_still_running");
            assert_eq!(v["backgroundJobCount"], 1);
        }
        other => panic!("expected group_still_running for backgroundJobs, got {other:?}"),
    }

    // Guard 2a: restartBlocked on a failed work MUST still block (checked before terminal filter)
    let restart_blocked = json!({
        "groupId": "g-1",
        "chain": {"status": "idle", "runningMemberIds": [], "error": "core_restarted"},
        "runningSteps": [],
        "backgroundJobs": [],
        "works": [{
            "id": "W-blk",
            "title": "edit",
            "state": "failed",
            "restartBlocked": true,
            "hasUnknownOperation": false,
            "resolveHint": {"method": "group.work.resolve"}
        }],
        "pendingDirectOperations": []
    });
    match dev_group::evaluate_resume_plan(&restart_blocked, None) {
        Err(Error::Method(v)) => {
            assert_eq!(v["code"], "restart_blocked");
            assert_eq!(v["restartBlockedWorks"][0]["id"], "W-blk");
        }
        other => panic!("expected restart_blocked, got {other:?}"),
    }

    // Guard 2b: pendingDirectOperations non-empty MUST block
    let direct_blocked = json!({
        "groupId": "g-1",
        "chain": {"status": "idle", "runningMemberIds": [], "error": null},
        "runningSteps": [],
        "backgroundJobs": [],
        "works": [],
        "pendingDirectOperations": [{"workId": "W-direct", "executionId": "ex-1"}]
    });
    match dev_group::evaluate_resume_plan(&direct_blocked, None) {
        Err(Error::Method(v)) => {
            assert_eq!(v["code"], "restart_blocked");
            assert_eq!(v["pendingDirectOperations"][0]["workId"], "W-direct");
        }
        other => panic!("expected restart_blocked for pendingDirectOperations, got {other:?}"),
    }

    // Guard 3: all 5 terminal states excluded -> NothingToResume
    let all_terminal = json!({
        "groupId": "g-1",
        "chain": {"status": "idle", "runningMemberIds": [], "error": null},
        "runningSteps": [],
        "backgroundJobs": [],
        "works": [
            {"id": "W1", "title": "a", "state": "done"},
            {"id": "W2", "title": "b", "state": "cancelled"},
            {"id": "W3", "title": "c", "state": "withdrawn"},
            {"id": "W4", "title": "d", "state": "rejected"},
            {"id": "W5", "title": "e", "state": "failed"}
        ],
        "pendingDirectOperations": []
    });
    assert!(matches!(
        dev_group::evaluate_resume_plan(&all_terminal, None).unwrap(),
        dev_group::ResumePlan::NothingToResume { .. }
    ));

    // Ready: open/active works + chain error + note included in prompt
    let ready = json!({
        "groupId": "g-1",
        "chain": {"status": "failed", "runningMemberIds": [], "error": "gateway timeout"},
        "runningSteps": [],
        "backgroundJobs": [],
        "works": [
            {"id": "W-done", "title": "old", "state": "done"},
            {"id": "W-open", "title": "修复解析器", "state": "active", "runner": "编码员"}
        ],
        "pendingDirectOperations": []
    });
    match dev_group::evaluate_resume_plan(&ready, Some("先跑单测")).unwrap() {
        dev_group::ResumePlan::Ready {
            prompt,
            pending_works,
            ..
        } => {
            assert_eq!(pending_works.len(), 1);
            assert_eq!(pending_works[0]["id"], "W-open");
            assert!(prompt.contains("gateway timeout"));
            assert!(prompt.contains("W-open"));
            assert!(prompt.contains("修复解析器"));
            assert!(prompt.contains("先跑单测"));
            assert!(!prompt.contains("W-done"));
        }
        other => panic!("expected Ready, got {other:?}"),
    }
}

#[tokio::test]
async fn dev_group_resume_dry_run_and_delegation_flow() {
    let make_rpc = |method: &'static str, _params: Value| async move {
        match method {
            "group.chain" => Ok(json!({
                "status": "failed",
                "rounds": 2,
                "triggerSeq": 10,
                "stopReason": "error",
                "error": "step timeout",
                "runningMemberIds": [],
                "runningSteps": [],
                "backgroundJobs": [],
                "steps": []
            })),
            "group.work.list" => Ok(json!({
                "work": [
                    {"id": "W-act", "title": "补齐单测", "state": "active", "runner": "编码员", "updatedAt": 1},
                    {"id": "W-old", "title": "已完成", "state": "withdrawn", "runner": null, "updatedAt": 0}
                ],
                "pendingDirectOperations": []
            })),
            other => panic!("unexpected rpc {other}"),
        }
    };

    // 1. --dry-run succeeds without callerId and never invokes participant actions
    let dry_args = dev_group::ResumeArgs {
        group: "g-9".into(),
        caller_id: None,
        client_request_id: "req-dry".into(),
        previous_request_id: None,
        note: None,
        timeout_ms: 5000,
        dry_run: true,
        auto_start_background: false,
    };
    let (code, out) = dev_group::run_resume_with(
        &dry_args,
        make_rpc,
        |action, _| async move { panic!("dry-run must not call participant {action}") },
        || {},
    )
    .await
    .unwrap();
    assert_eq!(code, 0);
    assert_eq!(out["dryRun"], true);
    assert_eq!(out["resumed"], false);
    assert_eq!(out["pendingWorks"].as_array().unwrap().len(), 1);
    assert!(out["prompt"].as_str().unwrap().contains("W-act"));

    // 2. Formal resume delegates with structured prompt and waits to completion (exit 0 when work finishes)
    let live_args = dev_group::ResumeArgs {
        group: "g-9".into(),
        caller_id: Some("caller-1".into()),
        client_request_id: "req-live".into(),
        previous_request_id: None,
        note: Some("只跑核心单测".into()),
        timeout_ms: 5000,
        dry_run: false,
        auto_start_background: false,
    };
    let work_list_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let work_list_calls_cap = work_list_calls.clone();
    let live_rpc = move |method: &'static str, _params: Value| {
        let calls = work_list_calls_cap.clone();
        async move {
            match method {
                "group.chain" => Ok(json!({
                    "status": "failed",
                    "rounds": 2,
                    "triggerSeq": 10,
                    "stopReason": "error",
                    "error": "step timeout",
                    "runningMemberIds": [],
                    "runningSteps": [],
                    "backgroundJobs": [],
                    "steps": []
                })),
                "group.work.list" => {
                    let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let state = if n == 0 { "active" } else { "done" };
                    Ok(json!({
                        "work": [
                            {"id": "W-act", "title": "补齐单测", "state": state, "runner": "编码员", "updatedAt": 1},
                            {"id": "W-old", "title": "已完成", "state": "withdrawn", "runner": null, "updatedAt": 0}
                        ],
                        "pendingDirectOperations": []
                    }))
                }
                other => panic!("unexpected rpc {other}"),
            }
        }
    };
    let delegated = std::sync::Arc::new(std::sync::Mutex::new(None::<Value>));
    let delegated_cap = delegated.clone();
    let (code, out) = dev_group::run_resume_with(
        &live_args,
        live_rpc,
        move |action, input| {
            let cap = delegated_cap.clone();
            async move {
                match action {
                    "delegate" => {
                        *cap.lock().unwrap() = Some(input);
                        Ok(json!({"requestId": "srv-77", "status": "queued"}))
                    }
                    "receipt" => Ok(json!({
                        "clientRequestId": "req-live",
                        "requestId": "srv-77",
                        "clientSendId": "send-77",
                        "status": "completed",
                        "delivery": {"publicSeqs": [12]}
                    })),
                    "read" => Ok(json!({"messages": [{"seq": 12, "content": "已续跑完成"}]})),
                    other => panic!("unexpected participant action {other}"),
                }
            }
        },
        || {},
    )
    .await
    .unwrap();
    assert_eq!(code, 0);
    assert_eq!(out["resumed"], true);
    assert_eq!(out["pendingWorkCount"], 1);
    assert_eq!(out["requestId"], "srv-77");
    assert!(out.get("incompleteWorks").is_none());
    let sent = delegated.lock().unwrap().clone().unwrap();
    assert_eq!(sent["groupId"], "g-9");
    assert_eq!(sent["clientRequestId"], "req-live");
    assert!(sent["text"].as_str().unwrap().contains("只跑核心单测"));
    assert!(sent["text"].as_str().unwrap().contains("W-act"));
}

#[tokio::test]
async fn dev_group_incomplete_works_returns_exit_7_for_wait_and_resume_cross_round() {
    // 1. wait_for_delegation_with: completed with open/active/submitted work => exit 7
    for unfinished_state in ["open", "proposed", "active", "submitted", "stopping"] {
        let state_owned = unfinished_state.to_owned();
        let (code, out) = dev_group::wait_for_delegation_with(
            "g-inc",
            "caller-1",
            &dev_group::ReceiptKey::Explicit {
                client_request_id: Some("req-open".into()),
                request_id: None,
            },
            Some("srv-open".into()),
            5000,
            || {},
            move |action, _input| {
                let st = state_owned.clone();
                async move {
                    match action {
                        "receipt" => Ok(json!({
                            "clientRequestId": "req-open",
                            "requestId": "srv-open",
                            "clientSendId": "send-open",
                            "status": "completed",
                            "delivery": {
                                "publicSeqs": [10],
                                "works": [
                                    {"id": "W-1", "state": st, "title": "先做预检"}
                                ]
                            }
                        })),
                        "read" => Ok(json!({"messages": [{"seq": 10, "text": "已建工单"}]})),
                        other => panic!("unexpected action {other}"),
                    }
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(code, 7, "state={unfinished_state}");
        assert_eq!(out["status"], "completed");
        assert_eq!(out["incompleteWorks"], true);
        assert_eq!(out["unfinishedWorks"][0]["id"], "W-1");
        assert_eq!(out["unfinishedWorks"][0]["state"], unfinished_state);
        assert!(out["hint"].as_str().unwrap().contains("dev-group resume"));
    }

    // 2. completed with terminal works, empty works, or missing delivery => exit 0
    for delivery in [
        Some(json!({"publicSeqs": [10], "works": [
            {"id": "W-done", "state": "done", "title": "a"},
            {"id": "W-can", "state": "cancelled", "title": "b"},
            {"id": "W-wd", "state": "withdrawn", "title": "c"},
            {"id": "W-rej", "state": "rejected", "title": "d"},
            {"id": "W-fail", "state": "failed", "title": "e"}
        ]})),
        Some(json!({"publicSeqs": [10], "works": []})),
        None,
    ] {
        let (code, out) = dev_group::wait_for_delegation_with(
            "g-ok",
            "caller-1",
            &dev_group::ReceiptKey::Explicit {
                client_request_id: Some("req-ok".into()),
                request_id: None,
            },
            Some("srv-ok".into()),
            5000,
            || {},
            move |action, _input| {
                let d = delivery.clone();
                async move {
                    match action {
                        "receipt" => {
                            let mut v = json!({
                                "clientRequestId": "req-ok",
                                "requestId": "srv-ok",
                                "clientSendId": "send-ok",
                                "status": "completed",
                            });
                            if let Some(del) = d {
                                v["delivery"] = del;
                            }
                            Ok(v)
                        }
                        "read" => Ok(json!({"messages": []})),
                        other => panic!("unexpected action {other}"),
                    }
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(code, 0);
        assert!(out.get("incompleteWorks").is_none());
    }

    // 3. Cross-round dev-group resume guard: new round's delivery.works is empty,
    //    but group.work.list shows original W-open is still open => exit 7.
    let resume_args = dev_group::ResumeArgs {
        group: "g-cross".into(),
        caller_id: Some("caller-1".into()),
        client_request_id: "req-res-2".into(),
        previous_request_id: None,
        note: None,
        timeout_ms: 5000,
        dry_run: false,
        auto_start_background: false,
    };
    let (code, out) = dev_group::run_resume_with(
        &resume_args,
        |method: &'static str, _params: Value| async move {
            match method {
                "group.chain" => Ok(json!({
                    "status": "idle",
                    "rounds": 1,
                    "triggerSeq": 5,
                    "stopReason": "all_passed",
                    "error": null,
                    "runningMemberIds": [],
                    "runningSteps": [],
                    "backgroundJobs": [],
                    "steps": []
                })),
                "group.work.list" => Ok(json!({
                    "work": [
                        {"id": "W-open", "title": "旧轮未派活工单", "state": "open", "runner": null, "updatedAt": 1}
                    ],
                    "pendingDirectOperations": []
                })),
                other => panic!("unexpected rpc {other}"),
            }
        },
        |action: &'static str, _input: Value| async move {
            match action {
                "delegate" => Ok(json!({"requestId": "srv-res-2", "status": "queued"})),
                "receipt" => Ok(json!({
                    "clientRequestId": "req-res-2",
                    "requestId": "srv-res-2",
                    "clientSendId": "send-res-2",
                    "status": "completed",
                    "delivery": {"publicSeqs": [15], "works": []}
                })),
                "read" => Ok(json!({"messages": [{"seq": 15, "text": "仍未派工"}]})),
                other => panic!("unexpected participant action {other}"),
            }
        },
        || {},
    )
    .await
    .unwrap();
    assert_eq!(code, 7);
    assert_eq!(out["resumed"], true);
    assert_eq!(out["status"], "completed");
    assert_eq!(out["incompleteWorks"], true);
    assert_eq!(out["unfinishedWorks"][0]["id"], "W-open");
    assert_eq!(out["unfinishedWorks"][0]["state"], "open");

    let help = usage();
    assert!(help.contains("CREATE_BREAKAWAY_FROM_JOB"));
    assert!(help.contains("7 委托收尾但仍有未结单工单"));
    let guide = crate::external_guide::render_external_agent_prompt("1.8.10", "dev");
    assert!(guide.contains("`7` 委托已收尾但仍有未结单工单"));
}

#[test]
fn dev_group_open_external_preset_omitted_tools_keeps_narrowing_and_adds_bridge_hint() {
    let listing = json!({
        "rolePresets": [
            {
                "name": "dev-owner",
                "systemPrompt": "你是开发群主",
                "tools": ["read_file", "list_dir", "find_symbol", "run_command"]
            }
        ],
        "templates": [
            {
                "name": "old-codex",
                "providerKind": "codex",
                "tools": ["read_file", "run_command"]
            },
            {
                "name": "full-codex",
                "providerKind": "codex",
                "tools": ["read_file", "list_dir", "find_symbol", "run_command", "write_file"]
            },
            {
                "name": "partial-gateway",
                "providerKind": "gateway",
                "tools": ["read_file"]
            }
        ]
    });

    // External executor missing preset tools: keeps narrow toolsSubset + truthful omittedTools + adds providerKind & hint
    let old = dev_group::resolve_preset_overrides(&listing, "old-codex", "dev-owner").unwrap();
    assert_eq!(old.tools_subset, vec!["read_file", "run_command"]);
    assert_eq!(old.omitted_tools, vec!["list_dir", "find_symbol"]);
    assert_eq!(old.overrides["toolsSubset"], json!(["read_file", "run_command"]));
    assert_eq!(old.provider_kind, "codex");
    assert!(old.hint.as_deref().unwrap().contains("只读沙箱"));
    let open_args = dev_group::parse_open_args(&args(
        "--title t --owner 群主:old-codex:dev-owner",
    ))
    .unwrap();
    let applied = dev_group::resolve_open_presets(&open_args, &listing).unwrap();
    let rendered = applied[0].to_json();
    assert_eq!(rendered["providerKind"], "codex");
    assert_eq!(rendered["omittedTools"], json!(["list_dir", "find_symbol"]));
    assert!(rendered["hint"].as_str().unwrap().contains("template.save"));

    // External executor with all preset tools checked: still narrows out write_file, no hint
    let full = dev_group::resolve_preset_overrides(&listing, "full-codex", "dev-owner").unwrap();
    assert_eq!(full.tools_subset, vec!["read_file", "list_dir", "find_symbol", "run_command"]);
    assert!(full.omitted_tools.is_empty());
    assert!(full.hint.is_none());

    // Gateway template missing tools: preserves legacy behavior without external bridge hint
    let gw = dev_group::resolve_preset_overrides(&listing, "partial-gateway", "dev-owner").unwrap();
    assert_eq!(gw.omitted_tools, vec!["list_dir", "find_symbol", "run_command"]);
    assert!(gw.hint.is_none());
}

#[cfg(windows)]
#[test]
fn windows_spawn_breakaway_survives_job_close_and_falls_back_when_denied() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
        JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, OpenProcess,
        PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        PROCESS_TERMINATE, ResumeThread, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
    };

    // Re-exec mode 1: Grandchild stays alive briefly until terminated by parent test.
    if std::env::var_os("ALIASAGENT_TEST_JOB_ROLE").as_deref() == Some(std::ffi::OsStr::new("grandchild")) {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }

    // Re-exec mode 2: Isolated child placed inside J_test calls spawn_windows_process and reports PID + fallback.
    if std::env::var_os("ALIASAGENT_TEST_JOB_ROLE").as_deref() == Some(std::ffi::OsStr::new("child")) {
        let out_file = std::env::var("ALIASAGENT_TEST_JOB_OUT").expect("out file");
        let exe = std::env::current_exe().expect("current_exe");
        // Clear child role before launching grandchild via env override: set grandchild role for child->grandchild.
        unsafe {
            std::env::set_var("ALIASAGENT_TEST_JOB_ROLE", "grandchild");
        }
        let mut fell_back = false;
        let pid = dev_group::spawn_windows_process(
            &exe,
            &[
                OsString::from("--exact"),
                OsString::from("tests::windows_spawn_breakaway_survives_job_close_and_falls_back_when_denied"),
                OsString::from("--nocapture"),
            ],
            || {
                fell_back = true;
            },
        )
        .expect("spawn_windows_process");
        std::fs::write(&out_file, format!("{pid} {}", u8::from(fell_back))).expect("write report");
        std::thread::sleep(Duration::from_secs(30));
        return;
    }

    fn run_in_isolated_job(allow_breakaway: bool) -> (u32, bool, bool, bool) {
        let exe = std::env::current_exe().expect("current_exe");
        let report_path = std::env::temp_dir().join(format!(
            "aliasagent-job-test-{}-{}.txt",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        let job: HANDLE = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        assert!(!job.is_null(), "CreateJobObjectW failed");

        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | if allow_breakaway {
                JOB_OBJECT_LIMIT_BREAKAWAY_OK
            } else {
                0
            };
        let ok_set = unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        assert_ne!(ok_set, 0, "SetInformationJobObject failed");

        let cmdline = format!(
            "\"{}\" --exact tests::windows_spawn_breakaway_survives_job_close_and_falls_back_when_denied --nocapture",
            exe.display()
        );
        let app_wide: Vec<u16> = exe.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut cmd_wide: Vec<u16> = OsString::from(cmdline).encode_wide().chain(std::iter::once(0)).collect();
        let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

        // Temporarily set env vars inherited ONLY by this suspended child.
        unsafe {
            std::env::set_var("ALIASAGENT_TEST_JOB_ROLE", "child");
            std::env::set_var("ALIASAGENT_TEST_JOB_OUT", &report_path);
        }
        let ok_spawn = unsafe {
            CreateProcessW(
                app_wide.as_ptr(),
                cmd_wide.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                CREATE_SUSPENDED,
                std::ptr::null(),
                std::ptr::null(),
                &si,
                &mut pi,
            )
        };
        unsafe {
            std::env::remove_var("ALIASAGENT_TEST_JOB_ROLE");
            std::env::remove_var("ALIASAGENT_TEST_JOB_OUT");
        }
        assert_ne!(ok_spawn, 0, "CreateProcessW suspended child failed");

        let ok_assign = unsafe { AssignProcessToJobObject(job, pi.hProcess) };
        assert_ne!(ok_assign, 0, "AssignProcessToJobObject failed");
        unsafe {
            ResumeThread(pi.hThread);
        }

        // Wait for child to write "<grandchild_pid> <fell_back>"
        let deadline = Instant::now() + Duration::from_secs(10);
        let report = loop {
            if let Ok(text) = std::fs::read_to_string(&report_path)
                && !text.trim().is_empty()
            {
                break text;
            }
            assert!(Instant::now() < deadline, "timed out waiting for job child report");
            std::thread::sleep(Duration::from_millis(50));
        };
        let _ = std::fs::remove_file(&report_path);
        let mut parts = report.split_whitespace();
        let grandchild_pid: u32 = parts.next().unwrap().parse().unwrap();
        let fell_back = parts.next().unwrap() == "1";

        let grandchild_handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                0,
                grandchild_pid,
            )
        };
        assert!(!grandchild_handle.is_null(), "OpenProcess grandchild failed");

        let mut in_test_job: i32 = 0;
        let ok_query = unsafe { IsProcessInJob(grandchild_handle, job, &mut in_test_job) };
        assert_ne!(ok_query, 0, "IsProcessInJob failed");
        let was_in_job = in_test_job != 0;

        // Close J_test: child MUST die, grandchild survives iff breakaway succeeded.
        unsafe {
            CloseHandle(job);
            WaitForSingleObject(pi.hProcess, 5000);
        }
        std::thread::sleep(Duration::from_millis(250));

        let mut child_code: u32 = 0;
        unsafe { GetExitCodeProcess(pi.hProcess, &mut child_code) };
        assert_ne!(child_code, STILL_ACTIVE as u32, "child should have exited when J_test closed");

        let mut gc_code: u32 = 0;
        unsafe { GetExitCodeProcess(grandchild_handle, &mut gc_code) };
        let grandchild_alive = gc_code == STILL_ACTIVE as u32;

        // Always clean up grandchild and child handles.
        if grandchild_alive {
            unsafe {
                TerminateProcess(grandchild_handle, 0);
                WaitForSingleObject(grandchild_handle, 5000);
            }
        }
        unsafe {
            CloseHandle(grandchild_handle);
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
        (grandchild_pid, fell_back, was_in_job, grandchild_alive)
    }

    // Case 1: BREAKAWAY_OK enabled => no fallback, grandchild NOT in J_test, survives J_test close.
    let (_pid1, fell_back_1, in_job_1, alive_1) = run_in_isolated_job(true);
    assert!(!fell_back_1, "breakaway should succeed without fallback when BREAKAWAY_OK is set");
    assert!(!in_job_1, "grandchild should not belong to J_test after breakaway");
    assert!(alive_1, "grandchild should survive closing J_test");

    // Case 2: BREAKAWAY_OK disabled => ERROR_ACCESS_DENIED triggers fallback, grandchild launches inside J_test and dies on close.
    let (_pid2, fell_back_2, in_job_2, alive_2) = run_in_isolated_job(false);
    assert!(fell_back_2, "denied breakaway must trigger fallback callback");
    assert!(in_job_2, "fallback grandchild stays inside J_test");
    assert!(!alive_2, "fallback grandchild should be reaped when J_test closes");
}

#[test]
fn participant_listen_args_help_and_external_guide() {
    assert!(participant::allowed_action("listen"));
    let parsed = participant::parse_listen_args(&args(
        "--once --wait-ms 500 --cursor caller:c1:3 --group-id g1 --caller-id c1",
    ))
    .unwrap();
    assert_eq!(parsed.caller_id.as_deref(), Some("c1"));
    assert_eq!(parsed.cursor.as_deref(), Some("caller:c1:3"));
    assert_eq!(parsed.group_id.as_deref(), Some("g1"));
    assert_eq!(parsed.max_wait_ms(), 500);
    assert_eq!(
        parsed.to_input(),
        json!({"cursor":"caller:c1:3","groupId":"g1","maxWaitMs":500})
    );

    let stream = participant::parse_listen_args(&args("--group dev")).unwrap();
    assert_eq!(stream.max_wait_ms(), 0);
    assert_eq!(stream.to_input(), json!({"group":"dev"}));

    let once_default = participant::parse_listen_args(&args("--once")).unwrap();
    assert_eq!(once_default.max_wait_ms(), 60_000);

    // Reject conflicting or malformed options without ever touching stdin.
    for bad in [
        "--group a --group-id b",
        "--wait-ms 0",
        "--wait-ms nope",
        "--once --once",
        "--unknown 1",
        "--cursor",
    ] {
        assert!(
            participant::parse_listen_args(&args(bad)).is_err(),
            "expected invalid listen args: {bad}"
        );
    }

    let help = usage();
    assert!(help.contains("participant listen"), "usage missing listen");
    assert!(help.contains("caller.direct.open"), "usage missing caller.direct.open");

    let prompt = external_guide::render_external_agent_prompt("dev", "dev");
    assert!(prompt.contains("participant listen"), "guide missing listen");
    assert!(prompt.contains("caller.direct.open"), "guide missing direct chat");
    assert!(
        !prompt.to_ascii_lowercase().contains("mcp-server"),
        "guide must never reference retired mcp-server"
    );
}


#[test]
fn dev_group_workspace_isolation_args_and_create_params() {
    let parsed = dev_group::parse_open_args(&args(
        "--title 隔离开发 --workspace E:/repo --isolate git-worktree --base-ref main --branch feat/a --owner 群主:general:dev-owner",
    ))
    .unwrap();
    assert_eq!(parsed.isolate.as_deref(), Some("git_worktree"));
    assert_eq!(parsed.base_ref.as_deref(), Some("main"));
    assert_eq!(parsed.branch.as_deref(), Some("feat/a"));
    let create = dev_group::build_create_params(&parsed);
    assert_eq!(
        create["workspaceIsolation"],
        json!({"mode": "git_worktree", "baseRef": "main", "branch": "feat/a"})
    );

    // Missing --workspace or invalid --isolate or stray --branch without --isolate -> input error
    for bad in [
        "--title t --isolate git-worktree --owner a:general",
        "--title t --workspace E:/repo --isolate bogus --owner a:general",
        "--title t --workspace E:/repo --branch feat/a --owner a:general",
        "--title t --workspace E:/repo --base-ref main --owner a:general",
    ] {
        assert!(dev_group::parse_open_args(&args(bad)).is_err(), "{bad}");
    }

    let st = dev_group::parse_workspace_status_args(&args("--group g-1 --auto-start-background"))
        .unwrap();
    assert_eq!(st.group, "g-1");
    assert!(st.auto_start_background);
    assert!(dev_group::parse_workspace_status_args(&args("")).is_err());

    let rc = dev_group::parse_workspace_reclaim_args(&args(
        "--group g-1 --force --delete-branch --archive --auto-start-background",
    ))
    .unwrap();
    assert_eq!(rc.group, "g-1");
    assert!(rc.force && rc.delete_branch && rc.archive && rc.auto_start_background);
    assert!(dev_group::parse_workspace_reclaim_args(&args("--group g-1 --force --force")).is_err());
    assert!(dev_group::parse_workspace_reclaim_args(&args("")).is_err());
}

#[test]
fn dev_group_coordinator_args_presets_and_workspace_merge() {
    let parsed = dev_group::parse_open_args(&args(
        "--title 统筹群 --workspace E:/repo --allow-worktree-children --owner 群主:general:coordinator-owner --member 规划员:general:coordinator-planner --member 审查员:general:coordinator-reviewer --member-writable-paths 规划员:Docs/**,*.md",
    ))
    .unwrap();
    assert!(parsed.allow_worktree_children);
    assert_eq!(
        parsed.member_writable_paths,
        vec![("规划员".to_owned(), vec!["Docs/**".to_owned(), "*.md".to_owned()])]
    );

    for bad in [
        "--title 统筹群 --allow-worktree-children --owner 群主:general",
        "--title 统筹群 --workspace E:/repo --owner 群主:general --member-writable-paths 不存在:Docs/**",
        "--title 统筹群 --workspace E:/repo --owner 群主:general --member-writable-paths 群主:Docs/** --member-writable-paths 群主:*.md",
    ] {
        assert!(dev_group::parse_open_args(&args(bad)).is_err(), "{bad}");
    }

    let listing = json!({
        "rolePresets": [
            {"name": "coordinator-owner", "systemPrompt": "owner", "tools": ["read_file", "group_create_child", "group_workspace_merge"]},
            {"name": "coordinator-planner", "systemPrompt": "planner", "tools": ["read_file", "write_file"], "writablePaths": ["openspec/**", "Docs/**", "docs/**", "*.md"]},
            {"name": "coordinator-reviewer", "systemPrompt": "reviewer", "tools": ["read_file", "group_workspace_status"]}
        ],
        "templates": [
            {"name": "general", "providerKind": "gateway", "tools": ["read_file", "write_file", "group_create_child", "group_workspace_status", "group_workspace_merge"]}
        ]
    });
    let applied = dev_group::resolve_open_presets(&parsed, &listing).unwrap();
    let create = dev_group::build_create_params_with_presets(&parsed, &applied);
    assert_eq!(create["workspaceIsolationEnabled"], true);
    assert_eq!(
        create["members"][0]["overrides"]["writablePaths"],
        json!(["Docs/**", "*.md"])
    );

    let default_parsed = dev_group::parse_open_args(&args(
        "--title 统筹群 --workspace E:/repo --allow-worktree-children --owner 群主:general:coordinator-owner --member 规划员:general:coordinator-planner",
    ))
    .unwrap();
    let default_applied = dev_group::resolve_open_presets(&default_parsed, &listing).unwrap();
    let default_create = dev_group::build_create_params_with_presets(&default_parsed, &default_applied);
    assert_eq!(
        default_create["members"][0]["overrides"]["writablePaths"],
        json!(["openspec/**", "Docs/**", "docs/**", "*.md"])
    );

    let mg = dev_group::parse_workspace_merge_args(&args(
        "--group g-1 --message merge-feat --auto-start-background",
    ))
    .unwrap();
    assert_eq!(mg.group, "g-1");
    assert_eq!(mg.message.as_deref(), Some("merge-feat"));
    assert!(mg.auto_start_background);
    assert!(dev_group::parse_workspace_merge_args(&args("")).is_err());
}

#[test]
fn daily_shutdown_guard_decision_and_switch_stripping() {
    // 默认 profile（未传 --profile）解析为 daily 时不带开关同样拒绝。
    let denied =
        input_error(check_daily_shutdown("call", "core.shutdown", "daily", false).unwrap_err());
    for needle in [
        "日常正式版",
        "桌面窗口或托盘",
        "人类用户",
        "--allow-daily-shutdown",
        "外部 Agent",
        "关闭",
        "重启",
    ] {
        assert!(denied.contains(needle), "拒绝文案缺少「{needle}」：{denied}");
    }

    // 显式放行：daily + --allow-daily-shutdown 不拒绝。
    check_daily_shutdown("call", "core.shutdown", "daily", true).unwrap();
    // dev / test 无需该开关，保持原行为。
    check_daily_shutdown("call", "core.shutdown", "dev", false).unwrap();
    check_daily_shutdown("call", "core.shutdown", "test", false).unwrap();
    // daily 其它方法与离线 methods 帮助不触发守卫。
    check_daily_shutdown("call", "core.ping", "daily", false).unwrap();
    check_daily_shutdown("methods", "core.shutdown", "daily", false).unwrap();

    // --allow-daily-shutdown 在 call 之前被剥离，其余参数解析结果不变。
    let without = profile::Options::parse(&args("--profile daily --port 1")).unwrap();
    let (cleaned, allow) = strip_allow_daily_shutdown(&args(
        "--profile daily --port 1 --allow-daily-shutdown call core.shutdown --empty",
    ))
    .unwrap();
    assert!(allow);
    let index = cleaned.iter().position(|s| is_subcommand(s)).unwrap();
    assert_eq!(cleaned[..index], args("--profile daily --port 1")[..]);
    let parsed = profile::Options::parse(&cleaned[..index]).unwrap();
    assert_eq!(format!("{parsed:?}"), format!("{without:?}"));
    // 子命令之后的同名参数不被当作开关。
    let (cleaned, allow) = strip_allow_daily_shutdown(&args(
        "--profile daily call core.shutdown --allow-daily-shutdown --empty",
    ))
    .unwrap();
    assert!(!allow);
    assert_eq!(
        cleaned,
        args("--profile daily call core.shutdown --allow-daily-shutdown --empty")
    );
    // 重复传入按输入错误处理。
    assert!(matches!(
        strip_allow_daily_shutdown(&args(
            "--allow-daily-shutdown --profile daily --allow-daily-shutdown call core.shutdown --empty"
        )),
        Err(Error::Input(_))
    ));
}

#[tokio::test]
async fn daily_shutdown_call_is_rejected_before_stdin_or_connection() {
    // 1. 显式 --profile daily call core.shutdown --empty（不带开关）：连接前拒绝。
    let mut target: Option<String> = None;
    let error = run(&args("--profile daily call core.shutdown --empty"), &mut target)
        .await
        .unwrap_err();
    let message = input_error(error);
    for needle in ["日常正式版", "桌面窗口或托盘", "--allow-daily-shutdown"] {
        assert!(message.contains(needle), "拒绝文案缺少「{needle}」：{message}");
    }
    assert!(target.is_none(), "拒绝时不得解析出连接目标");

    // 2. daily + --config（并显式 --port 1，杜绝任何真实端口风险）同样在连接前拒绝。
    let tmp_config = std::env::temp_dir().join(format!(
        "aliasagent-daily-shutdown-config-{}.json",
        uuid::Uuid::new_v4()
    ));
    std::fs::write(&tmp_config, "{}").unwrap();
    let mut target: Option<String> = None;
    let cmd = vec![
        "--profile".to_owned(),
        "daily".to_owned(),
        "--config".to_owned(),
        tmp_config.display().to_string(),
        "--port".to_owned(),
        "1".to_owned(),
        "call".to_owned(),
        "core.shutdown".to_owned(),
        "--empty".to_owned(),
    ];
    let error = run(&cmd, &mut target).await.unwrap_err();
    let message = input_error(error);
    assert!(message.contains("--allow-daily-shutdown"), "{message}");
    assert!(target.is_none());
    let _ = std::fs::remove_file(&tmp_config);

    // 3. methods core.shutdown 离线帮助不触发守卫。
    let mut target: Option<String> = None;
    assert_eq!(
        run(&args("--profile daily methods core.shutdown"), &mut target)
            .await
            .unwrap(),
        0
    );
    assert!(target.is_none());

    // 4. 环境选项区在 call 前接受 --allow-daily-shutdown（用离线子命令验证剥离）。
    let mut target: Option<String> = None;
    assert_eq!(
        run(
            &args("--profile daily --allow-daily-shutdown methods core.shutdown"),
            &mut target
        )
        .await
        .unwrap(),
        0
    );
    assert!(target.is_none());
    assert!(matches!(
        run(
            &args("--allow-daily-shutdown --allow-daily-shutdown methods core.shutdown"),
            &mut target
        )
        .await,
        Err(Error::Input(_))
    ));
}

#[test]
fn usage_documents_daily_shutdown_guard_and_switch() {
    let text = usage();
    assert!(text.contains("[--allow-daily-shutdown] call NAME"));
    assert!(text.contains("日常正式版"));
    assert!(text.contains("桌面窗口或托盘"));
    assert!(text.contains("退出码 2"));
    assert!(text.contains("--profile dev 与 --profile test"));
}

#[test]
fn external_guide_forbids_external_agent_shutdown_for_all_profiles() {
    for profile in ["daily", "dev", "test"] {
        let prompt = external_guide::render_external_agent_prompt("1.9.0", profile);
        assert!(
            prompt.contains("禁止任何外部 Agent 关闭或重启运行中的 AliasAgent"),
            "{profile} 提示词缺少关停禁令"
        );
        assert!(prompt.contains("桌面窗口或托盘"), "{profile}");
        assert!(prompt.contains("退出码 `2`"), "{profile}");
        assert!(prompt.contains("--allow-daily-shutdown"), "{profile}");
        assert!(prompt.contains("外部 Agent 不得使用该开关绕过"), "{profile}");
    }
}

#[tokio::test]
async fn dev_group_wait_and_resume_enforce_hard_timeout_and_return_exit_5() {
    // 1. Slow initial resolve_receipt exceeding timeout_ms -> hard timeout exit code 5, timedOut=true.
    let key = dev_group::ReceiptKey::Explicit {
        client_request_id: Some("req-slow-init".into()),
        request_id: None,
    };
    let (code1, out1) = dev_group::wait_for_delegation_with(
        "G1",
        "caller-1",
        &key,
        Some("srv-init-1".into()),
        120,
        || {},
        |_action, _input| async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            Ok(json!({"status": "running"}))
        },
    )
    .await
    .unwrap();
    assert_eq!(code1, 5);
    assert_eq!(out1["timedOut"], true);
    assert_eq!(out1["clientRequestId"], "req-slow-init");
    assert_eq!(out1["requestId"], "srv-init-1");

    // 2. Normal poll timeout when delegation stays running -> exit code 5, timedOut=true.
    let (code2, out2) = dev_group::wait_for_delegation_with(
        "G1",
        "caller-1",
        &key,
        Some("srv-poll-1".into()),
        180,
        || {},
        |action, _input| async move {
            match action {
                "receipt" => Ok(json!({
                    "clientRequestId": "req-slow-init",
                    "requestId": "srv-poll-1",
                    "clientSendId": "send-poll-1",
                    "status": "running"
                })),
                "events" => {
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                    Ok(json!({"events": [], "cursor": "p:0"}))
                }
                other => panic!("unexpected action {other}"),
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(code2, 5);
    assert_eq!(out2["timedOut"], true);
    assert_eq!(out2["status"], "running");

    // 3. run_resume_with from resumable failed state where new delegation stays running -> exit code 5.
    let resume_args = dev_group::ResumeArgs {
        group: "G1".into(),
        caller_id: Some("caller-1".into()),
        client_request_id: "req-resume-timeout".into(),
        previous_request_id: None,
        note: None,
        timeout_ms: 180,
        dry_run: false,
        auto_start_background: false,
    };
    let (code3, out3) = dev_group::run_resume_with(
        &resume_args,
        |method, _params| async move {
            match method {
                "group.chain" => Ok(json!({
                    "status": "failed",
                    "rounds": 1,
                    "triggerSeq": 5,
                    "stopReason": "error",
                    "error": "prior failure",
                    "runningMemberIds": [],
                    "runningSteps": [],
                    "backgroundJobs": [],
                    "steps": []
                })),
                "group.work.list" => Ok(json!({
                    "work": [{"id": "W1", "title": "task", "state": "open", "runner": null, "updatedAt": 1}],
                    "pendingDirectOperations": []
                })),
                other => panic!("unexpected rpc {other}"),
            }
        },
        |action, _input| async move {
            match action {
                "delegate" => Ok(json!({"requestId": "srv-resume-99", "status": "accepted"})),
                "receipt" => Ok(json!({
                    "clientRequestId": "req-resume-timeout",
                    "requestId": "srv-resume-99",
                    "clientSendId": "send-resume-99",
                    "status": "running"
                })),
                "events" => {
                    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
                    Ok(json!({"events": [], "cursor": "p:0"}))
                }
                other => panic!("unexpected action {other}"),
            }
        },
        || {},
    )
    .await
    .unwrap();
    assert_eq!(code3, 5);
    assert_eq!(out3["timedOut"], true);
}

#[tokio::test]
async fn dev_group_status_falls_back_to_persisted_task_failure_when_chain_error_empty() {
    let report = dev_group::collect_status_with(
        "G-fail",
        Some("req-402"),
        None,
        Some("caller-1"),
        |method, params| async move {
            match method {
                "group.chain" => Ok(json!({
                    "status": "idle",
                    "rounds": 0,
                    "triggerSeq": null,
                    "stopReason": null,
                    "error": null,
                    "runningMemberIds": [],
                    "runningSteps": [],
                    "backgroundJobs": [],
                    "steps": []
                })),
                "group.work.list" => Ok(json!({"work": [], "pendingDirectOperations": []})),
                "group.delegation.get" => Ok(json!({
                    "requests": [{
                        "requestId": "req-402",
                        "clientRequestId": "ck-402",
                        "clientSendId": "send-402",
                        "groupId": "G-fail",
                        "participantId": "p1",
                        "status": "failed",
                        "operation": "send",
                        "callerId": "caller-1",
                        "sourceKind": "independent",
                        "createdAt": 1
                    }]
                })),
                "group.task.get" => {
                    assert_eq!(params["clientSendId"], "send-402");
                    Ok(json!({
                        "groupId": "G-fail",
                        "clientSendId": "send-402",
                        "status": "failed",
                        "stopReason": "member_failed",
                        "receipt": {
                            "status": "failed",
                            "result": {
                                "status": "failed",
                                "reasonCode": "provider_rate_limited",
                                "retryable": true,
                                "error": "[openai / gpt-5] HTTP 429"
                            }
                        },
                        "steps": [
                            {
                                "stepId": "step-1",
                                "attemptId": "att-1",
                                "status": "failed",
                                "reasonCode": "provider_rate_limited",
                                "retryable": true,
                                "provider": "openai",
                                "model": "gpt-5",
                                "error": "[openai / gpt-5] HTTP 429"
                            },
                            {
                                "stepId": "step-1",
                                "attemptId": "att-2",
                                "status": "failed",
                                "reasonCode": "provider_billing_exhausted",
                                "retryable": false,
                                "provider": "deepseek",
                                "model": "deepseek-chat",
                                "error": "[deepseek / deepseek-chat] gateway code=1 stop=error: provider_billing_exhausted (HTTP 402)"
                            }
                        ],
                        "publicMessages": [],
                        "toolSummaries": [],
                        "workEvents": [],
                        "nextCursor": null
                    }))
                }
                other => panic!("unexpected rpc {other}"),
            }
        },
    )
    .await
    .unwrap();

    // Must backfill from the LATEST retried failed step (402), not stale receipt (429)!
    assert_eq!(report["task"]["reasonCode"], "provider_billing_exhausted");
    assert_eq!(report["task"]["retryable"], false);
    assert_eq!(report["task"]["provider"], "deepseek");
    assert_eq!(report["task"]["model"], "deepseek-chat");
    assert_eq!(report["chain"]["reasonCode"], "provider_billing_exhausted");
    assert_eq!(report["chain"]["errorCode"], "provider_billing_exhausted");
    assert_eq!(report["chain"]["retryable"], false);
    assert_eq!(report["chain"]["provider"], "deepseek");
    assert_eq!(report["chain"]["model"], "deepseek-chat");
    assert!(report["chain"]["error"].as_str().unwrap().contains("HTTP 402"));
}
