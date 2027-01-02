//! Native conversation owner. SQLite transactions stay short and never
//! straddle a model or tool call. Each group has a serialized command stream
//! to its scheduler, while independent member turns run concurrently.
use super::{Core, RpcError, RpcResult, Run, new_id, now_ms, store, tools};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tokio::sync::{
    Mutex as AsyncMutex, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, watch,
};

mod board;
pub(super) mod brief;
mod cross;
pub(super) mod participation;
mod display;
pub(crate) mod external;
mod fold;
mod group;
pub(super) mod history;
pub(super) mod independent;
mod ledger;
mod model;
pub(super) mod recall;
mod speech;
mod continuation;
pub(super) mod presentation;
#[cfg(test)]
mod tests;
mod usage;
mod work;
pub(super) use ledger::{PROCESS_EVIDENCE, WORK_PROJECTION, activity_page};
pub(super) use model::media::member_info;
pub(crate) use model::projection::links::rewrite as rewrite_links;
pub(super) use usage::last_usage;
pub(in crate::native) use fold::first_marker_kind;
pub(crate) use model::prompt_layers;
pub(crate) use model::{sanitize_mobile_rpc_response, sanitize_mobile_turn_failed};
/// Five-layer prompt metadata for the read-only diagnostics (`group.view`,
/// `prompt.layers.inspect`). Loading never fails a view: callers decide.
pub(crate) fn prompt_layers_for(
    core: &Core,
    sid: &str,
    member: Option<&str>,
    conn: &Connection,
) -> Result<(Vec<Value>, String), RpcError> {
    let cfg = model::Config::load_readonly(core, sid, member, conn)?;
    Ok((cfg.prompt_layers.clone(), cfg.prompt_layers_hash.clone()))
}
/// Draft previews reuse the live window and executor kind when the instance
/// exists, so truncation and L1 de-duplication match the real assembly.
pub(crate) fn prompt_scope(
    core: &Core,
    sid: &str,
    member: Option<&str>,
    conn: &Connection,
) -> Option<(i64, bool)> {
    let cfg = model::Config::load_readonly(core, sid, member, conn).ok()?;
    Some((cfg.window, cfg.external()))
}
pub(crate) fn link_path(raw: &str, workspace: &std::path::Path) -> Option<PathBuf> {
    model::projection::links::image_path(workspace, raw)
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::invalid(message)
}
fn failed(message: impl Into<String>) -> RpcError {
    RpcError::new(-32603, message)
}
fn required<'a>(v: &'a Value, name: &str) -> Result<&'a str, RpcError> {
    v[name]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| invalid(format!("缺少有效字符串 {name}")))
}
fn opt<'a>(v: &'a Value, name: &str) -> Result<Option<&'a str>, RpcError> {
    if v[name].is_null() {
        Ok(None)
    } else {
        required(v, name).map(Some)
    }
}
fn db(core: &Core) -> Result<MutexGuard<'_, Connection>, RpcError> {
    core.db.lock().map_err(|_| failed("数据库锁异常"))
}
fn digest(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
fn parse(raw: Option<String>) -> Value {
    raw.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
fn is_group(db: &Connection, sid: &str) -> Result<bool, RpcError> {
    db.query_row(
        "SELECT kind='group' FROM sessions WHERE id=?1",
        [sid],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| invalid(format!("会话 {sid} 不存在")))
}
fn event(core: &Core, sid: &str, group: bool, member: Option<&str>, kind: &str, data: Value) {
    let mut envelope = json!({"sessionId":sid,"type":kind,"data":data});
    if group {
        envelope["groupId"] = json!(sid);
    }
    if let Some(id) = member {
        envelope["memberId"] = json!(id);
    }
    core.notify("agent.event", envelope);
}

#[derive(Clone)]
struct ActiveTurn {
    request: Option<String>,
    stop: watch::Sender<bool>,
    step: std::sync::Weak<group::RunningStep>,
}
impl ActiveTurn {
    fn cancel(&self, core: &Core) {
        if let Some(step) = self.step.upgrade() {
            step.cancel(core);
        } else {
            self.stop.send_replace(true);
        }
    }
}
impl std::ops::Deref for ActiveTurn {
    type Target = watch::Sender<bool>;
    fn deref(&self) -> &Self::Target { &self.stop }
}

#[derive(Default)]
struct Slot {
    writes: Arc<RwLock<()>>,
    active: Mutex<HashMap<String, ActiveTurn>>,
    idle_folds: Mutex<HashMap<String, watch::Sender<bool>>>,
    generating: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    started_folds: Mutex<HashMap<String, watch::Sender<bool>>>,
    folding: Mutex<HashMap<String, String>>,
    latest: Mutex<HashMap<String, Value>>,
    previous: Mutex<HashMap<String, usage::forecast::Previous>>,
    single: Mutex<Option<Pending>>,
    prefixes: Mutex<HashMap<String, fold::Prefix>>,
    running: Mutex<HashMap<String, Arc<group::RunningStep>>>,
    jobs: Mutex<HashMap<String, Arc<group::BackgroundJobEntry>>>,
    chain: AsyncMutex<group::Chain>,
}
impl Slot {
    fn cancel_active(&self, core: &Core, member: Option<&str>) {
        // Capture the actual turns. Never hold the registry lock while broadcasting.
        let turns: Vec<_> = self.active.lock().unwrap().iter()
            .filter(|(id, _)| member.is_none_or(|target| target == id.as_str()))
            .map(|(_, active)| active.clone())
            .collect();
        for turn in turns {
            turn.cancel(core);
        }
    }
    fn enter(&self) -> Result<OwnedRwLockReadGuard<()>, RpcError> {
        self.writes
            .clone()
            .try_read_owned()
            .map_err(|_| invalid("会话正在删除"))
    }
    /// Reserve the client ID before configuration, image validation or SQLite
    /// admission. Identical retries share the very first result, including an
    /// early validation failure for which no durable receipt can exist yet.
    fn reserve(&self, receipt: Option<&Receipt>) -> Result<Reservation<'_>, RpcError> {
        let mut single = self.single.lock().unwrap();
        if let Some(pending) = single.as_ref() {
            if let (Some(first), Some(next)) = (&pending.receipt, receipt)
                && first.client == next.client
            {
                if first.fingerprint != next.fingerprint {
                    return Err(invalid("clientSendId 已用于不同的发送载荷"));
                }
                return Ok(Reservation::Follow(pending.response.clone()));
            }
            return Ok(Reservation::Busy);
        }
        let (tx, response) = watch::channel(None);
        *single = Some(Pending {
            receipt: receipt.cloned(),
            response,
        });
        Ok(Reservation::Lead(Lead { slot: self, tx }))
    }
}

struct Pending {
    receipt: Option<Receipt>,
    response: watch::Receiver<Option<RpcResult>>,
}
enum Reservation<'a> {
    Lead(Lead<'a>),
    Follow(watch::Receiver<Option<RpcResult>>),
    Busy,
}
struct Lead<'a> {
    slot: &'a Slot,
    tx: watch::Sender<Option<RpcResult>>,
}
impl Drop for Lead<'_> {
    fn drop(&mut self) {
        self.slot.single.lock().unwrap().take();
    }
}
fn slots() -> &'static Mutex<HashMap<String, Arc<Slot>>> {
    static ALL: OnceLock<Mutex<HashMap<String, Arc<Slot>>>> = OnceLock::new();
    ALL.get_or_init(Default::default)
}
fn slot(sid: &str) -> Arc<Slot> {
    slots()
        .lock()
        .unwrap()
        .entry(sid.into())
        .or_default()
        .clone()
}
pub fn snapshot(session: &str, member: Option<&str>) -> Option<Value> {
    let state = slots().lock().unwrap().get(session).cloned()?;
    state
        .latest
        .lock()
        .unwrap()
        .get(member.unwrap_or(""))
        .cloned()
}
pub fn running(session: &str) -> Vec<String> {
    let Some(state) = slots().lock().unwrap().get(session).cloned() else {
        return vec![];
    };
    let mut ids: Vec<_> = state.active.lock().unwrap().keys().cloned().collect();
    ids.sort();
    ids
}

