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
    let index=expected.iter().position(|m|*m=="attachment.upload").unwrap();
    expected.splice(index..index,["video.capability","videoAnalysis.setDefault","audio.import","audio.play","audio.inspect","music.cancel","music.overview","music.section","music.compare","music.play","music.notes","music.parts","music.midi","audio.edit","audio.versions","audio.export","audio.cancel","audio.preview","audio.range","audio.overview","audio.capabilities","video.upload", "video.upload.begin", "video.upload.part", "video.upload.finish", "video.upload.abort", "video.inspect", "video.read", "video.remove", "video.overview", "video.frames","group.draft.attachVideo","group.draft.importVideo"]);
    let position = expected.iter().position(|m| *m == "group.list").unwrap();
    expected.splice(
        position..position,
        [
            "group.child.create",
            "group.parent.set",
            "group.participant.grant",
            "group.participant.revoke",
            "group.owner.transfer",
            "group.delegation.get",
        ],
    );
    let index = expected
        .iter()
        .position(|m| *m == "context.detail")
        .unwrap();
    expected.splice(index..index, ["context.usage.list","context.retention.get","context.retention.set","context.retention.list","context.source.read"]);
    let index = expected.iter().position(|m| *m == "workspace.listDirs").unwrap();
    expected.splice(index..index, ["workspace.inspect","codex.auth.status","codex.auth.start","codex.auth.cancel","codex.auth.logout"]);
    let index = expected.iter().position(|m| *m == "template.list").unwrap();
    expected.splice(
        index..index,
        ["compactionStyle.save", "compactionStyle.delete"],
    );
    let index=expected.iter().position(|m|*m=="config.save").unwrap();
    expected.insert(index,"command.setGrace");
    let index=expected.iter().position(|m|*m=="imageGeneration.setDefault").unwrap();
    expected.insert(index,"videoGeneration.setDefault");
    let index=expected.iter().position(|m|*m=="browser.screenshot").unwrap()+1;
    expected.splice(index..index,["videoGeneration.list","videoGeneration.get","videoGeneration.cancel","videoGeneration.resume"]);
    let index=expected.iter().position(|m|*m=="mcp.status").unwrap();
    expected.splice(index..index,["mcp.register","mcp.unregister"]);
    let create=expected.iter().position(|m|*m=="group.create").unwrap();
    expected.insert(create+1,"group.create.status");
    #[cfg(feature = "mobile-fixture")]
    expected.push("workspace.paired");
    let i=expected.iter().position(|m|*m=="group.participant.grant").unwrap();
    expected.splice(i..i,["caller.register","caller.list","caller.revoke"]);
    assert_eq!(actual, expected);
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
