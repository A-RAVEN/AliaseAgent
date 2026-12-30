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
) {
    clean &= run.send("closeInput", json!({})).is_ok();
    let drained = tokio::time::timeout(grace + std::time::Duration::from_secs(6), async {
        while let Some(frame) = run.next().await? {
            if let Some(h) = history.as_mut() {
                h.tail(&frame)?;
            }
        }
        Ok::<(), RpcError>(())
    })
    .await;
    if !clean || !matches!(drained, Ok(Ok(()))) {
        if let Some(h) = history.as_ref() {
            h.tail_failed
                .store(true, std::sync::atomic::Ordering::Release);
        }
        eprintln!("[native] external shutdown incomplete");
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
    async fn close(self) {
        match self {
            Self::Codex(s) => s.close().await,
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

async fn setup(
    turn: &Turn,
    cfg: &model::Config,
    defs: &Value,
    system: &str,
    delivery: &Delivery,
) -> Result<(Runner, Guard, ThreadOpen), RpcError> {
    if cfg.provider["kind"] == "antigravity" {
        let mut guard = Guard::register(turn, cfg, defs);
        let first = acp::setup(turn, cfg, system, delivery, &guard).await;
        let (client, opened) = match first {
            Err(e) if turn.member().is_some() && acp::disconnected(&e) => {
                turn.check()?;
                guard.renew();
                acp::setup(turn, cfg, system, delivery, &guard).await?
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
    for retry in [false, true] {
        turn.check()?;
        let guard = Guard::register(turn, cfg, defs);
        emit_phase(turn, "starting", "正在启动外部执行器…");
        let mut server = Server::open(
            &turn.core,
            &cfg.provider,
            &cfg.workspace,
            Some((&key, &guard.token)),
        )
        .await?;
        if server.trusted
            && let Some(id) = thread.as_deref()
            && delivery.previous.as_deref() == Some(id)
        {
            server.migration =
                migration::Migration::prepare(&turn.core, &key, &turn.sid, id).await?;
        }
        emit_phase(turn, "thread", "正在建立外部会话…");
        let next = open_thread(
            &mut server,
            cfg,
            system,
            thread.as_deref(),
            delivery.retry || retry,
            turn.member().is_some(),
            &guard,
        )
        .await?;
        opened.merge(next);
        if turn.member().is_some() {
            let result = server.catalog(&opened.id, turn.mode() == "owner").await;
            if let Err(e) = result {
                if retry
                    || e.data
                        .as_ref()
                        .is_some_and(|data| data["directoryIncomplete"] == true)
                {
                    drop(guard);
                    server.close().await;
                    return Err(e);
                }
                // No user input has been sent. Reopen just this member, keep
                // the same thread, and verify the new catalog before delivery.
                eprintln!(
                    "[native] codex group catalog unavailable, refreshing once: {}",
                    e.message
                );
                thread = Some(opened.id.clone());
                drop(guard);
                server.close().await;
                continue;
            }
        }
        return Ok((Runner::Codex(server), guard, opened));
    }
    Err(failed("Codex 无法准备成员工具"))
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
    loop {
        turn.check()?;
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
    let delivery = Delivery::load(turn, cfg, attempt)?;
    let mut stop = turn.stop.clone();
    let opened = tokio::select! {biased;
        _=stop.changed()=>return Err(failed("cancelled")),
        r=setup(turn,cfg,defs,system,&delivery)=>r?,
    };
    deliver(turn, cfg, meter, attempt, delivery, opened).await
}

async fn deliver(
    turn: &Turn,
    cfg: &model::Config,
    meter: &mut Meter,
    attempt: &mut model::Attempt,
    delivery: Delivery,
    (mut server, guard, opened): (Runner, Guard, ThreadOpen),
) -> Result<Reply, RpcError> {
    let ThreadOpen {
        id: thread,
        fresh,
        recovered,
    } = opened;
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
    let outcome = turns(&mut server, &guard, turn, cfg, meter, &thread, input, recovered).await;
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
    server.close().await;
    if tail_failed.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)) {
        return Err(failed("外部执行器尾帧未完整保存，停止后续操作"));
    }
    turn.check()?;
    let reply = outcome?;
    delivery.save(turn, cfg, &thread)?;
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
            assert!(delivery.save(&t, &cfg, "continued").is_err());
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
            server.close().await;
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