/// Live member steps of a group, in start order. The registry lives on the
/// session slot so readers never wait for the scheduler's async chain lock.
pub(crate) fn running_steps(session: &str) -> Vec<Arc<group::RunningStep>> {
    let Some(state) = slots().lock().unwrap().get(session).cloned() else {
        return vec![];
    };
    let mut steps: Vec<_> = state.running.lock().unwrap().values().cloned().collect();
    steps.sort_by(|a, b| {
        a.started_at
            .cmp(&b.started_at)
            .then_with(|| a.step_id.cmp(&b.step_id))
    });
    steps
}
pub(crate) fn running_step(session: &str, step_id: &str) -> Option<Arc<group::RunningStep>> {
    slots()
        .lock()
        .unwrap()
        .get(session)
        .and_then(|state| state.running.lock().unwrap().get(step_id).cloned())
}
pub(crate) fn running_step_values(
    session: &str,
    client: Option<&str>,
    can_skip: bool,
) -> Vec<Value> {
    running_steps(session)
        .into_iter()
        .filter(|step| client.is_none_or(|id| step.client_send_id.as_deref() == Some(id)))
        .map(|step| step.progress(can_skip))
        .collect()
}
pub(super) fn unregister_running(session: &str, step_id: &str) {
    if let Some(state) = slots().lock().unwrap().get(session).cloned() {
        state.running.lock().unwrap().remove(step_id);
    }
}

