//! Only the host scheduler selects members, owns attempts, and authorizes
//! publication. The worker holds the durable messages and confirms their seqs.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
mod commands;
#[cfg(test)]
pub(super) use commands::seed_external_jobs;
use commands::{BackgroundJobHandle, JobStop};
pub(super) use commands::{BackgroundJobEntry, background_job_values, pending_external_notices, mark_external_dispatch, acknowledge_external_notices};
pub(super) use commands::{watch_job, watch_video, attach_notices, acknowledge_notices, request_member_stop};

/// Fallback public reason when a correction prompt is not on the whitelist.
/// Raw prompts, member rosters and model text never leave the core.
pub(crate) const CORRECTION_FALLBACK: &str = "成员未按约定提交本轮回复";

/// Maps the exact correction hints produced by `model.rs` and `external.rs`
/// onto a fixed public phrase. Anything unknown collapses to the fallback.
pub(crate) fn public_correction_reason(raw: &str) -> &'static str {
    let text = raw.trim();
    let text = text
        .strip_prefix("protocol_corrections_exhausted:")
        .map(str::trim)
        .unwrap_or(text);
    if text == "missing_group_route" {
        "本轮未调用群主路由工具"
    } else if text == "missing_group_react" {
        "本轮未调用成员发言工具"
    } else if text.contains("members 必须为成员显示名数组") {
        "群主路由的成员参数格式不正确"
    } else if (text.contains("成员名「") && text.contains("不在名单中"))
        || text == "成员名必须是字符串"
    {
        "群主路由指定的成员名不在本群名单中"
    } else if text.contains("请单独使用本轮发言工具提交有效答复") {
        "未单独使用本轮发言工具提交有效答复"
    } else if text.contains("请先用 group_work 处理当前工作")
        || text.contains("请用 group_work 处理当前工作")
    {
        "未先用 group_work 处理当前工作"
    } else if text.starts_with("pass 必须是布尔值") {
        "本轮提交缺少布尔参数 pass"
    } else if text.starts_with("message 必须是字符串") {
        "本轮提交缺少字符串参数 message"
    } else if text.starts_with("请单独调用一次 group_") {
        "本轮发言工具必须单独调用一次"
    } else if text.starts_with("请以 group_") {
        "本轮未用发言工具收尾"
    } else if text.starts_with("请用 group_react")
        || text.starts_with("请用 group_route")
        || text.starts_with("本轮请用 group_")
        || text.starts_with("请修正 group_")
    {
        "本轮提交工具或参数不符合约定"
    } else if text.contains("请用可用工具继续或用 group_") {
        "本轮未提交有效结果"
    } else if text == "本轮已认领，不能再发布。" {
        "本轮已认领工作，不能再发布"
    } else if text.starts_with("attachment_ids 必须为数组")
        || text.starts_with("附件标识必须是字符串")
        || text.starts_with("附件必须来自当前成员的生成结果")
    {
        "本轮提交的附件参数不正确"
    } else if text.starts_with("仅群主可安排续做")
        || text.starts_with("请引用原工作编号")
        || text.starts_with("工作已变化，请查看最新工作列表")
        || text.starts_with("续做只能安排给原负责人")
    {
        "本轮续做安排不符合约定"
    } else if text == "请说明实际结果或无法继续的原因。" {
        "未说明实际结果或无法继续的原因"
    } else if text.contains("group_work")
        && (text.contains("单独") || text.contains("认领") || text.contains("本轮已认领"))
    {
        "工作调用未按约定单独进行"
    } else {
        CORRECTION_FALLBACK
    }
}

fn public_tool_name(raw: &str) -> String {
    let valid = (1..=96).contains(&raw.len())
        && raw.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b));
    if valid { raw } else { "工具调用" }.to_owned()
}

#[derive(Default)]
struct StepActivity {
    stopped: bool,
    base_phase: Option<&'static str>,
    base_phase_label: Option<&'static str>,
    // Start sequence identifies overlapping calls even when public names coincide.
    active_tools: Vec<(u64, String)>,
    last_correction_reason: Option<&'static str>,
}

