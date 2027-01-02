//! Each runtime uses its own host-owned job. Only this business
//! worker can issue tool capabilities and advance the persisted thread cursor.
use super::*;

pub(crate) mod acp;
mod acp_events;
mod acp_group;
mod app_server;
pub(crate) mod auth;
mod bridge;
mod delivery;
mod events;
mod migration;
mod storage;

use app_server::Server;
pub(crate) use app_server::{codex_path, known_codex, models};
use bridge::Guard;
pub(crate) use bridge::mcp;
use delivery::{Delivery, recovery_bootstrap};

// Bound only while exchanging conversation messages. Account management,
// process setup, stderr and unrelated thread traffic are outside this scope.
struct ExchangeHistory {
    core: Core,
    origin: history::Origin,
    scope: String,
    request: u64,
    acp: bool,
    detached: history::Origin,
    remote: Option<String>,
    pending: Vec<(String, Vec<u8>)>,
    interrupt: Option<u64>,
    tail_failed: Arc<std::sync::atomic::AtomicBool>,
}
impl ExchangeHistory {
    fn new(turn: &Turn, scope: &str, request: u64, acp: bool) -> Self {
        let origin = history::Origin::for_action(turn);
        Self {
            core: turn.core.clone(),
            detached: origin.unbound(),
            origin,
            scope: scope.into(),
            request,
            acp,
            remote: None,
            pending: vec![],
            interrupt: None,
            tail_failed: Arc::default(),
        }
    }
    fn fragment(&self, bytes: &[u8]) -> Result<(), RpcError> {
        self.detached
            .put(&*db(&self.core)?, "external.unbound", None, bytes)
    }
    fn inbound(&mut self, msg: &Value, bytes: &[u8]) -> Result<(), RpcError> {
        if serde_json::from_slice::<Value>(bytes).ok().as_ref() != Some(msg) {
            return Err(failed("外部执行器原件与解析结果不一致"));
        }
        let p = &msg["params"];
        let matches = if msg["method"].is_null() {
            if msg["id"] == self.request && !self.acp {
                self.remote = msg["result"]["turn"]["id"].as_str().map(str::to_owned);
                for (id, raw) in std::mem::take(&mut self.pending) {
                    if self.remote.as_deref() == Some(id.as_str()) {
                        let v: Value = serde_json::from_slice(&raw)?;
                        self.inbound(&v, &raw)?;
                    }
                }
            }
            msg["id"] == self.request || self.interrupt.is_some_and(|id| msg["id"] == id)
        } else if self.acp {
            p["sessionId"] == self.scope
        } else {
            if p["threadId"].as_str().is_some_and(|s| s != self.scope) {
                return Ok(());
            }
            let remote = p["turnId"].as_str().or_else(|| p["turn"]["id"].as_str());
            if let Some(id) = remote {
                if self.remote.is_none() {
                    self.fragment(bytes)?;
                    self.pending.push((id.to_owned(), bytes.to_vec()));
                    return Ok(());
                }
                if self.remote.as_deref() != Some(id) {
                    return self.fragment(bytes);
                }
                true
            } else {
                p["threadId"] == self.scope
            }
        };
        if matches {
            let acp_registration = self.acp
                && (msg["method"] == "session/request_permission"
                    || (msg["method"] == "session/update"
                        && (acp_events::bridge_tool(&p["update"]).is_some_and(|(name, _)| {
                            crate::native::mcp::registration_name(name)
                        }) || p["update"]["title"]
                            .as_str()
                            .is_some_and(crate::native::mcp::registration_name))));
            if p["item"]["tool"]
                .as_str()
                .is_some_and(crate::native::mcp::registration_name)
                || acp_registration
            {
                self.origin.restrict(&self.core)?;
            }
            self.origin
                .put(&*db(&self.core)?, "external.in", None, bytes)?;
        }
        Ok(())
    }
    fn tail(&mut self, frame: &Value) -> Result<(), RpcError> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        if let Some(encoded) = frame["frame"].as_str().or_else(|| frame["data"].as_str()) {
            let bytes = STANDARD
                .decode(encoded)
                .map_err(|_| failed("外部尾帧编码无效"))?;
            if frame["kind"] == "message" {
                self.inbound(&frame["message"], &bytes)?;
            } else {
                self.fragment(&bytes)?;
            }
        }
        Ok(())
    }
    fn outgoing(&self, msg: &Value) -> Result<(), RpcError> {
        // Both execution hosts serialize the accepted JSON object and append LF.
        let mut bytes = serde_json::to_vec(msg).map_err(|_| failed("外部消息序列化失败"))?;
        bytes.push(b'\n');
        self.origin
            .put(&*db(&self.core)?, "external.intent", None, &bytes)
    }
}

// A terminal host error, lost acknowledgement or incomplete drain is not a
// successful exchange. Continue reading already queued frames after a failed send.
async fn finish_output(
    run: &mut Run,
    history: &mut Option<ExchangeHistory>,
    grace: std::time::Duration,
    mut clean: bool,
    allow_close_timeout: bool,
) -> Result<(), String> {
    if !run.has_ended() {
        clean &= run.send("closeInput", json!({})).is_ok();
    }
    let mut tail_write_failed = false;
    let drained = tokio::time::timeout(grace + std::time::Duration::from_secs(6), async {
        while let Some(frame) = run.next().await? {
            if let Some(h) = history.as_mut()
                && let Err(err) = h.tail(&frame)
            {
                tail_write_failed = true;
                return Err(err);
            }
        }
        Ok::<(), RpcError>(())
    })
    .await;
    let clean_normal_close =
        clean && matches!(drained, Ok(Ok(()))) && matches!(run.host_terminal, Some(Ok(())));
    let clean_forced_close = clean
        && allow_close_timeout
        && !tail_write_failed
        && drained.is_ok()
        && run.host_terminal_error_code() == Some("codex_close_timeout");
    if clean_forced_close {
        eprintln!(
            "[native] external forced close after completed turn (codex_close_timeout, stdout drained)"
        );
    } else if !clean_normal_close {
        if let Some(h) = history.as_ref() {
            h.tail_failed
                .store(true, std::sync::atomic::Ordering::Release);
        }
        eprintln!(
            "[native] external shutdown incomplete: clean={} drained={:?} host_terminal={:?} allow_close_timeout={}",
            clean,
            drained
                .as_ref()
                .map(|r| r.as_ref().map_err(|e| e.message.as_str())),
            run.host_terminal_error_code(),
            allow_close_timeout
        );
    }
    // Keep the exchange audit above independent of process-reaping evidence.
    // next() can also return None after a local cancel or a consumed error.
    match &run.host_terminal {
        Some(terminal) => terminal.clone(),
        None if drained.is_err() => Err("host_drain_timeout".into()),
        None if matches!(drained, Ok(Err(_))) => Err("host_drain_failed".into()),
        None => Err("host_terminal_missing".into()),
    }
}

pub(crate) fn catalog_cache(core: &Core) -> Result<PathBuf, RpcError> {
    let (home, _) = storage::layout(core, None)?;
    Ok(home.join("models_cache.json"))
}

enum Runner {
    Codex(Server),
    Antigravity(acp::Client),
}
impl Runner {
    async fn close(self, allow_close_timeout: bool) {
        match self {
            Self::Codex(s) => s.close(allow_close_timeout).await,
            Self::Antigravity(s) => s.close().await,
        }
    }
}

fn check_catalog(rows: &[Value], owner: bool) -> Result<(), RpcError> {
    let mut selected = rows.iter().filter(|row| row["name"] == "aliasagent");
    let server = selected
        .next()
        .ok_or_else(|| failed("Codex MCP 缺少 aliasagent 服务"))?;
    if rows.len() != 1 || selected.next().is_some() || !server["toolsError"].is_null() {
        return Err(failed("Codex MCP 工具目录不可用"));
    }
    let tools = server["tools"]
        .as_object()
        .ok_or_else(|| failed("Codex MCP 工具目录格式无效"))?;
    if !tools
        .iter()
        .all(|(name, t)| t["name"] == name.as_str() && t["inputSchema"].is_object())
        || !tools.contains_key("group_work")
        || !tools.contains_key("group_react")
        || tools.contains_key("group_route") != owner
    {
        return Err(failed("Codex MCP 工具目录与群成员权限不一致"));
    }
    Ok(())
}

fn verify_group_sandbox(response: &Value) -> Result<(), RpcError> {
    let policy = &response["sandbox"];
    if policy["type"] != "readOnly"
        || !matches!(policy.get("networkAccess"), None | Some(Value::Bool(false)))
    {
        return Err(failed(
            "group_work_runner_incompatible: 未确认只读、无网络的外部执行环境",
        ));
    }
    Ok(())
}

fn codex_thread_params(cfg: &model::Config, system: &str, group: bool, guard: &Guard) -> Value {
    let mut params = json!({"cwd":cfg.workspace,"approvalPolicy":"never","sandbox":"danger-full-access","developerInstructions":system});
    // "never" forbids asking for approval. Delegate only this bridge's advertised
    // tools to Binding::call, which checks the active lease and work permission.
    // Keep tool names as data, including names with dots from forwarded servers.
    let tools: serde_json::Map<String, Value> = guard
        .tool_names()
        .map(|name| (name.to_owned(), json!({"approval_mode":"approve"})))
        .collect();
    if !tools.is_empty() {
        params["config"] = json!({"mcp_servers.aliasagent.tools": tools});
    }
    if group {
        params["sandbox"] = json!("read-only");
        params["selectedCapabilityRoots"] = json!([]);
        params["useSearchMcp"] = json!(false);
    }
    if !cfg.model.is_empty() {
        params["model"] = json!(cfg.model)
    }
    params
}