/// Queue the exclusive lock before cancelling. New admissions stay blocked
/// until the caller commits (or rolls back) the delete transaction.
pub async fn drain(core: &Core, id: &str) -> Result<OwnedRwLockWriteGuard<()>, RpcError> {
    let state = slot(id);
    let exclusive = state.writes.clone().write_owned();
    tokio::pin!(exclusive);
    tokio::select! {biased;
        guard=&mut exclusive=>return Ok(guard),
        _=std::future::ready(())=>{}
    }
    if is_group(&*db(core)?, id)? {
        group::cancel(core, id, None).await?;
    }
    state.cancel_active(core, None);
    for list in [&state.idle_folds, &state.started_folds] {
        for sender in list.lock().unwrap().values() {
            let _ = sender.send(true);
        }
    }
    Ok(exclusive.await)
}
pub fn idle(sid: &str) -> Result<OwnedRwLockWriteGuard<()>, RpcError> {
    slot(sid)
        .writes
        .clone()
        .try_write_owned()
        .map_err(|_| invalid("会话正在执行任务"))
}
/// Archiving needs an idle chain without paused steps. A locked chain counts
/// as busy instead of blocking, and nothing is cancelled by this check.
pub(super) fn archive_idle(sid: &str) -> Result<(), RpcError> {
    group::archive_idle(sid)
}
pub fn forget(id: &str) {
    slots().lock().unwrap().remove(id);
}

/// A roster or identity change drops every cached prefix plan of the session.
pub fn forget_prefixes(id: &str) {
    if let Some(state) = slots().lock().unwrap().get(id) {
        state.prefixes.lock().unwrap().clear();
    }
}

/// Called only after the delete commits, while the writer lock still excludes new sends.
pub(super) async fn forget_deleted(core: &Core, id: &str) {
    let state = slots().lock().unwrap().remove(id);
    if let Some(state) = state {
        state.chain.lock().await.discard_pauses(core, id);
    }
}

/// Keep a failed or unchanged workspace edit from consuming a valid pause.
pub(super) fn change_workspace(
    core: &Core,
    id: &str,
    commit: impl FnOnce() -> Result<(), RpcError>,
) -> Result<(), RpcError> {
    let state = slot(id);
    let mut chain = state.chain.try_lock().map_err(|_| invalid("群正在执行任务"))?;
    commit()?;
    chain.discard_pauses(core, id);
    Ok(())
}

