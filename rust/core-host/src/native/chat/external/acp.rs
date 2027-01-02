//! Official Antigravity CLI over ACP v1. The execution host owns the OS job.
//! Requests can be interrupted by server requests with the very same JSON id.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{env, path::Path, time::Duration};
use tokio::time::timeout;

fn candidates() -> Vec<PathBuf> {
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    if cfg!(windows) {
        if let Some(base) = env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(base).join("agy/bin"))
        }
    } else if let Some(base) = env::var_os("HOME") {
        dirs.push(PathBuf::from(base).join(".local/bin"))
    }
    dirs.into_iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(if cfg!(windows) { "agy.exe" } else { "agy" }))
        .filter(|p| p.is_file())
        .collect()
}
pub(crate) fn path() -> Option<PathBuf> {
    candidates().into_iter().next()
}
pub(crate) fn known(p: &Path) -> bool {
    p.is_absolute()
        && candidates().iter().any(|v| {
            v == p
                || (cfg!(windows)
                    && v.to_string_lossy()
                        .eq_ignore_ascii_case(&p.to_string_lossy()))
        })
}
async fn locate(provider: &Value, envs: &HashMap<String, String>) -> Result<PathBuf, RpcError> {
    let raw = provider["command"].as_str().unwrap_or("").trim();
    let explicit = !matches!(raw, "" | "agy");
    let paths = if explicit {
        vec![PathBuf::from(raw)]
    } else {
        candidates()
    };
    for p in paths {
        if !p.is_absolute() || !p.is_file() {
            continue;
        }
        let mut cmd = tokio::process::Command::new(&p);
        cmd.arg("--version")
            .env_clear()
            .envs(envs)
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        if let Ok(Ok(v)) = timeout(Duration::from_secs(5), cmd.output()).await
            && v.status.success()
            && (!v.stdout.is_empty() || !v.stderr.is_empty())
        {
            return Ok(p);
        }
    }
    Err(failed(if explicit {
        "指定的 Antigravity 命令未通过 --version，请检查 agy 的绝对路径"
    } else {
        "未找到可用的 Antigravity CLI，请安装 agy 并运行 agy acp --help。桌面 App 不包含该命令"
    }))
}

fn setting(p: &Value, key: &str, range: std::ops::RangeInclusive<u64>, default: u64) -> Duration {
    Duration::from_millis(
        p[key]
            .as_u64()
            .filter(|n| range.contains(n))
            .unwrap_or(default),
    )
}

fn options<'a>(session: &'a Value, id: &str) -> Option<&'a Value> {
    session["configOptions"]
        .as_array()?
        .iter()
        .find(|c| c["id"] == id)
}
fn flatten(v: &Value) -> Vec<&Value> {
    let mut flat = vec![];
    for opt in v.as_array().into_iter().flatten() {
        if opt["options"].is_array() {
            flat.extend(flatten(&opt["options"]))
        } else if opt["value"].is_string() {
            flat.push(opt)
        }
    }
    flat
}
fn model_rows(session: &Value) -> Vec<Value> {
    let mut rows = vec![];
    if let Some(cfg) = options(session, "model") {
        for choice in flatten(&cfg["options"]) {
            rows.push(json!({"id":choice["value"],"display_name":choice["name"]}));
        }
    }
    if rows.is_empty() {
        for m in session["models"]["availableModels"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if m["modelId"].is_string() {
                rows.push(json!({"id":m["modelId"],"display_name":m["name"]}))
            }
        }
    }
    rows
}
fn add_efforts(row: &mut Value, session: &Value) {
    if let Some(opt) = options(session, "thought_level") {
        row["supported_reasoning_levels"] = json!(
            flatten(&opt["options"])
                .iter()
                .map(|v| json!({"effort":v["value"]}))
                .collect::<Vec<_>>()
        );
        row["default_reasoning_effort"] = opt["currentValue"].clone();
    }
}