// A thread id is either the first binding, a normal resume, or a replacement
// for a thread the external harness confirmed missing. Only the last one needs
// a visible recovery note and a bounded recent-context bootstrap.
#[derive(Debug)]
struct ThreadOpen {
    id: String,
    fresh: bool,
    recovered: bool,
}
impl ThreadOpen {
    // A catalog retry reopens the freshly created thread and reports a plain
    // resume. Keep both marks across attempts so the replacement is still
    // announced and bootstrapped.
    fn merge(&mut self, next: ThreadOpen) {
        self.id = next.id;
        self.fresh |= next.fresh;
        self.recovered |= next.recovered;
    }
}

pub(super) const RECOVERED_LABEL: &str = "原外部会话已失效，已新建会话并补喂近期可见记录";

async fn open_thread(
    server: &mut Server,
    cfg: &model::Config,
    system: &str,
    thread: Option<&str>,
    preserve: bool,
    group: bool,
    guard: &Guard,
) -> Result<ThreadOpen, RpcError> {
    let mut params = codex_thread_params(cfg, system, group, guard);
    let mut recovered = false;
    if let Some(id) = thread {
        let mut resume = params.clone();
        resume["threadId"] = json!(id);
        if let Some(import) = &server.migration {
            resume["path"] = json!(import.target);
        }
        match server.request("thread/resume", resume).await {
            Ok(v) if v["thread"]["id"] == id => {
                server.verify_location(&v["thread"], false)?;
                if let Some(import) = &server.migration {
                    import.verify(&v["thread"], false)?;
                }
                if group {
                    verify_group_sandbox(&v)?;
                }
                return Ok(ThreadOpen {
                    id: id.into(),
                    fresh: false,
                    recovered: false,
                });
            }
            Ok(_) => return Err(failed("Codex 恢复了错误的会话")),
            Err(err)
                if !preserve
                    && server.migration.is_none()
                    && err.message == "Codex thread missing" =>
            {
                eprintln!(
                    "[native] codex thread resume rejected, starting a new thread with bootstrap thread={id} reason={}",
                    err.message
                );
                recovered = true;
            }
            Err(err) => return Err(err),
        }
    }
    if group {
        params["environments"] = json!([]);
    }
    let started = server.request("thread/start", params).await?;
    server.verify_location(&started["thread"], true)?;
    if group {
        verify_group_sandbox(&started)?;
    }
    Ok(ThreadOpen {
        id: required(&started["thread"], "id")?.into(),
        fresh: true,
        recovered,
    })
}

pub(super) fn emit_phase(turn: &Turn, phase: &'static str, label: &'static str) {
    turn.step_phase(phase, label);
    turn.event("external.phase", json!({"phase": phase, "label": label}));
}

const MAX_TRANSIENT_SETUP_RETRIES: usize = 2;
#[cfg(not(test))]
const SETUP_BACKOFF_MS: [u64; MAX_TRANSIENT_SETUP_RETRIES] = [300, 900];
#[cfg(test)]
const SETUP_BACKOFF_MS: [u64; MAX_TRANSIENT_SETUP_RETRIES] = [5, 10];

pub(super) fn is_transient_setup_error(err: &RpcError) -> bool {
    let data = err.data.as_ref().unwrap_or(&Value::Null);
    if data["codexCleanupError"].is_string()
        || data["codexAuthFailed"] == true || data["modelListUnsupported"] == true {
        return false;
    }
    data["codexRpcCode"] == -32603
        || matches!(err.message.as_str(), "Codex 启动前退出" | "Codex App Server 已退出")
}

#[cfg(test)]
tokio::task_local! {
    static BACKOFF_PROBE: tokio::sync::mpsc::UnboundedSender<tokio::time::Instant>;
}

async fn setup(
    turn: &Turn,
    cfg: &model::Config,
    defs: &Value,
    system: &str,
    delivery: &Delivery,
) -> Result<(Runner, Guard, ThreadOpen), RpcError> {
    let mut stop = turn.stop.clone();
    if cfg.provider["kind"] == "antigravity" {
        let mut guard = Guard::register(turn, cfg, defs);
        let first = tokio::select! { biased;
            _ = stop.changed() => return Err(failed("cancelled")),
            result = acp::setup(turn, cfg, system, delivery, &guard) => result,
        };
        let (client, opened) = match first {
            Err(e) if turn.member().is_some() && acp::disconnected(&e) => {
                turn.check()?;
                guard.renew();
                tokio::select! { biased;
                    _ = stop.changed() => return Err(failed("cancelled")),
                    result = acp::setup(turn, cfg, system, delivery, &guard) => result?,
                }
            }
            result => result?,
        };
        return Ok((Runner::Antigravity(client), guard, opened));
    }
    let key = turn
        .member()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("session-{}", turn.sid));
    let mut thread = delivery.thread.clone();
    let mut opened = ThreadOpen {
        id: String::new(),
        fresh: false,
        recovered: false,
    };
    // One provider startup budget covers all attempts, including the catalog refresh.
    let deadline = tokio::time::Instant::now() + Server::startup_budget(&cfg.provider);
    let mut catalog_retried = false;
    let mut transient_retries = 0;
    loop {
        turn.check()?;
        if tokio::time::Instant::now() >= deadline { return Err(failed("Codex 启动超时")); }
        let guard = Guard::register(turn, cfg, defs);
        emit_phase(turn, "starting", "正在启动外部执行器…");
        let mut refresh = false;
        let error = match Server::open_for_turn(turn, cfg, (&key, &guard.token), deadline).await {
            Err(error) => {
                drop(guard);
                error
            }
            Ok(mut server) => {
                let result = tokio::select! { biased;
                    _ = stop.changed() => Err(failed("cancelled")),
                    _ = tokio::time::sleep_until(deadline) => Err(failed("Codex 启动超时")),
                    result = async {
                        if server.trusted && let Some(id) = thread.as_deref()
                            && delivery.previous.as_deref() == Some(id)
                        {
                            server.migration =
                                migration::Migration::prepare(&turn.core, &key, &turn.sid, id).await?;
                        }
                        emit_phase(turn, "thread", "正在建立外部会话…");
                        let next = open_thread(
                            &mut server, cfg, system, thread.as_deref(),
                            delivery.retry || catalog_retried || !opened.id.is_empty(),
                            turn.member().is_some(), &guard,
                        ).await?;
                        opened.merge(next);
                        thread = Some(opened.id.clone());
                        if turn.member().is_some() {
                            refresh = true;
                            server.catalog(&opened.id, turn.mode() == "owner").await?;
                        }
                        Ok::<(), RpcError>(())
                    } => result,
                };
                match result {
                    Ok(()) => return Ok((Runner::Codex(server), guard, opened)),
                    Err(error) => {
                        drop(guard);
                        server.close_after_setup_error(error).await
                    }
                }
            }
        };
        // Cancellation can arrive while the host is shutting down. Keep the
        // original RPC and cleanup metadata even when cancellation takes priority.
        if let Err(mut cancelled) = turn.check() {
            cancelled.data = error.data;
            return Err(cancelled);
        }
        // A failed drain forbids both transient retries and catalog refresh.
        if error.data.as_ref().is_some_and(|d| d["codexCleanupError"].is_string()) {
            return Err(error);
        }
        if is_transient_setup_error(&error) {
            if transient_retries == MAX_TRANSIENT_SETUP_RETRIES { return Err(error); }
            let delay = std::time::Duration::from_millis(SETUP_BACKOFF_MS[transient_retries]);
            transient_retries += 1;
            let retry_at = tokio::time::Instant::now() + delay;
            #[cfg(test)]
            let retry_at = BACKOFF_PROBE.try_with(|probe| {
                let at = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
                probe.send(at).unwrap();
                at
            }).unwrap_or(retry_at);
            tokio::select! { biased;
                _ = stop.changed() => return Err(failed("cancelled")),
                _ = tokio::time::sleep_until(deadline) => return Err(failed("Codex 启动超时")),
                _ = tokio::time::sleep_until(retry_at) => {}
            }
        } else if refresh && !catalog_retried && error.message != "cancelled"
            && !error.data.as_ref().is_some_and(|d| d["directoryIncomplete"] == true || d["codexAuthFailed"] == true)
        {
            // Only a complete but incompatible catalog gets the independent refresh.
            catalog_retried = true;
        } else {
            return Err(error);
        }
    }
}

fn turn_params(turn: &Turn, cfg: &model::Config, thread: &str, text: &str) -> RpcResult {
    let mut params =
        json!({"threadId":thread,"input":[{"type":"text","text":text}],"cwd":cfg.workspace});
    if !cfg.model.is_empty() {
        params["model"] = json!(cfg.model);
    }
    if !cfg.effort.is_empty() {
        params["effort"] = json!(cfg.effort);
    }
    if turn.member().is_some() {
        params["environments"] = json!([]);
        params["additionalContext"] = json!({"aliasagent_group_announcement":{"kind":"application","value":delivery::announcement(turn)?}});
    }
    Ok(params)
}

async fn pump(
    server: &mut Server,
    guard: &Guard,
    turn: &Turn,
    thread: &str,
    id: &str,
    meter: &mut Meter,
) -> Result<Reply, RpcError> {
    let mut exchange = events::Exchange::default();
    let mut cancelled = turn.stop.clone();
    let result = async {
        loop {
            let next = tokio::select! {biased;
                _=cancelled.changed()=>break Err(failed("cancelled")),
                err=guard.exhausted()=>break Err(err),
                ev=server.next()=>ev?,
            };
            turn.check()?;
            if exchange.ingest(turn, guard, meter, thread, id, &next)? {
                break Ok(());
            }
        }
    }
    .await;
    guard.stop();
    if let Err(e) = result {
        exchange.abort(turn);
        if turn.cancelled() || guard.blocked() || guard.corrections() > 4 {
            server.interrupt(thread, id).await;
        }
        return Err(e);
    }
    exchange.finish(turn, meter)
}