#[derive(Clone)]
struct Turn {
    _writing: Arc<OwnedRwLockReadGuard<()>>,
    effects: Arc<RwLock<()>>,
    core: Core,
    sid: String,
    lease: Value,
    state: Arc<Slot>,
    stop: watch::Receiver<bool>,
    run_id: String,
    video: Arc<Mutex<model::media::Delivery>>,
    positions: Arc<Mutex<display::Positions>>,
    reminders: Arc<Mutex<Vec<(i64,String)>>>,
    published: Arc<Mutex<Vec<i64>>>,
    dispatch: Arc<Mutex<work::dispatch::State>>,
    rejected_claims: Arc<Mutex<Vec<String>>>,
    work_execution: Option<String>,
    // Host-only. Never populated from model input, public roles or a lease supplied by a caller.
    direct_owner: bool,
    auto_ticket: Option<String>,
    review_versions: Arc<Mutex<Option<std::collections::BTreeMap<String,(i64,Value)>>>>,
    response_id: Option<String>,
    active_attempt: Arc<Mutex<Option<String>>>,
    read_evidence: Arc<Mutex<work::automatic::ReadEvidence>>,
    speech: Option<Arc<speech::Speech>>,
    external_read_polls: Arc<Mutex<HashMap<(String, String), cross::ReadPollSnapshot>>>,
    delegated_by: Option<Arc<Turn>>,
    running: Option<Arc<group::RunningStep>>,
}
struct StepToolGuard<'a> {
    turn: &'a Turn,
    id: Option<u64>,
    completed: bool,
}

impl StepToolGuard<'_> {
    fn complete(mut self) {
        self.completed = true;
    }
    fn finish(self, outcome: &RpcResult) {
        // A returned business error (including a nonzero exit code) is a
        // completed call. A failed task join did not return a tool result.
        if !model::tool_interrupted(outcome) {
            self.complete();
        }
    }
}

impl Drop for StepToolGuard<'_> {
    fn drop(&mut self) {
        if let (Some(step), Some(id)) = (&self.turn.running, self.id) {
            step.tool_end(&self.turn.core, id, self.completed && !self.turn.cancelled());
        }
    }
}