/// One live member step. The cancel channel is the same single-step watch
/// used by `Turn`, so skipping never needs a second token or the chain lock.
pub(crate) struct RunningStep {
    pub(crate) group_id: String,
    pub(crate) step_id: String,
    pub(crate) attempt_id: String,
    pub(crate) client_send_id: Option<String>,
    pub(crate) member_id: String,
    pub(crate) member_name: String,
    pub(crate) started_at: i64,
    corrections_used: AtomicUsize,
    gateway_attempts: AtomicUsize,
    activity: Mutex<StepActivity>,
    progress_seq: AtomicU64,
    tool_calls_completed: AtomicUsize,
    last_activity_at: AtomicI64,
    skipped: AtomicBool,
    stop: watch::Sender<bool>,
}
impl RunningStep {
    pub(super) fn register(
        core: &Core,
        sid: &str,
        turn: &Turn,
    ) -> Result<Option<Arc<Self>>, RpcError> {
        let Some(member) = turn.member().map(str::to_owned) else {
            return Ok(None);
        };
        let (Some(step_id), Some(attempt_id)) = (
            turn.lease["stepId"].as_str().map(str::to_owned),
            turn.lease["attemptId"].as_str().map(str::to_owned),
        ) else {
            return Ok(None);
        };
        let name = {
            let conn = db(core)?;
            member_name(&conn, sid, &member)
        };
        let mut active = turn.state.active.lock().unwrap();
        let owner = active.get_mut(&member).ok_or_else(|| failed("成员没有在途请求"))?;
        let started_at = now_ms();
        let step = Arc::new(Self {
            group_id: sid.to_owned(),
            step_id: step_id.clone(),
            attempt_id,
            client_send_id: turn.lease["clientSendId"].as_str().map(str::to_owned),
            member_id: member,
            member_name: name,
            started_at,
            corrections_used: AtomicUsize::new(0),
            gateway_attempts: AtomicUsize::new(0),
            activity: Mutex::new(StepActivity::default()),
            progress_seq: AtomicU64::new(0),
            tool_calls_completed: AtomicUsize::new(0),
            last_activity_at: AtomicI64::new(started_at),
            skipped: AtomicBool::new(false),
            stop: owner.stop.clone(),
        });
        owner.step = Arc::downgrade(&step);
        drop(active);
        turn.state
            .running
            .lock()
            .unwrap()
            .insert(step_id, step.clone());
        Ok(Some(step))
    }
    pub(crate) fn skipped(&self) -> bool {
        self.skipped.load(Ordering::SeqCst)
    }
    pub(super) fn mark_skipped(&self, core: &Core) {
        self.skipped.store(true, Ordering::SeqCst);
        self.cancel(core);
    }
    pub(super) fn cancel(&self, core: &Core) {
        // A command may keep running after the user stops waiting. Invalidate
        // all its guards before waking the worker, including parallel siblings.
        self.advance(core, |activity, _| {
            activity.stopped = true;
            activity.active_tools.clear();
        });
        self.stop.send_replace(true);
    }
    fn advance(&self, core: &Core, update: impl FnOnce(&mut StepActivity, u64)) -> Option<u64> {
        let (seq, snapshot) = {
            let mut activity = self.activity.lock().unwrap();
            if activity.stopped {
                return None;
            }
            let seq = self.progress_seq.fetch_add(1, Ordering::Relaxed) + 1;
            self.last_activity_at.store(now_ms(), Ordering::Relaxed);
            update(&mut activity, seq);
            (seq, self.snapshot(&activity, true))
        };
        event(core, &self.group_id, true, Some(&self.member_id), "group.step.progress", snapshot);
        Some(seq)
    }
    pub(super) fn gateway_attempt(&self, core: &Core) {
        self.advance(core, |_, _| {
            self.gateway_attempts.fetch_add(1, Ordering::SeqCst);
        });
    }
    pub(super) fn correction(&self, core: &Core, raw: &str) {
        self.advance(core, |activity, _| {
            self.corrections_used.fetch_add(1, Ordering::SeqCst);
            activity.last_correction_reason = Some(public_correction_reason(raw));
        });
    }
    pub(super) fn set_phase(&self, core: &Core, phase: &'static str, label: &'static str) {
        if matches!(phase, "starting" | "thread" | "sending" | "recovered") {
            self.advance(core, |activity, _| {
                activity.base_phase = Some(phase);
                activity.base_phase_label = Some(label);
            });
        }
    }
    pub(super) fn tool_start(&self, core: &Core, raw: &str) -> Option<u64> {
        let name = public_tool_name(raw);
        self.advance(core, |activity, seq| activity.active_tools.push((seq, name)))
    }
    pub(super) fn tool_end(&self, core: &Core, id: u64, completed: bool) {
        self.advance(core, |activity, _| {
            activity.active_tools.retain(|(seq, _)| *seq != id);
            if completed {
                self.tool_calls_completed.fetch_add(1, Ordering::Relaxed);
            }
        });
    }
    pub(crate) fn corrections_used(&self) -> usize {
        self.corrections_used.load(Ordering::SeqCst)
    }
    pub(crate) fn gateway_attempts(&self) -> usize {
        self.gateway_attempts.load(Ordering::SeqCst)
    }
    pub(crate) fn progress(&self, can_skip: bool) -> Value {
        self.snapshot(&self.activity.lock().unwrap(), can_skip)
    }
    fn snapshot(&self, activity: &StepActivity, can_skip: bool) -> Value {
        let tool = activity.active_tools.last().map(|(_, name)| name);
        let (phase, label) = if tool.is_some() {
            (Some("tool"), Some("正在执行工具"))
        } else {
            (activity.base_phase, activity.base_phase_label)
        };
        json!({
            "groupId": self.group_id,
            "clientSendId": self.client_send_id,
            "stepId": self.step_id,
            "attemptId": self.attempt_id,
            "memberId": self.member_id,
            "memberName": self.member_name,
            "startedAt": self.started_at,
            "elapsedMs": (now_ms() - self.started_at).max(0),
            "correctionsUsed": self.corrections_used(),
            "gatewayAttempts": self.gateway_attempts(),
            "lastCorrectionReason": activity.last_correction_reason,
            "progressSeq": self.progress_seq.load(Ordering::Relaxed),
            "phase": phase,
            "phaseLabel": label,
            "activeTool": tool,
            "toolCallsCompleted": self.tool_calls_completed.load(Ordering::Relaxed),
            "lastActivityAt": self.last_activity_at.load(Ordering::Relaxed),
            "canSkip": can_skip,
        })
    }
}
fn member_name(conn: &Connection, sid: &str, id: &str) -> String {
    conn.query_row(
        "SELECT coalesce(
            (SELECT name FROM group_members WHERE group_session_id=?1 AND id=?2 AND removed_at IS NULL),
            (SELECT name FROM external_participants WHERE target=?1 AND id=?2 AND revoked IS NULL), ?2)",
        params![sid, id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_else(|| id.to_owned())
}

#[derive(Clone)]
pub(super) struct Member {
    pub id: String,
    pub name: String,
    pub revision: String,
    pub template_name: String,
    pub overrides_json: Option<String>,
    /// 生效同伴协作备注（仅用于 L4 静态名录）：`roster` 只读数据库，不得在其中取
    /// 配置锁，所以一律置 `None`，由 `Config::load_from` 在释放数据库锁并读完配置后填充。
    pub peer_notes: Option<String>,
}
pub(super) fn roster(conn: &Connection, sid: &str) -> Result<Vec<Member>, RpcError> {
    let mut query=conn.prepare("SELECT id,name,template_name,overrides_json FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL ORDER BY created_at,rowid")?;
    let rows = query.query_map([sid], |row| {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let template_name: String = row.get(2)?;
        let overrides_json: Option<String> = row.get(3)?;
        // 哈希输入保持 id / name / template_name / 原始 overrides_json：同伴备注属于
        // L4 静态装配，不得进入 revision（否则会动到在途步骤的 Turn::validate_scope）。
        let revision = digest(&json!([id, name, template_name, overrides_json]));
        Ok(Member { id, name, revision, template_name, overrides_json, peer_notes: None })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

struct Request {
    continuations: Vec<Value>,
    direct_owner: bool,
    board: board::Board,
    experiment: String,
    claims: HashMap<String, String>,
    client: Option<String>,
    failures: HashMap<String, String>,
    settled: bool,
    meter: Meter,
    final_text: Option<String>,
    had_public_reply: bool,
}
struct Pause {
    lease: Value,
    messages: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Chain {
    job_stops: HashMap<String, BackgroundJobHandle>,
    job_ready: HashMap<String, std::collections::BTreeMap<String, Vec<commands::Notice>>>,
    pub(super) floor: Arc<AsyncMutex<()>>,
    answered: std::collections::HashSet<(String, i64)>,
    epoch: String,
    revision: String,
    run: Option<Run>,
    serial: u64,
    requests: HashMap<String, Request>,
    pauses: HashMap<String, Pause>,
    steps: Vec<Value>,
    routes: Vec<Value>,
    status: String,
    reason: Option<String>,
    latest_outcome: Option<(String, String, Option<String>)>,
    error: Option<String>,
    rounds: u64,
    trigger: Option<i64>,
}

fn revision(roster: &[Member], owner: Option<&str>) -> String {
    digest(&json!([
        owner,
        roster.iter().map(|m| &m.revision).collect::<Vec<_>>()
    ]))
}
use store::cross::owner;
fn mentions(text: &str, members: &[Member]) -> Vec<String> {
    const PUNCTUATION: &str = "，。！？、；：,.!?;:'\"“”‘’()（）[]【】<>《》…—-";
    let mut found = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('@') {
        rest = after;
        if let Some(m) = members
            .iter()
            .filter(|m| {
                !m.name.is_empty()
                    && after.strip_prefix(&m.name).is_some_and(|tail| {
                        tail.chars()
                            .next()
                            .is_none_or(|ch| ch.is_whitespace() || PUNCTUATION.contains(ch))
                    })
            })
            .max_by_key(|m| m.name.len())
        {
            rest = &after[m.name.len()..];
            if !found.contains(&m.id) {
                found.push(m.id.clone())
            }
        }
    }
    found
}
fn external_mentions(text: &str, participants: &[(String, String, String)]) -> Vec<(String, String)> {
    const PUNCTUATION: &str = "，。！？、；：,.!?;:'\"“”‘’()（）[]【】<>《》…—-";
    let mut found: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('@') {
        rest = after;
        if let Some((pid, cid, name)) = participants
            .iter()
            .filter(|(_, _, name)| {
                !name.is_empty()
                    && after.strip_prefix(name.as_str()).is_some_and(|tail| {
                        tail.chars()
                            .next()
                            .is_none_or(|ch| ch.is_whitespace() || PUNCTUATION.contains(ch))
                    })
            })
            .max_by_key(|(_, _, name)| name.len())
        {
            rest = &after[name.len()..];
            if !found.iter().any(|(id, _)| id == pid) {
                found.push((pid.clone(), cid.clone()));
            }
        }
    }
    found
}
fn readable_callers(conn: &Connection, sid: &str) -> Result<Vec<(String, String, String)>, RpcError> {
    let mut q = conn.prepare(
        "SELECT id, member, name FROM external_participants
         WHERE target=?1 AND source='@caller' AND revoked IS NULL AND can_read=1
         ORDER BY rowid",
    )?;
    Ok(q.query_map([sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}
fn settle_delivered_send(
    conn: &Connection,
    sid: &str,
    client: Option<&str>,
    stop_reason: &str,
    user_seq: Option<i64>,
) -> Result<(), RpcError> {
    if let Some(client) = client {
        let result = json!({
            "groupId": sid,
            "sessionId": sid,
            "status": "delivered",
            "triggerSeq": user_seq,
        });
        ledger::finish(conn, sid, client, &result)?;
        conn.execute(
            "UPDATE group_tasks SET status='completed', stop_reason=?3 WHERE group_id=?1 AND client_send_id=?2",
            params![sid, client, stop_reason],
        )?;
    }
    Ok(())
}
impl Chain {
    pub(super) fn discard_pauses(&mut self, core: &Core, sid: &str) {
        if self.pauses.is_empty() {
            return;
        }
        self.pauses.clear();
        if let Err(error) = core.command(
            "0",
            "discard_group_pause",
            json!({"groupId": sid, "chainEpoch": self.epoch}),
        ) {
            eprintln!("[rust-worker] group={sid} epoch={} phase=discard_pause error={error}", self.epoch);
        }
    }

    fn snapshot(&self, sid: &str) -> Value {
        let mut steps = self.steps.clone();
        for step in &mut steps {
            if step["reasonCode"] == "protocol_corrections_exhausted" {
                let allowed = self.run.is_none()
                    && step["stepId"]
                        .as_str()
                        .is_some_and(|id| self.pauses.contains_key(id));
                step["canRetry"] = json!(allowed);
                step["canEnd"] = json!(allowed);
            }
        }
        let mut snap = json!({"groupId":sid,"sessionId":sid,"status":if self.status.is_empty(){"idle"}else{self.status.as_str()},
            "rounds":self.rounds,"triggerSeq":self.trigger,"stopReason":self.reason,"error":self.error,
            "runningMemberIds":running(sid),"runningSteps":running_step_values(sid,None,true),
            "backgroundJobs":background_job_values(sid,None,true),
            "steps":steps,"routingDecisions":self.routes});
        if let Some(err) = self.error.as_deref().filter(|s| !s.trim().is_empty()) {
            let matched_step = self.steps.iter().rev().find(|s| {
                s["status"] == "failed" && s["error"].as_str() == Some(err)
            });
            let step_rc = matched_step.and_then(|s| s["reasonCode"].as_str());
            let step_p = matched_step.and_then(|s| s["provider"].as_str());
            let step_m = matched_step.and_then(|s| s["model"].as_str());
            let summary = model::classify_failure_with_attribution(
                err,
                step_rc,
                self.reason.as_deref(),
                step_p,
                step_m,
            );
            if model::is_public_provider_reason_code(summary.code) {
                snap["reasonCode"] = json!(summary.code);
                snap["retryable"] = json!(summary.retryable);
            }
            if let Some(p) = step_p {
                snap["provider"] = json!(p);
            }
            if let Some(m) = step_m {
                snap["model"] = json!(m);
            }
        }
        snap
    }

    fn start(&mut self, core: &Core, sid: &str, resume: bool) -> Result<(), RpcError> {
        let run = core.start(
            "group.chain",
            json!({"groupId":sid,"chainEpoch":self.epoch,"resume":resume}),
        )?;
        self.run = Some(run);
        self.serial = 0;
        core.set_busy(sid, true);
        Ok(())
    }

    async fn call(&mut self, method: &str, params: Value) -> RpcResult {
        let run = self
            .run
            .as_mut()
            .ok_or_else(|| failed("group_host_ended"))?;
        self.serial += 1;
        let id = self.serial;
        run.send("group", json!({"id":id,"method":method,"params":params}))?;
        let event = tokio::time::timeout(std::time::Duration::from_secs(15), run.next())
            .await
            .map_err(|_| failed(format!("group_host_timeout: {method}")))??
            .ok_or_else(|| failed("group_host_ended"))?;
        if event["kind"] != "groupReply" || event["id"] != id {
            return Err(failed("invalid_group_host_reply"));
        }
        if let Some(error) = event["error"].as_str() {
            return Err(failed(error));
        }
        if !event["result"].is_object() {
            return Err(failed("invalid_group_host_result"));
        }
        Ok(event["result"].clone())
    }

    async fn close(&mut self, core: &Core, sid: &str, park: bool) -> Result<(), RpcError> {
        if park {
            self.call("park", json!({})).await?;
        } else {
            self.run
                .as_ref()
                .ok_or_else(|| failed("group_host_ended"))?
                .send("finish", json!({}))?;
        }
        if self.run.as_mut().unwrap().next().await?.is_some() {
            return Err(failed("unexpected_group_terminal"));
        }
        self.run = None;
        core.set_busy(sid, false);
        Ok(())
    }
    fn settle(
        &mut self,
        core: &Core,
        sid: &str,
        id: &str,
        status: &str,
        reason: &str,
        latest: bool,
    ) -> Result<(), RpcError> {
        let request = self
            .requests
            .get_mut(id)
            .ok_or_else(|| failed("unknown_group_request"))?;
        if request.settled {
            return Ok(());
        }
        let mut conn = db(core)?;
        let tx = conn.transaction()?;
        let client = request.client.as_deref();
        work::close_request(&tx,sid,id,reason)?;
        // Closing a task is not evidence that an interrupted response succeeded.
        // Report the first failing step in chain order, independent of hash
        // iteration when multiple grants fail in the same request.
        let unrecovered = self.steps.iter()
            .filter(|step| step["requestId"] == id)
            .find_map(|step| request.failures.get(step["stepId"].as_str()?))
            .or_else(|| request.failures.values().next())
            .cloned();
        let mut notice_only=request.failures.keys().all(|step|self.steps.iter().any(|s|{
            s["requestId"]==id && s["stepId"]==*step && s["source"]=="job-settled"
        }));
        let (task_status,task_reason)=match status {
            "completed" if unrecovered.is_some()=>("failed","member_failed"),
            _ => (status, reason),
        };
        notice_only &= unrecovered.is_some();
        let error = if task_status == "failed" {
            // A fatal scheduler/ack failure takes precedence over a deferred
            // cleanup error previously recorded for another member.
            self.error.clone().filter(|_| self.status == "failed")
                .or(unrecovered)
                .or_else(|| self.error.clone())
                .or_else(|| Some(task_reason.to_owned()))
        } else {
            None
        };
        if let Some(client) = client {
            tx.execute("UPDATE group_tasks SET status=?3,stop_reason=?4 WHERE group_id=?1 AND client_send_id=?2",params![sid,client,task_status,task_reason])?;
            let mut result = json!({"status":if task_status=="superseded"{"completed"}else{task_status},"stopReason":task_reason,"error":error});
            if task_status == "failed" {
                let failed_step = self
                    .steps
                    .iter()
                    .rev()
                    .find(|step| {
                        step["requestId"] == id
                            && step["status"] == "failed"
                            && step["stepId"]
                                .as_str()
                                .is_some_and(|sid_key| request.failures.contains_key(sid_key))
                    });
                let step_rc = failed_step.and_then(|s| s["reasonCode"].as_str());
                let step_provider = failed_step.and_then(|s| s["provider"].as_str());
                let step_model = failed_step.and_then(|s| s["model"].as_str());
                let summary = model::classify_failure_with_attribution(
                    error.as_deref().unwrap_or(""),
                    step_rc,
                    Some(task_reason),
                    step_provider,
                    step_model,
                );
                result["reasonCode"] = json!(if !request.failures.is_empty()
                    && request.failures.keys().all(|s| self.pauses.contains_key(s))
                {
                    "protocol_corrections_exhausted"
                } else if !request.failures.is_empty()
                    && request.failures.values().all(|e| e == model::recovery::BLOCKED) {
                    model::recovery::BLOCKED
                } else if !request.failures.is_empty()
                    && request.failures.values().all(|e| e == model::CACHE_MISS_STORM_STOPPED) {
                    model::CACHE_MISS_STORM_STOPPED
                } else if model::is_public_provider_reason_code(summary.code) {
                    summary.code
                } else if notice_only {
                    "job_notice_failed"
                } else {
                    "group_execution_failed"
                });
                result["retryable"] = json!(summary.retryable);
                if let Some(p) = step_provider {
                    result["provider"] = json!(p);
                }
                if let Some(m) = step_model {
                    result["model"] = json!(m);
                }
            }
            result["sessionId"] = json!(sid);
            result["metering"] = request.meter.json();
            result["finalText"] = json!(request.final_text);
            ledger::finish(&tx, sid, client, &result)?;
        }
        let source = tx
            .query_row("SELECT source FROM delegations WHERE id=? AND source<>'@caller'", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        let top_level: bool = tx
            .query_row(
                "SELECT parent_session_id IS NULL FROM sessions WHERE id=?1",
                [sid],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(false);
        let group_title: String = tx
            .query_row("SELECT coalesce(title,'') FROM sessions WHERE id=?1", [sid], |r| r.get(0))
            .optional()?
            .unwrap_or_default();
        let latest_public_seq: i64 = tx
            .query_row(
                "SELECT coalesce(MAX(seq),0) FROM messages \
                 WHERE session_id=?1 AND visibility='public' AND seq IS NOT NULL \
                   AND (trim(content)!='' OR attachments IS NOT NULL)",
                [sid],
                |r| r.get(0),
            )?;
        let caller_delegation_id: Option<String> = tx
            .query_row(
                "SELECT id FROM delegations WHERE id=?1 AND source='@caller'",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let has_public_reply = request.had_public_reply
            || request.final_text.is_some()
            || match client {
                Some(c) => tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM group_task_evidence WHERE group_id=?1 AND client_send_id=?2 AND kind='publicMessages')",
                    params![sid, c],
                    |r| r.get::<_, bool>(0),
                )?,
                None => false,
            };
        tx.commit()?;
        drop(conn);
        if let Some(source) = source {
            participation::dispatch(core);
            if core.is_busy(&source) {
                let notify_core = core.clone();
                let notify_source = source.clone();
                tokio::spawn(async move {
                    notify_parent_chain(&notify_core, &notify_source).await;
                });
            }
            event(
                core,
                &source,
                true,
                None,
                "group.settings.changed",
                json!({}),
            );
        }
        caller_notice(core, sid, task_status, id, Some(task_reason));
        if top_level {
            let live_busy = core.is_busy(sid);
            let active = running(sid).len();
            let live_running = if active > 0 {
                active
            } else {
                usize::from(live_busy)
            };
            let mut activity = json!({
                "busy": live_busy,
                "runningCount": live_running,
                "latestPublicSeq": latest_public_seq,
            });
            if task_status == "failed" {
                let key = client.unwrap_or(id);
                activity["needsAttention"] = json!(true);
                activity["attentionKey"] = json!(key);
                activity["completionNotice"] = json!({
                    "kind": "group_failed",
                    "groupId": sid,
                    "groupTitle": group_title,
                    "dedupeKey": format!("send:{key}:failed"),
                    "delegationRequestId": caller_delegation_id,
                });
            } else if task_status == "completed" {
                activity["needsAttention"] = json!(false);
                activity["attentionKey"] = Value::Null;
                if has_public_reply {
                    let key = client.unwrap_or(id);
                    activity["completionNotice"] = json!({
                        "kind": "group_completed",
                        "groupId": sid,
                        "groupTitle": group_title,
                        "dedupeKey": format!("send:{key}:completed"),
                        "delegationRequestId": caller_delegation_id,
                    });
                }
            }
            core.notify_session_activity(sid, activity);
        }
        if latest {
            self.latest_outcome = Some((task_status.into(), task_reason.into(), error));
        }
        if task_status=="completed" && let Some(send)=client {
            brief::settled(core,sid,send);
        }
        request.settled = true;
        Ok(())
    }
    fn terminal(&self, core: &Core, sid: &str) {
        event(
            core,
            sid,
            true,
            None,
            "group.chain.completed",
            json!({
                "status":self.status,"rounds":self.rounds,"triggerSeq":self.trigger,"stopReason":self.reason
            }),
        );
    }
    fn fail(&mut self, core: &Core, sid: &str, err: &RpcError) {
        eprintln!(
            "[rust-worker] group={} epoch={} phase=dispatch error={}",
            sid, self.epoch, err
        );
        for job in self.job_stops.values() {
            job.send_stop(JobStop::Cancel);
        }
        self.status = "failed".into();
        self.reason = Some("failed".into());
        self.run = None;
        self.pauses.clear();
        slot(sid).cancel_active(core, None);
        // Stop admitting work on every interrupted request before writing
        // any receipt. A worker may still be waiting for this chain lock.
        let mut error = err.message.clone();
        match db(core) {
            Ok(conn) => {
                for (id, request) in &self.requests {
                    if !request.settled && let Err(e) = work::interrupt_request(&conn, sid, id) {
                        error.push_str(&format!("；停链撤销工作授权失败：{}", e.message));
                    }
                }
            }
            Err(e) => error.push_str(&format!("；停链检查工作授权失败：{}", e.message)),
        }
        self.error = Some(error);
        for id in self.requests.keys().cloned().collect::<Vec<_>>() {
            if let Err(failure) = self.settle(core, sid, &id, "failed", "failed", false) {
                eprintln!("[rust-worker] group={} phase=settle error={}", sid, failure)
            }
        }
        core.set_busy(sid, false);
        self.terminal(core, sid);
    }
    /// Stop and forget every background job listener this member owns in one
    /// request. Other members' listeners and other requests stay untouched.
    fn release_jobs(&mut self, request: &str, member: &str) {
        self.job_stops.retain(|_, job| {
            if job.request_id == request && job.member_id == member {
                job.send_stop(JobStop::Cancel);
                false
            } else {
                true
            }
        });
        if let Some(members) = self.job_ready.get_mut(request) {
            members.remove(member);
            if members.is_empty() {
                self.job_ready.remove(request);
            }
        }
    }
    // Scheduling consumes the wake, not the private delivery receipt. A later
    // settlement appends a fresh notice even if this batch failed to deliver.
    pub(super) fn take_job_wake(&mut self, lease: &Value, external: bool) -> Result<(), RpcError> {
        let member = required(lease, "memberId")?;
        if let Some(members) = self.job_ready.get_mut(required(lease, "requestId")?) {
            if external {
                if let Some(batch) = members.get_mut(member) {
                    for notice in batch { notice.scheduled = true; }
                }
            } else {
                members.remove(member);
            }
        }
        Ok(())
    }

    pub(super) fn pending_work(&self, core: &Core, sid: &str) -> RpcResult {
        let conn = db(core)?;
        let mut pending = work::pending(&conn, sid)?;
        let through: i64 = conn.query_row("SELECT coalesce(max(seq),0) FROM messages WHERE session_id=?", [sid], |r|r.get(0))?;
        pending.retain(|id, _| {
            self.requests
                .get(id)
                .is_some_and(|r| !r.settled && r.experiment.is_empty())
        });
        let mut jobs = HashMap::<String, Vec<String>>::new();
        for job in self.job_stops.values() {
            jobs.entry(job.request_id.clone()).or_default();
        }
        for (id, ready) in &self.job_ready {
            for (member, batch) in ready {
                // An empty list means a running job, so never insert one for receipts alone.
                if batch.iter().any(|n| !n.scheduled)
                    && !self.job_stops.values().any(|job| &job.request_id == id && &job.member_id == member)
                {
                    jobs.entry(id.clone()).or_default().push(member.clone());
                }
            }
        }
        let mut delegations_running = std::collections::HashSet::<String>::new();
        {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT g.scope
                 FROM delegations d
                 JOIN work_grants g ON g.execution = d.execution
                 WHERE d.source = ?1
                   AND d.operation = 'send'
                   AND d.status IN ('accepted', 'running')",
            )?;
            for row in stmt.query_map([sid], |r| r.get::<_, String>(0))? {
                let scope = row?;
                if self
                    .requests
                    .get(&scope)
                    .is_some_and(|r| !r.settled && r.experiment.is_empty())
                {
                    delegations_running.insert(scope);
                }
            }
        }
        let mut delegations_ready = HashMap::<String, Vec<Value>>::new();
        let mut seen_ready = std::collections::HashSet::<(String, String)>::new();
        for item in participation::pending_delegations(&conn, sid)? {
            if !self
                .requests
                .get(&item.scope)
                .is_some_and(|r| !r.settled && r.experiment.is_empty())
            {
                continue;
            }
            if !seen_ready.insert((item.scope.clone(), item.member.clone())) {
                continue;
            }
            delegations_ready
                .entry(item.scope)
                .or_default()
                .push(json!({
                    "member": item.member,
                    "execution": item.execution,
                    "work": item.work,
                    "claimSeq": item.claim_seq,
                    "eventSeq": item.event_seq,
                }));
        }
        Ok(json!({
            "workThroughSeq": through,
            "pendingWork": pending,
            "commandJobs": jobs,
            "commandRunning": self.job_stops.values().map(|job| &job.request_id).collect::<Vec<_>>(),
            "delegationsRunning": delegations_running.into_iter().collect::<Vec<_>>(),
            "delegationsReady": delegations_ready,
        }))
    }

    async fn next_batch(&mut self, core: &Core, sid: &str) -> RpcResult {
        let params = self.pending_work(core, sid)?;
        let next = self.call("next", params).await?;
        self.rounds = next["rounds"].as_u64().unwrap_or(0);
        self.trigger = next["triggerSeq"].as_i64();
        for item in next["settled"]
            .as_array()
            .ok_or_else(|| failed("invalid_group_progress"))?
        {
            self.settle(
                core,
                sid,
                required(item, "requestId")?,
                required(item, "status")?,
                required(item, "reason")?,
                item["latest"] == true,
            )?;
        }
        Ok(next)
    }

    async fn advance(&mut self, core: &Core, sid: &str) -> Result<(), RpcError> {
        let next = self.next_batch(core, sid).await?;
        for lease in next["dispatch"]
            .as_array()
            .ok_or_else(|| failed("invalid_group_dispatch"))?
        {
            if lease["source"] == "job-settled" {
                let external = model::Config::load(core, sid, lease["memberId"].as_str())?.external();
                self.take_job_wake(lease, external)?;
            }
            self.launch(core, sid, lease.clone(), None)?;
        }
        self.status = required(&next, "status")?.to_owned();
        if next["idle"] == true {
            self.reason = next["reason"].as_str().map(str::to_owned);
            if let Some((status, reason, error)) = self.latest_outcome.take() {
                self.status = status;
                self.reason = Some(reason);
                self.error = error;
            } else if self.status == "failed" {
                self.error = self
                    .steps
                    .iter()
                    .rev()
                    .find_map(|s| s["error"].as_str().map(str::to_owned));
            }
            let park = next["retryable"].as_u64().unwrap_or(0) > 0;
            if !park {
                self.pauses.clear()
            }
            self.close(core, sid, park).await?;
            self.terminal(core, sid);
            participation::dispatch(core);
        }
        Ok(())
    }

    fn launch(
        &mut self,
        core: &Core,
        sid: &str,
        lease: Value,
        resume: Option<Vec<Value>>,
    ) -> Result<(), RpcError> {
        let request = self
            .requests
            .get(required(&lease, "requestId")?)
            .ok_or_else(|| failed("unknown_group_request"))?;
        if lease["groupId"] != sid
            || lease["chainEpoch"] != self.epoch
            || lease["clientSendId"].as_str() != request.client.as_deref()
        {
            return Err(failed("invalid_group_lease"));
        }
        required(&lease, "memberId")?;
        let experiment = request.experiment.clone();
        let floor = self.floor.clone();
        let serial = matches!(experiment.as_str(), "S" | "T" | "P");
        let skip = matches!(experiment.as_str(), "S" | "T" | "P" | "D")
            && resume.is_none()
            && self.already_answered(&lease);
        let mut turn = Turn::begin(core, sid, lease)?;
        turn.running = RunningStep::register(core, sid, &turn)?;
        turn.step_progress();
        let resume_is_none = resume.is_none();
        turn.direct_owner = request.direct_owner
            && resume_is_none
            && !matches!(
                turn.lease["source"].as_str(),
                Some("job-settled" | "delegation-settled")
            );
        let continuation = if !skip
            && resume_is_none
            && matches!(turn.lease["source"].as_str(), Some("reaction" | "mention"))
        {
            let req_id = required(&turn.lease, "requestId")?;
            let req_state = self.requests.get_mut(req_id).unwrap();
            let pos = req_state.continuations.iter().position(|r| {
                r["runner"] == turn.lease["memberId"]
                    && (r["from"].is_string() && r["from"] == turn.lease["resumeFrom"]
                        || r.get("from").is_none() && turn.lease["source"] == "mention")
            });
            pos.map(|idx| req_state.continuations.remove(idx))
        } else {
            None
        };
        let ticket = experiment
            .is_empty()
            .then(|| speech::reserve(floor.clone()));
        tokio::spawn(async move {
            let mut meter = Meter::default();
            let mut context = model::Attempt::new(resume);
            context.experiment = experiment;
            context.cursor = turn.lease["visibilitySeq"].as_i64().unwrap_or(0);
            if let Some(ticket) = ticket {
                let mut stop = turn.stop.clone();
                tokio::select! {
                    biased;
                    _=stop.changed()=>{},
                    guard=ticket=>turn.speech=Some(Arc::new(speech::Speech::new(floor.clone(),guard,context.cursor))),
                }
            }
            if serial && !skip {
                context.enter(&floor, "start").await;
            }
            // Freeze queued mentions at the floor, before the first model
            // request. A running member receives any later work separately.
            let activation = if turn.lease["source"] == "mention" && turn.speech.is_some()
                && context.messages.is_empty() && !turn.cancelled()
            {
                let mut chain = turn.state.chain.lock().await;
                chain.call("startMention", json!({"lease":turn.lease})).await.map(|mut result| {
                    turn.lease = result["lease"].take();
                })
            } else { Ok(()) };
            let config = activation.and_then(|_| {
                if let Some(link) = continuation {
                    context.resume_work(&turn, link)?;
                } else if !skip
                    && resume_is_none
                    && !turn.cancelled()
                    && let Some(link) = delegation_resume_link(&turn.core, &turn.sid, &turn.lease)?
                {
                    context.resume_work(&turn, link)?;
                }
                Ok(())
            }).and_then(|_| model::Config::load(&turn.core, &turn.sid, turn.member()));
            let (result, mut chain) = loop {
                let mut result = if turn.cancelled() {
                    Err(failed("cancelled"))
                } else if skip {
                    context
                        .trace
                        .push(json!({"alreadyAnswered":turn.lease["triggerSeq"]}));
                    Ok(Reply {
                        pass: true,
                        ..Default::default()
                    })
                } else {
                    match &config {
                        Err(err) => Err(err.clone()),
                        Ok(cfg) => model::execute(&turn, cfg, &mut meter, Some(&mut context)).await,
                    }
                };
                // Finish the rejected publication without pausing the step or
                // passing unverified model text to the next member. Already
                // committed invitations still travel via offers on completion.
                if work::dispatch::pending(&turn) && !turn.cancelled()
                    && !result.as_ref().is_ok_and(|r| !r.pass && r.text.is_empty() && r.routes.is_empty() && !r.attachments.is_empty()
                        && work::dispatch::delivery(&turn,&json!({"pass":false,"message":"","attachment_ids":r.attachments})))
                    && (result.is_ok() || context.exhausted || result.as_ref().is_err_and(|e|
                        e.message==model::recovery::BLOCKED || e.message.starts_with("protocol_corrections_exhausted"))) {
                    context.exhausted=false;
                    result=Ok(Reply{pass:true,natural:true,..Default::default()});
                }
                if let Some(speech) = &turn.speech
                    && let Err(err) = speech
                        .finish(&turn, result.as_ref().is_ok_and(|r| !r.pass))
                        .await
                {
                    result = Err(err);
                }
                if serial
                    && !skip
                    && context.front.is_none()
                    && result.as_ref().is_ok_and(|r| !r.pass)
                {
                    context.enter(&floor, "return").await;
                }
                let chain = turn.state.chain.lock().await;
                if chain.finish_if_interrupted(&turn) {
                    return;
                }
                if !turn.cancelled()
                    && context.coordinated()
                    && !(context.experiment == "P" && turn.mode() == "owner")
                    && let (Ok(reply), Ok(cfg)) = (&result, &config)
                    && !reply.pass
                {
                    match context.refresh(&turn, cfg, Some(&reply.text)) {
                        Ok(true) => continue,
                        Err(e) => break (Err(e), chain),
                        Ok(false) => {}
                    }
                }
                break (result, chain);
            };
            let config = config.ok();
            let succeeded = result.is_ok();
            if let Err(err)=participation::finish(&turn,succeeded) {eprintln!("提醒确认失败 {}",err.message);}
            let provider_name = config
                .as_ref()
                .and_then(|cfg| cfg.template["provider"].as_str())
                .unwrap_or("");
            let model_name = config.as_ref().map_or("", |cfg| cfg.model.as_str());
            let completed = chain
                .complete_with_provider(&turn, result, &meter, provider_name, model_name, context)
                .await;
            if completed.is_ok()
                && succeeded
                && let Some(cfg) = config
            {
                turn.fold_when_idle(&cfg);
            }
            chain.finish_execution(&turn, completed, succeeded).await;
        });
        Ok(())
    }



    pub(super) async fn publish(
        &mut self,
        turn: &Turn,
        reply: &Reply,
        declaration: bool,
    ) -> Result<i64, RpcError> {
        let permit = self
            .call("preparePublication", json!({"lease":turn.lease}))
            .await?;
        if permit["allowed"] != true {
            return Err(failed("publication_denied"));
        }
        let stored = ledger::assistant(turn, reply, false, &[]);
        let seq = stored.as_ref().ok().and_then(|row| row["seq"].as_i64());
        self.call(
            "ackPublication",
            json!({"lease":turn.lease,"publicSeq":seq,"declaration":declaration}),
        )
        .await?;
        turn.event("assistant.message", stored?);
        seq.ok_or_else(|| failed("group_publication_missing"))
    }

    #[cfg(test)]
    async fn complete(
        &mut self,
        turn: &Turn,
        result: Result<Reply, RpcError>,
        meter: &Meter,
        model: &str,
        context: model::Attempt,
    ) -> Result<(), RpcError> {
        self.complete_with_provider(turn, result, meter, "", model, context)
            .await
    }

    async fn complete_with_provider(
        &mut self,
        turn: &Turn,
        result: Result<Reply, RpcError>,
        meter: &Meter,
        provider: &str,
        model: &str,
        mut context: model::Attempt,
    ) -> Result<(), RpcError> {
        let lease = &turn.lease;
        let step_id = required(lease, "stepId")?;
        let req = required(lease, "requestId")?;
        let attempt = required(lease, "attemptId")?;
        let mut step = json!({"requestId":req,"clientSendId":lease["clientSendId"],"stepId":step_id,"attemptId":attempt,"triggerSeq":lease["triggerSeq"],"source":lease["source"],"memberId":turn.member(),
            "error":null,"publicSeq":null,"finalText":null});
        if let Some(id) = &context.resumed_work {
            step["continueWork"] = json!(id);
        }
        for key in work::FOLLOWUP_KEYS.into_iter().chain(["resumeFrom","assignmentSeq", "assignmentSeqs", "ownerStepId", "offeredWork", "handoffResults"]) {
            if let Some(ids) = lease.get(key) {
                step[key] = ids.clone();
            }
        }
        let mut routes = None;
        let mut resume_members: Vec<Value> = Vec::new();
        let forced = lease["forced"] == true;
        let mut retryable = false;
        // 只有真正未交卷的用户跳过才记 `user_skipped`。当前运行时没有可达的
        // `submit` 工作动作（f8eb0f2 已移除），因此 `speech::submitted()` 不会
        // 在正式交卷时置位；已发出的公开消息（`group_send` 进度、工作认领附言）
        // 由各自发布路径确认并永久保留，本步不再改写也不删原件。
        let submitted = if turn.mode() == "reaction" {
            turn.speech.as_ref().and_then(|s| s.submitted())
        } else {
            None
        };
        let skipped = turn.skipped();
        let status = if turn.cancelled() {
            "cancelled"
        } else {
            match result {
                Ok(mut reply) => {
                    let status = if participation::waking(turn) {
                        // The wake is private. Only an explicit group_send publishes.
                        if !reply.text.trim().is_empty() || !reply.attachments.is_empty() {
                            let row=ledger::assistant(turn,&reply,true,&[])?;
                            turn.event("assistant.message",row);
                        }
                        "passed"
                    } else if reply.natural && turn.mode()=="reaction"
                        && let Some((seq,body))=submitted.clone() {
                        let permit=self.call("preparePublication",json!({"lease":lease})).await?;
                        if permit["allowed"]!=true {return Err(failed("publication_denied"))}
                        self.call("ackPublication",json!({"lease":lease,"publicSeq":seq,"declaration":false})).await?;
                        step["publicSeq"]=json!(seq);
                        step["finalText"]=json!(body);
                        "replied"
                    } else if reply.pass {
                        if forced && !reply.natural { "forced_pass" } else { "passed" }
                    } else if reply.text.trim().is_empty() && reply.attachments.is_empty() {
                        if forced { "forced_empty" } else { "empty" }
                    } else {
                        if !reply.presentation.is_object() {
                            reply.presentation = presentation::detail(turn, &Value::Null, "reply");
                        }
                        reply.presentation["forced"] = json!(forced);
                        reply.presentation["answeredSeq"] = json!(context.ack);
                        let seq = self.publish(turn, &reply, false).await?;
                        if let Some(board) = context.next_board.take() {
                            step["board"] = json!(board);
                            self.requests.get_mut(req).unwrap().board = board;
                        }
                        if let Some(id) = context.ack {
                            self.answered
                                .insert((required(lease, "memberId")?.to_owned(), id));
                            step["answeredSeq"] = json!(id);
                        }
                        step["publicSeq"] = json!(seq);
                        step["finalText"] = json!(reply.text);
                        "replied"
                    };
                    step["routed"]=json!(false);
                    if turn.mode() == "owner" && !reply.natural {
                        step["routed"] = json!(!reply.routes.is_empty());
                        let route = json!({"stepId":step_id,"attemptId":attempt,"ownerMemberId":turn.member(),"triggerSeq":lease["triggerSeq"],"selectedMemberIds":reply.routes,
                        "model":model,"inputTokens":meter.input,"outputTokens":meter.output,"fallback":false,
                        "reason":if reply.routes.is_empty(){Some("群主判断无人需要回应（选空）")}else{None}});
                        ledger::evidence(
                            &*db(&turn.core)?,
                            &turn.sid,
                            turn.task(),
                            "routingDecisions",
                            None,
                            Some(&route),
                        )?;
                        self.routes.push(route);
                        if !reply.continuations.is_empty() {
                            let req_state = self.requests.get_mut(req).unwrap();
                            req_state.continuations.retain(|c| c.get("from").is_none());
                            let mut resume_ids = Vec::with_capacity(reply.continuations.len());
                            for mut link in reply.continuations {
                                resume_members.push(link["runner"].clone());
                                link["from"] = json!(step_id);
                                resume_ids.push(link["id"].clone());
                                req_state.continuations.push(link);
                            }
                            if resume_ids.len() == 1 {
                                step["resumeWork"] = resume_ids[0].clone();
                            }
                            step["resumeWorks"] = Value::Array(resume_ids);
                        }
                        routes = Some(reply.routes);
                    }
                    turn.event("turn.completed", json!({}));
                    status
                }
                Err(err) => {
                    step["error"] = json!(err.message);
                    let eff_provider = (!provider.trim().is_empty()).then_some(provider.trim());
                    let eff_model = (!model.trim().is_empty()).then_some(model.trim());
                    if let Some(p) = eff_provider {
                        step["provider"] = json!(p);
                    }
                    if let Some(m) = eff_model {
                        step["model"] = json!(m);
                    }
                    let summary = model::classify_failure_with_attribution(
                        &err.message,
                        None,
                        None,
                        eff_provider,
                        eff_model,
                    );
                    if err.message == model::recovery::BLOCKED {
                        step["reasonCode"] = json!(model::recovery::BLOCKED);
                    } else if err.message == model::CACHE_MISS_STORM_STOPPED {
                        step["reasonCode"] = json!(model::CACHE_MISS_STORM_STOPPED);
                    } else if model::is_public_provider_reason_code(summary.code) {
                        step["reasonCode"] = json!(summary.code);
                        step["retryable"] = json!(summary.retryable);
                    }
                    if context.exhausted {
                        step["reasonCode"] = json!("protocol_corrections_exhausted");
                        step["correctionsUsed"] = json!(4);
                        self.pauses.insert(
                            step_id.into(),
                            Pause {
                                lease: lease.clone(),
                                messages: context.messages,
                            },
                        );
                        retryable = true;
                    } else {
                        let mut failed_data = json!({
                            "status": "failed",
                            "source": lease["source"],
                            "error": err.message,
                            "reasonCode": step["reasonCode"].as_str().unwrap_or(summary.code),
                            "retryable": summary.retryable,
                        });
                        if let Some(p) = eff_provider {
                            failed_data["provider"] = json!(p);
                        }
                        if let Some(m) = eff_model {
                            failed_data["model"] = json!(m);
                        }
                        turn.event("turn.failed", failed_data);
                    }
                    "failed"
                }
            }
        };
        if !context.experiment.is_empty() {
            step["trial"] = json!({"finish":chrono::Utc::now().timestamp_micros(),"arm":context.experiment,"cursor":context.cursor,"reviews":context.reviews,"events":context.trace,"meter":meter.json()});
        }
        let rejected = turn.rejected_claims.lock().unwrap().clone();
        if !rejected.is_empty() {
            step["rejectedClaims"] = json!(rejected);
        }
        let published = turn.published.lock().unwrap().clone();
        let offers = if turn.mode() == "owner" && matches!(status, "replied" | "passed") {
            work::offers(turn)?
        } else { Vec::new() };
        if let Some(issue)=work::dispatch::issue(turn) && matches!(status,"passed"|"replied") {
            step["dispatchIssue"]=json!(issue);
            step["hadToolError"]=json!(true);
        }
        if context.recovery.had_error {
            step["hadToolError"] = json!(true);
        }
        if skipped {
            step["reasonCode"] = json!("user_skipped");
            step["error"] = Value::Null;
        }
        // 所有用过协议纠偏的步骤都落库 correctionsUsed，不只跳过的那一类，
        // 供只读草稿统计直接核对历史步骤（仍不写任何新计数器）。
        let used = turn.running.as_ref().map_or(0, |s| s.corrections_used());
        if used > 0 {
            step["correctionsUsed"] = json!(used);
        }
        step["status"] = json!(status);
        if skipped {
            history::event(turn,"step.skipped",&step)?;
        }
        history::event(turn,"step.finished",&step)?;
        let mut evidence = step.clone();
        evidence.as_object_mut().unwrap().remove("finalText");
        // 步证据带上本步真实 runId，只读草稿统计按 run 核对工具与纠偏；
        // 旧记录没有该字段时统计侧退回相邻步证据区间关联。
        evidence["runId"] = json!(turn.run_id);
        ledger::evidence(
            &*db(&turn.core)?,
            &turn.sid,
            turn.task(),
            "steps",
            Some(attempt),
            Some(&evidence),
        )?;
        let request = self
            .requests
            .get_mut(req)
            .ok_or_else(|| failed("unknown_group_request"))?;
        request.meter.input += meter.input;
        request.meter.output += meter.output;
        request.meter.tools += meter.tools;
        request.meter.requests += meter.requests;
        if step["publicSeq"].is_i64() {
            request.had_public_reply = true;
        }
        if let Some(text) = step["finalText"].as_str().filter(|s| !s.is_empty()) {
            request.final_text = Some(text.to_owned());
        }
        if let Some(err) = step["error"].as_str() {
            request.failures.insert(step_id.into(), err.into());
        } else {
            request.failures.remove(step_id);
        }
        if let Some(previous) = self.steps.iter_mut().find(|s| s["stepId"] == step_id) {
            *previous = step;
        } else {
            self.steps.push(step);
        }
        event(
            &turn.core,
            &turn.sid,
            true,
            None,
            "group.step.changed",
            json!({}),
        );
        let waiting=self.job_stops.values().any(|job|job.request_id==req && Some(job.member_id.as_str())==turn.member())
            || self.job_ready.get(req).and_then(|ms| ms.get(turn.member().unwrap_or_default()))
                .is_some_and(|batch| batch.iter().any(|n| !n.scheduled));
        if !waiting && !skipped
            && let Some(err) = work::finish_grant(turn, false)?
        {
            // The old execution is isolated. Acknowledge the actual reply,
            // but surface the deferred revocation when the request settles.
            request.failures.entry(step_id.into())
                .or_insert_with(|| format!("成员结束时撤销工作授权失败：{}", err.message));
        }
        let resume_member = (resume_members.len() == 1).then(|| resume_members[0].clone());
        let resume_members_param = (!resume_members.is_empty()).then_some(Value::Array(resume_members));
        self.call(
            "complete",
            json!({"lease":lease,"status":status,"retryable":retryable,"routeIds":routes,"offers":offers,"rejectedClaims":rejected,"assignmentSeqs":published,"resumeMember":resume_member,"resumeMembers":resume_members_param,"userSkipped":skipped}),
        )
        .await?;
        if let Some(step) = &turn.running {
            unregister_running(&turn.sid, &step.step_id);
        }
        Ok(())
    }

    fn finish_if_interrupted(&self, turn: &Turn) -> bool {
        if self.epoch == turn.lease["chainEpoch"].as_str().unwrap_or("") && self.run.is_some() {
            return false;
        }
        if turn.skipped() {
            match release_skipped_work(turn) {
                Ok(None) => {}
                Ok(Some(err)) | Err(err) => eprintln!("work cleanup: {}", err.message),
            }
        } else if let Err(e) = work::abort(turn, "chain_interrupted") {
            eprintln!("work cleanup: {}", e.message)
        }
        turn.finish();
        true
    }

    /// 一步结束后的统一收尾（生产 launch 与回归测试共用）。
    async fn finish_execution(&mut self, turn: &Turn, completed: Result<(), RpcError>, succeeded: bool) {
        let cleanup = if turn.skipped() {
            self.release_jobs(
                turn.lease["requestId"].as_str().unwrap_or_default(),
                turn.member().unwrap_or_default(),
            );
            release_skipped_work(turn)
        } else if !succeeded || completed.is_err() || turn.cancelled() {
            // Publication may already be durable when ackPublication fails.
            // Use the same revocation and isolation path as normal completion
            // before fail() closes the receipts. Never publish a second time.
            let reason = if turn.cancelled() { "cancelled" } else { "step_failed" };
            let context = |err: RpcError| failed(format!("异常收尾撤销工作授权失败：{}", err.message));
            work::end_grant(turn, reason).map(|deferred| deferred.map(context)).map_err(context)
        } else {
            Ok(None)
        };
        turn.finish();
        let deferred = match (completed, cleanup) {
            (Ok(()), Ok(deferred)) => deferred,
            (Err(dispatch), Err(cleanup) | Ok(Some(cleanup))) => {
                let error = failed(format!("{}；{}", dispatch.message, cleanup.message));
                self.fail(&turn.core, &turn.sid, &error);
                return;
            }
            (Err(err), Ok(None)) | (Ok(()), Err(err)) => {
                self.fail(&turn.core, &turn.sid, &err);
                return;
            }
        };
        if let Some(err) = deferred {
            let Some(request) = turn.lease["requestId"].as_str().and_then(|id| self.requests.get_mut(id)) else {
                self.fail(&turn.core, &turn.sid, &err);
                return;
            };
            request.failures.insert(turn.lease["stepId"].as_str().unwrap_or(&turn.run_id).into(), err.message);
        }
        let progress = self.advance(&turn.core, &turn.sid).await;
        if let Err(err) = progress {
            self.fail(&turn.core, &turn.sid, &err);
        }
    }

    async fn claim(&mut self, core: &Core, sid: &str, p: &Value, retry: bool) -> RpcResult {
        let step = required(p, "stepId")?;
        let attempt = required(p, "attemptId")?;
        let Some(pause) = self.pauses.get(step) else {
            return Ok(self.snapshot(sid));
        };
        if self.run.is_some() || pause.lease["attemptId"] != attempt {
            return Ok(self.snapshot(sid));
        }
        let current = {
            let conn = db(core)?;
            revision(&roster(&conn, sid)?, owner(&conn, sid)?.as_deref())
        };
        if self.revision != current {
            self.discard_pauses(core, sid);
            return Ok(self.snapshot(sid));
        }
        self.start(core, sid, true)?;
        let response=self.call("claim",json!({"stepId":step,"attemptId":attempt,"retry":retry,"rosterRevision":self.revision})).await?;
        let paused = self
            .pauses
            .remove(step)
            .ok_or_else(|| failed("stale_group_attempt"))?;
        if retry {
            let lease = &response["lease"];
            if lease["stepId"] != step
                || lease["attemptId"] == attempt
                || lease["memberId"] != paused.lease["memberId"]
            {
                return Err(failed("invalid_group_retry"));
            }
            let entry = self
                .requests
                .get_mut(required(lease, "requestId")?)
                .ok_or_else(|| failed("unknown_group_request"))?;
            entry.settled = false;
            if let Some(client) = &entry.client {
                db(core)?.execute("UPDATE group_tasks SET status='running',stop_reason=NULL WHERE group_id=?1 AND client_send_id=?2",params![sid,client])?;
            }
            self.status = "running".into();
            self.error = None;
            self.reason = None;
            self.launch(core, sid, lease.clone(), Some(paused.messages))?;
        } else {
            if let Some(s) = self.steps.iter_mut().find(|s| s["stepId"] == step) {
                s["resolution"] = json!("ended");
            }
            self.close(core, sid, !self.pauses.is_empty()).await?;
        }
        event(core, sid, true, None, "group.step.changed", json!({}));
        Ok(self.snapshot(sid))
    }
}

/// Transient, body-free notice for an external `@caller` delegation. The
/// delegation row is the only source of truth: ordinary group sends and
/// cross-group delegations never match, so they never broadcast.
fn caller_notice(core: &Core, sid: &str, kind: &str, request: &str, stop_reason: Option<&str>) {
    let payload = {
        let Ok(conn) = db(core) else {
            return;
        };
        match conn
            .query_row(
                "SELECT d.id, s.title, c.name FROM delegations d JOIN sessions s ON s.id = d.target LEFT JOIN independent_callers c ON c.id = d.member WHERE d.id = ?1 AND d.source = '@caller'",
                [request],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ))
                },
            )
            .optional()
        {
            Ok(Some((id, title, caller))) => {
                let mut payload = json!({
                    "kind": kind,
                    "groupId": sid,
                    "groupTitle": title,
                    "callerName": caller.unwrap_or_default(),
                    "requestId": id,
                });
                if let Some(reason) = stop_reason {
                    payload["stopReason"] = json!(reason);
                }
                payload
            }
            Ok(None) => return,
            Err(error) => {
                eprintln!("[rust-worker] group={sid} phase=delegation_notice error={error}");
                return;
            }
        }
    };
    core.notify("delegation.notice", payload);
}

pub(super) async fn compat(core: &Core, sid: &str, p: &Value) -> RpcResult {
    let mut p = p.clone();
    if p.get("clientSendId").is_none() {
        p["clientSendId"] = json!(new_id());
    }
    let client = required(&p, "clientSendId")?;
    {
        let state = slot(sid);
        let _writing = state.enter()?;
        let mut chain = state.chain.lock().await;
        send(core, sid, &p, &mut chain, true, None).await?;
    }
    // Legacy RPC waits for its own receipt without holding the group lock.
    loop {
        let receipt = ledger::status(&*db(core)?, sid, client)?;
        if receipt["status"] != "accepted" {
            let mut result = receipt["result"].clone();
            if !result.is_object() {
                result = json!({"sessionId":sid,"status":receipt["status"],"error":"发送已中断"});
            }
            result["receipt"] = receipt;
            return Ok(result);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}
async fn send(
    core: &Core,
    sid: &str,
    p: &Value,
    chain: &mut Chain,
    compat: bool,
    external: Option<(Option<&Turn>, &Value)>,
) -> RpcResult {
    // A soft-archived group keeps its history readable but accepts no write or
    // model launch from any entry: `group.send`, the single-member `agent.send`
    // path, `participant delegate` and `group_external_send` all land here.
    store::require_active(&*db(core)?, sid)?;
    store::require_workspace_not_reclaimed(&*db(core)?, sid)?;
    if external.is_none()
        && [
            "participantId","callerId","sourceKind","notifyParticipantId","authorId",
            "externalParticipantId",
            "sourceExecutionId",
            "sourceClientSendId",
            "sourceGroupId",
            "sourceMemberId",
            "executionId",
            "recipientIds",
            "author",
            "external",
        ]
        .iter()
        .any(|k| p.get(*k).is_some())
    {
        return Err(invalid("reserved_identity"));
    }
    let speaker = opt(p, "speaker")?;
    let text = match &p["text"] {
        Value::Null => "",
        Value::String(s) => s.as_str(),
        _ => return Err(invalid("text 必须是字符串")),
    };
    let text = if text.trim().is_empty() { "" } else { text };
    let experiment = opt(p, "freeTrial")?.unwrap_or("");
    if !matches!(
        experiment,
        "" | "F" | "V" | "I" | "C" | "D" | "S" | "T" | "P" | "H"
    ) {
        return Err(invalid("unknown_free_trial"));
    }
    let paths: Vec<String> = if p["attachments"].is_null() {
        vec![]
    } else {
        serde_json::from_value(p["attachments"].clone())
            .map_err(|_| invalid("attachments 必须是字符串数组"))?
    };
    let videos:Vec<String>=match p.get("videoIds"){
        None=>vec![],
        Some(v)=>serde_json::from_value(v.clone()).map_err(|_|invalid("videoIds 必须是字符串数组"))?
    };
    if !videos.is_empty() && (compat || external.is_some() || !experiment.is_empty()) {
        return Err(invalid("请通过 group.send 在普通群聊中发送视频"));
    }
    let mut legacy = json!([p["text"], paths]);
    if let Some(expect) = p.get("expectImagesSupported") {
        if paths.is_empty() || !expect.is_boolean() {
            return Err(invalid("expectImagesSupported 需要布尔值和至少一个附件"));
        }
        legacy.as_array_mut().unwrap().push(expect.clone());
    }
    if videos.is_empty() && speaker.is_none() && experiment.is_empty()
        && let Some(r)=Receipt::from(p,"agent",legacy)?
        && db(core)?.query_row("SELECT EXISTS(SELECT 1 FROM send_receipts WHERE session_id=?1 AND client_send_id=?2 AND kind='agent')",params![sid,r.client],|row|row.get::<_,bool>(0))? {
        let result=ledger::replay(core,sid,&r)?.ok_or_else(||invalid("缺少发送记录"))?;
        return Ok(json!({"groupId":sid,"sessionId":sid,"status":"started","triggerSeq":result["receipt"]["userSeq"],"receipt":result["receipt"]}));
    }
    // Reuse the compat() default send-id pattern so normal `group.send` omitting
    // `clientSendId` still writes a durable `group_tasks` row and never leaves
    // `delegations.source_send` NULL during parent sleep.
    let synthesized;
    let p = if p.is_object() && p.get("clientSendId").is_none() {
        let mut copy = p.clone();
        copy["clientSendId"] = json!(new_id());
        synthesized = copy;
        &synthesized
    } else {
        p
    };
    let mut fingerprint = if paths.is_empty() {
        json!([speaker, text])
    } else {
        json!([speaker, text, paths, p["expectImagesSupported"]])
    };
    if !experiment.is_empty() {
        fingerprint = json!([speaker, text, experiment]);
    }
    if !videos.is_empty() { fingerprint=json!([fingerprint,{"videoIds":videos}]); }
    let receipt = Receipt::from(p, "group", fingerprint)?;
    if let Some(r) = &receipt
        && let Some(saved) = ledger::replay(core, sid, r)?
    {
        return Ok(saved);
    }
    // Zero-internal-member 1-on-1 external direct chat room path:
    // persist message (text + optional image/file attachments), wake the bound
    // external caller immediately, and settle with zero Chain or model calls.
    let direct_external = {
        let conn = db(core)?;
        store::cross::direct_external_info(&conn, sid)?
    };
    if let Some((caller_id, participant_id, _caller_name, revoked_at)) = direct_external {
        if revoked_at.is_some() {
            return Err(invalid("external_caller_revoked: 此外部 Agent 已撤销，历史记录仍可只读查看"));
        }
        if external.is_some() || speaker.is_some() || !videos.is_empty() || !experiment.is_empty() {
            return Err(invalid("外部直聊房仅支持发送文本与附件"));
        }
        if text.is_empty() && paths.is_empty() {
            return Err(invalid("no_trigger: 缺少文本或附件"));
        }
        for path in &paths {
            crate::native::resources::files::validate_direct_attachment(core, path)?;
        }
        let user_seq = ledger::accept(
            core,
            sid,
            Some(text),
            &paths,
            false,
            receipt.as_ref(),
            ledger::Target::DirectExternal,
        )?;
        let client = receipt.as_ref().map(|r| r.client.clone());
        let response = {
            let conn = db(core)?;
            if let Some(seq) = user_seq {
                participation::mention(&conn, sid, &participant_id, seq)?;
            }
            settle_delivered_send(&conn, sid, client.as_deref(), "external_direct", user_seq)?;
            let mut resp = json!({"groupId":sid,"sessionId":sid,"status":"delivered","triggerSeq":user_seq});
            if let Some(client) = &client {
                resp["receipt"] = ledger::status(&conn, sid, client)?;
            }
            resp
        };
        core.wake_caller(&caller_id);
        return Ok(response);
    }
    let (members, owner, reactions, parallel, rounds, latest, ext_callers) = {
        let conn = db(core)?;
        let members = roster(&conn, sid)?;
        let owner = owner(&conn, sid)?;
        if owner.is_none() {
            return Err(invalid("owner_required: 请先指定有效群主"));
        }
        if members.len() != 1 && (compat || !paths.is_empty()) {
            return Err(invalid("多人群请使用 group.send 发送文本"));
        }
        if !experiment.is_empty() {
            return Err(invalid("free_trial_disabled"));
        }
        let (reactions,parallel,rounds):(bool,bool,i64)=conn.query_row("SELECT reactions_enabled,parallel_enabled,coalesce(max_reaction_rounds,100) FROM sessions WHERE id=?1",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let mut latest = None;
        if let Some(id) = speaker {
            if !members.iter().any(|m| m.id == id) {
                return Err(invalid("speaker 不是本群活动成员"));
            }
            if text.is_empty() && paths.is_empty() && videos.is_empty() {
                let tail:Option<(i64,Option<String>)>=conn.query_row("SELECT seq,author FROM messages WHERE session_id=?1 AND visibility='public' ORDER BY seq DESC LIMIT 1",[sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
                let (seq, author) = tail.ok_or_else(|| invalid("empty_view: 成员视图为空"))?;
                if author.as_deref() == Some(id) {
                    return Err(invalid("assistant_tail: 不能连续指定最后一位发言人"));
                }
                latest = Some(seq);
            }
        }
        let ext_callers = if external.is_none() {
            readable_callers(&conn, sid)?
        } else {
            vec![]
        };
        (members, owner, reactions, parallel, rounds, latest, ext_callers)
    };
    let solo = members.len() == 1;
    let reactions = reactions || solo;
    let speaker = if solo && latest.is_none() {
        None
    } else {
        speaker
    };
    let images = if paths.is_empty() {
        false
    } else {
        let cfg = model::Config::load(core, sid, members.first().map(|m| m.id.as_str()))?;
        if p["expectImagesSupported"]
            .as_bool()
            .is_some_and(|e| e != cfg.images)
        {
            return Err(invalid("当前模板的图片输入能力已变化，请重新查询后发送"));
        }
        for path in &paths {
            model::validate_attachment(core, path)?;
        }
        cfg.images
    };

    let mut mentioned = mentions(text, &members);
    let ext_mentioned = if external.is_none() {
        external_mentions(text, &ext_callers)
    } else {
        vec![]
    };
    // External-only @mention short-circuit MUST run before external_owner / !reactions /
    // chain.revision checks so mentioning only external caller(s) never fails or wakes
    // internal models.
    if external.is_none() && !ext_mentioned.is_empty() && mentioned.is_empty() && speaker.is_none() {
        let user_seq = ledger::accept(
            core,
            sid,
            Some(text),
            &paths,
            images,
            receipt.as_ref(),
            if !videos.is_empty() {
                ledger::Target::Videos(&videos, p["_videoScope"].as_str().unwrap_or("local"))
            } else {
                ledger::Target::Group
            },
        )?;
        let client = receipt.as_ref().map(|r| r.client.clone());
        let response = {
            let conn = db(core)?;
            if let Some(seq) = user_seq {
                for (pid, _) in &ext_mentioned {
                    participation::mention(&conn, sid, pid, seq)?;
                }
            }
            settle_delivered_send(&conn, sid, client.as_deref(), "external_only", user_seq)?;
            let mut resp = json!({"groupId":sid,"sessionId":sid,"status":"delivered","triggerSeq":user_seq});
            if let Some(client) = &client {
                resp["receipt"] = ledger::status(&conn, sid, client)?;
            }
            resp
        };
        for (_, cid) in &ext_mentioned {
            core.wake_caller(cid);
        }
        return Ok(response);
    }
    let external_owner = !members.iter().any(|m| Some(&m.id) == owner.as_ref());
    let reactions = reactions && !external_owner;
    if let Some((_, d)) = external
        && !d["recipientIds"].is_null()
    {
        mentioned = serde_json::from_value(d["recipientIds"].clone())
            .map_err(|_| invalid("invalid_recipient"))?;
        if mentioned
            .iter()
            .any(|id| !members.iter().any(|m| m.id == *id))
            || mentioned.len() > members.len()
        {
            return Err(invalid("invalid_recipient"));
        }
    }
    if external_owner && speaker.is_none() && mentioned.is_empty() {
        if members.len() != 1 {
            return Err(invalid("recipient_required: 请 @ 指定内部成员"));
        }
        mentioned.push(members[0].id.clone());
    }
    if speaker.is_none() && text.is_empty() && paths.is_empty() && videos.is_empty() {
        return Err(invalid("no_trigger: 缺少文本或发言者"));
    }
    if !reactions && speaker.is_none() && mentioned.is_empty() {
        return Err(invalid("no_speaker: 自发反应关闭时须指定发言者或 @成员"));
    }
    let revision = revision(&members, owner.as_deref());
    if chain.run.is_some() && chain.revision != revision {
        return Err(invalid("群成员配置已变化"));
    }
    let user_seq = ledger::accept(
        core,
        sid,
        (!text.is_empty() || !paths.is_empty() || !videos.is_empty()).then_some(text),
        &paths,
        images,
        receipt.as_ref(),
        match external {
            Some((t, d)) => ledger::Target::External(t, d),
            None if !videos.is_empty()=>ledger::Target::Videos(&videos,p["_videoScope"].as_str().unwrap_or("local")),
            None => ledger::Target::Group,
        },
    )?;
    if !ext_mentioned.is_empty()
        && let Some(seq) = user_seq
    {
        {
            let conn = db(core)?;
            for (pid, _) in &ext_mentioned {
                participation::mention(&conn, sid, pid, seq)?;
            }
        }
        for (_, cid) in &ext_mentioned {
            core.wake_caller(cid);
        }
    }
    if chain.run.is_none() {
        *chain = Chain {
            epoch: new_id(),
            floor:chain.floor.clone(),
            revision,
            ..Chain::default()
        };
    }
    chain.pauses.clear();
    chain.latest_outcome = None;
    let request_id = external
        .map(|(_, d)| d["requestId"].as_str().unwrap().to_owned())
        .unwrap_or_else(new_id);
    let client = receipt.as_ref().map(|r| r.client.clone());
    chain.requests.insert(
        request_id.clone(),
        Request {
            continuations: external.and_then(|(source,d)|source.and_then(|_|d.get("_resume").cloned())).into_iter().collect(),
            direct_owner: external.is_none() && user_seq.is_some() && !external_owner
                && members.len() == 1 && owner.as_deref() == Some(members[0].id.as_str())
                && experiment.is_empty(),
            board: Default::default(),
            experiment: experiment.to_owned(),
            claims: HashMap::new(),
            client: client.clone(),
            failures: HashMap::new(),
            settled: false,
            meter: Meter::default(),
            final_text: None,
            had_public_reply: false,
        },
    );
    // Only external `@caller` delegations carry a requestId; the notice query
    // below rejects anything that is not a live `@caller` delegation row.
    let caller_request = external
        .and_then(|(_, d)| d["requestId"].as_str())
        .map(str::to_owned);
    let admitted=async{
        if chain.run.is_none(){chain.start(core,sid,false)?}
        let args=json!({"groupId":sid,"requestId":request_id,"clientSendId":client,
            "userSeq":user_seq,"visibilitySeq":user_seq.or(latest),"rosterRevision":chain.revision,
            "members":members.iter().map(|m|json!({"id":m.id,"configRevision":m.revision})).collect::<Vec<_>>(),
            "speakerId":speaker,"mentionedIds":mentioned,"ownerId":owner.as_ref().filter(|_|!external_owner),"parallel":parallel,
            "externalOwner":external_owner,"awaitingDecision":external.is_some_and(|(_,d)|external_owner && d["participantId"]==owner.as_deref().unwrap()),
            "reactionsEnabled":reactions,"maxRounds":rounds});
        if chain.call("admit",args).await?["accepted"]!=true{return Err(failed("group_admission_refused"))}
        if let Some(client)=&client{
            db(core)?.execute("UPDATE group_tasks SET status='running' WHERE group_id=?1 AND client_send_id=?2",params![sid,client])?;
        }
        // After admission commits and before the chain advances: `started`
        // must always precede any terminal notice that advance may settle.
        if let Some(request) = &caller_request {
            caller_notice(core, sid, "started", request, None);
        }
        chain.advance(core,sid).await
    }.await;
    if let Err(err) = admitted {
        chain.fail(core, sid, &err);
        return Err(err);
    }
    let mut response =
        json!({"groupId":sid,"sessionId":sid,"status":"started","triggerSeq":user_seq});
    if let Some(client) = client {
        response["receipt"] = ledger::status(&*db(core)?, sid, &client)?
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::{
        Scratch, SingleDisplay, publish_input, tracked_group, work_call, work_turn,
    };

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum PublicationCase { Published, Skipped, AckFailed, SkipCompleteFailed }

    #[tokio::test]
    async fn publish_then_skip() { publication_case(PublicationCase::Published).await; }
    #[tokio::test]
    async fn skip_then_complete() { publication_case(PublicationCase::Skipped).await; }
    #[tokio::test]
    async fn ack_failure_after_publish() { publication_case(PublicationCase::AckFailed).await; }
    #[tokio::test]
    async fn skip_cleanup_preserves_complete_failure() {
        publication_case(PublicationCase::SkipCompleteFailed).await;
    }

    async fn publication_case(case: PublicationCase) {
        let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
        let log = calls.clone();
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let epoch = new_id();
        let mut respond = crate::group_execution::test_group_host(sid.clone(), epoch.clone());
        let host_core = core.clone();
        let host = tokio::spawn(async move {
            let mut seq = 0u64;
            while let Some(raw) = frames.recv().await {
                let frame: Value = serde_json::from_slice(&raw).unwrap();
                if frame["kind"] != "execution.command" || frame["action"] != "group" {
                    continue;
                }
                let p = &frame["payload"];
                log.lock().unwrap().push(p.clone());
                let event = if case == PublicationCase::AckFailed && p["method"] == "ackPublication" {
                    json!({"kind":"groupReply","id":p["id"],"error":"injected_ack_failure"})
                } else if case == PublicationCase::SkipCompleteFailed && p["method"] == "complete" {
                    json!({"kind":"groupReply","id":p["id"],"error":"injected_complete_failure"})
                } else { respond(p) };
                seq += 1;
                host_core.event(json!({"generation":host_core.generation,"run":frame["run"],
                    "sequence":seq,"event":event}));
            }
        });
        let state = slot(&sid);
        let mut chain = state.chain.lock().await;
        *chain = tracked_chain();
        chain.epoch = epoch;
        chain.start(&core, &sid, false).unwrap();
        let members = roster(&db(&core).unwrap(), &sid).unwrap();
        let roster_json: Vec<_> = members.iter().map(|m|
            json!({"id":m.id,"configRevision":m.revision})).collect();
        let admission = json!({"groupId":sid,"requestId":"request","clientSendId":"task",
            "userSeq":1,"visibilitySeq":1,"rosterRevision":1,"members":roster_json,
            "mentionedIds":["B"],"ownerId":null,"parallel":false,
            "reactionsEnabled":true,"maxRounds":3});
        assert_eq!(chain.call("admit", admission).await.unwrap()["accepted"], true);
        let next = chain.call("next", json!({})).await.unwrap();
        let lease = next["dispatch"][0].clone();
        assert_eq!(lease["memberId"], "B", "{next}");
        let target = json!({"groupId":sid,"stepId":lease["stepId"],"attemptId":lease["attemptId"]});
        let mut turn = Turn::begin(&core, &sid, lease).unwrap();
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        if case == PublicationCase::SkipCompleteFailed {
            let owner = work_turn(&core, &sid, "A");
            let task = work_call(&owner, "publish", publish_input("complete failure")).unwrap();
            owner.finish();
            work_call(&turn, "claim", json!({"action":"claim","id":task[0]["id"]})).unwrap();
            db(&core).unwrap().execute_batch(
                "CREATE TRIGGER reject_revoke BEFORE UPDATE ON work_grants
                 BEGIN SELECT RAISE(ROLLBACK,'revoke_failed'); END;"
            ).unwrap();
        }
        if matches!(case, PublicationCase::Skipped | PublicationCase::SkipCompleteFailed) {
            drop(chain);
            let res = handle(&core, "group.step.skip", &target).await.unwrap();
            assert_eq!(res["skipped"], true);
            assert!(turn.cancelled() && turn.skipped());
            chain = state.chain.lock().await;
        }
        let reply = Reply { natural:true, text:"O2 final".into(), ..Default::default() };
        let snapshot = || -> (i64, i64, String) {
            db(&core).unwrap().query_row(
                "SELECT count(*),max(seq),content FROM messages WHERE session_id=? AND visibility='public' AND role='assistant'",
                [&sid], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap()
        };
        let result = chain.complete(&turn, Ok(reply), &Meter::default(), "test", model::Attempt::default()).await;
        let seen = calls.lock().unwrap().clone();
        let methods: Vec<_> = seen.iter().map(|p| p["method"].as_str().unwrap()).collect();
        match case {
            PublicationCase::Published => {
                result.unwrap();
                assert_eq!(methods, ["admit","next","preparePublication","ackPublication","complete"]);
                let step = chain.steps.last().unwrap().clone();
                assert_eq!(step["status"], "replied");
                let published = step["publicSeq"].as_i64().unwrap();
                let before = snapshot();
                assert_eq!(before, (1, published, "O2 final".to_owned()));
                drop(chain);
                let err = handle(&core, "group.step.skip", &target).await.unwrap_err();
                assert_eq!(err.code, -32602);
                assert_eq!(snapshot(), before);
                assert_eq!(state.chain.lock().await.steps.last(), Some(&step));
            }
            PublicationCase::Skipped => {
                result.unwrap();
                assert_eq!(methods, ["admit","next","complete"]);
                assert_eq!(seen[2]["params"]["userSkipped"], true);
                let step = chain.steps.last().unwrap();
                assert_eq!(step["status"], "cancelled");
                assert_eq!(step["reasonCode"], "user_skipped");
                assert!(step["publicSeq"].is_null());
                let count: i64 = db(&core).unwrap().query_row(
                    "SELECT count(*) FROM messages WHERE session_id=? AND visibility='public' AND role='assistant'",
                    [&sid], |r| r.get(0)).unwrap();
                assert_eq!(count, 0);
                drop(chain);
            }
            PublicationCase::SkipCompleteFailed => {
                assert_eq!(methods, ["admit","next","complete"]);
                assert!(result.as_ref().unwrap_err().message.contains("injected_complete_failure"));
                chain.finish_execution(&turn, result, true).await;
                assert_eq!(chain.status, "failed");
                let error = chain.error.as_deref().unwrap();
                assert!(error.contains("injected_complete_failure") && error.contains("revoke_failed"), "{error}");
                let task = ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
                assert_eq!(task["status"], "failed");
                assert_eq!(task["receipt"]["result"]["error"], error);
                drop(chain);
            }
            PublicationCase::AckFailed => {
                let err = result.unwrap_err();
                assert!(err.message.contains("injected_ack_failure"));
                assert_eq!(methods, ["admit","next","preparePublication","ackPublication"]);
                let seq = seen[3]["params"]["publicSeq"].as_i64().unwrap();
                assert_eq!(snapshot(), (1, seq, "O2 final".to_owned()));
                let message = err.message.clone();
                chain.finish_execution(&turn, Err(err), true).await;
                assert_eq!(chain.status, "failed");
                assert_eq!(chain.error.as_deref(), Some(message.as_str()));
                assert!(chain.steps.iter().all(|s| s["status"] != "replied" && s["reasonCode"] != "user_skipped"));
                assert_eq!(snapshot(), (1, seq, "O2 final".to_owned()));
                drop(chain);
            }
        }
        if matches!(case, PublicationCase::Published | PublicationCase::Skipped) { turn.finish(); }
        host.abort();
        let _ = host.await;
        forget(&sid);
    }

    pub(super) fn tracked_chain() -> Chain {
        let mut chain = Chain::default();
        chain.requests.insert(
            "request".into(),
            Request {
                continuations: Vec::new(),
                direct_owner: false,
                board: Default::default(),
                experiment: String::new(),
                claims: HashMap::new(),
                client: Some("task".into()),
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
                had_public_reply: false,
            },
        );
        chain
    }

    #[tokio::test]
    async fn only_committed_workspace_changes_and_deletion_discard_the_parked_epoch() {
        let scratch = crate::native::chat::tests::Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let state = slot(&sid);
        let pause = |chain: &mut Chain, epoch: &str| {
            chain.epoch = epoch.into();
            chain.pauses.insert("step".into(), Pause { lease: json!({}), messages: vec![] });
        };
        let expected = |epoch: &str| json!({
            "kind":"execution.command", "generation":core.generation, "run":"0",
            "action":"discard_group_pause","payload":{"groupId":sid,"chainEpoch":epoch}
        });
        let workspace = json!({"groupId":sid,"workspace":scratch.0});
        let target = json!({"groupId":sid});
        pause(&mut *state.chain.lock().await, "before-move");
        store::handle(&core, "group.setWorkspace", &workspace).await.unwrap().unwrap();
        assert!(state.chain.lock().await.pauses.is_empty());
        assert_eq!(serde_json::from_slice::<Value>(&frames.try_recv().unwrap()).unwrap(), expected("before-move"));

        pause(&mut *state.chain.lock().await, "after-move");
        store::handle(&core, "group.setWorkspace", &workspace).await.unwrap().unwrap();
        db(&core).unwrap().execute_batch(
            "CREATE TRIGGER deny_delete BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT, 'denied'); END;"
        ).unwrap();
        assert!(store::handle(&core, "group.delete", &target).await.unwrap().is_err());
        assert!(slot(&sid).chain.lock().await.pauses.contains_key("step"));
        assert!(frames.try_recv().is_err());

        db(&core).unwrap().execute_batch("DROP TRIGGER deny_delete").unwrap();
        store::handle(&core, "group.delete", &target).await.unwrap().unwrap();
        assert!(state.chain.lock().await.pauses.is_empty());
        assert!(!slots().lock().unwrap().contains_key(&sid));
        assert_eq!(serde_json::from_slice::<Value>(&frames.try_recv().unwrap()).unwrap(), expected("after-move"));
        assert!(frames.try_recv().is_err());
    }

    #[tokio::test]
    async fn closure_keeps_assignee_and_open_items_but_revokes_only_this_send() {
        for (status, reason) in [
            ("completed", "all_passed"),
            ("completed", "round_cap"),
            ("cancelled", "cancelled"),
            ("failed", "failed"),
        ] {
            let fixture = SingleDisplay::new().await;
            let core = &fixture.turn.core;
            let sid = tracked_group(core);
            let mut chain = tracked_chain();
            let mut a = work_turn(core, &sid, "A");
            let tasks = work_call(
                &a,
                "publish",
                json!({"action":"publish","tasks":[
                {"title":"one"},{"title":"two"}
                ]}),
            )
            .unwrap();
            let id = &tasks[0]["id"];
            a.lease["stepId"] = json!("claim");
            work_call(&a, "claim", json!({"action":"claim","id":id})).unwrap();
        assert!(work::snapshot(&a).unwrap().is_some());
            a.finish();
            // Another request is also published by the current owner.
            let mut b = work_turn(core, &sid, "A");
            b.lease["requestId"] = json!("other");
            b.lease["clientSendId"] = Value::Null;
            let other = work_call(&b, "other", publish_input("other")).unwrap();
            b.lease["stepId"] = json!("other-claim");
            assert!(work_call(&b, "wrong", json!({"action":"claim","id":tasks[1]["id"]})).is_err());
            b.finish();
            chain
                .settle(core, &sid, "request", status, reason, true)
                .unwrap();
            let task = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
            assert_eq!(task["status"],status);
            assert_eq!(task["receipt"]["status"], task["status"]);
            assert_eq!(task["stopReason"],reason);
            let get = |id: &Value| {
                work::rpc(core, "group.work.get", &json!({"groupId":sid,"id":id})).unwrap()
            };
            assert_eq!(get(id)["state"],"active");
            assert_eq!(get(id)["runner"],"A");
            assert_eq!(get(id)["executions"][0]["live"],false);
            assert_eq!(get(&tasks[1]["id"])["state"],"open");
            assert_eq!(get(&other[0]["id"])["state"], "open");
            forget(&sid);
            fixture.turn.finish();
        }
    }

    #[tokio::test]
    async fn notice_receipt_distinguishes_mixed_failures_and_retains_reply() {
        for mixed in [false, true] {
            let fixture = SingleDisplay::new().await;
            let core = &fixture.turn.core;
            let sid = tracked_group(core);
            let mut chain = tracked_chain();
            let req = chain.requests.get_mut("request").unwrap();
            req.final_text = Some("sent".into());
            for source in ["job-settled", "reaction"] {
                if source == "reaction" && !mixed { continue; }
                req.failures.insert(source.into(), "HTTP 400".into());
                chain.steps.push(json!({"requestId":"request","stepId":source,
                    "source":source,"status":"failed","error":"HTTP 400"}));
            }
            chain.settle(core, &sid, "request", "failed", "failed", true).unwrap();
            let task = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
            let receipt = &task["receipt"]["result"];
            assert_eq!(receipt["status"], "failed");
            assert_eq!(receipt["finalText"], "sent");
            assert_eq!(receipt["reasonCode"], if mixed { "group_execution_failed" } else { "job_notice_failed" });
            fixture.turn.finish();
            forget(&sid);
        }
    }

    #[tokio::test]
    async fn tool_blocked_is_distinct_from_invalid_publication() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        let mut chain = tracked_chain();
        let reason = model::recovery::BLOCKED;
        chain.requests.get_mut("request").unwrap().failures.insert("s".into(), reason.into());
        let step = json!({"requestId":"request","stepId":"s","status":"failed","reasonCode":reason,
            "source":"reaction","error":"private detail","hadToolError":true});
        chain.steps.push(step.clone());
        ledger::evidence(&*db(core).unwrap(), &sid, Some("task"), "steps", Some("a"), Some(&step)).unwrap();
        chain.settle(core, &sid, "request", "completed", "all_passed", true).unwrap();
        let task = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        assert_eq!(task["receipt"]["result"]["reasonCode"], reason);
        let public = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task","publicOnly":true})).unwrap();
        assert_eq!(public["steps"][0]["reasonCode"], reason);
        assert_eq!(public["steps"][0]["hadToolError"], true);
        assert!(public["steps"][0].get("error").is_none());
        assert!(chain.snapshot(&sid)["steps"][0].get("canRetry").is_none());
        fixture.turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn owner_completion_cannot_mask_a_failed_reply() {
        let fixture = SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let sid = tracked_group(core);
        db(core)
            .unwrap()
            .execute("UPDATE sessions SET owner_member_id='A' WHERE id=?", [&sid])
            .unwrap();
        let mut chain = tracked_chain();
        let a = work_turn(core, &sid, "A");
        let jobs = work_call(&a, "publish", publish_input("review")).unwrap();
        let id = &jobs[0]["id"];
        a.finish();
        let mut b = work_turn(core, &sid, "B");
        b.lease["stepId"] = json!("lost");
        work_call(&b, "claim", json!({"action":"claim","id":id})).unwrap();
        work::abort(&b, "step_failed").unwrap();
        b.finish();
        chain
            .requests
            .get_mut("request")
            .unwrap()
            .failures
            .insert("lost".into(), "invalid_sse".into());
        ledger::evidence(
            &*db(core).unwrap(),
            &sid,
            Some("task"),
            "steps",
            Some("lost"),
            Some(&json!({"stepId":"lost","status":"failed","error":"invalid_sse"})),
        )
        .unwrap();
        assert!(chain.pending_work(core,&sid).unwrap()["pendingWork"]["request"][id.as_str().unwrap()].is_null());
        let back=work_turn(core,&sid,"A");
        work_call(&back,"close",json!({"action":"complete","id":id})).unwrap();
        back.finish();
        chain
            .settle(core, &sid, "request", "completed", "all_passed", true)
            .unwrap();
        let task = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        assert_eq!(task["status"], "failed");
        assert_eq!(task["receipt"]["status"], "failed");
        assert_eq!(task["receipt"]["result"]["error"],"invalid_sse");
        assert_eq!(task["steps"][0]["error"], "invalid_sse");
        assert_eq!(chain.latest_outcome.unwrap().0, "failed");
        fixture.turn.finish();
        forget(&sid);
    }
    #[tokio::test]
    async fn free_trial_claims_are_scoped_and_stale_releases_do_not_steal_work() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        let mut first = fixture.turn.clone();
        first.lease = json!({"requestId":"r"});
        let mut second = first.clone();
        second.run_id = new_id();
        let mut chain = Chain::default();
        chain.requests.insert(
            "r".into(),
            Request {
                continuations: Vec::new(),
                direct_owner: false,
                board: Default::default(),
                experiment: "C".into(),
                claims: HashMap::new(),
                client: None,
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
                had_public_reply: false,
            },
        );
        chain.reserve(&first, "job-a").unwrap();
        assert!(chain.reserve(&second, "job-a").is_err());
        chain.release_failed(&first, "job-a");
        chain.reserve(&second, "job-a").unwrap();
        chain.release_failed(&first, "job-a");
        assert!(chain.reserve(&first, "job-a").is_err());
        first.lease["requestId"] = json!("expired");
        assert!(chain.reserve(&first, "job-b").is_err());
        fixture.turn.finish();
        forget(&first.sid);
    }

    #[test]
    fn mentions_require_a_boundary_choose_longest_and_ignore_unknown_names() {
        let members = ["甲", "甲二", "A@甲"].map(|s| Member {
            id: s.into(),
            name: s.into(),
            revision: "rev".into(),
            template_name: "general".into(),
            overrides_json: None,
            peer_notes: None,
        });
        assert_eq!(
            mentions("@甲二三 ＠甲 @甲二，@A@甲! @甲 @甲二", &members),
            ["甲二", "A@甲", "甲"]
        );
    }

    /// Deterministic stand-in for the group.chain execution host. It answers
    /// `admit`/`next`/`finish` only and records notification frames in exactly
    /// the order this core emits them.
    struct CallerHost {
        notices: Arc<Mutex<Vec<(u64, Value)>>>,
        events: Arc<Mutex<Vec<String>>>,
        stop: Option<tokio::sync::oneshot::Sender<()>>,
        task: tokio::task::JoinHandle<()>,
    }

    impl CallerHost {
        fn start(
            core: &Core,
            mut frames: tokio::sync::mpsc::Receiver<crate::native::output::Frame>,
            admit: bool,
        ) -> Self {
            let core = core.clone();
            let notices = Arc::new(Mutex::new(Vec::new()));
            let events = Arc::new(Mutex::new(Vec::new()));
            let (seen, log) = (notices.clone(), events.clone());
            let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel();
            let task = tokio::spawn(async move {
                let mut sequence = 0u64;
                let mut request = String::new();
                let mut handle_frame = |frame: crate::native::output::Frame| {
                    let bytes: &[u8] = &frame;
                    let frame: Value = serde_json::from_slice(bytes).unwrap();
                    match frame["kind"].as_str().unwrap_or("") {
                        "text" => {
                            let Ok(message) = serde_json::from_str::<Value>(
                                frame["text"].as_str().unwrap_or(""),
                            ) else {
                                return;
                            };
                            let method = message["method"].as_str().unwrap_or("").to_owned();
                            let kind = if method == "agent.event" {
                                message["params"]["type"].as_str().unwrap_or("")
                            } else {
                                message["params"]["kind"].as_str().unwrap_or("")
                            };
                            log.lock().unwrap().push(format!("{method}:{kind}"));
                            if method == "delegation.notice" {
                                seen.lock().unwrap().push((
                                    frame["id"].as_u64().unwrap_or_default(),
                                    message["params"].clone(),
                                ));
                            }
                        }
                        "execution.command" => {
                            let action = frame["action"].as_str().unwrap_or("");
                            let payload = &frame["payload"];
                            let reply = match (action, payload["method"].as_str().unwrap_or("")) {
                                ("group", "admit") => {
                                    request = payload["params"]["requestId"]
                                        .as_str()
                                        .unwrap_or("")
                                        .to_owned();
                                    Some(json!({"kind":"groupReply","id":payload["id"],
                                        "result":{"accepted":admit}}))
                                }
                                ("group", "next") => Some(json!({"kind":"groupReply",
                                    "id":payload["id"],"result":{
                                        "status":"completed","idle":true,"reason":"all_passed",
                                        "rounds":0,"triggerSeq":null,
                                        "settled":[{"requestId":request,"status":"completed",
                                            "reason":"all_passed","latest":true}],
                                        "dispatch":[],"retryable":0}})),
                                ("finish", _) => Some(json!({"kind":"complete"})),
                                _ => None,
                            };
                            if let Some(event) = reply {
                                sequence += 1;
                                core.event(json!({"generation": core.generation,
                                    "run": frame["run"], "sequence": sequence, "event": event}));
                            }
                        }
                        _ => {}
                    }
                };
                loop {
                    tokio::select! {
                        biased;
                        maybe = frames.recv() => {
                            let Some(frame) = maybe else {
                                break;
                            };
                            handle_frame(frame);
                        }
                        _ = &mut stop_rx => {
                            while let Ok(frame) = frames.try_recv() {
                                handle_frame(frame);
                            }
                            break;
                        }
                    }
                }
            });
            Self { notices, events, stop: Some(stop_tx), task }
        }

        async fn stop(mut self) -> (Vec<(u64, Value)>, Vec<String>) {
            if let Some(stop) = self.stop.take() {
                let _ = stop.send(());
            }
            let _ = self.task.await;
            let notices = self.notices.lock().unwrap().clone();
            let events = self.events.lock().unwrap().clone();
            (notices, events)
        }
    }

    async fn grant_caller(core: &Core, sid: &str) -> Value {
        db(core)
            .unwrap()
            .execute(
                "INSERT INTO independent_callers VALUES('solo','外部甲',1,NULL)",
                [],
            )
            .unwrap();
        store::handle(
            core,
            "group.participant.grant",
            &json!({"groupId":sid,"callerId":"solo","read":true,"send":true,"delegate":true}),
        )
        .await
        .unwrap()
        .unwrap()["participantId"]
            .clone()
    }

    fn keys(v: &Value) -> Vec<String> {
        let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }

    #[tokio::test]
    async fn caller_delegation_notice_brackets_the_chain_without_any_body() {
        let scratch = Scratch::new();
        let (core, frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        db(&core)
            .unwrap()
            .execute("UPDATE sessions SET title='夜间开发群' WHERE id=?", [&sid])
            .unwrap();
        let participant = grant_caller(&core, &sid).await;
        // One local desktop peer, one paired phone and one restricted caller.
        for id in [7u64, 8, 9] {
            crate::native::rpc::incoming(
                &core,
                json!({"id": id, "kind": "open", "participant": id == 9}),
            );
        }
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some("phone".into());
        let host = CallerHost::start(&core, frames, true);
        let delegate = json!({"participantId":participant,"groupId":sid,
            "text":"秘密委托正文 SECRET_BODY","clientRequestId":"k1"});
        let first = independent_send(&core, "solo", "delegate", &delegate)
            .await
            .unwrap();
        assert_eq!(first["groupId"], sid);

        // The same clientRequestId replays the receipt without another notice.
        let replay = independent_send(&core, "solo", "delegate", &delegate)
            .await
            .unwrap();
        assert_eq!(replay, first);
        let (notices, events) = host.stop().await;

        assert_eq!(notices.len(), 2);
        assert!(notices.iter().all(|(peer, _)| *peer == 7));
        let started = &notices[0].1;
        let settled = &notices[1].1;
        assert_eq!(started["kind"], "started");
        assert_eq!(settled["kind"], "completed");
        assert_eq!(settled["stopReason"], "all_passed");
        for notice in [started, settled] {
            assert_eq!(notice["groupId"], sid);
            assert_eq!(notice["groupTitle"], "夜间开发群");
            assert_eq!(notice["callerName"], "外部甲");
        }
        assert_eq!(started["requestId"], settled["requestId"]);
        assert_eq!(
            keys(started),
            ["callerName", "groupId", "groupTitle", "kind", "requestId"]
        );
        assert_eq!(
            keys(settled),
            ["callerName", "groupId", "groupTitle", "kind", "requestId", "stopReason"]
        );
        let wire = format!("{started}{settled}");
        assert!(!wire.contains("SECRET_BODY"));
        assert!(!wire.contains("C:\\"));
        assert!(wire.len() < 1024);

        // `started` is emitted after admission and before the synchronous
        // settle that the same `advance` performs.
        let started_at = events
            .iter()
            .position(|event| event == "delegation.notice:started")
            .unwrap();
        let completed_at = events
            .iter()
            .position(|event| event == "delegation.notice:completed")
            .unwrap();
        assert!(started_at < completed_at);
        assert_eq!(events.last().unwrap(), "agent.event:group.chain.completed");

        // Nothing was persisted beyond the caller prompt itself.
        let rows: Vec<String> = db(&core)
            .unwrap()
            .prepare("SELECT content FROM messages WHERE session_id=? ORDER BY seq")
            .unwrap()
            .query_map([&sid], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<String>>>()
            .unwrap();
        assert_eq!(rows, ["request", "秘密委托正文 SECRET_BODY"]);
        for _ in 0..200 {
            if Arc::strong_count(&core.db) == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        drop(core);
    }

    #[tokio::test]
    async fn refused_admission_reports_only_the_terminal_notice() {
        let scratch = Scratch::new();
        let (core, frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let participant = grant_caller(&core, &sid).await;
        crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));
        let host = CallerHost::start(&core, frames, false);
        let delegate = json!({"participantId":participant,"groupId":sid,
            "text":"go","clientRequestId":"k1"});
        let error = independent_send(&core, "solo", "delegate", &delegate)
            .await
            .unwrap_err();
        assert_eq!(error.message, "group_admission_refused");
        let (notices, events) = host.stop().await;
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].1["kind"], "failed");
        assert_eq!(notices[0].1["stopReason"], "failed");
        assert!(events
            .iter()
            .all(|event| event != "delegation.notice:started"));
        drop(core);
    }

    #[tokio::test]
    async fn caller_settle_notice_uses_task_status_and_tolerates_missing_name() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        db(&core)
            .unwrap()
            .execute("UPDATE sessions SET title='结算测试群' WHERE id=?", [&sid])
            .unwrap();
        let participant = grant_caller(&core, &sid).await;
        // A caller row that no longer resolves still yields an empty name.
        db(&core)
            .unwrap()
            .execute("DELETE FROM independent_callers WHERE id='solo'", [])
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('request','@caller','solo','k','fp','send',?1,?2,'task',1,'accepted',1)",
                params![sid, participant.as_str().unwrap()],
            )
            .unwrap();
        crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));
        let mut chain = tracked_chain();
        chain
            .settle(&core, &sid, "request", "cancelled", "cancelled", true)
            .unwrap();
        let frame: Value = serde_json::from_slice(&frames.try_recv().unwrap()).unwrap();
        assert_eq!(frame["kind"], "text");
        assert_eq!(frame["id"], 7);
        let message: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(message["method"], "delegation.notice");
        let params = &message["params"];
        assert_eq!(params["kind"], "cancelled");
        assert_eq!(params["stopReason"], "cancelled");
        assert_eq!(params["groupTitle"], "结算测试群");
        assert_eq!(params["callerName"], "");
        assert_eq!(params["requestId"], "request");
        assert_eq!(params["groupId"], sid);
        // Settle also emits a terminal-channel session.activity update (no completionNotice for cancelled).
        let activity_frame: Value = serde_json::from_slice(&frames.try_recv().unwrap()).unwrap();
        let activity_msg: Value = serde_json::from_str(activity_frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(activity_msg["method"], "agent.event");
        assert_eq!(activity_msg["params"]["type"], "session.activity");
        assert!(activity_msg["params"]["data"].get("completionNotice").is_none());
        assert!(frames.try_recv().is_err());
        drop(core);
    }

    #[tokio::test]
    async fn plain_and_cross_group_settles_never_emit_delegation_notice() {
        for source in [None, Some("parent-group")] {
            let scratch = Scratch::new();
            let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
            let sid = tracked_group(&core);
            if let Some(source) = source {
                db(&core)
                    .unwrap()
                    .execute(
                        "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                         VALUES('request',?1,'M','k','fp','send',?2,'p','task',1,'accepted',1)",
                        params![source, sid],
                    )
                    .unwrap();
            }
            crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));
            let mut chain = tracked_chain();
            chain
                .settle(&core, &sid, "request", "completed", "all_passed", true)
                .unwrap();
            let messages: Vec<Value> = std::iter::from_fn(|| frames.try_recv().ok())
                .map(|frame| {
                    let frame: Value = serde_json::from_slice(&frame).unwrap();
                    serde_json::from_str(frame["text"].as_str().unwrap_or("{}")).unwrap()
                })
                .collect();
            assert!(
                messages
                    .iter()
                    .all(|message| message["method"] != "delegation.notice")
            );
            let non_activity: Vec<&Value> = messages
                .iter()
                .filter(|m| m["params"]["type"] != "session.activity")
                .collect();
            if let Some(source) = source {
                assert_eq!(non_activity.len(), 1);
                assert_eq!(non_activity[0]["method"], "agent.event");
                assert_eq!(non_activity[0]["params"]["type"], "group.settings.changed");
                assert_eq!(non_activity[0]["params"]["groupId"], source);
            } else {
                assert!(non_activity.is_empty());
            }
            // Silent completed round without public reply emits session.activity with no completionNotice.
            let activity = messages
                .iter()
                .find(|m| m["params"]["type"] == "session.activity")
                .unwrap();
            assert!(activity["params"]["data"].get("completionNotice").is_none());
            drop(core);
        }
    }

    #[tokio::test]
    async fn session_activity_settle_distinguishes_caller_preserves_live_busy_and_covers_attachments() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        db(&core)
            .unwrap()
            .execute("UPDATE sessions SET title='通用群' WHERE id=?", [&sid])
            .unwrap();
        crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));

        // 1) Plain group completed with attachment-only public reply (had_public_reply=true, final_text=None, client=None)
        //    while core is STILL busy (multi-request chain) -> busy stays true, delegationRequestId is null, dedupeKey falls back to request id.
        core.set_busy(&sid, true);
        while frames.try_recv().is_ok() {}
        let mut chain = tracked_chain();
        let req = chain.requests.get_mut("request").unwrap();
        req.client = None;
        req.had_public_reply = true;
        chain
            .settle(&core, &sid, "request", "completed", "all_passed", true)
            .unwrap();
        let frame: Value = serde_json::from_slice(&frames.try_recv().unwrap()).unwrap();
        let msg: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(msg["params"]["type"], "session.activity");
        assert_eq!(msg["params"]["data"]["busy"], true);
        assert_eq!(msg["params"]["data"]["needsAttention"], false);
        let notice = &msg["params"]["data"]["completionNotice"];
        assert_eq!(notice["kind"], "group_completed");
        assert_eq!(notice["dedupeKey"], "send:request:completed");
        assert!(notice["delegationRequestId"].is_null());

        // 2) Failed round emits needsAttention=true, attentionKey, group_failed notice, and non-null delegationRequestId ONLY for @caller.
        let participant = grant_caller(&core, &sid).await;
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('req-caller','@caller','solo','k','fp','send',?1,?2,'send-fail',1,'accepted',1)",
                params![sid, participant.as_str().unwrap()],
            )
            .unwrap();
        chain.requests.insert(
            "req-caller".into(),
            Request {
                continuations: Vec::new(),
                direct_owner: false,
                board: Default::default(),
                experiment: String::new(),
                claims: HashMap::new(),
                client: Some("send-fail".into()),
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
                had_public_reply: false,
            },
        );
        chain
            .settle(&core, &sid, "req-caller", "failed", "model_error", true)
            .unwrap();
        let mut got_activity = None;
        while let Ok(raw) = frames.try_recv() {
            let f: Value = serde_json::from_slice(&raw).unwrap();
            let m: Value = serde_json::from_str(f["text"].as_str().unwrap_or("{}")).unwrap();
            if m["params"]["type"] == "session.activity" {
                got_activity = Some(m);
            }
        }
        let failed_act = got_activity.expect("expected failed session.activity");
        assert_eq!(failed_act["params"]["data"]["needsAttention"], true);
        assert_eq!(failed_act["params"]["data"]["attentionKey"], "send-fail");
        assert_eq!(failed_act["params"]["data"]["completionNotice"]["kind"], "group_failed");
        assert_eq!(failed_act["params"]["data"]["completionNotice"]["dedupeKey"], "send:send-fail:failed");
        assert_eq!(failed_act["params"]["data"]["completionNotice"]["delegationRequestId"], "req-caller");

        // 3) Child session (parent_session_id IS NOT NULL) never emits session.activity.
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO sessions(id,kind,parent_session_id,created_at,updated_at) VALUES('child-sub','group',?1,1,1)",
                [&sid],
            )
            .unwrap();
        core.set_busy("child-sub", true);
        assert!(frames.try_recv().is_err());
        drop(core);
    }

    #[tokio::test]
    async fn work_completion_and_all_three_public_message_paths_emit_session_activity() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        db(&core)
            .unwrap()
            .execute("UPDATE sessions SET title='任务实测群' WHERE id=?", [&sid])
            .unwrap();
        crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));

        let drain_activities = |rx: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>| {
            let mut out = Vec::new();
            while let Ok(raw) = rx.try_recv() {
                let f: Value = serde_json::from_slice(&raw).unwrap();
                if f["kind"] == "text"
                    && let Ok(m) = serde_json::from_str::<Value>(f["text"].as_str().unwrap_or(""))
                    && m["method"] == "agent.event"
                    && m["params"]["type"] == "session.activity"
                {
                    out.push(m["params"]["data"].clone());
                }
            }
            out
        };

        // Public message path 1: ledger::accept
        let user_seq = ledger::accept(
            &core,
            &sid,
            Some("用户提问"),
            &[],
            false,
            None,
            ledger::Target::Group,
        )
        .unwrap()
        .unwrap();
        let acts1 = drain_activities(&mut frames);
        assert!(acts1.iter().any(|d| d["latestPublicSeq"] == user_seq));

        // Public message path 2: ledger::store_reply (via ledger::assistant)
        let mut turn = work_turn(&core, &sid, "A");
        let _ = drain_activities(&mut frames);
        let reply = ledger::assistant(
            &turn,
            &Reply {
                text: "公开答复".into(),
                ..Default::default()
            },
            false,
            &[],
        )
        .unwrap();
        let reply_seq = reply["seq"].as_i64().unwrap();
        let acts2 = drain_activities(&mut frames);
        assert!(acts2.iter().any(|d| d["latestPublicSeq"] == reply_seq));

        // Public message path 3: work::notify public message (claim_note)
        work::notify(
            &core,
            &sid,
            Some("A"),
            None,
            vec![json!({"visibility": "public", "seq": 777, "content": "认领附言"})],
        );
        let acts3 = drain_activities(&mut frames);
        assert!(acts3.iter().any(|d| d["latestPublicSeq"] == 777));

        // Formal work completion (non-@caller) -> emits work_completed with delegationRequestId=null
        turn.lease["requestId"] = json!("plain-req");
        let tasks = work_call(
            &turn,
            "pub-plain",
            json!({"action":"publish","tasks":[{"title":"正式工单A"},{"title":"自动工单B"}]}),
        )
        .unwrap();
        let w1 = tasks[0]["id"].as_str().unwrap().to_owned();
        let w2 = tasks[1]["id"].as_str().unwrap().to_owned();
        let _ = drain_activities(&mut frames);

        work_call(&turn, "done-w1", json!({"action":"complete","id":w1})).unwrap();
        let done_acts = drain_activities(&mut frames);
        let notice = done_acts
            .iter()
            .find_map(|d| d.get("completionNotice"))
            .expect("expected work_completed notice");
        assert_eq!(notice["kind"], "work_completed");
        assert_eq!(notice["groupId"], sid);
        assert_eq!(notice["groupTitle"], "任务实测群");
        assert_eq!(notice["workId"], w1);
        assert_eq!(notice["workTitle"], "正式工单A");
        assert_eq!(notice["dedupeKey"], format!("work:{w1}:done"));
        assert!(notice["delegationRequestId"].is_null());

        // Idempotent replay of the exact same complete call -> zero duplicate work_completed notice
        work_call(&turn, "done-w1", json!({"action":"complete","id":w1})).unwrap();
        let replay_acts = drain_activities(&mut frames);
        assert!(replay_acts.iter().all(|d| d.get("completionNotice").is_none()));

        // automatic_work row -> skipped (zero work_completed notice)
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO automatic_work(ticket,sid,request_id,member,work,execution) VALUES('auto:1',?1,'plain-req','A',?2,'exec-1')",
                params![sid, w2],
            )
            .unwrap();
        work_call(&turn, "done-w2", json!({"action":"complete","id":w2})).unwrap();
        let auto_acts = drain_activities(&mut frames);
        assert!(auto_acts.iter().all(|d| d.get("completionNotice").is_none()));

        // @caller delegation work -> populates delegationRequestId so Desktop Shell dedups against L1
        let participant = grant_caller(&core, &sid).await;
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('caller-work-req','@caller','solo','k-w','fp-w','send',?1,?2,'send-w',1,'accepted',1)",
                params![sid, participant.as_str().unwrap()],
            )
            .unwrap();
        turn.lease["requestId"] = json!("caller-work-req");
        let caller_tasks = work_call(
            &turn,
            "pub-caller",
            json!({"action":"publish","tasks":[{"title":"委托工单C"}]}),
        )
        .unwrap();
        let w3 = caller_tasks[0]["id"].as_str().unwrap().to_owned();
        let _ = drain_activities(&mut frames);
        work_call(&turn, "done-w3", json!({"action":"complete","id":w3})).unwrap();
        let caller_acts = drain_activities(&mut frames);
        let caller_notice = caller_acts
            .iter()
            .find_map(|d| d.get("completionNotice"))
            .expect("expected caller work_completed notice");
        assert_eq!(caller_notice["workId"], w3);
        assert_eq!(caller_notice["delegationRequestId"], "caller-work-req");

        turn.finish();
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn ordinary_group_send_never_emits_delegation_notice() {
        let scratch = Scratch::new();
        let (core, frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        crate::native::rpc::incoming(&core, json!({"id": 7, "kind": "open"}));
        let host = CallerHost::start(&core, frames, true);
        let response = handle(
            &core,
            "group.send",
            &json!({"groupId":sid,"text":"普通用户消息","clientSendId":"send-1"}),
        )
        .await
        .unwrap();
        assert_eq!(response["status"], "started");
        let (notices, events) = host.stop().await;
        assert!(notices.is_empty());
        assert!(events.iter().any(|event| event == "agent.event:user.message"));
        assert!(
            events
                .iter()
                .all(|event| !event.starts_with("delegation.notice"))
        );
        drop(core);
    }

    fn step_turn(core: &Core, sid: &str, member: &str, step: &str, attempt: &str) -> Turn {
        let revision = roster(&db(core).unwrap(), sid)
            .unwrap()
            .into_iter()
            .find(|m| m.id == member)
            .unwrap()
            .revision;
        Turn::begin(
            core,
            sid,
            json!({
                "memberId": member, "clientSendId": "task", "requestId": "request",
                "stepId": step, "attemptId": attempt, "configRevision": revision,
                "mode": "reaction", "source": "reaction"
            }),
        )
        .unwrap()
    }

    fn drain_frames(
        frames: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>,
    ) -> Vec<(u64, Value)> {
        let mut out = Vec::new();
        while let Ok(raw) = frames.try_recv() {
            let frame: Value = serde_json::from_slice(&raw).unwrap();
            let id = frame["id"].as_u64().unwrap_or(0);
            if let Ok(message) = serde_json::from_str::<Value>(frame["text"].as_str().unwrap_or("")) {
                out.push((id, message));
            }
        }
        out
    }

    #[test]
    fn public_correction_reason_whitelists_model_prompts_and_never_leaks() {
        for raw in [
            "missing_group_route",
            "missing_group_react",
            "members 必须为成员显示名数组",
            "成员名「秘密成员」不在名单中",
            "成员名必须是字符串",
            "请单独使用本轮发言工具提交有效答复",
            "请先用 group_work 处理当前工作",
            "pass 必须是布尔值",
            "message 必须是字符串",
            "请单独调用一次 group_route",
            "请以 group_react 收尾。",
            "请用 group_react 处理当前工作。",
            "请用 group_route 提交本轮结果。",
            "protocol_corrections_exhausted: missing_group_route",
            "请说明实际结果或无法继续的原因。",
            "请修正 group_react 参数。pass 必须是布尔值",
            "请用可用工具继续或用 group_react 说明限制。",
            "本轮已认领，不能再发布。",
            "仅群主可安排续做",
            "请引用原工作编号",
            "工作已变化，请查看最新工作列表",
            "续做只能安排给原负责人",
            "attachment_ids 必须为数组",
            "附件标识必须是字符串",
            "附件必须来自当前成员的生成结果",
            work::dispatch::MIXED,
            work::dispatch::BLOCKED,
            work::dispatch::ONE_CLAIM,
            work::dispatch::SEPARATE_CLAIM,
        ] {
            let reason = public_correction_reason(raw);
            assert_ne!(reason, CORRECTION_FALLBACK, "{raw}");
            assert!(!reason.contains("秘密成员"), "{raw}");
            assert!(!reason.contains(raw), "{raw}");
        }
        // Unknown or private text always collapses to the fixed fallback.
        for raw in [
            "",
            "内部提示词 SECRET_ROSTER 成员甲、乙",
            "gateway HTTP 500 token=SECRET",
            "成员表：甲、乙、丙",
        ] {
            assert_eq!(public_correction_reason(raw), CORRECTION_FALLBACK, "{raw}");
        }
    }

    #[tokio::test]
    async fn model_control_errors_are_all_sanitized() {
        let fixture = SingleDisplay::new().await;
        let turn = &fixture.turn;
        let members = vec![Member {
            id: "A".into(),
            name: "甲".into(),
            revision: "r".into(),
            template_name: "general".into(),
            overrides_json: None,
            peer_notes: None,
        }];
        for (input, expected) in [
            (json!({"pass":"yes","message":"m"}), "pass 必须是布尔值"),
            (json!({"pass":false,"message":1}), "message 必须是字符串"),
            (json!({"pass":false,"message":"m","members":"甲"}), "members 必须为成员显示名数组"),
            (json!({"pass":false,"message":"m","members":["秘密成员"]}), "成员名「秘密成员」不在名单中"),
        ] {
            let call = json!({"name":"group_route","input":input});
            let err = match model::control(&call, true, &members, "A", turn) {
                Err(err) => err,
                Ok(_) => panic!("{expected} expected"),
            };
            assert_eq!(err, expected);
            let reason = public_correction_reason(&err);
            assert_ne!(reason, CORRECTION_FALLBACK, "{err}");
            assert!(!reason.contains("秘密成员"));
        }
        fixture.turn.finish();
    }

    #[test]
    fn public_tool_name_rejects_paths_arguments_and_control_characters() {
        for valid in ["_tool.1:read-only", "run_command", &"a".repeat(96)] {
            assert_eq!(public_tool_name(valid), valid);
        }
        for raw in ["", "0read", "read file", "read\nfile", "read\0file", "工具",
                    "read/path", r"C:\secret", "read(x)", &"a".repeat(97)] {
            assert_eq!(public_tool_name(raw), "工具调用");
        }
    }

    fn progress_frames(
        frames: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>,
    ) -> Vec<Value> {
        drain_frames(frames).into_iter()
            .filter(|(_, msg)| msg["params"]["type"] == "group.step.progress")
            .map(|(_, msg)| msg["params"]["data"].clone())
            .collect()
    }

    #[tokio::test]
    async fn concurrent_tool_changes_each_broadcast_their_own_snapshot() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        crate::native::rpc::incoming(&core, json!({"id":7,"kind":"open"}));
        let mut turn = step_turn(&core, &sid, "B", "step-b", "att-b");
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let run = |name| {
                barrier.wait();
                let guard = turn.begin_step_tool(name);
                barrier.wait();
                guard.complete();
            };
            scope.spawn(move || run("read_file"));
            scope.spawn(move || run("list_dir"));
        });
        // Delivery order may differ. The snapshots themselves must never coalesce.
        let mut events = progress_frames(&mut frames);
        events.sort_by_key(|data| data["progressSeq"].as_u64().unwrap());
        assert_eq!(events.len(), 4);
        for (i, data) in events.iter().enumerate() {
            assert_eq!(data["progressSeq"], i + 1);
            assert_eq!(data["toolCallsCompleted"], [0, 0, 1, 2][i]);
        }
        let name = |i: usize| events[i]["activeTool"].as_str().unwrap();
        let mut names = [name(0), name(1)];
        names.sort_unstable();
        assert_eq!(names, ["list_dir", "read_file"]);
        assert!(names.contains(&name(2)));
        assert!(events[3]["activeTool"].is_null());
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn chain_cancel_clears_parallel_tools_before_any_guard_returns() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        crate::native::rpc::incoming(&core, json!({"id":7,"kind":"open"}));
        let state = slot(&sid);
        state.chain.lock().await.start(&core, &sid, false).unwrap();
        let mut a = step_turn(&core, &sid, "A", "step-a", "att-a");
        let mut b = step_turn(&core, &sid, "B", "step-b", "att-b");
        a.running = RunningStep::register(&core, &sid, &a).unwrap();
        b.running = RunningStep::register(&core, &sid, &b).unwrap();
        let first = a.begin_step_tool("read_file");
        let second = a.begin_step_tool("list_dir");
        let third = b.begin_step_tool("run_command");
        drain_frames(&mut frames);
        let host = async {
            while let Some(raw) = frames.recv().await {
                let frame: Value = serde_json::from_slice(&raw).unwrap();
                if frame["action"] != "group" { continue; }
                let payload = &frame["payload"];
                assert_eq!(payload["method"], "cancel");
                core.event(json!({"generation":core.generation,"run":frame["run"],"sequence":1,
                    "event":{"kind":"groupReply","id":payload["id"],
                        "result":{"cancelled":true,"reactionChainStopped":true}}}));
                break;
            }
        };
        let (response, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(cancel(&core, &sid, None), host)
        }).await.unwrap();
        assert_eq!(response.unwrap()["reactionChainStopped"], true);
        assert!(a.cancelled() && b.cancelled());
        let updates = progress_frames(&mut frames);
        assert_eq!(updates.len(), 2);
        let check = || {
            let steps = running_step_values(&sid, None, true);
            assert_eq!(steps.len(), 2);
            for data in steps.iter().chain(&updates) {
                assert_eq!(data["progressSeq"], if data["memberId"] == "A" { 3 } else { 2 });
                assert_eq!(data["toolCallsCompleted"], 0);
                assert!(data["activeTool"].is_null() && data["phase"].is_null());
            }
        };
        check();
        first.complete();
        drop(second);
        third.complete();
        a.begin_step_tool("late").complete();
        b.step_phase("sending", "正在等待外部模型回复…");
        check();
        assert!(progress_frames(&mut frames).is_empty());
        a.finish();
        b.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn overlapping_tools_keep_the_latest_call_and_cancel_without_counting() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut turn = step_turn(&core, &sid, "B", "step-b", "att-b");
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        let step = turn.running.as_ref().unwrap();
        let initial = step.progress(true);
        assert_eq!(initial["progressSeq"], 0);
        assert_eq!(initial["lastActivityAt"], initial["startedAt"]);
        assert!(initial["phase"].is_null());
        let first = turn.begin_step_tool("read_file");
        let second = turn.begin_step_tool("list_dir");
        let third = turn.begin_step_tool("read_file");
        first.complete();
        assert_eq!(step.progress(true)["activeTool"], "read_file");
        drop(third);
        assert_eq!(step.progress(true)["activeTool"], "list_dir");
        second.complete();
        let private = turn.begin_step_tool("read/secret");
        let during = running_step_values(&sid, Some("task"), false);
        assert_eq!(during[0]["progressSeq"], 7);
        assert_eq!(during[0]["phase"], "tool");
        assert_eq!(during[0]["phaseLabel"], "正在执行工具");
        assert_eq!(during[0]["activeTool"], "工具调用");
        assert_eq!(during[0]["canSkip"], false);
        assert!(!during[0].to_string().contains("secret"));
        step.mark_skipped(&core);
        drop(private);
        let end = step.progress(true);
        assert_eq!(end["progressSeq"], 8);
        assert_eq!(end["toolCallsCompleted"], 2);
        assert!(end["activeTool"].is_null() && end["phase"].is_null() && end["phaseLabel"].is_null());
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn live_step_progress_broadcasts_counts_and_hides_skip_from_mobile() {
        let scratch = Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        for id in [7u64, 8] {
            crate::native::rpc::incoming(&core, json!({"id": id, "kind": "open"}));
        }
        let phone = core.mobile.grant_test_session(&scratch.0);
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some(phone);
        let mut turn = step_turn(&core, &sid, "B", "step-b", "att-b");
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        turn.step_progress();
        turn.step_request();
        turn.step_request();
        turn.step_correction("members 必须为成员显示名数组");
        turn.step_correction("成员名「秘密成员」不在名单中");

        let live = running_step_values(&sid, Some("task"), true);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0]["stepId"], "step-b");
        assert_eq!(live[0]["attemptId"], "att-b");
        assert_eq!(live[0]["memberId"], "B");
        assert_eq!(live[0]["memberName"], "B");
        assert_eq!(live[0]["correctionsUsed"], 2);
        assert_eq!(live[0]["gatewayAttempts"], 2);
        assert_eq!(live[0]["progressSeq"], 4);
        assert_eq!(live[0]["toolCallsCompleted"], 0);
        assert_eq!(
            live[0]["lastCorrectionReason"],
            "群主路由指定的成员名不在本群名单中"
        );
        assert_eq!(live[0]["canSkip"], true);
        assert!(live[0]["elapsedMs"].as_i64().unwrap() >= 0);
        assert!(live[0]["startedAt"].as_i64().unwrap() > 0);
        assert!(running_step_values(&sid, Some("other"), true).is_empty());

        let chain = handle(&core, "group.chain", &json!({"groupId": sid}))
            .await
            .unwrap();
        assert_eq!(chain["runningSteps"][0]["correctionsUsed"], 2);
        assert_eq!(chain["runningSteps"][0]["progressSeq"], 4);
        assert_eq!(chain["runningSteps"][0]["canSkip"], true);
        assert_eq!(chain["runningMemberIds"][0], "B");
        let task = ledger::task(&core, &json!({"groupId": sid, "clientSendId": "task"})).unwrap();
        assert_eq!(task["runningSteps"][0]["stepId"], "step-b");
        assert_eq!(task["runningSteps"][0]["memberName"], "B");
        assert_eq!(task["runningSteps"][0]["progressSeq"], 4);
        let other = ledger::task(&core, &json!({"groupId": sid, "clientSendId": "other"})).unwrap();
        assert!(other["runningSteps"].as_array().unwrap().is_empty());

        let mut desktop_events = 0;
        let mut mobile_events = 0;
        let mut desktop_corrections = Vec::new();
        let mut desktop_attempts = Vec::new();
        for (peer, message) in drain_frames(&mut frames) {
            if message["method"] != "agent.event"
                || message["params"]["type"] != "group.step.progress"
            {
                continue;
            }
            let data = &message["params"]["data"];
            assert_eq!(data["memberId"], "B");
            assert_eq!(data["memberName"], "B");
            assert!(data.get("finalText").is_none() && data.get("error").is_none());
            if peer == 8 {
                assert_eq!(data["canSkip"], false);
                mobile_events += 1;
            } else {
                assert_eq!(data["canSkip"], true);
                desktop_events += 1;
                desktop_corrections.push(data["correctionsUsed"].as_i64().unwrap());
                desktop_attempts.push(data["gatewayAttempts"].as_i64().unwrap());
            }
        }
        assert!(desktop_events >= 5);
        assert!(mobile_events >= 5);
        assert_eq!(desktop_corrections.first(), Some(&0));
        assert!(desktop_corrections.contains(&1) && desktop_corrections.contains(&2));
        assert_eq!(desktop_corrections.iter().max(), Some(&2));
        assert_eq!(desktop_attempts.iter().max(), Some(&2));
        turn.finish();
        assert!(running_steps(&sid).is_empty());
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn skip_rpc_validates_marks_active_steps_and_is_idempotent() {
        let scratch = Scratch::new();
        let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        for bad in [
            json!({"groupId": sid}),
            json!({"groupId": sid, "attemptId": "att-b"}),
            json!({"groupId": sid, "stepId": "", "attemptId": "att-b"}),
            json!({"groupId": sid, "stepId": 7}),
            json!({"groupId": sid, "memberId": 7}),
        ] {
            let err = handle(&core, "group.step.skip", &bad).await.unwrap_err();
            assert_eq!(err.code, -32602, "{bad}");
        }
        let mut turn_b = step_turn(&core, &sid, "B", "step-b", "att-b");
        turn_b.running = RunningStep::register(&core, &sid, &turn_b).unwrap();
        let mut turn_a = step_turn(&core, &sid, "A", "step-a", "att-a");
        turn_a.running = RunningStep::register(&core, &sid, &turn_a).unwrap();

        // Stale attempt and conflicting identifiers are refused.
        let stale = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-b", "attemptId": "old"}),
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, -32602);
        assert!(stale.message.contains("刷新"));
        let conflict = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-b", "memberId": "A"}),
        )
        .await
        .unwrap_err();
        assert_eq!(conflict.code, -32602);
        assert!(conflict.message.contains("不同"));
        let conflict2 = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "missing", "memberId": "A"}),
        )
        .await
        .unwrap_err();
        assert_eq!(conflict2.code, -32602);
        assert!(conflict2.message.contains("不同"));
        assert!(!turn_b.cancelled() && !turn_a.cancelled());

        // A paused step points the caller to group.step.end instead.
        {
            let state = slot(&sid);
            let mut chain = state.chain.lock().await;
            chain.pauses.insert(
                "step-paused".into(),
                Pause {
                    lease: json!({"memberId":"C","stepId":"step-paused","attemptId":"att-p"}),
                    messages: vec![],
                },
            );
        }
        let paused = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-paused", "attemptId": "att-p"}),
        )
        .await
        .unwrap_err();
        assert_eq!(paused.code, -32602);
        assert!(paused.message.contains("group.step.end"), "{}", paused.message);
        let paused_member = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "memberId": "C"}),
        )
        .await
        .unwrap_err();
        assert!(paused_member.message.contains("group.step.end"));

        // Skipping marks the step and cancels its single-step watch only.
        let skipped = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-b", "attemptId": "att-b"}),
        )
        .await
        .unwrap();
        assert_eq!(skipped["ok"], true);
        assert_eq!(skipped["skipped"], true);
        assert_eq!(skipped["stepId"], "step-b");
        assert_eq!(skipped["attemptId"], "att-b");
        assert_eq!(skipped["memberId"], "B");
        assert!(turn_b.cancelled());
        assert!(!turn_a.cancelled(), "other members must keep running");
        // Repeating the call is idempotent, by step or by member.
        let again = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-b"}),
        )
        .await
        .unwrap();
        assert_eq!(again["ok"], true);
        assert_eq!(again["alreadySkipped"], true);
        assert!(again.get("skipped").is_none());
        let again_member = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "memberId": "B"}),
        )
        .await
        .unwrap();
        assert_eq!(again_member["alreadySkipped"], true);
        assert_eq!(again_member["memberId"], "B");
        // Skip by member id alone.
        let by_member = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "memberId": "A"}),
        )
        .await
        .unwrap();
        assert_eq!(by_member["skipped"], true);
        assert_eq!(by_member["stepId"], "step-a");
        assert!(turn_a.cancelled());

        // The chain lock is already released when the call returns.
        assert!(slot(&sid).chain.try_lock().is_ok());

        // A completed step is never mutated; a recorded user skip stays idempotent.
        {
            let state = slot(&sid);
            let mut chain = state.chain.lock().await;
            chain.steps.push(json!({"stepId":"step-done","attemptId":"att-done","memberId":"A","status":"replied"}));
            chain.steps.push(json!({"stepId":"step-old","attemptId":"att-old","memberId":"B","status":"cancelled","reasonCode":"user_skipped"}));
        }
        let done = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-done", "attemptId": "att-done"}),
        )
        .await
        .unwrap_err();
        assert_eq!(done.code, -32602);
        assert!(done.message.contains("已完成"));
        {
            let state = slot(&sid);
            let chain = state.chain.lock().await;
            let step = chain.steps.iter().find(|s| s["stepId"] == "step-done").unwrap();
            assert!(step.get("reasonCode").is_none());
            assert_eq!(step["status"], "replied");
        }
        let old = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-old", "attemptId": "att-old"}),
        )
        .await
        .unwrap();
        assert_eq!(old["alreadySkipped"], true);
        assert_eq!(old["stepId"], "step-old");
        let old_stale = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-old", "attemptId": "wrong"}),
        )
        .await
        .unwrap_err();
        assert_eq!(old_stale.code, -32602);
        let missing_step = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "nope"}),
        )
        .await
        .unwrap_err();
        assert!(missing_step.message.contains("找不到"));
        let missing_member = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "memberId": "nope"}),
        )
        .await
        .unwrap_err();
        assert!(missing_member.message.contains("没有运行中"));

        // Archived groups reject skipping like every other write.
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO session_archives(session_id,archived_at,archived_by_kind) VALUES(?1,1,'user')",
                [&sid],
            )
            .unwrap();
        let archived = handle(
            &core,
            "group.step.skip",
            &json!({"groupId": sid, "stepId": "step-b"}),
        )
        .await
        .unwrap_err();
        assert!(archived.message.contains("归档"), "{}", archived.message);
        turn_b.finish();
        turn_a.finish();
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn skip_release_returns_only_unreported_exclusive_work_and_cleans_jobs() {
        let scratch = Scratch::new();
        let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let tasks = work_call(
            &owner,
            "publish",
            json!({"action":"publish","tasks":[{"title":"one"},{"title":"two"}]}),
        )
        .unwrap();
        owner.finish();
        let work_one = tasks[0]["id"].as_str().unwrap().to_owned();
        let work_two = tasks[1]["id"].as_str().unwrap().to_owned();

        let b = step_turn(&core, &sid, "B", "step-b", "att-b");
        work_call(&b, "claim-one", json!({"action":"claim","id":work_one})).unwrap();
        // Background job listeners of other members and requests stay alive.
        let mut chain = tracked_chain();
        let (job_b, rx_b) = BackgroundJobHandle::fixture(&b,"request","B","job-b");
        let (job_a, _rx_a) = BackgroundJobHandle::fixture(&b,"other","A","job-a");
        chain.job_stops.insert("job-b".into(), job_b);
        chain.job_stops.insert("job-a".into(), job_a);
        let ready = chain.job_ready.entry("request".into()).or_default();
        ready.insert("B".into(), vec![]);
        ready.insert("A".into(), vec![]);
        chain.release_jobs("request", "B");
        assert_eq!(*rx_b.borrow(), JobStop::Cancel);
        assert!(!chain.job_stops.contains_key("job-b"));
        assert!(chain.job_stops.contains_key("job-a"));
        assert!(!chain.job_ready.get("request").unwrap().contains_key("B"));
        assert!(chain.job_ready.get("request").unwrap().contains_key("A"));

        assert!(work::skip_release(&b).unwrap().is_none());
        {
            let conn = db(&core).unwrap();
            let row: (String, Option<String>, Option<String>) = conn
                .query_row(
                    "SELECT state,runner,execution FROM group_work WHERE id=?",
                    [&work_one],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(row, ("open".into(), None, None));
            let ended: String = conn
                .query_row(
                    "SELECT ended FROM work_grants WHERE work=? ORDER BY started_at DESC LIMIT 1",
                    [&work_one],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(ended, "step_skipped");
            let released: i64 = conn
                .query_row(
                    "SELECT count(*) FROM messages WHERE session_id=? AND visibility='work-event'\n                     AND json_extract(content,'$.workId')=? AND json_extract(content,'$.action')='release'",
                    params![sid, work_one],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(released, 1);
        }
        b.finish();

        // Automatic work is cancelled with the skip reason and projects the public summary.
        let b2 = step_turn(&core, &sid, "B", "step-b2", "att-b2");
        work_call(&b2, "claim-two", json!({"action":"claim","id":work_two})).unwrap();
        let execution: String = db(&core)
            .unwrap()
            .query_row("SELECT execution FROM group_work WHERE id=?", [&work_two], |r| r.get(0))
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO automatic_work(sid,request_id,member,work,execution,ticket) VALUES(?1,'request','B',?2,?3,'direct:t')",
                params![sid, work_two, execution],
            )
            .unwrap();
        assert!(work::skip_release(&b2).unwrap().is_none());
        {
            let conn = db(&core).unwrap();
            let (state, reason): (String, Option<String>) = conn
                .query_row(
                    "SELECT state,reason FROM group_work WHERE id=?",
                    [&work_two],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(state, "cancelled");
            assert_eq!(reason.as_deref(), Some("step_skipped"));
            conn.execute(
                "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES('we-skip',?1,'assistant',?2,1,'B','work-event')",
                params![sid, json!({"workId": work_two}).to_string()],
            )
            .unwrap();
            let projected: String = conn
                .query_row(
                    &format!("{WORK_PROJECTION} AND json_extract(m.content,'$.workId')=?2"),
                    params![sid, work_two],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(projected.contains("成员当前步已由用户跳过"), "{projected}");
        }
        b2.finish();

        // Work with a delivered report or a started tool audit is never reopened.
        let owner2 = work_turn(&core, &sid, "A");
        let more = work_call(
            &owner2,
            "publish-more",
            json!({"action":"publish","tasks":[{"title":"three"},{"title":"four"}]}),
        )
        .unwrap();
        owner2.finish();
        let work_three = more[0]["id"].as_str().unwrap().to_owned();
        let work_four = more[1]["id"].as_str().unwrap().to_owned();

        let b3 = step_turn(&core, &sid, "B", "step-b3", "att-b3");
        work_call(&b3, "claim-three", json!({"action":"claim","id":work_three})).unwrap();
        let exec_three: String = db(&core)
            .unwrap()
            .query_row("SELECT execution FROM group_work WHERE id=?", [&work_three], |r| r.get(0))
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO work_reports(execution,seq) VALUES(?1,1)",
                [&exec_three],
            )
            .unwrap();
        assert!(work::skip_release(&b3).unwrap().is_none());
        {
            let conn = db(&core).unwrap();
            let (state, runner): (String, Option<String>) = conn
                .query_row(
                    "SELECT state,runner FROM group_work WHERE id=?",
                    [&work_three],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .unwrap();
            assert_eq!(state, "active");
            assert_eq!(runner.as_deref(), Some("B"));
            let live: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM work_grants WHERE execution=? AND live=1)",
                    [&exec_three],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(!live);
        }
        b3.finish();

        let a4 = step_turn(&core, &sid, "A", "step-a4", "att-a4");
        work_call(&a4, "claim-four", json!({"action":"claim","id":work_four})).unwrap();
        let exec_four: String = db(&core)
            .unwrap()
            .query_row("SELECT execution FROM group_work WHERE id=?", [&work_four], |r| r.get(0))
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at) VALUES(?1,'A','r','c','read_file',?2,?3,'p','started',1)",
                params![sid, work_four, exec_four],
            )
            .unwrap();
        assert!(work::skip_release(&a4).unwrap().is_none());
        {
            let conn = db(&core).unwrap();
            let state: String = conn
                .query_row("SELECT state FROM group_work WHERE id=?", [&work_four], |r| r.get(0))
                .unwrap();
            assert_eq!(state, "active");
        }
        a4.finish();
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn unknown_result_audit_keeps_work_active_on_skip() {
        let scratch = Scratch::new();
        let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let tasks = work_call(
            &owner,
            "publish-unknown",
            json!({"action":"publish","tasks":[{"title":"unknown-result"}]}),
        )
        .unwrap();
        owner.finish();
        let work = tasks[0]["id"].as_str().unwrap().to_owned();
        let b = step_turn(&core, &sid, "B", "step-b-unknown", "att-b-unknown");
        work_call(&b, "claim-unknown", json!({"action":"claim","id":work})).unwrap();
        let execution: String = db(&core)
            .unwrap()
            .query_row("SELECT execution FROM group_work WHERE id=?", [&work], |r| r.get(0))
            .unwrap();
        db(&core)
            .unwrap()
            .execute(
                "INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at) VALUES(?1,'B','r','c','run_command',?2,?3,'p','unknown',1)",
                params![sid, work, execution],
            )
            .unwrap();
        assert!(work::skip_release(&b).unwrap().is_none());
        let conn = db(&core).unwrap();
        let state: String = conn
            .query_row("SELECT state FROM group_work WHERE id=?", [&work], |r| r.get(0))
            .unwrap();
        assert_eq!(state, "active");
        drop(conn);
        b.finish();
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn skip_recovery_rechecks_reports_and_unresolved_audits() {
        for protection in ["report", "started", "unknown"] {
            let scratch = Scratch::new();
            let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
            let sid = tracked_group(&core);
            let owner = work_turn(&core, &sid, "A");
            let task = work_call(&owner, "publish", publish_input("protected")).unwrap();
            owner.finish();
            let work = task[0]["id"].as_str().unwrap();
            let turn = step_turn(&core, &sid, "B", "step", "attempt");
            let job = work_call(&turn, "claim", json!({"action":"claim","id":work})).unwrap();
            let exec = job["executionId"].as_str().unwrap();
            db(&core).unwrap().execute_batch(
                "CREATE TRIGGER abort_skip BEFORE UPDATE ON work_grants BEGIN SELECT RAISE(ABORT,'skip_failed'); END;"
            ).unwrap();
            assert!(work::skip_release(&turn).unwrap().unwrap().message.contains("skip_failed"));
            turn.finish();
            {
                let c = db(&core).unwrap();
                c.execute_batch("DROP TRIGGER abort_skip").unwrap();
                if protection == "report" {
                    c.execute("INSERT INTO work_reports(execution,seq) VALUES(?,1)", [exec]).unwrap();
                } else {
                    c.execute("INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
                        VALUES(?,'B','r','c','read_file',?,?,'p',?,1)", params![sid, work, exec, protection]).unwrap();
                }
            }
            let result = work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
            assert_eq!(result["work"][0]["state"], "active", "{protection}");
            assert_eq!(result["work"][0]["executionId"], exec);
            let live: bool = db(&core).unwrap().query_row("SELECT live FROM work_grants WHERE execution=?", [exec], |r| r.get(0)).unwrap();
            assert!(!live);
            forget(&sid);
        }
    }

    fn leave_pending_cleanup(scratch: &Scratch, keep_fault: bool, skipped: bool) -> (String, String, String) {
        leave_faulted_assignment(scratch, keep_fault, skipped, "B", false)
    }

    fn leave_faulted_assignment(scratch: &Scratch, keep_fault: bool, skipped: bool, member: &str, unknown: bool)
        -> (String, String, String)
    {
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let task = work_call(&owner, "publish", publish_input("restart cleanup")).unwrap();
        owner.finish();
        let id = task[0]["id"].as_str().unwrap().to_owned();
        let turn = step_turn(&core, &sid, member, "old", "attempt");
        let job = work_call(&turn, "claim", json!({"action":"claim","id":id})).unwrap();
        if unknown {
            db(&core).unwrap().execute("INSERT INTO work_audit(sid,member,run,call_id,tool,work,execution,policy,decision,at)
                VALUES(?,?,'r','c','run_command',?,?,'p','unknown',1)",
                params![sid, member, id, job["executionId"].as_str()]).unwrap();
        }
        db(&core).unwrap().execute_batch(
            "CREATE TRIGGER refuse_skip BEFORE UPDATE ON work_grants
             BEGIN SELECT RAISE(ABORT,'persistent_skip_failure'); END;"
        ).unwrap();
        let err = work::finish_grant(&turn, skipped).unwrap().unwrap();
        assert!(err.message.contains("persistent_skip_failure"));
        if !keep_fault {
            db(&core).unwrap().execute_batch("DROP TRIGGER refuse_skip").unwrap();
        }
        turn.finish();
        forget(&sid);
        (sid, id, job["executionId"].as_str().unwrap().to_owned())
    }

    #[tokio::test]
    async fn cleanup_keeps_unmatched_live_grant_and_repairs_legacy_resolve() {
        let scratch = Scratch::new();
        let (sid, _, execution) = leave_faulted_assignment(&scratch, true, true, "A", true);
        let core = crate::native::fixture::core(&scratch.0);
        let list = || work::rpc(&core, "group.work.list", &json!({"groupId":sid}));
        let state = || db(&core).unwrap().query_row(
            "SELECT g.live, EXISTS(SELECT 1 FROM work_cleanup_pending WHERE execution=g.execution)
             FROM work_grants g WHERE g.execution=?", [&execution],
            |row| Ok((row.get::<_,bool>(0)?, row.get::<_,bool>(1)?))
        ).unwrap();
        db(&core).unwrap().execute_batch(
            "DROP TRIGGER refuse_skip;
             UPDATE work_cleanup_pending SET member='B';"
        ).unwrap();
        assert!(list().unwrap_err().message.contains("work_cleanup_grant_still_live"));
        assert_eq!(state(), (true,true));
        // An older operator resolve changed state before the first list.
        db(&core).unwrap().execute_batch(
            "UPDATE work_cleanup_pending SET member='A';
             UPDATE work_audit SET decision='operator_reconciled';
             UPDATE group_work SET state='failed';"
        ).unwrap();
        for _ in 0..2 {
            assert_eq!(list().unwrap()["work"][0]["state"], "failed");
            assert_eq!(state(), (false,false));
        }
        forget(&sid);
    }

    #[tokio::test]
    async fn cleanup_resolve_before_list_retains_revocation_after_restart() {
        for (skipped, member) in [(true, "A"), (false, "B")] {
            for resolve_first in [true, false] {
                let scratch = Scratch::new();
                let (sid, id, execution) = leave_faulted_assignment(&scratch, true, skipped, member, true);
                let core = crate::native::fixture::core(&scratch.0);
                db(&core).unwrap().execute_batch("DROP TRIGGER refuse_skip").unwrap();
                let evidence = || db(&core).unwrap().query_row(
                    "SELECT g.live,a.decision,w.state,EXISTS(SELECT 1 FROM work_cleanup_pending p WHERE p.execution=g.execution)
                     FROM work_grants g JOIN work_audit a USING(execution) JOIN group_work w ON w.id=g.work
                     WHERE g.execution=?", [&execution],
                    |r| Ok((r.get::<_,bool>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?, r.get::<_,bool>(3)?))
                ).unwrap();
                let params = json!({"groupId":sid});
                let list = || work::rpc(&core, "group.work.list", &params).unwrap();
                let resolve = || work::rpc(&core, "group.work.resolve",
                    &json!({"groupId":sid,"id":id,"requestId":"reconcile"}));
                let before = evidence();
                assert_eq!(before, (true, "unknown".into(), "stopping".into(), true));
                let early = resolve_first.then(resolve);
                let after_early = evidence();
                list();
                list();
                let after = evidence();
                assert!(!after.0 && !after.3, "early={early:?}, after={after:?}");
                if let Some(result) = early {
                    assert!(result.unwrap_err().message.contains("group.work.list"));
                    assert_eq!(after_early, before);
                }
                assert_eq!(after.1, "unknown");
                assert_eq!(after.2, "active");
                let reconciled = resolve().unwrap();
                assert_eq!(resolve().unwrap(), reconciled);
                assert_eq!(evidence().1, "operator_reconciled");
                // Check the real archive gate before starting another group turn.
                store::handle(&core, "group.archive", &params).await.unwrap().unwrap();
                store::handle(&core, "group.restore", &params).await.unwrap().unwrap();
                let owner = step_turn(&core, &sid, "A", "close", "finish");
                work_call(&owner, "finish", json!({"action":"complete","id":id})).unwrap();
                owner.finish();
                let publisher = step_turn(&core, &sid, "A", "publish-next", "publish-next");
                let next = work_call(&publisher, "next", publish_input("after resolve")).unwrap();
                publisher.finish();
                let runner = step_turn(&core, &sid, member, "new", "new");
                let new_job = work_call(&runner, "new-claim", json!({"action":"claim","id":next[0]["id"]})).unwrap();
                assert_ne!(new_job["executionId"], execution);
                list();
                assert_eq!(resolve().unwrap(), reconciled);
                assert_eq!(work::snapshot(&runner).unwrap().as_deref(), new_job["executionId"].as_str());
                work::abort(&runner, "step_ended").unwrap();
                runner.finish();
                assert_eq!(evidence().1, "operator_reconciled");
                forget(&sid);
            }
        }
    }

    #[tokio::test]
    async fn normal_cleanup_keeps_unreported_assignment_after_restart() {
        let scratch = Scratch::new();
        let (sid, _, execution) = leave_pending_cleanup(&scratch, true, false);
        let core = crate::native::fixture::core(&scratch.0);
        db(&core).unwrap().execute_batch("DROP TRIGGER refuse_skip").unwrap();
        for _ in 0..2 {
            let jobs = work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
            assert_eq!(jobs["work"][0]["state"], "active");
            assert_eq!(jobs["work"][0]["runner"], "B");
            assert_eq!(jobs["work"][0]["executionId"], execution);
        }
        let live: bool = db(&core).unwrap().query_row(
            "SELECT live FROM work_grants WHERE execution=?", [&execution], |r| r.get(0)
        ).unwrap();
        assert!(!live);
        forget(&sid);
    }

    #[tokio::test]
    async fn restart_requires_matching_quarantine_and_migrates_old_skips() {
        let scratch = Scratch::new();
        let (sid, _, _) = leave_pending_cleanup(&scratch, true, true);
        let path = scratch.0.join("aliasagent.db");
        let config = scratch.0.join("config.json");
        // A stale row for a different member cannot exempt a live grant.
        rusqlite::Connection::open(&path).unwrap().execute_batch(
            "UPDATE work_cleanup_pending SET member='A';"
        ).unwrap();
        let err = store::open(&scratch.0, &config).unwrap_err();
        assert!(err.message.contains("persistent_skip_failure"));
        // Entries written before normal completion could be deferred were all skips.
        rusqlite::Connection::open(&path).unwrap().execute_batch(
            "UPDATE work_cleanup_pending SET member='B';
             ALTER TABLE work_cleanup_pending DROP COLUMN skipped;
             ALTER TABLE work_cleanup_pending DROP COLUMN end_reason;
             DROP TRIGGER refuse_skip;"
        ).unwrap();
        let core = crate::native::fixture::core(&scratch.0);
        let jobs = work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
        assert_eq!(jobs["work"][0]["state"], "open");
        forget(&sid);
    }

    #[tokio::test]
    async fn archive_blocks_pending_cleanup_and_archived_list_is_read_only() {
        let scratch = Scratch::new();
        let (sid, work, execution) = leave_pending_cleanup(&scratch, false, true);
        let core = crate::native::fixture::core(&scratch.0);
        let params = json!({"groupId":sid});
        let snapshot = || {
            db(&core).unwrap().query_row(
                "SELECT state,runner,execution,updated,
                    (SELECT count(*) FROM work_cleanup_pending WHERE sid=?1),
                    (SELECT max(seq) FROM messages WHERE session_id=?1),
                    (SELECT count(*) FROM group_task_evidence WHERE group_id=?1)
                 FROM group_work WHERE sid=?1 AND id=?2",
                params![sid,work], |r| Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,
                    r.get::<_,Option<String>>(2)?,r.get::<_,i64>(3)?,r.get::<_,i64>(4)?,
                    r.get::<_,i64>(5)?,r.get::<_,i64>(6)?))
            ).unwrap()
        };
        let live: bool = db(&core).unwrap().query_row(
            "SELECT live FROM work_grants WHERE execution=?", [&execution], |r| r.get(0)
        ).unwrap();
        assert!(!live);
        let before = snapshot();
        assert_eq!(before.0, "stopping");
        assert_eq!(before.4, 1);
        let archive = store::handle(&core, "group.archive", &params).await.unwrap();
        if let Err(err) = &archive {
            assert!(err.message.contains("busy"), "{err}");
            // Also exercise archives already created by older versions.
            store::archive_write(&*db(&core).unwrap(), &sid, "user", None, now_ms()).unwrap();
        }
        for _ in 0..2 {
            let listed = work::rpc(&core, "group.work.list", &params).unwrap();
            assert_eq!(snapshot(), before, "archive={archive:?}, list={listed}");
            assert_eq!(listed["work"][0]["state"], "stopping");
        }
        assert!(archive.is_err());
        store::handle(&core, "group.restore", &params).await.unwrap().unwrap();
        let listed = work::rpc(&core, "group.work.list", &params).unwrap();
        assert_eq!(listed["work"][0]["state"], "open");
        let recovered = snapshot();
        assert_eq!(recovered.4, 0);
        assert_eq!(recovered.6, before.6 + 1);
        store::handle(&core, "group.archive", &params).await.unwrap().unwrap();
        work::rpc(&core, "group.work.list", &params).unwrap();
        assert_eq!(snapshot(), recovered);
        forget(&sid);
    }

    #[tokio::test]
    async fn pending_skip_survives_restart_without_reauthorizing_old_execution() {
        let scratch = Scratch::new();
        let (sid, work, execution) = leave_pending_cleanup(&scratch, true, true);
        let core = crate::native::fixture::core(&scratch.0);
        let mut probe = step_turn(&core, &sid, "B", "old", "attempt");
        probe.work_execution = Some(execution.clone());
        assert_eq!(work::recheck(&probe, "run_command").unwrap_err().message, "execution_grant_expired");
        probe.finish();
        let list = || work::rpc(&core, "group.work.list", &json!({"groupId":sid}));
        assert!(list().unwrap_err().message.contains("persistent_skip_failure"));
        db(&core).unwrap().execute_batch("DROP TRIGGER refuse_skip").unwrap();
        assert_eq!(list().unwrap()["work"][0]["state"], "open");
        let next = step_turn(&core, &sid, "B", "new", "next-attempt");
        let job = work_call(&next, "next-claim", json!({"action":"claim","id":work})).unwrap();
        assert_ne!(job["executionId"], execution);
        assert_eq!(list().unwrap()["work"][0]["executionId"], job["executionId"]);
        let mut current = next.clone();
        current.work_execution = Some(job["executionId"].as_str().unwrap().to_owned());
        work::recheck(&current, "run_command").unwrap();
        let live: bool = db(&core).unwrap().query_row(
            "SELECT live FROM work_grants WHERE execution=?", [&execution], |r| r.get(0)
        ).unwrap();
        assert!(!live);
        next.finish();
        forget(&sid);
    }

    fn scheduling_fixture(root: &Scratch) -> (Core, String, tokio::task::JoinHandle<()>) {
        cleanup_host(root, None)
    }

    fn cleanup_host(root: &Scratch, reject_ack: Option<Arc<Mutex<Option<i64>>>>)
        -> (Core, String, tokio::task::JoinHandle<()>)
    {
        let (core, mut frames) = crate::native::fixture::with_pipe(&root.0);
        let sid = tracked_group(&core);
        let host_core = core.clone();
        let group = sid.clone();
        let host = tokio::spawn(async move {
            let mut respond = None;
            let mut seq = 0u64;
            while let Some(raw) = frames.recv().await {
                let frame: Value = serde_json::from_slice(&raw).unwrap();
                if frame["kind"] != "execution.command" { continue; }
                let action = frame["action"].as_str().unwrap_or("");
                let p = &frame["payload"];
                if action == "start" && p["operation"] == "group.chain" {
                    seq = 0;
                    let args = &p["arguments"];
                    if args["resume"] != true {
                        respond = Some(crate::group_execution::test_group_host(
                            group.clone(), required(args, "chainEpoch").unwrap().into()));
                    }
                    continue;
                }
                let Some(reply) = respond.as_mut() else { continue };
                let park = action == "group" && p["method"] == "park";
                let event = match action {
                    "group" if p["method"] == "ackPublication" && reject_ack.is_some() => {
                        let args = &p["params"];
                        assert_eq!(args["lease"]["memberId"], "B");
                        *reject_ack.as_ref().unwrap().lock().unwrap() = args["publicSeq"].as_i64();
                        json!({"kind":"groupReply","id":p["id"],"error":"injected_ack_failure"})
                    }
                    "group" if park => json!({"kind":"groupReply","id":p["id"],"result":{"parked":true}}),
                    "group" => reply(p),
                    "finish" => {
                        assert!(reply(&json!({"method":"finish"})).get("result").is_some());
                        json!({"kind":"complete"})
                    }
                    _ => continue,
                };
                seq += 1;
                host_core.event(json!({"generation":host_core.generation,"run":frame["run"],
                    "sequence":seq,"event":event}));
                if park {
                    seq += 1;
                    host_core.event(json!({"generation":host_core.generation,"run":frame["run"],
                        "sequence":seq,"event":{"kind":"complete"}}));
                }
            }
        });
        (core, sid, host)
    }

    #[tokio::test]
    async fn pause_retry_projections_and_exact_skip_replay_across_chains() {
        let scratch = Scratch::new();
        let (core, sid, host) = scheduling_fixture(&scratch);
        let state = slot(&sid);
        let mut chain = state.chain.lock().await;
        *chain = tracked_chain();
        chain.epoch = new_id();
        let members = roster(&db(&core).unwrap(), &sid).unwrap();
        chain.revision = revision(&members, Some("A"));
        chain.start(&core, &sid, false).unwrap();
        let args = json!({"groupId":sid,"requestId":"request","clientSendId":"task",
            "userSeq":1,"visibilitySeq":1,"rosterRevision":chain.revision,
            "members":members.iter().map(|m|json!({"id":m.id,"configRevision":m.revision})).collect::<Vec<_>>(),
            "mentionedIds":["B"],"ownerId":"A","parallel":false,"reactionsEnabled":false,"maxRounds":1});
        chain.call("admit", args).await.unwrap();
        let lease = chain.call("next", json!({})).await.unwrap()["dispatch"][0].clone();
        let mut turn = Turn::begin(&core, &sid, lease.clone()).unwrap();
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        let mut context = model::Attempt::default();
        context.exhausted = true;
        let completed = chain.complete(&turn, Err(failed("protocol_corrections_exhausted: test")),
            &Meter::default(), "test", context).await;
        completed.unwrap();
        chain.finish_execution(&turn, Ok(()), true).await;
        let floor = chain.floor.clone().lock_owned().await;
        drop(chain);
        let target = json!({"groupId":sid,"stepId":lease["stepId"],"attemptId":lease["attemptId"]});
        let read = || ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        let check_history = |current: Option<&Value>| {
            for public in [false, true] {
                let task = ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task","publicOnly":public})).unwrap();
                if let Some(id) = current {
                    assert_eq!(task["runningSteps"][0]["attemptId"], *id);
                } else {
                    assert_eq!(task["runningSteps"], json!([]));
                }
                let old = &task["steps"][0];
                assert_eq!(old["stepId"], lease["stepId"]);
                assert_eq!(old["attemptId"], lease["attemptId"]);
                assert!(old.get("canEnd").is_none());
                assert_eq!(old["reasonCode"].as_str(), (!public).then_some("protocol_corrections_exhausted"));
            }
        };
        let paused = handle(&core, "group.chain", &target).await.unwrap();
        assert_eq!(paused["steps"][0]["attemptId"], lease["attemptId"]);
        assert_eq!(paused["steps"][0]["reasonCode"], "protocol_corrections_exhausted");
        assert_eq!(paused["steps"][0]["canEnd"], true, "{paused}");
        check_history(None);
        let retry = handle(&core, "group.step.retry", &target).await.unwrap();
        let live = handle(&core, "group.chain", &target).await.unwrap();
        assert_eq!(live["steps"][0]["canEnd"], false);
        assert_eq!(live["steps"][0]["attemptId"], target["attemptId"]);
        let attempt = &live["runningSteps"][0]["attemptId"];
        assert!(attempt.is_string() && attempt != &target["attemptId"]);
        assert_eq!(retry["runningSteps"][0]["attemptId"], *attempt);
        check_history(Some(attempt));
        assert!(handle(&core,"group.step.skip",&target).await.is_err());
        let old = json!({"groupId":sid,"stepId":lease["stepId"],"attemptId":attempt});
        assert_eq!(handle(&core,"group.step.skip",&old).await.unwrap()["skipped"], true);
        drop(floor);
        let wait_idle = || async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                while state.chain.lock().await.run.is_some() { tokio::task::yield_now().await; }
            }).await.unwrap();
        };
        wait_idle().await;
        assert_eq!(read()["steps"][1]["reasonCode"], "user_skipped");
        db(&core).unwrap().execute("UPDATE sessions SET reactions_enabled=0 WHERE id=?", [&sid]).unwrap();
        let floor = state.chain.lock().await.floor.clone().lock_owned().await;
        handle(&core, "group.send", &json!({"groupId":sid,"text":"@B next","clientSendId":"next"})).await.unwrap();
        let current = handle(&core, "group.chain", &target).await.unwrap();
        assert_eq!(current["status"], "running");
        assert_eq!(current["steps"], json!([]));
        let new_step = &current["runningSteps"][0];
        assert_eq!(new_step["memberId"], "B");
        assert_ne!(new_step["stepId"], old["stepId"]);
        let replay = handle(&core, "group.step.skip", &old).await.unwrap();
        assert_eq!(replay["alreadySkipped"], true);
        assert_eq!(replay["attemptId"], *attempt);
        db(&core).unwrap().execute("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('other','group',1,1)", []).unwrap();
        for (field, value) in [("stepId","bad"),("attemptId","bad"),("memberId","A"),("groupId","other")] {
            let mut wrong = old.clone();
            wrong[field] = json!(value);
            assert!(handle(&core, "group.step.skip", &wrong).await.is_err());
        }
        assert_eq!(crate::native::rpc::check_mobile(&core,"phone","group.step.skip",&old).unwrap_err().code,-32601);
        let active = running_step(&sid, new_step["stepId"].as_str().unwrap()).unwrap();
        assert!(!active.skipped());
        assert_eq!(handle(&core,"group.step.skip",new_step).await.unwrap()["skipped"], true);
        drop(floor);
        wait_idle().await;
        db(&core).unwrap().execute("INSERT INTO session_archives(session_id,archived_at,archived_by_kind) VALUES(?,1,'user')",[&sid]).unwrap();
        assert!(handle(&core,"group.step.skip",&old).await.unwrap_err().message.contains("归档"));
        host.abort();
        let _ = host.await;
        forget(&sid);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CleanupFault { Revoke, LocalRegistration, GlobalRegistration, Unsafe, UnsafeAll, Ack }

    #[tokio::test]
    async fn skip_cleanup_failure_isolates_concurrent_member_and_recovers() {
        dual_grant_cleanup("ABORT", CleanupFault::Revoke).await;
    }

    #[tokio::test]
    async fn skip_cleanup_rollback_preserves_error_and_recovers_both_grants() {
        dual_grant_cleanup("ROLLBACK", CleanupFault::Revoke).await;
    }

    #[tokio::test]
    async fn skip_cleanup_registration_failure_stays_local() {
        for conflict in ["ABORT", "ROLLBACK"] {
            dual_grant_cleanup(conflict, CleanupFault::LocalRegistration).await;
        }
    }

    #[tokio::test]
    async fn skip_cleanup_global_registration_failure_preserves_public_reply() {
        dual_grant_cleanup("ABORT", CleanupFault::GlobalRegistration).await;
    }

    #[tokio::test]
    async fn skip_cleanup_uncommitted_termination_fails_closed() {
        dual_grant_cleanup("ROLLBACK", CleanupFault::Unsafe).await;
    }

    #[tokio::test]
    async fn skip_cleanup_chain_stop_abort_tracks_both_grants() {
        dual_grant_cleanup("ABORT", CleanupFault::UnsafeAll).await;
    }

    #[tokio::test]
    async fn skip_cleanup_chain_stop_rollback_tracks_both_grants() {
        dual_grant_cleanup("ROLLBACK", CleanupFault::UnsafeAll).await;
    }

    #[tokio::test]
    async fn skip_cleanup_cancelled_auto_abort_recovers_without_restart() {
        automatic_cleanup("ABORT", true).await;
    }

    #[tokio::test]
    async fn skip_cleanup_cancelled_auto_rollback_recovers_without_restart() {
        automatic_cleanup("ROLLBACK", true).await;
    }

    fn assert_clean(core: &Core, sid: &str) {
        let counts = db(core).unwrap().query_row(
            "SELECT (SELECT count(*) FROM temp.work_cleanup_blocked WHERE sid=?1),
                    (SELECT count(*) FROM work_cleanup_pending WHERE sid=?1),
                    (SELECT count(*) FROM work_grants g JOIN group_work w ON g.work=w.id WHERE w.sid=?1 AND g.live=1)",
            [sid], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,i64>(1)?, r.get::<_,i64>(2)?))).unwrap();
        assert_eq!(counts, (0,0,0));
    }

    async fn claim_after_cleanup(core: &Core, sid: &str, old: &str) {
        let publisher = step_turn(core, sid, "A", "publish-next", "publish-next");
        let next = work_call(&publisher, "next", publish_input("after emergency")).unwrap();
        publisher.finish();
        drop(publisher);
        let state = slot(sid);
        let mut chain = state.chain.lock().await;
        *chain = tracked_chain();
        chain.epoch = new_id();
        let mut request = chain.requests.remove("request").unwrap();
        request.client = Some("after-cleanup".into());
        chain.requests.insert("after".into(),request);
        let client = Receipt { client:"after-cleanup".into(),fingerprint:"after".into(),kind:"group" };
        let seq = ledger::accept(core,sid,Some("after"),&[],false,Some(&client),ledger::Target::Group).unwrap();
        chain.start(core,sid,false).unwrap();
        let members = roster(&db(core).unwrap(),sid).unwrap();
        let args = json!({"groupId":sid,"requestId":"after","clientSendId":"after-cleanup",
            "userSeq":seq,"visibilitySeq":seq,"rosterRevision":1,
            "members":members.iter().map(|m|json!({"id":m.id,"configRevision":m.revision})).collect::<Vec<_>>(),
            "mentionedIds":["A"],"ownerId":null,"externalOwner":true,"parallel":false,
            "reactionsEnabled":false,"maxRounds":1});
        assert_eq!(chain.call("admit",args).await.unwrap()["accepted"],true);
        let lease = chain.call("next",json!({})).await.unwrap()["dispatch"][0].clone();
        let mut runner = Turn::begin(core,sid,lease).unwrap();
        runner.running = RunningStep::register(core,sid,&runner).unwrap();
        let job = work_call(&runner, "new-claim", json!({"action":"claim","id":next[0]["id"]})).unwrap();
        assert_ne!(job["executionId"], old);
        runner.work_execution = Some(job["executionId"].as_str().unwrap().to_owned());
        work::rpc(core, "group.work.list", &json!({"groupId":sid})).unwrap();
        assert_eq!(work::snapshot(&runner).unwrap(), runner.work_execution);
        let done = chain.complete(&runner, Ok(Reply { pass:true,natural:true,..Default::default() }),
            &Meter::default(), "test", model::Attempt::default()).await;
        assert!(done.is_ok(), "{done:?}");
        chain.finish_execution(&runner,done,true).await;
        assert_eq!(chain.status,"completed", "{:?}",chain.error);
        drop(runner);
        drop(chain);
        assert!(!core.is_busy(sid));
        assert_clean(core,sid);
        store::handle(core, "group.archive", &json!({"groupId":sid})).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn skip_cleanup_failed_automatic_execution_is_cancelled_on_recovery() {
        automatic_cleanup("ROLLBACK", false).await;
    }

    async fn automatic_cleanup(conflict: &str, emergency: bool) {
        let scratch = Scratch::new();
        let (core,sid,host) = scheduling_fixture(&scratch);
        db(&core).unwrap().execute("UPDATE group_members SET removed_at=1 WHERE id='B'", []).unwrap();
        let mut turn = step_turn(&core,&sid,"A","direct","attempt");
        turn.direct_owner = true;
        turn.auto_ticket = Some(new_id());
        let floor = Arc::new(tokio::sync::Mutex::new(()));
        let front = speech::reserve(floor.clone()).await;
        turn.speech = Some(Arc::new(speech::Speech::new(floor,front,0)));
        work::automatic::prepare(&mut turn,
            &json!({"id":"one","name":"run_command","input":{"command":"echo test"}}),false).unwrap();
        let exec = turn.work_execution.clone().unwrap();
        db(&core).unwrap().execute_batch(&format!(
            "CREATE TRIGGER reject_auto BEFORE UPDATE ON work_grants
             BEGIN SELECT RAISE({conflict},'auto_revoke_failed'); END;"
        )).unwrap();
        if emergency {
            db(&core).unwrap().execute_batch(
                "CREATE TRIGGER deny_pending BEFORE INSERT ON work_cleanup_pending
                 BEGIN SELECT RAISE(ROLLBACK,'auto_registration_failed'); END;
                 CREATE TRIGGER reject_stop BEFORE UPDATE ON group_work WHEN NEW.state='failed'
                 BEGIN SELECT RAISE(ROLLBACK,'auto_stop_failed'); END;"
            ).unwrap();
        }
        let mut chain = tracked_chain();
        chain.finish_execution(&turn,Err(failed("ack_failed")),true).await;
        let error = chain.error.as_deref().unwrap();
        assert!(error.contains("ack_failed") && error.contains("auto_revoke_failed"));
        if emergency {
            assert!(error.contains("auto_registration_failed") && error.contains("auto_stop_failed"), "{error}");
            let before = db(&core).unwrap().query_row(
                "SELECT w.state,w.reason,g.live,EXISTS(SELECT 1 FROM temp.work_cleanup_blocked WHERE execution=g.execution)
                 FROM group_work w JOIN work_grants g ON w.id=g.work WHERE g.execution=?",
                [&exec], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,bool>(2)?,r.get::<_,bool>(3)?))).unwrap();
            assert_eq!(before, ("cancelled".into(),"failed".into(),true,true));
        }
        db(&core).unwrap().execute_batch(
            "DROP TRIGGER reject_auto; DROP TRIGGER IF EXISTS deny_pending; DROP TRIGGER IF EXISTS reject_stop"
        ).unwrap();
        for _ in 0..2 {
            work::rpc(&core,"group.work.list",&json!({"groupId":sid})).unwrap();
            let recovered = db(&core).unwrap().query_row(
                "SELECT g.live,g.ended,w.state,w.reason FROM work_grants g JOIN group_work w ON w.id=g.work
                 WHERE g.execution=?", [&exec], |r| Ok((r.get::<_,bool>(0)?,r.get::<_,String>(1)?,
                    r.get::<_,String>(2)?,r.get::<_,String>(3)?))).unwrap();
            let reason = if emergency { "failed" } else { "step_failed" };
            assert_eq!(recovered,(false,reason.into(),"cancelled".into(),reason.into()));
            assert_clean(&core,&sid);
        }
        if emergency {
            assert!(!core.is_busy(&sid));
            drop(turn);
            claim_after_cleanup(&core, &sid, &exec).await;
        }
        host.abort();
        let _ = host.await;
        forget(&sid);
    }

    #[tokio::test]
    async fn skip_cleanup_ack_failure_settles_and_recovers() {
        for conflict in ["ABORT", "ROLLBACK"] {
            dual_grant_cleanup(conflict, CleanupFault::Ack).await;
        }
    }

    async fn dual_grant_cleanup(conflict: &str, fault: CleanupFault) {
        let scratch = Scratch::new();
        let local = fault == CleanupFault::LocalRegistration;
        let ack = fault == CleanupFault::Ack;
        let global = fault == CleanupFault::GlobalRegistration;
        let unsafe_stop = matches!(fault, CleanupFault::Unsafe | CleanupFault::UnsafeAll);
        let registration = local || global || unsafe_stop;
        let ack_seq = Arc::new(Mutex::new(None));
        let (core, sid, host) = cleanup_host(&scratch, ack.then(|| ack_seq.clone()));
        if local {
            db(&core).unwrap().execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
                 VALUES('C',?,'C','general',1)", [&sid]).unwrap();
        }
        let owner = work_turn(&core, &sid, "A");
        let tasks = work_call(
            &owner,
            "publish-cleanup",
            json!({"action":"publish","tasks":[{"title":"cleanup"},{"title":"keep assignment"}]}),
        )
        .unwrap();
        owner.finish();
        let work = tasks[0]["id"].as_str().unwrap().to_owned();

        let epoch = new_id();
        let state = slot(&sid);
        let mut chain = state.chain.lock().await;
        *chain = tracked_chain();
        chain.epoch = epoch;
        chain.start(&core, &sid, false).unwrap();
        let members = roster(&db(&core).unwrap(), &sid).unwrap();
        let roster_json: Vec<_> = members.iter().map(|m|
            json!({"id":m.id,"configRevision":m.revision})).collect();
        // A is mentioned. B fills the parallel reaction slot and uses the one reaction round.
        let mut admission = json!({"groupId":sid,"requestId":"request","clientSendId":"task",
            "userSeq":1,"visibilitySeq":1,"rosterRevision":1,"members":roster_json,
            "mentionedIds":["A"],"ownerId":null,"parallel":true,
            "reactionsEnabled":true,"maxRounds":1});
        if local {
            // Explicit mentions only, to keep the second request's B queued
            // behind the first B without introducing speculative reactions.
            admission["externalOwner"] = json!(true);
            admission["reactionsEnabled"] = json!(false);
            admission["mentionedIds"] = json!(["A","B"]);
        }
        assert_eq!(chain.call("admit", admission.clone()).await.unwrap()["accepted"], true);
        let next = chain.call("next", json!({})).await.unwrap();
        let dispatch = next["dispatch"].as_array().cloned().unwrap_or_default();
        assert_eq!(dispatch.len(), 2, "{next}");
        let lease_a = dispatch.iter().find(|l| l["memberId"] == "A").unwrap().clone();
        let lease_b = dispatch.iter().find(|l| l["memberId"] == "B").unwrap().clone();
        let mut turn_a = Turn::begin(&core, &sid, lease_a).unwrap();
        turn_a.running = RunningStep::register(&core, &sid, &turn_a).unwrap();
        let mut turn_b = Turn::begin(&core, &sid, lease_b).unwrap();
        turn_b.running = RunningStep::register(&core, &sid, &turn_b).unwrap();
        work_call(&turn_a, "claim-cleanup", json!({"action":"claim","id":work})).unwrap();
        let execution: String = db(&core).unwrap()
            .query_row("SELECT execution FROM group_work WHERE id=?", [&work], |r| r.get(0))
            .unwrap();
        turn_a.work_execution = Some(execution.clone());
        let work_b = tasks[1]["id"].as_str().unwrap();
        let claimed = work_call(&turn_b, "claim-b", json!({"action":"claim","id":work_b})).unwrap();
        let exec_b = claimed["executionId"].as_str().unwrap().to_owned();
        turn_b.work_execution = Some(exec_b.clone());
        assert!(chain.job_stops.is_empty() && chain.job_ready.is_empty());
        let (stop, listener) = BackgroundJobHandle::fixture(&turn_b,"second","C","c-job");
        let concurrent = if local {
            let client = Receipt {client:"task-c".into(),fingerprint:"second".into(),kind:"group"};
            let seq = ledger::accept(&core,&sid,Some("second"),&[],false,Some(&client),ledger::Target::Group).unwrap();
            let mut second = tracked_chain().requests.remove("request").unwrap();
            second.client = Some(client.client);
            chain.requests.insert("second".into(), second);
            admission["requestId"] = json!("second");
            admission["clientSendId"] = json!("task-c");
            admission["userSeq"] = json!(seq);
            admission["visibilitySeq"] = json!(seq);
            admission["mentionedIds"] = json!(["C","B"]);
            assert_eq!(chain.call("admit", admission).await.unwrap()["accepted"], true);
            let next = chain.next_batch(&core, &sid).await.unwrap();
            assert_eq!(next["dispatch"].as_array().unwrap().len(), 1, "{next}");
            let lease = &next["dispatch"][0];
            assert_eq!(lease["memberId"], "C");
            assert_eq!(lease["requestId"], "second");
            chain.job_stops.insert("c-job".into(),stop);
            Some(Turn::begin(&core,&sid,lease.clone()).unwrap())
        } else { None };
        let only_a = if local || fault == CleanupFault::Unsafe || ack { "WHEN OLD.member='A'" } else { "" };
        db(&core).unwrap().execute_batch(&format!(
            "CREATE TRIGGER skip_cleanup_abort BEFORE UPDATE ON work_grants {only_a}
             BEGIN SELECT RAISE({conflict},'injected_skip_cleanup_failure'); END;"
        )).unwrap();
        if ack {
            db(&core).unwrap().execute_batch(&format!(
                "CREATE TRIGGER reject_b BEFORE UPDATE ON work_grants WHEN OLD.member='B'
                 BEGIN SELECT RAISE({conflict},'injected_b_revoke_failure'); END;"
            )).unwrap();
        }
        if registration {
            let filter = if global { "" } else { "WHEN NEW.member='A'" };
            db(&core).unwrap().execute_batch(&format!(
                "CREATE TRIGGER deny_pending BEFORE INSERT ON work_cleanup_pending {filter}
                 BEGIN SELECT RAISE(ROLLBACK,'injected_registration_failure'); END;"
            )).unwrap();
        }
        if local {
            let mut c = db(&core).unwrap();
            let tx = c.transaction().unwrap();
            assert_eq!(tx.execute("UPDATE work_grants SET live=0 WHERE execution=? AND live=1", [&exec_b]).unwrap(),1);
            tx.rollback().unwrap();
        }
        if unsafe_stop {
            db(&core).unwrap().execute_batch(
                "CREATE TRIGGER reject_stop BEFORE UPDATE ON group_work WHEN OLD.runner='A' AND NEW.state='failed'
                 BEGIN SELECT RAISE(ROLLBACK,'injected_stop_failure'); END;"
            ).unwrap();
        }

        let target_a = json!({"groupId":sid,"stepId":turn_a.lease["stepId"],"attemptId":turn_a.lease["attemptId"]});
        drop(chain);
        let skipped = handle(&core, "group.step.skip", &target_a).await.unwrap();
        assert_eq!(skipped["skipped"], true);
        assert!(turn_a.cancelled() && turn_a.skipped());
        chain = state.chain.lock().await;
        let completed_a = chain
            .complete(&turn_a, Ok(Reply { pass: true, ..Default::default() }), &Meter::default(), "test", model::Attempt::default())
            .await;
        assert!(completed_a.is_ok(), "complete 本身成功，不应被跳过清理失败牵连");
        chain.finish_execution(&turn_a, completed_a, true).await;
        let status = |client: &str| ledger::read_status(&core, &json!({"sessionId":sid,"clientSendId":client})).unwrap();
        let task_for = |client: &str| ledger::task(&core, &json!({"groupId":sid,"clientSendId":client})).unwrap();
        let grant = |exec: &str| db(&core).unwrap().query_row(
            "SELECT w.state,g.live FROM group_work w JOIN work_grants g ON w.id=g.work WHERE g.execution=?",
            [exec], |r| Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?))).unwrap();
        if unsafe_stop {
            assert_eq!(chain.status, "failed");
            assert!(turn_b.cancelled());
            // Capture settlement before B's worker returns to launch.
            let receipt = status("task");
            let task = task_for("task");
            assert!(!core.is_busy(&sid));
            let before_b = work::snapshot(&turn_b).unwrap();
            assert!(chain.finish_if_interrupted(&turn_b));
            let error = chain.error.clone().unwrap();
            for cause in ["injected_skip_cleanup_failure","injected_registration_failure","injected_stop_failure"] {
                assert!(error.contains(cause), "{error}");
            }
            drop(chain);
            let snapshot = handle(&core, "group.chain", &json!({"groupId":sid})).await.unwrap();
            assert_eq!(receipt["status"], "failed",
                "{conflict}: task={}, before B exit={before_b:?}, after B exit={:?}", task["status"], grant(&exec_b));
            assert_eq!(task["status"], "failed");
            assert_eq!(snapshot["status"], "failed");
            assert_eq!(receipt["result"]["error"], error);
            assert_eq!(task["receipt"]["result"]["error"], error);
            assert_eq!(snapshot["error"], error);
            assert!(before_b.is_none());
            if fault == CleanupFault::UnsafeAll {
                assert!(error.contains("停链撤销工作授权失败"), "{error}");
                let count = db(&core).unwrap().query_row(
                    "SELECT count(*) FROM temp.work_cleanup_blocked
                     WHERE sid=? AND scope='request' AND execution IN (?,?)",
                    params![sid,execution,exec_b], |r| r.get::<_,i64>(0)).unwrap();
                assert_eq!(count,2);
            }
            let mut b = Turn::begin(&core,&sid,turn_b.lease.clone()).unwrap();
            b.work_execution = Some(exec_b.clone());
            assert_eq!(work::recheck(&b,"run_command").unwrap_err().message, "execution_grant_expired");
            b.finish();
            let mut probe = Turn::begin(&core,&sid,turn_a.lease.clone()).unwrap();
            probe.work_execution = Some(execution.clone());
            let denied = work::recheck(&probe, "run_command");
            probe.finish();
            assert_eq!(denied.unwrap_err().message,"execution_grant_expired");
            let usable = db(&core).unwrap().query_row(
                "SELECT EXISTS(SELECT 1 FROM temp.usable_work_grants WHERE execution=?)",
                [&execution], |row| row.get::<_,bool>(0)).unwrap();
            assert!(!usable);
            assert!(work::rpc(&core,"group.work.list",&json!({"groupId":sid})).is_err());
            assert_eq!(status("task")["result"]["error"], error);
            assert_eq!(task_for("task")["status"], "failed");
            db(&core).unwrap().execute_batch(
                "DROP TRIGGER reject_stop; DROP TRIGGER deny_pending; DROP TRIGGER skip_cleanup_abort"
            ).unwrap();
            for _ in 0..2 {
                work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
                assert!(!grant(&execution).1);
                assert_eq!(grant(&exec_b), ("active".into(),false));
                assert_clean(&core,&sid);
            }
            drop((turn_a,turn_b,owner,probe,b,concurrent));
            claim_after_cleanup(&core,&sid,&execution).await;
            host.abort();
            let _ = host.await;
            forget(&sid);
            return;
        }
        if let Some(c) = &concurrent {
            assert!(!turn_b.cancelled() && !c.cancelled() && *listener.borrow() == JobStop::Running,
                "B stopped={}, C stopped={}, listener stopped={:?}, B grant={:?}, C receipt={}",
                turn_b.cancelled(),c.cancelled(),*listener.borrow(),grant(&exec_b),status("task-c")["status"]);
            assert_eq!(grant(&exec_b), ("active".into(), true));
            work::recheck(&turn_b, "run_command").unwrap();
            assert!(chain.job_stops.contains_key("c-job"));
        }
        // ① 并发成员 B 不受 A 的清理失败影响：调度继续，B 未被取消。
        assert!(!turn_b.cancelled(), "并发成员 B 不得因 A 的跳过清理失败被取消");
        assert_eq!(chain.status, "running");
        let step_a = chain.steps.iter().find(|s| s["stepId"] == turn_a.lease["stepId"]).unwrap().clone();
        assert_eq!(step_a["status"], "cancelled");
        assert_eq!(step_a["reasonCode"], "user_skipped");
        let mut probe = Turn::begin(&core, &sid, turn_a.lease.clone()).unwrap();
        probe.work_execution = Some(execution.clone());
        let admission_a = work::recheck(&probe, "run_command");
        probe.finish();

        // 同一请求的并发 B 正常交卷，唯一最终回复落盘。
        let completed_b = chain
            .complete(&turn_b, Ok(Reply { natural: true, text: "O2 final".into(), ..Default::default() }),
                &Meter::default(), "test", model::Attempt::default())
            .await;
        let confirmed = completed_b.is_ok();
        assert_eq!(confirmed, !ack);
        if ack {
            assert!(completed_b.as_ref().unwrap_err().message.contains("injected_ack_failure"));
        }
        // B's second mention was waiting for its first lease to complete.
        // Consume the real dispatch without starting an external model.
        let queued = if local {
            let next = chain.next_batch(&core, &sid).await.unwrap();
            let dispatch = next["dispatch"].as_array().unwrap();
            assert_eq!(dispatch.len(), 1, "{next}");
            assert_eq!(dispatch[0]["requestId"], "second");
            assert_eq!(dispatch[0]["memberId"], "B");
            assert_eq!(dispatch[0]["source"], "mention");
            Some(dispatch[0].clone())
        } else { None };
        chain.finish_execution(&turn_b, completed_b, true).await;
        if let (Some(c), Some(lease)) = (concurrent, queued) {
            let queued_b = Turn::begin(&core,&sid,lease).unwrap();
            assert!(*listener.borrow() == JobStop::Running);
            chain.job_stops.remove("c-job").unwrap();
            for turn in [&queued_b, &c] {
                assert!(!turn.cancelled());
                let done = chain.complete(turn, Ok(Reply { natural:true,pass:true,..Default::default() }),
                    &Meter::default(), "test", model::Attempt::default()).await;
                assert!(done.is_ok(), "{done:?}");
                chain.finish_execution(turn,done,true).await;
            }
            assert_eq!(task_for("task-c")["status"], "completed");
            let receipt_c = status("task-c");
            assert_eq!(receipt_c["status"], "completed");
            assert!(receipt_c["result"]["error"].is_null());
        }
        let public: (i64, Option<i64>, Option<String>) = db(&core).unwrap().query_row(
            "SELECT count(*), max(seq), content FROM messages WHERE session_id=? AND visibility='public' AND role='assistant'",
            [&sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(public.0, 1, "只允许 B 的唯一最终回复");
        assert_eq!(public.2.as_deref(), Some("O2 final"));
        drop(chain);
        let snapshot = handle(&core, "group.chain", &json!({"groupId":sid})).await.unwrap();
        let task = ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        let receipt = ledger::read_status(&core, &json!({"sessionId":sid,"clientSendId":"task"})).unwrap();
        let error = receipt["result"]["error"].as_str().unwrap_or_default();
        assert_eq!(task["status"], "failed",
            "chain={}, receipt={}, B grant={:?}, error={}",snapshot["status"],receipt["status"],grant(&exec_b),snapshot["error"]);
        assert_eq!(receipt["status"], "failed");
        assert_eq!(task["receipt"]["result"]["error"], error);
        assert!(error.contains(if ack { "injected_b_revoke_failure" } else { "injected_skip_cleanup_failure" }), "{error}");
        if registration {
            assert!(error.contains("injected_registration_failure"), "{error}");
            assert_eq!(grant(&execution), ("failed".into(),true));
        } else {
            let conn = db(&core).unwrap();
            let (member, step_id, pending_work, pending_exec): (String, Option<String>, String, String) = conn.query_row(
                "SELECT member, step_id, work, execution FROM work_cleanup_pending WHERE sid=? AND execution=?",
                params![sid, execution], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
            assert_eq!(member, "A");
            assert_eq!(step_id.as_deref(), turn_a.lease["stepId"].as_str());
            assert_eq!(pending_work, work);
            assert_eq!(pending_exec, execution);
            let live: bool = conn.query_row("SELECT live FROM work_grants WHERE execution=?", [&execution], |r| r.get(0)).unwrap();
            assert!(live, "触发器仍生效时旧授权行仍在，但必须不可用于执行");
        }
        if local {
            // group.chain follows the latest request, not the older failed one.
            assert_eq!(snapshot["status"], "completed");
            assert!(snapshot["error"].is_null());
        } else {
            assert_eq!(snapshot["status"], "failed");
            assert_eq!(snapshot["error"], error);
            assert_eq!(snapshot["stopReason"], if ack { "failed" } else { "member_failed" });
        }
        if ack {
            assert!(error.contains("injected_ack_failure"), "{error}");
            assert_eq!(*ack_seq.lock().unwrap(), public.1);
            for projection in [&snapshot, &task] {
                assert!(!projection["steps"].as_array().unwrap().iter().any(|s|
                    s["stepId"] == turn_b.lease["stepId"] &&
                    (s["status"] == "replied" || s["reasonCode"] == "user_skipped")));
            }
        } else {
            let step = snapshot["steps"].as_array().unwrap().iter()
                .find(|s| s["stepId"] == turn_b.lease["stepId"]).unwrap();
            assert_eq!(step["status"], "replied");
            assert_eq!(step["publicSeq"], public.1.unwrap());
            assert!(error.contains("跳过时释放工作失败"), "{error}");
        }
        assert_eq!(admission_a.unwrap_err().message, "execution_grant_expired");
        for (turn, old) in [(&turn_a, &execution), (&turn_b, &exec_b)] {
            let mut probe = Turn::begin(&core, &sid, turn.lease.clone()).unwrap();
            probe.work_execution = Some(old.clone());
            assert_eq!(work::recheck(&probe, "run_command").unwrap_err().message, "execution_grant_expired");
            probe.finish();
        }
        let public_task = ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task","publicOnly":true})).unwrap();
        let public_a = public_task["steps"].as_array().unwrap().iter()
            .find(|s| s["stepId"] == turn_a.lease["stepId"]).unwrap();
        assert_eq!(public_a["reasonCode"], "user_skipped");

        // ② 故障持续期间：恢复入口必须报错，不得吞错或提前删除记录。
        let during = work::rpc(&core, "group.work.list", &json!({"groupId":sid}));
        assert!(during.is_err(), "故障未解除时恢复必须失败可见");
        {
            let conn = db(&core).unwrap();
            let pending: i64 = conn.query_row("SELECT count(*) FROM work_cleanup_pending WHERE sid=?", [&sid], |r| r.get(0)).unwrap();
            assert_eq!(pending, if registration { 0 } else { 2 });
        }
        let expected_b = if global { "failed" } else if local { "active" } else { "stopping" };
        assert_eq!(grant(&exec_b), (expected_b.into(), !local));
        db(&core).unwrap().execute_batch("DROP TRIGGER skip_cleanup_abort; DROP TRIGGER IF EXISTS deny_pending; DROP TRIGGER IF EXISTS reject_b").unwrap();
        let listed = work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
        let reopened = listed["work"].as_array().unwrap().iter()
            .find(|w| w["id"] == work.as_str()).unwrap().clone();
        if registration {
            assert_eq!(reopened["state"], "failed");
            assert_eq!(reopened["reason"], "cleanup_registration_failed");
        } else {
            assert_eq!(reopened["state"], "open");
            assert!(reopened["runner"].is_null());
            assert!(reopened["executionId"].is_null());
        }
        let kept = listed["work"].as_array().unwrap().iter().find(|w| w["id"] == work_b).unwrap();
        assert_eq!(kept["state"], if global { "failed" } else { "active" });
        assert_eq!(kept["runner"], "B");
        assert_eq!(kept["executionId"], exec_b);
        let ended: (bool, String, i64) = db(&core).unwrap().query_row(
            "SELECT g.live,g.ended,r.seq FROM work_grants g JOIN work_reports r ON r.execution=g.execution WHERE g.execution=?",
            [&exec_b], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        let expected_end = if global { "cleanup_failed" } else if ack { "step_failed" } else { "step_ended" };
        assert_eq!(ended, (false, expected_end.into(), public.1.unwrap()));
        {
            let conn = db(&core).unwrap();
            let (live, ended): (bool, Option<String>) = conn.query_row(
                "SELECT live,ended FROM work_grants WHERE execution=?", [&execution], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
            assert!(!live);
            assert_eq!(ended.as_deref(), Some(if registration { "cleanup_failed" } else { "step_skipped" }));
            let pending: i64 = conn.query_row("SELECT count(*) FROM work_cleanup_pending WHERE sid=?", [&sid], |r| r.get(0)).unwrap();
            assert_eq!(pending, 0);
            let releases: i64 = conn.query_row(
                "SELECT count(*) FROM messages WHERE session_id=? AND visibility='work-event' AND json_extract(content,'$.workId')=? AND json_extract(content,'$.action')='release'",
                params![sid, work], |r| r.get(0)).unwrap();
            assert_eq!(releases, if registration { 0 } else { 1 });
        }
        work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
        {
            let conn = db(&core).unwrap();
            let releases: i64 = conn.query_row(
                "SELECT count(*) FROM messages WHERE session_id=? AND visibility='work-event' AND json_extract(content,'$.workId')=? AND json_extract(content,'$.action')='release'",
                params![sid, work], |r| r.get(0)).unwrap();
            assert_eq!(releases, if registration { 0 } else { 1 }, "重复恢复无副作用");
        }

        // A failed assignment stays terminal. Verify a distinct subsequent
        // claim cannot be released by a stale record for the first grant.
        let target = if registration {
            let owner = step_turn(&core, &sid, "A", "later", "later");
            let jobs = work_call(&owner,"later",publish_input("next assignment")).unwrap();
            owner.finish();
            jobs[0]["id"].as_str().unwrap().to_owned()
        } else { work.clone() };
        let reclaim = work_turn(&core, &sid, "A");
        let job = work_call(&reclaim, "reclaim-cleanup", json!({"action":"claim","id":target})).unwrap();
        let new_exec = job["executionId"].as_str().unwrap().to_owned();
        assert_ne!(new_exec, execution);
        db(&core).unwrap().execute(
            "INSERT OR REPLACE INTO work_cleanup_pending(sid,client_send_id,member,step_id,attempt_id,work,execution) VALUES(?1,'task','A',?2,'att-a',?3,?4)",
            params![sid, turn_a.lease["stepId"].as_str().unwrap_or("step-a"), work, execution],
        ).unwrap();
        work::rpc(&core, "group.work.list", &json!({"groupId":sid})).unwrap();
        {
            let conn = db(&core).unwrap();
            let (state, runner, current): (String, Option<String>, Option<String>) = conn.query_row(
                "SELECT state,runner,execution FROM group_work WHERE id=?", [&target], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
            assert_eq!(state, "active");
            assert_eq!(runner.as_deref(), Some("A"));
            assert_eq!(current.as_deref(), Some(new_exec.as_str()));
            let live: bool = conn.query_row("SELECT live FROM work_grants WHERE execution=?", [&new_exec], |r| r.get(0)).unwrap();
            assert!(live, "后续新认领的授权不能被旧清理释放");
            let pending: i64 = conn.query_row("SELECT count(*) FROM work_cleanup_pending WHERE sid=?", [&sid], |r| r.get(0)).unwrap();
            assert_eq!(pending, 0);
        }
        reclaim.finish();
        host.abort();
        let _ = host.await;
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn skip_keeps_public_progress_originals_and_submit_action_is_unreachable() {
        let scratch = Scratch::new();
        let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let tasks = work_call(
            &owner,
            "publish-orig",
            json!({"action":"publish","tasks":[{"title":"orig"}]}),
        )
        .unwrap();
        owner.finish();
        let work = tasks[0]["id"].as_str().unwrap().to_owned();
        let mut b = step_turn(&core, &sid, "B", "step-b", "att-b");
        b.running = RunningStep::register(&core, &sid, &b).unwrap();
        let floor = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let front = crate::native::chat::speech::reserve(floor.clone()).await;
        b.speech = Some(std::sync::Arc::new(crate::native::chat::speech::Speech::new(
            floor.clone(),
            front,
            0,
        )));
        // 真实可达：成员用 group_send 发公开进度（source=progress），不置位 submitted()。
        let receipt = crate::native::chat::speech::call(
            &b,
            &json!({"id":"c1","name":"group_send","input":{"message":"我先发进度"}}),
        )
        .unwrap();
        assert_eq!(receipt["ok"], true);
        let speech = b.speech.clone().unwrap();
        assert!(speech.submitted().is_none());
        // 当前运行时的可达工作动作没有 submit（f8eb0f2 已移除），真实调用被拒，
        // 因此没有任何生产入口能产生 source=submit + workSeq。
        assert!(work_call(&b, "try-submit", json!({"action":"submit","id":work,"message":"收尾"})).is_err());
        let snapshot = |core: &Core| -> (i64, Option<i64>) {
            let conn = db(core).unwrap();
            let count: i64 = conn
                .query_row(
                    "SELECT count(*) FROM messages WHERE session_id=? AND visibility='public'",
                    [&sid],
                    |r| r.get(0),
                )
                .unwrap();
            let seq: Option<i64> = conn
                .query_row(
                    "SELECT max(seq) FROM messages WHERE session_id=? AND visibility='public'",
                    [&sid],
                    |r| r.get(0),
                )
                .unwrap();
            (count, seq)
        };
        let before = snapshot(&core);
        let skipped = handle(
            &core,
            "group.step.skip",
            &json!({"groupId":sid,"stepId":"step-b","attemptId":"att-b"}),
        )
        .await
        .unwrap();
        assert_eq!(skipped["skipped"], true);
        // 跳过不改写也不删除已发公开原件，且不把进度发言记作已交卷。
        assert_eq!(snapshot(&core), before);
        assert!(speech.submitted().is_none());
        b.finish();
        forget(&sid);
        drop(core);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
    async fn running_step_counts_two_loopback_dispatches() {
        use std::time::Duration;
        use tokio::time::timeout;
        let root = Scratch::new();
        let mut core = crate::native::fixture::core(&root.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap().into();
        let sid = tracked_group(&core);
        let mut turn = step_turn(&core, &sid, "B", "step-b", "attempt-b");
        let running = RunningStep::register(&core, &sid, &turn).unwrap().unwrap();
        turn.running = Some(running.clone());
        let mut cfg = model::Config::load(&core, &sid, Some("B")).unwrap();
        let label = "split-carrier";
        let (url, server) = crate::gateway::tests::sequence(label, false, 2, None).await;
        cfg.provider = json!({"base_url":url,"api_key":"synthetic-gateway-test","models":[{"id":label}]});
        cfg.model = label.into();
        cfg.window = 1048576;
        let defs = json!([]);
        let messages = [json!({"role":"user","content":"O2 dispatch"})];
        let budget = json!({"localInputTokens":8,"messageCount":1,"messageHash":"o2","scope":"group"});
        assert_eq!(running.gateway_attempts(), 0);
        for expected in 1..=2 {
            let mut record = usage::Record::begin(&turn, &cfg, "main", &budget, None).unwrap();
            let output = timeout(Duration::from_secs(15), model::request(
                &turn, &cfg, "O2", &messages, &defs, &mut record, || Ok(())
            )).await.expect("loopback dispatch timed out").unwrap();
            assert_eq!(output.reply.text, label);
            assert_eq!(running.gateway_attempts(), expected);
            assert_eq!(running.progress(true)["gatewayAttempts"], expected);
        }
        timeout(Duration::from_secs(10), server).await.expect("missing loopback POST").unwrap();
        turn.finish();
        forget(&sid);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL"]
    async fn running_step_rejected_conversion_sends_nothing() {
        use tokio::time::{timeout, Duration};
        let root = Scratch::new();
        let mut core = crate::native::fixture::core(&root.0);
        core.sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap().into();
        let sid = tracked_group(&core);
        let mut turn = step_turn(&core, &sid, "B", "step-b", "attempt-b");
        turn.running = RunningStep::register(&core, &sid, &turn).unwrap();
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut cfg = model::Config::load(&core, &sid, Some("B")).unwrap();
        cfg.model = "split-carrier".into();
        cfg.window = 1048576;
        cfg.provider = json!({"base_url":format!("http://{}", server.local_addr().unwrap()),
            "api_key":"bad\0key","models":[{"id":cfg.model}]});
        let budget = json!({"localInputTokens":8,"messageCount":1,"messageHash":"o2","scope":"group"});
        assert!(cfg.provider["api_key"].as_str().unwrap().as_bytes().contains(&0));
        for reject_source in [true, false] {
            let mut record = usage::Record::begin(&turn, &cfg, "main", &budget, None).unwrap();
            let messages = [json!({"role":"user","content":"O2 dispatch"})];
            let result = timeout(Duration::from_secs(5), model::request(
                &turn, &cfg, "O2", &messages, &json!([]), &mut record, || {
                    if reject_source { Err(failed("source_preflight")) } else { Ok(()) }
                }
            )).await.expect("unexpected dispatch");
            let error = result.err().expect("request must be rejected");
            assert!(error.message.contains(if reject_source { "source_preflight" } else { "NUL" }), "{}", error.message);
            assert_eq!(turn.running.as_ref().unwrap().gateway_attempts(), 0);
        }
        assert!(timeout(Duration::from_millis(250), server.accept()).await.is_err());
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn capacity_wait_cancel_does_not_count_gateway_attempts() {
        let scratch = Scratch::new();
        let (core, _frames) = crate::native::fixture::with_pipe(&scratch.0);
        let sid = tracked_group(&core);
        let mut b = step_turn(&core, &sid, "B", "step-b", "att-b");
        let running = RunningStep::register(&core, &sid, &b).unwrap().unwrap();
        b.running = Some(running.clone());
        let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
        let held = slots.clone().acquire_owned().await.unwrap();
        {
            let pending = model::reserve_slot(&b, slots.clone());
            tokio::pin!(pending);
            tokio::select! {
                biased;
                _ = &mut pending => panic!("容量未释放时不应结束等待"),
                _ = std::future::ready(()) => {}
            }
            // 排队期间被用户跳过：不计数 gatewayAttempts。
            running.mark_skipped(&core);
            let err = pending.await.unwrap_err();
            assert_eq!(err.message, "cancelled");
        }
        assert_eq!(running.gateway_attempts(), 0);
        drop(held);
        b.finish();
        forget(&sid);
        drop(core);
    }

    #[tokio::test]
    async fn omitted_client_send_id_writes_group_tasks_for_delegation_survival() {
        let scratch = Scratch::new();
        let (core, sid, host) = scheduling_fixture(&scratch);
        let resp = handle(
            &core,
            "group.send",
            &json!({"groupId": sid, "text": "@B 开始", "speaker": "B"}),
        )
        .await
        .unwrap();
        let client_send_id = resp["receipt"]["clientSendId"]
            .as_str()
            .expect("omitted clientSendId must synthesize a durable send id");
        assert!(!client_send_id.is_empty());
        let task_status: String = db(&core)
            .unwrap()
            .query_row(
                "SELECT status FROM group_tasks WHERE group_id=?1 AND client_send_id=?2",
                params![sid, client_send_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(matches!(task_status.as_str(), "accepted" | "running" | "completed" | "failed"));
        let _ = cancel(&core, &sid, None).await;
        host.abort();
        let _ = host.await;
        let _ = drain(&core, &sid).await;
        forget(&sid);
        drop(core);
    }

    #[test]
    fn pending_work_derives_delegations_running_and_ready_for_delivery_and_result() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let child_a = new_id();
        let child_b = new_id();
        let now = now_ms();
        {
            let c = db(&core).unwrap();
            for (cid, title) in [(&child_a, "子群A"), (&child_b, "子群B")] {
                c.execute(
                    "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at,owner_member_id)
                     VALUES(?1,?2,'group','general',?3,?3,?4)",
                    params![cid, title, now, format!("p-{cid}")],
                )
                .unwrap();
                c.execute(
                    "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                     VALUES(?1,?2,?3,'A','群主A',1,1,1,0)",
                    params![format!("p-{cid}"), cid, sid],
                )
                .unwrap();
            }
            c.execute(
                "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
                 VALUES('W1',?1,'统筹','A','active','A','exec-1',?2)",
                params![sid, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,ended,started_at,ended_at)
                 VALUES('exec-1','W1','A',7,'req-parent','step-1',0,1,'step_ended',?1,?1)",
                params![now],
            )
            .unwrap();
            // Child A: still running, with an in-flight `delivery` event.
            c.execute(
                "INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('del-a',?1,'A','send-p','exec-1','ck-a','fp-a','send',?2,?3,'ts-a',1,'running',?4),
                       ('del-b',?1,'A','send-p','exec-1','ck-b','fp-b','send',?5,?6,'ts-b',1,'completed',?4)",
                params![sid, child_a, format!("p-{child_a}"), now, child_b, format!("p-{child_b}")],
            )
            .unwrap();
            c.execute(
                "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated,request_id,published_seq)
                 VALUES('Wc-a',?1,'子工单',?2,'active','c1','exec-ca',?3,'del-a',1)",
                params![child_a, format!("p-{child_a}"), now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,started_at)
                 VALUES('exec-ca','Wc-a','c1',1,'del-a','s-ca',1,1,?1)",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at,author)
                 VALUES('mc-a',?1,2,'assistant','中期汇报','public',?2,'c1')",
                params![child_a, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_reports(execution,seq) VALUES('exec-ca',2)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES(?1,'delivery','Wc-a',2,'del-a',NULL)",
                params![format!("p-{child_a}")],
            )
            .unwrap();
        }
        let mut chain = Chain::default();
        chain.requests.insert(
            "req-parent".into(),
            Request {
                continuations: Vec::new(),
                direct_owner: false,
                board: Default::default(),
                experiment: String::new(),
                claims: HashMap::new(),
                client: Some("send-p".into()),
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
                had_public_reply: false,
            },
        );
        // Running child A stays in delegationsRunning AND its delivery produces delegationsReady.
        let pending = chain.pending_work(&core, &sid).unwrap();
        assert_eq!(pending["delegationsRunning"], json!(["req-parent"]));
        let ready = pending["delegationsReady"]["req-parent"].as_array().unwrap();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0]["member"], "A");
        assert_eq!(ready[0]["work"], "W1");
        assert_eq!(ready[0]["claimSeq"], 7);
        assert_eq!(ready[0]["execution"], "exec-1");

        // Consume delivery and emit terminal result for child B; child A still running.
        {
            let c = db(&core).unwrap();
            c.execute("UPDATE participation_events SET consumed='read'", []).unwrap();
            c.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES(?1,'result','del-b',0,'del-b','completed')",
                params![format!("p-{child_b}")],
            )
            .unwrap();
        }
        let pending2 = chain.pending_work(&core, &sid).unwrap();
        assert_eq!(pending2["delegationsRunning"], json!(["req-parent"]));
        assert_eq!(
            pending2["delegationsReady"]["req-parent"][0]["work"],
            "W1"
        );
        forget(&sid);
    }

    #[test]
    fn delegation_resume_link_binds_exact_work_for_owner_and_non_owner_without_hijack() {
        let scratch = Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let child = new_id();
        let now = now_ms();
        {
            let c = db(&core).unwrap();
            c.execute(
                "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at)
                 VALUES(?1,'子群','group','general',?2,?2)",
                params![child, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('p-a',?1,?2,'A','群主A',1,1,1,0),
                       ('p-b',?1,?2,'B','成员B',1,1,0,0)",
                params![child, sid],
            )
            .unwrap();
            // Owner A holds W1 (claim_seq=5, step_ended), non-owner B holds W2 (claim_seq=9, step_ended).
            c.execute(
                "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
                 VALUES('W1',?1,'群主工单','A','active','A','exec-a1',?2),
                       ('W2',?1,'成员工单','A','active','B','exec-b1',?2)",
                params![sid, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,ended,started_at,ended_at)
                 VALUES('exec-a1','W1','A',5,'req-1','s-a1',0,1,'step_ended',?1,?1),
                       ('exec-b1','W2','B',9,'req-1','s-b1',0,1,'step_ended',?1,?1)",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('del-a',?1,'A','send-1','exec-a1','ck-a','fp-a','send',?2,'p-a','ts-a',1,'completed',?3),
                       ('del-b',?1,'B','send-1','exec-b1','ck-b','fp-b','send',?2,'p-b','ts-b',1,'completed',?3)",
                params![sid, child, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO participation_events(participant,kind,ref,version,request,outcome)
                 VALUES('p-a','result','del-a',0,'del-a','completed')",
                [],
            )
            .unwrap();
        }

        // 1. Ordinary owner reaction candidate consuming pending delegation reminder resolves exact W1 link.
        let owner_reaction = json!({"requestId":"req-1","memberId":"A","source":"reaction","mode":"owner"});
        let link_a = delegation_resume_link(&core, &sid, &owner_reaction)
            .unwrap()
            .expect("ordinary owner candidate should resolve exact delegation work link");
        assert_eq!(link_a["id"], "W1");
        assert_eq!(link_a["owner"], "A");
        assert_eq!(link_a["runner"], "A");
        assert_eq!(link_a["claim"], 5);

        // 2. Non-owner B waking from delegation uses confirmed owner A as work::link actor (no work_role_denied!)
        //    and successfully renews W2 with the same claim_seq=9 via Attempt::resume_work().
        let rev_b = roster(&db(&core).unwrap(), &sid)
            .unwrap()
            .into_iter()
            .find(|m| m.id == "B")
            .unwrap()
            .revision;
        let non_owner_lease = json!({
            "requestId": "req-1",
            "stepId": "s-b2",
            "memberId": "B",
            "configRevision": rev_b,
            "source": "delegation-settled",
            "mode": "reaction",
            "delegationWake": {"execution": "exec-b1", "work": "W2", "claimSeq": 9, "eventSeq": 2},
        });
        let link_b = delegation_resume_link(&core, &sid, &non_owner_lease)
            .unwrap()
            .expect("non-owner delegation wake must resolve exact work using confirmed owner actor");
        assert_eq!(link_b["id"], "W2");
        assert_eq!(link_b["owner"], "A");
        assert_eq!(link_b["runner"], "B");
        assert_eq!(link_b["claim"], 9);
        let turn_b = Turn::begin(&core, &sid, non_owner_lease).unwrap();
        let mut attempt_b = model::Attempt::default();
        attempt_b.resume_work(&turn_b, link_b).unwrap();
        assert_eq!(attempt_b.resumed_work.as_deref(), Some("W2"));
        let renewed_claim: i64 = db(&core)
            .unwrap()
            .query_row(
                "SELECT g.claim_seq FROM group_work w JOIN work_grants g ON g.execution=w.execution WHERE w.id='W2' AND g.live=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(renewed_claim, 9);
        turn_b.finish();

        // 3. Re-claimed work with a new claim_seq (or unrelated work) is NEVER hijacked.
        {
            let c = db(&core).unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,ended,started_at,ended_at)
                 VALUES('exec-a2','W1','A',99,'req-1','s-a2',0,1,'step_ended',?1,?1)",
                params![now],
            )
            .unwrap();
            c.execute("UPDATE group_work SET execution='exec-a2' WHERE id='W1'", []).unwrap();
        }
        let owner_wake = json!({
            "requestId": "req-1",
            "memberId": "A",
            "source": "delegation-settled",
            "mode": "owner",
            "delegationWake": {"execution": "exec-a1", "work": "W1", "claimSeq": 5, "eventSeq": 1},
        });
        assert!(
            delegation_resume_link(&core, &sid, &owner_wake)
                .unwrap()
                .is_none(),
            "different claim_seq must never auto-resume"
        );
        forget(&sid);
    }

    #[tokio::test]
    async fn revocation_converges_sleeping_parent_chain_without_reauthorization() {
        let scratch = Scratch::new();
        let (core, parent_sid, host) = scheduling_fixture(&scratch);
        let child_sid = new_id();
        let now = now_ms();
        {
            let c = db(&core).unwrap();
            c.execute(
                "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at)
                 VALUES(?1,'子群','group','general',?2,?2)",
                params![child_sid, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('p-owner',?1,?2,'A','群主A',1,1,1,0)",
                params![child_sid, parent_sid],
            )
            .unwrap();
            c.execute(
                "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
                 VALUES(?1,'send-parent','group','fp-p',1,'accepted'),
                       (?2,'send-child','group','fp-c',1,'accepted')",
                params![parent_sid, child_sid],
            )
            .unwrap();
            c.execute(
                "UPDATE group_tasks SET status='running' WHERE (group_id=?1 AND client_send_id='send-parent') OR (group_id=?2 AND client_send_id='send-child')",
                params![parent_sid, child_sid],
            )
            .unwrap();
            c.execute(
                "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
                 VALUES('W1',?1,'统筹','A','active','A','exec-1',?2)",
                params![parent_sid, now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,ended,started_at,ended_at)
                 VALUES('exec-1','W1','A',5,'req-parent','s1',0,1,'step_ended',?1,?1)",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('del-1',?1,'A','send-parent','exec-1','ck-1','fp-1','send',?2,'p-owner','send-child',1,'running',?3)",
                params![parent_sid, child_sid, now],
            )
            .unwrap();
        }

        // Start parent chain, run owner wave 1, finish wave 1 -> parent enters delegation sleep.
        let members = roster(&db(&core).unwrap(), &parent_sid).unwrap();
        {
            let state = slot(&parent_sid);
            let mut chain = state.chain.lock().await;
            *chain = Chain::default();
            chain.epoch = new_id();
            chain.revision = revision(&members, Some("A"));
            chain.requests.insert(
                "req-parent".into(),
                Request {
                    continuations: Vec::new(),
                    direct_owner: false,
                    board: Default::default(),
                    experiment: String::new(),
                    claims: HashMap::new(),
                    client: Some("send-parent".into()),
                    failures: HashMap::new(),
                    settled: false,
                    meter: Meter::default(),
                    final_text: None,
                    had_public_reply: false,
                },
            );
            chain.start(&core, &parent_sid, false).unwrap();
            let args = json!({
                "groupId": parent_sid,
                "requestId": "req-parent",
                "clientSendId": "send-parent",
                "userSeq": 1,
                "visibilitySeq": 1,
                "rosterRevision": chain.revision,
                "members": members.iter().map(|m| json!({"id": m.id, "configRevision": m.revision})).collect::<Vec<_>>(),
                "mentionedIds": [],
                "ownerId": "A",
                "parallel": true,
                "reactionsEnabled": true,
                "maxRounds": 6,
            });
            chain.call("admit", args).await.unwrap();
            let lease = chain.next_batch(&core, &parent_sid).await.unwrap()["dispatch"][0].clone();
            chain
                .call("complete", json!({"lease": lease, "status": "passed", "routeIds": []}))
                .await
                .unwrap();
            chain.advance(&core, &parent_sid).await.unwrap();
            assert!(chain.run.is_some(), "parent chain should sleep while del-1 is running");
            assert_eq!(chain.status, "running");
        }

        // Revoke participation so notify_delegation trigger produces ZERO participation_events,
        // then settle the child delegation -> child settle() notifies active parent chain to converge.
        db(&core)
            .unwrap()
            .execute(
                "UPDATE external_participants SET revoked=?1 WHERE id='p-owner'",
                params![now],
            )
            .unwrap();
        let mut child_chain = Chain::default();
        child_chain.requests.insert(
            "del-1".into(),
            Request {
                continuations: Vec::new(),
                direct_owner: false,
                board: Default::default(),
                experiment: String::new(),
                claims: HashMap::new(),
                client: Some("send-child".into()),
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
                had_public_reply: false,
            },
        );
        child_chain
            .settle(&core, &child_sid, "del-1", "cancelled", "cancelled", true)
            .unwrap();

        // Confirm zero participation_events were generated (revoked suppressed them).
        let event_count: i64 = db(&core)
            .unwrap()
            .query_row("SELECT count(*) FROM participation_events", [], |r| r.get(0))
            .unwrap();
        assert_eq!(event_count, 0);

        // Wait briefly for spawned notify_parent_chain to settle the sleeping parent chain.
        let mut converged = false;
        for _ in 0..40 {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            let state = slot(&parent_sid);
            let chain = state.chain.lock().await;
            if chain.run.is_none() && chain.status == "completed" {
                converged = true;
                break;
            }
        }
        assert!(converged, "sleeping parent chain must converge immediately after revoked delegation settles");
        // Confirm no new work grant was issued (never re-authorized revoked member).
        let grant_count: i64 = db(&core)
            .unwrap()
            .query_row("SELECT count(*) FROM work_grants WHERE work='W1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(grant_count, 1);

        host.abort();
        let _ = host.await;
        let _ = drain(&core, &parent_sid).await;
        let _ = drain(&core, &child_sid).await;
        forget(&parent_sid);
        forget(&child_sid);
        drop(core);
    }
}

/// 跳过时释放本步认领的正式工作。失败必须变成可归因的链错误，
/// 不允许只写日志后静默推进（审查发现 4）。
fn release_skipped_work(turn: &Turn) -> Result<Option<RpcError>, RpcError> {
    let context = |err: RpcError| failed(format!("跳过时释放工作失败：{}", err.message));
    work::skip_release(turn).map(|deferred| deferred.map(context)).map_err(context)
}

/// Archiving requires a chain with no paused step. A chain that is locked
/// right now counts as busy: never block or cancel from the archive path.
pub(super) fn archive_idle(sid: &str) -> Result<(), RpcError> {
    let state = slot(sid);
    let chain = state
        .chain
        .try_lock()
        .map_err(|_| invalid("busy: 群正在执行任务"))?;
    if !chain.pauses.is_empty() {
        return Err(invalid("busy: 群还有暂停等待重试的步骤"));
    }
    Ok(())
}

fn kill_job(chain: &Chain, p: &Value) -> RpcResult {
    let id = required(p, "jobId")?;
    let job = chain.job_stops.get(id).ok_or_else(|| invalid("未知作业或作业已结束"))?;
    if job.kind != "command" { return Err(invalid("只可终止后台命令")); }
    if opt(p,"memberId")?.is_some_and(|member| member != job.member_id) {
        return Err(invalid("作业不属于指定成员"));
    }
    job.kill()
}

pub(super) async fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    if !is_group(&*db(core)?, sid)? {
        return Err(invalid("目标不是组会话"));
    }
    if matches!(
        method,
        "group.send" | "group.step.retry" | "group.step.end" | "group.step.skip" | "group.job.kill"
    ) {
        store::require_active(&*db(core)?, sid)?;
        if method == "group.send" {
            store::require_workspace_not_reclaimed(&*db(core)?, sid)?;
        }
    }
    let state = slot(sid);
    let _writing = state.enter()?;
    let mut chain = state.chain.lock().await;
    match method {
        "group.chain" => Ok(chain.snapshot(sid)),
        "group.send" => send(core, sid, p, &mut chain, false, None).await,
        "group.step.skip" => skip(core, sid, p, &mut chain),
        "group.job.kill" => kill_job(&chain, p),
        _ => {
            if owner(&*db(core)?, sid)?.is_none() {
                return Err(invalid("owner_required"));
            }
            let response = chain
                .claim(core, sid, p, method == "group.step.retry")
                .await;
            if let Err(err) = &response
                && chain.run.is_some()
                && err.code != -32602
            {
                chain.fail(core, sid, err)
            }
            response
        }
    }
}

pub(super) async fn cancel(core: &Core, sid: &str, member: Option<&str>) -> RpcResult {
    participation::stop(core,sid,member)?;
    let state = slot(sid);
    let mut chain = state.chain.lock().await;
    if let Some(id) = member
        && !roster(&*db(core)?, sid)?.iter().any(|m| m.id == id)
    {
        return Err(invalid("成员不在群中"));
    }
    let mut response = if chain.run.is_some() {
        chain.call("cancel", json!({"memberId":member})).await?
    } else {
        json!({"cancelled":false,"reactionChainStopped":false})
    };
    if response["reactionChainStopped"] == true {
        for job in chain.job_stops.values() {
            job.send_stop(JobStop::Cancel);
        }
        chain.job_ready.clear();
        if state.active.lock().unwrap().is_empty() && chain.job_stops.is_empty() {
            chain.advance(core, sid).await?;
        }
        state.cancel_active(core, None);
    }
    response["sessionId"] = json!(sid);
    response["groupId"] = json!(sid);
    response["reason"] = json!(if response["reactionChainStopped"] == true {
        "已停止反应链"
    } else {
        "没有运行中的反应链"
    });
    Ok(response)
}

const SKIP_PAUSED_HINT: &str = "该步骤已因自动纠正暂停，请改用 group.step.end 结束该步";
const SKIP_CONFLICT: &str = "stepId 与 memberId 指向不同的步骤";
const SKIP_STALE: &str = "该步骤已变化，请刷新后重试";

fn skip_text<'a>(p: &'a Value, key: &str) -> Result<Option<&'a str>, RpcError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s)),
        Some(Value::String(_)) => Err(invalid(format!("{key} 不能为空"))),
        Some(_) => Err(invalid(format!("{key} 必须是字符串"))),
    }
}

fn skip_result(step: &RunningStep, already: bool) -> Value {
    if already {
        json!({"ok":true,"alreadySkipped":true,"stepId":step.step_id,"attemptId":step.attempt_id,"memberId":step.member_id})
    } else {
        json!({"ok":true,"skipped":true,"stepId":step.step_id,"attemptId":step.attempt_id,"memberId":step.member_id})
    }
}

/// Local-only single-step skip. Never holds the chain lock while waiting for
/// the step to unwind: it only marks the step and sends its cancel signal.
fn skip(core: &Core, sid: &str, p: &Value, chain: &mut Chain) -> RpcResult {
    let step_id = skip_text(p, "stepId")?;
    let member_id = skip_text(p, "memberId")?;
    let attempt = skip_text(p, "attemptId")?;
    if step_id.is_none() && member_id.is_none() {
        return Err(invalid("缺少有效字符串 stepId 或 memberId"));
    }
    // Only an exact replay can cross chain epochs. The history event also
    // exists for sends without a client receipt. Its payload carries the
    // scheduler attempt, while history_events.attempt_id is a model attempt.
    if let (Some(id), Some(a)) = (step_id, attempt)
        && running_step(sid, id).is_none()
        && !chain.pauses.contains_key(id)
    {
        let conn = db(core)?;
        let mut stmt = conn.prepare(
            "SELECT e.owner,b.data,b.codec,e.bytes,e.original_digest FROM history_events e
             JOIN history_bytes b ON b.id=e.payload AND b.session_id=e.session_id AND b.owner=e.owner
             WHERE e.session_id=? AND e.step=? AND e.kind='step.skipped'")?;
        let mut rows = stmt.query(params![sid, id])?;
        while let Some(row) = rows.next()? {
            let member: String = row.get(0)?;
            let bytes = history::decode(row.get(1)?, &row.get::<_, String>(2)?, row.get(3)?, &row.get::<_, String>(4)?)?;
            let detail: Value = serde_json::from_slice(&bytes)?;
            if detail["stepId"] == id && detail["attemptId"] == a && detail["memberId"] == member
                && detail["status"] == "cancelled" && detail["reasonCode"] == "user_skipped"
            {
                if member_id.is_some_and(|m| m != member) {
                    return Err(invalid(SKIP_CONFLICT));
                }
                return Ok(json!({"ok":true,"alreadySkipped":true,"stepId":id,"attemptId":a,"memberId":member}));
            }
        }
    }
    // Paused steps are handled by group.step.end, never by skipping.
    let paused_by_step = step_id.and_then(|id| chain.pauses.get(id));
    let paused_by_member = member_id.and_then(|member| {
        chain
            .pauses
            .values()
            .find(|pause| pause.lease["memberId"] == member)
    });
    if let Some(pause) = paused_by_step {
        if let Some(member) = member_id
            && pause.lease["memberId"] != member
        {
            return Err(invalid(SKIP_CONFLICT));
        }
        if let Some(a) = attempt
            && pause.lease["attemptId"] != a
        {
            return Err(invalid(SKIP_STALE));
        }
        return Err(invalid(SKIP_PAUSED_HINT));
    }
    if let Some(pause) = paused_by_member {
        if let Some(id) = step_id
            && pause.lease["stepId"] != id
        {
            return Err(invalid(SKIP_CONFLICT));
        }
        return Err(invalid(SKIP_PAUSED_HINT));
    }
    let active_by_step = step_id.and_then(|id| running_step(sid, id));
    let active_by_member = member_id.and_then(|member| {
        running_steps(sid)
            .into_iter()
            .find(|step| step.member_id == member)
    });
    let active = match (step_id, member_id) {
        (Some(_), Some(_)) => match (active_by_step, active_by_member) {
            (Some(step), Some(other)) if step.step_id != other.step_id => {
                return Err(invalid(SKIP_CONFLICT));
            }
            (Some(step), _) => {
                if step.member_id != member_id.unwrap_or_default() {
                    return Err(invalid(SKIP_CONFLICT));
                }
                Some(step)
            }
            (None, Some(_)) => return Err(invalid(SKIP_CONFLICT)),
            (None, None) => None,
        },
        (Some(_), None) => active_by_step,
        (None, Some(_)) => active_by_member,
        (None, None) => None,
    };
    if let Some(step) = active {
        if let Some(a) = attempt
            && step.attempt_id != a
        {
            return Err(invalid(SKIP_STALE));
        }
        if step.skipped() {
            return Ok(skip_result(&step, true));
        }
        step.mark_skipped(core);
        return Ok(skip_result(&step, false));
    }
    // A finished step is never mutated. A repeated skip of a user-skipped
    // step is idempotent; anything else is a clear refusal.
    let finished = chain.steps.iter().rev().find(|s| match (step_id, member_id) {
        (Some(id), Some(member)) => s["stepId"] == id && s["memberId"] == member,
        (Some(id), None) => s["stepId"] == id,
        (None, Some(member)) => s["memberId"] == member,
        (None, None) => false,
    });
    if finished.is_none() && let (Some(id), Some(member)) = (step_id, member_id) {
        if chain
            .steps
            .iter()
            .any(|s| s["stepId"] == id && s["memberId"] != member)
            || chain
                .steps
                .iter()
                .any(|s| s["memberId"] == member && s["stepId"] != id)
        {
            return Err(invalid(SKIP_CONFLICT));
        }
    }
    if let Some(step) = finished {
        if let Some(a) = attempt
            && step["attemptId"] != a
        {
            return Err(invalid(SKIP_STALE));
        }
        if step["reasonCode"] == "user_skipped" {
            return Ok(json!({"ok":true,"alreadySkipped":true,"stepId":step["stepId"],
                "attemptId":step["attemptId"],"memberId":step["memberId"]}));
        }
        return Err(invalid(if step["status"] == "cancelled" {
            "该步骤已结束，不能跳过"
        } else {
            "该步骤已完成，不能跳过"
        }));
    }
    Err(invalid(if step_id.is_some() {
        "找不到指定的运行中步骤"
    } else {
        "该成员当前没有运行中的步骤"
    }))
}

impl Chain {
    pub(super) fn reserve(&mut self, turn: &Turn, key: &str) -> Result<(), RpcError> {
        turn.check()?;
        let req = self
            .requests
            .get_mut(required(&turn.lease, "requestId")?)
            .ok_or_else(|| failed("expired_request"))?;
        if req.claims.contains_key(key) {
            return Err(invalid("工作项已被认领，请改选其他编号或沉默"));
        }
        req.claims.insert(key.into(), turn.run_id.clone());
        Ok(())
    }
    pub(super) fn release_failed(&mut self, turn: &Turn, key: &str) {
        if let Some(req) = turn.lease["requestId"]
            .as_str()
            .and_then(|id| self.requests.get_mut(id))
            && req.claims.get(key) == Some(&turn.run_id)
        {
            req.claims.remove(key);
        }
    }
}

impl Chain {
    fn already_answered(&self, l: &Value) -> bool {
        l["forced"] != true
            && l["mode"] == "reaction"
            && l["triggerSeq"].as_i64().is_some_and(|seq| {
                self.answered
                    .contains(&(l["memberId"].as_str().unwrap_or_default().to_owned(), seq))
            })
    }
}
#[test]
fn free_trial_answer_scope() {
    let mut c = Chain::default();
    let mut l = json!({"memberId":"a","triggerSeq":3,"mode":"reaction"});
    assert!(!c.already_answered(&l));
    c.answered.insert(("a".into(), 3));
    assert!(c.already_answered(&l));
    for (k, v) in [
        ("forced", json!(true)),
        ("memberId", json!("b")),
        ("triggerSeq", json!(4)),
    ] {
        let old = l[k].take();
        l[k] = v;
        assert!(!c.already_answered(&l));
        l[k] = old;
    }
}

impl Chain {
    pub(super) fn board(&mut self, turn: &Turn) -> Result<&mut board::Board, RpcError> {
        turn.check()?;
        if self.epoch != turn.lease["chainEpoch"] || self.run.is_none() {
            return Err(failed("expired_board"));
        }
        self.requests
            .get_mut(required(&turn.lease, "requestId")?)
            .filter(|r| r.experiment == "P")
            .map(|r| &mut r.board)
            .ok_or_else(|| invalid("missing_trial_board"))
    }
}

// Exact work auto-renewal for steps waking from or consuming a cross-group
// delegation notice. Binds strictly to the original `(work, scope, runner, claim_seq)`
// from `d.execution -> work_grants`, uses the confirmed group owner as `work::link`
// actor, and never hijacks another work or re-opens a released/re-claimed grant.
fn delegation_resume_link(core: &Core, sid: &str, lease: &Value) -> Result<Option<Value>, RpcError> {
    if lease["privateNotice"] == true
        || !matches!(
            lease["source"].as_str(),
            Some("delegation-settled" | "reaction")
        )
    {
        return Ok(None);
    }
    let req_id = required(lease, "requestId")?;
    let member = required(lease, "memberId")?;
    let conn = db(core)?;
    let candidates: Vec<String> = if let Some(exec) = lease["delegationWake"]["execution"].as_str() {
        vec![exec.to_owned()]
    } else {
        participation::pending_delegations(&conn, sid)?
            .into_iter()
            .filter(|item| item.scope == req_id && item.member == member)
            .map(|item| item.execution)
            .collect()
    };
    if candidates.is_empty() {
        return Ok(None);
    }
    let Some(owner_actor) = owner(&conn, sid)? else {
        return Ok(None);
    };
    for orig_execution in candidates {
        let Some((orig_work, orig_claim_seq)) = conn
            .query_row(
                "SELECT g.work, g.claim_seq
                 FROM work_grants g
                 JOIN group_work w ON w.id = g.work
                 WHERE g.execution = ?1
                   AND w.sid = ?2
                   AND g.member = ?3
                   AND g.scope = ?4
                   AND g.same_instance = 1
                   AND g.claim_seq IS NOT NULL",
                params![orig_execution, sid, member, req_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()?
        else {
            continue;
        };
        let resumable: bool = conn.query_row(
            "SELECT EXISTS(
                SELECT 1
                FROM group_work w
                JOIN work_grants cg ON cg.execution = w.execution
                WHERE w.id = ?1
                  AND w.sid = ?2
                  AND w.runner = ?3
                  AND w.state = 'active'
                  AND cg.work = w.id
                  AND cg.member = ?3
                  AND cg.live = 0
                  AND cg.same_instance = 1
                  AND cg.ended = 'step_ended'
                  AND cg.claim_seq = ?4
                  AND NOT EXISTS (
                    SELECT 1 FROM temp.work_cleanup_blocked b WHERE b.execution = cg.execution
                  )
            )",
            params![orig_work, sid, member, orig_claim_seq],
            |r| r.get(0),
        )?;
        if !resumable {
            continue;
        }
        if let Ok(link) = work::link(&conn, sid, &owner_actor, &orig_work)
            && link["id"].as_str() == Some(orig_work.as_str())
            && link["runner"].as_str() == Some(member)
            && link["claim"].as_i64() == Some(orig_claim_seq)
        {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

pub(super) async fn notify_parent_chain(core: &Core, sid: &str) {
    let state = slot(sid);
    let Ok(_writing) = state.enter() else {
        return;
    };
    let mut chain = state.chain.lock().await;
    if chain.run.is_some()
        && let Err(err) = chain.advance(core, sid).await
    {
        chain.fail(core, sid, &err);
    }
}

// A directed private wake uses the existing scheduler without a synthetic
// group.send, user row or work grant. Active chains advance immediately to
// pick up delegation wakes or converge after settlement/revocation.
pub(super) async fn wake_member(core:&Core,sid:&str,member:&str,seq:i64)->Result<(),RpcError>{
    let state=slot(sid);
    let _writing=state.enter()?;
    let mut chain=state.chain.lock().await;
    if chain.run.is_some() {
        if let Err(err) = chain.advance(core, sid).await {
            chain.fail(core, sid, &err);
            return Err(err);
        }
        return Ok(());
    }
    let (members,owner,latest)={
        let c=db(core)?;
        if !participation::pending(&c,sid,member)? {return Ok(())}
        let owner=owner(&c,sid)?.ok_or_else(||invalid("owner_required"))?;
        let seq:i64=c.query_row("SELECT coalesce(max(seq),0) FROM messages WHERE session_id=?",[sid],|r|r.get(0))?;
        (roster(&c,sid)?,owner,seq)
    };
    if !chain.pauses.is_empty(){return Err(invalid("已有暂停的工作，请先处理"))}
    let request_id=new_id();
    *chain=Chain{epoch:new_id(),floor:chain.floor.clone(),revision:revision(&members,Some(&owner)),..Default::default()};
    chain.requests.insert(request_id.clone(),Request{continuations:Vec::new(),direct_owner:false,board:Default::default(),experiment:String::new(),
        claims:HashMap::new(),client:None,failures:HashMap::new(),settled:false,meter:Meter::default(),final_text:None,had_public_reply:false});
    chain.start(core,sid,false)?;
    let outside=!members.iter().any(|m|m.id==owner);
    let args=json!({"groupId":sid,"requestId":request_id,"visibilitySeq":latest,"rosterRevision":chain.revision,
        "members":members.iter().map(|m|json!({"id":m.id,"configRevision":m.revision})).collect::<Vec<_>>(),
        "speakerId":member,"privateNotice":true,"noticeSeq":seq,"mentionedIds":[],"ownerId":(!outside).then_some(owner),"parallel":false,
        "externalOwner":outside,"awaitingDecision":false,"reactionsEnabled":true,"maxRounds":1});
    let result=async{
        if chain.call("admit",args).await?["accepted"]!=true{return Err(failed("notice_admission_refused"))}
        chain.advance(core,sid).await
    }.await;
    if let Err(ref e)=result{chain.fail(core,sid,e);}
    result
}

pub(super) async fn independent_send(core:&Core,id:&str,action:&str,p:&Value)->RpcResult{
 let sid=required(p,"groupId")?;
 // `participant post` and `participant delegate` never write into an archived group.
 store::require_active(&*db(core)?,sid)?;
 store::require_workspace_not_reclaimed(&*db(core)?,sid)?;
 let state=slot(sid);
 let _writing=state.enter()?;
 // A retry only needs the durable receipt, even while the first reply owns the floor.
 let (existing,replayed)=independent::prepare(&*db(core)?,id,action,p)?;
 if replayed{return Ok(existing)}
 let floor=state.chain.lock().await.floor.clone();
 let _guard=speech::reserve(floor).await;
 let mut chain=state.chain.lock().await;
 let (d,replay)=independent::prepare(&*db(core)?,id,action,p)?;
 if replay{return Ok(d)}
 if action=="post"{
   let seq = ledger::accept(core,sid,Some(required(p,"text")?),&[],false,None,ledger::Target::External(None,&d))?;
   participation::dispatch(core);
   if let Some(seq) = seq {
       let (group_title, sender_name) = {
           let conn = db(core)?;
           let title: String = conn
               .query_row("SELECT title FROM sessions WHERE id=?1", [sid], |r| r.get(0))
               .unwrap_or_default();
           let sender: String = conn
               .query_row(
                   "SELECT name FROM external_participants WHERE id=?1",
                   [d["participantId"].as_str().unwrap_or_default()],
                   |r| r.get(0),
               )
               .unwrap_or_default();
           (title, sender)
       };
       let live_busy = core.is_busy(sid);
       let active = running(sid).len();
       let live_running = if active > 0 { active } else { usize::from(live_busy) };
       core.notify_session_activity(
           sid,
           json!({
               "busy": live_busy,
               "runningCount": live_running,
               "latestPublicSeq": seq,
               "completionNotice": {
                   "kind": "external_message",
                   "groupId": sid,
                   "groupTitle": group_title,
                   "senderName": sender_name,
                   "dedupeKey": format!("external:{seq}"),
                   "delegationRequestId": Value::Null,
               }
           }),
       );
   }
 }else{
   let args=json!({"text":required(p,"text")?,"clientSendId":d["clientSendId"]});
   send(core,sid,&args,&mut chain,false,Some((None,&d))).await?;
   cross::supervise(core.clone(),sid.to_owned(),required(&d,"requestId")?.to_owned());
 }
 independent::result(&*db(core)?,id,&d)
}

pub(super) async fn incoming(turn: &Turn, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    let state = slot(sid);
    let _writing = state.enter()?;
    let mut chain = state.chain.lock().await;
    let (d, replay) = cross::prepare(&*db(&turn.core)?, turn, p)?;
    if !replay {
        let args = json!({"text":required(p,"text")?,"clientSendId":d["clientSendId"]});
        send(&turn.core, sid, &args, &mut chain, false, Some((Some(turn), &d))).await?;
        event(
            &turn.core,
            &turn.sid,
            true,
            None,
            "group.settings.changed",
            json!({}),
        );
        cross::supervise(
            turn.core.clone(),
            sid.to_owned(),
            required(&d, "requestId")?.to_owned(),
        );
    }
    cross::receipt(&*db(&turn.core)?, turn, &d)
}
pub(super) async fn decision(turn: &Turn, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    let state = slot(sid);
    let mut chain = state.chain.lock().await;
    let request = opt(p,"requestId")?.unwrap_or_default();
    cross::verify_decision(&*db(&turn.core)?, turn, p, p["action"] == "cancel")?;
    if p["action"]=="cancel" && !chain.requests.get(request).is_some_and(|r| !r.settled) {
        return Err(invalid("request_closed"));
    }
    if p["action"] == "cancel" {
        chain.stop_one(&turn.core, sid, request).await?;
    } else {
        let msgs = cross::decide(turn, p)?;
        let changed=!msgs.is_empty();
        work::notify(&turn.core, sid, None, None, msgs);
        if !changed || !chain.requests.get(request).is_some_and(|r|!r.settled) {return Ok(json!({"requestId":request,"accepted":true}))}
        if p["action"] == "approve" {
            chain.call("resumeApproved",json!({"requestId":request})).await?;
        }
        chain.advance(&turn.core, sid).await?;
    }
    Ok(json!({"requestId":request,"accepted":true}))
}
impl Chain {
    async fn stop_one(&mut self, core: &Core, sid: &str, id: &str) -> Result<(), RpcError> {
        let response = self.call("cancel", json!({"requestId":id})).await?;
        self.job_ready.remove(id);
        for job in self.job_stops.values() {
            if job.request_id == id {
                job.send_stop(JobStop::Cancel);
            }
        }
        let state = slot(sid);
        for member in response["members"].as_array().into_iter().flatten() {
            if let Some(member) = member.as_str() {
                state.cancel_active(core, Some(member));
            }
        }
        self.advance(core, sid).await
    }
}
pub(super) async fn expire(core: &Core, sid: &str, id: &str) -> Result<(), RpcError> {
    let state = slot(sid);
    let mut chain = state.chain.lock().await;
    if chain.run.is_some() && chain.requests.get(id).is_some_and(|r| !r.settled) {
        chain.stop_one(core, sid, id).await?;
    }
    Ok(())
}
