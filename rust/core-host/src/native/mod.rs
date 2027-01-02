//! Native business worker for the generation-bound, inherited Rust host pipe.
mod chat;
mod desktop;
mod feedback;
#[cfg(test)]
mod fixture;
mod health;
mod isolation;
mod mcp;
mod mobile;
mod output;
mod resources;
mod rpc;
mod store;
mod tools;
mod workspace;
mod video;
mod audio;
mod editing;
mod audio_outputs;
mod transcription;
mod music;
mod video_jobs;

use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc};

#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}
pub type RpcResult = Result<Value, RpcError>;
impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::new(-32602, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(-32603, msg)
    }
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
    fn wire(&self) -> Value {
        let mut v = json!({"code":self.code,"message":self.message});
        if let Some(data) = &self.data {
            v["data"] = data.clone();
        }
        v
    }
}
impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for RpcError {}
impl From<io::Error> for RpcError {
    fn from(e: io::Error) -> Self {
        Self::internal(e.to_string())
    }
}
impl From<rusqlite::Error> for RpcError {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal(e.to_string())
    }
}
impl From<serde_json::Error> for RpcError {
    fn from(e: serde_json::Error) -> Self {
        Self::invalid(e.to_string())
    }
}
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Terminal events and body-free local notices must survive output pressure:
/// they travel on the control channel instead of the droppable event budget.
/// `delegation.notice` has no `type` field; its discriminator is the method.
fn terminal_notification(method: &str, params: &Value) -> bool {
    method == "delegation.notice"
        || matches!(
            params["type"].as_str().unwrap_or_default(),
            "turn.completed"
                | "turn.failed"
                | "turn.cancelled"
                | "group.chain.completed"
                | "group.step.progress"
                | "group.job.progress"
                | "command.settled"
                | "session.activity"
                | "caller.presence"
        )
}

#[derive(Default)]
pub(crate) struct ListenerCancel {
    cancelled: AtomicBool,
    notify: Notify,
}

impl ListenerCancel {
    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    pub(crate) async fn cancelled(&self) {
        loop {
            let fut = self.notify.notified();
            tokio::pin!(fut);
            fut.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            fut.await;
        }
    }
}

struct ListenerEntry {
    scope: Option<String>,
    cancel: Arc<ListenerCancel>,
}

pub(crate) struct ListenerRegistration {
    pub(crate) cancel: Arc<ListenerCancel>,
    pub(crate) waker: Arc<Notify>,
    pub(crate) became_online: bool,
    pub(crate) evicted_peers: Vec<u64>,
}

fn listener_scopes_conflict(a: &Option<String>, b: &Option<String>) -> bool {
    a.is_none() || b.is_none() || a == b
}

#[derive(Default)]
struct CallerPresence {
    /// caller_id -> (peer_id -> listener entry)
    peers: HashMap<String, HashMap<u64, ListenerEntry>>,
    /// peer_id -> caller_id (prevents duplicate listen on the same peer and enables O(1) close cleanup)
    by_peer: HashMap<u64, String>,
    /// caller_id -> wake notify for new participation_events
    wakers: HashMap<String, Arc<Notify>>,
}

struct Peer {
    participant: Option<chat::independent::Channel>,
    workspace: Option<workspace::Window>,
    compact: bool,
    device: Option<String>,
    pending: Arc<tokio::sync::Semaphore>,
}
type Reply = (u64, Value);
#[derive(Default)]
struct Runs {
    serial: u64,
    by_id: HashMap<String, mpsc::Sender<Reply>>,
}

