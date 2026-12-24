//! Local settings and the member tool share validation, write and discovery.
use super::*;
use crate::native::RpcError;

pub(super) fn safe_reason(reason: &str, launch: bool) -> &'static str {
    if reason.starts_with("无法启动命令") {
        "无法启动命令，请检查程序是否存在及执行权限"
    } else if reason.contains("超时") || reason.contains("timed out") {
        "MCP 发现超时"
    } else if reason.contains("协议版本") {
        "服务协议版本不兼容"
    } else if reason.contains("重复游标") {
        "工具目录返回重复游标，已停止发现"
    } else if reason.contains("无效游标") {
        "工具目录返回无效游标，已停止发现"
    } else if reason == "重连已取消" {
        "重连已取消"
    } else if reason.contains("tools/list") {
        "服务未能返回有效工具列表"
    } else if launch {
        "无法创建 MCP 连接，请检查传输配置"
    } else {
        "服务连接或握手失败，请检查服务地址和可用性"
    }
}

// Keep JSON-RPC error codes and ordinary failure details. The service
// can reflect configuration values, so strip supplied values before storage.
pub(super) fn diagnostic(config: &Value, code: Option<i64>, message: &str) -> String {
    let prefix = code.map(|id|format!("{id} ")).unwrap_or_default();
    let mut text = message.strip_prefix(&prefix).unwrap_or(message).to_owned();
    let mut values: Vec<_> = ["headers", "env"]
        .iter()
        .filter_map(|key| config[*key].as_object())
        .flat_map(|m| m.values())
        .filter_map(Value::as_str)
        .chain(
            config["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .chain(["url","command","cwd"].iter().filter_map(|k|config[*k].as_str()))
        .filter(|v| !v.is_empty())
        .collect();
    // Remove intact settings first. Rewriting a query value first would
    // leave the rest of the reflected URL in the diagnostic.
    values.sort_by_key(|v| std::cmp::Reverse(v.len()));
    for value in &values {
        text = text.replace(*value, "[redacted]");
    }
    let parsed = config["url"]
        .as_str()
        .and_then(|s| reqwest::Url::parse(s).ok());
    let mut keys: Vec<_> = ["headers","env"].iter()
        .filter_map(|k|config[*k].as_object()).flat_map(|o|o.keys().cloned()).collect();
    if let Some(url) = parsed {
        text = text.replace(url.as_str(), "[redacted]");
        if let Some(p) = url.password().filter(|v| !v.is_empty()) {
            text = text.replace(p, "[redacted]");
        }
        for (k, v) in url.query_pairs() {
            keys.push(k.into_owned());
            if !v.is_empty() {
                text = text.replace(v.as_ref(), "[redacted]");
            }
        }
    }
    // A short key such as "k" is not the k inside "Unknown".
    for key in keys.iter().filter(|s|!s.is_empty()){
        let ident=|ch:char|ch.is_alphanumeric()||ch=='_';
        let hits=text.match_indices(key).filter_map(|(at,_)|{
            (!text[..at].chars().next_back().is_some_and(ident) &&
            !text[at+key.len()..].chars().next().is_some_and(ident)).then_some(at)
        }).collect::<Vec<_>>();
        for at in hits.into_iter().rev(){text.replace_range(at..at+key.len(),"[redacted]");}
    }
    for v in values {
        if let Some(secret) = v
            .strip_prefix("Bearer ")
            .or_else(|| v.split_once('=').map(|p| p.1))
            && !secret.is_empty()
        {
            text = text.replace(secret, "[redacted]");
        }
    }
    prefix + &text.chars().take(1024).collect::<String>()
}

pub(super) fn parse(method: &str, params: &Value) -> Result<(String, Option<Value>), &'static str> {
    let name = params["name"].as_str().ok_or("name 必须是字符串")?;
    if !(1..=32).contains(&name.len()) || !name.bytes().all(tools::safe) {
        return Err("name 只允许 A-Za-z0-9_- 的 1..32 个字符");
    }
    let mut server = params.clone();
    let object = server.as_object_mut().ok_or("需要参数对象")?;
    object.remove("name");
    if method == "mcp_unregister" {
        if !object.is_empty() {
            return Err("注销只允许 name");
        }
        return Ok((name.into(), None));
    }
    if capability(method) != "mcp_register" {
        return Err("不支持的 MCP 操作");
    }
    registration_input::check(method,params).map_err(|_|"注册参数无效")?;
    if object.values().any(Value::is_null) {
        return Err("command、url、enabled、cwd、args、headers、env 均不接受 null");
    }
    let http = object.contains_key("url");
    validate(name, &server)?;
    for key in server.as_object().unwrap().keys() {
        if !match key.as_str() {
            "enabled" => true,
            "url" | "headers" => http,
            "command" | "args" | "env" | "cwd" => !http,
            _ => false,
        } {
            return Err(
                "传输字段无效，stdio 仅允许 command、args、env、cwd，HTTP 仅允许 url、headers",
            );
        }
    }
    if !http
        && (server["command"].as_str().unwrap().contains('\0')
            || server["cwd"].as_str().is_some_and(|v| v.contains('\0'))
            || server["args"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v.as_str().unwrap().contains('\0')))
            || server["env"].as_object().is_some_and(|m| {
                m.iter().any(|(k, v)| {
                    k.is_empty() || k.contains(['=', '\0']) || v.as_str().unwrap().contains('\0')
                })
            }))
    {
        return Err("command、cwd、args 或 env 含无效字符");
    }
    if http {
        http::Streamable::new(&server, Duration::from_secs(1))
            .map_err(|_| "url 或 headers 不是有效的 HTTP 配置")?;
    }
    Ok((name.into(), Some(server)))
}

