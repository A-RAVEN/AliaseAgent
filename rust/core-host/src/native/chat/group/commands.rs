//! The original send remains pending, but a sleeping job holds no speaking lease.
use super::*;
use std::time::Duration;

pub(in crate::native::chat) async fn watch_job(
    turn: Turn,
    admission: work::Admission,
    id: String,
    call: String,
    scope: String,
) {
    let request = turn.lease["requestId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let (stop, rx) = watch::channel(false);
    {
        let mut chain = turn.state.chain.lock().await;
        if turn.cancelled()
            || chain.run.is_none()
            || turn.lease["chainEpoch"] != chain.epoch
            || !chain.requests.get(&request).is_some_and(|r| !r.settled)
            || admission.background().is_err()
        {
            let _ = stop.send(true);
        }
        chain.job_stops.insert(id.clone(), (request.clone(), turn.member().unwrap().to_owned(), stop));
    }
    tokio::spawn(async move {
        let mut previous = Value::Null;
        let mut cancelled = false;
        let terminal = loop {
            tokio::time::sleep(Duration::from_millis(125)).await;
            cancelled |= *rx.borrow() || work::recheck(&turn, "run_command").is_err();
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
                    let size = json!([
                        v["spill"]["stdout"]["total_bytes"],
                        v["spill"]["stderr"]["total_bytes"]
                    ]);
                    if size != previous {
                        turn.event(
                            "command.progress",
                            json!({"runId":turn.run_id,"id":call,"jobId":id,
                            "background":true,"stdout":v["stdout"],"stderr":v["stderr"]}),
                        );
                        previous = size;
                    }
                }
                Ok(v) if matches!(v["status"].as_str(), Some("done" | "failed" | "killed")) => {
                    break Ok(v);
                }
                _ => break Err(failed("后台命令终态无法核实，保留执行审计")),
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
        chain.job_stops.remove(&id);
        let live = chain.run.is_some()
            && turn.lease["chainEpoch"] == chain.epoch
            && chain.requests.get(&request).is_some_and(|r| !r.settled);
        let result = async {
            let v = terminal?;
            saved_spill?;
            history::event(&turn,"command.finished",&json!({"id":call,"job":id,"result":v}))?;
            let wake = live
                && v["status"] != "killed"
                && !cancelled
                && !*rx.borrow()
                && work::recheck(&turn, "run_command").is_ok();
            let notice = json!({"kind":"job-settled","job_id":id,"status":v["status"],
                "exit_code":v["exit_code"],"duration_ms":v["duration_ms"],"error":v["error"],
                "stdout":v["stdout"],"stderr":v["stderr"],
                "stdout_ref":v["spill"]["stdout"]["ref"],"stderr_ref":v["spill"]["stderr"]["ref"]});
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
    turn: Turn, admission: work::Admission, id: String, cfg:model::Config
) -> Result<(), RpcError> {
    use crate::native::video_jobs as jobs;
    let request = required(&turn.lease,"requestId")?.to_owned();
    let (stop,mut rx) = watch::channel(false);
    {
        let mut chain = turn.state.chain.lock().await;
        if chain.job_stops.contains_key(&id) {return admission.settle("unknown",None,None)}
        if turn.cancelled() || chain.run.is_none() || turn.lease["chainEpoch"] != chain.epoch
            || !chain.requests.get(&request).is_some_and(|r| !r.settled) {
            let _=jobs::pause_watch(&turn.core,&id,"原发送已结束");
            return admission.finish(false);
        }
        admission.background()?;
        chain.job_stops.insert(id.clone(),(request.clone(),turn.member().unwrap().to_owned(),stop));
    }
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
                    _=tokio::time::sleep(Duration::from_millis(300))=>if !valid(){break Err(invalid("视频工作授权已终止"))},
                    result=&mut query=>break result,
                }
            }
        };
        let outcome=outcome.or_else(|e| jobs::pause_watch(&turn.core,&id,&e.message));
        let mut chain=turn.state.chain.lock().await;
        chain.job_stops.remove(&id);
        let live=chain.run.is_some() && turn.lease["chainEpoch"]==chain.epoch &&
            chain.requests.get(&request).is_some_and(|r|!r.settled);
        let wake=live && !*rx.borrow() && valid();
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
                        .push(Notice{run:turn.run_id.clone(),message});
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
    run: String,
    message: Value,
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
mod tests {
    use super::*;
    use crate::native::chat::tests::{tracked_group, work_turn};
    #[tokio::test]
    async fn tool_followup_delivers_only_its_own_confirmed_job_batch() {
        let scratch = crate::native::chat::tests::Scratch::new();
        {
            let core = crate::native::fixture::core(&scratch.0);
            let sid = tracked_group(&core);
            let turn = work_turn(&core, &sid, "A");
            let notice = |id: &str| Notice {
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
                chain.job_stops.insert("slow".into(),("request".into(),"A".into(),watch::channel(false).0));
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
