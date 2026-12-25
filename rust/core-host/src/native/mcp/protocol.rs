use super::*;
use std::collections::HashSet;

pub(super) const MODERN: &str = "2026-07-28";
const LEGACY: &str = "2025-06-18";
#[derive(Debug, Default)]
pub(super) struct Failure {
    pub message: String,
    pub status: Option<u16>,
    pub timeout: bool,
    pub code: Option<i64>,
    pub data: Value,
}
impl Failure {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            ..Self::default()
        }
    }
}
enum Transport {
    Stdio(stdio::Pipe),
    Http(http::Streamable),
    #[cfg(test)]
    Script(std::collections::VecDeque<(&'static str, Value)>),
}
pub(super) struct Connection {
    transport: Transport,
    pub(super) limits: Deadlines,
    next_id: u64,
    pub version: &'static str,
    pub probe_timed_out: bool,
    filesystem: bool,
}

fn client() -> Value {
    json!({"name":"AliasAgent","version":"1.0.0"})
}

fn envelope(id: u64, method: &str, mut params: Value, version: &str) -> Value {
    if version == MODERN || method == "server/discover" {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion":MODERN,
            "io.modelcontextprotocol/clientCapabilities":{},
            "io.modelcontextprotocol/clientInfo":client()
        });
    }
    let mut request = json!({"jsonrpc":"2.0","id":id,"method":method});
    if params.as_object().is_some_and(|m| !m.is_empty()) {
        request["params"] = params
    }
    request
}
fn decode(v: Value, id: u64) -> Result<Value, Failure> {
    if v["id"] != id {
        return Err(Failure::new("响应 id 不匹配"));
    }
    let e = &v["error"];
    if e.is_object() {
        let code = e["code"].as_i64();
        let msg = e["message"].as_str().unwrap_or("(no message)");
        return Err(Failure {
            message: format!(
                "{} {msg}",
                code.map(|x| x.to_string()).as_deref().unwrap_or("?")
            ),
            code,
            data: e["data"].clone(),
            ..Default::default()
        });
    }
    if !v["result"].is_object() {
        return Err(Failure::new(format!("响应没有 result 或 error (id={id})")));
    }
    Ok(v["result"].clone())
}
fn modern(supported: &Value) -> Result<&'static str, String> {
    if supported
        .as_array()
        .is_some_and(|a| !a.iter().any(|v| v == MODERN))
    {
        Err(format!(
            "协议版本不兼容，服务端支持 {supported}，本端支持 {MODERN}"
        ))
    } else {
        Ok(MODERN)
    }
}