// A generation is distinct from the durable trust fingerprint. Delete + add
// must invalidate an in-flight call even if every byte of config is identical.
fn receipt(name: &str, generation: &str) -> Option<Value> {
    let mgr = MANAGER.lock().unwrap();
    let changed = || Some(json!({"ok":true,"name":name,"state":"superseded","tools":[]}));
    let Some(s) = mgr.active.get(name) else {
        return changed();
    };
    let snap = s.view.lock().unwrap();
    if snap.generation != generation {
        return changed();
    }
    let state = snap.row["state"].as_str()?;
    if state == "connecting" {
        if s.task.as_ref().is_none_or(|task| task.is_finished()) {
            return Some(json!({"ok":true,"name":name,"state":"failed","error":"发现任务已退出","tools":[]}));
        }
        return None;
    }
    let mut answer = json!({"ok":true,"name":name,"state":state,"tools":[]});
    if state == "failed" {
        answer["error"] = snap.row["lastError"].clone();
    }
    if state == "connected" {
        drop(snap);
        let names: Vec<_> = routes_for(&mgr)
            .into_iter()
            .filter(|(_, _, _, _, g)| g == generation)
            .map(|(_, _, d, _, _)| d["name"].clone())
            .collect();
        answer["tools"] = json!(names);
    }
    Some(answer)
}

pub(in crate::native) async fn manage(
    core: &Core,
    method: &str,
    params: &Value,
    permit: impl FnOnce(&rusqlite::Connection) -> Result<(), RpcError> + Send,
) -> RpcResult {
    manage_recorded(core,method,params,permit,&mut None).await
}