impl Turn {
    fn begin(core: &Core, sid: &str, lease: Value) -> Result<Self, RpcError> {
        let state = slot(sid);
        let writing = state.enter()?;
        let key = lease["memberId"].as_str().unwrap_or("").to_owned();
        if let Some(previous) = state.idle_folds.lock().unwrap().remove(&key) {
            let _ = previous.send(true);
        }
        let (tx, rx) = watch::channel(false);
        let active_count = {
            let mut active = state.active.lock().unwrap();
            if active.contains_key(&key) {
                return Err(failed("成员已有在途请求"));
            }
            active.insert(key, ActiveTurn {
                request: lease["requestId"].as_str().map(str::to_owned),
                stop: tx,
                step: Default::default(),
            });
            active.len()
        };
        let was_busy = core.is_busy(sid);
        core.set_busy(sid, true);
        if was_busy {
            core.notify_session_activity(
                sid,
                json!({"busy": true, "runningCount": active_count.max(1)}),
            );
        }
        let turn = Self {
            _writing: Arc::new(writing),
            effects: Default::default(),
            core: core.clone(),
            sid: sid.into(),
            lease,
            state,
            stop: rx,
            run_id: new_id(),
            video: Default::default(),
            positions: Default::default(),
            reminders: Default::default(),
            published: Default::default(),
            dispatch: Default::default(),
            rejected_claims: Default::default(),
            work_execution: None,
            direct_owner: false,
            auto_ticket: None,
            review_versions: Default::default(),
            response_id: None,
            active_attempt: Default::default(),
            read_evidence: Default::default(),
            speech: None,
            external_read_polls: Default::default(),
            delegated_by: None,
            running: None,
        };
        turn.event("agent.streaming", json!({"streaming":true}));
        Ok(turn)
    }
    fn member(&self) -> Option<&str> {
        self.lease["memberId"].as_str()
    }
    fn task(&self) -> Option<&str> {
        self.lease["clientSendId"].as_str()
    }
    fn mode(&self) -> &str {
        self.lease["mode"].as_str().unwrap_or("ordinary")
    }
    fn cancelled(&self) -> bool {
        *self.stop.borrow()
    }
    fn check(&self) -> Result<(), RpcError> {
        if self.cancelled() {
            Err(failed("cancelled"))
        } else {
            Ok(())
        }
    }
    fn event(&self, kind: &str, data: Value) {
        if self.lease["child"] == true {
            return;
        }
        event(
            &self.core,
            &self.sid,
            self.member().is_some(),
            self.member(),
            kind,
            data,
        )
    }
    fn skipped(&self) -> bool {
        self.running.as_ref().is_some_and(|step| step.skipped())
    }
    fn step_phase(&self, phase: &'static str, label: &'static str) {
        if let Some(step) = &self.running {
            step.set_phase(&self.core, phase, label);
        }
    }
    fn begin_step_tool(&self, name: &str) -> StepToolGuard<'_> {
        let id = self.running.as_ref().and_then(|step| step.tool_start(&self.core, name));
        StepToolGuard { turn: self, id, completed: false }
    }
    /// Only public metadata leaves the core, never tool inputs or results.
    fn step_progress(&self) {
        if let Some(step) = &self.running {
            self.event("group.step.progress", step.progress(true));
        }
    }
    fn step_request(&self) {
        if let Some(step) = &self.running {
            step.gateway_attempt(&self.core);
        }
    }
    fn step_correction(&self, raw: &str) {
        if let Some(step) = &self.running {
            step.correction(&self.core, raw);
        }
    }
    fn finish(&self) {
        if let Some(step) = &self.running {
            unregister_running(&self.sid, &step.step_id);
        }
        if let Some(speech) = &self.speech {
            speech.handoff();
        }
        if let Some(member) = self.member() {
            match ledger::finish_activities(self, member) {
                Ok(changes) => {
                    for summary in changes {
                        self.event("group.activity", summary)
                    }
                }
                Err(err) => eprintln!(
                    "[rust-worker] phase=finish_group_activities group={} member={} run={} error={}",
                    self.sid, member, self.run_id, err
                ),
            }
        }
        let remaining = {
            let mut active = self.state.active.lock().unwrap();
            active.remove(self.member().unwrap_or(""));
            active.len()
        };
        if self.core.is_busy(&self.sid) {
            self.core.notify_session_activity(
                &self.sid,
                json!({"busy": true, "runningCount": remaining.max(1)}),
            );
        }
        self.event("agent.streaming", json!({"streaming":false}));
        if self.member().is_none() {
            self.core.set_busy(&self.sid, false)
        }
    }
    /// Background work uses a separate cancellation channel. A foreground
    /// turn may replace a timer, but must not discard a paid in-flight result.
    /// Drain can still cancel both pending and started jobs.
    fn fold_when_idle(&self, cfg: &model::Config) {
        if cfg.child || cfg.external() || self.cancelled() {
            return;
        }
        let key = self.member().unwrap_or("").to_owned();
        let (tx, rx) = watch::channel(false);
        if let Some(previous) = self
            .state
            .idle_folds
            .lock()
            .unwrap()
            .insert(key.clone(), tx.clone())
        {
            let _ = previous.send(true);
        }
        let mut turn = self.clone();
        turn.stop = rx;
        if turn.member().is_some() {
            turn.lease["visibilitySeq"] = Value::Null;
        }
        let cfg = cfg.clone();
        tokio::spawn(async move {
            let elapsed = tokio::select! {biased;
                _=turn.stop.changed()=>false,
                _=tokio::time::sleep(std::time::Duration::from_secs(2))=>true
            };
            {
                let mut pending = turn.state.idle_folds.lock().unwrap();
                if !pending
                    .get(&key)
                    .is_some_and(|sender| sender.same_channel(&tx))
                {
                    return;
                }
                pending.remove(&key);
                if !elapsed || turn.cancelled() {
                    return;
                }
                turn.state
                    .started_folds
                    .lock()
                    .unwrap()
                    .insert(turn.run_id.clone(), tx);
            }
            let (system, defs) = cfg.surface(&turn);
            if let Err(err) = fold::project(&turn, &cfg, &system, &defs, true).await
                && !turn.cancelled()
            {
                eprintln!(
                    "[rust-worker] sid={} phase=idle_compaction error={}",
                    turn.sid, err
                );
            }
            turn.state
                .started_folds
                .lock()
                .unwrap()
                .remove(&turn.run_id);
        });
    }
    fn validate(&self, conn: &Connection) -> Result<(), RpcError> {
        self.check()?;
        cross::live(conn, self)?;
        self.validate_scope(conn)
    }
    fn validate_scope(&self, conn: &Connection) -> Result<(), RpcError> {
        if let Some(id) = self.member() {
            let roster = group::roster(conn, &self.sid)?;
            if !roster
                .iter()
                .any(|m| m.id == id && self.lease["configRevision"] == m.revision)
                || (self.mode() == "owner"
                    && !conn.query_row(
                        "SELECT owner_member_id IS ?2 FROM sessions WHERE id=?1",
                        params![self.sid, id],
                        |r| r.get::<_, bool>(0),
                    )?)
            {
                return Err(failed("成员配置已变更，拒绝迟到的结果"));
            }
        } else if is_group(conn, &self.sid)? {
            return Err(invalid("会话类型不匹配"));
        }
        Ok(())
    }
}

