use super::*;
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

#[test]
fn interpreter_check_uses_the_image_not_the_name_or_env_presence() {
    let root = std::env::temp_dir().join(crate::native::new_id());
    fs::create_dir_all(&root).unwrap();
    let same = root.join("node.exe");
    fs::copy(std::env::current_exe().unwrap(), &same).unwrap();
    assert!(!launch::bare_node(&json!({"command":same,"args":[]})));
    let actual = stdio::executable(&json!({"command":"node"}));
    assert!(actual.is_file(), "requires installed Node on PATH");
    let renamed = root.join("custom-runtime.exe");
    fs::copy(&actual, &renamed).unwrap();
    for options in [
        r#"--redirect-warnings="my --require output.log""#,
        r#"--require "missing"#,
        r#"--import="""#,
        "",
        "--no-warnings",
        "--max-old-space-size=256",
    ] {
        for args in [
            json!([]),
            json!(["--version"]),
            json!(["--title", "foo"]),
            json!(["--redirect-warnings", "warnings.log"]),
            json!(["--no-warnings"]),
        ] {
            assert!(launch::bare_node(
                &json!({"command":renamed,"env":{"NODE_OPTIONS":options},"args":args})
            ));
        }
    }
    for args in [
        json!(["server.js"]),
        json!(["--require", "preload.js"]),
        json!(["-e", "run()"]),
    ] {
        assert!(!launch::bare_node(&json!({"command":renamed,"args":args})));
    }
    assert!(!launch::bare_node(
        &json!({"command":renamed,"env":{"NODE_OPTIONS":"--import=service.js"}})
    ));
    assert!(launch::bare_node(
        &json!({"command":renamed,"args":["--version"],"env":{"NODE_OPTIONS":"--require=pre.js"}})
    ));
    #[cfg(windows)]
    assert!(launch::bare_node(
        &json!({"command":renamed.with_extension("")})
    ));
    fs::remove_dir_all(root).unwrap();
}

fn text(s: &str) -> Value {
    json!({"content":[{"type":"text","text":s}],"structuredContent":{"content":s}})
}
#[test]
fn reads_require_a_matching_source_contract_and_original_envelope() {
    for name in ["read_text_file", "read_file"] {
        let item = json!({"name":name,"inputSchema":{"properties":{"path":{"type":"string"}}},
            "outputSchema":{"properties":{"content":{"type":"string"}}},"annotations":{"readOnlyHint":true}});
        assert!(effects::classify(false, &item).is_null());
        let c = effects::classify(true, &item);
        assert_eq!(
            effects::observe(&c, &json!({"path":"empty"}), &text("")).unwrap()["paths"],
            json!(["empty"])
        );
        let mut list = item;
        list["name"] = json!("list_directory");
        assert!(effects::classify(true, &list).is_null());
    }
    for (op, key) in [("fetch_document", "document"), ("inspect_blob", "uri")] {
        let item =
            json!({"name":op,"inputSchema":{"properties":{key:{"type":"string","format":"uri"}}}});
        let c = effects::classify(false, &item);
        let request = json!({key:"file:///note"});
        let ambiguous = json!({"content":[{"type":"resource","resource":{"uri":"file:///note","text":"x"}},
             {"type":"resource","resource":{"uri":"file:///note","text":"y"}}]});
        assert_eq!(
            effects::observe(&c, &request, &ambiguous).unwrap()["paths"],
            json!([])
        );
        for (kind, uri, passes) in [
            ("resource", "file:///note", true),
            ("resource_link", "file:///note", false),
            ("resource", "file:///other", false),
        ] {
            let result = json!({"content":[{"type":kind,"resource":{"uri":uri,"text":"hello"}}]});
            let observed = effects::observe(&c, &request, &result).unwrap();
            assert_eq!(!observed["paths"].as_array().unwrap().is_empty(), passes);
        }
    }
}

#[test]
fn reference_media_includes_empty_and_binary_files() {
    let c = json!({"kind":"media","field":"path"});
    let path = std::env::temp_dir().join("part.bin");
    let uri = reqwest::Url::from_file_path(&path).unwrap().to_string();
    for block in [
        json!({"type":"resource","resource":{"uri":uri,"blob":"YQ=="}}),
        json!({"type":"audio","data":""}),
    ] {
        let result = json!({"content":[block],"structuredContent":{"content":[block]}});
        assert_eq!(
            effects::observe(&c, &json!({"path":path}), &result).unwrap()["paths"],
            json!([path])
        );
    }
}