async fn turns(
    server: &mut Runner,
    guard: &Guard,
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    thread: &str,
    mut input: String,
    recovered: bool,
) -> Result<Reply, RpcError> {
    let expected = if turn.mode() == "owner" {
        "group_route"
    } else {
        "group_react"
    };
    let mut stop = turn.stop.clone();
    let mut first = true;
    let mut announced = std::collections::HashSet::new();
    loop {
        turn.check()?;
        if turn.mode() == "owner" {
            for note in work::step_notices(turn)? {
                if announced.insert(note.clone()) {
                    input.push('\n');
                    input.push_str(&note);
                }
            }
        }
        let before = guard.corrections();
        let closing = guard.closing();
        guard.start();
        // Only the request that opens the replacement thread replaces the
        // "sending" phase. Follow-up reminder turns send it as usual.
        let recovered = recovered && std::mem::take(&mut first);
        let reply = match server {
            Runner::Codex(server) => {
                let params = turn_params(turn, cfg, thread, &input)?;
                *turn.active_attempt.lock().unwrap() = Some(new_id());
                history::event(
                    turn,
                    "external.request",
                    &json!({"method":"turn/start","params":params}),
                )?;
                server.history = Some(ExchangeHistory::new(
                    turn,
                    thread,
                    server.next_request_id(),
                    false,
                ));
                if recovered {
                    emit_phase(turn, "recovered", RECOVERED_LABEL);
                } else {
                    emit_phase(turn, "sending", "正在等待外部模型回复…");
                }
                let response = tokio::select! {biased;
                    _=stop.changed()=>return Err(failed("cancelled")),
                    msg=server.request_turn(turn,params)=>msg?,
                };
                history::event(turn, "external.started", &response)?;
                let id = required(&response["turn"], "id")?;
                meter.requests += 1;
                let result = pump(server, guard, turn, thread, id, meter).await;
                result?
            }
            Runner::Antigravity(client) => {
                if recovered {
                    emit_phase(turn, "recovered", RECOVERED_LABEL);
                } else {
                    emit_phase(turn, "sending", "正在等待外部模型回复…");
                }
                client.prompt(turn, guard, meter, thread, &input).await?
            }
        };
        turn.check()?;
        if turn.mode() == "ordinary" {
            return Ok(reply);
        }
        if let Some(mut decision) = guard.decision() {
            decision.input = meter.input;
            decision.output = meter.output;
            return Ok(decision);
        }
        if work::dispatch::stopped(turn)
            || (work::dispatch::pending(turn) && (guard.blocked() || guard.closing()))
            || (reply.text.trim().is_empty() && work::dispatch::silent(turn)?)
        {
            return Ok(Reply {
                pass: true,
                natural: true,
                ..Default::default()
            });
        }
        if guard.blocked() {
            return Err(failed(model::recovery::BLOCKED));
        }
        let rejected = guard.needs_followup();
        if guard.corrections() == 0
            && (work::command_pending(turn)?
                || (!rejected
                    && !closing
                    && reply.text.trim().is_empty()
                    && model::optional_end(turn)?))
        {
            return Ok(Reply {
                pass: true,
                natural: true,
                ..Default::default()
            });
        }
        if closing {
            return Err(failed(model::recovery::BLOCKED));
        }
        if rejected && guard.corrections() == before {
            input = if work::dispatch::pending(turn) {
                work::dispatch::hint(turn).into()
            } else {
                format!("请用可用工具继续或用 {expected} 说明限制。")
            };
            continue;
        }
        if guard.missed(before) {
            return Err(failed("protocol_corrections_exhausted"));
        }
        input = if work::dispatch::pending(turn) {
            work::dispatch::hint(turn).into()
        } else {
            format!("请用 {expected} 提交本轮结果。")
        };
    }
}

pub(super) async fn execute(
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    attempt: &mut model::Attempt,
    system: &str,
    defs: &Value,
) -> Result<Reply, RpcError> {
    turn.check()?;
    turn.state
        .latest
        .lock()
        .unwrap()
        .remove(turn.member().unwrap_or(""));
    let pending = group::pending_external_notices(turn).await;
    let mut notices = vec![];
    let delivery = Delivery::load(turn, cfg, attempt, &mut notices)?;
    notices.extend(pending.iter().map(|n| n.external_text()));
    let mut seen = std::collections::HashSet::new();
    notices.retain(|(id,_)| seen.insert(id.clone()));
    group::mark_external_dispatch(turn, &seen).await;
    let opened = setup(turn, cfg, defs, system, &delivery).await?;
    deliver(turn, cfg, meter, attempt, delivery, notices, opened).await
}

