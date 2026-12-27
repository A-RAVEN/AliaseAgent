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

    // Default mode exposes exact 9 canonical tools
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
            "aliasagent_dev_group_delegate_wait",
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

    // Calling a dev_group tool under --participant-only is rejected with -32601
    let denied = mcp_server::handle_rpc(
        None,
        true,
        &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"aliasagent_dev_group_open","arguments":{"title":"x","owner":{"name":"a","templateName":"general"}}}}),
    )
    .await
    .unwrap();
    assert_eq!(denied["error"]["code"], -32601);
}