#[derive(Default, Clone)]
struct Meter {
    input: i64,
    output: i64,
    requests: i64,
    tools: i64,
}
impl Meter {
    fn json(&self) -> Value {
        json!({"input_tokens":self.input,"output_tokens":self.output,"total_tokens":self.input+self.output,"requests":self.requests,"tool_calls":self.tools})
    }
}

#[derive(Default)]
struct Reply {
    natural: bool,
    presentation: Value,
    text: String,
    parts: Vec<Value>,
    pass: bool,
    routes: Vec<String>,
    continuations: Vec<Value>,
    thinking: Value,
    input: i64,
    output: i64,
    attachments: Vec<String>,
}

#[derive(Clone)]
struct Receipt {
    client: String,
    kind: &'static str,
    fingerprint: String,
}
impl Receipt {
    fn from(p: &Value, kind: &'static str, payload: Value) -> Result<Option<Self>, RpcError> {
        if p.get("clientSendId").is_none() {
            return Ok(None);
        }
        let client = required(p, "clientSendId")?;
        if kind == "group" && (client.len() > 256 || client.chars().any(char::is_control)) {
            return Err(invalid("clientSendId 无效"));
        }
        Ok(Some(Self {
            client: client.into(),
            kind,
            fingerprint: digest(&payload),
        }))
    }
}