async fn deliver(
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    attempt: &mut model::Attempt,
    delivery: Delivery,
    notices: Vec<(String,String)>,
    (mut server, guard, opened): (Runner, Guard, ThreadOpen),
) -> Result<Reply, RpcError> {
    let ThreadOpen {
        id: thread,
        fresh,
        recovered,
    } = opened;
    let prepared = (|| -> Result<String, RpcError> {
        let mut input = if fresh {
            delivery.bootstrap.clone()
        } else {
            delivery.increment.clone()
        };
        if recovered {
            // A normal resume never reads these rows. Only a replacement thread
            // needs the bounded recent public context and the honest boundary note.
            let conn = db(&turn.core)?;
            input.push_str(&recovery_bootstrap(&conn, turn, delivery.trigger_seq)?);
        }
        if turn.mode() != "ordinary" {
            let expected = if turn.mode() == "owner" {
                "group_route"
            } else {
                "group_react"
            };
            input = if delivery.retry {
                format!("请用 {expected} 提交本轮结果。")
            } else {
                format!("请用 {expected} 完成本轮提交。\n\n{input}")
            };
            if !delivery.retry {
                input.push_str(&work::assignment(turn)?);
            }
        }
        Ok(input)
    })();
    let mut sent_ids = Vec::new();
    let outcome = match prepared {
        Ok(mut input) => {
            for (id, text) in notices {
                input.push('\n');
                input.push_str(&text);
                sent_ids.push(id);
            }
            turns(&mut server, &guard, turn, cfg, meter, &thread, input, recovered).await
        }
        Err(error) => Err(error),
    };
    attempt.recovery.had_error |= guard.had_tool_error();
    if guard.corrections() > 4 && !guard.blocked() && !turn.cancelled() {
        attempt.exhausted = true;
        attempt.messages = vec![
            json!({"externalThreadId":delivery::bind(cfg,&thread),"watermark":delivery.watermark}),
        ];
    }
    drop(guard);
    let migration = match &mut server {
        Runner::Codex(c) => c.migration.take(),
        _ => None,
    };
    let tail_failed = match &server {
        Runner::Codex(s) => s.history.as_ref(),
        Runner::Antigravity(s) => s.history.as_ref(),
    }
    .map(|h| h.tail_failed.clone());
    server.close(outcome.is_ok()).await;
    turn.check()?;
    let reply = outcome?;
    if tail_failed.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
        return Err(failed("外部执行器尾帧未完整保存，停止后续操作"));
    }
    delivery.save(turn, cfg, &thread, &sent_ids)?;
    group::acknowledge_external_notices(turn, &sent_ids).await;
    turn.check()?;
    if let Some(import) = migration
        && import.id == thread
        && !fresh
    {
        match import.archive(turn, &cfg.provider).await {
            Ok(()) => eprintln!("[native] codex legacy thread archived thread={thread}"),
            Err(e) => eprintln!(
                "[native] codex legacy thread retained thread={thread} code={}",
                e.code
            ),
        }
    }
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};

    #[tokio::test]
    async fn codex_storage_cancelled_or_failed_watermark_keeps_old_binding() {
        for cancel in [false, true] {
            let fixture = SingleDisplay::new().await;
            let core = &fixture.turn.core;
            let sid = tracked_group(core);
            let t = work_turn(core, &sid, "A");
            let cfg = model::Config::load(core, &sid, Some("A")).unwrap();
            let delivery = delivery::Delivery {
                previous: Some("previous".into()),
                watermark: Some(11),
                thread: Some("previous".into()),
                retry: false,
                bootstrap: String::new(),
                increment: String::new(),
                trigger_seq: None,
            };
            db(core).unwrap().execute("UPDATE group_members SET external_thread_id='previous',external_last_seq=3 WHERE id='A'",[]).unwrap();
            if cancel {
                t.state
                    .active
                    .lock()
                    .unwrap()
                    .get("A")
                    .unwrap()
                    .send(true)
                    .unwrap();
            } else {
                db(core).unwrap().execute_batch("CREATE TRIGGER deny_watermark BEFORE UPDATE OF external_last_seq ON group_members BEGIN SELECT RAISE(ABORT,'failed watermark'); END;").unwrap();
            }
            assert!(delivery.save(&t, &cfg, "continued", &[]).is_err());
            let saved: (String, i64) = db(core)
                .unwrap()
                .query_row(
                    "SELECT external_thread_id,external_last_seq FROM group_members WHERE id='A'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(saved, ("previous".into(), 3));
        }
    }

    #[tokio::test]
    async fn external_group_threads_carry_peer_notes_and_never_own_notes() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let notes = [("A", "A_B 的协作备注", "B_A 的协作备注"), ("B", "B_A 的协作备注", "A_B 的协作备注")];
        for (id, own, _) in notes {
            let updated = db(core)
                .unwrap()
                .execute(
                    "UPDATE group_members SET overrides_json=? WHERE id=? AND group_session_id=?",
                    params![json!({"peerNotes": own}).to_string(), id, sid],
                )
                .unwrap();
            assert_eq!(updated, 1, "{id} 的备注覆盖未写入");
        }
        // 生效备注确实从数据库与配置解析而来。
        let cfg_a = model::Config::load(core, &sid, Some("A")).unwrap();
        assert_eq!(cfg_a.members.len(), 2, "{:?}", cfg_a.members.iter().map(|m| (&m.id, &m.peer_notes)).collect::<Vec<_>>());
        assert!(
            cfg_a.members.iter().any(|m| m.peer_notes.as_deref() == Some("B_A 的协作备注")),
            "{:?}",
            cfg_a.members.iter().map(|m| (&m.id, &m.peer_notes)).collect::<Vec<_>>()
        );
        for (id, own, other) in notes {
            let turn = work_turn(core, &sid, id);
            let cfg = model::Config::load(core, &sid, Some(id)).unwrap();
            let (system, defs) = cfg.surface(&turn);
            assert!(
                system.contains(other),
                "{id} 的系统提示词缺同伴备注：{:?}\n{system}",
                cfg.members.iter().map(|m| (&m.id, &m.peer_notes)).collect::<Vec<_>>()
            );
            assert!(!system.contains(own), "{id} 看到了自己的备注：{system}");
            // Codex：实际发给外部线程的 developerInstructions 就是同一份 system。
            let guard = Guard::register(&turn, &cfg, &defs);
            let params = codex_thread_params(&cfg, &system, true, &guard);
            drop(guard);
            let instructions = params["developerInstructions"].as_str().unwrap();
            assert!(instructions.contains(other), "{id} 的 Codex 指令缺同伴备注");
            assert!(!instructions.contains(own), "{id} 的 Codex 指令泄露了自己的备注");
            // Antigravity：Role 角色文件里的正文同样来自这份 system。
            let role = acp_group::Role::create(&turn, &system).unwrap();
            let key = format!(
                "{:x}",
                Sha256::digest(json!([turn.sid, turn.member()]).to_string().as_bytes())
            );
            let file = turn
                .core
                .root
                .join("external")
                .join(&key)
                .join(".agents/agents")
                .join(format!("aliasagent-{}.md", &key[..16]));
            let role_file = std::fs::read_to_string(&file).unwrap();
            assert!(role_file.contains(other), "{id} 的 Antigravity 角色文件缺同伴备注");
            assert!(!role_file.contains(own), "{id} 的 Antigravity 角色文件泄露了自己的备注");
            drop(role);
            assert!(!file.exists());
            turn.finish();
        }
        // 多人群但所有同伴备注都清空：不注入标题，也不注入占位行。
        for id in ["A", "B"] {
            db(core)
                .unwrap()
                .execute(
                    "UPDATE group_members SET overrides_json=NULL WHERE id=? AND group_session_id=?",
                    params![id, sid],
                )
                .unwrap();
        }
        for id in ["A", "B"] {
            let turn = work_turn(core, &sid, id);
            let cfg = model::Config::load(core, &sid, Some(id)).unwrap();
            let (system, _) = cfg.surface(&turn);
            assert!(!system.contains("同伴协作备注"), "{id}: {system}");
            turn.finish();
        }
        fixture.turn.finish();
    }

    #[tokio::test]
    async fn codex_thread_approval_tracks_current_group_role() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        for (id, mode) in [("A", "owner"), ("B", "reaction")] {
            let mut turn = work_turn(core, &sid, id);
            turn.lease["mode"] = json!(mode);
            let mut cfg = model::Config::load(core, &sid, Some(id)).unwrap();
            cfg.provider = json!({"kind":"codex"});
            let (mut system, mut defs) = cfg.surface(&turn);
            work::configure(&turn, &mut system, &mut defs).unwrap();
            let guard = Guard::register(&turn, &cfg, &defs);
            let params = codex_thread_params(&cfg, &system, true, &guard);
            assert_eq!(params["approvalPolicy"], "never");
            assert_eq!(params["sandbox"], "read-only");
            assert_eq!(params["selectedCapabilityRoots"], json!([]));
            assert_eq!(params["useSearchMcp"], false);
            let config = params["config"].as_object().unwrap();
            assert_eq!(config.len(), 1);
            let tools = config["mcp_servers.aliasagent.tools"].as_object().unwrap();
            assert_eq!(tools.contains_key("group_route"), mode == "owner");
            for name in ["read_file", "group_react", "group_work"] {
                assert_eq!(tools[name], json!({"approval_mode":"approve"}));
            }
            assert_eq!(tools.len(), guard.tool_names().count());
            assert!(guard.tool_names().all(|name| tools.contains_key(name)));
            drop(guard);
            turn.finish();
        }
        fixture.turn.finish();
    }

    #[tokio::test]
    async fn codex_thread_empty_and_literal_bridge_keys() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let cfg = model::Config::load(&turn.core, &turn.sid, None).unwrap();
        let empty = Guard::register(turn, &cfg, &json!([]));
        let params = codex_thread_params(&cfg, "", false, &empty);
        assert!(params.get("config").is_none());
        assert_eq!(params["sandbox"], "danger-full-access");
        drop(empty);
        let guard = Guard::register(turn, &cfg, &json!([{"name":"repo.lookup"}]));
        let params = codex_thread_params(&cfg, "", false, &guard);
        assert_eq!(
            params["config"],
            json!({
                "mcp_servers.aliasagent.tools":{"repo.lookup":{"approval_mode":"approve"}}
            })
        );
        drop(guard);
        turn.finish();
    }

    #[test]
    fn work_external_requires_read_only_without_network() {
        assert!(
            verify_group_sandbox(&json!({"sandbox":{"type":"readOnly","networkAccess":false}}))
                .is_ok()
        );
        for policy in [
            Value::Null,
            json!({"type":"dangerFullAccess"}),
            json!({"type":"readOnly","networkAccess":true}),
        ] {
            assert!(verify_group_sandbox(&json!({"sandbox":policy})).is_err());
        }
    }
    #[test]
    fn group_catalog_disallows_stale_owner_permissions() {
        let mut row = json!({"name":"aliasagent","tools":{"group_work":{"name":"group_work","inputSchema":{}},"group_react":{"name":"group_react","inputSchema":{}}}});
        assert!(check_catalog(std::slice::from_ref(&row), false).is_ok());
        assert!(check_catalog(std::slice::from_ref(&row), true).is_err());
        row["tools"]["group_route"] = json!({"name":"group_route","inputSchema":{}});
        assert!(check_catalog(std::slice::from_ref(&row), false).is_err());
        assert!(check_catalog(std::slice::from_ref(&row), true).is_ok());
        assert!(check_catalog(&[row.clone(), row], true).is_err());
    }

    // Protocol regression only: feed controlled thread/resume failures through
    // the worker pipe and verify the replacement mark survives the catalog retry.
    #[tokio::test]
    async fn codex_resume_loss_marks_recovered_across_catalog_retry() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let fixture = SingleDisplay::new().await;
        let mut core = fixture.turn.core.clone();
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        cfg.provider = json!({"kind":"codex"});
        let guard = Guard::register(&turn, &cfg, &json!([]));
        let (tx, mut rx) = tokio::sync::mpsc::channel(32);
        core.tx = tx;
        let mut server = Server::protocol_test(&core);
        let started: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        let run = started["run"].clone();
        for (sequence, message) in [
            json!({"id":1,"error":{"message":"no rollout found for thread old"}}),
            json!({"id":2,"result":{"thread":{"id":"new"},"sandbox":{"type":"readOnly"}}}),
        ]
        .into_iter()
        .enumerate()
        {
            core.event(json!({"generation":core.generation,"run":run,"sequence":sequence+1,
                "event":{"kind":"message","message":message}}));
        }
        let opened = open_thread(&mut server, &cfg, "", Some("old"), false, true, &guard)
            .await
            .unwrap();
        assert_eq!(
            (opened.id.as_str(), opened.fresh, opened.recovered),
            ("new", true, true)
        );
        let mut methods = vec![];
        while let Ok(frame) = rx.try_recv() {
            let frame: Value = serde_json::from_slice(&frame).unwrap();
            if frame["action"] == "write" {
                methods.push(
                    frame["payload"]["message"]["method"]
                        .as_str()
                        .unwrap()
                        .to_owned(),
                );
            }
        }
        assert_eq!(methods, ["thread/resume", "thread/start"]);
        // Catalog retry reopens the new thread with preserve=true: a normal
        // resume that reports no marks, so the loop must keep the first ones.
        core.event(json!({"generation":core.generation,"run":run,"sequence":3,
            "event":{"kind":"message","message":{"id":3,"result":{"thread":{"id":"new"},"sandbox":{"type":"readOnly"}}}}}));
        let next = open_thread(&mut server, &cfg, "", Some("new"), true, true, &guard)
            .await
            .unwrap();
        assert_eq!((next.fresh, next.recovered), (false, false));
        let mut merged = opened;
        merged.merge(next);
        assert_eq!(
            (merged.id.as_str(), merged.fresh, merged.recovered),
            ("new", true, true)
        );
        turn.finish();
    }

    // The real execution host owns the wrapper and its child. Exercise CLI discovery,
    // schema checking, initialize, and all app-server requests without a real account.
    fn fake_executable(root: &std::path::Path) -> PathBuf {
        #[cfg(windows)]
        let (name, script) = ("fake.cmd", r#"@echo off
if "%~1"=="--version" (
    echo test
    exit /b 0
)
if "%~2"=="generate-json-schema" (
    mkdir "%~5\v2"
    echo {"properties":{"environments":{}}}>"%~5\v2\TurnStartParams.json"
    exit /b 0
)
"%ALIASAGENT_TEST_PROGRAM%" --exact native::chat::external::tests::fake_app_server_setup --nocapture
exit /b %errorlevel%
"#);
        #[cfg(unix)]
        let (name, script) = ("fake", r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo test; exit 0; fi
if [ "$2" = "generate-json-schema" ]; then
    mkdir "$5/v2"
    echo '{"properties":{"environments":{}}}' > "$5/v2/TurnStartParams.json"
    exit 0
fi
exec "$ALIASAGENT_TEST_PROGRAM" --exact native::chat::external::tests::fake_app_server_setup --nocapture
"#);
        let path = root.join(name);
        std::fs::write(&path,script).unwrap();
        #[cfg(unix)] {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path,std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        path
    }

    fn fake_child(plan: &Value) {
        use std::io::{BufRead, Write};
        let marker = PathBuf::from(plan["marker"].as_str().unwrap());
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)] {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0);
        }
        let mut live = options.open(marker).unwrap();
        writeln!(live,"{}",std::process::id()).unwrap();
        for line in std::io::stdin().lock().lines() {
            let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let method = request["method"].as_str().unwrap();
            if method == "initialized" { continue; }
            if method == "initialize" && plan["method"] == "handshake" && plan["case"] != "reap" {
                continue;
            }
            if method == plan["method"] && matches!(plan["case"].as_str(),Some("cancel"|"timeout")) { continue; }
            let inject = method == plan["method"] && (plan["attempt"] == 1 || plan["case"] == "exhaust");
            let mut messages = vec![];
            if inject && plan["case"] == "exit" { std::process::exit(17); }
            if inject && matches!(plan["case"].as_str(), Some("refresh" | "refresh-blocked")) {
                messages.push(json!({"id":request["id"],"result":{"data":[]}}));
            } else if inject {
                let mut error = json!({"code":-32603,"message":"fixture-private-rpc-body"});
                if matches!(plan["case"].as_str(), Some("auth" | "auth-reap")) {
                    error["data"] = json!({"codexErrorInfo":"unauthorized"});
                }
                messages.push(json!({"id":request["id"],"error":error}));
            } else if method == "thread/resume" && plan["case"] == "recover" {
                messages.push(json!({"id":request["id"],"error":{"message":"thread not found"}}));
            } else {
                let result = match method {
                    "initialize" => json!({"userAgent":"fixture"}),
                    "account/read" => json!({"requiresOpenaiAuth":false}),
                    "thread/start" | "thread/resume" => json!({"thread":{"id":"thread"},"sandbox":{"type":"readOnly"}}),
                    "mcpServerStatus/list" => json!({"data":[{"name":"aliasagent","tools":{
                        "group_work":{"name":"group_work","inputSchema":{}},
                        "group_react":{"name":"group_react","inputSchema":{}}
                    }}]}),
                    "turn/start" => json!({"turn":{"id":"reply"}}),
                    other => panic!("unexpected {other}"),
                };
                messages.push(json!({"id":request["id"],"result":result}));
                if method == "turn/start" {
                    messages.push(json!({"method":"item/agentMessage/delta","params":{
                        "threadId":"thread","turnId":"reply","itemId":"text","delta":"ok"}}));
                    messages.push(json!({"method":"turn/completed","params":{
                        "threadId":"thread","turn":{"id":"reply","status":"completed"}}}));
                }
            }
            for message in messages { println!("\n{message}"); }
            std::io::stdout().flush().unwrap();
        }
        if plan["case"] == "forced-close" && plan["attempt"] == 1 {
            // Host must terminate the wrapper and child after graceful shutdown expires.
            std::thread::sleep(std::time::Duration::from_secs(15));
        }
    }

    async fn fake_setup_case(method: &str, case: &str) {
        use crate::native::chat::tests::Scratch;
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core,&sid,"A");
        turn.lease["stepId"] = json!("setup");
        turn.lease["attemptId"] = json!("test");
        let scheduled = case == "after" || (matches!(case,"auth"|"cancel") && method == "account/read");
        if method == "thread/resume" || case == "recover" {
            db(&core).unwrap().execute("UPDATE group_members SET external_thread_id='thread' WHERE id='A'",[]).unwrap();
        }
        let mut cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
        cfg.provider = json!({"kind":"codex","command":fake_executable(&scratch.0),"testAccountRead":true,
            "shutdown_timeout_ms":if matches!(case,"forced-close"|"lost-terminal") { 300 } else { 5000 },
            "startup_timeout_ms":match case { "timeout" => 1500, "backoff-timeout" => 2500, _ => 10000 }});
        let verify_notices = scheduled || (case == "retry" && method == "account/read");
        if verify_notices {
            turn.lease["visibilitySeq"] = json!(1);
            group::seed_external_jobs(&turn).await;
            assert_eq!(group::pending_external_notices(&turn).await.len(),1);
        }
        let mut host = crate::group_execution::test_group_host(sid.clone(), "epoch".into());
        let mut call = |method: &str, params: Value| {
            let response = host(&json!({"method":method,"params":params}));
            assert!(response["error"].is_null(), "{response}");
            response["result"].clone()
        };
        let members: Vec<_> = group::roster(&db(&core).unwrap(), &sid).unwrap().iter()
            .map(|m| json!({"id":m.id,"configRevision":m.revision})).collect();
        let admit = |request: &str| json!({"groupId":sid,"requestId":request,
            "clientSendId":if request == "request" { "task" } else { "later-task" },
            "userSeq":1,"visibilitySeq":1,"rosterRevision":1,"members":members,
            "mentionedIds":["A","B"],"parallel":true,"reactionsEnabled":true,"maxRounds":8});
        let mut peer = Value::Null;
        if scheduled {
            call("admit",admit("request"));
            let first = call("next",json!({}));
            assert_eq!(first["dispatch"].as_array().unwrap().len(),2);
            peer = first["dispatch"][1].clone();
            assert_eq!(peer["memberId"],"B");
            call("complete",json!({"lease":first["dispatch"][0],"status":"passed"}));
            let mut chain = turn.state.chain.lock().await;
            // B's private batch has already had a wake and must not leak to A.
            chain.take_job_wake(&json!({"requestId":"request","memberId":"B"}),true).unwrap();
            let wake = call("next",chain.pending_work(&core,&sid).unwrap());
            assert_eq!(wake["dispatch"].as_array().unwrap().len(),1);
            turn.lease = wake["dispatch"][0].clone();
            assert_eq!(turn.lease["source"],"job-settled");
            assert_eq!(turn.lease["memberId"],"A");
            chain.take_job_wake(&turn.lease,true).unwrap();
        }
        drive_fake(&mut turn,&cfg,&mut frames,&scratch.0,method,case,verify_notices).await;
        if scheduled {
            let status = if case == "cancel" { "cancelled" } else { "failed" };
            call("complete",json!({"lease":turn.lease,"status":status}));
            let pending = turn.state.chain.lock().await.pending_work(&core,&sid).unwrap();
            let busy = call("next",pending.clone());
            assert_eq!(busy["dispatch"],json!([]),"{busy}");
            assert_eq!(busy["rounds"],1);
            call("complete",json!({"lease":peer,"status":"passed"}));
            let end = call("next",pending);
            assert_eq!(end["dispatch"],json!([]),"{end}");
            assert_eq!(end["idle"],true,"{end}");
            assert_eq!(end["rounds"],1);
            turn.finish();
            // Use a directed ordinary step for the new send. An explicit mention
            // would require a group_react submission from the fake provider.
            let mut next = admit("later");
            next["mentionedIds"] = json!([]);
            next["speakerId"] = json!("A");
            next["reactionsEnabled"] = json!(false);
            call("admit",next);
            let lease = call("next",json!({}))["dispatch"][0].clone();
            assert_eq!(lease["memberId"],"A");
            assert_eq!(lease["mode"],"ordinary");
            let mut later = Turn::begin(&core,&sid,lease).unwrap();
            drive_fake(&mut later,&cfg,&mut frames,&scratch.0,"none","redeliver",true).await;
            assert!(group::pending_external_notices(&turn).await.is_empty());
            later.finish();
        } else {
            turn.finish();
        }
        forget(&sid);
    }

    async fn drive_fake(
        turn: &mut Turn, cfg: &model::Config,
        frames: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>,
        root: &std::path::Path, method: &str, case: &str, verify_notices: bool,
    ) {
        use crate::{execution::{Context, Executions}, pipe::HostFrame};
        let core = &turn.core;
        let live = group::RunningStep::register(core,&turn.sid,turn).unwrap().unwrap();
        turn.running = Some(live.clone());
        let mut meter = Meter::default();
        let mut attempt = model::Attempt::default();
        let defs = json!([]);
        let (probe, mut entered) = tokio::sync::mpsc::unbounded_channel();
        let backoff = matches!(case, "backoff" | "backoff-timeout");
        let mut retry_at = None;
        let worker = async {
            let run = execute(&turn,&cfg,&mut meter,&mut attempt,"role",&defs);
            if backoff { BACKOFF_PROBE.scope(probe, run).await } else { run.await }
        };
        tokio::pin!(worker);
        let (tx,mut events) = tokio::sync::mpsc::channel(32);
        let mut executions = Executions::new(Some(Context::for_test(&core.generation)),tx);
        let mut starts = 0;
        let mut reaped = 0;
        let mut methods = Vec::new();
        let cancel = || { turn.state.active.lock().unwrap()["A"].send_replace(true); };
        let result = loop {
            let bytes = tokio::select! {
                Some(at) = entered.recv(), if backoff => {
                    assert_eq!((starts, reaped), (1, 1));
                    assert!(retry_at.replace(at).is_none());
                    if case == "backoff" { cancel(); }
                    continue;
                }
                result = &mut worker => break result,
                frame = frames.recv() => frame.unwrap(),
                response = events.recv() => {
                    let HostFrame::ExecutionEvent { run, sequence, mut event, .. } = response.unwrap()
                        else { panic!("unexpected host reply") };
                    if case == "reap" && method == "handshake" && event["kind"] == "started" {
                        event = json!({"kind":"diagnostic"});
                    }
                    if matches!(event["kind"].as_str(),Some("error"|"complete")) {
                        reaped += 1;
                        // No process may still hold the exclusive Windows handle at completion.
                        let marker = root.join(format!("{case}-live-{reaped}"));
                        let pid = std::fs::read_to_string(marker).unwrap();
                        let pid = pid.trim().parse::<u32>().unwrap();
                        assert_ne!(pid, 0);
                        #[cfg(windows)]
                        {
                            use windows_sys::Win32::{Foundation::{CloseHandle, WAIT_OBJECT_0, ERROR_INVALID_PARAMETER},
                                System::Threading::{OpenProcess, WaitForSingleObject}};
                            // SYNCHRONIZE only. A reaped child may already have lost its PID.
                            let process = unsafe { OpenProcess(0x0010_0000, 0, pid) };
                            if process.is_null() {
                                assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(ERROR_INVALID_PARAMETER as i32));
                            } else {
                                let state = unsafe { WaitForSingleObject(process, 0) };
                                unsafe { CloseHandle(process); }
                                assert_eq!(state, WAIT_OBJECT_0, "fixture {pid} still running");
                            }
                        }
                        // Inject only after the real child exited. The worker must base its
                        // decision on the evidence it receives, not on the test's PID check.
                        if reaped == 1 {
                            match case {
                                "lost-terminal" => continue,
                                "reap" | "auth-reap" | "refresh-blocked" | "cancel-reap" => {
                                    if case == "cancel-reap" { cancel(); }
                                    assert_eq!(event["kind"],"complete","{event}");
                                    let code = if method == "account/read" {
                                        "codex_job_terminate_failed"
                                    } else {
                                        "codex_job_reap_timeout"
                                    };
                                    event = json!({"kind":"error","code":code,"message":"fixture-private-host-body"});
                                }
                                "forced-close" => assert_eq!(event["code"],"codex_close_timeout","{event}"),
                                _ => {}
                            }
                        }
                    }
                    core.event(json!({"generation":core.generation,"run":run,"sequence":sequence,"event":event}));
                    continue;
                }
            };
            let mut frame: Value = serde_json::from_slice(&bytes).unwrap();
            if frame["kind"] != "execution.command" { continue; }
            let action = required(&frame,"action").unwrap().to_owned();
            let mut payload = frame["payload"].take();
            if action == "start" {
                assert_eq!(starts,reaped);
                starts += 1;
                let marker = root.join(format!("{case}-live-{starts}"));
                let plan = json!({"case":case,"method":method,"attempt":starts,"marker":marker});
                let env = &mut payload["arguments"]["environment"];
                env["ALIASAGENT_TEST_PROGRAM"] = json!(std::env::current_exe().unwrap());
                env["ALIASAGENT_FAKE_SETUP"] = json!(plan.to_string());
                if method == "handshake" && case == "cancel" {
                    let stop = turn.state.active.lock().unwrap()["A"].stop.clone();
                    tokio::spawn(async move {
                        while !marker.exists() {
                            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                        }
                        stop.send_replace(true);
                    });
                }
            } else if action == "write" {
                let msg = &payload["message"];
                let name = required(msg,"method").unwrap();
                methods.push(name.to_owned());
                if name == method && case == "cancel" { cancel(); }
                if name == "turn/start" && verify_notices {
                    let input = msg["params"]["input"][0]["text"].as_str().unwrap();
                    assert_eq!(input.matches("operator_killed").count(),1);
                    assert!(!input.contains("other-secret"));
                }
                if name == "turn/start" && case == "recover" {
                    assert!(msg["params"]["input"][0]["text"].as_str().unwrap().contains("历史边界"));
                }
            }
            executions.command(core.generation.clone(),required(&frame,"run").unwrap().into(),action,payload).unwrap();
        };
        assert_eq!(starts,reaped,"{method} {case}");
        if backoff {
            assert!(tokio::time::Instant::now() < retry_at.expect("never entered backoff"));
        }
        if case == "timeout" && method != "handshake" {
            assert!(methods.iter().any(|m| m == method), "timeout before {method}");
        }
        if verify_notices {
            let expected = usize::from(matches!(case,"after"|"auth"|"cancel"));
            assert_eq!(group::pending_external_notices(turn).await.len(),expected);
            if !turn.cancelled() {
                let mut unsent = vec![];
                Delivery::load(turn,cfg,&model::Attempt::default(),&mut unsent).unwrap();
                assert_eq!(unsent.len(),expected);
            }
            let mut b = turn.clone();
            b.lease["memberId"] = json!("B");
            b.lease["requestId"] = json!("request");
            assert_eq!(group::pending_external_notices(&b).await.len(),1);
        }
        let retried = matches!(case,"retry"|"recover"|"refresh"|"forced-close");
        assert_eq!(starts,if retried { 2 } else if case == "exhaust" { 3 } else { 1 });
        let sent = methods.iter().filter(|v| *v=="turn/start").count();
        assert_eq!(live.gateway_attempts() as usize, sent);
        assert_eq!(sent,usize::from(retried || matches!(case,"after"|"redeliver")));
        if retried || case == "redeliver" {
            assert_eq!(result.unwrap().text,"ok");
        } else {
            let error = result.err().unwrap();
            match case {
                "reap" | "lost-terminal" | "refresh-blocked" | "auth-reap" | "cancel-reap" => {
                    assert!(!is_transient_setup_error(&error));
                    let data = error.data.as_ref().unwrap();
                    let reason = match (case,method) {
                        ("lost-terminal",_) => "host_drain_timeout",
                        (_,"account/read") => "codex_job_terminate_failed",
                        _ => "codex_job_reap_timeout",
                    };
                    assert_eq!(data["codexCleanupError"],reason,"{error:?}");
                    assert!(!format!("{error:?}").contains("fixture-private"));
                    match (case,method) {
                        ("refresh-blocked",_) => assert!(error.message.contains("缺少 aliasagent 服务")),
                        ("auth-reap",_) => assert_eq!(data["codexAuthFailed"],true),
                        (_,"handshake") => assert!(error.message.contains("握手失败")),
                        _ => {
                            assert_eq!(data["codexRpcCode"],-32603);
                            assert_eq!(data["codexMethod"],method);
                            if case == "cancel-reap" {
                                assert_eq!(error.message, "cancelled");
                            } else {
                                assert!(error.message.contains(reason));
                            }
                            if method == "mcpServerStatus/list" {
                                assert_eq!(data["directoryIncomplete"],true);
                            }
                        }
                    }
                }
                "auth" => assert_eq!(error.data.unwrap()["codexAuthFailed"],true),
                "cancel"|"backoff" => assert_eq!(error.message,"cancelled"),
                "timeout" | "backoff-timeout" => assert!(error.message.contains("超时")),
                "exit" => assert!(error.message.contains("退出码 17")),
                _ => assert_eq!(error.data.unwrap()["codexRpcCode"],-32603),
            }
        }
    }

    #[tokio::test]
    async fn fake_app_server_setup() {
        if let Ok(plan) = std::env::var("ALIASAGENT_FAKE_SETUP") {
            fake_child(&serde_json::from_str(&plan).unwrap());
            return;
        }
        let methods = ["account/read","thread/resume","thread/start","mcpServerStatus/list"];
        let mut cases = vec![("account/read","exhaust"),("account/read","recover"),
            ("account/read","exit"),("account/read","backoff"),("turn/start","after"),
            ("handshake","cancel"),("handshake","timeout"),("account/read","backoff-timeout"),
            ("handshake","reap"),("account/read","auth-reap"),("account/read","forced-close"),
            ("thread/start","lost-terminal"),("mcpServerStatus/list","refresh-blocked"),
            ("mcpServerStatus/list","refresh"),("thread/start","cancel-reap")];
        for method in methods {
            for case in ["retry","auth","cancel","timeout","reap"] { cases.push((method,case)); }
        }
        for (method,case) in cases {
            eprintln!("fake app-server {method} {case}");
            tokio::time::timeout(std::time::Duration::from_secs(25),fake_setup_case(method,case)).await.unwrap();
        }
    }

    #[test]
    fn transient_setup_classification() {
        for message in ["Codex 启动前退出","Codex App Server 已退出"] {
            assert!(is_transient_setup_error(&failed(message)));
        }
        for message in ["cancelled","Codex thread missing","login_required","Codex App Server 退出，退出码 1"] {
            assert!(!is_transient_setup_error(&failed(message)));
        }
        for data in [json!({"codexRpcCode":-32603,"codexAuthFailed":true}),
            json!({"codexRpcCode":-32603,"modelListUnsupported":true}),json!({"codexRpcCode":-32602})] {
            assert!(!is_transient_setup_error(&failed("rejected").with_data(data)));
        }
    }

    #[tokio::test]
    async fn codex_setup_reports_the_recovered_replacement() {
        use crate::native::chat::tests::Scratch;
        use crate::native::fixture;
        let scratch = Scratch::new();
        let (mut core, _) = fixture::with_pipe(&scratch.0);
        let sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                [&sid],
            )
            .unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        core.tx = tx;
        let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
        let mut cfg = model::Config::load(&core, &sid, None).unwrap();
        cfg.provider = json!({"kind":"codex","command":env!("CARGO")});
        let delivery = Delivery {
            previous: None,
            watermark: None,
            bootstrap: "full".into(),
            increment: String::new(),
            thread: Some("old".into()),
            retry: false,
            trigger_seq: None,
        };
        let worker = async {
            let (runner, guard, opened) = setup(&turn, &cfg, &json!([]), "role", &delivery)
                .await
                .unwrap();
            assert_eq!(opened.id, "new");
            assert!(opened.fresh);
            assert!(opened.recovered);
            drop(guard);
            let Runner::Codex(server) = runner else {
                panic!("wrong runner")
            };
            server.close(false).await;
        };
        let host = async {
            let mut seq = 0i64;
            let mut starts = 0;
            let mut methods = vec![];
            while let Some(bytes) = rx.recv().await {
                let frame: Value = serde_json::from_slice(&bytes).unwrap();
                match frame["action"].as_str() {
                    Some("start") => {
                        starts += 1;
                        seq = 1;
                        core.event(json!({"generation":core.generation,"run":frame["run"],
                            "sequence":1,"event":{"kind":"started","pid":42}}));
                    }
                    Some("write") => {
                        let msg = &frame["payload"]["message"];
                        let method = msg["method"].as_str().unwrap_or_default();
                        methods.push(method.to_owned());
                        seq += 1;
                        let reply = match method {
                            "thread/resume" => json!({"id":msg["id"],"error":{"message":"no rollout found for thread old"}}),
                            "thread/start" => json!({"id":msg["id"],"result":{"thread":{"id":"new"}}}),
                            other => panic!("unexpected method {other}"),
                        };
                        core.event(json!({"generation":core.generation,"run":frame["run"],"sequence":seq,
                            "event":{"kind":"message","message":reply}}));
                    }
                    Some("closeInput") => {
                        seq += 1;
                        core.event(json!({"generation":core.generation,"run":frame["run"],"sequence":seq,
                            "event":{"kind":"complete"}}));
                        break;
                    }
                    _ => {}
                }
            }
            assert_eq!(starts, 1);
            methods
        };
        let ((), methods) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(worker, host)
        })
        .await
        .unwrap();
        assert_eq!(methods, ["thread/resume", "thread/start"]);
        turn.finish();
    }

    // The recovered phase must stay visible until the first real output and
    // must not be overwritten by the sending phase of the same request.
    #[tokio::test]
    async fn recovered_phase_replaces_only_the_first_sending() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        use crate::native::fixture;
        use base64::{Engine, engine::general_purpose::STANDARD};
        let scratch = Scratch::new();
        let (core, mut rx) = fixture::with_pipe(&scratch.0);
        core.peers.lock().unwrap().insert(
            1,
            crate::native::Peer {
                participant: None,
                workspace: None,
                compact: true,
                device: None,
                pending: Arc::new(tokio::sync::Semaphore::new(1)),
            },
        );
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "A");
        turn.lease["mode"] = json!("reaction");
        turn.lease["stepId"] = json!("o2-step");
        turn.lease["attemptId"] = json!("o2-attempt");
        let live = group::RunningStep::register(&core, &sid, &turn).unwrap().unwrap();
        turn.running = Some(live.clone());
        assert_eq!(live.gateway_attempts(), 0);
        let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        cfg.provider = json!({"kind":"codex"});
        let guard = Guard::register(&turn, &cfg, &json!([]));
        let server = Server::protocol_test(&core);
        let worker = async {
            let mut runner = Runner::Codex(server);
            let result = turns(
                &mut runner,
                &guard,
                &turn,
                &cfg,
                &mut Meter::default(),
                "new",
                "input".into(),
                true,
            )
            .await;
            let error = match result {
                Ok(_) => panic!("a member reply without a submission must be corrected"),
                Err(error) => error,
            };
            assert_eq!(error.message, "protocol_corrections_exhausted");
        };
        let host = async {
            let mut phases: Vec<(String, String)> = vec![];
            let mut seq = 0i64;
            let mut rounds = 0;
            while let Some(bytes) = rx.recv().await {
                let frame: Value = serde_json::from_slice(&bytes).unwrap();
                if frame["kind"] == "text" {
                    let msg: Value =
                        serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
                    if msg["method"] == "agent.event"
                        && msg["params"]["type"] == "external.phase"
                    {
                        phases.push((
                            msg["params"]["data"]["phase"].as_str().unwrap().to_owned(),
                            msg["params"]["data"]["label"].as_str().unwrap().to_owned(),
                        ));
                    }
                    continue;
                }
                if frame["action"].as_str() != Some("write") {
                    continue;
                }
                let msg = &frame["payload"]["message"];
                assert_eq!(msg["method"], "turn/start");
                rounds += 1;
                assert_eq!(live.gateway_attempts(), rounds);
                let run = frame["run"].clone();
                for message in [
                    json!({"id":msg["id"],"result":{"turn":{"id":"t1"}}}),
                    json!({"method":"item/agentMessage/delta","params":{"threadId":"new","turnId":"t1","itemId":"i","delta":"reply"}}),
                    json!({"method":"turn/completed","params":{"threadId":"new","turn":{"id":"t1","status":"completed"}}}),
                ] {
                    seq += 1;
                    core.event(json!({"generation":core.generation,"run":run,"sequence":seq,
                        "event":{"kind":"message","frame":STANDARD.encode(format!("{}\n",message)),"message":message}}));
                }
                if rounds == 5 {
                    break;
                }
            }
            phases
        };
        let ((), phases) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(worker, host)
        })
        .await
        .unwrap();
        let sending = ("sending".to_owned(), "正在等待外部模型回复…".to_owned());
        assert_eq!(
            phases,
            vec![
                ("recovered".to_owned(), RECOVERED_LABEL.to_owned()),
                sending.clone(),
                sending.clone(),
                sending.clone(),
                sending,
            ]
        );
        assert_eq!(live.progress(true)["gatewayAttempts"], 5);
        turn.finish();
    }

    #[tokio::test]
    async fn deliver_bootstraps_recent_context_only_for_a_recovered_thread() {
        use crate::native::chat::tests::Scratch;
        use crate::native::fixture;
        use base64::{Engine, engine::general_purpose::STANDARD};
        let scratch = Scratch::new();
        for recovered in [false, true] {
            let (mut core, _) = fixture::with_pipe(&scratch.0);
            let sid = new_id();
            let (tx, mut rx) = tokio::sync::mpsc::channel(64);
            core.tx = tx;
            {
                let conn = db(&core).unwrap();
                conn.execute(
                    "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                    [&sid],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO messages(id,seq,session_id,role,content,created_at) VALUES(?2,1,?1,'user','之前聊到项目代号蓝鲸',1)",
                    params![sid, format!("old-row-{recovered}")],
                )
                .unwrap();
            }
            let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
            let mut cfg = model::Config::load(&core, &sid, None).unwrap();
            cfg.provider = json!({"kind":"codex"});
            let guard = Guard::register(&turn, &cfg, &json!([]));
            let delivery = Delivery {
                previous: None,
                watermark: Some(1),
                bootstrap: "【情境】你正在与用户单聊。".into(),
                increment: "增量触发消息".into(),
                thread: Some("old".into()),
                retry: false,
                trigger_seq: None,
            };
            let server = Server::protocol_test(&core);
            let worker = async {
                let opened = ThreadOpen {
                    id: "new".into(),
                    fresh: recovered,
                    recovered,
                };
                let reply = deliver(
                    &turn,
                    &cfg,
                    &mut Meter::default(),
                    &mut model::Attempt::default(),
                    delivery,
                    vec![],
                    (Runner::Codex(server), guard, opened),
                )
                .await
                .unwrap();
                assert_eq!(reply.text, "回复");
            };
            let host = async {
                let mut seq = 0i64;
                let mut input = String::new();
                while let Some(bytes) = rx.recv().await {
                    let frame: Value = serde_json::from_slice(&bytes).unwrap();
                    match frame["action"].as_str() {
                        Some("write") => {
                            let msg = &frame["payload"]["message"];
                            assert_eq!(msg["method"], "turn/start");
                            input = msg["params"]["input"][0]["text"]
                                .as_str()
                                .unwrap()
                                .to_owned();
                            let run = frame["run"].clone();
                            for message in [
                                json!({"id":msg["id"],"result":{"turn":{"id":"t1"}}}),
                                json!({"method":"item/agentMessage/delta","params":{"threadId":"new","turnId":"t1","itemId":"i","delta":"回复"}}),
                                json!({"method":"turn/completed","params":{"threadId":"new","turn":{"id":"t1","status":"completed"}}}),
                            ] {
                                seq += 1;
                                core.event(json!({"generation":core.generation,"run":run,"sequence":seq,
                                    "event":{"kind":"message","frame":STANDARD.encode(format!("{}\n",message)),"message":message}}));
                            }
                        }
                        Some("closeInput") => {
                            seq += 1;
                            core.event(json!({"generation":core.generation,"run":frame["run"],
                                "sequence":seq,"event":{"kind":"complete"}}));
                            break;
                        }
                        _ => {}
                    }
                }
                input
            };
            let ((), input) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
                tokio::join!(worker, host)
            })
            .await
            .unwrap();
            if recovered {
                assert!(input.starts_with("【情境】你正在与用户单聊。"));
                assert!(input.contains(delivery::RECOVERY_HEADER));
                assert!(input.contains("用户：之前聊到项目代号蓝鲸"));
            } else {
                assert_eq!(input, "增量触发消息");
            }
            let saved: String = db(&core)
                .unwrap()
                .query_row(
                    "SELECT external_thread_id FROM sessions WHERE id=?1",
                    [&sid],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(saved, "new");
            turn.finish();
            forget(&sid);
        }
    }
}

