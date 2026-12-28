use super::*;

#[test]
fn rc5_tool_discovery_hides_unavailable_groups_and_advertises_actual_providers() {
    let cfg = json!({"search":{"kimi":{"api_key":"search-secret"}},
        "providers":{"g":{"api_key":"session-secret","base_url":"https://example.org"}},
        "agent_types":{"general":{"provider":"g"}}});
    let mut calls = vec![];
    let catalog = discover(&cfg, |method, input| {
        calls.push(method.to_owned());
        Ok(match method {
            "ensure_search_infra" => {
                assert_eq!(input["session_model"]["api_key"], "session-secret");
                assert_eq!(input["session_model"]["base_url"], "https://example.org");
                assert_eq!(input["kimi"]["api_key"], "search-secret");
                json!({"ok":true})
            }
            "get_search_providers" => json!([
                {"name":"kimi","description":"Provider K","unexpected":"not-for-model"},
                {"name":"kimi"}, {"name":""},{"name":"zhipuai"}
            ]),
            "browser_available" => json!({"ok":true,"available":false}),
            _ => panic!("unexpected context or tool call: {method}"),
        })
    });
    assert_eq!(
        calls,
        vec![
            "ensure_search_infra",
            "get_search_providers",
            "browser_available"
        ]
    );
    assert!(catalog.get("web_fetch").is_some());
    assert!(catalog.get("browser_navigate").is_none());
    assert_eq!(
        catalog["web_search"]["input_schema"]["properties"]["providers"]["items"]["enum"],
        json!(["kimi", "zhipuai"])
    );
    assert!(
        catalog["web_search"]["description"]
            .as_str()
            .unwrap()
            .contains("Provider K")
    );
    assert!(!catalog.to_string().contains("secret"));
    assert!(!catalog.to_string().contains("not-for-model"));
}

#[test]
fn rc5_tool_discovery_fails_closed_per_feature_and_never_probes_a_chat_context() {
    for browser in [true, false] {
        let catalog = discover(&json!({}), |method, _| match method {
            "ensure_search_infra" => Err(RpcError::internal("unavailable")),
            "browser_available" => Ok(json!({"ok":true,"available":browser})),
            _ => panic!("unexpected {method}"),
        });
        for name in [
            "web_search",
            "group_route",
            "group_react",
            "mcp__server__tool",
        ] {
            assert!(catalog.get(name).is_none());
        }
        // web_fetch never depends on search backends.
        assert!(catalog.get("web_fetch").is_some());
        for name in [
            "browser_navigate",
            "browser_click",
            "browser_type",
            "browser_snapshot",
        ] {
            assert_eq!(catalog.get(name).is_some(), browser);
        }
        for name in [
            "read_file",
            "generate_image",
            "generate_video",
            "video_status",
            "video_cancel",
            "load_skill",
            "prompt_draft",
            "spawn_subagent",
        ] {
            assert!(catalog.get(name).is_some());
        }
    }
    let bad = discover(&json!({}), |method, _| match method {
        "ensure_search_infra" => Ok(json!({"ok":true})),
        "get_search_providers" => Ok(json!([null,{"name":" "} ])),
        "browser_available" => Ok(json!({"ok":false,"available":true})),
        _ => panic!("unexpected {method}"),
    });
    assert_eq!(bad, *BASE);
    // The cold-start catalog keeps web_fetch and hides web_search.
    assert!(BASE.get("web_fetch").is_some());
    assert!(BASE.get("web_search").is_none());
    assert!(BASE.get("browser_navigate").is_none());
}

#[test]
fn rc5_catalog_gate_keeps_ping_shutdown_and_independent_mcp_status_responsive() {
    for method in [
        "agent.send",
        "group.send",
        "session.imageCapability",
        "group.step.retry",
        "template.list",
        "template.patch",
        "template.save",
        "template.derive",
        "config.get",
    ] {
        assert!(requires_catalog(method, &json!({})));
    }
    for method in [
        "core.ping",
        "core.shutdown",
        "mcp.status",
        "agent.cancel",
        "send.status",
        "message.query",
    ] {
        assert!(!requires_catalog(method, &json!({})));
    }
    assert!(requires_catalog(
        "group.member.update",
        &json!({"overrides":{"toolsSubset":["web_search"]}})
    ));
    assert!(!requires_catalog(
        "group.member.update",
        &json!({"name":"甲"})
    ));
}

#[test]
fn bundled_input_contracts_cover_required_keys() {
    let defs: Value = serde_json::from_str(include_str!("../../tool_definitions.json")).unwrap();
    for (name, tool) in defs.as_object().unwrap() {
        assert_eq!(tool["name"], *name);
        assert!(tool["description"].as_str().is_some_and(|s| !s.is_empty()), "{name}");
        let schema = &tool["input_schema"];
        assert_eq!(schema["type"], "object", "{name}");
        for key in schema["required"].as_array().into_iter().flatten() {
            assert!(schema["properties"][key.as_str().unwrap()].is_object(), "{name} {key}");
        }
    }
}