impl Connection {
    pub fn new(core: &Core, name: &str, config: &Value, limits: Deadlines) -> Result<Self, String> {
        let transport = if config["url"].is_string() {
            Transport::Http(http::Streamable::new(config, limits.connect)?)
        } else {
            Transport::Stdio(stdio::Pipe::spawn(core, name, config)?)
        };
        Ok(Self {
            transport,
            limits,
            next_id: 1,
            probe_timed_out: false,
            filesystem: super::launch::filesystem(config),
            version: "",
        })
    }
    pub async fn disconnected(this: &mut Option<Self>) -> String {
        if let Some(Self {
            transport: Transport::Stdio(pipe),
            ..
        }) = this
        {
            return pipe.disconnected().await;
        }
        std::future::pending().await
    }
    pub async fn close(self) {
        if let Transport::Stdio(pipe) = self.transport {
            pipe.close(self.limits.shutdown).await
        }
    }
    async fn send(&mut self, request: &Value) -> Result<Value, Failure> {
        match &mut self.transport {
            Transport::Stdio(pipe) => pipe.send(request).await,
            Transport::Http(http) => http.send(request, self.version).await,
            #[cfg(test)]
            Transport::Script(script) => {
                let (expected, mut response) =
                    script.pop_front().expect("unexpected duplicate request");
                assert_eq!(request["method"], expected);
                if expected == "server/discover" && response.is_null() {
                    return std::future::pending().await;
                }
                if let Some(delay) = response["testDelay"].as_u64() {
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                }
                if !request["id"].is_null() {
                    response["id"] = request["id"].clone();
                }
                if expected == "tools/call" {
                    assert_eq!(request["params"]["name"], "read/raw");
                    assert_eq!(request["params"]["arguments"], json!({"sample":true}));
                }
                if expected == "tools/list" && request["params"].get("cursor").is_some() {
                    assert_eq!(request["params"]["cursor"], "second");
                }
                Ok(response)
            }
        }
    }
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, Failure> {
        let timeout = if method == "tools/call" {
            self.limits.call
        } else {
            Some(self.limits.connect)
        };
        let id = self.next_id;
        self.next_id += 1;
        let req = envelope(id, method, params, self.version);
        let response = match timeout {
            Some(limit) => tokio::time::timeout(limit, self.send(&req))
                .await
                .map_err(|_| Failure {
                    timeout: true,
                    message: format!("{method} 请求在 {} ms 内没有响应", limit.as_millis()),
                    ..Default::default()
                })??,
            None => self.send(&req).await?,
        };
        decode(response, id)
    }
    async fn negotiate(&mut self) -> Result<(), String> {
        let probe = match self.request("server/discover", json!({})).await {
            Ok(discovery) => {
                self.version = modern(&discovery["supportedVersions"])?;
                return Ok(());
            }
            Err(e) if matches!(e.status, Some(401 | 403)) => return Err(e.message),
            Err(e) if e.code == Some(-32022) => {
                self.version = modern(&e.data["supported"])?;
                return Ok(());
            }
            Err(e) => {
                self.probe_timed_out = e.timeout;
                e.message
            }
        };
        let response = self
            .request(
                "initialize",
                json!({"protocolVersion":LEGACY,"capabilities":{},"clientInfo":client()}),
            )
            .await
            .map_err(|e| {
                format!(
                    "server/discover 失败 {probe}，initialize 失败 {}",
                    e.message
                )
            })?;
        self.version = match response["protocolVersion"].as_str() {
            Some(LEGACY) => LEGACY,
            Some("2025-11-25") => "2025-11-25",
            v => {
                return Err(format!(
                    "协议版本不兼容，服务端选择 {}，本端支持 {LEGACY}, 2025-11-25",
                    v.unwrap_or("(缺失)")
                ));
            }
        };
        let notice = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        tokio::time::timeout(self.limits.connect, self.send(&notice))
            .await
            .map_err(|_| "notifications/initialized 超时")?
            .map_err(|e| e.message)?;
        Ok(())
    }
    pub async fn discover(&mut self, name: &str) -> Result<Vec<Tool>, String> {
        self.negotiate().await?;
        let mut items = vec![];
        let mut seen = HashSet::new();
        let mut params = json!({});
        loop {
            let mut page = self
                .request("tools/list", params)
                .await
                .map_err(|e| e.message)?;
            match &mut page["tools"] {
                Value::Array(a) => items.append(a),
                _ => return Err("tools/list 返回的 tools 不是数组".into()),
            }
            if page["nextCursor"].is_null() {
                break;
            }
            let next = page["nextCursor"].as_str().filter(|s| !s.trim().is_empty())
                .ok_or("tools/list 返回了无效游标")?;
            if !seen.insert(next.to_owned()) {
                return Err("tools/list 返回了重复游标".into());
            }
            params = json!({"cursor":next});
        }
        let mut tools=tools::translate(name, matches!(self.transport, Transport::Http(_)), &items)?;
        for tool in &mut tools {
            if let Some(item)=items.iter().find(|v|v["name"]==tool.raw) {
                let capability=super::effects::classify(self.filesystem,item);
                if !capability.is_null() {tool.definition["_receipt"]=capability;}
            }
        }
        Ok(tools)
    }
    pub async fn invoke(&mut self, raw: &str, input: &Value) -> Result<Value, Failure> {
        self.request("tools/call", json!({"name":raw,"arguments":input}))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn script(calls: Vec<(&'static str, Value)>) -> Connection {
        Connection {
            filesystem:false,
            transport: Transport::Script(calls.into()),
            limits: Deadlines::read(&json!({})),
            next_id: 1,
            probe_timed_out: false,
            version: "",
        }
    }

    #[tokio::test]
    async fn mcp_http_rejection_stops_on_headers_without_auth_fallback() {
        use axum::{Router, body::Body, http::StatusCode, routing::post};
        use std::sync::atomic::{AtomicUsize, Ordering};
        for code in [401, 403, 404] {
            let requests = Arc::new(AtomicUsize::new(0));
            let count = requests.clone();
            let app = Router::new().route("/", post(move || {
                count.fetch_add(1, Ordering::SeqCst);
                async move {
                    let body = futures_util::stream::pending::<Result<String, std::io::Error>>();
                    (StatusCode::from_u16(code).unwrap(), Body::from_stream(body))
                }
            }));
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let cfg = json!({"url":format!("http://{}/",socket.local_addr().unwrap())});
            let server = tokio::spawn(async move { axum::serve(socket,app).await.unwrap() });
            let mut conn = script(vec![]);
            conn.transport = Transport::Http(http::Streamable::new(&cfg, conn.limits.connect).unwrap());
            tokio::time::timeout(Duration::from_secs(3), async {
                if code != 404 {
                    let err = conn.negotiate().await.unwrap_err();
                    assert!(err.contains(&code.to_string()));
                    assert_eq!(requests.load(Ordering::SeqCst), 1);
                }
                let err = conn.invoke("append", &json!({})).await.unwrap_err();
                assert_eq!(err.status, Some(code));
                assert_eq!(requests.load(Ordering::SeqCst), if code == 404 {1} else {2});
            }).await.unwrap();
            server.abort();
            let _ = server.await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn mcp_long_call_only_honors_explicit_timeout() {
        for (cfg, success) in [
            (json!({}), true),
            (json!({"tool_call_timeout_ms":120000}), false),
            (json!({"tool_call_timeout_ms":900000}), true),
        ] {
            let mut c = script(vec![("tools/call",json!({"testDelay":701,"result":{"content":[]}}))]);
            c.limits = Deadlines::read(&cfg);
            let start = tokio::time::Instant::now();
            let r = c.invoke("read/raw",&json!({"sample":true})).await;
            assert_eq!(r.is_ok(), success);
            if let Err(e) = r {
                assert!(e.timeout && e.message.contains("120000"));
                assert_eq!(start.elapsed(), Duration::from_secs(120));
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn mcp_each_directory_page_has_a_fresh_wait() {
        for (cursor, success) in [(Value::Null,true),(json!("second"),false),(json!(3),false)] {
            let mut c = script(vec![
                ("server/discover",json!({"testDelay":50,"result":{}})),
                ("tools/list",json!({"testDelay":50,"result":{"tools":[{"name":"a","inputSchema":{}}],"nextCursor":"second"}})),
                ("tools/list",json!({"testDelay":50,"result":{"tools":[{"name":"b","inputSchema":{}}],"nextCursor":cursor}})),
            ]);
            let start=tokio::time::Instant::now();
            let r=c.discover("demo").await;
            assert!(start.elapsed() > c.limits.connect*2);
            assert_eq!(r.is_ok(),success);
            if let Ok(tools) = r { assert_eq!(tools.len(),2); }
        }
    }

    #[tokio::test]
    async fn mcp_rejects_null_or_missing_list() {
        for result in [json!({}),json!({"tools":null}),json!({"tools":[]})] {
            let mut c=script(vec![
                ("server/discover",json!({"error":{"code":-32601}})),
                ("initialize",json!({"result":{"protocolVersion":LEGACY}})),
                ("notifications/initialized", Value::Null),
                ("tools/list",json!({"result":result})),
            ]);
            assert_eq!(c.discover("list").await.is_ok(),result["tools"].is_array());
        }
    }
    #[tokio::test(start_paused=true)]
    async fn mcp_unanswered_probe_can_initialize() {
        let mut c = script(vec![
            ("server/discover", Value::Null),
            ("initialize",json!({"result":{"protocolVersion":LEGACY}})),
            ("notifications/initialized", Value::Null),
            ("tools/list",json!({"result":{"tools":[{"name":"ready","inputSchema":{}}]}})),
        ]);
        let start=tokio::time::Instant::now();
        let tools=tokio::time::timeout(c.limits.connect*2,c.discover("legacy")).await.unwrap().unwrap();
        assert_eq!(tools.len(),1);
        assert!(c.probe_timed_out);
        assert!(start.elapsed() >= c.limits.connect);
    }

    #[tokio::test]
    async fn rc2_mcp_legacy_fallback_pages_and_forwards_raw_name_once() {
        let mut conn = script(vec![
            (
                "server/discover",
                json!({"error":{"code":-32601,"message":"not supported"}}),
            ),
            (
                "initialize",
                json!({"result":{"protocolVersion":"2025-11-25"}}),
            ),
            ("notifications/initialized", Value::Null),
            (
                "tools/list",
                json!({"result":{"tools":[{"name":"z","inputSchema":{}}],"nextCursor":"second"}}),
            ),
            (
                "tools/list",
                json!({"result":{"tools":[{"name":"read/raw","inputSchema":{"type":"object"}}]}}),
            ),
            (
                "tools/call",
                json!({"error":{"code":-32000,"message":"rejected"}}),
            ),
        ]);
        let list = conn.discover("demo").await.unwrap();
        assert_eq!(conn.version, "2025-11-25");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].raw, "read/raw");
        assert_ne!(list[0].public, list[0].raw);
        assert_eq!(
            conn.invoke(&list[0].raw, &json!({"sample":true}))
                .await
                .unwrap_err()
                .code,
            Some(-32000)
        );
        assert!(matches!(&conn.transport,Transport::Script(rest) if rest.is_empty()));
    }
    #[tokio::test]
    async fn rc2_mcp_modern_rejects_repeated_cursor_without_replacing_last_generation() {
        let mut conn = script(vec![
            (
                "server/discover",
                json!({"result":{"supportedVersions":[MODERN]}}),
            ),
            (
                "tools/list",
                json!({"result":{"tools":[{"name":"new","inputSchema":{}}],"nextCursor":"second"}}),
            ),
            (
                "tools/list",
                json!({"result":{"tools":[],"nextCursor":"second"}}),
            ),
        ]);
        let mut last = Snapshot::initial("demo", &json!({"url":"x"}), Ok(true));
        last.connected(
            MODERN,
            tools::translate("demo", true, &[json!({"name":"stable","inputSchema":{}})]).unwrap(),
        );
        let reason = conn.discover("demo").await.unwrap_err();
        assert!(reason.contains("重复游标"));
        last.failed(&reason);
        assert_eq!(last.row["state"], "failed");
        assert_eq!(last.row["toolCount"], 0);
        assert_eq!(last.tools[0].raw, "stable");
    }

    #[test]
    fn discovery_probe_and_legacy_requests_differ() {
        let meta = envelope(1, "server/discover", json!({}), "")["params"]["_meta"].clone();
        assert_eq!(meta["io.modelcontextprotocol/protocolVersion"], MODERN);
        assert_eq!(meta["io.modelcontextprotocol/clientInfo"], client());
        assert!(
            envelope(2, "tools/list", json!({}), LEGACY)
                .get("params")
                .is_none()
        );
        let call = envelope(3, "tools/call", json!({"name":"raw !"}), MODERN);
        assert_eq!(call["params"]["name"], "raw !");
        assert_eq!(call["params"]["_meta"], meta);
        assert!(modern(&json!(["other"])).is_err());
        assert_eq!(modern(&Value::Null).unwrap(), MODERN);
    }
    #[test]
    fn reject_malformed_responses_and_surface_protocol_errors() {
        assert!(decode(json!({"id":4,"result":{}}), 3).is_err());
        assert!(decode(json!({"id":3,"result":null}), 3).is_err());
        let e=decode(json!({"id":3,"error":{"code":-32022,"message":"unsupported","data":{"supported":[MODERN]}}}),3).unwrap_err();
        assert_eq!(e.code, Some(-32022));
        assert_eq!(modern(&e.data["supported"]).unwrap(), MODERN);
    }
}
