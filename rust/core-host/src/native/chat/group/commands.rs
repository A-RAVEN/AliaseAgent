//! The original send remains pending, but a sleeping job holds no speaking lease.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JobStop {
    Running = 0,
    OperatorKill = 1,
    Cancel = 2,
    MemberKill = 3,
}

struct OutputProgress {
    stdout: u64,
    stderr: u64,
    last_output_at: i64,
    last_event_at: i64,
}

pub(in crate::native::chat) struct BackgroundJobEntry {
    group: String,
    client: Option<String>,
    id: String,
    kind: &'static str,
    member: String,
    name: String,
    started_at: i64,
    progress: Mutex<OutputProgress>,
    progress_seq: AtomicU64,
    settling: AtomicBool,
    stop: watch::Receiver<JobStop>,
}

pub(super) struct BackgroundJobHandle {
    pub(super) request_id: String,
    pub(super) member_id: String,
    pub(super) kind: &'static str,
    pub(super) entry: Arc<BackgroundJobEntry>,
    stop: watch::Sender<JobStop>,
    core: Core,
    scope: String,
}

impl BackgroundJobHandle {
    fn new(turn: &Turn, id: &str, kind: &'static str, started_at: i64) -> Self {
        let member = turn.member().unwrap().to_owned();
        let name = db(&turn.core).map(|c| member_name(&c, &turn.sid, &member))
            .unwrap_or_else(|_| member.clone());
        let (stop, receiver) = watch::channel(JobStop::Running);
        Self {
            request_id: turn.lease["requestId"].as_str().unwrap_or_default().to_owned(),
            member_id: member.clone(), kind, stop,
            core: turn.core.clone(),
            scope: turn.work_execution.clone().unwrap_or_default(),
            entry: Arc::new(BackgroundJobEntry {
                group: turn.sid.clone(), client: turn.task().map(str::to_owned), id: id.into(),
                kind, member, name, started_at, stop: receiver,
                progress_seq: AtomicU64::new(0), settling: AtomicBool::new(false),
                progress: Mutex::new(OutputProgress {
                    stdout: 0, stderr: 0, last_output_at: started_at, last_event_at: 0,
                }),
            }),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture(turn: &Turn, request: &str, member: &str, id: &str) -> (Self, watch::Receiver<JobStop>) {
        let mut t = turn.clone();
        t.lease["requestId"] = json!(request);
        t.lease["memberId"] = json!(member);
        let job = Self::new(&t,id,"command",now_ms());
        let rx = job.stop.subscribe();
        (job, rx)
    }

    pub(super) fn send_stop(&self, target: JobStop) -> bool {
        // First kill wins. Cancellation can still override either source.
        let changed = self.stop.send_if_modified(|current| {
            if *current == JobStop::Cancel || target == JobStop::Running
                || (target != JobStop::Cancel && (*current != JobStop::Running
                    || self.entry.settling.load(Ordering::Acquire)))
            {
                return false;
            }
            *current = target;
            true
        });
        // Snapshot borrows the receiver. Never emit under the watch write lock.
        if changed && self.kind == "command" {
            self.entry.emit(&self.core, false);
        }
        changed
    }

    pub(super) fn kill(&self) -> RpcResult {
        let accepted = self.send_stop(JobStop::OperatorKill);
        let mut result = json!({"ok":true,"jobId":self.entry.id,"memberId":self.member_id});
        if accepted {
            result["killing"] = json!(true);
        } else if *self.stop.borrow() == JobStop::OperatorKill && !self.entry.settling.load(Ordering::Acquire) {
            result["alreadyKilling"] = json!(true);
        } else {
            return Err(invalid("作业已取消或已进入收尾"));
        }
        Ok(result)
    }
}

pub(in crate::native::chat) async fn request_member_stop(turn: &Turn, id: &str) -> Result<(), RpcError> {
    let principal = turn.delegated_by.as_deref().unwrap_or(turn);
    let chain = turn.state.chain.lock().await;
    turn.check()?;
    work::recheck(principal, "job_kill")?;
    let handle = chain.job_stops.get(id).filter(|h| {
        h.kind == "command" && Some(h.member_id.as_str()) == turn.member()
            && turn.member() == principal.member()
            && h.scope == principal.work_execution.as_deref().unwrap_or("")
    }).ok_or_else(|| invalid("找不到该上下文和执行授权下的作业"))?;
    if !handle.send_stop(JobStop::MemberKill)
        && *handle.stop.borrow() != JobStop::MemberKill
    {
        return Err(invalid("作业已停止或正在收尾"));
    }
    Ok(())
}

impl BackgroundJobEntry {
    fn settle(&self, core: &Core) {
        let revoke = {
            let state = self.stop.borrow();
            self.settling.store(true, Ordering::Release);
            self.kind == "command" && *state == JobStop::Running
        };
        if revoke { self.emit(core, false); }
    }

    fn snapshot(&self, desktop: bool, terminal: bool) -> Value {
        let progress = self.progress.lock().unwrap();
        let now = now_ms();
        // Never attach a newly revoked sequence to a previously read true capability.
        let seq = self.progress_seq.load(Ordering::Acquire);
        let can_kill = desktop && self.kind == "command" && !terminal
            && !self.settling.load(Ordering::Acquire) && *self.stop.borrow() == JobStop::Running;
        let mut value = json!({"groupId":self.group,"clientSendId":self.client,"jobId":self.id,
            "kind":self.kind,"memberId":self.member,"memberName":self.name,
            "startedAt":self.started_at,"elapsedMs":(now-self.started_at).max(0),
            "lastOutputAt":progress.last_output_at,"silentMs":(now-progress.last_output_at).max(0),
            "stdoutBytes":progress.stdout,"stderrBytes":progress.stderr,
            "progressSeq":seq,"canKill":can_kill});
        if terminal { value["terminal"] = json!(true); }
        value
    }

    fn emit(&self, core: &Core, terminal: bool) {
        self.progress_seq.fetch_add(1, Ordering::AcqRel);
        event(core, &self.group, true, Some(&self.member), "group.job.progress", self.snapshot(true, terminal));
    }

    fn update(&self, core: &Core, v: &Value) -> bool {
        let bytes = |key: &str| v["spill"][key]["total_bytes"].as_u64()
            .unwrap_or_else(|| v[key].as_str().map_or(0, |s| s.len() as u64));
        let mut p = self.progress.lock().unwrap();
        let now = now_ms();
        let (out, err) = (bytes("stdout"), bytes("stderr"));
        let growth = out.saturating_add(err) > p.stdout.saturating_add(p.stderr);
        if growth {
            p.stdout = out;
            p.stderr = err;
            p.last_output_at = now;
        }
        if growth || now - p.last_event_at >= 5000 {
            p.last_event_at = now;
            drop(p);
            self.emit(core, false);
        }
        growth
    }
}

pub(in crate::native::chat) fn background_job_values(sid: &str, client: Option<&str>, desktop: bool) -> Vec<Value> {
    let Some(state) = slots().lock().unwrap().get(sid).cloned() else { return vec![] };
    let jobs = state.jobs.lock().unwrap();
    let mut values: Vec<_> = jobs.values()
        .filter(|job| client.is_none_or(|id| job.client.as_deref() == Some(id)))
        .map(|job| job.snapshot(desktop, false)).collect();
    values.sort_by_key(|job| job["startedAt"].as_i64());
    values
}

struct Registration {
    core: Core,
    slot: Arc<Slot>,
    entry: Arc<BackgroundJobEntry>,
}
impl Registration {
    fn register(turn: &Turn, handle: BackgroundJobHandle, chain: &mut Chain, initial: &Value) -> Self {
        let entry = handle.entry.clone();
        chain.job_stops.insert(entry.id.clone(), handle);
        turn.state.jobs.lock().unwrap().insert(entry.id.clone(), entry.clone());
        entry.update(&turn.core, initial);
        Self { core: turn.core.clone(), slot: turn.state.clone(), entry }
    }

    fn remove_handle(&self, chain: &mut Chain) {
        if chain.job_stops.get(&self.entry.id).is_some_and(|h| Arc::ptr_eq(&h.entry, &self.entry)) {
            chain.job_stops.remove(&self.entry.id);
        }
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        let mut jobs = self.slot.jobs.lock().unwrap();
        if jobs.get(&self.entry.id).is_some_and(|entry| Arc::ptr_eq(entry, &self.entry)) {
            jobs.remove(&self.entry.id);
            self.entry.emit(&self.core, true);
        }
    }
}

fn settlement(status: &Value, stop: JobStop, grant_lost: bool) -> (bool, bool) {
    let operator = status == "killed" && stop == JobStop::OperatorKill && !grant_lost;
    let wake = !grant_lost && stop != JobStop::Cancel
        && (operator || matches!(status.as_str(), Some("done" | "failed")));
    (operator, wake)
}

pub(in crate::native::chat) async fn watch_job(
    turn: Turn,
    admission: work::Admission,
    id: String,
    call: String,
    scope: String,
    started_at: i64,
    initial: &Value,
) {
    let request = turn.lease["requestId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let job = BackgroundJobHandle::new(&turn, &id, "command", started_at);
    let mut rx = job.stop.subscribe();
    let registration = {
        let mut chain = turn.state.chain.lock().await;
        if turn.cancelled()
            || chain.run.is_none()
            || turn.lease["chainEpoch"] != chain.epoch
            || !chain.requests.get(&request).is_some_and(|r| !r.settled)
            || admission.background().is_err()
        {
            job.send_stop(JobStop::Cancel);
        }
        Registration::register(&turn, job, &mut chain, initial)
    };
    tokio::spawn(async move {
        let mut grant_lost = false;
        let terminal = loop {
            tokio::select! {
                _ = rx.changed() => {},
                _ = tokio::time::sleep(Duration::from_millis(125)) => {},
            }
            if !grant_lost && work::recheck(&turn, "run_command").is_err() {
                grant_lost = true;
                let chain = turn.state.chain.lock().await;
                if let Some(job) = chain.job_stops.get(&id)
                    && Arc::ptr_eq(&job.entry, &registration.entry)
                {
                    job.send_stop(JobStop::Cancel);
                }
            }
            let cancelled = grant_lost || *rx.borrow() != JobStop::Running;
            let value = tools::observe_command(
                &turn.core,
                &turn.sid,
                turn.member(),
                &id,
                &scope,
                cancelled,
            )
            .await;
            match value {
                Ok(v) if v["status"] == "running" => {
                    registration.entry.update(&turn.core, &v);
                }
                Ok(v) if matches!(v["status"].as_str(), Some("done" | "failed" | "killed")) => {
                    registration.entry.settle(&turn.core);
                    registration.entry.update(&turn.core, &v);
                    break Ok(v);
                }
                _ => {
                    registration.entry.settle(&turn.core);
                    break Err(failed("后台命令终态无法核实，保留执行审计"));
                }
            }
        };
        let saved_spill = match &terminal {
            Ok(v) if v["spill"].is_object() => {
                let turn_cloned = turn.clone();
                let call_cloned = call.clone();
                let v_cloned = v.clone();
                tokio::task::spawn_blocking(move || {
                    history::command(&turn_cloned, &call_cloned, &v_cloned)
                })
                .await
                .map_err(|_| failed("后台命令原件保存失败"))
                .and_then(|r| r)
            }
            _ => Ok(()),
        };
        let mut chain = turn.state.chain.lock().await;
        registration.remove_handle(&mut chain);
        drop(registration);
        let live = chain.run.is_some()
            && turn.lease["chainEpoch"] == chain.epoch
            && chain.requests.get(&request).is_some_and(|r| !r.settled);
        let result = async {
            let v = terminal?;
            saved_spill?;
            history::event(&turn,"command.finished",&json!({"id":call,"job":id,"result":v}))?;
            grant_lost |= work::recheck(&turn, "run_command").is_err();
            let (operator, eligible) = settlement(&v["status"], *rx.borrow(), grant_lost);
            let wake = live && eligible;
            let mut notice = json!({"kind":"job-settled","job_id":id,"status":v["status"],
                "exit_code":v["exit_code"],"duration_ms":v["duration_ms"],"error":v["error"],
                "stdout":v["stdout"],"stderr":v["stderr"],
                "stdout_ref":v["spill"]["stdout"]["ref"],"stderr_ref":v["spill"]["stderr"]["ref"]});
            if operator { notice["reason"] = json!("operator_killed"); }
            let status = match v["status"].as_str() {
                Some("done") => "done",
                Some("killed") => "cancelled",
                _ => "error",
            };
            ledger::record_tool(
                &turn,
                &json!({"id":call,"name":"run_command","result":notice.to_string()}),
                status,
            )?;
            admission.finish(status == "done" && v["exit_code"] == 0)?;
            if let Some(message) = persist(&turn, &id, &notice)? {
                turn.event(
                    "command.settled",
                    json!({"id":call,"runId":turn.run_id,"message":message,"job":notice}),
                );
                if wake {
                    chain
                        .job_ready
                        .entry(request)
                        .or_default()
                        .entry(turn.member().unwrap().to_string())
                        .or_default()
                        .push(Notice {
                            scheduled: false,
                            run: turn.run_id.clone(),
                            message,
                        });
                }
            }
            if live {
                chain.advance(&turn.core, &turn.sid).await?;
            }
            Ok::<_, RpcError>(())
        }
        .await;
        if let Err(error) = result {
            if live {
                chain.fail(&turn.core, &turn.sid, &error);
            } else {
                eprintln!("[command] job={} {}", id, error.message);
            }
        }
    });
}

// Video jobs share the host's durable job-settled queue. A live admission
// keeps the original work open without retaining its speaking turn.
pub(in crate::native::chat) async fn watch_video(
    turn: Turn, admission: work::Admission, id: String, cfg:model::Config, started_at: i64
) -> Result<(), RpcError> {
    use crate::native::video_jobs as jobs;
    let request = required(&turn.lease,"requestId")?.to_owned();
    let job = BackgroundJobHandle::new(&turn, &id, "video", started_at);
    let mut rx = job.stop.subscribe();
    let registration = {
        let mut chain = turn.state.chain.lock().await;
        if chain.job_stops.contains_key(&id) {return admission.settle("unknown",None,None)}
        if turn.cancelled() || chain.run.is_none() || turn.lease["chainEpoch"] != chain.epoch
            || !chain.requests.get(&request).is_some_and(|r| !r.settled) {
            let _=jobs::pause_watch(&turn.core,&id,"原发送已结束");
            return admission.finish(false);
        }
        admission.background()?;
        Registration::register(&turn, job, &mut chain, &Value::Null)
    };
    tokio::spawn(async move {
        let valid=||model::video_authorized(&turn,&cfg,"generate_video");
        let query=async {
            loop {
                let job=jobs::lookup(&turn.core,&id)?;
                if job["status"]==jobs::RETRIEVING {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    continue;
                }
                if job["status"]!=jobs::ACCEPTED || job["error"].is_string(){return Ok::<_,RpcError>(job)}
                if !valid(){return Err(invalid("视频工作授权已终止"))}
                if !job["target"]["immediate"].as_bool().unwrap_or(false) {
                    tokio::time::sleep(Duration::from_millis(jobs::next_poll_delay(&job) as u64)).await;
                }
                if !valid(){return Err(invalid("视频工作授权已终止"))}
                if jobs::watch_expired(&job,now_ms()){return Err(invalid("自动等待已结束，可继续查询原视频"))}
                let updated=jobs::poll_once(&turn.core,&job,valid).await?;
                if updated["status"]!=jobs::ACCEPTED && updated["status"]!=jobs::RETRIEVING{return Ok(updated)}
            }
        };
        let outcome={
            tokio::pin!(query);
            loop {
                tokio::select! {biased;
                    _=rx.changed()=>break Err(invalid("视频工作已中止")),
                    _=tokio::time::sleep(Duration::from_millis(300))=>{
                        if !valid(){break Err(invalid("视频工作授权已终止"))}
                        registration.entry.update(&turn.core, &Value::Null);
                    },
                    result=&mut query=>break result,
                }
            }
        };
        registration.entry.settle(&turn.core);
        let outcome=outcome.or_else(|e| jobs::pause_watch(&turn.core,&id,&e.message));
        let mut chain=turn.state.chain.lock().await;
        registration.remove_handle(&mut chain);
        drop(registration);
        let live=chain.run.is_some() && turn.lease["chainEpoch"]==chain.epoch &&
            chain.requests.get(&request).is_some_and(|r|!r.settled);
        let wake=live && *rx.borrow() == JobStop::Running && valid();
        let result_state=work::proof::outcome("generate_video",&outcome);
        let result=async {
            admission.settle(result_state,None,work::proof::artifact("generate_video",&outcome))?;
            if wake {
                let notice=match outcome {
                    Ok(job)=>json!({"kind":"video","job_id":id,"status":job["status"],"video_id":job["video"],"message":jobs::status_text(&job)}),
                    Err(_)=>json!({"kind":"video","job_id":id,"status":"unknown","message":"暂时无法查证结果，可能已计费。请通过原作业恢复，禁止再次生成。"})
                };
                if let Some(message)=persist(&turn,&id,&notice)?{
                    turn.event("command.settled",json!({"id":id,"runId":turn.run_id,"message":message,"job":notice}));
                    chain.job_ready.entry(request).or_default().entry(turn.member().unwrap().to_owned()).or_default()
                        .push(Notice { scheduled: false, run: turn.run_id.clone(), message });
                }
            }
            if live{chain.advance(&turn.core,&turn.sid).await?;}
            Ok::<_,RpcError>(())
        }.await;
        if let Err(error)=result && live{chain.fail(&turn.core,&turn.sid,&error)}
    });
    Ok(())
}

#[derive(Clone)]
pub(in crate::native::chat) struct Notice {
    pub(super) scheduled: bool,
    run: String,
    message: Value,
}

pub(in crate::native::chat) async fn pending_external_notices(turn: &Turn) -> Vec<Notice> {
    let (Some(request), Some(member)) = (turn.lease["requestId"].as_str(), turn.member()) else {
        return vec![];
    };
    let chain = turn.state.chain.lock().await;
    chain.job_ready.get(request).and_then(|m| m.get(member))
        .into_iter().flatten().filter(|n| {
            let row = &n.message;
            row["sessionId"] == turn.sid && row["author"] == member
                && row["visibility"] == "private-to-author"
                && row["id"].as_str().is_some_and(|id| id.starts_with("job-settled-"))
        }).cloned().collect()
}

impl Notice {
    pub(in crate::native::chat) fn external_text(&self) -> (String, String) {
        (self.message["id"].as_str().unwrap().into(), self.message["content"].as_str().unwrap_or_default().into())
    }
}

// A normal send can also pick up an unscheduled receipt. Reserve just the
// selected ids, including any from another request. Later arrivals still wake.
pub(in crate::native::chat) async fn mark_external_dispatch(turn: &Turn, ids: &std::collections::HashSet<String>) {
    let Some(member) = turn.member() else { return };
    if ids.is_empty() { return; }
    let mut chain = turn.state.chain.lock().await;
    for members in chain.job_ready.values_mut() {
        if let Some(batch) = members.get_mut(member) {
            for notice in batch {
                if notice.message["id"].as_str().is_some_and(|id| ids.contains(id)) {
                    notice.scheduled = true;
                }
            }
        }
    }
}

pub(in crate::native::chat) async fn acknowledge_external_notices(turn: &Turn, ids: &[String]) {
    let Some(member) = turn.member() else { return };
    if ids.is_empty() { return; }
    let mut chain = turn.state.chain.lock().await;
    // A member can receive its durable notification in another active send.
    // Only acknowledge the exact message ids actually sent to this member.
    chain.job_ready.retain(|_, members| {
        if let Some(ready) = members.get_mut(member) {
            ready.retain(|n| !ids.iter().any(|id| n.message["id"] == id.as_str()));
            if ready.is_empty() { members.remove(member); }
        }
        !members.is_empty()
    });
}

fn delivered(messages: &[Value], notice: &Notice) -> bool {
    messages.iter().filter(|m| m["role"] == "user").any(|m| {
        m["content"].as_array().is_some_and(|blocks| {
            blocks
                .iter()
                .any(|b| b["type"] == "text" && b["text"] == notice.message["content"])
        })
    })
}

// A later lease can already see the private notification in history. Only
// the originating run may append it, after the complete set of tool results.
pub(in crate::native::chat) async fn attach_notices(
    turn: &Turn,
    messages: &mut [Value],
) -> Vec<Notice> {
    let (Some(request), Some(member)) = (turn.lease["requestId"].as_str(), turn.member()) else {
        return vec![];
    };
    let mut batch = {
        let chain = turn.state.chain.lock().await;
        let Some(ready) = chain.job_ready.get(request).and_then(|m| m.get(member)) else {
            return vec![];
        };
        ready.clone()
    };
    batch.retain(|notice| {
        if delivered(messages, notice) {
            return true;
        }
        if notice.run != turn.run_id {
            return false;
        }
        let Some(last) = messages.last_mut().filter(|m| m["role"] == "user") else {
            return false;
        };
        let Some(blocks) = last["content"]
            .as_array_mut()
            .filter(|a| a.iter().any(|b| b["type"] == "tool_result"))
        else {
            return false;
        };
        blocks.push(json!({"type":"text", "text":notice.message["content"]}));
        true
    });
    batch
}

pub(in crate::native::chat) async fn acknowledge_notices(
    turn: &Turn,
    batch: &[Notice],
    messages: &[Value],
) {
    if batch.is_empty() {
        return;
    }
    let (Some(request), Some(member)) = (turn.lease["requestId"].as_str(), turn.member()) else {
        return;
    };
    // fit() can omit older messages. Consume only what survived in this request.
    let sent: Vec<_> = batch.iter().filter(|n| delivered(messages, n)).collect();
    let mut chain = turn.state.chain.lock().await;
    let Some(members) = chain.job_ready.get_mut(request) else {
        return;
    };
    let Some(ready) = members.get_mut(member) else {
        return;
    };
    ready.retain(|n| {
        !sent
            .iter()
            .any(|b| b.run == n.run && b.message["id"] == n.message["id"])
    });
    if ready.is_empty() {
        members.remove(member);
    }
    if members.is_empty() {
        chain.job_ready.remove(request);
    }
}

fn persist(turn: &Turn, id: &str, notice: &Value) -> Result<Option<Value>, RpcError> {
    let mut c = db(&turn.core)?;
    let tx = c.transaction()?;
    let member = turn.member().ok_or_else(|| invalid("group_required"))?;
    let key = format!("job-settled-{id}");
    let text = if notice["kind"]=="video" {
        format!("[运行时通知 job-settled] {notice}\n视频就绪后通过 attachment_ids 显式分享 video_id。不要重新生成。")
    } else { format!("[运行时通知 job-settled] {notice}") };
    let now = now_ms();
    let count = tx.execute(
        "INSERT INTO messages(id,session_id,role,content,created_at,author,visibility)
       SELECT ?1,?2,'user',?3,?4,?5,'private-to-author' WHERE EXISTS
       (SELECT 1 FROM group_members WHERE group_session_id=?2 AND id=?5 AND removed_at IS NULL)
       ON CONFLICT(id) DO NOTHING",
        params![key, turn.sid, text, now, member],
    )?;
    if count == 0 {
        return Ok(None);
    }
    let seq = ledger::assign_inserted_seq(&tx)?;
    tx.commit()?;
    Ok(Some(
        json!({"id":key,"sessionId":turn.sid,"role":"user","kind":"job-settled",
        "visibility":"private-to-author","author":member,"content":text,"seq":seq,"createdAt":now}),
    ))
}

#[cfg(test)]
pub(in crate::native::chat) async fn seed_external_jobs(turn: &Turn) {
    let mut chain = turn.state.chain.lock().await;
    for (member, id, reason) in [("A","target","operator_killed"),("B","sibling","other-secret")] {
        let mut owner = turn.clone();
        owner.lease["memberId"] = json!(member);
        let message = persist(&owner,id,&json!({"kind":"job-settled","job_id":id,
            "status":"killed","reason":reason})).unwrap().unwrap();
        chain.job_ready.entry("request".into()).or_default().entry(member.into()).or_default()
            .push(Notice { scheduled: false, run: new_id(), message });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::chat::tests::{tracked_group, work_turn};
    #[test]
    fn job_stop_preserves_natural_exit_and_cancel_priority() {
        for status in ["done","failed"] {
            assert_eq!(settlement(&json!(status),JobStop::OperatorKill,false),(false,true));
            assert_eq!(settlement(&json!(status),JobStop::Cancel,false),(false,false));
        }
        for (stop, lost, operator) in [
            (JobStop::Running,false,false), (JobStop::Cancel,false,false),
            (JobStop::MemberKill,false,false),
            (JobStop::OperatorKill,false,true), (JobStop::OperatorKill,true,false)
        ] {
            assert_eq!(settlement(&json!("killed"),stop,lost),(operator,operator));
        }
    }

    #[tokio::test]
    async fn scheduled_notice_does_not_block_new_wakes_or_require_ack_to_settle() {
        let root = crate::native::chat::tests::Scratch::new();
        let core = crate::native::fixture::core(&root.0);
        let sid = tracked_group(&core);
        let turn = work_turn(&core,&sid,"A");
        let mut chain = turn.state.chain.lock().await;
        for id in ["first", "later"] {
            let message = persist(&turn,id,&json!({"job_id":id,"status":"done"})).unwrap().unwrap();
            chain.job_ready.entry("request".into()).or_default().entry("A".into()).or_default()
                .push(Notice { scheduled: false, run: turn.run_id.clone(), message });
            assert_eq!(chain.pending_work(&core,&sid).unwrap()["commandJobs"]["request"],json!(["A"]));
            chain.take_job_wake(&turn.lease,true).unwrap();
            assert_eq!(chain.pending_work(&core,&sid).unwrap()["commandJobs"],json!({}));
        }
        drop(chain);
        let batch = pending_external_notices(&turn).await;
        assert_eq!(batch.len(),2);
        acknowledge_external_notices(&turn,&[batch[0].external_text().0]).await;
        assert_eq!(pending_external_notices(&turn).await[0].external_text().0,batch[1].external_text().0);
        turn.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn job_stop_first_writer_owns_kill_until_cancel_or_revocation() {
        use crate::native::chat::tests::{publish_then_claim,work_call};
        let root = crate::native::chat::tests::Scratch::new();
        let core = crate::native::fixture::core(&root.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core,&sid,"A");
        let grant = publish_then_claim(&a,"take","kill race");
        a.work_execution = work::snapshot(&a).unwrap();
        let b = work_turn(&core,&sid,"B");
        for (id, first) in [("self", JobStop::MemberKill),("desk",JobStop::OperatorKill)] {
            let (job,rx) = BackgroundJobHandle::fixture(&a,"request","A",id);
            let mut chain = a.state.chain.lock().await;
            chain.job_stops.insert(id.into(),job);
            drop(chain);
            assert!(request_member_stop(&b,id).await.is_err());
            let mut stale = a.clone();
            stale.work_execution = Some("expired".into());
            assert!(request_member_stop(&stale,id).await.is_err());
            assert_eq!(*rx.borrow(),JobStop::Running);
            let params = json!({"groupId":sid,"jobId":id});
            if first == JobStop::MemberKill {
                request_member_stop(&a,id).await.unwrap();
                assert!(handle(&core,"group.job.kill",&params).await.is_err());
            } else {
                handle(&core,"group.job.kill",&params).await.unwrap();
                assert!(request_member_stop(&a,id).await.is_err());
            }
            assert_eq!(*rx.borrow(),first);
            assert_eq!(settlement(&json!("killed"),first,false),(id=="desk",id=="desk"));
            let chain = a.state.chain.lock().await;
            assert!(chain.job_stops[id].send_stop(JobStop::Cancel));
            assert_eq!(*rx.borrow(),JobStop::Cancel);
            assert_eq!(settlement(&json!("killed"),*rx.borrow(),false),(false,false));
        }
        let (job,rx) = BackgroundJobHandle::fixture(&a,"request","A","revoked");
        a.state.chain.lock().await.job_stops.insert("revoked".into(),job);
        work_call(&a,"withdraw",json!({"action":"withdraw","id":grant["id"]})).unwrap();
        assert!(request_member_stop(&a,"revoked").await.is_err());
        assert_eq!(*rx.borrow(),JobStop::Running);
        a.finish();
        b.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn job_metadata_and_kill_are_local_scoped_and_monotone() {
        let scratch = crate::native::chat::tests::Scratch::new();
        let (core, mut frames) = crate::native::fixture::with_pipe(&scratch.0);
        crate::native::rpc::incoming(&core,json!({"kind":"open","id":91}));
        let sid = tracked_group(&core);
        let turn = work_turn(&core,&sid,"A");
        let mut other = work_turn(&core,&sid,"B");
        other.lease["clientSendId"] = json!("another");
        let launched = now_ms()-12000;
        let mut chain = turn.state.chain.lock().await;
        let register = |chain: &mut Chain,t: &Turn,id: &str,kind| Registration::register(t,
            BackgroundJobHandle::new(t,id,kind,launched),chain,&Value::Null);
        let stale = register(&mut chain,&turn,"job","command");
        let a = register(&mut chain,&turn,"job","command");
        let b = register(&mut chain,&other,"job-b","command");
        let video = register(&mut chain,&other,"clip","video");
        stale.remove_handle(&mut chain);
        drop(stale);
        let before = chain.snapshot(&sid);
        assert_eq!(before["backgroundJobs"].as_array().unwrap().len(),3);
        let p = json!({"groupId":sid,"jobId":"job","memberId":"A"});
        let task = ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        let jobs = &task["backgroundJobs"];
        assert_eq!(jobs.as_array().unwrap().len(),1);
        assert_eq!(jobs[0]["startedAt"],launched);
        assert_eq!(jobs[0]["silentMs"],jobs[0]["elapsedMs"]);
        assert!(jobs[0]["elapsedMs"].as_i64().unwrap()>=12000);
        assert!(a.entry.update(&core,&json!({"stdout":"字","stderr":"x","command":"private-text"})));
        let snapshot = a.entry.snapshot(true,false);
        assert_eq!(snapshot["stdoutBytes"],3);
        assert_eq!(snapshot["stderrBytes"],1);
        assert_eq!(snapshot.as_object().unwrap().len(),14);
        assert!(!snapshot.to_string().contains("private-text"));
        assert!(a.entry.update(&core,&json!({"spill":{"stdout":{"total_bytes":9},"stderr":{"total_bytes":1}}})));
        let current = a.entry.snapshot(true,false);
        assert_eq!(current["stdoutBytes"],9);
        assert!(!a.entry.update(&core,&Value::Null));
        assert_eq!(a.entry.snapshot(true,false)["progressSeq"],current["progressSeq"]);
        a.entry.progress.lock().unwrap().last_event_at -= 5001;
        a.entry.update(&core,&Value::Null);
        assert_eq!(a.entry.snapshot(true,false)["lastOutputAt"],current["lastOutputAt"]);
        assert_eq!(a.entry.snapshot(true,false)["progressSeq"],current["progressSeq"].as_u64().unwrap()+1);
        drop(chain);
        for (id,member) in [("job","B"),("missing","A"),("clip","B")] {
            assert_eq!(handle(&core,"group.job.kill",&json!({"groupId":sid,"jobId":id,"memberId":member})).await.unwrap_err().code,-32602);
        }
        let before_stop = a.entry.progress_seq.load(Ordering::Acquire);
        assert_eq!(handle(&core,"group.job.kill",&p).await.unwrap()["killing"],true);
        assert_eq!(handle(&core,"group.job.kill",&p).await.unwrap()["alreadyKilling"],true);
        assert_eq!(a.entry.snapshot(true,false)["progressSeq"], before_stop + 1);
        assert_eq!(*b.entry.stop.borrow(), JobStop::Running);
        assert_eq!(video.entry.snapshot(true,false)["canKill"],false);
        assert_eq!(a.entry.snapshot(true,false)["canKill"],false);
        let mut chain = turn.state.chain.lock().await;
        let job = &chain.job_stops["job"];
        assert!(job.send_stop(JobStop::Cancel));
        assert!(!job.send_stop(JobStop::OperatorKill));
        assert_eq!(kill_job(&chain,&p).unwrap_err().code,-32602);
        b.entry.settle(&core);
        assert_eq!(kill_job(&chain,&json!({"jobId":"job-b"})).unwrap_err().code,-32602);
        chain.job_stops.clear();
        drop(chain);
        drop((a,b,video));
        assert!(background_job_values(&sid,None,true).is_empty());
        let mut terminal = vec![];
        let mut revoked = false;
        while let Ok(frame) = frames.try_recv() {
            let packet: Value = serde_json::from_slice(&frame).unwrap();
            if let Some(text) = packet["text"].as_str() {
                let event: Value = serde_json::from_str(text).unwrap();
                let data = &event["params"]["data"];
                if event["params"]["type"] == "group.job.progress" && data["jobId"] == "job"
                    && data["progressSeq"] == before_stop + 1 {
                    assert_eq!(data["canKill"],false);
                    assert_eq!(data.as_object().unwrap().len(),14);
                    assert!(!data.to_string().contains("private-marker"));
                    revoked = true;
                }
                if event["params"]["type"] == "group.job.progress" && event["params"]["data"]["terminal"] == true {
                    terminal.push(event["params"]["data"]["jobId"].clone());
                }
            }
        }
        assert!(revoked);
        assert_eq!(terminal.len(),3);
        db(&core).unwrap().execute("INSERT INTO session_archives(session_id,archived_at,archived_by_kind) VALUES(?,1,'user')",[&sid]).unwrap();
        assert!(handle(&core,"group.job.kill",&p).await.unwrap_err().message.contains("归档"));
        turn.finish();
        other.finish();
        forget(&sid);
    }

    #[tokio::test]
    async fn tool_followup_delivers_only_its_own_confirmed_job_batch() {
        let scratch = crate::native::chat::tests::Scratch::new();
        {
            let core = crate::native::fixture::core(&scratch.0);
            let sid = tracked_group(&core);
            let turn = work_turn(&core, &sid, "A");
            let notice = |id: &str| Notice {
                scheduled: false,
                run: turn.run_id.clone(),
                message: persist(&turn, id, &json!({"job_id":id,"status":"failed"}))
                    .unwrap()
                    .unwrap(),
            };
            let first = notice("first");
            {
                let mut chain = turn.state.chain.lock().await;
                for (r, m) in [("request", "A"), ("request", "B"), ("other", "A")] {
                    chain
                        .job_ready
                        .entry(r.into())
                        .or_default()
                        .insert(m.into(), vec![first.clone()]);
                }
                chain.job_stops.insert("slow".into(),BackgroundJobHandle::fixture(&turn,"request","A","slow").0);
                let pending=chain.pending_work(&turn.core,&turn.sid).unwrap();
                assert_eq!(pending["commandJobs"]["request"],json!(["B"]));
                assert_eq!(pending["commandJobs"]["other"],json!(["A"]));
                chain.job_stops.remove("slow");
                assert_eq!(chain.pending_work(&turn.core,&turn.sid).unwrap()["commandJobs"]["request"],json!(["A","B"]));
            }
            let mut messages = vec![
                json!({"role":"user","content":[{"type":"tool_result","tool_use_id":"call","content":"ok"}]}),
            ];
            let mut next_run = turn.clone();
            next_run.run_id = new_id();
            assert!(attach_notices(&next_run, &mut messages).await.is_empty());
            // A new lease has an actual history row, but a budget reduction
            // drops it before transmission. This must leave the queue intact.
            let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
            let mut history = model::render_row(&next_run, &cfg, &first.message).unwrap();
            let history_batch = attach_notices(&next_run, &mut history).await;
            assert_eq!(history_batch.len(), 1);
            assert_eq!(history[0]["content"].as_array().unwrap().len(), 1);
            acknowledge_notices(&next_run, &history_batch, &[]).await;
            assert_eq!(attach_notices(&turn, &mut messages).await.len(), 1);
            assert_eq!(messages[0]["content"][0]["type"], "tool_result");
            assert_eq!(messages[0]["content"][1]["text"], first.message["content"]);
            // Failed request: no acknowledgement. A retry retains exactly one copy.
            let batch = attach_notices(&turn, &mut messages).await;
            assert_eq!(batch.len(), 1);
            assert_eq!(messages[0]["content"].as_array().unwrap().len(), 2);
            let late = notice("late");
            {
                let mut chain = turn.state.chain.lock().await;
                chain
                    .job_ready
                    .get_mut("request")
                    .unwrap()
                    .get_mut("A")
                    .unwrap()
                    .push(late);
            }
            acknowledge_notices(&turn, &batch, &[]).await;
            assert_eq!(
                turn.state.chain.lock().await.job_ready["request"]["A"].len(),
                2
            );
            let (wire, _) = model::media::outgoing(&turn, &messages).unwrap();
            let sent_messages: Vec<Value> = serde_json::from_str(&wire).unwrap();
            assert_eq!(sent_messages[0]["content"][0]["type"],"tool_result");
            assert_eq!(sent_messages[0]["content"][1]["text"],first.message["content"]);
            acknowledge_notices(&turn, &batch, &messages).await;
            let mut followup = vec![json!({"role":"user","content":[{"type":"tool_result"}]})];
            let sent = attach_notices(&turn, &mut followup).await;
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].message["id"], "job-settled-late");
            let mut history = model::render_row(&next_run, &cfg, &sent[0].message).unwrap();
            let history_batch = attach_notices(&next_run, &mut history).await;
            acknowledge_notices(&next_run, &history_batch, &history).await;
            let chain = turn.state.chain.lock().await;
            let schedule = chain.pending_work(&core,&sid).unwrap();
            assert_eq!(schedule["commandJobs"]["request"],json!(["B"]));
            assert!(!chain.job_ready["request"].contains_key("A"));
            assert!(chain.job_ready["request"].contains_key("B"));
            assert!(chain.job_ready["other"].contains_key("A"));
            drop(chain);
            turn.finish();
        }
    }

    #[tokio::test]
    async fn video_wait_releases_speech_but_blocks_submission_until_settled() {
        use crate::native::chat::tests::{Scratch,publish_then_claim,work_call};
        let scratch=Scratch::new();
        let core=crate::native::fixture::core(&scratch.0);
        let sid=tracked_group(&core);
        let mut turn=work_turn(&core,&sid,"A");
        let job=publish_then_claim(&turn,"video","clip");
        turn.work_execution=work::snapshot(&turn).unwrap();
        let admission=work::admit(&turn,&json!({"id":"call","name":"generate_video"})).unwrap();
        admission.background().unwrap();
        assert!(work::command_pending(&turn).unwrap());
        let early=model::control(&json!({"input":{"pass":false,"message":"premature"}}),false,&[],"A",&turn).unwrap();
        assert!(early.natural && early.pass && early.text.is_empty());
        assert_eq!(work_call(&turn,"early",json!({"action":"submit","id":job["id"]})).unwrap_err().message,"work_action_denied");
        let video=json!({"kind":"video","status":"ready","video_id":"vid_sample","job_id":"vjob_id"});
        let notice=persist(&turn,"vjob_id",&video).unwrap().unwrap();
        assert_eq!(notice["visibility"],"private-to-author");
        assert!(persist(&turn,"vjob_id",&video).unwrap().is_none());
        work_call(&turn,"stop",json!({"action":"withdraw","id":job["id"]})).unwrap();
        assert!(work::recheck(&turn,"generate_video").is_err());
        admission.finish(false).unwrap();
        assert!(!work::command_pending(&turn).unwrap());
        turn.finish();
        crate::native::chat::forget(&sid);
    }

    #[tokio::test]
    async fn notification_after_four_shared_images_sends_references_only() {
        let scratch = crate::native::chat::tests::Scratch::new();
        let core = crate::native::fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let mut a = work_turn(&core, &sid, "A");
        let mut b = work_turn(&core, &sid, "B");
        let file = scratch.0.join("frame.gif");
        let mut links = vec![];
        for i in 1..=4u8 {
            let mut data = *b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3b";
            data[6] = i;
            std::fs::write(&file, data).unwrap();
            links.push(crate::native::resources::import_local(&core,&sid,Some("A"),&file).unwrap());
        }
        persist(&a,"job",&json!({"job_id":"job","status":"failed"})).unwrap();
        ledger::assistant(&a, &Reply { text: "四张图".into(), attachments:links.clone(), ..Default::default() }, false, &[]).unwrap();
        for t in [&mut a, &mut b] {
            t.lease["mode"] = json!("reaction");
            t.lease["source"] = json!("job-settled");
            let cfg = model::Config::load(&core,&sid,t.member()).unwrap();
            assert!(cfg.images);
            let (mut system, mut defs) = cfg.surface(t);
            work::configure(t, &mut system, &mut defs).unwrap();
            assert!(!system.contains("后台命令完成通知"));
            let projection = fold::project(t,&cfg,&system,&defs,false).await.unwrap();
            let (wire, _) = model::media::outgoing(t,&projection.messages).unwrap();
            assert!(wire.contains("四张图"));
            assert_eq!(wire.contains("[运行时通知 job-settled]"), t.member()==Some("A"));
            for id in &links { assert!(wire.contains(&format!("attachment:{id}"))); }
            assert!(!wire.contains("base64"));
            let rows:Vec<Value> = serde_json::from_str(&wire).unwrap();
            assert_eq!(rows.last().unwrap()["role"],"user");
        }
        a.finish();
        b.finish();
    }

    #[tokio::test]
    async fn command_notices_are_private_and_idempotent() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        {
            let (core, _frames) = crate::native::fixture::with_pipe(&root);
            let sid = tracked_group(&core);
            let turn = work_turn(&core, &sid, "A");
            for status in ["done", "failed", "killed"] {
                let id = new_id();
                let v = json!({"job_id":id,"status":status,"exit_code":1,"duration_ms":4,"stdout_ref":"ref"});
                let row = persist(&turn, &id, &v).unwrap().unwrap();
                assert_eq!(row["visibility"], "private-to-author");
                assert_eq!(row["author"], "A");
                assert_eq!(row["kind"], "job-settled");
                assert!(persist(&turn, &id, &v).unwrap().is_none());
                assert!(
                    model::body(&json!({"job_id":id,"stdout":"test","status":status}))
                        .contains(&id)
                );
            }
            let count:i64=db(&core).unwrap().query_row("SELECT COUNT(*) FROM messages WHERE session_id=? AND visibility='public' AND content LIKE '%job-settled%'",[&sid],|r|r.get(0)).unwrap();
            assert_eq!(count, 0);
            turn.finish();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    // Claim resolves the runner's live template before granting command access.
    #[cfg(windows)]
    fn command_config() -> Value {
        json!({
            "version":1,
            "providers":{"P":{"api_key":"test","base_url":"https://example.invalid/v1",
                "models":[{"id":"m","context_window":128000}]}},
            "agent_types":{"general":{"provider":"P","model":"m","tools":["run_command"]}}
        })
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn command_operator_kill_isolated_and_audited() {
        command_race("desktop").await;
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn command_member_kill_cancel_and_natural_races() {
        for case in ["member","cancel","done","failed"] {
            eprintln!("real command race {case}");
            command_race(case).await;
        }
    }

    #[cfg(windows)]
    async fn command_race(case: &str) {
        use crate::native::chat::tests::{Scratch, publish_then_claim};
        let root = Scratch::new();
        let (mut core, mut frames) = crate::native::fixture::with_pipe(&root.0);
        core.sidecar = PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
        let mut config = command_config();
        config["agent_types"]["general"]["tools"] = json!(["run_command","job_kill"]);
        std::fs::write(&core.config,config.to_string()).unwrap();
        store::handle(&core,"command.setGrace",&json!({"graceMs":500})).await.unwrap().unwrap();
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core,&sid,"A");
        publish_then_claim(&turn,"take","controlled command");
        turn.work_execution = work::snapshot(&turn).unwrap();
        let scope = turn.work_execution.clone().unwrap();
        let id = new_id();
        let sibling = new_id();
        let natural = matches!(case,"done"|"failed");
        let command = match case {
            "done" => "Start-Sleep -Seconds 1; exit 0",
            "failed" => "Start-Sleep -Seconds 1; exit 7",
            _ => "[Console]::Write('private-marker'); Start-Sleep -Seconds 30",
        };
        let call = json!({"id":"operator","name":"run_command","input":{"command":command}});
        let admission = work::admit(&turn,&call).unwrap();
        ledger::record_tool(&turn,&call,"executing").unwrap();
        let mut chain = super::super::tests::tracked_chain();
        chain.epoch = "live".into();
        turn.lease["chainEpoch"] = json!("live");
        chain.start(&core,&sid,false).unwrap();
        *turn.state.chain.lock().await = chain;
        let launched = now_ms();
        let start = tools::execute_scoped(&core,&root.0,&sid,Some("A"),
            &json!({"_job":id,"_jobScope":scope}),"operator","run_command",&call["input"]).await.unwrap();
        assert_eq!(start["status"],"running");
        if case == "desktop" {
            let concurrent = tools::execute_scoped(&core,&root.0,&sid,Some("B"),
                &json!({"_job":sibling,"_jobScope":"other"}),"other","run_command",
                &json!({"command":"Start-Sleep -Seconds 4; Write-Output 'other-finished'"})).await.unwrap();
            assert_eq!(concurrent["status"],"running");
        }
        if natural {
            // The DLL has published a natural result, but the watcher has not observed it yet.
            tokio::time::timeout(Duration::from_secs(8),async {
                while tools::observe_command(&core,&sid,Some("A"),&id,&scope,false).await.unwrap()["status"] == "running" {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }).await.unwrap();
        }
        watch_job(turn.clone(),admission,id.clone(),"operator".into(),scope.clone(),launched,&start).await;
        let live = handle(&core,"group.chain",&json!({"groupId":sid})).await.unwrap();
        assert_eq!(live["backgroundJobs"][0]["jobId"],id);
        assert!(!live["backgroundJobs"].to_string().contains("private-marker"));
        let wake = natural || case == "desktop";
        let stop = async {
            let params = json!({"groupId":sid,"jobId":id,"memberId":"A"});
            if case == "member" {
                let cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
                let result = model::tool(&turn,&cfg,&json!({"id":"self-stop","name":"job_kill",
                    "input":{"job_id":id}})).await.unwrap();
                assert_eq!(result["status"],"killed","{result}");
                assert!(handle(&core,"group.job.kill",&params).await.is_err());
            } else {
                assert_eq!(handle(&core,"group.job.kill",&params).await.unwrap()["killing"],true);
                if case == "cancel" {
                    let chain = turn.state.chain.lock().await;
                    assert!(chain.job_stops[&id].send_stop(JobStop::Cancel));
                }
            }
        };
        let host = async {
            loop {
                let packet: Value = serde_json::from_slice(&frames.recv().await.unwrap()).unwrap();
                if packet["action"] == "group" {
                    assert_eq!(packet["payload"]["method"],"next");
                    let jobs = &packet["payload"]["params"]["commandJobs"];
                    assert_eq!(*jobs,if wake { json!({"request":["A"]}) } else { json!({}) });
                    core.event(json!({"generation":core.generation,"run":packet["run"],"sequence":1,
                        "event":{"kind":"groupReply","id":packet["payload"]["id"],
                            "result":{"settled":[],"dispatch":[],"status":"running","idle":false}}}));
                    break;
                }
            }
            if case != "desktop" { return; }
            loop {
                let result = tools::observe_command(&core,&sid,Some("B"),&sibling,"other",false).await.unwrap();
                if result["status"] != "running" {
                    assert_eq!(result["status"],"done");
                    assert!(result["stdout"].as_str().unwrap().contains("other-finished"));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(125)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(12),async { tokio::join!(host,stop); }).await.unwrap();
        let expected = if natural { case } else { "killed" };
        assert_eq!(tools::observe_command(&core,&sid,Some("A"),&id,&scope,false).await.unwrap()["status"],expected);
        let batch = pending_external_notices(&turn).await;
        assert_eq!(batch.len(),usize::from(wake));
        let conn = db(&core).unwrap();
        let notice: String = conn.query_row("SELECT content FROM messages WHERE id=? AND author='A'
            AND visibility='private-to-author'",[format!("job-settled-{id}")],|row| row.get(0)).unwrap();
        assert_eq!(notice.contains("operator_killed"),case=="desktop","{notice}");
        let decision: String = conn.query_row("SELECT decision FROM work_audit WHERE execution=? AND call_id='operator'",
            [&scope],|row| row.get(0)).unwrap();
        assert_eq!(decision,if case=="done" { "finished" } else { "tool_error" });
        drop(conn);
        let task = ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        assert_eq!(task["backgroundJobs"],json!([]));
        let audit = match case { "done" => "done", "failed" => "error", _ => "cancelled" };
        assert_eq!(task["toolSummaries"][0]["status"],audit);
        assert!(!turn.cancelled());
        turn.state.chain.lock().await.run.take();
        turn.finish();
        tools::contexts::dispose(&core,&sid,None).await.unwrap();
        forget(&sid);
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn command_cancel_after_dispatch_reaps_and_settles() {
        use crate::native::chat::tests::{publish_then_claim, work_call};
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        {
            let (mut core, _frames) = crate::native::fixture::with_pipe(&root);
            core.sidecar =
                std::path::PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
            let mut old = command_config();
            old["unknown"] = json!("keep");
            old["agent_types"]["legacy"] = json!({"provider":"none","model":"test","command_max_timeout_ms":2,"command_timeout_ms":1});
            std::fs::write(&core.config, old.to_string()).unwrap();
            let cfg = store::handle(&core, "config.get", &json!({}))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(cfg["command"]["grace_ms"], 5000);
            store::handle(&core, "command.setGrace", &json!({"graceMs":900}))
                .await
                .unwrap()
                .unwrap();
            let cfg: Value = serde_json::from_slice(&std::fs::read(&core.config).unwrap()).unwrap();
            assert_eq!(cfg["unknown"], "keep");
            assert_eq!(cfg["agent_types"]["legacy"]["command_timeout_ms"], 1);
            let sid = tracked_group(&core);
            let mut turn = work_turn(&core, &sid, "A");
            let job = publish_then_claim(&turn, "accept", "monitor");
            turn.work_execution = work::snapshot(&turn).unwrap();
            let scope = turn.work_execution.clone().unwrap();
            let id = new_id();
            let t = json!({"_job":id,"_jobScope":scope});
            let cmd = json!({"id":"cmd","name":"run_command","input":{"command":"[Console]::Write('running');Start-Sleep -Seconds 40"}});
            let admission = work::admit(&turn, &cmd).unwrap();
            ledger::record_tool(&turn, &cmd, "executing").unwrap();
            let start = tools::execute_scoped(
                &core,
                &root,
                &sid,
                Some("A"),
                &t,
                "cmd",
                "run_command",
                &cmd["input"],
            )
            .await
            .unwrap();
            println!("start={start}");
            assert_eq!(start["status"], "running");
            let cancel =
                work_call(&turn, "stop", json!({"action":"withdraw","id":job["id"]})).unwrap();
            assert_eq!(cancel["state"], "withdrawn");
            assert!(work::snapshot(&turn).unwrap().is_none());
            watch_job(
                turn.clone(),
                admission,
                id.clone(),
                "cmd".into(),
                scope.clone(),
                now_ms(),
                &start,
            )
            .await;
            turn.finish();
            tokio::time::timeout(Duration::from_secs(8), async {
                while !turn.state.chain.lock().await.job_stops.is_empty() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await
            .unwrap();
            let result = tools::observe_command(&core, &sid, Some("A"), &id, &scope, false)
                .await
                .unwrap();
            println!("end={result}");
            assert_eq!(result["status"], "killed");
            {
                let conn = db(&core).unwrap();
                let status: String = conn
                    .query_row(
                        "SELECT state FROM group_work WHERE execution=?",
                        [scope],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(status, "cancelled");
                let reason:String=conn.query_row("SELECT reason FROM group_work WHERE id=?",[job["id"].as_str().unwrap()],|r|r.get(0)).unwrap();
                assert_eq!(reason,"withdrawn");
                let notice:String=conn.query_row("SELECT content FROM messages WHERE id=? AND author='A' AND visibility='private-to-author'",[format!("job-settled-{id}")],|r|r.get(0)).unwrap();
                assert!(notice.contains("killed"));
                let activity: String = conn
                    .query_row(
                        "SELECT status FROM group_activities WHERE group_id=? AND call_id='cmd'",
                        [&sid],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(activity, "cancelled");
            }
            tools::contexts::dispose(&core, &sid, None).await.unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn command_external_cancel_and_delegated_completion() {
        use crate::native::chat::tests::publish_then_claim;
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        {
            let (mut core, _frames) = crate::native::fixture::with_pipe(&root);
            core.sidecar =
                std::path::PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
            std::fs::write(&core.config, command_config().to_string()).unwrap();
            let sid = tracked_group(&core);
            let mut turn = work_turn(&core, &sid, "A");
            publish_then_claim(&turn, "take", "test");
            turn.work_execution = work::snapshot(&turn).unwrap();
            let mut cfg = model::Config {
                percentage_defaults: vec![],
                compaction: Ok(None),
                template_name: "general".into(),
                template: json!({}),
                provider: json!({}),
                model: String::new(),
                images: false,
                workspace: root.clone(),
                system: String::new(),
                thinking: String::new(),
                effort: String::new(),
                window: 4096,
                names: vec!["run_command".into()],
                writable_paths: None,
                members: vec![],
                child: true,
                parallel_max: 1,
                prompt_layers: vec![],
                prompt_layers_hash: String::new(),
            };
            store::handle(&core, "command.setGrace", &json!({"graceMs":10}))
                .await
                .unwrap()
                .unwrap();
            let sub = new_id();
            db(&core).unwrap().execute("INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?,'general','single',1,1)",[&sub]).unwrap();
            let mut child = Turn::begin(&core, &sub, json!({"child":true})).unwrap();
            child.delegated_by = Some(Arc::new(turn.clone()));
            let value=model::tool(&child,&cfg,&json!({"id":"child","name":"run_command","input":{"command":"Write-Output 'finished-child'"}})).await.unwrap();
            println!("delegated={} code={}", value["status"], value["exit_code"]);
            assert_eq!(value["status"], "done");
            assert!(value["stdout"].as_str().unwrap().contains("finished-child"));
            assert!(!work::command_pending(&turn).unwrap());
            child.finish();
            tools::contexts::dispose(&core, &sub, None).await.unwrap();
            store::handle(&core, "command.setGrace", &json!({"graceMs":15000}))
                .await
                .unwrap()
                .unwrap();
            cfg.provider = json!({"kind":"codex"});
            cfg.child = false;
            let call = json!({"id":"transport","name":"run_command","input":{"command":"[Console]::Write('secret-output');Start-Sleep -Seconds 30"}});
            let stop = async {
                tokio::time::sleep(Duration::from_millis(1300)).await;
                turn.state.active.lock().unwrap()["A"].send(true).unwrap();
            };
            let (out, ()) = tokio::join!(model::tool(&turn, &cfg, &call), stop);
            let result = out.unwrap();
            assert_ne!(result["exit_code"], 0);
            let count:i64=db(&core).unwrap().query_row("SELECT COUNT(*) FROM messages WHERE session_id=? AND visibility='private-to-author' AND tool_calls LIKE '%run_command%'",[&sid],|r|r.get(0)).unwrap();
            let summary =
                ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
            println!(
                "external tool rows={count} summaries={}",
                summary["toolSummaries"]
            );
            assert_eq!(count, 1);
            assert_eq!(summary["toolSummaries"][0]["status"], "cancelled");
            assert_eq!(summary["toolSummaries"].as_array().unwrap().len(), 1);
            assert!(
                !summary["toolSummaries"]
                    .to_string()
                    .contains("secret-output")
            );
            assert!(!summary["toolSummaries"].to_string().contains("spill"));
            turn.finish();
            tools::contexts::dispose(&core, &sid, None).await.unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