#[tokio::test]
async fn early_turn_notification_and_late_frames_stay_distinct() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let turn = work_turn(&core, &sid, "A");
    *turn.active_attempt.lock().unwrap() = Some("unit".to_owned());
    let mut record = ExchangeHistory::new(&turn, "thread", 12, false);
    let early=b" {\"method\":\"item/started\",\"params\":{\"threadId\":\"thread\",\"turnId\":\"bound\"}}\r\n";
    let late =
        b"{\"method\":\"item/started\",\"params\":{\"threadId\":\"thread\",\"turnId\":\"old\"}}\n";
    for raw in [
        early.as_slice(),
        late.as_slice(),
        br#"{"id":12,"result":{"turn":{"id":"bound"}}}"#,
        late,
        br#"{"method":"turn/completed","params":{"turn":{"id":"bound"}}}"#,
    ] {
        record
            .inbound(&serde_json::from_slice(raw).unwrap(), raw)
            .unwrap();
    }
    record.interrupt = Some(13);
    use base64::Engine;
    record
        .tail(&json!({"kind":"message","message":{"id":13,"result":{}},
       "frame":base64::engine::general_purpose::STANDARD.encode(b"{\"id\":13,\"result\":{}}\n")}))
        .unwrap();
    let q = json!({"sessionId":sid,"memberId":"A","attemptId":"unit"});
    let rows = history::read(&core, &q).unwrap();
    assert_eq!(rows["events"].as_array().unwrap().len(), 4);
    let mut q = q;
    q["eventSeq"] = rows["events"][0]["seq"].clone();
    assert_eq!(
        history::read(&core, &q).unwrap()["events"][0]["text"]
            .as_str()
            .unwrap()
            .as_bytes(),
        early
    );
    turn.finish();
}

