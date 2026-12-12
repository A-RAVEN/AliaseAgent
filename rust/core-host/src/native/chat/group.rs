//! Only the host scheduler selects members, owns attempts, and authorizes
//! publication. The worker holds the durable messages and confirms their seqs.
use super::*;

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
    client: Option<String>,
    failures: HashMap<String, String>,
    settled: bool,
}
struct Pause {
    lease: Value,
    messages: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Chain {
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
fn owner(conn: &Connection, sid: &str) -> Result<Option<String>, RpcError> {
    Ok(conn.query_row(
        "SELECT owner_member_id FROM sessions WHERE id=?1",
        [sid],
        |r| r.get(0),
    )?)
}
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
    fn snapshot(&self, sid: &str) -> Value {
        let mut steps = self.steps.clone();
        for step in &mut steps {
            if step.get("reasonCode").is_some() {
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
    ) -> Result<(), RpcError> {
        let request = self
            .requests
            .get_mut(id)
            .ok_or_else(|| failed("unknown_group_request"))?;
        if request.settled {
            return Ok(());
        }
        if let Some(client) = &request.client {
            let failed_step = request.failures.values().next();
            let (task_status, task_reason) = if status == "completed" && failed_step.is_some() {
                ("failed", "member_failed")
            } else {
                (status, reason)
            };
            let mut conn = db(core)?;
            let tx = conn.transaction()?;
            tx.execute("UPDATE group_tasks SET status=?3,stop_reason=?4 WHERE group_id=?1 AND client_send_id=?2",params![sid,client,task_status,task_reason])?;
            let mut result = json!({"status":if status=="superseded"{"completed"}else{status},"stopReason":reason,"error":failed_step.or(self.error.as_ref())});
            if status == "failed" {
                result["reasonCode"] = json!(if !request.failures.is_empty()
                    && request.failures.keys().all(|s| self.pauses.contains_key(s))
                {
                    "protocol_corrections_exhausted"
                } else {
                    "group_execution_failed"
                })
            }
            ledger::finish(&tx, sid, client, &result)?;
            tx.commit()?;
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
        self.status = "failed".into();
        self.reason = Some("failed".into());
        self.error = Some(err.message.clone());
        self.run = None;
        self.pauses.clear();
        for tx in slot(sid).active.lock().unwrap().values() {
            let _ = tx.send(true);
        }
        for id in self.requests.keys().cloned().collect::<Vec<_>>() {
            if let Err(failure) = self.settle(core, sid, &id, "failed", "failed") {
                eprintln!("[rust-worker] group={} phase=settle error={}", sid, failure)
            }
        }
        core.set_busy(sid, false);
        self.terminal(core, sid);
    }
    async fn advance(&mut self, core: &Core, sid: &str) -> Result<(), RpcError> {
        let next = self.call("next", json!({})).await?;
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
            )?;
        }
        for lease in next["dispatch"]
            .as_array()
            .ok_or_else(|| failed("invalid_group_dispatch"))?
        {
            self.launch(core, sid, lease.clone(), None)?;
        }
        self.status = required(&next, "status")?.to_owned();
        if next["idle"] == true {
            self.reason = next["reason"].as_str().map(str::to_owned);
            if self.status == "failed" {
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
        }
        Ok(())
    }

    fn launch(
        &self,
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
        let turn = Turn::begin(core, sid, lease)?;
        tokio::spawn(async move {
            let mut meter = Meter::default();
            let mut context = model::Attempt::new(resume);
            let config = model::Config::load(&turn.core, &turn.sid, turn.member());
            let (result, config) = match config {
                Err(err) => (Err(err), None),
                Ok(cfg) => {
                    let result = model::execute(&turn, &cfg, &mut meter, Some(&mut context)).await;
                    (result, Some(cfg))
                }
            };
            let mut chain = turn.state.chain.lock().await;
            if chain.epoch != turn.lease["chainEpoch"].as_str().unwrap_or("") || chain.run.is_none()
            {
                turn.finish();
                return;
            }
            let succeeded = result.is_ok();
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

    async fn publish(&mut self, turn: &Turn, reply: &Reply) -> Result<i64, RpcError> {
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
            json!({"lease":turn.lease,"publicSeq":seq}),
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
        context: model::Attempt,
    ) -> Result<(), RpcError> {
        let lease = &turn.lease;
        let step_id = required(lease, "stepId")?;
        let req = required(lease, "requestId")?;
        let attempt = required(lease, "attemptId")?;
        let mut step = json!({"stepId":step_id,"attemptId":attempt,"triggerSeq":lease["triggerSeq"],"source":lease["source"],"memberId":turn.member(),
            "error":null,"publicSeq":null,"finalText":null});
        let mut routes = None;
        let forced = lease["forced"] == true;
        let mut retryable = false;
        let status = if turn.cancelled() {
            "cancelled"
        } else {
            match result {
                Ok(reply) => {
                    let status = if reply.pass {
                        if forced { "forced_pass" } else { "passed" }
                    } else if reply.text.trim().is_empty() && reply.attachments.is_empty() {
                        if forced { "forced_empty" } else { "empty" }
                    } else {
                        let seq = self.publish(turn, &reply).await?;
                        step["publicSeq"] = json!(seq);
                        step["finalText"] = json!(reply.text);
                        "replied"
                    };
                    if turn.mode() == "owner" {
                        let route = json!({"ownerMemberId":turn.member(),"triggerSeq":lease["triggerSeq"],"selectedMemberIds":reply.routes,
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
                        routes = Some(reply.routes);
                    }
                    turn.event("turn.completed", json!({}));
                    status
                }
                Err(err) => {
                    step["error"] = json!(err.message);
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
        step["status"] = json!(status);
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
        self.call(
            "complete",
            json!({"lease":lease,"status":status,"retryable":retryable,"routeIds":routes}),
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
            self.pauses.clear();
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

async fn send(core: &Core, sid: &str, p: &Value, chain: &mut Chain) -> RpcResult {
    let speaker = opt(p, "speaker")?;
    let text = match &p["text"] {
        Value::Null => "",
        Value::String(s) => s.as_str(),
        _ => return Err(invalid("text 必须是字符串")),
    };
    let text = if text.trim().is_empty() { "" } else { text };
    let receipt = Receipt::from(p, "group", json!([speaker, text]))?;
    if let Some(r) = &receipt
        && let Some(saved) = ledger::replay(core, sid, r)?
    {
        return Ok(saved);
    }
    let (members, owner, reactions, parallel, rounds, latest) = {
        let conn = db(core)?;
        let members = roster(&conn, sid)?;
        let owner = owner(&conn, sid)?;
        let (reactions,parallel,rounds):(bool,bool,i64)=conn.query_row("SELECT reactions_enabled,parallel_enabled,coalesce(max_reaction_rounds,100) FROM sessions WHERE id=?1",[sid],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
        let mut latest = None;
        if let Some(id) = speaker {
            if !members.iter().any(|m| m.id == id) {
                return Err(invalid("speaker 不是本群活动成员"));
            }
            if text.is_empty() {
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
    let mentioned = mentions(text, &members);
    if speaker.is_none() && text.is_empty() {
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
        (!text.is_empty()).then_some(text),
        &[],
        false,
        receipt.as_ref(),
        ledger::Target::Group,
    )?;
    if chain.run.is_none() {
        *chain = Chain {
            epoch: new_id(),
            revision,
            ..Chain::default()
        };
    }
    chain.pauses.clear();
    let request_id = new_id();
    let client = receipt.as_ref().map(|r| r.client.clone());
    chain.requests.insert(
        request_id.clone(),
        Request {
            client: client.clone(),
            failures: HashMap::new(),
            settled: false,
        },
    );
    let admitted=async{
        if chain.run.is_none(){chain.start(core,sid,false)?}
        let args=json!({"groupId":sid,"requestId":request_id,"clientSendId":client,
            "userSeq":user_seq,"visibilitySeq":user_seq.or(latest),"rosterRevision":chain.revision,
            "members":members.iter().map(|m|json!({"id":m.id,"configRevision":m.revision})).collect::<Vec<_>>(),
            "speakerId":speaker,"mentionedIds":mentioned,"ownerId":owner,"parallel":parallel,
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
        "group.send" => send(core, sid, p, &mut chain).await,
        _ => {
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