fn error(method: &str, m: &Value) -> RpcError {
    let code = m["error"]["code"].as_i64().unwrap_or(-32603);
    let reason = match code {
        -32000 => "请在本机运行 agy 完成登录，再重试",
        -32002 => "未找到指定的 CLI 会话",
        -32601 => "当前 CLI 不支持此操作，请检查 agy acp --help",
        -32602 => "当前 CLI 未接受参数，请检查模型、档位和会话配置",
        _ => "请求未完成，请检查 CLI 账号、网络和可用额度",
    };
    RpcError::new(code, format!("Antigravity {method} ({code})：{reason}"))
}

pub(super) struct Client {
    run: Run,
    serial: u64,
    pub(super) history: Option<ExchangeHistory>,
    chunks: Vec<u8>,
    capabilities: Value,
    startup: Duration,
    shutdown: Duration,
    session: Value,
    group: bool,
    role: Option<acp_group::Role>,
    pending_permission: Option<String>,
}

impl Client {
    async fn open(
        core: &Core,
        p: &Value,
        cwd: &Path,
        role: Option<acp_group::Role>,
    ) -> Result<Self, RpcError> {
        let startup = setting(p, "startup_timeout_ms", 1000..=600000, 60000);
        let shutdown = setting(p, "shutdown_timeout_ms", 100..=60000, 5000);
        let connect = async {
            let mut envs = app_server::filtered_environment();
            let mut args = vec![
                "acp".to_owned(),
                "--process-per-session".into(),
                "--disable-telemetry".into(),
            ];
            args.extend([
                "--log-file".into(),
                if cfg!(windows) { "NUL" } else { "/dev/null" }.into(),
            ]);
            for key in ["NO_PROXY", "no_proxy"] {
                let old = envs.get(key).cloned().unwrap_or_default();
                envs.insert(key.into(), format!("127.0.0.1,localhost,::1,{old}"));
            }
            let executable = locate(p, &envs).await?;
            if let Some(role) = &role {
                role.configure(&mut args, &mut envs);
            }
            let cwd = role.as_ref().map_or(cwd, |r| r.dir.as_path());
            let mut run = core.start(
                "antigravity.acp",
                json!({"executable":executable,"workspace":cwd,"arguments":args,
                "environment":envs,"shutdownTimeoutMs":shutdown.as_millis() as u64}),
            )?;
            let started = run
                .next()
                .await?
                .ok_or_else(|| failed("Antigravity 启动前退出"))?;
            if started["kind"] == "exit" {
                return Err(process_exit(&started));
            }
            if started["kind"] != "started" {
                return Err(failed("Antigravity 进程未启动"));
            }
            let mut client = Self {
                run,
                serial: 0,
                history:None,chunks: vec![],
                capabilities: Value::Null,
                startup,
                shutdown,
                session: Value::Null,
                group: role.as_ref().is_some_and(|r| r.group),
                role,
                pending_permission: None,
            };
            let result=client.request("initialize",json!({"protocolVersion":1,"clientCapabilities":{},
                "clientInfo":{"name":"aliasagent","title":"AliasAgent","version":env!("CARGO_PKG_VERSION")}})).await?;
            if result["protocolVersion"] != 1 {
                return Err(failed("Antigravity CLI 未协商到 ACP v1，请检查版本"));
            }
            client.capabilities = result["agentCapabilities"].clone();
            eprintln!(
                "[native] ACP pid={} resume={} http_mcp={}",
                started["pid"],
                client.supports("resume"),
                client.capabilities["mcpCapabilities"]["http"] == true
            );
            Ok(client)
        };
        timeout(startup, connect)
            .await
            .map_err(|_| failed("Antigravity 启动或握手超时"))?
    }
    fn supports(&self, cap: &str) -> bool {
        let v = &self.capabilities["sessionCapabilities"][cap];
        v.is_object() || v == true
    }
    fn send(&self, m: Value) -> Result<(), RpcError> {
        if let Some(history)=&self.history {history.outgoing(&m)?;}
        self.run.send("write", json!({"message":m}))
    }
    fn begin(&mut self, method: &str, params: Value) -> Result<u64, RpcError> {
        self.serial += 1;
        if method=="session/close" && let Some(h)=&mut self.history{h.interrupt=Some(self.serial);}
        self.send(json!({"jsonrpc":"2.0","id":self.serial,"method":method,"params":params}))?;
        Ok(self.serial)
    }
    async fn read(&mut self) -> RpcResult {
        while let Some(mut ev) = self.run.next().await? {
            if ev["kind"]=="diagnostic" && let Some(frame)=ev["frame"].as_str() && let Some(h)=&self.history{
                h.fragment(&STANDARD.decode(frame).map_err(|_|failed("外部异常片段编码无效"))?)?;
            }
            match ev["kind"].as_str() {
                Some("message") => {
                    if let Some(history)=&mut self.history {
                        let bytes=STANDARD.decode(required(&ev,"frame")?).map_err(|_|failed("外部原件无效"))?;
                        history.inbound(&ev["message"],&bytes)?;
                    }
                    return Ok(ev["message"].take());
                },
                Some("messageChunk") => {
                    let offset=self.chunks.len();
                    STANDARD
                        .decode_vec(required(&ev, "data")?, &mut self.chunks)
                        .map_err(|_| failed("ACP 分片无效"))?;
                    if let Some(h)=&self.history {h.fragment(&self.chunks[offset..])?;}
                    if self.chunks.len() > 48 * 1024 * 1024 {
                        return Err(failed("ACP 消息超过宿主上限"));
                    }
                    if ev["last"] == true {
                        let bytes = std::mem::take(&mut self.chunks);
                        if let Ok(m) = serde_json::from_slice(&bytes) {
                            if let Some(history)=&mut self.history { history.inbound(&m,&bytes)?; }
                            return Ok(m);
                        }
                    }
                }
                Some("exit") => return Err(process_exit(&ev)),
                _ => eprintln!("[native] ACP diagnostic: malformed output"),
            }
        }
        Err(failed("Antigravity 连接已关闭"))
    }
    fn respond(&mut self, m: &Value, active: Option<&Guard>) -> Result<(), RpcError> {
        let id = &m["id"];
        if id.is_null() {
            return Ok(());
        }
        let p = &m["params"];
        if m["method"] == "session/request_permission" {
            let same = active.is_some()
                && self.session["sessionId"].is_string()
                && self.session["sessionId"] == p["sessionId"];
            let call = &p["toolCall"];
            let allowed_tool = acp_group::bridge_request(call)
                && acp_events::bridge_tool(call)
                    .is_some_and(|(name, _)| active.is_some_and(|g| g.offers(name)));
            let allow = same && (!self.group || allowed_tool);
            let choice = p["options"].as_array().into_iter().flatten().find(|v| {
                v["kind"] == (if allow { "allow_once" } else { "reject_once" })
                    && v["optionId"].is_string()
            });
            let outcome = if let Some(c) = choice.filter(|_| same) {
                json!({"outcome":"selected","optionId":c["optionId"]})
            } else {
                json!({"outcome":"cancelled"})
            };
            if same && (!allow || choice.is_none()) {
                eprintln!(
                    "[native] ACP permission unresolved: bridge={} allow_once={} kind={}",
                    acp_group::bridge_request(&p["toolCall"]),
                    p["options"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v["kind"] == "allow_once")),
                    p["toolCall"]["kind"]
                );
                self.pending_permission = Some(
                    "Antigravity 请求了当前执行环境无法授予的权限，请检查工具来源和账号策略".into(),
                );
            }
            return self.send(json!({"jsonrpc":"2.0","id":id,"result":{"outcome":outcome}}));
        }
        self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported ACP client method"}}))
    }
    async fn request(&mut self, method: &str, params: Value) -> RpcResult {
        let id = self.begin(method, params)?;
        timeout(self.startup, async {
            loop {
                let mut m = self.read().await?;
                if m["method"].is_string() {
                    // session/load replays history here. It must never reach the live ledger.
                    self.respond(&m, None)?;
                } else if m["id"] == id {
                    if m["error"].is_object() {
                        return Err(error(method, &m));
                    }
                    return Ok(m["result"].take());
                }
            }
        })
        .await
        .map_err(|_| failed(format!("Antigravity {method} 超时")))?
    }

    async fn configure(&mut self, key: &str, value: &str) -> Result<(), RpcError> {
        if value.is_empty() {
            return Ok(());
        }
        let sid = self.session["sessionId"].clone();
        if let Some(opt) = options(&self.session, key) {
            if opt["currentValue"] == value {
                return Ok(());
            }
        } else if key == "model" && self.session["models"]["currentModelId"] == value {
            return Ok(());
        }
        if key == "model" && options(&self.session, key).is_none() {
            self.request(
                "session/set_model",
                json!({"sessionId":sid,"modelId":value}),
            )
            .await
            .map_err(|e| failed(format!("模型 {value} 未生效：{}", e.message)))?;
            self.session["models"]["currentModelId"] = json!(value);
        } else {
            let result = self
                .request(
                    "session/set_config_option",
                    json!({"sessionId":sid,"configId":key,"value":value}),
                )
                .await
                .map_err(|e| failed(format!("Antigravity {key}={value} 未生效：{}", e.message)))?;
            if result["configOptions"].is_array() {
                self.session["configOptions"] = result["configOptions"].clone();
                if let Some(opt) = options(&self.session, key)
                    && opt["currentValue"].is_string()
                    && opt["currentValue"] != value
                {
                    return Err(failed(format!("Antigravity {key} 未切换至 {value}")));
                }
            }
        }
        Ok(())
    }

    fn instructions(&self, params: &mut Value, system: &str) -> Result<(), RpcError> {
        if system.is_empty() {
            return Ok(());
        }
        if self.supports("systemPrompt") {
            params["systemPrompt"] =
                json!({"mode":"append","content":[{"type":"text","text":system}]});
        } else if self.capabilities["_meta"]["antigravity"]["systemPrompt"]
            .get("append")
            .is_some_and(|v| v == true || v.is_object())
        {
            params["_meta"] = json!({"antigravity":{"systemPrompt":{"append":system}}});
        } else if self.role.is_none() {
            return Err(failed(
                "当前 Antigravity 不支持会话级指令，请更新 agy 或使用支持自定义主 Agent 的版本",
            ));
        }
        Ok(())
    }
    async fn session(
        &mut self,
        mut params: Value,
        old: Option<&str>,
        preserve: bool,
    ) -> Result<ThreadOpen, RpcError> {
        let mut recovered = false;
        if let Some(sid) = old {
            let mut resume = params.clone();
            resume["sessionId"] = json!(sid);
            let method = if self.supports("resume") {
                "session/resume"
            } else if self.capabilities["loadSession"] == true {
                "session/load"
            } else {
                return Err(failed(
                    "当前 agy 无法续接已有会话，请更新 CLI。原记录已保留",
                ));
            };
            match self.request(method, resume).await {
                Ok(mut result) => {
                    if !result.is_object() && !result.is_null() {
                        return Err(failed("Antigravity 会话响应无效"));
                    }
                    if result["sessionId"].as_str().is_some_and(|id| id != sid) {
                        return Err(failed("Antigravity 返回了其他会话，原记录已保留"));
                    }
                    result["sessionId"] = json!(sid);
                    self.session = result;
                    return Ok(ThreadOpen {
                        id: sid.to_string(),
                        fresh: false,
                        recovered: false,
                    });
                }
                Err(e) if e.code == -32002 && !preserve => {
                    eprintln!(
                        "[native] ACP session missing, starting from current context session={sid} reason={}",
                        e.message
                    );
                    recovered = true;
                }
                Err(e) => return Err(e),
            }
        }
        self.session = self.request("session/new", params.take()).await?;
        Ok(ThreadOpen {
            id: required(&self.session, "sessionId")?.to_string(),
            fresh: true,
            recovered,
        })
    }
    pub(super) async fn close(mut self) {
        let mut clean = true;
        if self.supports("close") && self.session["sessionId"].is_string() {
            let params = json!({"sessionId":self.session["sessionId"]});
            clean=matches!(timeout(self.shutdown, self.request("session/close", params)).await,Ok(Ok(_)));
        }
        let _ = finish_output(&mut self.run,&mut self.history,self.shutdown,clean,false).await;
    }
    async fn cancel(&mut self, sid: &str, id: u64) {
        if self
            .send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":sid}}))
            .is_err()
        {
            self.run.cancel();
            return;
        }
        let result = timeout(self.shutdown, async {
            while let Ok(m) = self.read().await {
                if m["method"].is_string() {
                    let _ = self.respond(&m, None);
                } else if m["id"] == id {
                    return m["result"]["stopReason"] == "cancelled";
                }
            }
            false
        })
        .await;
        if !matches!(result, Ok(true)) {
            self.run.cancel()
        }
    }
    pub(super) async fn prompt(
        &mut self,
        turn: &Turn,
        guard: &Guard,
        meter: &mut Meter,
        sid: &str,
        input: &str,
    ) -> Result<Reply, RpcError> {
        let mut stop = turn.stop.clone();
        turn.check()?;
        // Resumed agents can retain the initial custom agent instructions.
        // Deliver mutable group state independently from the conversation delta.
        let mut blocks = Vec::new();
        if self.group {
            let role = match turn.mode() {
                _ if work::dispatch::pending(turn) => work::dispatch::hint(turn),
                "owner" => "当前是群主主持轮，用 group_route 提交。",
                "reaction" => "当前是成员反应轮，用 group_react 提交。",
                _ => "当前是普通发言轮，直接回复。",
            };
            let current = delivery::announcement(turn)?;
            blocks.push(json!({"type":"text","text":format!("[AliasAgent 当前轮状态]\n{role}普通问题直接回答，不播报工作编号和交接。已公开或排队的结果不重复汇报。\n{current}\n[/AliasAgent 当前轮状态]")}));
        }
        blocks.push(json!({"type":"text","text":input}));
        let params=json!({"sessionId":sid,"prompt":blocks});
        *turn.active_attempt.lock().unwrap()=Some(new_id());
        history::event(turn,"external.request",&json!({"method":"session/prompt","params":params}))?;
        self.history=Some(ExchangeHistory::new(turn,sid,self.serial+1,true));
        let id = self.begin("session/prompt",params)?;
        // 审查发现 5：真正发出 session/prompt 后才计一次外部请求。
        turn.step_request();
        meter.requests += 1;
        let mut events = acp_events::Stream::default();
        self.pending_permission = None;
        let mut agent_text = String::new();
        let result = async {
            loop {
                let mut m = tokio::select! {biased;
                    _=stop.changed()=>return Err(failed("cancelled")),
                    err=guard.exhausted()=>return Err(err),
                    m=self.read()=>m?,
                };
                turn.check()?;
                if m["method"].is_string() {
                    if m["method"] == "session/update" && m["params"]["sessionId"] == sid {
                        let update=&m["params"]["update"];
                        if acp_events::bridge_tool(update).is_some_and(|(name, _)| {
                            crate::native::mcp::registration_name(name)
                        }) || update["title"]
                            .as_str()
                            .is_some_and(crate::native::mcp::registration_name)
                        {
                            history::Origin::for_action(turn).restrict(&turn.core)?;
                        }
                        history::event(turn,"external.event",&m)?;
                        if update["sessionUpdate"]=="agent_message_chunk" && agent_text.len()<1024 {
                            agent_text.push_str(update["content"]["text"].as_str().unwrap_or_default());
                        }
                        events.update(turn, guard, meter, sid, update)?;
                    }
                    if m["method"]=="session/request_permission" && m["params"].is_object(){
                        events.permission(&mut m);
                    }
                    self.respond(&m, Some(guard))?;
                } else if m["id"] == id {
                    history::event(turn,"external.finished",&m)?;
                    if m["error"].is_object() {
                        return Err(error("session/prompt", &m));
                    }
                    match m["result"]["stopReason"].as_str() {
                        Some("end_turn") if self.group && agent_text.trim().starts_with("⚠ failed to construct executor: failed to resolve components:") && agent_text.trim().lines().count()==1 =>
                            return Err(failed("Antigravity 无法构建群成员执行器，请核对当前版本的自定义 Agent 工具配置")),
                        Some("end_turn") => return Ok(m["result"].clone()),
                        Some("cancelled") => {
                            return Err(failed(
                                self.pending_permission
                                    .take()
                                    .unwrap_or_else(|| "Antigravity 已取消本轮".into()),
                            ));
                        }
                        reason => {
                            return Err(failed(format!(
                                "Antigravity 未完成本轮：{}",
                                reason.unwrap_or("缺少终态")
                            )));
                        }
                    }
                }
            }
        }
        .await;
        guard.stop();
        let result = match result {
            Ok(final_result) => events.finish(turn, guard, meter, sid, &final_result),
            Err(e) => {
                events.abort(turn);
                if turn.cancelled() || guard.blocked() || guard.corrections() > 4 {
                    self.cancel(sid, id).await
                }
                Err(e)
            }
        };
        result
    }
}