#[tokio::test]
async fn emit_phase_broadcasts_live_event_without_persisting_messages() {
    use crate::native::{
        chat::tests::{Scratch, tracked_group, work_turn},
        fixture,
    };
    let root = Scratch::new();
    let (core, mut rx) = fixture::with_pipe(&root.0);
    core.peers.lock().unwrap().insert(
        1,
        crate::native::Peer {
            participant: None,
            workspace: None,
            compact: true,
            device: None,
            pending: Arc::new(tokio::sync::Semaphore::new(1)),
        },
    );
    let sid = tracked_group(&core);
    let mut turn = work_turn(&core, &sid, "A");
    turn.lease["stepId"] = json!("phase");
    turn.lease["attemptId"] = json!("phase-attempt");
    turn.running = group::RunningStep::register(&core, &sid, &turn).unwrap();
    // Drain turn-start frames before emitting phases.
    while rx.try_recv().is_ok() {}
    let msg_count_before: i64 = db(&core)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM messages WHERE session_id=?1", [&sid], |r| r.get(0))
        .unwrap();

    emit_phase(&turn, "starting", "正在启动外部执行器…");
    emit_phase(&turn, "thread", "正在建立外部会话…");
    emit_phase(&turn, "sending", "正在等待外部模型回复…");

    let mut phases = Vec::new();
    let mut progress = Vec::new();
    while let Ok(frame) = rx.try_recv() {
        let outer: Value = serde_json::from_slice(&frame).unwrap();
        if outer["kind"] != "text" {
            continue;
        }
        let msg: Value = serde_json::from_str(outer["text"].as_str().unwrap()).unwrap();
        if msg["params"]["type"] == "group.step.progress" {
            progress.push(msg["params"]["data"].clone());
        }
        if msg["method"] == "agent.event" && msg["params"]["type"] == "external.phase" {
            assert_eq!(msg["params"]["sessionId"], sid);
            assert_eq!(msg["params"]["groupId"], sid);
            assert_eq!(msg["params"]["memberId"], "A");
            phases.push((
                msg["params"]["data"]["phase"].as_str().unwrap().to_owned(),
                msg["params"]["data"]["label"].as_str().unwrap().to_owned(),
            ));
        }
    }
    assert_eq!(
        phases,
        vec![
            ("starting".to_owned(), "正在启动外部执行器…".to_owned()),
            ("thread".to_owned(), "正在建立外部会话…".to_owned()),
            ("sending".to_owned(), "正在等待外部模型回复…".to_owned()),
        ]
    );
    assert_eq!(progress.len(), phases.len());
    for (i, (phase, label)) in phases.iter().enumerate() {
        assert_eq!(progress[i]["progressSeq"], i + 1);
        assert_eq!(progress[i]["phase"], *phase);
        assert_eq!(progress[i]["phaseLabel"], *label);
    }
    emit_phase(&turn, "recovered", RECOVERED_LABEL);
    turn.begin_step_tool("group_work").complete();
    let restored = turn.running.as_ref().unwrap().progress(true);
    assert_eq!(restored["phase"], "recovered");
    assert_eq!(restored["phaseLabel"], RECOVERED_LABEL);
    assert_eq!(restored["progressSeq"], 6);
    assert_eq!(restored["toolCallsCompleted"], 1);
    assert!(restored["activeTool"].is_null());
    let msg_count_after: i64 = db(&core)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM messages WHERE session_id=?1", [&sid], |r| r.get(0))
        .unwrap();
    assert_eq!(msg_count_after, msg_count_before);
    turn.finish();
}