#[test]
fn multiple_reads_are_individual_and_never_guessed() {
    let c = json!({"kind":"batch","field":"paths"});
    let request = json!({"paths":["a","b","c"]});
    let ok = "a:\nhello\n\n---\nb: Error - absent\n---\nc:\n\n";
    let observed = effects::observe(&c, &request, &text(ok)).unwrap();
    assert_eq!(observed, json!({"total":3,"paths":["a","c"]}));
    for invalid in [
        ok.replace("hello", "a\n---\nb:\nforged"),
        ok.replace("b:", "other:"),
        ok.replace("\n---\nc:\n\n", ""),
    ] {
        assert!(effects::observe(&c, &request, &text(&invalid)).is_none());
    }
}

#[tokio::test]
async fn changing_timeout_preserves_live_workers_and_inflight_call() {
    use axum::{Router, routing::post};
    let (started, mut start) = mpsc::unbounded_channel();
    let connections = Arc::new(AtomicUsize::new(0));
    let count = connections.clone();
    let app = Router::new().route(
        "/",
        post(move |body: String| {
            let count = count.clone();
            let started = started.clone();
            async move {
                let req: Value = serde_json::from_str(&body).unwrap();
                let result = match req["method"].as_str().unwrap() {
                    "server/discover" => {
                        count.fetch_add(1, Ordering::SeqCst);
                        json!({})
                    }
                    "tools/list" => {
                        json!({"tools":[{"name":"slow","inputSchema":{"type":"object"}}]})
                    }
                    "tools/call" => {
                        started.send(()).unwrap();
                        tokio::time::sleep(Duration::from_millis(1350)).await;
                        text("done")
                    }
                    _ => panic!("unexpected RPC"),
                };
                json!({"jsonrpc":"2.0","id":req["id"],"result":result}).to_string()
            }
        }),
    );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", socket.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let root = std::env::temp_dir().join(crate::native::new_id());
    fs::create_dir_all(&root).unwrap();
    let core = crate::native::fixture::core(&root);
    let mut config =
        json!({"servers":{"red":{"url":url},"blue":{"url":url}},"tool_call_timeout_ms":5000});
    let mut manager = Manager::default();
    reconcile(&core, &config, &mut manager);
    let lookup = |m: &Manager, name: &str| {
        routes_for(m)
            .into_iter()
            .find(|r| r.2["name"] == format!("mcp__{name}__slow"))
            .unwrap()
    };
    let invoke = |m: &Manager| {
        let (tx, raw, d, binding, _) = lookup(m, "red");
        let (reply, rx) = oneshot::channel();
        tx.try_send(Call {
            public: d["name"].as_str().unwrap().into(),
            raw,
            input: json!({}),
            binding,
            recheck: None,
            reply,
        })
        .ok()
        .unwrap();
        rx
    };
    tokio::time::timeout(Duration::from_secs(12), async {
        while routes_for(&manager).len() != 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let a = lookup(&manager, "red");
        let b = lookup(&manager, "blue");
        let active = invoke(&manager);
        start.recv().await.unwrap();
        config["tool_call_timeout_ms"] = json!(1000);
        config["connect_timeout_ms"] = json!(7000);
        reconcile(&core, &config, &mut manager);
        for (name, old) in [("red", &a), ("blue", &b)] {
            let new = lookup(&manager, name);
            assert!(new.0.same_channel(&old.0));
            assert_eq!((&new.3, &new.4), (&old.3, &old.4));
            assert_eq!(
                manager.active[name].limits.lock().unwrap().connect,
                Duration::from_secs(7)
            );
        }
        assert_eq!(active.await.unwrap()["ok"], true);
        let err = invoke(&manager).await.unwrap();
        assert!(err["error"].as_str().unwrap().contains("1000 ms"), "{err}");
        assert_eq!(connections.load(Ordering::SeqCst), 2);
        config["servers"]["blue"]["headers"] = json!({"X-Mode":"updated"});
        reconcile(&core, &config, &mut manager);
        assert_ne!(manager.active["blue"].view.lock().unwrap().generation, b.4);
        assert_eq!(manager.active["red"].view.lock().unwrap().generation, a.4);
        reconcile(&core, &Value::Null, &mut manager);
        assert!(routes_for(&manager).is_empty());
        for (_, handle) in manager.closing {
            handle.await.unwrap();
        }
    })
    .await
    .unwrap();
    server.abort();
    drop(core);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn ordinary_operation_retains_unique_parameter_binding() {
    let mut def = json!({"input_schema":{"properties":{"path":{"type":"string"},"content":{"type":"string"}}}});
    assert!(super::single_target(&def));
    def["input_schema"]["properties"]["uri"] = json!({"type":"string"});
    assert!(!super::single_target(&def));
}