pub(crate) async fn models(core: &Core, p: &Value) -> Result<Vec<Value>, RpcError> {
    let mut client = Client::open(core, p, &core.root, None).await?;
    let result = async {
        client
            .session(json!({"cwd":core.root,"mcpServers":[]}), None, false)
            .await?;
        let mut rows = model_rows(&client.session);
        // Use a disposable session; changing model may replace the available thought levels.
        let initial = options(&client.session, "model")
            .and_then(|c| c["currentValue"].as_str())
            .map(str::to_owned);
        if let Some(default) = &initial {
            rows.sort_by_key(|m| m["id"] != default.as_str())
        }
        for row in &mut rows {
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            if options(&client.session, "model").is_none() {
                break;
            }
            if client.configure("model", id).await.is_ok() {
                add_efforts(row, &client.session)
            }
        }
        if let Some(id) = initial {
            let _ = client.configure("model", &id).await;
        }
        Ok(rows)
    }
    .await;
    client.close().await;
    result
}

fn process_exit(event: &Value) -> RpcError {
    failed(format!("Antigravity 进程退出，退出码 {}", event["exitCode"]))
}

pub(super) fn disconnected(error: &RpcError) -> bool {
    error.message.starts_with("Antigravity 进程退出") || error.message == "Antigravity 连接已关闭"
}