// Keep the version captured while the config and database were locked.
// A lookup after discovery could bind a concurrent replacement to this call.
pub(in crate::native) async fn manage_recorded(
    core: &Core,
    method: &str,
    params: &Value,
    permit: impl FnOnce(&rusqlite::Connection) -> Result<(), RpcError> + Send,
    recorded: &mut Option<String>,
) -> RpcResult {
    if method == "mcp_list" {
        let mut result = status(core)?;
        result["ok"] = json!(true);
        return Ok(result);
    }
    if capability(method)=="mcp_register" {
        if let Err(feedback)=registration_input::check(method,params){return Ok(feedback);}
    }
    let (name, server) = match parse(method, params) {
        Ok(v) => v,
        Err(e) => return Ok(json!({"ok":false,"error":e,"saved":false,"code":"invalid_value","fields":registration_input::fields(params)})),
    };
    let removal = server.is_none();
    let generation = match store::edit_mcp(core, &name, server, permit) {
        Ok(g) => g,
        Err(e) => return Ok(error(e.message)),
    };
    *recorded = generation.clone();
    if removal {
        return Ok(json!({"ok":true,"name":name,"state":"removed"}));
    }
    let Some(generation) = generation else {
        return Ok(
            json!({"ok":true,"name":name,"state":"failed","error":"服务管理器已关闭","tools":[]}),
        );
    };
    loop {
        if let Some(mut v) = receipt(&name, &generation) {
            v["generation"]=json!(generation);
            v["saved"]=json!(true);
            return Ok(v);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};
    #[tokio::test]
    async fn mcp_invalid_fields_do_not_reach_registration(){
        let root=std::env::temp_dir().join(crate::native::new_id());
        fs::create_dir_all(&root).unwrap();
        let core=crate::native::fixture::core(&root);
        fs::write(&core.config,b"{}").unwrap();
        for (method,args,code) in [
            ("mcp_register",json!({"name":"a"}),"missing"),
            ("mcp_register_stdio",json!({"name":"a","command":"E:/NodeJS/node.exe","enabled":true,"cwd":"private","env":{}}),"missing"),
            ("mcp_register_stdio",json!({"name":"a","command":"E:\\NodeJS\\NODE.EXE","args":[]}),"missing"),
            ("mcp_register",json!({"name":"a","url":"hidden","command":"hidden"}),"conflict"),
            ("mcp_register_http",json!({"name":"a","url":"http://localhost","env":{"hidden":"hidden"}}),"transport"),
            ("mcp_register_stdio",json!({"name":"a","command":"hidden","args":"hidden"}),"type"),
            ("mcp_register_stdio",json!({"name":"a","command":"hidden","hidden":"hidden"}),"unknown_field"),
        ]{
            let res=manage(&core,method,&args,|_|panic!("write reached")).await.unwrap();
            assert_eq!(res["code"],code);
            assert_eq!(res["saved"],false);
            assert!(!res.to_string().contains("hidden"));
            assert_eq!(fs::read(&core.config).unwrap(),b"{}");
        }
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test(flavor="multi_thread",worker_threads=2)]
    #[ignore="dedicated manager, controlled loopback HTTP"]
    async fn mcp_http_registration_discovers_tools(){
        use axum::{body::Bytes,Router,routing::post};
        let root=std::env::temp_dir().join(crate::native::new_id());
        fs::create_dir_all(&root).unwrap();
        let core=crate::native::fixture::core(&root);
        fs::write(&core.config,b"{}").unwrap();
        let socket=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}/",socket.local_addr().unwrap());
        let app=Router::new().route("/",post(|raw:Bytes|async move{
            let p:Value=serde_json::from_slice(&raw).unwrap();
            let result=match p["method"].as_str().unwrap(){
                "server/discover"=>json!({"supportedVersions":[protocol::MODERN]}),
                "tools/list"=>json!({"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}),
                _=>panic!("unexpected method"),
            };
            ([("content-type","application/json")],json!({"jsonrpc":"2.0","id":p["id"],"result":result}).to_string())
        }));
        let server=tokio::spawn(async move{axum::serve(socket,app).await.unwrap()});
        let result=manage(&core,"mcp_register_http",&json!({"name":"fixture","url":url}),|_|Ok(())).await.unwrap();
        assert_eq!(result["state"],"connected","{result}");
        assert_eq!(result["tools"],json!(["mcp__fixture__echo"]));
        stop(&core).await;
        server.abort();
        let _=server.await;
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mcp_registration_input_and_secrets() {
        for valid in [
            json!({"command":"node","args":["-e","1"]}),
            json!({"command":"node","args":["./server"]}),
            json!({"command":"node","env":{"NODE_OPTIONS":"--import=setup"}}),
            json!({"command":"node","enabled":false}),
            json!({"command":"service","args":[]}),
        ]{
            let mut config=valid;
            config["name"]=json!("sample");
            assert!(parse("mcp_register_stdio",&config).is_ok());
        }
        assert!(parse("mcp_register",&json!({"name":"sample","command":"node"})).is_ok());
        for bad in [
            json!({"command":"p","url":"q"}),
            json!({"command":"p","env":{"a":1}}),
            json!({"command":"p","enabled":null}),
            json!({"command":"p","args":null}),
            json!({"url":"ftp://localhost"}),
            json!({"url":"http://localhost","cwd":"test"}),
            json!({"command":"p","headers":{}}),
            json!({"url":"https://localhost","headers":{"x":"\n"}}),
        ] {
            let mut v = bad;
            v["name"] = json!("file");
            assert!(parse("mcp_register", &v).is_err());
        }
        assert!(
            parse(
                "mcp_register",
                &json!({"name":"local","url":"http://localhost","headers":{"a":"ok"}})
            )
            .is_ok()
        );
        let mut call =
            json!({"name":"mcp_register","input":{"url":"private","env":{"k":"private"}}});
        redact_call(&mut call);
        assert!(!call.to_string().contains("private"));
        assert!(!safe_reason("server/discover private", false).contains("private"));
        let config = json!({"headers":{"authorization":"Bearer HOPE"},"env":{"k":"secret"},"url":"https://x/?key=PRIVATE"});
        let reflected = json!({"url":"https://example.test/private-route?hiddenKey=abc"});
        assert_eq!(diagnostic(&reflected, None,
            "failed https://example.test/private-route?hiddenKey=abc hiddenKey abc"),
            "failed [redacted] [redacted] [redacted]");
        let msg = diagnostic(&config, Some(-32602), "-32602 Unknown tool: x HOPE secret PRIVATE");
        assert_eq!(diagnostic(&json!({"args":["0"]}),Some(-32602),"-32602 Unknown tool: x0"),"-32602 Unknown tool: x[redacted]");
        assert!(
            msg.contains("-32602 Unknown tool: x")
                && !msg.contains("HOPE")
                && !msg.contains("secret")
                && !msg.contains("PRIVATE")
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "isolated settings manager"]
    async fn mcp_registration_template_lock_order() {
        let root = std::env::temp_dir().join(super::super::super::new_id());
        fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        fs::write(
            &core.config,
            json!({"providers":{},"agent_types":{"temp":{"provider":"p","model":"m"}}}).to_string(),
        )
        .unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let child = core.clone();
        let b = barrier.clone();
        let registration = tokio::spawn(async move {
            b.wait();
            manage(
                &child,
                "mcp_register",
                &json!({"name":"lock","command":"none","enabled":false}),
                |_| Ok(()),
            )
            .await
            .unwrap()
        });
        let child = core.clone();
        let delete = tokio::spawn(async move {
            barrier.wait();
            store::handle(&child, "template.delete", &json!({"templateName":"temp"}))
                .await
                .unwrap()
                .unwrap()
        });
        assert_eq!(registration.await.unwrap()["state"], "disabled");
        delete.await.unwrap();
        let after = store::load_config(&core).unwrap();
        assert!(after["agent_types"].get("temp").is_none());
        assert_eq!(after["mcp"]["servers"]["lock"]["enabled"], false);
        stop(&core).await;
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    // The process-wide manager must be isolated from other fixture cores.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "dedicated process with the actual filesystem MCP server"]
    async fn mcp_file_service() {
        let node = std::env::var("ALIAS_TEST_NODE").unwrap();
        let script = PathBuf::from(std::env::var_os("ALIAS_TEST_FS").unwrap());
        let root = std::env::temp_dir().join(super::super::super::new_id());
        let sample = root.join("sample");
        fs::create_dir_all(&sample).unwrap();
        let core = crate::native::fixture::core(&root);
        let marker = super::super::super::new_id();
        fs::write(sample.join(format!("{marker}.txt")), b"local").unwrap();
        let old = json!({"providers":{"old":{"api_key":"fixture","untouched":13}},"agent_types":{},"profile":{"note":"preserve"},"mcp":{"connect_timeout_ms":4000}});
        fs::write(&core.config, old.to_string()).unwrap();
        let add = json!({"name":"files","command":node,"args":[script,sample]});
        let del = json!({"name":"files"});
        let call = |method: &'static str, input: Value| {
            let core = core.clone();
            async move { manage(&core, method, &input, |_| Ok(())).await.unwrap() }
        };
        let denied = manage(&core, "mcp_register", &add, |_| {
            Err(RpcError::invalid("expired"))
        })
        .await
        .unwrap();
        assert_eq!(denied["ok"], false);
        assert_eq!(call("mcp_unregister", del.clone()).await["ok"], false);
        assert_eq!(fs::read_to_string(&core.config).unwrap(), old.to_string());
        let mut defs = json!([]);
        let mut names = vec!["mcp_register".into()];
        let mut template = json!({});
        refresh(&mut names, &mut template, &mut defs);
        let public = "mcp__files__list_directory";
        assert!(!names.iter().any(|n| n == public));
        let result = call("mcp_register", add.clone()).await;
        println!("first={result}");
        assert_eq!(result["state"], "connected");
        let saved: Value = serde_json::from_slice(&fs::read(&core.config).unwrap()).unwrap();
        assert_eq!(saved["providers"], old["providers"]);
        assert_eq!(saved["profile"], old["profile"]);
        assert_eq!(saved["mcp"]["connect_timeout_ms"], 4000);
        refresh(&mut names, &mut template, &mut defs);
        assert!(names.iter().any(|n| n == public));
        let initial = template["_mcpSources"][public].clone();
        let invoke = |v: Value| {
            let c = core.clone();
            let args = json!({"path":sample});
            async move {
                super::super::call(&c, public, &args, None, &v, None)
                    .await
                    .unwrap()
            }
        };
        let output = invoke(initial.clone()).await;
        println!("sample={marker} actual={output}");
        assert!(output["content"].as_str().unwrap().contains(&marker));
        let before = generation("files").unwrap();
        let changed = json!({"name":"files","command":node,"args":[script,sample],"env":{"ALIAS_TEST_BINDING":"private-123"}});
        let result = call("mcp_register", changed).await;
        assert_eq!(result["state"], "connected");
        assert!(!result.to_string().contains("private-123"));
        assert_eq!(receipt("files", &before).unwrap()["state"], "superseded");
        refresh(&mut names, &mut template, &mut defs);
        assert_ne!(initial[0], template["_mcpSources"][public][0]);
        assert_eq!(invoke(initial.clone()).await["ok"], false);
        call("mcp_unregister", del.clone()).await;
        refresh(&mut names, &mut template, &mut defs);
        assert!(!names.iter().any(|n| n == public));
        assert_eq!(invoke(initial.clone()).await["ok"], false);
        let concurrent = tokio::spawn(call("mcp_register", add.clone()));
        let settings = core.clone();
        let save = tokio::spawn(async move {
            store::handle(&settings, "command.setGrace", &json!({"graceMs":3000}))
                .await
                .unwrap()
                .unwrap()
        });
        assert_eq!(concurrent.await.unwrap()["state"], "connected");
        save.await.unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&core.config).unwrap()).unwrap();
        assert_eq!(saved["command"]["grace_ms"], 3000);
        assert_eq!(saved["mcp"]["servers"]["files"]["command"], node);
        refresh(&mut names, &mut template, &mut defs);
        assert_eq!(template["_mcpSources"][public][0], initial[0]);
        assert_ne!(template["_mcpSources"][public][1], initial[1]);
        assert_eq!(invoke(initial).await["ok"], false);
        assert_eq!(
            invoke(template["_mcpSources"][public].clone()).await["ok"],
            true
        );
        let disabled = call(
            "mcp_register",
            json!({"name":"files","command":node,"enabled":false}),
        )
        .await;
        assert_eq!(disabled["state"], "disabled");
        assert_eq!(disabled["tools"], json!([]));
        call("mcp_unregister", del).await;
        stop(&core).await;
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "isolated manager and real local node"]
    async fn mcp_legacy_deadline_and_supersession() {
        let node = std::env::var("ALIAS_TEST_NODE").unwrap();
        let root = std::env::temp_dir().join(super::super::super::new_id());
        fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        fs::write(
            &core.config,
            json!({"mcp":{"connect_timeout_ms":1000,"tool_call_timeout_ms":900000,"shutdown_timeout_ms":200}}).to_string(),
        )
        .unwrap();
        let call = |method: &'static str, input: Value| {
            let core = core.clone();
            async move { manage(&core, method, &input, |_| Ok(())).await.unwrap() }
        };
        let stale = tokio::spawn(call(
            "mcp_register",
            json!({"name":"files","command":node,"args":["-e","setInterval(()=>{},1000)"]}),
        ));
        tokio::time::timeout(Duration::from_secs(3), async {
            while generation("files").is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await
            }
        })
        .await
        .unwrap();
        let replacement = call(
            "mcp_register",
            json!({"name":"files","command":node,"enabled":false}),
        )
        .await;
        let prior = stale.await.unwrap();
        println!("first={prior} replacement={replacement}");
        assert_eq!(prior["state"], "superseded");
        assert_eq!(prior["tools"], json!([]));
        assert_eq!(replacement["state"], "disabled");
        // Local protocol fixture ignores the first probe exactly like an old server.
        let legacy = r#"require('readline').createInterface({input:process.stdin}).on('line',line=>{
            const r=JSON.parse(line);if(r.method==='server/discover'||!r.id)return;
            console.log(JSON.stringify({jsonrpc:'2.0',id:r.id,result:r.method==='initialize'?{protocolVersion:'2025-06-18'}:{tools:[]}}));
        });"#;
        let connected = call(
            "mcp_register",
            json!({"name":"files","command":node,"args":["-e",legacy]}),
        )
        .await;
        println!("legacy={connected}");
        assert_eq!(connected["state"], "connected");
        let saved = store::load_config(&core).unwrap();
        let current = status(&core).unwrap();
        assert_eq!(saved["mcp"]["tool_call_timeout_ms"], 900000);
        assert_eq!(current["timeouts"]["tool_call_timeout_ms"], 900000);
        assert_eq!(current["warnings"], json!([]));
        // A live local program deliberately provides no MCP response.
        let silent =
            json!({"name":"files","command":node,"args":["-e","setInterval(()=>{},1000)"]});
        let started = tokio::time::Instant::now();
        let result = call("mcp_register", silent).await;
        println!(
            "deadline={}ms result={result}",
            started.elapsed().as_millis()
        );
        assert_eq!(result["state"], "failed");
        assert!(
            result["error"]
                .as_str()
                .unwrap()
                .contains("探针超时 1000 ms")
        );
        assert!(
            result["error"]
                .as_str()
                .unwrap()
                .contains("initialize 失败")
        );
        assert!(started.elapsed() < Duration::from_secs(4));

        stop(&core).await;
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
}
