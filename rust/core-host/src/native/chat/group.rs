//! Only the host scheduler selects members, owns attempts, and authorizes
//! publication. The worker holds the durable messages and confirms their seqs.
use super::*;
mod commands;
pub(super) use commands::{watch_job, watch_video, attach_notices, acknowledge_notices};

#[derive(Clone)]
pub(super) struct Member {
    pub id: String,
    pub name: String,
    pub revision: String,
}
pub(super) fn roster(conn: &Connection, sid: &str) -> Result<Vec<Member>, RpcError> {
    let mut query=conn.prepare("SELECT id,name,template_name,overrides_json FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL ORDER BY created_at,rowid")?;
    let rows = query.query_map([sid], |row| {
        let id: String = row.get(0)?;
        let name: String = row.get(1)?;
        let revision = digest(&json!([
            id,
            name,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?
        ]));
        Ok(Member { id, name, revision })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

struct Request {
    continuation: Option<Value>,
    direct_owner: bool,
    board: board::Board,
    experiment: String,
    claims: HashMap<String, String>,
    client: Option<String>,
    failures: HashMap<String, String>,
    settled: bool,
    meter: Meter,
    final_text: Option<String>,
}
struct Pause {
    lease: Value,
    messages: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Chain {
    job_stops: HashMap<String, (String, String, watch::Sender<bool>)>,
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
        json!({"groupId":sid,"sessionId":sid,"status":if self.status.is_empty(){"idle"}else{self.status.as_str()},
            "rounds":self.rounds,"triggerSeq":self.trigger,"stopReason":self.reason,"error":self.error,
            "runningMemberIds":running(sid),"steps":steps,"routingDecisions":self.routes})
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
        let unrecovered=request.failures.values().next().cloned();
        let mut notice_only=request.failures.keys().all(|step|self.steps.iter().any(|s|{
            s["requestId"]==id && s["stepId"]==*step && s["source"]=="job-settled"
        }));
        let (task_status,task_reason)=match status {
            "completed" if unrecovered.is_some()=>("failed","member_failed"),
            _ => (status, reason),
        };
        notice_only &= unrecovered.is_some();
        let error = if task_status == "failed" {
            unrecovered
                .or_else(|| self.error.clone())
                .or_else(|| Some(task_reason.to_owned()))
        } else {
            None
        };
        if let Some(client) = client {
            tx.execute("UPDATE group_tasks SET status=?3,stop_reason=?4 WHERE group_id=?1 AND client_send_id=?2",params![sid,client,task_status,task_reason])?;
            let mut result = json!({"status":if task_status=="superseded"{"completed"}else{task_status},"stopReason":task_reason,"error":error});
            if task_status == "failed" {
                result["reasonCode"] = json!(if !request.failures.is_empty()
                    && request.failures.keys().all(|s| self.pauses.contains_key(s))
                {
                    "protocol_corrections_exhausted"
                } else if !request.failures.is_empty()
                    && request.failures.values().all(|e| e == model::recovery::BLOCKED) {
                    model::recovery::BLOCKED
                } else if notice_only {
                    "job_notice_failed"
                } else {
                    "group_execution_failed"
                })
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
        tx.commit()?;
        drop(conn);
        if let Some(source) = source {
            participation::dispatch(core);
            event(
                core,
                &source,
                true,
                None,
                "group.settings.changed",
                json!({}),
            );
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
        for (_, _, stop) in self.job_stops.values() {
            let _ = stop.send(true);
        }
        self.status = "failed".into();
        self.reason = Some("failed".into());
        self.error = Some(err.message.clone());
        self.run = None;
        self.pauses.clear();
        for tx in slot(sid).active.lock().unwrap().values() {
            let _ = tx.send(true);
        }
        for id in self.requests.keys().cloned().collect::<Vec<_>>() {
            if let Err(failure) = self.settle(core, sid, &id, "failed", "failed", false) {
                eprintln!("[rust-worker] group={} phase=settle error={}", sid, failure)
            }
        }
        core.set_busy(sid, false);
        self.terminal(core, sid);
    }
    fn pending_work(&self, core: &Core, sid: &str) -> RpcResult {
        let conn = db(core)?;
        let mut pending = work::pending(&conn, sid)?;
        let through: i64 = conn.query_row("SELECT coalesce(max(seq),0) FROM messages WHERE session_id=?", [sid], |r|r.get(0))?;
        pending.retain(|id, _| {
            self.requests
                .get(id)
                .is_some_and(|r| !r.settled && r.experiment.is_empty())
        });
        let mut jobs = HashMap::<String, Vec<String>>::new();
        for (request, _, _) in self.job_stops.values() {
            jobs.entry(request.clone()).or_default();
        }
        for (id, ready) in &self.job_ready {
            if !ready.is_empty() {
                // Fetch all results for this member together. Other members
                // and unrelated sends need not wait for the slower sibling.
                jobs.insert(id.clone(), ready.keys().filter(|member|
                    !self.job_stops.values().any(|(request,actor,_)|request==id && actor==*member)
                ).cloned().collect());
            }
        }
        Ok(json!({"workThroughSeq":through,"pendingWork":pending,"commandJobs":jobs,
            "commandRunning":self.job_stops.values().map(|(id,_,_)| id).collect::<Vec<_>>()}))
    }

    async fn advance(&mut self, core: &Core, sid: &str) -> Result<(), RpcError> {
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
        for lease in next["dispatch"]
            .as_array()
            .ok_or_else(|| failed("invalid_group_dispatch"))?
        {
            if lease["source"] == "job-settled"
                && let Some(members) = self.job_ready.get_mut(required(lease, "requestId")?)
            {
                members.remove(required(lease, "memberId")?);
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
        turn.direct_owner = request.direct_owner && resume.is_none() && turn.lease["source"] != "job-settled";
        let continuation=if !skip && resume.is_none() && matches!(turn.lease["source"].as_str(), Some("reaction"|"mention"))
            && request.continuation.as_ref().is_some_and(|r|r["runner"]==turn.lease["memberId"]
                && (r["from"].is_string() && r["from"]==turn.lease["resumeFrom"] ||
                    r.get("from").is_none() && turn.lease["source"]=="mention")) {
            self.requests.get_mut(required(&turn.lease,"requestId")?).unwrap().continuation.take()
        } else {None};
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
                if chain.epoch != turn.lease["chainEpoch"].as_str().unwrap_or("")
                    || chain.run.is_none()
                {
                    if let Err(e) = work::abort(&turn, "chain_interrupted") {
                        eprintln!("work cleanup: {}", e.message)
                    }
                    turn.finish();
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
            let model_name = config.as_ref().map_or("", |cfg| cfg.model.as_str());
            let completed = chain
                .complete(&turn, result, &meter, model_name, context)
                .await;
            if completed.is_ok()
                && succeeded
                && let Some(cfg) = config
            {
                turn.fold_when_idle(&cfg);
            }
            if (!succeeded || completed.is_err() || turn.cancelled())
                && let Err(e) = work::abort(
                    &turn,
                    if turn.cancelled() {
                        "cancelled"
                    } else {
                        "step_failed"
                    },
                )
            {
                eprintln!("work cleanup: {}", e.message);
            }
            turn.finish();
            let progress = match completed {
                Ok(()) => chain.advance(&turn.core, &turn.sid).await,
                Err(err) => Err(err),
            };
            if let Err(err) = progress {
                chain.fail(&turn.core, &turn.sid, &err);
            }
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

    async fn complete(
        &mut self,
        turn: &Turn,
        result: Result<Reply, RpcError>,
        meter: &Meter,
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
        let mut resume_member=None;
        let forced = lease["forced"] == true;
        let mut retryable = false;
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
                        && let Some((seq,body))=turn.speech.as_ref().and_then(|s|s.submitted()) {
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
                        if let Some(link)=reply.continuation {
                            resume_member=Some(link["runner"].clone());
                            let mut link=link;
                            link["from"]=json!(step_id);
                            step["resumeWork"]=link["id"].clone();
                            self.requests.get_mut(req).unwrap().continuation=Some(link);
                        }
                        routes = Some(reply.routes);
                    }
                    turn.event("turn.completed", json!({}));
                    status
                }
                Err(err) => {
                    step["error"] = json!(err.message);
                    if err.message == model::recovery::BLOCKED {
                        step["reasonCode"] = json!(model::recovery::BLOCKED);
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
                        turn.event(
                            "turn.failed",
                            json!({"status":"failed","source":lease["source"],"error":err.message}),
                        );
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
        step["status"] = json!(status);
        history::event(turn,"step.finished",&step)?;
        let mut evidence = step.clone();
        evidence.as_object_mut().unwrap().remove("finalText");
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
        let waiting=self.job_stops.values().any(|(r,m,_)|r==req && Some(m.as_str())==turn.member())
            || self.job_ready.get(req).is_some_and(|ms|ms.contains_key(turn.member().unwrap_or_default()));
        if !waiting {work::abort(turn,"step_ended")?;}
        self.call(
            "complete",
            json!({"lease":lease,"status":status,"retryable":retryable,"routeIds":routes,"offers":offers,"rejectedClaims":rejected,"assignmentSeqs":published,"resumeMember":resume_member}),
        )
        .await?;
        Ok(())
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
    let (members, owner, reactions, parallel, rounds, latest) = {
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
        (members, owner, reactions, parallel, rounds, latest)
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
            continuation: external.and_then(|(source,d)|source.and_then(|_|d.get("_resume").cloned())),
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
        },
    );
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
        SingleDisplay, publish_input, tracked_group, work_call, work_turn,
    };

    fn tracked_chain() -> Chain {
        let mut chain = Chain::default();
        chain.requests.insert(
            "request".into(),
            Request {
                continuation: None,
                direct_owner: false,
                board: Default::default(),
                experiment: String::new(),
                claims: HashMap::new(),
                client: Some("task".into()),
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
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
                continuation: None,
                direct_owner: false,
                board: Default::default(),
                experiment: "C".into(),
                claims: HashMap::new(),
                client: None,
                failures: HashMap::new(),
                settled: false,
                meter: Meter::default(),
                final_text: None,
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
        });
        assert_eq!(
            mentions("@甲二三 ＠甲 @甲二，@A@甲! @甲 @甲二", &members),
            ["甲二", "A@甲", "甲"]
        );
    }
}

pub(super) async fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    let sid = required(p, "groupId")?;
    if !is_group(&*db(core)?, sid)? {
        return Err(invalid("目标不是组会话"));
    }
    let state = slot(sid);
    let _writing = state.enter()?;
    let mut chain = state.chain.lock().await;
    match method {
        "group.chain" => Ok(chain.snapshot(sid)),
        "group.send" => send(core, sid, p, &mut chain, false, None).await,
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
        for (_, _, stop) in chain.job_stops.values() {
            let _ = stop.send(true);
        }
        chain.job_ready.clear();
        if state.active.lock().unwrap().is_empty() && chain.job_stops.is_empty() {
            chain.advance(core, sid).await?;
        }
        for tx in state.active.lock().unwrap().values() {
            let _ = tx.send(true);
        }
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

// A directed private wake uses the existing scheduler without a synthetic
// group.send, user row or work grant. Busy chains drain on the next turn or idle.
pub(super) async fn wake_member(core:&Core,sid:&str,member:&str,seq:i64)->Result<(),RpcError>{
    let state=slot(sid);
    let _writing=state.enter()?;
    let mut chain=state.chain.lock().await;
    if chain.run.is_some() { return Ok(()) }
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
    chain.requests.insert(request_id.clone(),Request{continuation:None,direct_owner:false,board:Default::default(),experiment:String::new(),
        claims:HashMap::new(),client:None,failures:HashMap::new(),settled:false,meter:Meter::default(),final_text:None});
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
   ledger::accept(core,sid,Some(required(p,"text")?),&[],false,None,ledger::Target::External(None,&d))?;
   participation::dispatch(core);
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
        for (request, _, stop) in self.job_stops.values() {
            if request == id {
                let _ = stop.send(true);
            }
        }
        let state = slot(sid);
        for member in response["members"].as_array().into_iter().flatten() {
            if let Some(tx) = state
                .active
                .lock()
                .unwrap()
                .get(member.as_str().unwrap_or_default())
            {
                let _ = tx.send(true);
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