#[tokio::test]
async fn deliver_preserves_primary_host_error_and_allows_clean_post_turn_close_timeout() {
    use crate::native::chat::tests::Scratch;
    use crate::native::fixture;
    // Case A: completed turn + codex_close_timeout on closeInput -> succeeds with single turn/start.
    {
        let scratch = Scratch::new();
        let (mut core, _) = fixture::with_pipe(&scratch.0);
        let sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                [&sid],
            )
            .unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        core.tx = tx;
        let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
        let mut cfg = model::Config::load(&core, &sid, None).unwrap();
        cfg.provider = json!({"kind":"codex","command":env!("CARGO")});
        let worker = async {
            let mut meter = Meter::default();
            let mut attempt = model::Attempt::default();
            execute(&turn, &cfg, &mut meter, &mut attempt, "role", &json!([])).await
        };
        let host = async {
            use base64::{Engine, engine::general_purpose::STANDARD};
            let send_msg = |seq: &mut i64, run: &Value, payload: Value| {
                *seq += 1;
                let frame_b64 = STANDARD.encode(payload.to_string().as_bytes());
                core.event(json!({
                    "generation": core.generation,
                    "run": run,
                    "sequence": *seq,
                    "event": {"kind": "message", "frame": frame_b64, "message": payload}
                }));
            };
            let mut seq = 0i64;
            let mut turn_starts = 0usize;
            while let Some(bytes) = rx.recv().await {
                let frame: Value = serde_json::from_slice(&bytes).unwrap();
                match frame["action"].as_str() {
                    Some("start") => {
                        seq = 1;
                        core.event(json!({"generation":core.generation,"run":frame["run"],
                            "sequence":1,"event":{"kind":"started","pid":42}}));
                    }
                    Some("write") => {
                        let msg = &frame["payload"]["message"];
                        let method = msg["method"].as_str().unwrap_or_default();
                        match method {
                            "initialize" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"userAgent":"fake"}}));
                            }
                            "account/read" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"account":{"email":"a@b"},"requiresOpenaiAuth":false}}));
                            }
                            "mcpServerStatus/list" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"data":[{"name":"aliasagent","tools":{},"toolsError":null}]}}));
                            }
                            "thread/start" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"thread":{"id":"t-clean"}}}));
                            }
                            "turn/start" => {
                                turn_starts += 1;
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"turn":{"id":"turn-1"}}}));
                                send_msg(&mut seq, &frame["run"], json!({"method":"item/agentMessage/delta","params":{"threadId":"t-clean","turnId":"turn-1","delta":"done-ok"}}));
                                send_msg(&mut seq, &frame["run"], json!({"method":"turn/completed","params":{"threadId":"t-clean","turn":{"id":"turn-1","status":"completed"}}}));
                            }
                            _ => {}
                        }
                    }
                    Some("closeInput") => {
                        seq += 1;
                        core.event(json!({"generation":core.generation,"run":frame["run"],"sequence":seq,
                            "event":{"kind":"error","code":"codex_close_timeout"}}));
                        break;
                    }
                    _ => {}
                }
            }
            turn_starts
        };
        let (result, turn_starts) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(worker, host)
        })
        .await
        .unwrap();
        assert_eq!(turn_starts, 1);
        let reply = match result {
            Ok(r) => r,
            Err(err) => panic!("clean codex_close_timeout after turn/completed must succeed, got: {err}"),
        };
        assert!(reply.text.contains("done-ok"), "reply={}", reply.text);
        turn.finish();
    }

    // Case B: mid-turn host error (e.g. codex_event_backpressure) -> preserved verbatim, NOT overwritten by tail_failed.
    {
        let scratch = Scratch::new();
        let (mut core, _) = fixture::with_pipe(&scratch.0);
        let sid = new_id();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?1,'general','single',1,1)",
                [&sid],
            )
            .unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        core.tx = tx;
        let turn = Turn::begin(&core, &sid, Value::Null).unwrap();
        let mut cfg = model::Config::load(&core, &sid, None).unwrap();
        cfg.provider = json!({"kind":"codex","command":env!("CARGO")});
        let worker = async {
            let mut meter = Meter::default();
            let mut attempt = model::Attempt::default();
            execute(&turn, &cfg, &mut meter, &mut attempt, "role", &json!([])).await
        };
        let host = async {
            use base64::{Engine, engine::general_purpose::STANDARD};
            let send_msg = |seq: &mut i64, run: &Value, payload: Value| {
                *seq += 1;
                let frame_b64 = STANDARD.encode(payload.to_string().as_bytes());
                core.event(json!({
                    "generation": core.generation,
                    "run": run,
                    "sequence": *seq,
                    "event": {"kind": "message", "frame": frame_b64, "message": payload}
                }));
            };
            let mut seq = 0i64;
            while let Some(bytes) = rx.recv().await {
                let frame: Value = serde_json::from_slice(&bytes).unwrap();
                match frame["action"].as_str() {
                    Some("start") => {
                        seq = 1;
                        core.event(json!({"generation":core.generation,"run":frame["run"],
                            "sequence":1,"event":{"kind":"started","pid":42}}));
                    }
                    Some("write") => {
                        let msg = &frame["payload"]["message"];
                        let method = msg["method"].as_str().unwrap_or_default();
                        match method {
                            "initialize" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"userAgent":"fake"}}));
                            }
                            "account/read" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"account":{"email":"a@b"},"requiresOpenaiAuth":false}}));
                            }
                            "mcpServerStatus/list" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"data":[{"name":"aliasagent","tools":{},"toolsError":null}]}}));
                            }
                            "thread/start" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"thread":{"id":"t-err"}}}));
                            }
                            "turn/start" => {
                                send_msg(&mut seq, &frame["run"], json!({"id":msg["id"],"result":{"turn":{"id":"turn-err"}}}));
                                seq += 1;
                                core.event(json!({"generation":core.generation,"run":frame["run"],"sequence":seq,
                                    "event":{"kind":"error","code":"codex_event_backpressure"}}));
                                break;
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::join!(worker, host)
        })
        .await
        .unwrap();
        let err = match result {
            Err(e) => e,
            Ok(_) => panic!("expected primary host error"),
        };
        assert!(
            err.message.contains("codex_event_backpressure"),
            "primary error must be preserved, got: {}",
            err.message
        );
        assert!(
            !err.message.contains("外部执行器尾帧未完整保存"),
            "must not mask primary error with tail_failed: {}",
            err.message
        );
        turn.finish();
    }
}