async fn single(core: &Core, p: &Value) -> RpcResult {
    let sid = required(p, "sessionId")?;
    let text = p["text"].as_str().ok_or_else(|| invalid("缺字符串 text"))?;
    let paths: Vec<String> = match &p["attachments"] {
        Value::Null => vec![],
        v => serde_json::from_value(v.clone())
            .map_err(|_| invalid("attachments 必须是字符串数组"))?,
    };
    if is_group(&*db(core)?, sid)? {
        return group::compat(core, sid, p).await;
    }
    let mut fingerprint = json!([text, paths]);
    if let Some(expect) = p.get("expectImagesSupported") {
        if paths.is_empty() || !expect.is_boolean() {
            return Err(invalid("expectImagesSupported 需要布尔值和至少一个附件"));
        }
        fingerprint.as_array_mut().unwrap().push(expect.clone());
    }
    let receipt = Receipt::from(p, "agent", fingerprint)?;
    let state = slot(sid);
    let _writing = state.enter()?;
    match state.reserve(receipt.as_ref())? {
        Reservation::Lead(lead) => {
            let result = accepted_single(core, p, sid, text, &paths, receipt.as_ref()).await;
            let _ = lead.tx.send(Some(result.clone()));
            result
        }
        Reservation::Follow(mut response) => response
            .wait_for(Option::is_some)
            .await
            .map_err(|_| failed("发送任务已中断"))?
            .clone()
            .ok_or_else(|| failed("缺少发送结果"))?,
        Reservation::Busy => {
            if let Some(r) = &receipt
                && let Some(saved) = ledger::replay(core, sid, r)?
            {
                return Ok(saved);
            }
            Ok(
                json!({"sessionId":sid,"status":"busy","finalText":null,"error":null,"metering":Meter::default().json()}),
            )
        }
    }
}
async fn accepted_single(
    core: &Core,
    p: &Value,
    sid: &str,
    text: &str,
    paths: &[String],
    receipt: Option<&Receipt>,
) -> RpcResult {
    if let Some(r) = receipt
        && let Some(saved) = ledger::replay(core, sid, r)?
    {
        return Ok(saved);
    }
    if is_group(&*db(core)?, sid)? {
        return Err(invalid("组会话请调用 group.send"));
    }
    let cfg = model::Config::load(core, sid, None)?;
    if p["expectImagesSupported"]
        .as_bool()
        .is_some_and(|expected| expected != cfg.images)
    {
        return Err(invalid("当前模板的图片输入能力已变化，请重新查询后发送"));
    }
    for path in paths {
        model::validate_attachment(core, path)?;
    }
    let turn = Turn::begin(core, sid, Value::Null)?;
    let result = send_single(&turn, &cfg, text, paths, receipt).await;
    if result.as_ref().is_ok_and(|v| v["status"] == "completed") {
        turn.fold_when_idle(&cfg);
    }
    turn.finish();
    result
}