fn role_needed(client: &Client, system: &str) -> bool {
    client.instructions(&mut json!({}), system).is_err()
}
pub(super) async fn setup(
    turn: &Turn,
    cfg: &model::Config,
    system: &str,
    delivery: &Delivery,
    guard: &Guard,
) -> Result<(Client, ThreadOpen), RpcError> {
    let role = if turn.member().is_some() {
        Some(acp_group::Role::create(turn, system)?)
    } else {
        None
    };
    super::emit_phase(turn, "starting", "正在启动外部执行器…");
    let mut client = Client::open(&turn.core, &cfg.provider, &cfg.workspace, role).await?;
    if role_needed(&client, system) {
        client.close().await;
        super::emit_phase(turn, "starting", "正在启动外部执行器…");
        client = Client::open(
            &turn.core,
            &cfg.provider,
            &cfg.workspace,
            Some(acp_group::Role::create(turn, system)?),
        )
        .await?;
    }
    let cwd = client
        .role
        .as_ref()
        .filter(|r| r.group)
        .map_or(&cfg.workspace, |r| &r.dir);
    let mut params = json!({"cwd":cwd,"mcpServers":[]});
    if client.capabilities["mcpCapabilities"]["http"] == true {
        params["mcpServers"] = json!([{"type":"http","name":"aliasagent",
            "url":format!("http://127.0.0.1:{}/mcp/{}",turn.core.port,guard.token),"headers":[]}]);
    } else if guard.has_tools() {
        return Err(failed(
            "Antigravity 未提供应用工具所需的 HTTP MCP，请更新 agy 并确认每会话进程模式",
        ));
    }
    client.instructions(&mut params, system)?;
    super::emit_phase(turn, "thread", "正在建立外部会话…");
    let opened = client
        .session(params, delivery.thread.as_deref(), delivery.retry)
        .await?;
    client.configure("model", &cfg.model).await?;
    client.configure("thought_level", &cfg.effort).await?;
    Ok((client, opened))
}

#[cfg(test)]
#[path = "acp_tests.rs"]
mod tests;