#[derive(Clone)]
pub struct Core {
    pub root: PathBuf,
    pub config: PathBuf,
    pub program: PathBuf,
    pub sidecar: PathBuf,
    health: health::Health,
    desktop: std::sync::Weak<desktop::Attachment>,
    pub profile: String,
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub config_guard: Arc<Mutex<Option<Value>>>,
    generation: String,
    port: u16,
    busy: Arc<Mutex<HashSet<String>>>,
    peers: Arc<Mutex<HashMap<u64, Peer>>>,
    tx: mpsc::Sender<output::Frame>,
    output: output::Budget,
    stalled: Arc<Mutex<Option<tokio::time::Instant>>>,
    shutdown: Arc<Notify>,
    failing: Arc<AtomicBool>,
    runs: Arc<Mutex<Runs>>,
    mobile: Arc<mobile::State>,
    resources: Arc<resources::State>,
    codex_auth: Arc<chat::external::auth::Account>,
    contexts: Arc<Mutex<tools::contexts::State>>,
    presence: Arc<Mutex<CallerPresence>>,
}
impl Core {
    async fn wait_for_debug_stall(&self) {
        loop {
            let end = *self.stalled.lock().unwrap();
            let Some(deadline) = end.filter(|d| *d > tokio::time::Instant::now()) else {
                return;
            };
            tokio::time::sleep_until(deadline).await;
        }
    }
    fn send(&self, id: u64, text: &str) {
        if !self.try_text(id, text, crate::pipe::MAX_TEXT) {
            eprintln!(
                "[rust-worker] notification exceeds frame limit peer={id} bytes={}",
                text.len()
            );
        }
    }
    fn try_text(&self, id: u64, text: &str, limit: usize) -> bool {
        if text.len() > limit || !crate::pipe::fits_text_frame(text) {
            return false;
        }
        self.send_text(id, text, true);
        true
    }
    fn send_text(&self, id:u64, text:&str, control:bool) {
        if let Err(error) = self.try_output(json!({"kind":"text","id":id,"text":text}), control) {
            // Both byte budgets are exhausted. Do not present a stream with
            // silent gaps. Reconcile accepted sends on reconnect by receipt.
            eprintln!("[rust-worker] peer={id} output error: {error}");
            let _=self.emit(json!({"kind":"close","id":id,"code":1013,"reason":"refresh required"}));
        }
    }
    async fn reply(&self, id: u64, key: &Value, text: &str, control: bool) {
        if text.len() > crate::pipe::MAX_TEXT || !crate::pipe::fits_text_frame(text) {
            return self.reply_bounded(id, key, text, crate::pipe::MAX_TEXT);
        }
        let _ = self.emit_wait(json!({"kind":"text","id":id,"text":text}),control).await;
    }
    fn reply_bounded(&self, id: u64, key: &Value, text: &str, limit: usize) {
        if self.try_text(id, text, limit) {
            return;
        }
        eprintln!(
            "[rust-worker] response exceeds frame limit peer={id} bytes={} limit={limit}",
            text.len()
        );
        let error=json!({"jsonrpc":"2.0","id":key,"error":{"code":-32603,
            "message":"Response too large","data":{"reason":"response_too_large","maxBytes":limit}}}).to_string();
        if !self.try_text(id, &error, limit) {
            // The request ID alone may consume almost an entire frame.
            let small =
                json!({"jsonrpc":"2.0","id":key,"error":{"code":-32603,"message":"Too large"}})
                    .to_string();
            if !self.try_text(id, &small, limit) {
                self.send(id,r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Request ID too large"}}"#);
            }
        }
    }
    pub fn notify(&self, method: &str, params: Value) {
        let _=self.notify_checked(method,params);
    }
    fn notify_checked(&self,method:&str,params:Value)->Result<(),RpcError>{
        let is_activity_notice = method == "agent.event"
            && params["type"] == "session.activity"
            && params["data"]["completionNotice"].is_object();
        let is_caller_presence =
            method == "agent.event" && params["type"] == "caller.presence";
        // Local peers may skip a running step; a paired mobile connection
        // never receives an actionable skip capability.
        let is_step_progress =
            method == "agent.event" && params["type"] == "group.step.progress";
        let peers = self.peers.lock().unwrap();
        let desktop_params;
        let mobile_params;
        let is_job_progress = method == "agent.event" && params["type"] == "group.job.progress";
        let is_turn_failed = method == "agent.event" && params["type"] == "turn.failed";
        let (desktop_view, mobile_view) = if is_step_progress || is_job_progress {
            let capability = if is_job_progress { "canKill" } else { "canSkip" };
            let enabled = !is_job_progress || (params["data"]["kind"] == "command"
                && params["data"]["canKill"] == true && params["data"]["terminal"] != true);
            let mut d = params.clone();
            if let Some(data) = d["data"].as_object_mut() {
                data.insert(capability.into(), json!(enabled));
            }
            let mut m = params.clone();
            if let Some(data) = m["data"].as_object_mut() {
                data.insert(capability.into(), json!(false));
            }
            desktop_params = d;
            mobile_params = m;
            (&desktop_params, &mobile_params)
        } else if is_caller_presence {
            let mut m = params.clone();
            if let Some(obj) = m["data"].as_object_mut() {
                obj.remove("callerId");
            }
            desktop_params = params.clone();
            mobile_params = m;
            (&desktop_params, &mobile_params)
        } else if is_turn_failed {
            desktop_params = params.clone();
            mobile_params = chat::sanitize_mobile_turn_failed(&params);
            (&desktop_params, &mobile_params)
        } else if is_activity_notice {
            let notice_group = params["data"]["completionNotice"]["groupId"]
                .as_str()
                .or_else(|| params["sessionId"].as_str());
            let viewed = notice_group.is_some_and(|gid| {
                peers.values().any(|p| {
                    p.device.is_none()
                        && p.workspace
                            .as_ref()
                            .and_then(|w| w.active_session_id.as_deref())
                            == Some(gid)
                })
            });
            let mut d = params.clone();
            if let Some(obj) = d["data"]["completionNotice"].as_object_mut() {
                obj.insert("viewedInActiveDesktop".into(), json!(viewed));
            }
            let mut m = params.clone();
            if let Some(obj) = m["data"].as_object_mut() {
                obj.remove("completionNotice");
            }
            desktop_params = d;
            mobile_params = m;
            (&desktop_params, &mobile_params)
        } else {
            (&params, &params)
        };
        let full = json!({"jsonrpc":"2.0","method":method,"params":desktop_view}).to_string();
        let mut compact = None;
        let mut mobile_full = None;
        let mut mobile_compact = None;
        for (&id, peer) in peers.iter() {
            if peer.participant.is_some(){continue}
            let is_mobile = peer.device.is_some();
            if let Some(device) = &peer.device {
                // Delegation notices describe local external activity only and
                // are never mirrored to paired mobile connections.
                if method == "delegation.notice" {
                    continue;
                }
                // Only the isolated pairing fixture may mirror a local CLI
                // workspace selection. Mobile callers cannot issue workspace.show.
                let fixture_group = cfg!(feature = "mobile-fixture")
                    && self.profile == "test"
                    && method == "workspace.show"
                    && matches!(params["target"].as_str(), Some("group" | "compactionTemplate" | "mobileAccess"));
                if !(method == "agent.event" || fixture_group) || !self.mobile.valid(device) {
                    continue;
                }
            }
            let text = if is_mobile && (is_activity_notice || is_caller_presence || is_step_progress || is_job_progress || is_turn_failed) {
                if peer.compact {
                    mobile_compact
                        .get_or_insert_with(|| {
                            json!({"jsonrpc":"2.0","method":method,"params":rpc::compact(mobile_view)})
                                .to_string()
                        })
                        .as_str()
                } else {
                    mobile_full
                        .get_or_insert_with(|| {
                            json!({"jsonrpc":"2.0","method":method,"params":mobile_view})
                                .to_string()
                        })
                        .as_str()
                }
            } else if peer.compact && method == "agent.event" {
                compact.get_or_insert_with(|| {
                    json!({"jsonrpc":"2.0","method":method,"params":rpc::compact(desktop_view)})
                        .to_string()
                }).as_str()
            } else {
                full.as_str()
            };
            if method=="workspace.show" {
                self.workspace_output(id,text)?;
                continue;
            }
            let kind = params["type"].as_str().unwrap_or_default();
            let oversized = text.len() > crate::pipe::MAX_TEXT || !crate::pipe::fits_text_frame(text);
            if (oversized || self.output_pressured(text.len()))
                && method == "agent.event" && params["groupId"].is_string()
                && matches!(kind, "assistant.message" | "user.message")
                && params["data"]["id"].is_string() && params["data"]["seq"].is_i64()
            {
                // Only committed group rows can be replaced by an existing
                // reload event, carrying the stable row id and sequence.
                let reload=json!({"jsonrpc":"2.0","method":method,"params":{
                    "type":"group.step.changed","sessionId":params["sessionId"],
                    "groupId":params["groupId"],"memberId":params["memberId"],
                    "data":{"id":params["data"]["id"],"seq":params["data"]["seq"]}
                }}).to_string();
                self.send_text(id,&reload,false);
            } else if oversized {
                // Reuse the normal detail reference when available.
                let fallback=json!({"jsonrpc":"2.0","method":method,"params":rpc::compact(&params)}).to_string();
                self.send(id,&fallback);
            } else {
                self.send_text(id,text,terminal_notification(method,&params));
            }
        }
        Ok(())
    }
    fn workspace_output(&self,id:u64,text:&str)->Result<(),RpcError>{
        if !crate::pipe::fits_text_frame(text){return Err(RpcError::invalid("工作区请求超过传输容量"))}
        self.try_output(json!({"kind":"text","id":id,"text":text}),true)
            .map_err(|_|RpcError::internal("工作区连接繁忙，请稍后重试"))
    }
    pub fn is_busy(&self, id: &str) -> bool {
        self.busy.lock().unwrap().contains(id)
    }
    pub fn is_top_level_session(&self, id: &str) -> bool {
        let Ok(conn) = self.db.lock() else {
            return false;
        };
        conn.query_row(
            "SELECT parent_session_id IS NULL FROM sessions WHERE id=?1",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false)
    }
    pub fn notify_session_activity(&self, id: &str, data: Value) {
        if !self.is_top_level_session(id) {
            return;
        }
        self.notify(
            "agent.event",
            json!({"sessionId": id, "type": "session.activity", "data": data}),
        );
    }
    pub fn is_caller_online(&self, caller_id: &str) -> bool {
        self.presence
            .lock()
            .unwrap()
            .peers
            .get(caller_id)
            .is_some_and(|set| !set.is_empty())
    }
    #[cfg(test)]
    pub(crate) fn caller_connection_count(&self, caller_id: &str) -> usize {
        self.presence
            .lock()
            .unwrap()
            .peers
            .get(caller_id)
            .map_or(0, |set| set.len())
    }
    pub(crate) fn register_caller_listener(
        &self,
        caller_id: &str,
        peer_id: u64,
        scope: Option<String>,
        takeover: bool,
    ) -> Result<ListenerRegistration, RpcError> {
        let (reg, evicted_cancels) = {
            let mut guard = self.presence.lock().unwrap();
            if guard.by_peer.contains_key(&peer_id) {
                return Err(RpcError::invalid(
                    "当前连接已在监听事件，请勿重复发起 listen",
                ));
            }
            let conflicting: Vec<u64> = guard
                .peers
                .get(caller_id)
                .map(|map| {
                    map.iter()
                        .filter(|(_, item)| listener_scopes_conflict(&item.scope, &scope))
                        .map(|(&pid, _)| pid)
                        .collect()
                })
                .unwrap_or_default();
            if !conflicting.is_empty() && !takeover {
                return Err(RpcError::invalid(
                    "caller_listener_conflict: 该外部调用者已有活跃监听连接（防止并发抢答），请为不同 Agent 分配独立 callerId 或显式传入 --takeover 接管",
                ));
            }
            let was_empty = guard
                .peers
                .get(caller_id)
                .is_none_or(|map| map.is_empty());
            let mut evicted_peers = Vec::new();
            let mut evicted_cancels = Vec::new();
            if !conflicting.is_empty() {
                for old_pid in conflicting {
                    guard.by_peer.remove(&old_pid);
                    if let Some(map) = guard.peers.get_mut(caller_id)
                        && let Some(removed) = map.remove(&old_pid)
                    {
                        evicted_peers.push(old_pid);
                        evicted_cancels.push(removed.cancel);
                    }
                }
            }
            let cancel = Arc::new(ListenerCancel::default());
            guard
                .peers
                .entry(caller_id.to_owned())
                .or_default()
                .insert(
                    peer_id,
                    ListenerEntry {
                        scope,
                        cancel: cancel.clone(),
                    },
                );
            guard.by_peer.insert(peer_id, caller_id.to_owned());
            let waker = guard
                .wakers
                .entry(caller_id.to_owned())
                .or_insert_with(|| Arc::new(Notify::new()))
                .clone();
            (
                ListenerRegistration {
                    cancel,
                    waker,
                    became_online: was_empty,
                    evicted_peers,
                },
                evicted_cancels,
            )
        };
        for cancel in evicted_cancels {
            cancel.cancel();
        }
        Ok(reg)
    }
    pub(crate) fn unregister_caller_listener(&self, caller_id: &str, peer_id: u64) -> bool {
        let mut guard = self.presence.lock().unwrap();
        let mut became_offline = false;
        let removed_from_peers = if let Some(entry) = guard.peers.get_mut(caller_id) {
            let removed = entry.remove(&peer_id).is_some();
            if entry.is_empty() {
                guard.peers.remove(caller_id);
                guard.wakers.remove(caller_id);
                became_offline = removed;
            }
            removed
        } else {
            false
        };
        if removed_from_peers {
            guard.by_peer.remove(&peer_id);
        }
        became_offline
    }
    pub(crate) fn cancel_peer_listener(&self, peer_id: u64) {
        let cancel = {
            let guard = self.presence.lock().unwrap();
            guard
                .by_peer
                .get(&peer_id)
                .and_then(|cid| guard.peers.get(cid))
                .and_then(|map| map.get(&peer_id))
                .map(|item| item.cancel.clone())
        };
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }
    pub(crate) fn disconnect_caller_listeners(&self, caller_id: &str) -> Vec<u64> {
        let (peer_ids, cancels): (Vec<u64>, Vec<Arc<ListenerCancel>>) = {
            let guard = self.presence.lock().unwrap();
            match guard.peers.get(caller_id) {
                Some(map) => map
                    .iter()
                    .map(|(&pid, item)| (pid, item.cancel.clone()))
                    .unzip(),
                None => (vec![], vec![]),
            }
        };
        for cancel in cancels {
            cancel.cancel();
        }
        peer_ids
    }
    pub(crate) fn wake_caller(&self, caller_id: &str) {
        let waker = self.presence.lock().unwrap().wakers.get(caller_id).cloned();
        if let Some(notify) = waker {
            notify.notify_waiters();
        }
    }
    pub(crate) fn wake_all_callers(&self) {
        let wakers: Vec<Arc<Notify>> = self
            .presence
            .lock()
            .unwrap()
            .wakers
            .values()
            .cloned()
            .collect();
        for notify in wakers {
            notify.notify_waiters();
        }
    }
    pub(crate) fn notify_caller_presence(&self, caller_id: &str, online: bool) {
        let (caller_name, direct_group_id, participant_ids, session_ids): (
            String,
            Option<String>,
            Vec<String>,
            Vec<String>,
        ) = match self.db.lock() {
            Ok(conn) => {
                let name = conn
                    .query_row(
                        "SELECT name FROM independent_callers WHERE id=?1",
                        [caller_id],
                        |r| r.get::<_, String>(0),
                    )
                    .unwrap_or_default();
                let direct_gid = conn
                    .query_row(
                        "SELECT d.session_id FROM external_direct_rooms d \
                         JOIN external_participants e ON e.id = d.participant_id \
                         LEFT JOIN session_archives a ON a.session_id = d.session_id \
                         WHERE d.caller_id=?1 AND e.revoked IS NULL AND a.session_id IS NULL \
                         ORDER BY d.created_at DESC LIMIT 1",
                        [caller_id],
                        |r| r.get::<_, String>(0),
                    )
                    .ok();
                let mut pids = Vec::new();
                let mut sids = Vec::new();
                if let Ok(mut q) = conn.prepare(
                    "SELECT id, target FROM external_participants WHERE source='@caller' AND member=?1",
                ) && let Ok(rows) = q.query_map([caller_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for row in rows.flatten() {
                        pids.push(row.0);
                        if !sids.contains(&row.1) {
                            sids.push(row.1);
                        }
                    }
                }
                (name, direct_gid, pids, sids)
            }
            Err(_) => (String::new(), None, vec![], vec![]),
        };
        self.notify(
            "agent.event",
            json!({
                "type": "caller.presence",
                "data": {
                    "callerId": caller_id,
                    "name": caller_name,
                    "online": online,
                    "directGroupId": direct_group_id,
                    "participantIds": participant_ids,
                    "sessionIds": session_ids,
                }
            }),
        );
    }
    pub fn set_busy(&self, id: &str, busy: bool) {
        let changed = {
            let mut set = self.busy.lock().unwrap();
            if busy {
                set.insert(id.to_owned())
            } else {
                set.remove(id)
            }
        };
        if changed {
            let active = chat::running(id).len();
            let running_count = if busy { active.max(1) } else { active };
            self.notify_session_activity(
                id,
                json!({"busy": busy, "runningCount": running_count}),
            );
        }
    }
    fn command(&self, run: &str, action: &str, payload: Value) -> Result<(), RpcError> {
        self.emit(
            json!({"kind":"execution.command","generation":self.generation,
            "run":run,"action":action,"payload":payload}),
        )
    }
    pub fn start(&self, operation: &str, args: Value) -> Result<Run, RpcError> {
        let mut runs = self.runs.lock().unwrap();
        runs.serial += 1;
        let id = runs.serial.to_string();
        let (tx, rx) = mpsc::channel(10);
        self.command(
            &id,
            "start",
            json!({"operation":operation,"arguments":args}),
        )?;
        runs.by_id.insert(id.clone(), tx);
        Ok(Run {
            core: self.clone(),
            id,
            rx,
            sequence: 0,
            host_terminal: None,
            ended: AtomicBool::new(false),
        })
    }
    fn event(&self, mut frame: Value) {
        if frame["generation"] != self.generation {
            return;
        }
        let Some(id) = frame["run"].as_str().map(str::to_owned) else {
            return;
        };
        let seq = frame["sequence"].as_u64().unwrap_or(0);
        let mut runs = self.runs.lock().unwrap();
        let Some(tx) = runs.by_id.get(&id) else {
            return;
        };
        if tx.try_send((seq, frame["event"].take())).is_err() {
            runs.by_id.remove(&id);
            let _ = self.command(&id, "cancel", json!({}));
        }
    }
}

pub struct Run {
    core: Core,
    id: String,
    rx: mpsc::Receiver<Reply>,
    sequence: u64,
    // Local cancellation also sets ended. Only a sequenced host event proves
    // how the execution finished, even if next() already consumed that event.
    host_terminal: Option<Result<(), String>>,
    ended: AtomicBool,
}
impl Run {
    pub async fn next(&mut self) -> Result<Option<Value>, RpcError> {
        if self.ended.load(Ordering::Acquire) {
            return Ok(None);
        }
        let (seq, event) = self
            .rx
            .recv()
            .await
            .ok_or_else(|| RpcError::internal("Host disconnected"))?;
        self.sequence += 1;
        if seq != self.sequence {
            self.cancel();
            return Err(RpcError::internal("Invalid host sequence"));
        }
        match event["kind"].as_str() {
            Some("complete" | "error") => {
                self.ended.store(true, Ordering::Release);
                self.core.runs.lock().unwrap().by_id.remove(&self.id);
                if event["kind"] == "error" {
                    let code = event["code"].as_str().unwrap_or("execution_failed");
                    self.host_terminal = Some(Err(code.to_owned()));
                    Err(RpcError::internal(code))
                } else {
                    self.host_terminal = Some(Ok(()));
                    Ok(None)
                }
            }
            Some(_) => {
                self.send("ack", json!({"sequence":seq}))?;
                Ok(Some(event))
            }
            None => Err(RpcError::internal("Malformed execution event")),
        }
    }
    pub fn send(&self, action: &str, payload: Value) -> Result<(), RpcError> {
        if self.ended.load(Ordering::Acquire) {
            return Err(RpcError::internal("Execution ended"));
        }
        self.core.command(&self.id, action, payload)
    }
    pub(crate) fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire) || self.host_terminal.is_some()
    }
    pub(crate) fn host_terminal_error_code(&self) -> Option<&str> {
        match self.host_terminal.as_ref() {
            Some(Err(code)) => Some(code.as_str()),
            _ => None,
        }
    }
    pub fn cancel(&self) {
        if !self.ended.swap(true, Ordering::AcqRel) {
            self.core.runs.lock().unwrap().by_id.remove(&self.id);
            let _ = self.core.command(&self.id, "cancel", json!({}));
        }
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn identity(args: Vec<OsString>) -> io::Result<(PathBuf, PathBuf, PathBuf, String, String, u16)> {
    let invalid = || io::Error::other("Missing or inconsistent native process identity");
    let setting = |key: &str| {
        env::var(key)
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)
    };
    let root = PathBuf::from(setting("ALIASAGENT_DATA_ROOT")?);
    let program = PathBuf::from(setting("ALIASAGENT_PROGRAM_ROOT")?);
    let profile = setting("ALIASAGENT_PROFILE")?;
    let generation = setting("ALIASAGENT_LAUNCH_ID")?;
    let port: u16 = setting("ALIASAGENT_PIPE_PORT")?
        .parse()
        .map_err(|_| invalid())?;
    if setting("ALIASAGENT_PIPE_WORKER")? != "1"
        || setting("ALIASAGENT_EXECUTION_VERSION")? != "1"
        || !matches!(profile.as_str(), "daily" | "dev" | "test")
        || port == 0
        || !root.is_absolute()
        || !program.is_absolute()
        || args.len() % 2 != 0
    {
        return Err(invalid());
    }
    let mut expected = HashMap::from([
        ("--profile", PathBuf::from(&profile)),
        ("--lock", root.join("core.lock")),
        ("--web-root", program.join("web").join("dist")),
        ("--port", PathBuf::from(port.to_string())),
    ]);
    let mut config = None;
    for pair in args.chunks_exact(2) {
        let key = pair[0].to_str().ok_or_else(invalid)?;
        if key == "--data-root" && Path::new(&pair[1]) == root {
            continue;
        }
        if key == "--config" && config.is_none() {
            config = Some(PathBuf::from(&pair[1]));
            continue;
        }
        let want = expected.remove(key).ok_or_else(invalid)?;
        let got = Path::new(&pair[1]);
        if want != got && (!want.exists() || fs::canonicalize(&want)? != fs::canonicalize(got)?) {
            return Err(invalid());
        }
    }
    if !expected.is_empty() {
        return Err(invalid());
    }
    let config = config.ok_or_else(invalid)?;
    let home = env::home_dir().ok_or_else(|| io::Error::other("Cannot locate profile home"))?;
    isolation::prepare(&root, &program, &config, &profile, &home)?;
    Ok((root, program, config, profile, generation, port))
}
fn lock_root(root: &Path, profile: &str) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("core.lock"))?;
    file.try_lock()
        .map_err(|e| io::Error::other(format!("Data root already locked: {e}")))?;
    if profile != "daily" {
        isolation::single_link(&file, &root.join("core.lock"))?;
    }
    file.set_len(0)?;
    writeln!(file, "{}", std::process::id())?;
    file.sync_data()?;
    Ok(file)
}
fn heartbeat(core: &Core) {
    let core = core.clone();
    let ms = core.health.heartbeat_ms;
    tokio::spawn(async move {
        let mut seq = 0u64;
        let mut failed = false;
        loop {
            core.wait_for_debug_stall().await;
            seq += 1;
            let beat = json!({"seq":seq,"pid":std::process::id(),"at":chrono::Utc::now().to_rfc3339(),"interval_ms":ms});
            let result = fs::write(core.root.join("core.heartbeat"), beat.to_string());
            if result.is_err() && !failed {
                eprintln!(
                    "[rust-worker] heartbeat write failed: {:?}",
                    result.as_ref().err()
                );
            }
            failed = result.is_err();
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    });
}

fn build_core(root:PathBuf,program:PathBuf,config:PathBuf,profile:String,generation:String,port:u16,
    db:rusqlite::Connection,tx:mpsc::Sender<output::Frame>,desktop:std::sync::Weak<desktop::Attachment>)->io::Result<Core>{
    Ok(Core {
        desktop,
        health: health::Health::read(
            &fs::read(&config)
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default(),
        ),
        sidecar: crate::sidecar_path::resolve(&program)?,
        root,
        program,
        profile,
        config,
        generation,
        port,
        tx,
        output: Default::default(),
        db: Arc::new(Mutex::new(db)),
        config_guard: Default::default(),
        peers: Default::default(),
        busy: Default::default(),
        stalled: Default::default(),
        shutdown: Default::default(),
        failing: Default::default(),
        runs: Default::default(),
        mobile: Default::default(),
        resources: Default::default(),
        codex_auth: Default::default(),
        contexts: Default::default(),
        presence: Default::default(),
    })
}

pub async fn serve(args: Vec<OsString>) -> io::Result<()> {
    let (root, program, config, profile, generation, port) = identity(args)?;
    let _lock = lock_root(&root, &profile)?;

    eprintln!(
        "[rust-worker] pid={} profile={profile} port={port} lock acquired",
        std::process::id()
    );
    let db = store::open(&root, &config).map_err(io::Error::other)?;
    let (tx, out) = mpsc::channel::<output::Frame>(output::SLOTS);
    let (input, mut rx) = mpsc::channel(64);
    let (done, drained) = tokio::sync::oneshot::channel();
    let attachment = if profile == "dev"
        && env::var("ALIASAGENT_STANDALONE_DEV").as_deref() == Ok("1")
        && !program.join("release-manifest.json").try_exists()?
        && program.join("rust/core-host/Cargo.toml").is_file()
    {
        Some(Arc::new(desktop::Attachment::publish(
            &root, &config, &program, port,
        )?))
    } else {
        None
    };
    let core = build_core(root,program,config,profile,generation,port,db,tx,attachment.as_ref().map(Arc::downgrade).unwrap_or_default())?;
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut stdin = stdin.lock();
        loop {
            let mut line = Vec::new();
            use std::io::Read;
            match (&mut stdin)
                .take(256 * 1024 * 1024 + 1)
                .read_until(b'\n', &mut line)
            {
                Ok(0) => break,
                Ok(n) if n <= 256 * 1024 * 1024 && line.last() == Some(&b'\n') => {
                    let Ok(frame) = serde_json::from_slice::<Value>(&line) else {
                        let _ = input.blocking_send(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid frame",
                        )));
                        break;
                    };
                    if input.blocking_send(Ok(frame)).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = input.blocking_send(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "incomplete or oversized frame",
                    )));
                    break;
                }
            }
        }
    });
    let stop = core.shutdown.clone();
    let failed=core.failing.clone();
    std::thread::spawn(move || {
        output::drain(io::stdout().lock(),out,done,failed,stop);
    });
    heartbeat(&core);
    video_jobs::recover(&core).map_err(|e|io::Error::other(e.message))?;
    core.emit(json!({"kind":"ready","execution":{"version":1,"generation":core.generation,"profile":core.profile}})).map_err(io::Error::other)?;
    eprintln!("[rust-worker] database ready, native dispatcher started");
    tools::start(&core);

    mcp::start(&core);
    mobile::restore(&core);
    chat::participation::dispatch(&core);
    let serving = loop {
        tokio::select! {
            biased;
            _=core.shutdown.notified()=>break Ok(()),
            frame=rx.recv()=>{
                let frame=match frame {Some(Ok(frame))=>frame,Some(Err(e))=>break Err(e),None=>break Ok(())};
                match frame["kind"].as_str().unwrap_or("") {
                    "execution.event"=>core.event(frame),
                    "open"|"close"|"binary"|"text"=>rpc::incoming(&core,frame),
                    kind if kind.starts_with("mobile.")=>mobile::incoming(&core,frame),
                    kind if kind.starts_with("resource.")=>resources::incoming(&core,frame),
                    _=>break Err(io::Error::other("Unknown private frame")),
                }
            }
        }
    };
    mobile::stop(&core).await;
    mcp::stop(&core).await;
    let contexts = tools::contexts::stop(&core).await;
    let _ = fs::remove_file(core.root.join("core.heartbeat"));
    core.flush_output().await.map_err(io::Error::other)?;
    tokio::time::timeout(Duration::from_secs(3), drained)
        .await
        .map_err(|_| io::Error::other("Worker flush timeout"))?
        .map_err(io::Error::other)?;
    if core.failing.load(Ordering::Acquire) {
        return Err(io::Error::other("Worker pipe closed"));
    }
    eprintln!("[rust-worker] output drained");
    serving?;
    contexts.map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delegation_notice_is_terminal_without_relying_on_type() {
        assert!(terminal_notification(
            "delegation.notice",
            &json!({"kind":"started","groupId":"g"})
        ));
        assert!(terminal_notification(
            "delegation.notice",
            &json!({"kind":"completed","stopReason":"all_passed"})
        ));
        for kind in [
            "turn.completed",
            "turn.failed",
            "turn.cancelled",
            "group.chain.completed",
            "group.step.progress",
            "group.job.progress",
            "command.settled",
        ] {
            assert!(terminal_notification("agent.event", &json!({"type": kind})));
        }
        assert!(!terminal_notification(
            "agent.event",
            &json!({"type":"assistant.message"})
        ));
        // A bare `kind` never upgrades an agent.event, and the method name is
        // the only discriminator for the body-free notice.
        assert!(!terminal_notification(
            "agent.event",
            &json!({"kind":"started"})
        ));
        assert!(!terminal_notification(
            "workspace.show",
            &json!({"target":"group"})
        ));
    }

    #[test]
    fn step_progress_never_offers_skip_to_a_paired_mobile_peer() {
        let root = std::env::temp_dir().join(format!("aliasagent-progress-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let (core, mut frames) = fixture::with_pipe(&root);
        for id in [7, 8] {
            rpc::incoming(&core, json!({"id": id, "kind": "open"}));
        }
        let phone = core.mobile.grant_test_session(&root);
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some(phone);
        let data = json!({"groupId":"g","stepId":"s","attemptId":"a","memberId":"B",
            "memberName":"乙","correctionsUsed":1,"gatewayAttempts":2,"canSkip":true});
        core.notify(
            "agent.event",
            json!({"sessionId":"g","groupId":"g","memberId":"B","type":"group.step.progress","data":data}),
        );
        let mut desktop = None;
        let mut mobile = None;
        while let Ok(raw) = frames.try_recv() {
            let frame: Value = serde_json::from_slice(&raw).unwrap();
            let message: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
            if frame["id"] == 7 {
                desktop = Some(message);
            } else if frame["id"] == 8 {
                mobile = Some(message);
            }
        }
        let desktop = desktop.expect("local peer receives progress");
        let mobile = mobile.expect("paired mobile receives progress without skip");
        assert_eq!(desktop["params"]["type"], "group.step.progress");
        assert_eq!(desktop["params"]["data"]["canSkip"], true);
        assert_eq!(mobile["params"]["data"]["canSkip"], false);
        assert_eq!(mobile["params"]["data"]["correctionsUsed"], 1);
        for compact in [false, true] {
            core.peers.lock().unwrap().get_mut(&8).unwrap().compact = compact;
            for kind in ["command","video"] {
                core.notify("agent.event",json!({"sessionId":"g","groupId":"g","type":"group.job.progress",
                    "data":{"groupId":"g","jobId":"j","kind":kind,"canKill":true,"progressSeq":3}}));
                let mut seen = vec![];
                while let Ok(raw) = frames.try_recv() {
                    let frame: Value = serde_json::from_slice(&raw).unwrap();
                    let message: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
                    assert_eq!(message["params"]["data"]["canKill"], frame["id"] == 7 && kind == "command");
                    assert_eq!(message["params"]["data"]["jobId"], "j");
                    seen.push(frame["id"].as_u64().unwrap());
                }
                seen.sort();
                assert_eq!(seen, [7,8]);
            }
        }
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delegation_notice_reaches_unpaired_local_peers_only() {
        let root = std::env::temp_dir().join(format!("aliasagent-notice-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let (core, mut frames) = fixture::with_pipe(&root);
        for id in [7, 8, 9] {
            rpc::incoming(
                &core,
                json!({"id": id, "kind": "open", "participant": id == 9}),
            );
        }
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some("phone".into());
        let params = json!({"kind":"started","groupId":"g","groupTitle":"群",
            "callerName":"甲","requestId":"r"});
        core.notify("delegation.notice", params.clone());
        let frame: Value = serde_json::from_slice(&frames.try_recv().unwrap()).unwrap();
        assert_eq!(frame["kind"], "text");
        assert_eq!(frame["id"], 7);
        let message: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            message,
            json!({"jsonrpc":"2.0","method":"delegation.notice","params":params})
        );
        assert!(frames.try_recv().is_err());
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn session_list_workspace_attach_and_activity_mobile_stripping_work_end_to_end() {
        let root = std::env::temp_dir().join(format!("aliasagent-l2-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let (core, mut frames) = fixture::with_pipe(&root);
        assert!(terminal_notification(
            "agent.event",
            &json!({"type":"session.activity"})
        ));

        {
            let db = core.db.lock().unwrap();
            db.execute(
                "INSERT INTO sessions(id,title,kind,created_at,updated_at) VALUES \
                 ('g-fail','失败群','group',1,10), \
                 ('g-ok','恢复群','group',1,20), \
                 ('s-one','单聊','single',1,30)",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO messages(id,session_id,role,content,seq,created_at,visibility) VALUES \
                 ('m1','g-fail','assistant','hi',11,1,'public'), \
                 ('m2','g-fail','assistant','',12,2,'public'), \
                 ('m3','g-fail','assistant','priv',13,3,'private-to-author'), \
                 ('m4','g-ok','assistant','done',25,4,'public')",
                [],
            )
            .unwrap();
            db.execute(
                "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status) VALUES \
                 ('g-fail','send-1','group','fp1',11,'completed'), \
                 ('g-fail','send-2','group','fp2',12,'failed'), \
                 ('g-ok','send-a','group','fpa',24,'failed'), \
                 ('g-ok','send-b','group','fpb',25,'completed')",
                [],
            )
            .unwrap();
            db.execute(
                "UPDATE group_tasks SET status='completed', stop_reason='all_passed' WHERE group_id='g-fail' AND client_send_id='send-1'",
                [],
            ).unwrap();
            db.execute(
                "UPDATE group_tasks SET status='failed', stop_reason='model_error' WHERE group_id='g-fail' AND client_send_id='send-2'",
                [],
            ).unwrap();
            db.execute(
                "UPDATE group_tasks SET status='failed', stop_reason='model_error' WHERE group_id='g-ok' AND client_send_id='send-a'",
                [],
            ).unwrap();
            db.execute(
                "UPDATE group_tasks SET status='completed', stop_reason='all_passed' WHERE group_id='g-ok' AND client_send_id='send-b'",
                [],
            ).unwrap();
        }
        core.set_busy("g-ok", true);
        let listed = store::handle(&core, "session.list", &json!({}))
            .await
            .unwrap()
            .unwrap();
        let sessions = listed["sessions"].as_array().unwrap();
        let g_fail = sessions.iter().find(|s| s["id"] == "g-fail").unwrap();
        assert_eq!(g_fail["latestPublicSeq"], 11);
        assert_eq!(g_fail["needsAttention"], true);
        assert_eq!(g_fail["attentionKey"], "send-2");
        assert_eq!(g_fail["busy"], false);
        assert_eq!(g_fail["runningCount"], 0);

        let g_ok = sessions.iter().find(|s| s["id"] == "g-ok").unwrap();
        assert_eq!(g_ok["latestPublicSeq"], 25);
        assert_eq!(g_ok["needsAttention"], false);
        assert!(g_ok["attentionKey"].is_null());
        assert_eq!(g_ok["busy"], true);
        assert_eq!(g_ok["runningCount"], 1);

        // workspace.attach: {} preserves active_session_id, {activeSessionId} updates it, unknown keys rejected.
        rpc::incoming(&core, json!({"id": 7, "kind": "open"}));
        rpc::incoming(&core, json!({"id": 8, "kind": "open"}));
        // Register mobile session token so peer 8 is considered valid paired mobile.
        let phone_hash = core.mobile.grant_test_session(&root);
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some(phone_hash);
        assert!(workspace::from_window(&core, 7, "workspace.attach", &json!({})).is_ok());
        assert!(
            workspace::from_window(&core, 7, "workspace.attach", &json!({"activeSessionId": "g-fail"}))
                .is_ok()
        );
        // Empty {} must preserve "g-fail".
        assert!(workspace::from_window(&core, 7, "workspace.attach", &json!({})).is_ok());
        assert_eq!(
            core.peers.lock().unwrap()[&7]
                .workspace
                .as_ref()
                .unwrap()
                .active_session_id
                .as_deref(),
            Some("g-fail")
        );
        // Paired mobile peer claiming activeSessionId='g-ok' must NOT count as viewedInActiveDesktop.
        assert!(
            workspace::from_window(&core, 8, "workspace.attach", &json!({"activeSessionId": "g-ok"}))
                .is_ok()
        );
        assert!(
            workspace::from_window(&core, 7, "workspace.attach", &json!({"bogus": 1})).is_err()
        );

        while frames.try_recv().is_ok() {}
        core.notify_session_activity(
            "g-ok",
            json!({
                "latestPublicSeq": 26,
                "completionNotice": {
                    "kind": "group_completed",
                    "groupId": "g-ok",
                    "groupTitle": "恢复群",
                    "dedupeKey": "send:k1:completed",
                    "delegationRequestId": null
                }
            }),
        );
        let mut desktop_msg = None;
        let mut mobile_msg = None;
        while let Ok(raw) = frames.try_recv() {
            let f: Value = serde_json::from_slice(&raw).unwrap();
            let peer_id = f["id"].as_u64().unwrap();
            let m: Value = serde_json::from_str(f["text"].as_str().unwrap()).unwrap();
            if peer_id == 7 {
                desktop_msg = Some(m);
            } else if peer_id == 8 {
                mobile_msg = Some(m);
            }
        }
        let dm = desktop_msg.expect("desktop peer receives session.activity");
        assert_eq!(dm["params"]["data"]["completionNotice"]["viewedInActiveDesktop"], false);
        let mm = mobile_msg.expect("mobile peer receives sidebar fields");
        assert_eq!(mm["params"]["data"]["latestPublicSeq"], 26);
        assert!(
            mm["params"]["data"].get("completionNotice").is_none(),
            "paired mobile must not receive completionNotice"
        );

        // Now switch desktop peer 7 to g-ok -> viewedInActiveDesktop becomes true.
        assert!(
            workspace::from_window(&core, 7, "workspace.attach", &json!({"activeSessionId": "g-ok"}))
                .is_ok()
        );
        core.notify_session_activity(
            "g-ok",
            json!({
                "completionNotice": {
                    "kind": "group_completed",
                    "groupId": "g-ok",
                    "groupTitle": "恢复群",
                    "dedupeKey": "send:k2:completed",
                    "delegationRequestId": null
                }
            }),
        );
        let raw = frames.try_recv().unwrap();
        let f: Value = serde_json::from_slice(&raw).unwrap();
        let first_m: Value = serde_json::from_str(f["text"].as_str().unwrap()).unwrap();
        let dm2 = if f["id"] == 7 {
            first_m
        } else {
            let raw2 = frames.try_recv().unwrap();
            let f2: Value = serde_json::from_slice(&raw2).unwrap();
            serde_json::from_str(f2["text"].as_str().unwrap()).unwrap()
        };
        assert_eq!(dm2["params"]["data"]["completionNotice"]["viewedInActiveDesktop"], true);

        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
}