async fn send_single(
    turn: &Turn,
    cfg: &model::Config,
    text: &str,
    paths: &[String],
    receipt: Option<&Receipt>,
) -> RpcResult {
    let core = &turn.core;
    let sid = &turn.sid;
    ledger::accept(
        core,
        sid,
        Some(text),
        paths,
        cfg.images,
        receipt,
        ledger::Target::Single(&turn.run_id),
    )?;
    let mut meter = Meter::default();
    let answer = model::execute(turn, cfg, &mut meter, None)
        .await
        .and_then(|reply| {
            if !reply.text.is_empty() || !reply.attachments.is_empty() || !reply.parts.is_empty() {
                let row = ledger::assistant(turn, &reply, false, &[])?;
                turn.event("assistant.message", row);
            }
            Ok(reply.text)
        });
    let mut result = json!({"sessionId":sid,"metering":meter.json(),"finalText":null,"error":null});
    match answer {
        Ok(text) => {
            result["status"] = json!("completed");
            result["finalText"] = json!(text);
            turn.event("turn.completed", json!({}));
        }
        Err(_) if turn.cancelled() => {
            result["status"] = json!("cancelled");
        }
        Err(err) => {
            let provider = cfg.template["provider"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let model_name = (!cfg.model.trim().is_empty()).then_some(cfg.model.trim());
            let summary = model::classify_failure_with_attribution(
                &err.message,
                None,
                None,
                provider,
                model_name,
            );
            result["status"] = json!("failed");
            result["error"] = json!(err.message);
            result["reasonCode"] = json!(summary.code);
            result["retryable"] = json!(summary.retryable);
            let mut failed_event = json!({
                "error": err.message,
                "reasonCode": summary.code,
                "retryable": summary.retryable,
                "metering": meter.json(),
            });
            if let Some(p) = provider {
                result["provider"] = json!(p);
                failed_event["provider"] = json!(p);
            }
            if let Some(m) = model_name {
                result["model"] = json!(m);
                failed_event["model"] = json!(m);
            }
            turn.event("turn.failed", failed_event);
        }
    }
    if let Some(r) = receipt {
        let conn = db(core)?;
        ledger::finish(&conn, sid, &r.client, &result)?;
        result["receipt"] = ledger::status(&conn, sid, &r.client)?;
    }
    Ok(result)
}
async fn cancel(core: &Core, p: &Value) -> RpcResult {
    let sid = required(p, "sessionId")?;
    let member = opt(p, "memberId")?;
    if is_group(&*db(core)?, sid)? {
        return group::cancel(core, sid, member).await;
    }
    let cancelled = slot(sid)
        .active
        .lock()
        .unwrap()
        .get("")
        .is_some_and(|tx| tx.send(true).is_ok());
    Ok(
        json!({"sessionId":sid,"cancelled":cancelled,"reason":if cancelled{"已取消"}else{"该会话没有运行中的 Agent 实例"}}),
    )
}

pub async fn handle(core: &Core, method: &str, params: &Value) -> Option<RpcResult> {
    Some(match method {
        "agent.send" => single(core, params).await,
        "agent.cancel" => cancel(core, params).await,
        "send.status" => ledger::read_status(core, params),
        name if name.starts_with("group.work.") => work::rpc(core, name, params),
        "group.task.get" => ledger::task(core, params),
        "group.chain" | "group.send" | "group.step.retry" | "group.step.end"
        | "group.step.skip" | "group.job.kill" => group::handle(core, method, params).await,
        "context.usage.list" => usage::list(core, params),
        "context.detail" => ledger::detail(core, params, true),
        "context.history" => history::read(core,params),
        _ => return None,
    })
}

pub(super) fn context_detail(core: &Core, params: &Value, allow_removed: bool) -> RpcResult {
    ledger::detail(core, params, allow_removed)
}

#[cfg(test)]
pub(crate) fn test_member_tool_names(
    core: &Core,
    sid: &str,
    mid: &str,
) -> Result<Vec<String>, RpcError> {
    Ok(model::Config::load(core, sid, Some(mid))?.names)
}

#[cfg(test)]
pub(crate) async fn test_member_tool_call(
    core: &Core,
    sid: &str,
    mid: &str,
    call: &Value,
) -> RpcResult {
    let scope = format!("scope-{}", new_id());
    let rev = {
        let conn = db(core)?;
        group::roster(&conn, sid)?
            .into_iter()
            .find(|m| m.id == mid)
            .map(|m| m.revision)
            .unwrap_or_default()
    };
    let mut turn = Turn::begin(
        core,
        sid,
        json!({"memberId": mid, "configRevision": rev, "clientSendId": "test-send-1", "stepId": "test-step-1", "requestId": scope}),
    )?;
    let work_id = format!("W-{}", new_id());
    let exec_id = format!("E-{}", new_id());
    {
        let db = db(core)?;
        db.execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
             VALUES(?1,?2,'test',?3,'active',?3,?4,?5)",
            params![work_id, sid, mid, exec_id, now_ms()],
        )?;
        db.execute(
            "INSERT INTO work_grants(execution,work,member,scope,step,claim_seq,started_at)
             VALUES(?1,?2,?3,?4,'test-step-1',1,?5)",
            params![exec_id, work_id, mid, scope, now_ms()],
        )?;
    }
    turn.work_execution = Some(exec_id.clone());
    let cfg = model::Config::load(core, sid, Some(mid))?;
    let res = model::tool(&turn, &cfg, call).await;
    if let Ok(db) = db(core) {
        let _ = db.execute("UPDATE work_grants SET live=0 WHERE execution=?", [&exec_id]);
        let _ = db.execute("UPDATE group_work SET state='done' WHERE id=?", [&work_id]);
    }
    turn.finish();
    core.set_busy(sid, false);
    res
}
