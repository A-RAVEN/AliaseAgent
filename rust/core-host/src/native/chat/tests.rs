use super::*;
use crate::native::fixture;
use std::fs;

pub(super) struct Scratch(pub(super) PathBuf);
impl Scratch {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!("aliasagent-chat-{}", new_id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("config.json"),json!({
            "version":1,"providers":{"P":{"api_key":"test","base_url":"https://example.invalid/v1",
                "models":[{"id":"m","context_window":128000}]}},
            "agent_types":{"general":{"provider":"P","model":"m","system_prompt":"fixture",
                "input_modalities":["text","image"],"max_context_tokens":8192,"tools":["read_file","read_image"]}}
        }).to_string()).unwrap();
        Self(root)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            // A running test service can still own the directory on unwind.
            // Preserve the original assertion instead of aborting on double panic.
            if std::thread::panicking() {
                eprintln!("test cleanup failed for {:?}: {error}", self.0);
            } else {
                panic!("test cleanup failed for {:?}: {error}", self.0);
            }
        }
    }
}

pub(super) fn tracked_group(core: &Core) -> String {
    let group = new_id();
    {
        let conn = db(core).unwrap();
        conn.execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at,owner_member_id) VALUES(?1,'group',1,1,'A')",
            [&group],
        )
        .unwrap();
        for member in ["A", "B"] {
            conn.execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
                VALUES(?1,?2,?1,'general',1)",
                params![member, group],
            )
            .unwrap();
        }
    }
    let receipt = Receipt {
        client: "task".into(),
        fingerprint: "sample".into(),
        kind: "group",
    };
    ledger::accept(
        core,
        &group,
        Some("request"),
        &[],
        false,
        Some(&receipt),
        ledger::Target::Group,
    )
    .unwrap();
    group
}

async fn activities(core: &Core, sid: &str) -> Vec<Value> {
    let page = store::handle(
        core,
        "message.query",
        &json!({"sessionId":sid,"pageSize":20}),
    )
    .await
    .unwrap()
    .unwrap();
    let task = ledger::task(core, &json!({"groupId":sid,"clientSendId":"task"})).unwrap();
    assert_eq!(page["groupActivities"], task["toolSummaries"]);
    page["groupActivities"].as_array().unwrap().clone()
}

fn with_events(scratch: &Scratch) -> (Core, tokio::sync::mpsc::Receiver<crate::native::output::Frame>) {
    let (core, frames) = fixture::with_pipe(&scratch.0);
    core.peers.lock().unwrap().insert(
        1,
        crate::native::Peer {
            participant:None,
            workspace: None,
            compact: true,
            device: None,
            pending: Arc::new(tokio::sync::Semaphore::new(1)),
        },
    );
    (core, frames)
}

pub(super) struct SingleDisplay {
    pub turn: Turn,
    frames: tokio::sync::mpsc::Receiver<crate::native::output::Frame>,
    _scratch: Scratch,
}

// Exercise the standalone runtime used by internal children, never the public creator.
fn internal_session(core: &Core) -> Value {
    let id = new_id();
    db(core).unwrap().execute("INSERT INTO sessions(id,agent_type,kind,created_at,updated_at) VALUES(?,'general','single',1,1)",[&id]).unwrap();
    json!({"session":{"id":id}})
}
impl SingleDisplay {
    pub async fn new() -> Self {
        let scratch = Scratch::new();
        let (core, frames) = with_events(&scratch);
        let created = internal_session(&core);
        let sid = created["session"]["id"].as_str().unwrap();
        let turn = Turn::begin(&core, sid, Value::Null).unwrap();
        ledger::accept(
            &core,
            sid,
            Some("request"),
            &[],
            true,
            None,
            ledger::Target::Single(&turn.run_id),
        )
        .unwrap();
        Self {
            turn,
            frames,
            _scratch: scratch,
        }
    }

    /// Resolve updates by stable ID, then reopen SQLite and walk one row per page.
    pub async fn verify(mut self, expected: &[&str], final_count: usize) {
        self.turn.finish();
        forget(&self.turn.sid);
        let mut live = std::collections::BTreeMap::new();
        let mut saved = Vec::new();
        let mut finals = 0;
        let mut user_id = Value::Null;
        while let Ok(frame) = self.frames.try_recv() {
            let frame: Value = serde_json::from_slice(&frame).unwrap();
            let event: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
            let data = &event["params"]["data"];
            let part = &data["displayPart"];
            if part.is_object() {
                let order = part["order"].as_u64().unwrap();
                assert_eq!(
                    part["id"],
                    format!("{}:{order}", part["kind"].as_str().unwrap())
                );
                if !live.contains_key(&order) {
                    assert_eq!(order as usize, live.len());
                }
                live.insert(order, part.clone());
            }
            match event["params"]["type"].as_str() {
                Some("user.message") => user_id = data["id"].clone(),
                Some("assistant.message") => {
                    saved.extend(data["displayParts"].as_array().unwrap().iter().cloned());
                    if data["isFinal"] == true {
                        finals += 1;
                    }
                }
                _ => {}
            }
        }
        assert_eq!(finals, final_count);
        assert_eq!(user_id, self.turn.run_id);
        let core = &self.turn.core;
        *db(core).unwrap() = store::open(&core.root, &core.config).unwrap();
        let mut query = json!({"sessionId":self.turn.sid,"pageSize":1,"compact":true});
        let mut rows = Vec::new();
        loop {
            let page = store::handle(core, "message.query", &query)
                .await
                .unwrap()
                .unwrap();
            let row = &page["messages"][0];
            if row["role"] == "user" {
                assert_eq!(row["id"], user_id);
                break;
            }
            rows.push(row["displayParts"].as_array().unwrap().clone());
            assert!(page["prevCursor"].is_number());
            query["before"] = page["prevCursor"].clone();
        }
        assert_eq!(rows.into_iter().rev().flatten().collect::<Vec<_>>(), saved);
        saved.sort_by_key(|part| part["order"].as_u64());
        assert_eq!(saved, live.into_values().collect::<Vec<_>>());
        assert!(saved.iter().all(|part| part["turnId"] == user_id));
        let values = saved
            .iter()
            .map(|part| {
                part["text"]
                    .as_str()
                    .or_else(|| part["toolId"].as_str())
                    .unwrap()
            })
            .collect::<Vec<_>>();
        assert_eq!(values, expected);
    }
}

#[tokio::test]
async fn finish_settles_only_open_tools_for_one_member_run_and_emits_terminal_activities() {
    let scratch = Scratch::new();
    let (core, mut frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let begin =
        |id| Turn::begin(&core, &sid, json!({"memberId":id,"clientSendId":"task"})).unwrap();
    let first = begin("A");
    let second = begin("B");
    let pending = json!({"id":"private-call","name":"mcp:private-host/read_file"});
    let done = json!({"id":"already-done","name":"list_dir"});
    for turn in [&first, &second] {
        ledger::record_tool(turn, &pending, "executing").unwrap()
    }
    ledger::record_tool(&first, &done, "executing").unwrap();
    ledger::record_tool(&first, &done, "done").unwrap();
    ledger::record_tool(
        &first,
        &json!({"id":"control","name":"group_route"}),
        "executing",
    )
    .unwrap();
    let live = activities(&core, &sid).await;
    assert_eq!(live.len(), 3);
    assert_eq!(live[0]["status"], "executing");
    assert_eq!(live[0]["toolName"], "read_file");
    assert!(!json!(live).to_string().contains("private-"));
    first.state.active.lock().unwrap()["A"].send(true).unwrap();
    first.finish();
    let partial = activities(&core, &sid).await;
    assert_eq!(partial[0]["status"], "cancelled");
    assert_eq!(partial[1]["status"], "executing");
    assert_eq!(partial[2]["status"], "done");
    // Late completions and duplicate starts cannot revive a settled row.
    ledger::record_tool(&first, &pending, "done").unwrap();
    ledger::record_tool(&first, &pending, "executing").unwrap();
    second.finish();
    let settled = activities(&core, &sid).await;
    assert_eq!(settled[0], partial[0]);
    assert_eq!(settled[1]["status"], "unknown");
    assert_eq!(settled[2], live[2]);
    let open: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM group_activities WHERE status='executing'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 0);
    let mut notifications = vec![];
    while let Ok(frame) = frames.try_recv() {
        let frame: Value = serde_json::from_slice(&frame).unwrap();
        let event: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        let params = &event["params"];
        if params["type"] == "group.activity"
            && matches!(
                params["data"]["status"].as_str(),
                Some("cancelled" | "unknown")
            )
        {
            notifications.push(params["data"].clone());
        }
    }
    assert_eq!(notifications, settled[..2]);
    forget(&sid);
}

#[tokio::test]
async fn old_process_activities_are_unknown_in_task_and_history_even_after_pid_reuse() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let turn = Turn::begin(&core, &sid, json!({"memberId":"A","clientSendId":"task"})).unwrap();
    ledger::record_tool(&turn, &json!({"id":"old","name":"read_file"}), "executing").unwrap();
    ledger::record_tool(&turn, &json!({"id":"hidden","name":"read_file"}), "done").unwrap();
    ledger::record_tool(
        &turn,
        &json!({"id":"invalid","name":"group_react"}),
        "error",
    )
    .unwrap();
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_activities SET process_id=?1",
            [std::process::id().to_string()],
        )
        .unwrap();
    let rows = activities(&core, &sid).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], "unknown");
    assert_eq!(rows[1]["status"], "error");
    assert_eq!(rows[1]["toolName"], "group_react");
    turn.finish();
    let persisted: String = db(&core)
        .unwrap()
        .query_row(
            "SELECT status FROM group_activities WHERE call_id='old'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(persisted, "executing");
    forget(&sid);
}

#[tokio::test]
async fn duplicate_reservation_shares_result_before_receipt_insert() {
    let state = Slot::default();
    let receipt = Receipt {
        client: "same".into(),
        fingerprint: "one".into(),
        kind: "agent",
    };
    let Reservation::Lead(lead) = state.reserve(Some(&receipt)).unwrap() else {
        panic!()
    };
    let Reservation::Follow(mut rx) = state.reserve(Some(&receipt)).unwrap() else {
        panic!()
    };
    let conflict = Receipt {
        fingerprint: "other".into(),
        ..receipt.clone()
    };
    assert!(state.reserve(Some(&conflict)).is_err());
    assert!(matches!(state.reserve(None).unwrap(), Reservation::Busy));
    let first = json!({"status":"completed","finalText":"one answer"});
    lead.tx.send(Some(Ok(first.clone()))).unwrap();
    drop(lead);
    let result = rx
        .wait_for(Option::is_some)
        .await
        .unwrap()
        .clone()
        .unwrap()
        .unwrap();
    assert_eq!(result, first);
    assert!(matches!(state.reserve(None).unwrap(), Reservation::Lead(_)));
}

#[tokio::test]
async fn dropped_caller_keeps_committed_write_alive_and_blocks_followup() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let created = internal_session(&core);
    let sid = created["session"]["id"].as_str().unwrap();
    let turn = Turn::begin(&core, sid, Value::Null).unwrap();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let task = turn.clone();
    let worker = tokio::spawn(async move {
        model::committed(&task,move |effect|async move{
            started.send(()).unwrap();
            wait.await.unwrap();
            fs::write(effect.core.root.join("effect.txt"),"written")?;
            let call=json!({"id":"x","name":"write_file","input":{"path":"effect.txt"},"status":"done","result":"ok"});
            ledger::assistant(&effect,&Reply{text:"do not publish this".into(),..Reply::default()},false,&[call])
        }).await
    });
    ready.await.unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert_eq!(
        cancel(&core, &json!({"sessionId":sid})).await.unwrap()["cancelled"],
        true
    );
    assert!(turn.effects.try_write().is_err());
    assert!(core.is_busy(sid));
    release.send(()).unwrap();
    drop(turn.effects.write().await);
    assert_eq!(
        fs::read_to_string(core.root.join("effect.txt")).unwrap(),
        "written"
    );
    let history = model::history(&turn, &db(&core).unwrap()).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["content"], "");
    assert_eq!(history[0]["toolCalls"][0]["status"], "done");
    let late = model::committed(&turn, |effect| async move {
        fs::write(effect.core.root.join("late.txt"), "unexpected")?;
        Ok(Value::Null)
    })
    .await;
    assert!(late.is_err());
    assert!(!core.root.join("late.txt").exists());
    assert!(ledger::assistant(&turn, &Reply::default(), false, &[]).is_err());
    turn.finish();
    forget(sid);
}

#[tokio::test]
async fn internal_session_reaches_projected_model_request_and_replays_receipt() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let created = internal_session(&core);
    let sid = created["session"]["id"].as_str().unwrap();
    let cfg = model::Config::load(&core, sid, None).unwrap();
    assert_eq!(cfg.window, 128000);
    assert_eq!(cfg.template_name, "general");
    assert!(cfg.images);
    let p = json!({"sessionId":sid,"text":"hello","clientSendId":"client-1"});
    let receipt = Receipt::from(&p, "agent", json!(["hello", []]))
        .unwrap()
        .unwrap();
    {
        let turn = Turn::begin(&core, sid, Value::Null).unwrap();
        assert!(core.is_busy(sid));
        ledger::accept(
            &core,
            sid,
            Some("hello"),
            &[],
            true,
            Some(&receipt),
            ledger::Target::Single(&turn.run_id),
        )
        .unwrap();
        let (system, defs) = cfg.surface(&turn);
        assert!(system.contains("fixture"));
        assert!(
            defs.as_array()
                .unwrap()
                .iter()
                .any(|d| d["name"] == "read_image")
        );
        let mut projection = fold::project(&turn, &cfg, &system, &defs, false)
            .await
            .unwrap();
        let mut messages = std::mem::take(&mut projection.messages);
        let budget = projection
            .fit(
                &turn,
                &cfg,
                &system,
                &mut messages,
                &defs,
                None,
                "main",
                None,
            )
            .unwrap();
        assert_eq!(
            Value::Array(messages),
            json!([{"role":"user","content":[{"type":"text","text":"hello"}]}])
        );
        assert_eq!(budget["fits"], true);
        projection.check(&turn).unwrap();
        let answer = Reply {
            text: "答复".into(),
            input: 120,
            output: 3,
            ..Reply::default()
        };
        ledger::assistant(&turn, &answer, false, &[]).unwrap();
        ledger::finish(
            &db(&core).unwrap(),
            sid,
            &receipt.client,
            &json!({"status":"completed","finalText":"答复"}),
        )
        .unwrap();
        turn.finish();
    }
    assert!(!core.is_busy(sid));
    let replay = single(&core, &p).await.unwrap();
    assert_eq!(replay["receipt"]["userSeq"], 1);
    assert_eq!(replay["finalText"], "答复");
    let mut changed = p.clone();
    changed["text"] = json!("other");
    assert_eq!(single(&core, &changed).await.unwrap_err().code, -32602);
    let count: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM messages WHERE session_id=?",
            [sid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 2);
    let guard = drain(&core, sid).await.unwrap();
    assert!(Turn::begin(&core, sid, Value::Null).is_err());
    forget(sid);
    drop(guard);
}

#[tokio::test]
async fn attachments_reject_outside_paths_and_do_not_reveal_another_members_private_image() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = new_id();
    let file = core.root.join("outside.gif");
    fs::write(&file, b"GIF89a\x01\x00\x01\x00\x00\x00\x00\x3b").unwrap();
    fs::create_dir(core.root.join("attachments")).unwrap();
    let attachment = core.root.join("attachments/image.gif");
    fs::copy(&file, &attachment).unwrap();
    model::validate_attachment(&core, attachment.to_str().unwrap()).unwrap();
    assert!(model::validate_attachment(&core, file.to_str().unwrap()).is_err());
    db(&core)
        .unwrap()
        .execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at,owner_member_id) VALUES(?,'group',1,1,'A')",
            [&sid],
        )
        .unwrap();
    for member in ["A", "B"] {
        db(&core).unwrap().execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'general',1)",params![member,sid]).unwrap();
    }
    let id = crate::native::resources::import_local(&core, &sid, Some("B"), &file).unwrap();
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let revision = group::roster(&db(&core).unwrap(), &sid)
        .unwrap()
        .into_iter()
        .find(|m| m.id == "A")
        .unwrap()
        .revision;
    let mut turn = Turn::begin(
        &core,
        &sid,
        json!({"memberId":"A","requestId":"image","visibilitySeq":1,"configRevision":revision}),
    )
    .unwrap();
    assert!(work::snapshot(&turn).unwrap().is_none());
    let call = json!({"id":"attachment-check","name":"read_image","input":{"path":format!("attachment:{id}")}});
    assert!(model::tool(&turn, &cfg, &call).await.is_err());
    db(&core)
        .unwrap()
        .execute(
            "INSERT INTO messages(id,seq,session_id,author,role,content,attachments,created_at)
        VALUES('m',2,?1,'B','assistant','共享',?2,2)",
            params![sid, json!([{"id":id}]).to_string()],
        )
        .unwrap();
    assert!(model::tool(&turn, &cfg, &call).await.is_err());
    turn.lease["visibilitySeq"] = json!(2);
    let image = model::tool(&turn, &cfg, &call).await.unwrap();
    assert_eq!(image["readImageBlock"]["source"]["media_type"], "image/gif");
    let saved=model::deliver(&turn,call.clone(),Ok(image)).unwrap();
    assert!(saved["image"]["version"].is_string());
    let projection=model::render_row(&turn,&cfg,&json!({"role":"assistant","toolCalls":[saved.clone()]})).unwrap();
    let wire=model::media::outgoing(&turn,&projection).unwrap().0;
    assert!(wire.contains("image/gif") && !wire.contains("_imageAccess"));
    let own=crate::native::resources::import_local(&core, &sid, Some("A"), &file).unwrap();
    let mut private=call.clone();
    private["input"]["path"]=json!(format!("attachment:{own}"));
    assert!(model::tool(&turn,&cfg,&private).await.is_err());
    let mut mixed=call.clone();
    mixed["input"]["video_id"]=json!("vid_test");
    assert!(model::tool(&turn,&cfg,&mixed).await.is_err());
    work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":[]})).unwrap();
    assert!(model::tool(&turn,&cfg,&call).await.is_err());
    assert!(model::media::outgoing(&turn,&projection).is_err());
    let job=publish_then_claim(&turn, "read-job", "查看共享图片");
    turn.work_execution = work::snapshot(&turn).unwrap();
    assert!(model::tool(&turn,&cfg,&call).await.is_ok());
    assert!(model::tool(&turn,&cfg,&private).await.is_ok());
    let mut sent=model::render_row(&turn,&cfg,&json!({"role":"assistant","toolCalls":[saved]})).unwrap();
    assert!(model::media::outgoing(&turn,&sent).unwrap().0.contains("image/gif"));
    assert!(model::media::release(&mut sent));
    work_call(&turn,"finish-image",json!({"action":"complete","id":job["id"]})).unwrap();
    turn.work_execution=work::snapshot(&turn).unwrap();
    assert!(!model::media::outgoing(&turn,&sent).unwrap().0.contains("image/gif"));
    work::rpc(&core,"group.work.policy",&json!({"groupId":sid,"exemptions":null})).unwrap();
    db(&core).unwrap().execute("UPDATE group_members SET history_after_seq=2 WHERE id='A'",[]).unwrap();
    assert!(model::tool(&turn,&cfg,&call).await.is_err());
    turn.finish();
    forget(&sid);
}

#[tokio::test]
async fn mixed_legacy_native_seq_uses_sqlite_rowid_across_sessions() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    db(&core)
        .unwrap()
        .execute_batch(
            "
        INSERT INTO sessions(id,created_at,updated_at,auto_title) VALUES ('first',0,0,0),('second',0,0,1);
        INSERT INTO messages(rowid,id,seq,session_id,role,content,created_at)
            VALUES(670,'prior',670,'first','user','legacy',1);",
        )
        .unwrap();
    let turn = Turn::begin(&core, "second", Value::Null).unwrap();
    let accepted = ledger::accept(
        &core,
        "second",
        Some("new title"),
        &[],
        false,
        None,
        ledger::Target::Single(&turn.run_id),
    )
    .unwrap();
    assert_eq!(accepted, Some(671));
    let group = tracked_group(&core);
    let reply = ledger::assistant(
        &turn,
        &Reply {
            text: "answer".into(),
            ..Reply::default()
        },
        false,
        &[],
    )
    .unwrap();
    assert_eq!(reply["seq"], 673);
    turn.finish();
    forget("second");
    let db = db(&core).unwrap();
    let title: String = db
        .query_row("SELECT title FROM sessions WHERE id='second'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(title, "new title");
    let receipt: i64 = db
        .query_row(
            "SELECT user_seq FROM send_receipts WHERE session_id=?1",
            [group],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(receipt, 672);
    let mismatched: i64 = db
        .query_row(
            "SELECT count(*) FROM messages WHERE seq IS NOT rowid",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(mismatched, 0);
}

pub(super) fn work_turn(core: &Core, sid: &str, id: &str) -> Turn {
    let revision = group::roster(&db(core).unwrap(), sid)
        .unwrap()
        .into_iter()
        .find(|m| m.id == id)
        .unwrap()
        .revision;
    Turn::begin(
        core,
        sid,
        json!({"memberId":id,"clientSendId":"task","requestId":"request","configRevision":revision}),
    )
    .unwrap()
}
pub(super) fn publish_input(title: &str) -> Value {
    json!({"action":"publish","tasks":[{"title":title}]})
}
fn publish_step(t: &Turn, id: &str, title: &str) -> Value {
    let mut step = t.clone();
    step.lease["stepId"] = json!(id);
    work_call(&step, id, publish_input(title)).unwrap()
}
pub(super) fn publish_then_claim(t: &Turn, id: &str, title: &str) -> Value {
    let job = publish_step(t, &format!("publish-{id}"), title);
    work_call(t, id, json!({"action":"claim","id":job[0]["id"]})).unwrap()
}
pub(super) fn work_call(t: &Turn, id: &str, args: Value) -> RpcResult {
    let output = work::manage(t, &json!({"id":id,"input":args}))?;
    Ok(serde_json::from_str(output["content"].as_str().unwrap())?)
}

#[tokio::test]
async fn only_owner_can_end_work_without_deleting_history() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let job = work_call(&a, "publish", publish_input("review")).unwrap()[0].clone();
    let delete = json!({"action":"delete","id":job["id"]});
    assert!(work_call(&b, "deny", delete.clone()).is_err());
    work_call(&b, "take", json!({"action":"claim","id":job["id"]})).unwrap();
    assert!(work_call(&a, "busy", delete.clone()).is_err());
    assert!(work_call(&b, "missing", json!({"action":"fail","id":job["id"]})).is_err());
    for action in ["fail","cancel","reopen","delete","confirm","submit","withdraw","complete"] {
        assert!(work_call(&b,action,json!({"action":action,"id":job["id"]})).is_err());
    }
    work_call(&a,"refresh",json!({"action":"list"})).unwrap();
    let decision=json!({"action":"withdraw","id":job["id"]});
    let removed=work_call(&a,"end",decision.clone()).unwrap();
    assert_eq!(removed["state"],"withdrawn");
    assert_eq!(work_call(&a,"end",decision).unwrap(),removed);
    assert!(work_call(&a,"delete",delete).is_err());
    assert_eq!(work_call(&a,"history",json!({"action":"list","history":true})).unwrap()[0]["state"],"withdrawn");
    assert_eq!(
        work_call(&a, "list", json!({"action":"list"})).unwrap(),
        json!([])
    );
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM work_events WHERE sid=?",
                [&sid],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        3
    );
    a.finish();
    b.finish();
}

#[tokio::test]
async fn unclaimed_prompt_uses_committed_open_work_and_a_fresh_owner_step() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    db(&core)
        .unwrap()
        .execute("UPDATE sessions SET owner_member_id='A' WHERE id=?", [&sid])
        .unwrap();
    let mut owner = work_turn(&core, &sid, "A");
    owner.lease["stepId"] = json!("planning");
    let jobs = work_call(
        &owner,
        "publish",
        json!({"action":"publish","tasks":[
                {"title":"orders"},{"title":"stock"}
        ]}),
    )
    .unwrap();
    let ids = vec![jobs[0]["id"].clone(), jobs[1]["id"].clone()];
    assert_eq!(
        work::pending(&*db(&core).unwrap(), &sid).unwrap()["request"].len(),
        2
    );
    owner.finish();

    let reader = work_turn(&core, &sid, "B");
    work_call(&reader, "claim", json!({"action":"claim","id":ids[0]})).unwrap();
    let pending = work::pending(&*db(&core).unwrap(), &sid).unwrap();
    assert_eq!(pending["request"].len(), 1);
    assert_eq!(pending["request"][ids[1].as_str().unwrap()], "open");
    let mut back = work_turn(&core, &sid, "A");
    back.lease["stepId"] = json!("return");
    back.lease["mode"] = json!("owner");
    back.lease["unclaimedWorkIds"] = json!(ids);
    let mut system = String::new();
    let mut tools = json!([]);
    work::configure(&back, &mut system, &mut tools).unwrap();
    speech::configure(&mut system, &mut tools);
    assert!(!system.contains("stock") && !system.contains("orders") && !system.contains("operations"));
    assert!(!system.contains("本次待认领工作"));
    let snapshot = work::snapshot_for_turn(&back).unwrap().unwrap();
    assert!(snapshot.contains("stock") && snapshot.contains("orders"));
    assert!(!snapshot.contains("\"operations\""));
    assert!(work::closing_ids(&back).unwrap().is_empty());
    let cfg = model::Config::load(&core,&sid,Some("A")).unwrap();
    work::surface(&mut back.clone(), &cfg, &mut system,&mut tools).unwrap();
    let actions=&tools[0]["input_schema"]["properties"]["action"]["enum"];
    for action in ["publish","claim","list"] {
        assert!(actions.as_array().unwrap().contains(&json!(action)));
    }
    assert_eq!(
        work_call(&back, "self", json!({"action":"claim","id":ids[1]})).unwrap()["state"],
        "active"
    );
    assert!(
        work::pending(&*db(&core).unwrap(), &sid)
            .unwrap()
            .is_empty()
    );
    reader.finish();
    back.finish();
}

#[tokio::test]
async fn work_multiplayer_self_claim_notice_only_for_open_owner_publish() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut owner = work_turn(&core, &sid, "A");
    owner.lease["stepId"] = json!("planning");
    let first = work_call(&owner,"plan",publish_input("plan")).unwrap();
    assert!(work::step_notices(&owner).unwrap().is_empty());
    owner.lease["mode"] = json!("owner");
    assert!(work::step_notices(&owner).unwrap().join("").contains("剩余轮次预算"));
    assert_eq!(work_call(&owner,"early",json!({"action":"claim","id":first[0]["id"]})).unwrap_err().message,"work_turn_conflict");
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let (mut system, mut defs) = cfg.surface(&owner);
    work::configure(&owner, &mut system, &mut defs).unwrap();
    work::surface(&mut owner, &cfg, &mut system, &mut defs).unwrap();
    assert!(defs.to_string().contains("inviteMember"));
    let second = work_call(&owner,"assign",json!({"action":"publish","tasks":[{"title":"read","inviteMember":"B"}]})).unwrap();
    assert!(work::step_notices(&owner).unwrap().is_empty());
    work_call(&owner,"withdraw",json!({"action":"withdraw","id":second[0]["id"]})).unwrap();
    assert_eq!(work::step_notices(&owner).unwrap().len(),1);
    work_call(&owner,"withdraw-first",json!({"action":"withdraw","id":first[0]["id"]})).unwrap();
    assert!(work::step_notices(&owner).unwrap().is_empty());
    owner.finish();
}

#[tokio::test]
async fn work_owner_can_publish_repeatedly_even_after_a_denied_claim() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    db(&core)
        .unwrap()
        .execute("UPDATE sessions SET owner_member_id='A' WHERE id=?", [&sid])
        .unwrap();
    let mut owner = work_turn(&core, &sid, "A");
    owner.lease["stepId"] = json!("planning");
    let publish = |title: &str| work_call(&owner, title, publish_input(title)).unwrap()[0].clone();
    let first = publish("orders");
    let second = publish("stock");
    let claim = json!({"action":"claim","id":first["id"]});
    assert_eq!(
        work_call(&owner, "self", claim).unwrap_err().message,
        "work_turn_conflict"
    );
    let third = publish("packing");
    let jobs = work_call(&owner, "check", json!({"action":"list"})).unwrap();
    assert_eq!(jobs, json!([first, second, third]));
    assert!(
        jobs.as_array()
            .unwrap()
            .iter()
            .all(|job| job["state"] == "open" && job["executionId"].is_null())
    );
    owner.finish();
}

#[tokio::test]
async fn work_owner_claim_then_publish_same_turn_allows_open_work_and_blocks_claim() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut owner = work_turn(&core, &sid, "A");
    owner.lease["stepId"] = json!("planning");
    let first = work_call(&owner, "first", publish_input("first")).unwrap()[0].clone();
    assert_eq!(first["state"], "open");
    assert!(first["runner"].is_null());
    owner.finish();

    let mut owner = work_turn(&core, &sid, "A");
    owner.lease["stepId"] = json!("next-step");
    let active = work_call(&owner, "take", json!({"action":"claim","id":first["id"]})).unwrap();
    assert_eq!(active["state"], "active");
    let second = work_call(&owner, "next", publish_input("second")).unwrap()[0].clone();
    assert_eq!(second["state"], "open");
    assert!(second["runner"].is_null());
    assert_eq!(
        work_call(&owner, "again", json!({"action":"claim","id":second["id"]}))
            .unwrap_err()
            .message,
        "work_turn_conflict"
    );
    let jobs = work_call(&owner, "list", json!({"action":"list"})).unwrap();
    assert_eq!(jobs.as_array().unwrap().len(), 2);
    assert_eq!(jobs[0]["runner"], "A");
    assert_eq!(jobs[1]["state"], "open");
    assert!(jobs[1]["runner"].is_null());
    owner.finish();
}

#[tokio::test]
async fn work_authorization_owner_and_stale_calls() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    db(&core)
        .unwrap()
        .execute("UPDATE sessions SET owner_member_id='A' WHERE id=?", [&sid])
        .unwrap();
    let mut a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let cmd = json!({"name":"run_command","id":"cmd1","input":{"command":"private-text"}});
    assert!(work::admit(&a, &cmd).is_err());
    assert!(work_call(&b, "bad", publish_input("no")).is_err());
    let proposed = work_call(&b, "p", json!({"action":"propose","title":"inventory"})).unwrap();
    let approve = json!({"action":"approve","id":proposed["id"]});
    assert!(work_call(&b, "bad2", approve.clone()).is_err());
    let approved = work_call(&a, "ok", approve).unwrap();
    assert_eq!(approved["state"], "open");
    assert!(work::admit(&b, &cmd).is_err());
    a.lease["stepId"] = json!("owner-step");
    let mut defs = json!([]);
    work::configure(&a, &mut String::new(), &mut defs).unwrap();
    assert!(!defs.to_string().contains("publish_claim"));
    let title_schema = &defs[0]["input_schema"]["properties"]["tasks"]["items"]["properties"]["title"];
    assert_eq!(title_schema["minLength"], 1);
    assert!(title_schema.get("maxLength").is_none());
    assert!(
        work_call(
            &a,
            "legacy",
            json!({"action":"publish_claim","title":"retired"})
        )
        .is_err()
    );
    assert!(work_call(&a, "blank", publish_input("  ")).is_err());
    let title = "整理订单明细".repeat(100);
    let input = publish_input(&title);
    let published = work_call(&a, "one", input.clone()).unwrap();
    assert_eq!(published[0]["title"], title);
    assert_eq!(published, work_call(&a, "one", input).unwrap());
    let claim = json!({"action":"claim","id":published[0]["id"]});
    assert_eq!(
        work_call(&a, "same", claim.clone()).unwrap_err().message,
        "work_turn_conflict"
    );
    assert!(work::snapshot(&a).unwrap().is_none());
    a.finish();
    a = work_turn(&core, &sid, "A");
    a.lease["stepId"] = json!("owner-step");
    assert_eq!(
        work_call(&a, "retry", json!({"action":"claim","id":approved["id"]}))
            .unwrap_err()
            .message,
        "work_turn_conflict"
    );
    a.finish();
    a = work_turn(&core, &sid, "A");
    a.lease["stepId"] = json!("next-step");
    let first = work_call(&a, "take", claim.clone()).unwrap();
    assert_eq!(first, work_call(&a, "take", claim).unwrap());
    assert_eq!(
        work_call(&a, "busy", json!({"action":"claim","id":approved["id"]}))
            .unwrap_err()
            .message,
        "member_busy"
    );
    assert_eq!(
        work_call(&a, "list", json!({"action":"list"}))
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    work_call(&b,"refresh",json!({"action":"list"})).unwrap();
    let second = work_call(&b, "claim", json!({"action":"claim","id":approved["id"]})).unwrap();
    assert_ne!(first["executionId"], second["executionId"]);
    a.work_execution = work::snapshot(&a).unwrap();
    let running = work::admit(&a, &cmd).unwrap();
    assert!(work::command_pending(&a).unwrap());
    assert!(work_call(&a,"early",json!({"action":"submit","id":first["id"]})).is_err());
    let released=work_call(&a,"release",json!({"action":"release","id":first["id"]})).unwrap();
    assert_eq!(released["state"],"open");
    assert!(work_call(&a,"still",json!({"action":"claim","id":first["id"]})).is_err());
    assert!(work::admit(&a, &cmd).is_err());
    assert!(work_call(&a, "reopen", json!({"action":"reopen","id":first["id"]})).is_err());
    running.finish(true).unwrap();
    let again = work_call(&a, "new", json!({"action":"claim","id":first["id"]})).unwrap();
    assert_ne!(first["executionId"], again["executionId"]);
    assert!(work::admit(&a, &cmd).is_err());
    work::abort(&b,"step_ended").unwrap();
    assert!(work::snapshot(&b).unwrap().is_none());
    let close=json!({"action":"complete","id":second["id"]});
    assert!(work_call(&a,"stale",close.clone()).is_err());
    work_call(&a,"refresh",json!({"action":"list"})).unwrap();
    work_call(&a,"complete",close).unwrap();
    work::abort(&a, "step_failed").unwrap();
    assert!(work::snapshot(&a).unwrap().is_none());
    let c = db(&core).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM work_audit WHERE decision='execution_grant_expired'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    drop(c);
    a.finish();
    b.finish();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn work_race_and_exemption_intersection() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let read = json!({"id":"r","name":"read_file"});
    work::admit(&a, &read).unwrap().finish(true).unwrap();
    let set = |tools: Value| {
        work::rpc(
            &core,
            "group.work.policy",
            &json!({"groupId":sid,"exemptions":tools}),
        )
    };
    set(json!([])).unwrap();
    assert!(work::admit(&a, &read).is_err());
    assert!(set(json!(["write_file"])).is_err());
    assert!(work::admit(&a, &read).is_err());
    set(Value::Null).unwrap();
    work::admit(&a, &read).unwrap().finish(true).unwrap();
    let w = publish_step(&a, "create", "one");
    let gate = Arc::new(std::sync::Barrier::new(2));
    let claim = |t: Turn| {
        let gate = gate.clone();
        let args = json!({"action":"claim","id":w[0]["id"]});
        tokio::task::spawn_blocking(move || {
            gate.wait();
            work_call(&t, "c", args)
        })
    };
    let (x, y) = tokio::join!(claim(a.clone()), claim(b.clone()));
    assert_ne!(x.unwrap().is_ok(), y.unwrap().is_ok());
    db(&core)
        .unwrap()
        .execute("UPDATE sessions SET workspace='other' WHERE id=?", [&sid])
        .unwrap();
    assert!(work::snapshot(&a).unwrap().is_none() && work::snapshot(&b).unwrap().is_none());
    a.finish();
    b.finish();
}

#[tokio::test]
async fn work_gate_stops_dispatch_before_effects() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let err = work_call(&a, "bad-confirm", json!({"action":"confirm","id":"no","message":"done"})).unwrap_err();
    assert!(err.message.contains("work_message_unavailable") && err.message.contains("去掉 message"));
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    for name in [
        "run_command",
        "write_file",
        "edit_file",
        "generate_image",
        "spawn_subagent",
        "future_plugin",
    ] {
        cfg.names.push(name.to_owned());
        let call = json!({"id":"x","name":name,"input":{"path":"should_not_exist","content":"unexpected"}});
        let err = model::tool(&a, &cfg, &call).await.unwrap_err();
        assert!(
            err.message.contains("execution_permission_required"),
            "{name}: {}",
            err.message
        );
    }
    assert!(!cfg.workspace.join("should_not_exist").exists());
    a.finish();
}

#[tokio::test]
async fn work_transport_requires_verified_binding() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    crate::native::mcp::work_transport_probe(|name| async move {
        crate::native::mcp::refresh(&mut cfg.names, &mut cfg.template, &mut json!([]));
        let invoke = |id: &str| json!({"name":name,"id":id,"input":{}});
        assert!(model::tool(&a, &cfg, &invoke("one")).await.is_err());
        let bindings = crate::native::mcp::bindings();
        let binding = &bindings[&name];
        work::rpc(
            &core,
            "group.work.trust",
            &json!({"groupId":sid,"binding":binding,"trusted":true}),
        )
        .unwrap();
        assert_eq!(
            model::tool(&a, &cfg, &invoke("two")).await.unwrap()["ok"],
            true
        );
        work::rpc(
            &core,
            "group.work.trust",
            &json!({"groupId":sid,"binding":binding,"trusted":false}),
        )
        .unwrap();
        assert!(model::tool(&a, &cfg, &invoke("three")).await.is_err());
        assert!(work::recheck(&a, binding).is_err());
        a.finish();
    })
    .await;
}

#[tokio::test]
async fn work_revocation_on_member_change_and_rollback() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let first = publish_then_claim(&a, "claim", "first");
    assert!(work_call(&a, "claim", json!({"action":"claim","id":"different"})).is_err());
    db(&core)
        .unwrap()
        .execute("UPDATE group_members SET removed_at=1 WHERE id='A'", [])
        .unwrap();
    let status = work::rpc(
        &core,
        "group.work.get",
        &json!({"groupId":sid,"id":first["id"]}),
    )
    .unwrap();
    assert_eq!(status["state"],"active");
    assert_eq!(status["executions"][0]["endReason"],"member_changed");
    assert!(work::snapshot(&a).unwrap().is_none());
    a.finish();
    db(&core).unwrap().execute("UPDATE group_members SET removed_at=NULL WHERE id='A'",[]).unwrap();
    let replacement=work_turn(&core,&sid,"A");
    assert!(work::link(&db(&core).unwrap(),&sid,"A",first["id"].as_str().unwrap()).is_err());
    assert!(work_call(&replacement,"release",json!({"action":"release","id":first["id"]})).is_err());
    work_call(&replacement,"list",json!({"action":"list"})).unwrap();
    assert_eq!(work_call(&replacement,"withdraw",json!({"action":"withdraw","id":first["id"]})).unwrap()["state"],"withdrawn");
}

#[tokio::test]
async fn work_cancel_only_interrupts_the_matching_active_job() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let first = publish_then_claim(&a, "c1", "completed");
    work_call(&a,"end",json!({"action":"complete","id":first["id"]})).unwrap();
    let next = publish_then_claim(&a, "c2", "active");
    let cancel = |job: &Value, request: &str| {
        work::rpc(
            &core,
            "group.work.cancel",
            &json!({"groupId":sid,"id":job["id"],"requestId":request}),
        )
        .unwrap()
    };
    assert!(work::rpc(&core,"group.work.cancel",&json!({"groupId":sid,"id":first["id"],"requestId":"old"})).is_err());
    assert!(!a.cancelled());
    assert_eq!(work::snapshot(&a).unwrap().unwrap(), next["executionId"]);
    assert_eq!(cancel(&next,"cancel-new")["state"],"active");
    assert!(a.cancelled());
    a.finish();
}

#[tokio::test]
async fn work_legacy_single_keeps_its_own_tool_surface() {
    let sample = SingleDisplay::new().await;
    let t = &sample.turn;
    let mut cfg = model::Config::load(&t.core, &t.sid, None).unwrap();
    cfg.names.push("get_current_time".into());
    let (mut system, mut defs) = cfg.surface(t);
    let before = defs.clone();
    work::configure(t, &mut system, &mut defs).unwrap();
    assert_eq!(before, defs);
    let result = model::tool(
        t,
        &cfg,
        &json!({"name":"get_current_time","id":"clock","input":{}}),
    )
    .await
    .unwrap();
    assert_eq!(result["ok"], true);
    assert!(work::rpc(&t.core, "group.work.list", &json!({"groupId":t.sid})).is_err());
    t.finish();
}

#[tokio::test]
async fn work_batch_publish_is_atomic_replayable_and_independently_claimable() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let mut batch = publish_input("orders");
    batch["tasks"]
        .as_array_mut()
        .unwrap()
        .push(json!({"title":"stock","acceptance":"  "}));
    let counts = || {
        db(&core).unwrap().query_row(
        "SELECT (SELECT count(*) FROM group_work),(SELECT count(*) FROM work_events),(SELECT count(*) FROM messages)",
        [],|r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?))).unwrap()
    };
    let before = counts();
    for bad in [
        batch.clone(),
        json!({"action":"publish","title":"legacy","requiredResults":[]}),
        json!({"action":"publish","tasks":[]}),
    ] {
        assert!(work_call(&a, "batch", bad).is_err());
        assert_eq!(counts(), before);
    }
    batch["tasks"][1]=json!({"title":"stock"});
    let jobs = work_call(&a, "batch", batch.clone()).unwrap();
    assert_eq!(jobs, work_call(&a, "batch", batch).unwrap());
    assert_eq!(jobs[0]["title"], "orders");
    assert!(jobs[1].get("acceptance").is_none());
    assert_ne!(jobs[0]["id"], jobs[1]["id"]);
    assert!(work_call(&a, "batch", publish_input("changed")).is_err());
    assert_eq!(counts(), (before.0 + 2, before.1 + 1, before.2 + 2));
    let mut a = a;
    a.lease["stepId"] = json!("take");
    let take = |i: usize| json!({"action":"claim","id":jobs[i]["id"]});
    work_call(&a, "take", take(0)).unwrap();
    assert_eq!(
        work_call(&a, "busy", take(1)).unwrap_err().message,
        "member_busy"
    );
    assert_eq!(work_call(&b,"take",take(1)).unwrap()["title"],"stock");
    a.finish();
    b.finish();
}

fn speech_tool(t: &Turn, id: &str, name: &str, input: Value) -> RpcResult {
    let result = speech::call(t, &json!({"id":id,"name":name,"input":input}))?;
    Ok(serde_json::from_str(result["content"].as_str().unwrap())?)
}

#[tokio::test]
async fn work_records_are_not_speech_and_keep_their_send_step_and_history_boundary() {
    let scratch = Scratch::new();
    let (core, _events) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let jobs = publish_step(&a, "publish-step", "检查");
    let page = |cursor: i64| ledger::task(&core, &json!({
        "groupId":sid, "clientSendId":"task", "cursor":cursor, "pageSize":1
    })).unwrap();
    let first = page(0);
    assert_eq!(first["publicMessages"], json!([]));
    let event = &first["workEvents"][0];
    assert_eq!(event["stepId"], "publish-step");
    assert_eq!(event["workId"], jobs[0]["id"]);
    assert_eq!(event["actor"], "A");
    assert_eq!(event["action"], "publish");
    let published: i64 = db(&core).unwrap().query_row(
        "SELECT published_seq FROM group_work WHERE sid=?", [&sid], |r| r.get(0)
    ).unwrap();
    assert_eq!(event["seq"], published);
    let b = work_turn(&core, &sid, "B");
    db(&core).unwrap().execute("UPDATE group_members SET history_after_seq=? WHERE id='B'", [published]).unwrap();
    assert_eq!(work_call(&b,"list",json!({"action":"list"})).unwrap(), json!([]));
    a.lease["stepId"] = json!("next");
    let floor = Arc::new(AsyncMutex::new(()));
    a.speech = Some(Arc::new(speech::Speech::new(floor.clone(), speech::reserve(floor).await, 0)));
    let text = "【工作 W123 · claim → active】这是用户要求的原文";
    let claim = json!({"action":"claim","id":jobs[0]["id"],"message":text});
    let claimed = work_call(&a, "claim", claim.clone()).unwrap();
    assert_eq!(work_call(&a, "claim", claim).unwrap(), claimed);
    let first = page(0);
    let second = page(first["nextCursor"].as_i64().unwrap());
    assert_eq!(second["workEvents"][0]["action"], "claim");
    let third = page(second["nextCursor"].as_i64().unwrap());
    assert_eq!(third["publicMessages"][0]["content"], text);
    assert!(third["nextCursor"].is_null());
    ledger::evidence(&db(&core).unwrap(), &sid, Some("task"), "steps", Some("step"),
        Some(&json!({"memberId":"A","status":"failed","error":"raw private diagnostic"}))).unwrap();
    let shared = ledger::task(&core, &json!({"groupId":sid,"clientSendId":"task","publicOnly":true})).unwrap();
    assert!(shared.get("receipt").is_none());
    assert!(!shared.to_string().contains("raw private diagnostic"));
    assert!(shared["publicMessages"][0].get("content").is_none());
    assert!(shared["publicMessages"][0]["evidenceOrder"].as_i64().unwrap() <
        shared["steps"][0]["evidenceOrder"].as_i64().unwrap());
    let history = store::handle(&core,"message.query",&json!({"sessionId":sid,"pageSize":1})).await.unwrap().unwrap();
    assert_eq!(history["messages"][0]["content"],text);
    let prior = store::handle(&core,"message.query",&json!({"sessionId":sid,"pageSize":1,"before":history["prevCursor"]})).await.unwrap().unwrap();
    assert_eq!(prior["groupWorkEvents"], json!([&first["workEvents"][0], &second["workEvents"][0]]));
    assert!(event.get("acceptance").is_none() && event.get("reason").is_none());
    db(&core).unwrap().execute(
        "UPDATE group_work SET state='failed',reason='sensitive command /private' WHERE sid=?", [&sid]
    ).unwrap();
    let refreshed = page(0);
    assert_eq!(refreshed["workEvents"][0]["state"],"open");
    assert_eq!(refreshed["workEvents"][0]["currentState"],"failed");
    assert!(!refreshed.to_string().contains("sensitive command"));
    assert_eq!(prior["messages"][0]["role"], "user");
    assert_eq!(prior["messages"][0]["clientSendId"], "task");
    assert_eq!(prior["messages"][0]["hasProcess"], true);
    for (client, count) in [("task",1),("another",0)] {
        let matching = work::rpc(&core,"group.work.list",&json!({"groupId":sid,"clientSendId":client})).unwrap();
        assert_eq!(matching["work"].as_array().unwrap().len(), count);
    }
    a.finish();
    b.finish();
}

#[tokio::test]
async fn v35_keeps_old_goals_current_holder_and_original_receipts_without_restoring_execution() {
    let scratch = Scratch::new();
    let goals = json!([{"tool":"read_file","path":"archive.md"}]);
    let (sid, held, pending) = {
        let core = fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        let jobs = work_call(&owner, "post", json!({"action":"publish","tasks":[{"title":"one"},{"title":"two"}]})).unwrap();
        let member = work_turn(&core, &sid, "B");
        let held = work_call(&member,"take",json!({"action":"claim","id":jobs[0]["id"]})).unwrap();
        owner.finish();
        member.finish();
        let pending = jobs[1]["id"].as_str().unwrap().to_owned();
        let c = db(&core).unwrap();
        c.execute("UPDATE group_work SET state='submitted',runner='A',execution='prior' WHERE id=?", [&pending]).unwrap();
        c.execute("UPDATE group_work SET acceptance='original' WHERE sid=?", [&sid]).unwrap();
        c.execute("INSERT INTO work_goals SELECT id,? FROM group_work WHERE sid=?", params![goals.to_string(),sid]).unwrap();
        c.execute_batch("DROP TRIGGER revoke_member_work; DROP TRIGGER revoke_workspace_work;
            DROP TABLE work_reports; DROP TABLE work_grants; PRAGMA user_version=35;").unwrap();
        (sid,held,pending)
    };
    let core = fixture::core(&scratch.0);
    let owner = work_turn(&core,&sid,"A");
    let member = work_turn(&core,&sid,"B");
    let items = work_call(&owner,"list",json!({"action":"list"})).unwrap();
    let held_id = held["id"].as_str().unwrap();
    let previous = items.as_array().unwrap().iter().find(|v|v["id"]==pending).unwrap();
    assert_eq!(previous["state"],"open");
    assert!(previous["runner"].is_null());
    for item in items.as_array().unwrap() {
        assert_eq!(item["historicalTargets"],goals);
        assert_eq!(item["acceptance"],"original");
    }
    let other = work_call(&member,"list",json!({"action":"list"})).unwrap();
    assert!(other.as_array().unwrap().iter().find(|v|v["id"]==pending).unwrap().get("historicalTargets").is_none());
    assert!(work::snapshot(&member).unwrap().is_none());
    let route = work::link(&db(&core).unwrap(),&sid,"A",held_id).unwrap();
    assert_eq!(route["runner"],"B");
    let task = ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
    assert_eq!(route["claim"],task["workEvents"][2]["seq"]);
    assert_eq!(task["workEvents"].as_array().unwrap().len(),3);
}

#[tokio::test]
async fn work_restart_projects_the_interruption_without_replaying_the_claim() {
    let scratch = Scratch::new();
    let sid = {
        let core = fixture::core(&scratch.0);
        let sid = tracked_group(&core);
        let owner = work_turn(&core, &sid, "A");
        publish_then_claim(&owner, "start", "检查进度");
        owner.finish();
        sid
    };
    let core = fixture::core(&scratch.0);
    let page = store::handle(&core,"message.query",&json!({"sessionId":sid,"pageSize":10})).await.unwrap().unwrap();
    let task = ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
    assert_eq!(page["groupWorkEvents"], task["workEvents"]);
    assert_eq!(task["workEvents"].as_array().unwrap().len(), 2);
    assert_eq!(task["workEvents"][1]["state"], "active");
    assert_eq!(task["workEvents"][1]["currentState"], "active");
    assert_eq!(task["workEvents"][1]["currentRunner"], "A");
    assert_eq!(task["publicMessages"],json!([]));
}

#[tokio::test]
async fn speech_handoff_keeps_work_running_and_orders_the_outbox() {
    let scratch = Scratch::new();
    let (core, _events) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let mut b = work_turn(&core, &sid, "B");
    let floor = Arc::new(AsyncMutex::new(()));
    a.speech = Some(Arc::new(speech::Speech::new(
        floor.clone(),
        speech::reserve(floor.clone()).await,
        0,
    )));
    let next = speech::reserve(floor.clone());
    assert!(
        work_call(
            &a,
            "bad",
            json!({"action":"claim","id":"missing","message":"bad claim"})
        )
        .is_err()
    );
    assert!(a.speech.as_ref().unwrap().foreground());
    let jobs = publish_step(&a, "p", "ship");
    let claim = json!({"action":"claim","id":jobs[0]["id"],"message":"on it"});
    let job = work_call(&a, "c", claim.clone()).unwrap();
    assert_eq!(job["messageDelivery"]["status"], "published");
    assert_eq!(work_call(&a, "c", claim).unwrap(), job);
    assert!(!a.speech.as_ref().unwrap().foreground());
    b.speech = Some(Arc::new(speech::Speech::new(floor.clone(), next.await, 0)));
    let send = |id: &str, input: Value| speech_tool(&a, id, "group_send", input);
    let first = send("1", json!({"message":"draft","audience":"group","attention":"risk"})).unwrap();
    assert_eq!(first["status"], "queued");
    assert_eq!(first, send("1", json!({"message":"draft","audience":"group","attention":"risk"})).unwrap());
    assert!(
        speech_tool(
            &b,
            "2",
            "group_send",
            json!({"action":"withdraw","id":first["id"]})
        )
        .is_err()
    );
    send(
        "2",
        json!({"action":"update","id":first["id"],"message":"updated"}),
    )
    .unwrap();
    let second = send("3", json!({"message":"obsolete"})).unwrap();
    send("4", json!({"action":"withdraw","id":second["id"]})).unwrap();
    assert!(model::control(&json!({"input":{"pass":true}}), false, &[], "A", &a).unwrap().pass);
    assert_eq!(
        speech_tool(&b, "f", "group_send", json!({"message":"foreground"})).unwrap()["status"],
        "published"
    );
    let send=json!({"message":"delivered"});
    let receipt=speech_tool(&a,"done","group_send",send.clone()).unwrap();
    assert_eq!(receipt["status"],"queued");
    assert_eq!(speech_tool(&a,"done","group_send",send).unwrap(),receipt);
    assert!(work::snapshot(&a).unwrap().is_some());
    let before = speech_tool(&b, "read", "group_read", json!({}))
        .unwrap()
        .to_string();
    assert!(before.contains("foreground") && !before.contains("submitted"));
    assert!(
        !before.contains("bad claim")
            && !before.contains("updated")
            && !before.contains("delivered")
    );
    assert_eq!(before.matches("on it").count(), 1);
    b.speech.as_ref().unwrap().handoff();
    a.speech.as_ref().unwrap().finish(&a, false).await.unwrap();
    assert!(a.speech.as_ref().unwrap().submitted().is_none());
    let after = speech_tool(&b, "again", "group_read", json!({})).unwrap();
    let rows = after["messages"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["message"], "updated");
    assert_eq!(rows[1]["message"], "delivered");
    let task = ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
    let public = task["publicMessages"].as_array().unwrap();
    let find = |s:&str| public.iter().find(|v|v["content"]==s).unwrap()["presentation"].clone();
    assert_eq!(find("updated")["edited"],true);
    let updated:String=db(&core).unwrap().query_row("SELECT e.detail FROM group_task_evidence e JOIN messages m
      ON m.session_id=e.group_id AND m.seq=CAST(e.ref AS INTEGER) WHERE e.group_id=? AND e.kind='publicMessages' AND m.content='updated'",[&sid],|r|r.get(0)).unwrap();
    assert!(serde_json::from_str::<Value>(&updated).unwrap()["attention"].is_null());
    assert!(find("delivered")["workSeq"].is_null());
    assert_eq!(find("updated")["position"],"main");
    assert_eq!(find("on it")["source"],"claim");
    assert_eq!(find("delivered")["source"],"progress");
    let safe=ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task","publicOnly":true})).unwrap();
    assert!(safe["publicMessages"].as_array().unwrap().iter().all(|m|m.as_object().unwrap().len()==3 && m.get("presentation").is_none()));

    assert_eq!(rows[0]["author"], "A");
    a.finish();
    b.finish();
}

#[tokio::test]
async fn collaboration_projection_survives_pages_failure_reopen_and_reconnect() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let (mut seqs, long)=(Vec::new(),"用户明确索要的清单".repeat(1200));
    {
        let c=db(&core).unwrap();
        for (source,audience,text) in [
            ("submit",Value::Null,"同文"),
            ("reply",json!("group"),"同文"),
            ("reply",Value::Null,"有个问题"),
            ("reply",json!("user"),&long[..]),
        ] {
            c.execute("INSERT INTO messages(id,session_id,role,content,author,visibility,created_at) VALUES(?,?,'assistant',?,'A','public',1)",
                params![new_id(),sid,text]).unwrap();
            let n=ledger::assign_inserted_seq(&c).unwrap();
            ledger::evidence(&c,&sid,Some("task"),"publicMessages",Some(&n.to_string()),
                Some(&json!({"source":source,"author":"A","audience":audience,"stepId":"step"}))).unwrap();
            seqs.push(n);
        }
    }
    for (state,expected) in [("failed","main"),("running","process"),("completed","process")] {
        db(&core).unwrap().execute("UPDATE group_tasks SET status=? WHERE group_id=?",params![state,sid]).unwrap();
        let result=store::handle(&core,"message.query",&json!({"sessionId":sid,"pageSize":1,"anchor":"tail","presentationFor":["task"]})).await.unwrap().unwrap();
        assert_eq!(result["messages"][0]["content"],long);
        assert_eq!(result["messages"][0]["presentation"]["position"],"main");
        let updates=&result["presentationUpdates"];
        assert_eq!(updates[seqs[0].to_string()]["position"],expected);
        assert_eq!(updates[seqs[1].to_string()]["position"],expected);
        assert_eq!(updates[seqs[2].to_string()]["position"],"main");
        let prior=store::handle(&core,"message.query",&json!({"sessionId":sid,"pageSize":1,"before":seqs[2]})).await.unwrap().unwrap();
        assert_eq!(prior["messages"][0]["presentation"],updates[seqs[1].to_string()]);
        let task=ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap();
        assert_eq!(task["publicMessages"].as_array().unwrap().len(),4);
        assert_eq!(task["publicMessages"][0]["content"],"同文");
        assert_eq!(task["publicMessages"][1]["content"],"同文");
    }
}

#[tokio::test]
async fn speech_cancellation_discards_waiting_messages() {
    let scratch = Scratch::new();
    let (core, _events) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let floor = Arc::new(AsyncMutex::new(()));
    let speech = Arc::new(speech::Speech::new(
        floor.clone(),
        speech::reserve(floor.clone()).await,
        0,
    ));
    a.speech = Some(speech.clone());
    speech.handoff();
    let _other = speech::reserve(floor).await;
    speech_tool(&a, "post", "group_send", json!({"message":"never publish"})).unwrap();
    a.state.active.lock().unwrap()["A"].send(true).unwrap();
    speech.finish(&a, false).await.unwrap();
    let count: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM messages WHERE content='never publish'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    a.finish();
}

#[tokio::test]
async fn speech_later_claim_does_not_interrupt_another_speaker() {
    let scratch = Scratch::new();
    let (core, _events) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let floor = Arc::new(AsyncMutex::new(()));
    let speech = Arc::new(speech::Speech::new(
        floor.clone(),
        speech::reserve(floor.clone()).await,
        0,
    ));
    a.speech = Some(speech.clone());
    let first = publish_then_claim(&a, "one", "first");
    let other = speech::reserve(floor).await;
    work_call(&a, "done", json!({"action":"complete","id":first["id"]})).unwrap();
    let jobs = publish_step(&a, "two", "second");
    let second = work_call(
        &a,
        "claim2",
        json!({"action":"claim","id":jobs[0]["id"],"message":"second note"}),
    )
    .unwrap();
    assert_eq!(second["messageDelivery"]["status"], "queued");
    assert!(
        !speech_tool(&a, "read", "group_read", json!({}))
            .unwrap()
            .to_string()
            .contains("second note")
    );
    drop(other);
    speech.finish(&a, false).await.unwrap();
    let count: i64 = db(&core)
        .unwrap()
        .query_row(
            "SELECT count(*) FROM messages WHERE content='second note'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
    a.finish();
}

#[tokio::test]
async fn unified_repair_owner_and_history_are_checked_at_the_effect_boundary() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let job = work_call(&a, "post", publish_input("private before invite")).unwrap()[0].clone();
    db(&core).unwrap().execute("UPDATE group_members SET history_after_seq=(SELECT max(seq) FROM messages WHERE session_id=?) WHERE id='B'",[&sid]).unwrap();
    db(&core)
        .unwrap()
        .execute("UPDATE sessions SET owner_member_id='B' WHERE id=?", [&sid])
        .unwrap();
    assert!(work_call(&a, "old", publish_input("old owner")).is_err());
    assert!(work_call(&a, "delete", json!({"action":"delete","id":job["id"]})).is_err());
    let hidden=work_call(&b,"list",json!({"action":"list"})).unwrap()[0].clone();
    assert_eq!(hidden["restricted"],true);
    assert!(hidden.get("title").is_none() && hidden.get("publisher").is_none());
    assert!(work_call(&b, "guess", json!({"action":"claim","id":job["id"]})).is_err());
    let closed=work_call(&b,"withdraw",json!({"action":"withdraw","id":job["id"]})).unwrap();
    assert!(!closed.to_string().contains("private before invite"));
    let record:String=db(&core).unwrap().query_row("SELECT content FROM messages WHERE session_id=? AND visibility='work-event' ORDER BY seq DESC LIMIT 1",[&sid],|r|r.get(0)).unwrap();
    let record:Value=serde_json::from_str(&record).unwrap();
    assert_eq!(record["title"],"早期任务");
    assert_eq!(record["state"],"withdrawn");
    assert!(record["runner"].is_null());
    assert_eq!(closed,work_call(&b,"withdraw",json!({"action":"withdraw","id":job["id"]})).unwrap());
    let new_job = work_call(&b, "new", publish_input("after")).unwrap();
    assert_eq!(
        work_call(&b, "listed", json!({"action":"list"})).unwrap(),
        new_job
    );
    db(&core)
        .unwrap()
        .execute(
            "UPDATE sessions SET owner_member_id=NULL WHERE id=?",
            [&sid],
        )
        .unwrap();
    assert_eq!(
        work_call(&b, "missing", publish_input("missing"))
            .unwrap_err()
            .message,
        "owner_required"
    );
    a.finish();
    b.finish();
    let p = json!({"groupId":sid,"text":"blocked","clientSendId":"block","freeTrial":"H"});
    assert!(
        group::handle(&core, "group.send", &p)
            .await
            .unwrap_err()
            .message
            .contains("owner_required")
    );
    assert!(group::handle(&core, "group.step.retry", &p).await.is_err());
    assert_eq!(
        ledger::status(&db(&core).unwrap(), &sid, "block").unwrap()["status"],
        "unknown"
    );
}

#[tokio::test]
async fn legacy_owner_repair_keeps_group_members_and_receipt_across_reopen() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    // This historical state cannot be written by a current group.create request.
    db(&core).unwrap().execute(
        "UPDATE sessions SET owner_member_id=NULL,title='旧群' WHERE id=?",
        [&sid],
    ).unwrap();
    let before = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    let old = &before["groups"][0];
    assert_eq!(old["ownerRequired"], true);
    let invalid = json!({"groupId":sid, "ownerMemberId":"missing"});
    assert!(store::handle(&core, "group.update", &invalid).await.unwrap().is_err());
    let repair = json!({"groupId":sid, "ownerMemberId":"B"});
    let result = store::handle(&core, "group.update", &repair).await.unwrap().unwrap();
    assert_eq!(result["group"]["ownerRequired"], false);
    drop(core);
    let core = fixture::core(&scratch.0);
    let after = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    assert_eq!(after["groups"].as_array().unwrap().len(), 1);
    let saved = &after["groups"][0];
    assert_eq!(saved["id"], sid);
    assert_eq!(saved["title"], "旧群");
    assert_eq!(saved["ownerMemberId"], "B");
    assert_eq!(saved["members"], old["members"]);
    let receipt = ledger::status(&db(&core).unwrap(), &sid, "task").unwrap();
    assert_eq!(receipt["userSeq"], 1);
}

#[tokio::test]
async fn root_title_provenance_and_member_effort() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let mut cfg: Value = serde_json::from_slice(&fs::read(&core.config).unwrap()).unwrap();
    cfg["providers"]["P"]["models"][0]["supported_reasoning_levels"] =
        json!([{"effort":"low"},{"effort":"medium"},{"effort":"high"}]);
    fs::write(&core.config, cfg.to_string()).unwrap();
    macro_rules! call {
        ($m:expr,$p:expr) => {
            store::handle(&core, $m, &$p).await.unwrap().unwrap()
        };
    }
    let list = call!("template.list", json!({}));
    assert_eq!(list["templates"][0]["effectiveEffort"], "medium");
    let root = call!("group.create", json!({"owner":{"templateName":"general"}}));
    let id = root["group"]["id"].as_str().unwrap();
    let member = &root["group"]["ownerMemberId"];
    for (overrides, expected) in [
        (json!({"thinkingEffort":""}), ""),
        (json!({"thinkingEffort":"high"}), "high"),
        (json!({}), "medium"),
    ] {
        call!(
            "group.member.update",
            json!({"groupId":id,"memberId":member,"overrides":overrides})
        );
        let list = call!("group.list", json!({}));
        assert_eq!(
            list["groups"][0]["members"][0]["effective"]["thinkingEffort"],
            expected
        );
    }
    for input in ["   ", "第一行\n第二行", "另一条"] {
        ledger::accept(
            &core,
            id,
            Some(input),
            &[],
            false,
            None,
            ledger::Target::Group,
        )
        .unwrap();
    }
    assert_eq!(
        call!("group.list", json!({}))["groups"][0]["title"],
        "第一行"
    );
    let manual = call!("group.create", json!({"owner":{"templateName":"general"}}));
    let mid = manual["group"]["id"].as_str().unwrap();
    call!("session.rename", json!({"sessionId":mid,"title":"新组"}));
    ledger::accept(
        &core,
        mid,
        Some("手动优先"),
        &[],
        false,
        None,
        ledger::Target::Group,
    )
    .unwrap();
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row("SELECT title FROM sessions WHERE id=?", [mid], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "新组"
    );
}

#[tokio::test]
async fn atomic_root_creation_replay_and_rounds() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let p = json!({"owner":{"templateName":"general","name":"甲"},"members":[
        {"templateName":"general","name":"乙","overrides":{"thinkingEffort":""}},
        {"templateName":"general","name":"丙"}],"clientRequestId":"one","commonNotes":"公告"});
    macro_rules! call {
        ($m:expr,$p:expr) => {
            store::handle(&core, $m, &$p).await.unwrap()
        };
    }
    for (field, value) in [("name", "甲"), ("templateName", "missing")] {
        let mut bad = p.clone();
        bad["members"][1][field] = json!(value);
        assert!(
            call!("group.create", bad)
                .unwrap_err()
                .message
                .contains("members[1]")
        );
    }
    let mut bad = p.clone();
    bad.as_object_mut().unwrap().remove("clientRequestId");
    assert!(call!("group.create", bad).is_err());
    assert_eq!(call!("group.list", json!({})).unwrap()["groups"], json!([]));
    assert_eq!(call!("group.create.status",p).unwrap(),json!({"found":false}));
    assert_eq!(call!("group.list",json!({})).unwrap()["groups"],json!([]));
    let (a, b) = tokio::join!(
        store::handle(&core, "group.create", &p),
        store::handle(&core, "group.create", &p)
    );
    let made = a.unwrap().unwrap();
    let ids = &made["initialMemberIds"];
    let group = &made["group"];
    assert_eq!(ids.as_array().unwrap().len(), 3);
    assert_eq!(group["ownerMemberId"], ids[0]);
    assert_eq!(group["title"], "甲、乙、丙");
    assert_eq!(group["members"][1]["overrides"]["thinkingEffort"], "");
    assert_eq!(b.unwrap().unwrap()["initialMemberIds"], *ids);
    let id = &group["id"];
    assert_eq!(call!("group.create.status",p).unwrap()["group"]["id"],*id);
    let mut changed = p.clone();
    changed["title"] = json!("冲突");
    assert!(call!("group.create", changed).is_err());
    changed["_createScope"] = json!("mobile/another");
    assert_ne!(call!("group.create", changed).unwrap()["group"]["id"], *id);
    for value in [json!(0), json!(101), json!(2.5)] {
        assert!(call!("group.update", json!({"groupId":id,"maxRounds":value})).is_err());
    }
    for value in [json!(1), json!(50), json!(51), json!(100), Value::Null] {
        call!("group.update", json!({"groupId":id,"maxRounds":value})).unwrap();
        let list = call!("group.list", json!({})).unwrap();
        let row = list["groups"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| &g["id"] == id)
            .unwrap();
        assert_eq!(row["maxRounds"], value);
    }
    call!("session.rename", json!({"sessionId":id,"title":"新组"})).unwrap();
    drop(core);
    let core = fixture::core(&scratch.0);
    let replay = store::handle(&core, "group.create", &p)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(replay["initialMemberIds"], *ids);
    assert_eq!(replay["group"]["title"], "新组");
    store::handle(&core, "group.delete", &json!({"groupId":id}))
        .await
        .unwrap()
        .unwrap();
    assert!(
        store::handle(&core, "group.create", &p)
            .await
            .unwrap()
            .unwrap_err()
            .message
            .contains("group_deleted")
    );
}

#[tokio::test]
async fn unified_create_transfer_and_reinvite_are_atomic() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    for bad in [
        json!({}),
        json!({"owner":{"name":"a","templateName":"missing"}}),
    ] {
        assert!(
            store::handle(&core, "group.create", &bad)
                .await
                .unwrap()
                .is_err()
        );
    }
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let created = store::handle(&core, "session.create", &json!({}))
        .await
        .unwrap()
        .unwrap();
    let group = &created["session"];
    let sid = group["id"].as_str().unwrap();
    let a = group["ownerMemberId"].as_str().unwrap();
    assert_eq!(group["kind"], "group");
    assert_eq!(group["members"][0]["id"], a);
    let invite = json!({"groupId":sid,"name":"B","templateName":"general"});
    let b = store::handle(&core, "group.member.add", &invite)
        .await
        .unwrap()
        .unwrap()["member"]["id"]
        .clone();
    let transfer = json!({"groupId":sid,"ownerMemberId":b});
    let remove = json!({"groupId":sid,"memberId":a});
    let sending = slot(sid).enter().unwrap();
    assert!(
        store::handle(&core, "group.update", &transfer)
            .await
            .unwrap()
            .is_err()
    );
    assert!(
        store::handle(&core, "group.member.remove", &remove)
            .await
            .unwrap()
            .is_err()
    );
    drop(sending);
    for bad in [Value::Null, json!("foreign")] {
        assert!(
            store::handle(
                &core,
                "group.update",
                &json!({"groupId":sid,"ownerMemberId":bad})
            )
            .await
            .unwrap()
            .is_err()
        );
    }
    assert!(
        single(&core, &json!({"sessionId":sid,"text":"blocked"}))
            .await
            .is_err()
    );
    store::handle(&core, "group.update", &transfer)
        .await
        .unwrap()
        .unwrap();
    store::handle(&core, "group.member.remove", &remove)
        .await
        .unwrap()
        .unwrap();
    let seq = ledger::accept(
        &core,
        sid,
        Some("private history"),
        &[],
        false,
        None,
        ledger::Target::Group,
    )
    .unwrap()
    .unwrap();
    let add = json!({"groupId":sid,"name":"general","templateName":"general"});
    let m = store::handle(&core, "group.member.add", &add)
        .await
        .unwrap()
        .unwrap()["member"]
        .clone();
    assert_ne!(m["id"], a);
    assert_eq!(m["historyAfterSeq"], seq);
    ledger::accept(
        &core,
        sid,
        Some("visible"),
        &[],
        false,
        None,
        ledger::Target::Group,
    )
    .unwrap();
    let t = work_turn(&core, sid, m["id"].as_str().unwrap());
    let rows = model::history(&t, &db(&core).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["content"], "visible");
    t.finish();
}

#[tokio::test]
async fn child_auto_names_reserve_creator_and_manual_names() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    db(&core).unwrap().execute("UPDATE group_members SET name='general' WHERE id='A'",[]).unwrap();
    for owner in ["external","internal"] {
        let mut p=json!({"parentGroupId":sid,"sourceMemberId":"A","ownerKind":owner,"clientRequestId":owner,
            "title":"review","members":[{"templateName":"general","name":" "},{"templateName":"general","name":"general2"},{"templateName":"general"}]});
        let (first,again)=tokio::join!(store::handle(&core,"group.child.create",&p),store::handle(&core,"group.child.create",&p));
        let g=first.unwrap().unwrap()["group"].clone();
        assert_eq!(again.unwrap().unwrap()["group"]["id"],g["id"]);
        assert_eq!(g["ownerKind"],owner);
        let names:Vec<_>=g["members"].as_array().unwrap().iter().map(|m|m["name"].as_str().unwrap()).collect();
        assert!(["general2","general3","general4"].iter().all(|n|names.contains(n)));
        p["members"][0]["name"]=json!("general");
        p["clientRequestId"]=json!(format!("bad-{owner}"));
        assert!(store::handle(&core,"group.child.create",&p).await.unwrap().is_err());
    }
}

#[tokio::test]
async fn cross_group_hierarchy_and_authority() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let a = tracked_group(&core);
    macro_rules! call {
        ($m:expr,$p:expr) => {
            store::handle(&core, $m, &$p).await.expect("registered RPC")
        };
    }
    let p = json!({"parentGroupId":a,"sourceMemberId":"A","clientRequestId":"one","ownerKind":"external","title":"review","members":[{"name":"B","templateName":"general"},{"name":"C","templateName":"general"}]});
    let mut bad = p.clone();
    bad["members"][1]["name"] = json!("B");
    assert!(call!("group.child.create", bad).is_err());
    let g = call!("group.child.create", p).unwrap()["group"].clone();
    let b = &g["id"];
    assert_eq!(g["members"].as_array().unwrap().len(), 2);
    assert_eq!(g["ownerKind"], "external");
    assert_ne!(g["ownerMemberId"], "A");
    assert_eq!(call!("group.child.create", p).unwrap()["group"]["id"], *b);
    bad = p.clone();
    bad["title"] = json!("changed");
    assert!(call!("group.child.create", bad).is_err());
    assert!(
        call!(
            "group.parent.set",
            json!({"groupId":a,"parentGroupId":b,"expectedParentGroupId":null})
        )
        .is_err()
    );
    assert!(call!("group.delete", json!({"groupId":a})).is_err());
    assert!(
        call!(
            "group.participant.revoke",
            json!({"groupId":b,"participantId":g["ownerMemberId"]})
        )
        .is_err()
    );
    assert!(
        call!(
            "group.update",
            json!({"groupId":b,"ownerMemberId":g["members"][0]["id"]})
        )
        .is_err()
    );
    for extra in [
        json!({"sourceMemberId":"A"}),
        json!({"participantId":g["ownerMemberId"]}),
        json!({"recipientIds":["A"]}),
        json!({}),
    ] {
        let mut args = json!({"groupId":b,"text":"forged","clientSendId":"fake"});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(group::handle(&core, "group.send", &args).await.is_err());
    }
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM messages WHERE session_id=?",
                [b.as_str().unwrap()],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    let query = json!({"sourceGroupId":a,"sourceClientSendId":"unrelated"});
    assert_eq!(
        call!("group.delegation.get", query).unwrap()["requests"],
        json!([])
    );
    call!("group.owner.transfer",json!({"groupId":b,"participantId":g["members"][0]["id"],"expectedOwnerMemberId":g["ownerMemberId"]})).unwrap();
    call!(
        "group.participant.revoke",
        json!({"groupId":b,"participantId":g["ownerMemberId"]})
    )
    .unwrap();
    assert!(call!("group.child.create", p).is_err());
    call!("group.delete", json!({"groupId":b})).unwrap();
    let log = call!(
        "group.delegation.get",
        json!({"sourceGroupId":a,"clientRequestId":"one"})
    )
    .unwrap();
    assert_eq!(log["requests"][0]["status"], "unavailable");
    assert!(
        log["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["decision"] == "denied")
    );
}

#[tokio::test]
async fn group_send_binds_all_video_drafts_atomically_and_replays_in_order() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let ids: Vec<_> = (0..5).map(|_| format!("vid_{}", new_id())).collect();
    {
        let c = db(&core).unwrap();
        for id in &ids {
            c.execute(
                "INSERT INTO videos(id,scope,draft_group,sha,media,timeline,created_at)
                 VALUES(?,'local',?,?,x'01','{}',0)",
                params![id, sid, id],
            ).unwrap();
        }
    }
    let p = json!({"groupId":sid,"videoIds":ids,"clientSendId":"videos"});
    let mut invalid = p.clone();
    invalid["videoIds"][4] = json!(ids[0]);
    let error = group::handle(&core, "group.send", &invalid).await.unwrap_err();
    assert!(error.message.contains("视频草稿"));
    let bound = || db(&core).unwrap().query_row(
        "SELECT count(*) FROM videos WHERE session_id=?", [&sid], |r| r.get::<_,i64>(0)
    ).unwrap();
    assert_eq!(bound(), 0);
    // This fixture has no execution host. Only the transaction and replay are under test.
    let first = group::handle(&core, "group.send", &p).await;
    assert_eq!(bound(), 5, "{first:?}");
    let replay = group::handle(&core, "group.send", &p).await.unwrap();
    let page = store::handle(&core, "message.query", &json!({"sessionId":sid,"pageSize":10}))
        .await.unwrap().unwrap();
    let messages: Vec<_> = page["messages"].as_array().unwrap().iter()
        .filter(|m| m["videoIds"].is_array()).collect();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["seq"], replay["triggerSeq"]);
    assert_eq!(messages[0]["videoIds"], json!(ids));
    forget(&sid);
}

#[tokio::test]
async fn delegation_history_and_ancestry_use_real_records() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let legacy_deadline = 1;
    {
        let c = db(&core).unwrap();
        let insert = |id: usize, src: &str, source_send: &str, dest: &str, dest_send: &str, end: i64| {
            c.execute(
                "INSERT INTO delegations(id,source,member,source_send,client_key,fingerprint,operation,
                 target,participant,target_send,trigger_seq,deadline,status,created)
                 VALUES(?1,?2,'A',?3,?1,'fp','send',?4,'visitor',?5,1,?6,'running',1)",
                params![format!("d-{id}"), src, source_send, dest, dest_send, end],
            ).unwrap();
        };
        for n in 1..=10 {
            let dest = if n == 1 { sid.clone() } else { format!("ancestor-{}", n-1) };
            insert(n, &format!("ancestor-{n}"), "task", &dest, "task", legacy_deadline);
        }
        cross::check_ancestry(&c, &t, "fresh").unwrap();
        assert_eq!(cross::check_ancestry(&c, &t, "ancestor-10").unwrap_err().message, "delegation_cycle");
        insert(11, "ancestor-2", "task", "ancestor-10", "task", legacy_deadline);
        assert_eq!(cross::check_ancestry(&c, &t, "fresh").unwrap_err().message, "delegation_cycle");
        for n in 12..=61 {
            insert(n, &sid, "task", "other", &format!("send-{n}"), legacy_deadline);
        }
    }
    let list = store::handle(&core, "group.list", &json!({})).await.unwrap().unwrap();
    let history = list["groups"][0]["delegations"].as_array().unwrap();
    assert_eq!(history.len(), 51);
    assert_eq!(history[0]["requestId"], "d-61");
    assert_eq!(history[50]["requestId"], "d-1");
    t.finish();
}

#[tokio::test(start_paused=true)]
async fn cross_group_projection_and_decision() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let members: Vec<_> = (1..=17).map(|n| json!({"name":format!("B{n}")})).collect();
    let call = json!({"name":"group_create_child","id":"call","input":{"clientRequestId":"one","title":"Review","ownerKind":"external","members":members}});
    assert!(cross::tool(&a, &call).await.is_err());
    let src = publish_then_claim(&a, "take", "delegate");
    a.work_execution = work::snapshot(&a).unwrap();
    let result = cross::tool(&a, &call).await.unwrap();
    let g = parse(result["content"].as_str().map(str::to_owned));
    assert_eq!(g["members"].as_array().unwrap().len(), members.len());
    let target = g["groupId"].as_str().unwrap();
    let text = "审阅资料".repeat(3000);
    let p = json!({"groupId":target,"clientRequestId":"q","tasks":[{"title":"inspect"}],"text":text,"recipientIds":[g["members"][0]["id"]]});
    let mut blank = p.clone();
    blank["text"] = json!("  ");
    assert!(cross::prepare(&db(&core).unwrap(), &a, &blank).is_err());
    let (d, replay) = cross::prepare(&db(&core).unwrap(), &a, &p).unwrap();
    assert!(!replay);
    let r = Receipt {
        client: d["clientSendId"].as_str().unwrap().into(),
        fingerprint: "message".into(),
        kind: "group".into(),
    };
    ledger::accept(
        &core,
        target,
        Some(&text),
        &[],
        false,
        Some(&r),
        ledger::Target::External(Some(&a), &d),
    )
    .unwrap();
    let projected = model::projection::history_at(&db(&core).unwrap(), target, g["members"][0]["id"].as_str(), None).unwrap();
    assert_eq!(projected.len(), 1);
    assert_eq!(projected[0]["content"], format!("外部参与者 {} 说：{}", d["name"].as_str().unwrap(), text));
    let history = store::handle(&core, "message.query", &json!({"sessionId":target,"pageSize":10})).await.unwrap().unwrap();
    assert_eq!(history["messages"][0]["content"],text);
    assert_eq!(history["messages"][0]["author"], d["participantId"]);
    assert_eq!(history["groupWorkEvents"][0]["actor"],d["participantId"]);
    let read = json!({"name":"group_external_read","id":"read","input":{"groupId":target,"requestId":d["requestId"]}});
    {
        let c = db(&core).unwrap();
        assert!(cross::prepare(&c, &a, &p).unwrap().1);
        assert!(c.query_row(
            "SELECT deadline IS NULL FROM delegations WHERE target_send=?",
            [&r.client], |row| row.get::<_, bool>(0),
        ).unwrap());
        c.execute("UPDATE delegations SET created=? WHERE target_send=?",
            params![now_ms() - 300_000, r.client]).unwrap();
        let mut changed = p.clone();
        changed["text"] = json!("conflict");
        assert!(cross::prepare(&c, &a, &changed).is_err());
        c.execute(
            "UPDATE group_tasks SET status='running' WHERE group_id=?",
            [target],
        )
        .unwrap();
        c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility) VALUES('sec',777,?1,'assistant','private',1,'private-to-author'),('pub',778,?1,'assistant','unrelated',1,'public')",[target]).unwrap();
        ledger::evidence(
            &c,
            target,
            Some(&r.client),
            "publicMessages",
            Some("777"),
            None,
        )
        .unwrap();
    }
    assert!(work_call(&a, "tooearly", json!({"action":"submit","id":src["id"]})).is_err());
    let content = cross::tool(&a, &read).await.unwrap()["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!content.contains("private") && !content.contains("unrelated"));
    let mut watch=read.clone();
    watch["input"]["waitMs"]=json!(60_000);
    let start=tokio::time::Instant::now();
    let (new_data,_)=tokio::join!(cross::tool(&a,&watch),async {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        let c=db(&core).unwrap();
        c.execute("INSERT INTO messages(id,seq,session_id,role,content,created_at,visibility) VALUES('visible-progress',779,?1,'assistant','only-progress',2,'public')",[target]).unwrap();
        ledger::evidence(&c,target,Some(&r.client),"publicMessages",Some("779"),None).unwrap();
    });
    assert_eq!(start.elapsed().as_secs(),20);
    assert!(new_data.unwrap()["content"].as_str().unwrap().contains("only-progress"));
    let job = serde_json::from_str::<Value>(&content).unwrap()["work"][0].clone();
    let mut b = work_turn(&core, target, g["members"][0]["id"].as_str().unwrap());
    b.lease["requestId"] = d["requestId"].clone();
    b.lease["clientSendId"] = d["clientSendId"].clone();
    let held=work_call(&b, "claim", json!({"action":"claim","id":job["id"]})).unwrap();
    assert!(!participation::pending(&db(&core).unwrap(),&sid,"A").unwrap());
    let mut decision=json!({"action":"complete","groupId":target,"id":job["id"],"requestId":d["requestId"],"updatedAt":job["updatedAt"]});
    assert!(cross::decide(&a, &decision).is_err());
    let answered=ledger::assistant(&b,&Reply{text:"target result".into(),..Default::default()},false,&[]).unwrap();
    assert!(participation::pending(&db(&core).unwrap(),&sid,"A").unwrap());
    let result:Value=serde_json::from_str(cross::tool(&a,&read).await.unwrap()["content"].as_str().unwrap()).unwrap();
    assert_eq!(result["work"][0]["reports"][0]["seq"],answered["seq"]);
    {
        let c=db(&core).unwrap();
        let owner=store::cross::owner(&c,target).unwrap().unwrap();
        let original=d["requestId"].as_str().unwrap();
        let tx=c.unchecked_transaction().unwrap();
        tx.execute("UPDATE work_grants SET scope='later' WHERE scope=? AND work=?",params![original,job["id"].as_str()]).unwrap();
        let first=work::external_list(&tx,target,&owner,Some(original)).unwrap();
        assert_eq!(first[0]["id"],job["id"]);
        assert!(first[0].get("reports").is_none());
        assert_eq!(work::external_list(&tx,target,&owner,Some("later")).unwrap()[0]["reports"][0]["seq"],answered["seq"]);
        assert_eq!(work::external_list(&tx,target,&owner,None).unwrap()[0]["reports"][0]["seq"],answered["seq"]);
        tx.rollback().unwrap();
    }
    decision["updatedAt"]=held["updatedAt"].clone();
    assert!(cross::decide(&a,&decision).is_err());
    decision["updatedAt"]=result["work"][0]["updatedAt"].clone();
    cross::decide(&a, &decision).unwrap();
    assert!(!participation::pending(&db(&core).unwrap(),&sid,"A").unwrap());
    {
        let c = db(&core).unwrap();
        cross::live(&c, &b).unwrap();
        assert!(cross::check_ancestry(&c, &b, &sid).is_err());
        cross::check_ancestry(&c, &b, "other").unwrap();
        c.execute(
            "UPDATE external_participants SET revoked=? WHERE target=?",
            params![now_ms(), target],
        )
        .unwrap();
        assert!(cross::live(&c, &b).is_err());
        assert!(cross::prepare(&c, &a, &p).is_err());
        c.execute(
            "UPDATE external_participants SET revoked=NULL WHERE target=?",
            [target],
        )
        .unwrap();
        c.execute("UPDATE group_work SET state='failed' WHERE sid=?", [&sid])
            .unwrap();
        assert!(cross::live(&c, &b).is_err());
    }
    assert!(cross::decide(&a, &decision).is_err());
    b.finish();
    a.finish();
}

#[tokio::test]
async fn cross_group_tree_conflicts_and_reinvitation() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let a = tracked_group(&core);
    macro_rules! call {
        ($m:expr,$p:expr) => {
            store::handle(&core, $m, &$p).await.unwrap()
        };
    }
    let group = json!({"owner":{"name":"D","templateName":"general"}});
    let b = call!("group.create", group).unwrap()["group"]["id"].clone();
    let c = call!("group.create", group).unwrap()["group"]["id"].clone();
    let m1 = json!({"groupId":b,"parentGroupId":c,"expectedParentGroupId":null});
    let m2 = json!({"groupId":c,"parentGroupId":b,"expectedParentGroupId":null});
    let (left, right) = tokio::join!(
        store::handle(&core, "group.parent.set", &m1),
        store::handle(&core, "group.parent.set", &m2)
    );
    assert_ne!(left.unwrap().is_ok(), right.unwrap().is_ok());
    let (top, leaf) = if call!("group.list", json!({})).unwrap()["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["id"] == b && g["parentGroupId"] == c)
    {
        (c, b)
    } else {
        (b, c)
    };
    call!(
        "group.parent.set",
        json!({"groupId":top,"parentGroupId":a,"expectedParentGroupId":null})
    )
    .unwrap();
    assert!(
        call!(
            "group.parent.set",
            json!({"groupId":a,"parentGroupId":leaf,"expectedParentGroupId":null})
        )
        .is_err()
    );
    assert!(
        call!(
            "group.parent.set",
            json!({"groupId":top,"parentGroupId":null,"expectedParentGroupId":null})
        )
        .is_err()
    );
    call!(
        "group.parent.set",
        json!({"groupId":top,"parentGroupId":null,"expectedParentGroupId":a})
    )
    .unwrap();
    let grant = json!({"sourceGroupId":a,"sourceMemberId":"B","groupId":leaf,"read":true});
    let old = call!("group.participant.grant", grant).unwrap();
    call!("group.member.remove", json!({"groupId":a,"memberId":"B"})).unwrap();
    let new = call!(
        "group.member.add",
        json!({"groupId":a,"name":"B","templateName":"general"})
    )
    .unwrap();
    assert!(call!("group.participant.grant", grant).is_err());
    let mut invite = grant.clone();
    invite["sourceMemberId"] = new["member"]["id"].clone();
    assert_ne!(
        old["participantId"],
        call!("group.participant.grant", invite).unwrap()["participantId"]
    );
}

#[tokio::test(start_paused=true)]
async fn cross_group_read_window_replay_and_restart() {
    use std::time::Duration;
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let target = store::handle(
        &core,
        "group.create",
        &json!({"owner":{"name":"reviewer","templateName":"general"}}),
    )
    .await
    .unwrap()
    .unwrap()["group"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut a = work_turn(&core, &sid, "A");
    let held=publish_then_claim(&a, "job", "text");
    a.work_execution = work::snapshot(&a).unwrap();
    db(&core).unwrap().execute("INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES('earlier',?,1,'user','before invite',1)",[&target]).unwrap();
    let grant = json!({"sourceGroupId":sid,"groupId":target,"sourceMemberId":"A","read":true});
    let visitor = store::handle(&core, "group.participant.grant", &grant)
        .await
        .unwrap()
        .unwrap();
    let payload = json!({"groupId":target,"text":"hello","clientRequestId":"test"});
    assert!(cross::prepare(&db(&core).unwrap(), &a, &payload).is_err());
    db(&core).unwrap().execute("INSERT INTO messages(id,session_id,seq,role,content,created_at,attachments,thinking_json) VALUES('second',?1,2,'assistant','visible',2,'hidden.png','secret'),('third',?1,3,'assistant','next',3,NULL,NULL)",[&target]).unwrap();
    let mut read = json!({"name":"group_external_read","id":"check","input":{"groupId":target,"afterSeq":0,"limit":1}});
    let first = cross::tool(&a, &read).await.unwrap();
    let token:String=db(&core).unwrap().query_row("SELECT token FROM tool_deliveries WHERE sid=? AND call_id='check'",[&sid],|r|r.get(0)).unwrap();
    let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
    cfg.names.push("group_external_read".into());
    let continuation_call=json!({"name":"read_tool_result","id":"resume","input":{"reference":token,"offset":0,"limit":64}});
    assert!(continuation::read(&a,&cfg,&continuation_call).is_ok());
    let mut watch=read.clone();
    watch["input"]["waitMs"]=json!(u64::MAX);
    assert!(cross::tool(&a,&watch).await.is_err());
    watch["input"]["afterSeq"]=json!(3);
    watch["input"]["waitMs"]=json!(60000);
    let start=tokio::time::Instant::now();
    let (late,_)=tokio::join!(cross::tool(&a,&watch), async{
        tokio::time::sleep(Duration::from_secs(20)).await;
        db(&core).unwrap().execute("INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES('late',?,4,'assistant','advanced',4)",[&target]).unwrap();
    });
    assert!(late.unwrap()["content"].as_str().unwrap().contains("advanced"));
    assert!(start.elapsed()>=Duration::from_secs(20) && start.elapsed()<Duration::from_secs(21));
    let raw = first["content"].as_str().unwrap();
    for hidden in ["before invite", "hidden.png", "secret", "next"] {
        assert!(!raw.contains(hidden));
    }
    assert_eq!(serde_json::from_str::<Value>(raw).unwrap()["afterSeq"], 2);
    read["input"]["afterSeq"] = json!(2);
    assert!(
        cross::tool(&a, &read).await.unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("next")
    );
    store::handle(&core, "group.participant.revoke", &visitor)
        .await
        .unwrap()
        .unwrap();
    assert!(cross::tool(&a, &read).await.is_err());
    assert!(continuation::read(&a,&cfg,&continuation_call).is_err());
    let mut grant = grant;
    grant["send"] = json!(true);
    store::handle(&core, "group.participant.grant", &grant)
        .await
        .unwrap()
        .unwrap();
    let (d, _) = cross::prepare(&db(&core).unwrap(), &a, &payload).unwrap();
    let r = Receipt {
        client: d["clientSendId"].as_str().unwrap().into(),
        fingerprint: "sample".into(),
        kind: "group".into(),
    };
    ledger::accept(
        &core,
        &target,
        Some("hello"),
        &[],
        false,
        Some(&r),
        ledger::Target::External(Some(&a), &d),
    )
    .unwrap();
    a.finish();
    drop(a);
    drop(core);
    let core = fixture::core(&scratch.0);
    let mut a = work_turn(&core, &sid, "A");
    let route=work::link(&db(&core).unwrap(),&sid,"A",held["id"].as_str().unwrap()).unwrap();
    a.lease["stepId"]=json!("restart");
    work::resume(&a,&route).unwrap();
    a.work_execution = work::snapshot(&a).unwrap();
    let receipt = group::incoming(&a, &payload).await.unwrap();
    assert_eq!(receipt["requestId"], d["requestId"]);
    assert_eq!(receipt["status"], "interrupted");
    assert_eq!(
        db(&core)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM messages WHERE session_id=? AND content='hello'",
                [target],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    a.finish();
}

#[tokio::test]
async fn usage_interleaving_and_scope() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let b = work_turn(&core, &sid, "B");
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let start = |t: &Turn, k| usage::Record::begin(t, &cfg, k, &json!({}), None).unwrap();
    let mut first = start(&a, "main");
    let mut aux = start(&a, "l2");
    let mut second = start(&b, "tool");
    let mut query = json!({"sessionId":sid,"memberId":"A","clientSendId":"task","limit":1});
    let mut page = usage::list(&core, &query).unwrap();
    assert_eq!(page["attempts"][0]["attemptId"], first.id);
    assert!(page["nextCursor"].is_number());
    query["cursor"] = page["nextCursor"].clone();
    let raw =
        json!({"prompt_tokens":23,"prompt_tokens_details":{"cached_tokens":7},"extra":"private"});
    second.uploaded(&b, "hash".into(), 40);
    second.finish(&b, "completed", &raw);
    aux.finish(&a, "rejected", &Value::Null);
    first.uploaded(&a, "hash".into(), 55);
    first.finish(&a, "cancelled", &raw);
    first.finish(&a, "completed", &raw);
    page = usage::list(&core, &query).unwrap();
    assert_eq!(page["attempts"][0]["status"], "rejected");
    assert_eq!(page["attempts"][0]["uploaded"], false);
    assert!(page["nextCursor"].is_null());
    query["cursor"] = json!(0);
    query["attemptId"] = json!(first.id);
    page = usage::list(&core, &query).unwrap();
    assert_eq!(page["attempts"][0]["status"], "cancelled");
    assert!(page["attempts"][0]["actualInputTokens"].is_null());
    assert!(!page.to_string().contains("private"));
    query["memberId"] = json!("B");
    assert_eq!(usage::list(&core, &query).unwrap()["reason"], "no_records");
    query["attemptId"] = json!(second.id);
    assert_eq!(
        usage::list(&core, &query).unwrap()["attempts"][0]["actualInputTokens"],
        23
    );
    query["sessionId"] = json!("outside");
    assert!(usage::list(&core, &query).is_err());
    db(&core).unwrap().execute_batch("CREATE TRIGGER deny_usage BEFORE INSERT ON gateway_attempts BEGIN SELECT RAISE(ABORT,'fail_usage_insert'); END;").unwrap();
    assert!(usage::Record::begin(&a, &cfg, "main", &json!({}), None).is_err());
    a.finish();
    b.finish();
}

#[tokio::test]
async fn usage_verified_tool_only_and_late_reply() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let t = work_turn(&core, &sid, "A");
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    cfg.template["provider"] = json!("field");
    cfg.provider["base_url"] = json!("http://127.0.0.1:3425/");
    cfg.model = "deepseek/deepseek-flash".into();
    cfg.window = 2400;
    let m = [
        json!({"role":"user","content":"a"}),
        json!({"role":"user","content":[{"type":"tool_result","content":"ok"}]}),
    ];
    let calc = |turn: &Turn,
                config: &model::Config,
                len: usize,
                purpose: &str,
                retry: bool,
                images: i64,
                tool: &str| {
        let mut b = json!({"inputTokens":if len==1{1800}else{2100},"reservedOutputTokens":300,"imageCount":images});
        usage::forecast::prepare(
            turn,
            config,
            "sys",
            &m[..len],
            &json!([tool]),
            &mut b,
            purpose,
            retry,
        );
        b
    };
    let before = calc(&t, &cfg, 1, "main", false, 0, "read");
    let mut old = usage::Record::begin(&t, &cfg, "main", &before, None).unwrap();
    old.uploaded(&t, "one".into(), 20);
    let mut next = usage::Record::begin(&t, &cfg, "main", &before, None).unwrap();
    next.uploaded(&t, "two".into(), 21);
    t.state
        .latest
        .lock()
        .unwrap()
        .insert("A".into(), json!({"attemptId":next.id,"breakdown":{}}));
    let raw =
        json!({"input_tokens":2000,"cache_read_input_tokens":200,"cache_creation_input_tokens":0});
    // A familiar name and URL cannot prove disjoint counters.
    next.finish(&t, "completed", &raw);
    assert_eq!(next.data["reason"], "unverified_split");
    assert!(next.data["actualInputTokens"].is_null());
    assert_eq!(next.data["counts"], raw);
    assert_eq!(
        calc(&t, &cfg, 2, "tool", false, 0, "read")["decision"],
        "unconfirmed_previous"
    );
    let mut next = usage::Record::begin(&t, &cfg, "main", &before, None).unwrap();
    next.uploaded(&t, "three".into(), 22);
    t.state
        .latest
        .lock()
        .unwrap()
        .insert("A".into(), json!({"attemptId":next.id,"breakdown":{}}));
    let mut total = raw.clone();
    total["prompt_tokens"] = json!(2200);
    next.finish(&t, "completed", &total);
    old.finish(&t, "completed", &json!({"prompt_tokens":99}));
    assert_eq!(
        t.state.latest.lock().unwrap()["A"]["breakdown"]["actualInputTokens"],
        2200
    );
    let tool = calc(&t, &cfg, 2, "tool", false, 0, "read");
    assert_eq!(tool["shadow"]["inputTokens"], 2500);
    assert_eq!(tool["shadow"]["fits"], false);
    assert_eq!(tool["inputTokens"], 2100);
    assert_eq!(tool["fits"], true);
    assert_eq!(tool["decision"], "unverified_upstream");
    let mut renamed = cfg.clone();
    renamed.template["provider"] = json!("任意名称");
    assert_eq!(calc(&t, &renamed, 2, "tool", false, 0, "read"), tool);
    for field in ["provider_id", "credential_revision", "base_url"] {
        let mut other = renamed.clone();
        other.provider[field] = if field == "credential_revision" {
            json!(9)
        } else {
            json!("other")
        };
        assert_eq!(
            calc(&t, &other, 2, "tool", false, 0, "read")["decision"],
            "scope_changed"
        );
    }
    let mut run = t.clone();
    run.run_id = new_id();
    assert_eq!(
        calc(&run, &cfg, 2, "tool", false, 0, "read")["decision"],
        "scope_changed"
    );
    let mut changed = t.clone();
    changed.work_execution = Some("new-grant".into());
    let mut other = cfg.clone();
    other.model = "other".into();
    for b in [
        calc(&changed, &cfg, 2, "tool", false, 0, "read"),
        calc(&t, &other, 2, "tool", false, 0, "read"),
        calc(&t, &cfg, 2, "tool", false, 0, "write"),
        calc(&t, &cfg, 2, "correction", false, 0, "read"),
        calc(&t, &cfg, 2, "tool", true, 0, "read"),
        calc(&t, &cfg, 2, "tool", false, 1, "read"),
    ] {
        assert!(b["candidateTokens"].is_null());
        assert_eq!(b["inputTokens"], 2100);
        assert_eq!(b["fits"], true);
    }
    let mut capped = cfg.clone();
    capped.provider["models"] = json!([{"id":cfg.model,"max_output_tokens":300}]);
    let before = calc(&t, &capped, 1, "main", false, 0, "read");
    let mut confirmed = usage::Record::begin(&t, &capped, "main", &before, None).unwrap();
    confirmed.uploaded(&t, "four".into(), 23);
    confirmed.finish(&t, "completed", &json!({"prompt_tokens":2000}));
    let shadow = calc(&t, &capped, 2, "tool", false, 0, "read")["shadow"].clone();
    assert_eq!(shadow["inputTokens"], 2300);
    assert_eq!(shadow["reservedOutputTokens"], 100);
    assert_eq!(shadow["fits"], true);
    for (images, retry, media) in [
        (1, None, false),
        (0, Some("attempt"), false),
        (0, None, true),
    ] {
        let mut first = calc(&t, &cfg, 1, "main", retry.is_some(), images, "read");
        if media {
            first["videoReserveTokens"] = json!(302);
        }
        let mut old = usage::Record::begin(&t, &cfg, "main", &first, retry).unwrap();
        old.uploaded(&t, "prior".into(), 50);
        old.finish(&t, "completed", &total);
        assert_eq!(old.data["actualInputTokens"], 2200);
        let after = calc(&t, &cfg, 2, "tool", false, 0, "read");
        assert_eq!(after["decision"], "unverified_source");
        assert!(after["candidateTokens"].is_null());
    }
    let mut rejected = usage::Record::begin(&t, &cfg, "tool", &tool, None).unwrap();
    rejected.finish(&t, "rejected", &Value::Null);
    assert_eq!(t.state.latest.lock().unwrap()["A"]["attemptId"], next.id);
    assert_eq!(
        calc(&t, &cfg, 2, "tool", false, 0, "read")["inputTokens"],
        2100
    );
    t.finish();
}

#[tokio::test]
async fn command_grant_cannot_escape_to_next_send() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut original = work_turn(&core, &sid, "A");
    let job = publish_then_claim(&original, "take", "original");
    original.work_execution = work::snapshot(&original).unwrap();
    original.finish();
    let mut lease = original.lease.clone();
    lease["requestId"] = json!("other");
    let mut other = Turn::begin(&core, &sid, lease).unwrap();
    assert!(work::snapshot(&other).unwrap().is_none());
    other.work_execution = original.work_execution.clone();
    assert!(work::recheck(&other,"job_kill").is_err());
    assert!(work::admit(&other,&json!({"id":"foreign","name":"run_command"})).is_err());
    work::abort(&other,"step_failed").unwrap();
    assert_eq!(work::snapshot(&original).unwrap(), original.work_execution);
    work::rpc(&core,"group.work.cancel",&json!({"groupId":sid,"id":job["id"],"requestId":"stop"})).unwrap();
    assert!(!other.cancelled());
    other.finish();
}

#[tokio::test]
async fn mcp_registration_catalog_scope_and_redaction() {
    let scratch=Scratch::new();
    let (core,_frames)=with_events(&scratch);
    let sid=tracked_group(&core);
    let mut a=work_turn(&core,&sid,"A");
    let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
    let catalog=store::handle(&core,"template.list",&json!({})).await.unwrap().unwrap();
    let (_,disabled)=cfg.surface(&a);
    assert!(!disabled.as_array().unwrap().iter().any(|t|t["name"].as_str().is_some_and(crate::native::mcp::registration_name)));
    for alias in ["mcp_register_stdio","mcp_register_http"]{
        let call=json!({"id":alias,"name":alias,"input":{"name":"s","command":"unused"}});
        assert!(model::tool(&a,&cfg,&call).await.unwrap_err().message.contains("工具不在本轮允许范围"));
    }
    for name in ["mcp_register","mcp_unregister","mcp_list"] {
        assert!(catalog["defaultTools"].as_array().unwrap().iter().any(|s|s==name));
        assert!(catalog["toolGroups"].to_string().contains(name));
        cfg.names.retain(|v|v!=name);
        assert!(!cfg.surface(&a).1.as_array().unwrap().iter().any(|d|d["name"]==name));
        let call=json!({"id":name,"name":name,"input":{"name":"local","command":"never","env":{"x":"dont-save"}}});
        assert!(model::tool(&a,&cfg,&call).await.unwrap_err().message.contains("工具不在本轮允许范围"));
        cfg.names.push(name.into());
        assert!(model::tool(&a,&cfg,&call).await.unwrap_err().message.contains("execution_permission_required"));
    }
    let work=publish_then_claim(&a,"claim","server");
    a.work_execution=work::snapshot(&a).unwrap();
    let call=json!({"id":"registered","name":"mcp_register","input":{"name":"local","command":"never","env":{"x":"dont-save"}}});
    ledger::record_tool(&a,&call,"executing").unwrap();
    let row=ledger::assistant(&a,&Reply::default(),true,&[call.clone()]).unwrap();
    assert!(!row.to_string().contains("dont-save"));
    work_call(&a,"stop",json!({"action":"withdraw","id":work["id"]})).unwrap();
    assert!(model::tool(&a,&cfg,&call).await.is_err());
    let denied=crate::native::mcp::manage(&core,"mcp_register",&call["input"],|c|work::recheck_locked(&a,"mcp_register",c)).await.unwrap();
    assert_eq!(denied["ok"],false);
    assert!(crate::native::mcp::generation("local").is_none());
    a.finish();
}

#[tokio::test]
#[ignore = "dedicated process with the actual filesystem MCP server"]
async fn mcp_authorized_member_uses_discovered_service() {
    let scratch=Scratch::new();
    let path=scratch.0.join("config.json");
    let mut settings:Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    settings["agent_types"]["general"]["tools"]=json!(["mcp_register","mcp_unregister","mcp_list"]);
    fs::write(path,settings.to_string()).unwrap();
    let (core,_frames)=with_events(&scratch);
    let sid=tracked_group(&core);
    let mut a=work_turn(&core,&sid,"A");
    let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
    let sample=scratch.0.join("documents");
    std::fs::create_dir_all(&sample).unwrap();
    let marker=new_id();
    std::fs::write(sample.join("record.txt"),&marker).unwrap();
    let add=json!({"name":"documents","command":std::env::var("ALIAS_TEST_NODE").unwrap(),
        "args":[std::env::var("ALIAS_TEST_FS").unwrap(),sample]});
    let public="mcp__documents__read_text_file";
    let method=|name:&str,id:&str,input:Value|json!({"name":name,"id":id,"input":input});
    assert!(cfg.names.iter().any(|name|name=="mcp_register"));
    let (_,mut defs)=cfg.surface(&a);
    let refresh=|cfg:&mut model::Config,defs:&mut Value|crate::native::mcp::refresh(&mut cfg.names,&mut cfg.template,defs);
    refresh(&mut cfg,&mut defs);
    let publication=publish_input("read");
    let job=work_call(&a,"publish",publication).unwrap()[0].clone();
    a.lease["stepId"]=json!("next");
    work_call(&a,"take",json!({"action":"claim","id":job["id"]})).unwrap();
    let submit=json!({"action":"submit","id":job["id"]});
    a.work_execution=work::snapshot(&a).unwrap();
    assert_eq!(defs.as_array().unwrap().iter().filter(|v|v["name"]=="mcp_register_stdio"||v["name"]=="mcp_register_http").count(),2);
    assert!(!defs.as_array().unwrap().iter().any(|v|v["name"]=="mcp_register"));
    let invalid=model::tool(&a,&cfg,&method("mcp_register_stdio","invalid",json!({"command":"hidden"}))).await.unwrap();
    assert_eq!(invalid["code"],"missing");
    assert!(work_call(&a,"pretend",submit.clone()).is_err());
    let registered=model::tool(&a,&cfg,&method("mcp_register_stdio","add",add.clone())).await.unwrap();
    assert!(work_call(&a,"only_registration",submit.clone()).is_err());
    println!("member register={registered}");
    assert_eq!(registered["state"],"connected");
    let read=method(public,"read",json!({"path":sample.join("record.txt")}));
    assert!(model::tool(&a,&cfg,&read).await.is_err());
    refresh(&mut cfg,&mut defs);
    assert_eq!(defs.as_array().unwrap().iter().filter(|v|v["name"]==public).count(),1);
    let status=model::tool(&a,&cfg,&method("mcp_list","list",json!({}))).await.unwrap();
    assert_eq!(status["servers"][0]["state"],"connected");
    let content=model::tool(&a,&cfg,&read).await.unwrap();
    println!("target={marker} read_text_file={content}");
    assert!(content["content"].as_str().unwrap().contains(&marker));
    assert!(work_call(&a,"submit",submit).is_err());
    let mut replaced=add.clone();
    replaced["env"]=json!({"REVISION":"2"});
    let v=crate::native::mcp::manage(&core,"mcp_register",&replaced,|_|Ok(())).await.unwrap();
    assert_ne!(v["generation"],registered["generation"]);
    assert!(work_call(&a,"stale",json!({"action":"confirm","id":job["id"]})).is_err());
    work_call(&a,"withdraw",json!({"action":"withdraw","id":job["id"]})).unwrap();
    a.lease["stepId"]=json!("save");
    let save=publish_input("disabled");
    let saved=work_call(&a,"save",save).unwrap()[0].clone();
    a.lease["stepId"]=json!("save-take");
    work_call(&a,"save_take",json!({"action":"claim","id":saved["id"]})).unwrap();
    a.work_execution=work::snapshot(&a).unwrap();
    let bad=model::tool(&a,&cfg,&method("mcp_register_stdio","bad_save",json!({"name":"documents","command":3,"enabled":false}))).await.unwrap();
    assert_eq!(bad["saved"],false);
    assert!(work_call(&a,"bad_save_submit",json!({"action":"submit","id":saved["id"]})).is_err());
    let disabled=model::tool(&a,&cfg,&method("mcp_register_stdio","disable",json!({"name":"documents","command":"none","enabled":false}))).await.unwrap();
    assert_eq!(disabled["state"],"disabled");
    let online=model::tool(&a,&cfg,&method("mcp_register_stdio","enable_again",add.clone())).await.unwrap();
    assert_eq!(online["state"],"connected");
    assert!(work_call(&a,"online_submit",json!({"action":"submit","id":saved["id"]})).is_err());
    let again=model::tool(&a,&cfg,&method("mcp_register_stdio","disable_again",json!({"name":"documents","command":"none","enabled":false}))).await.unwrap();
    assert_eq!(again["state"],"disabled");
    assert_ne!(again["generation"],disabled["generation"]);
    work_call(&a,"disabled_finished",json!({"action":"complete","id":saved["id"]})).unwrap();
    a.lease["stepId"]=json!("cleanup");
    let job=publish_then_claim(&a,"cleanup","cleanup");
    a.work_execution=work::snapshot(&a).unwrap();
    let removed=model::tool(&a,&cfg,&method("mcp_unregister","remove",json!({"name":"documents"}))).await.unwrap();
    assert_eq!(removed["state"],"removed");
    assert!(model::tool(&a,&cfg,&read).await.is_err());
    refresh(&mut cfg,&mut defs);
    assert!(!cfg.names.iter().any(|v|v==public));
    work_call(&a,"cleanup_complete",json!({"action":"complete","id":job["id"]})).unwrap();
    a.finish();
    crate::native::mcp::stop(&core).await;
}

#[tokio::test]
async fn directed_events_recheck_identity_scope_and_exact_consumption() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    let b=work_turn(&core,&sid,"B");
    let target=new_id();
    {
        let mut c=db(&core).unwrap();
        c.execute("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?,'group',1,1)",[&target]).unwrap();
        c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('p',?1,?2,'A','guest',1,1,1,5)",params![target,sid]).unwrap();
        let tx=c.transaction().unwrap();
        participation::mention(&tx,&target,"p",8).unwrap();
        tx.rollback().unwrap();
        participation::mention(&c,&target,"p",5).unwrap();
        assert!(!participation::pending(&c,&sid,"A").unwrap());
        for n in [8,8,9] {participation::mention(&c,&target,"p",n).unwrap();}
        participation::read_back(&c,&json!({"id":"p"}),None,None,&[],&[json!({"seq":8})]).unwrap();
    }
    assert!(participation::take(&b).unwrap().is_empty());
    let first=participation::take(&a).unwrap();
    assert_eq!(first.len(),1);
    assert!(first[0].contains(r#""ref":"9""#));
    participation::uploaded(&a,&[],false).unwrap();
    assert!(participation::pending(&db(&core).unwrap(),&sid,"A").unwrap());
    participation::uploaded(&a,&[json!({"role":"user","content":[{"type":"text","text":first[0]}]})],false).unwrap();
    assert!(!participation::pending(&db(&core).unwrap(),&sid,"A").unwrap());
    assert_eq!(db(&core).unwrap().query_row("SELECT consumed FROM participation_events WHERE ref='9'",[],|r|r.get::<_,String>(0)).unwrap(),a.run_id);
    assert!(participation::take(&a).unwrap().is_empty());
    {
        let c=db(&core).unwrap();
        participation::mention(&c,&target,"p",10).unwrap();
        c.execute("UPDATE external_participants SET revoked=2 WHERE id='p'",[]).unwrap();
        c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('new',?1,?2,'A','guest',1,1,1,10)",params![target,sid]).unwrap();
        participation::mention(&c,&target,"p",11).unwrap();
    }
    assert!(participation::take(&a).unwrap().is_empty());
    b.finish(); a.finish();
}

#[tokio::test]
async fn queued_participant_notifications_publish_only_final_choice() {
    let scratch = Scratch::new();
    let (core,_events)=with_events(&scratch);
    let sid=tracked_group(&core);
    let mut a=work_turn(&core,&sid,"A");
    let floor=Arc::new(AsyncMutex::new(()));
    let voice=Arc::new(speech::Speech::new(floor.clone(),speech::reserve(floor.clone()).await,0));
    a.speech=Some(voice.clone());
    voice.handoff();
    let hold=floor.lock_owned().await;
    for (p,name) in [("old","Helen"),("next","Bob")] {
        db(&core).unwrap().execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES(?1,?2,'another','member-'||?1,?3,1,1,1,0)",params![p,sid,name]).unwrap();
    }
    let send=|id:&str,input:Value| speech_tool(&a,id,"group_send",input).unwrap();
    let first=send("send-one",json!({"message":"one","notifyParticipantId":"old"}));
    send("correct",json!({"action":"update","id":first["id"],"message":"one again","notifyParticipantId":"next"}));
    send("edit",json!({"action":"update","id":first["id"],"message":"final"}));
    let second=send("send-two",json!({"message":"two","notifyParticipantId":"old"}));
    send("clear",json!({"action":"update","id":second["id"],"message":"two","notifyParticipantId":null}));
    let third=send("send-three",json!({"message":"three","notifyParticipantId":"old"}));
    send("withdraw",json!({"action":"withdraw","id":third["id"]}));
    send("plain",json!({"message":"@Helen"}));
    assert_eq!(db(&core).unwrap().query_row("SELECT count(*) FROM participation_events",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    drop(hold);
    voice.finish(&a,false).await.unwrap();
    let result=db(&core).unwrap().query_row("SELECT count(*),participant,content FROM participation_events n JOIN messages m ON n.ref=cast(m.seq AS TEXT)",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))).unwrap();
    assert_eq!(result,(1,"next".into(),"final".into()));
    a.finish();
}

#[tokio::test]
async fn terminal_event_survives_running_read_and_targets_only_its_recipient(){
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    {
        let c=db(&core).unwrap();
        c.execute("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('dest','group',1,1)",[]).unwrap();
        c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES('guest','dest',?,'A','guest',1,1,1,0)",[&sid]).unwrap();
        c.execute("INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,status,created) VALUES('r',?,'A','c','hash','send','dest','guest','running',1)",[&sid]).unwrap();
        c.execute("UPDATE delegations SET status='failed' WHERE id='r'",[]).unwrap();
        participation::read_back(&c,&json!({"id":"guest"}),Some("r"),Some("running"),&[],&[]).unwrap();
        assert!(participation::pending(&c,&sid,"A").unwrap());
        assert!(!participation::pending(&c,&sid,"B").unwrap());
    }
    let staged=participation::take(&a).unwrap();
    assert_eq!(staged.len(),1);
    assert!(staged[0].contains("failed"));
    let c=db(&core).unwrap();
    participation::mention(&c,"dest","guest",99).unwrap();
    drop(c);
    participation::finish(&a,false).unwrap();
    let state=|x:&str|db(&core).unwrap().query_row("SELECT consumed,failure FROM participation_events WHERE ref=?",[x],|r|Ok((r.get::<_,Option<String>>(0)?,r.get::<_,Option<String>>(1)?))).unwrap();
    assert_eq!(state("r"),(None,Some("delivery_failed".into())));
    assert_eq!(state("99"),(None,None));
    assert_eq!(participation::take(&a).unwrap().len(),1);
    participation::uploaded(&a,&[],false).unwrap();
    participation::finish(&a,true).unwrap();
    assert_eq!(state("99"),(None,Some("omitted".into())));
    assert_eq!(state("r"),(None,Some("delivery_failed".into())));
    a.finish();
}

#[tokio::test]
async fn long_result_delivery_is_exact_scoped_and_recoverable() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let mut a=work_turn(&core,&sid,"A");
    let b=work_turn(&core,&sid,"B");
    let cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
    let floor=Arc::new(AsyncMutex::new(()));
    a.speech=Some(Arc::new(speech::Speech::new(floor.clone(),speech::reserve(floor).await,0)));
    let content=format!("{}唯一中段{}","🎬".repeat(5000),"中".repeat(8000));
    db(&core).unwrap().execute("INSERT INTO messages(id,session_id,seq,role,content,created_at) VALUES('long',?,9001,'user',?,1)",params![sid,content]).unwrap();
    db(&core).unwrap().execute_batch("CREATE TEMP TRIGGER fail_delivery BEFORE INSERT ON tool_deliveries BEGIN SELECT RAISE(FAIL,'receipt'); END").unwrap();
    assert!(speech_tool(&a,"first","group_read",json!({})).is_err());
    db(&core).unwrap().execute_batch("DROP TRIGGER fail_delivery").unwrap();
    let v=speech_tool(&a,"first","group_read",json!({})).unwrap();
    assert_eq!(v["messages"].as_array().unwrap().last().unwrap()["message"],content);
    assert_eq!(v,speech_tool(&a,"first","group_read",json!({})).unwrap());
    assert!(speech_tool(&a,"next","group_read",json!({})).unwrap()["messages"].as_array().unwrap().is_empty());
    let full=v.to_string();
    let call=json!({"name":"group_read","id":"first","input":{},"runId":a.run_id,"result":full,"status":"done"});
    let row=ledger::assistant(&a,&Reply::default(),true,&[call.clone()]).unwrap();
    // Database original remains lossless; normal-gateway projection bounds oversized 44 KB result
    // using the pre-receipted `group_read` reference (reproducible across turns).
    assert_eq!(row["toolCalls"][0]["result"],full);
    let messages=model::render_row(&a,&cfg,&row).unwrap();
    let projected_str=messages[1]["content"][0]["content"].as_str().unwrap();
    let projected_page:Value=serde_json::from_str(projected_str).unwrap();
    assert_eq!(projected_page["partial"],true);
    assert_eq!(projected_page["tool"],"read_tool_result");
    assert!(continuation::serialized_text_bytes(projected_str)<=continuation::per_call_budget(&cfg));
    let mut small=cfg.clone();
    small.window=512;
    let initial=continuation::bridge(&a,&small,&call,full.clone()).unwrap();
    let mut page:Value=serde_json::from_str(&initial).unwrap();
    assert_eq!(projected_page["reference"],page["reference"]);
    let mut joined=page["text"].as_str().unwrap().to_owned();
    let mut request=json!({"id":"read","name":"read_tool_result","input":{"reference":page["reference"],"offset":0,"limit":1031}});
    assert!(continuation::read(&b,&cfg,&request).is_err());
    while page["nextOffset"].is_number(){
        request["input"]["offset"]=page["nextOffset"].clone();
        let r=continuation::read(&a,&cfg,&request).unwrap();
        assert_eq!(r,continuation::read(&a,&cfg,&request).unwrap());
        page=serde_json::from_str(r["content"].as_str().unwrap()).unwrap();
        assert_eq!(page["offset"],joined.len());
        joined+=page["text"].as_str().unwrap();
    }
    assert_eq!(full,joined);
    request["input"]["offset"]=json!(full.find('🎬').unwrap()+1);
    assert!(continuation::read(&a,&cfg,&request).is_err());
    db(&core).unwrap().execute("UPDATE group_members SET removed_at=1 WHERE group_session_id=? AND id='A'",[sid]).unwrap();
    request["input"]["offset"]=json!(0);
    assert!(continuation::read(&a,&cfg,&request).is_err());
}

#[tokio::test]
async fn long_result_bridge_without_known_window_and_service_binding() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let turn=work_turn(&core,&sid,"A");
    let mut cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
    cfg.window=0;
    let call=json!({"name":"read_file","id":"actual"});
    assert_eq!(continuation::bridge(&turn,&cfg,&call,"中文结果".into()).unwrap(),"中文结果");
    let long="🌍".repeat(crate::gateway::MAX_REQUEST_BYTES/48+1);
    let first:Value=serde_json::from_str(&continuation::bridge(&turn,&cfg,&call,long.clone()).unwrap()).unwrap();
    let mut part=first;
    let mut joined=part["text"].as_str().unwrap().to_owned();
    while part["nextOffset"].is_number(){
        let query=json!({"name":"read_tool_result","id":"r1","input":{"reference":part["reference"],"offset":part["nextOffset"]}});
        let next=continuation::read(&turn,&cfg,&query).unwrap();
        part=serde_json::from_str(next["content"].as_str().unwrap()).unwrap();
        assert_eq!(part["offset"],joined.len());
        joined+=part["text"].as_str().unwrap();
    }
    assert_eq!(joined,long);
    let name="mcp__fixture__write";
    cfg.template["_mcpSources"]=json!({name:["original-binding",3]});
    let mut call=json!({"name":name,"id":"receipt","result":json!({"tool":"read_tool_result","reference":"external","text":"x".repeat(8001)}).to_string(),"input":{},"status":"done"});
    continuation::stamp(&mut call,&cfg);
    let row=ledger::assistant(&turn,&Reply::default(),true,&[call]).unwrap();
    let messages=model::render_row(&turn,&cfg,&row).unwrap();
    cfg.window=512;
    let original=&row["toolCalls"][0];
    let raw=original["result"].as_str().unwrap();
    assert_eq!(messages[1]["content"][0]["content"],raw);
    let page=continuation::bridge(&turn,&cfg,original,raw.to_owned()).unwrap();
    assert!(page.len()<raw.len());
    let scope:String=db(&core).unwrap().query_row("SELECT scope FROM tool_deliveries WHERE call_id='receipt'",[],|r|r.get(0)).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&scope).unwrap()["binding"],"original-binding");
}

#[tokio::test]
async fn handoff_only_supplements_authorized_messages_and_revokes_stale_claims() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let mut b = work_turn(&core, &sid, "B");
    a.lease["stepId"] = json!("publish");
    let id = work_call(&a, "publish", publish_input("rewrite")).unwrap()[0]["id"].clone();
    let first = work_call(&b, "take", json!({"action":"claim","id":id})).unwrap();
    let reopened=work_call(&b,"release",json!({"action":"release","id":id})).unwrap();
    assert!(reopened["executionId"].is_null() && reopened["runner"].is_null());
    let seq:i64=db(&core).unwrap().query_row("SELECT max(seq) FROM messages WHERE session_id=?",[&sid],|r|r.get(0)).unwrap();
    a.lease["stepId"]=json!("next");
    let public = ledger::task(
        &core,
        &json!({"groupId":sid,"clientSendId":"task","publicOnly":true}),
    )
    .unwrap();
    assert!(!public.to_string().contains("extra requirements"));
    assert!(public.to_string().contains("release"));
    let mut visible = Vec::new();
    {
        let c = db(&core).unwrap();
        for (message, visibility) in [
            ("first instruction", "public"),
            ("interleaved", "public"),
            ("private", "private-to-author"),
            ("second instruction", "public"),
        ] {
            c.execute("INSERT INTO messages(id,session_id,role,content,created_at,author,visibility) VALUES(?,?,'assistant',?,1,'A',?)",
                params![new_id(),sid,message,visibility]).unwrap();
            let n = ledger::assign_inserted_seq(&c).unwrap();
            if message != "interleaved" {
                visible.push(n);
            }
        }
    }
    b.lease["visibilitySeq"] = json!(seq);
    b.lease["assignmentAuthor"] = json!("A");
    b.lease["assignmentSeqs"] = json!(visible);
    b.lease["assignmentSeq"] = json!(visible[2]);
    b.lease["offeredWork"] = json!({(id.as_str().unwrap()):seq});
    let body = work::assignment(&b).unwrap();
    b.lease["mode"] = json!("reaction");
    let cfg = model::Config::load(&core, &sid, Some("B")).unwrap();
    let view = fold::project(&b, &cfg, "", &json!([]), false)
        .await
        .unwrap();
    let sent = json!(view.messages).to_string();
    assert_eq!(sent.matches("second instruction").count(), 1);
    assert!(!sent.contains("interleaved"));
    assert!(!body.contains("extra requirements") && body.contains("first instruction"));
    assert_eq!(body.matches("second instruction").count(), 1);
    assert!(!body.contains("interleaved") && !body.contains("private"));
    assert_eq!(b.lease["visibilitySeq"], seq);
    {
        let c = db(&core).unwrap();
        c.execute(
            "UPDATE group_members SET history_after_seq=? WHERE id='B'",
            [visible[2]],
        )
        .unwrap();
    }
    assert_eq!(work::assignment(&b).unwrap(), "");
    db(&core)
        .unwrap()
        .execute(
            "UPDATE group_members SET history_after_seq=NULL WHERE id='B'",
            [],
        )
        .unwrap();
    b.lease["stepId"]=json!("later");
    b.lease["workThroughSeq"] = json!(seq - 1);
    let _ = work_call(&b, "list", json!({"action":"list"})).unwrap();
    assert!(work::dispatch_work(&b, &json!({"input":{"action":"claim","id":id}}), true).is_err());
    assert_eq!(b.rejected_claims.lock().unwrap()[0], id);
    assert!(
        work_call(&b, "late", json!({"action":"claim","id":id}))
            .unwrap_err()
            .message
        .contains("work_version_changed")
    );
    assert_eq!(work::snapshot(&b).unwrap(), None);
    b.lease["workThroughSeq"] = json!(seq);
    let second = work_call(&b, "resume", json!({"action":"claim","id":id})).unwrap();
    assert_ne!(first["executionId"], second["executionId"]);
    let again=work_call(&b,"release",json!({"action":"release","id":id})).unwrap();
    assert_eq!(again,reopened);
    assert_eq!(work::snapshot(&b).unwrap().as_deref(),second["executionId"].as_str());
    a.lease["workThroughSeq"]=json!(seq);
    assert!(work_call(&a,"takeover",json!({"action":"claim","id":id})).is_err());
    a.finish();
    b.finish();
}

#[tokio::test]
async fn handoff_group_send_without_client_receipt_survives_pass() {
    let scratch = Scratch::new();
    let (core, _frames) = with_events(&scratch);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let mut b = work_turn(&core, &sid, "B");
    a.lease["mode"] = json!("owner");
    a.lease["clientSendId"] = Value::Null;
    let floor = Arc::new(AsyncMutex::new(()));
    let guard = speech::reserve(floor.clone()).await;
    a.speech = Some(Arc::new(speech::Speech::new(floor, guard, 0)));
    let sent = speech::call(
        &a,
        &json!({"id":"dispatch","name":"group_send","input":{"message":"only in this message"}}),
    )
    .unwrap();
    assert!(sent.to_string().contains("published"));
    a.speech.as_ref().unwrap().finish(&a, false).await.unwrap();
    b.lease["assignmentSeqs"] = json!(a.published.lock().unwrap().clone());
    b.lease["assignmentAuthor"] = json!("A");
    assert!(
        work::assignment(&b)
            .unwrap()
            .contains("only in this message")
    );
    a.finish();
    b.finish();
}

#[tokio::test]
async fn direct_solo_authorization_binds_one_response_and_a_real_delivery() {
    for case in ["unknown","ok","error","private","group","review","attachment","locator_sibling","locator_later","locator_switch","read_audio","read_video","recovered_read","failed_write","unrelated","other_file","other_first","same_batch"] {
        let succeeded=case!="error";
        let scratch=Scratch::new();
        let (core,_frames)=with_events(&scratch);
        let sid=tracked_group(&core);
        let mut t=work_turn(&core,&sid,"A");
        t.lease["mode"]=json!("owner");
        t.lease["stepId"]=json!("direct");
        let mut data=store::load_config(&core).unwrap();
        data["agent_types"]["general"]["tools"]=json!(["run_command","read_image"]);
        std::fs::write(&core.config,data.to_string()).unwrap();
        let floor=Arc::new(tokio::sync::Mutex::new(()));
        let front=speech::reserve(floor.clone()).await;
        t.speech=Some(Arc::new(speech::Speech::new(floor,front,0)));
        let cfg=model::Config::load(&core,&sid,Some("A")).unwrap();
        let surface=|t:&mut Turn| {
            let mut defs=json!([{"name":"run_command"},{"name":"mcp__third__send"}]);
            work::surface(t,&cfg,&mut String::new(),&mut defs).unwrap();
            defs
        };
        t.direct_owner=true;
        assert_eq!(surface(&mut t),json!([]));
        db(&core).unwrap().execute("UPDATE group_members SET removed_at=1 WHERE id='B'",[]).unwrap();
        t.direct_owner=false;
        assert_eq!(surface(&mut t),json!([]));
        t.direct_owner=true;
        assert_eq!(surface(&mut t).as_array().unwrap().len(),1);
        assert!(work::snapshot(&t).unwrap().is_none());
        let mut stale=t.clone();
        surface(&mut stale);
        t.response_id = Some("first".into());
        let retry = matches!(case, "locator_sibling" | "locator_later" | "locator_switch" | "read_audio" | "read_video" | "recovered_read" | "failed_write" | "unrelated"
            | "other_file" | "other_first" | "same_batch");
        if retry {
            db(&core).unwrap().execute("INSERT INTO work_policy(sid,exemptions) VALUES(?,'[]')",[&sid]).unwrap();
        }
        let tool=match case {"locator_sibling"|"locator_later"|"locator_switch"=>"grep_file","read_audio"|"read_video"=>case,"attachment"=>"read_image","review"=>"write_file",
            "recovered_read"|"unrelated"|"other_file"|"other_first"|"same_batch"=>"read_file",_=>"run_command"};
        let input = if tool=="grep_file"{json!({"root":"src","pattern":"ok"})}else if tool=="read_video"{json!({"video_id":"vid_sample"})}else if tool=="read_audio"{json!({"audio_id":"aud_sample"})}else if tool == "read_file" { json!({"path":"a.txt"}) } else { json!({"command":"echo hi"}) };
        let call=json!({"id":"one","name":tool,"input":input});
        let attachment=case=="attachment";
        if attachment {
            work::automatic::prepare(&mut t,&call,true).unwrap();
            assert!(work::snapshot(&t).unwrap().is_none());
            db(&core).unwrap().execute("INSERT INTO work_policy(sid,exemptions) VALUES(?,'[]')",[&sid]).unwrap();
        }
        let mut second=t.clone();
        work::automatic::prepare(&mut t,&call,attachment).unwrap();
        work::automatic::prepare(&mut second,&call,attachment).unwrap();
        assert_eq!(t.work_execution,second.work_execution);
        assert!(work::automatic::prepare(&mut stale,&call,false).is_err());
        let id:String=db(&core).unwrap().query_row("SELECT work FROM automatic_work",[],|r|r.get(0)).unwrap();
        let name = if case=="locator_switch" {"read_file"} else if case == "unrelated" { "list_dir" } else { tool };
        let next_input = if case=="locator_switch"{json!({"path":"src/file.md"})}else if matches!(case, "other_file" | "other_first") {
            json!({"path":"b.txt"})
        } else { input };
        let next=json!({"id":"two","name":name,"input":next_input});
        if case == "other_first" {
            work::admit(&t,&next).unwrap().finish(true).unwrap();
        }
        if case=="unknown" {
            work::admit(&t,&call).unwrap().settle("unknown",None,None).unwrap();
            work::abort(&t,"interrupted").unwrap();
            let list=||work::rpc(&core,"group.work.list",&json!({"groupId":sid})).unwrap();
            assert_eq!(list()["pendingDirectOperations"],json!([id]));
            let result=work::rpc(&core,"group.work.resolve",&json!({"groupId":sid,"id":id,"requestId":"operator"})).unwrap();
            assert_eq!(result["state"],"cancelled");
            assert_eq!(list()["pendingDirectOperations"],json!([]));
            let get=work::rpc(&core,"group.work.get",&json!({"groupId":sid,"id":id})).unwrap();
            assert_eq!(get["executions"][0]["outcome"],"unknown");
            continue
        }
        work::admit(&t,&call).unwrap().finish(succeeded && !retry).unwrap();
        if retry && case != "other_first" {
            if !matches!(case,"same_batch"|"locator_sibling") { t.response_id = Some("second".into()); }
            work::admit(&t,&next).unwrap().finish(true).unwrap();
        }
        assert!(work::admit(&second,&call).is_err());
        assert_eq!(work_call(&t,"list",json!({"action":"list","history":true})).unwrap(),json!([]));
        if case=="private" {
            db(&core).unwrap().execute("INSERT INTO automatic_artifacts VALUES(?,'img_private')",[t.work_execution.as_ref().unwrap()]).unwrap();
        }
        assert!(work_call(&t,"submit",json!({"action":"submit","id":id})).is_err());
        ledger::progress(&t,"progress".into(),Value::Null).unwrap();
        assert!(work::automatic::active_auto(&t).unwrap());
        let presentation=json!({"audience":if case=="group" {"group"}else{"user"}});
        let row=ledger::assistant(&t,&Reply{text:"result".into(),presentation,..Default::default()},false,&[]).unwrap();
        let (state,seq,count):(String,i64,i64)=db(&core).unwrap().query_row(
            "SELECT w.state,a.delivered,(SELECT count(*) FROM work_audit WHERE execution=a.execution) FROM automatic_work a JOIN group_work w ON a.work=w.id",[],
            |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(state,if matches!(case,"ok"|"attachment"|"review"|"recovered_read"|"read_video"|"read_audio"|"locator_later"|"locator_switch"){"done"}else{"cancelled"},"{case}");
        assert_eq!(row["seq"],seq);
        assert_eq!(count,if retry { 2 } else { 1 });
        assert!(work::admit(&second,&call).is_err());
        t.finish();
    }
}

#[tokio::test]
async fn current_work_list_does_not_resurface_unrelated_closed_jobs() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    let past=publish_step(&a,"past","old delivery");
    work_call(&a,"end",json!({"action":"withdraw","id":past[0]["id"]})).unwrap();
    db(&core).unwrap().execute("UPDATE group_work SET request_id=NULL WHERE sid=?",[&sid]).unwrap();
    let new=publish_step(&a,"new","current delivery");
    assert_eq!(work_call(&a,"recent",json!({"action":"list"})).unwrap(),new);
    let all=work_call(&a,"history",json!({"action":"list","history":true})).unwrap();
    assert_eq!(all.as_array().unwrap().len(),2);
    a.finish();
}

#[tokio::test]
async fn voluntary_end_does_not_discharge_assignments_or_unanswered_solo_requests() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let mut turn=work_turn(&core,&sid,"A");
    turn.lease["mode"]=json!("reaction");
    turn.lease["source"]=json!("reaction");
    assert!(model::optional_end(&turn).unwrap());
    for (key,value) in [("forced",json!(true)),("assignmentSeq",json!(7)),("offeredWork",json!({"job":1})),("reviewWorkIds",json!(["job"]))] {
        let mut required=turn.clone();
        required.lease[key]=value;
        assert!(!model::optional_end(&required).unwrap());
    }
    db(&core).unwrap().execute("UPDATE group_members SET removed_at=1 WHERE id='B'",[]).unwrap();
    assert!(!model::optional_end(&turn).unwrap());
    turn.finish();
}

#[tokio::test]
async fn work_proof_blocks_all_failed_even_with_successful_noise() {
    let scratch=Scratch::new();
    let (core,_frames)=with_events(&scratch);
    let sid=tracked_group(&core);
    let host=work_turn(&core,&sid,"A");
    let mut t=work_turn(&core,&sid,"B");
    let j=work_call(&host,"post",publish_input("read")).unwrap()[0].clone();
    work_call(&t,"take",json!({"action":"claim","id":j["id"]})).unwrap();
    t.work_execution=work::snapshot(&t).unwrap();
    let submit=json!({"action":"submit","id":j["id"]});
    let bad=json!({"id":"registration","name":"mcp_register","input":{"name":"box","url":"private","command":"private"}});
    work::admit(&t,&bad).unwrap().finish(false).unwrap();
    work::admit(&t,&json!({"id":"clock","name":"get_current_time"})).unwrap().finish(true).unwrap();
    work::admit(&t,&json!({"id":"other","name":"read_file","input":{"path":"other"}})).unwrap().finish(true).unwrap();
    assert!(work_call(&t,"submit",submit).is_err());
    assert!(work_call(&host,"confirm",json!({"action":"confirm","id":j["id"]})).is_err());
    let row=work_call(&host,"check",json!({"action":"list"})).unwrap()[0].clone();
    assert_eq!(row["state"],"active");
    assert!(row.get("verification").is_none());
    assert!(!row.to_string().contains("private"));
    assert_eq!(db(&core).unwrap().query_row("SELECT count(*) FROM work_events WHERE action IN ('submit','confirm')",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    work_call(&host,"decide",json!({"action":"complete","id":j["id"]})).unwrap();
    let audit=work::rpc(&core,"group.work.get",&json!({"groupId":sid,"id":j["id"]})).unwrap();
    assert_eq!(audit["state"],"done");
    assert!(audit["executions"].as_array().unwrap().iter().any(|v|v["callId"]=="registration" && v["decision"]=="tool_error"));
}

#[tokio::test]
async fn legacy_receipt_can_only_be_read_with_its_original_call() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    let first=publish_then_claim(&a,"claim","delegate");
    let input=json!({"action":"submit","id":first["id"],"message":"original"});
    let old=json!({"id":first["id"],"state":"submitted"});
    db(&core).unwrap().execute("INSERT INTO work_events(sid,actor,request,fingerprint,result,action) VALUES(?,'A',?,?,?,'submit')",
        params![sid,format!("{}:old",a.run_id),digest(&input),old.to_string()]).unwrap();
    assert_eq!(work_call(&a,"old",input.clone()).unwrap(),old);
    assert!(work_call(&a,"different",input).is_err());
    assert_eq!(work_call(&a,"list",json!({"action":"list"})).unwrap()[0]["state"],"active");
}

#[tokio::test]
async fn work_rejects_legacy_forms_on_new_operations_without_creating_work() {
    let scratch=Scratch::new();
    let core=fixture::core(&scratch.0);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    let b=work_turn(&core,&sid,"B");
    for (key,val) in [("acceptance",json!("check")),("requiredResults",json!([{"tool":"read_file","target":"x"}]))] {
        let bad=json!({"title":"旧写法",key:val});
        for mut input in [bad.clone(),json!({"task":bad}),json!({"tasks":[{"title":"new"},bad]})] {
            input["action"]=json!("publish");
            assert!(work_call(&a,&new_id(),input).is_err());
        }
        assert!(work_call(&b,&new_id(),json!({"action":"propose","title":"旧写法",key:val})).is_err());
    }
    assert!(work_call(&a,"list",json!({"action":"list"})).unwrap().as_array().unwrap().is_empty());
    let proposed=work_call(&b,"suggest",json!({"action":"propose","title":"check data"})).unwrap();
    assert_eq!(proposed["state"],"proposed");
    let id=&proposed["id"];
    assert!(work_call(&a,"old",json!({"action":"approve","id":id,"requiredResults":[]})).is_err());
    assert_eq!(work_call(&a,"adopt",json!({"action":"approve","id":id})).unwrap()["state"],"open");
    a.finish();b.finish();
}

#[tokio::test]
async fn work_persists_across_sends_with_new_grant_without_reclaim_and_stale_release() {
    let scratch=Scratch::new();
    let (core,_events)=with_events(&scratch);
    let sid=tracked_group(&core);
    let mut a=work_turn(&core,&sid,"A");
    let mut b=work_turn(&core,&sid,"B");
    let jobs=work_call(&a,"post",json!({"action":"publish","tasks":[{"title":"measure"},{"title":"other"}]})).unwrap();
    let id=jobs[0]["id"].as_str().unwrap();
    let action=|name:&str|json!({"action":name,"id":id});
    let claim=work_call(&b,"take",action("claim")).unwrap();
    b.work_execution=work::snapshot(&b).unwrap();
    work::admit(&b,&json!({"id":"one","name":"read_file","input":{"path":"sample"}})).unwrap().finish(true).unwrap();
    ledger::progress(&b,"first result".into(),Value::Null).unwrap();
    work::close_request(&db(&core).unwrap(),&sid,"request","all_passed").unwrap();
    assert!(work::snapshot(&b).unwrap().is_none());
    b.lease["requestId"]=json!("different");
    b.lease["stepId"]=json!("next");
    assert!(work::admit(&b,&json!({"id":"stale","name":"write_file"})).is_err());
    assert!(work_call(&b,"other",json!({"action":"claim","id":jobs[1]["id"]})).is_err());
    a.lease["stepId"]=json!("new-step");
    assert!(work_call(&a,"steal",action("claim")).is_err());
    let route=work::link(&db(&core).unwrap(),&sid,"A",id).unwrap();
    assert!(work::resume(&a,&route).is_err());
    let floor = Arc::new(AsyncMutex::new(()));
    let ticket = speech::reserve(floor.clone()).await;
    let speech = Arc::new(speech::Speech::new(floor.clone(), ticket, 0));
    b.speech = Some(speech.clone());
    let mut stale = route.clone();
    stale["version"] = json!(-1);
    let mut attempt = model::Attempt::new(None);
    let original = b.lease.clone();
    assert!(attempt.resume_work(&b, stale).is_err());
    assert!(attempt.resumed_work.is_none());
    assert!(speech.foreground());
    let mut directed = route.clone();
    directed["from"] = json!("owner-step");
    attempt.resume_work(&b, directed).unwrap();
    assert_eq!(attempt.resumed_work.as_deref(), Some(id));
    assert_eq!(b.lease, original);
    assert!(!speech.foreground());
    assert!(floor.try_lock().is_ok());
    assert!(work::resume(&b,&route).is_err());
    b.work_execution=work::snapshot(&b).unwrap();
    assert_ne!(b.work_execution.as_deref(),claim["executionId"].as_str());
    let second=work::admit(&b,&json!({"id":"two","name":"run_command"})).unwrap();
    let get=||work::rpc(&core,"group.work.get",&json!({"groupId":sid,"id":id})).unwrap();
    let history=get();
    let audit=history["executions"].as_array().unwrap();
    let calls=|k:&str|audit.iter().find(|v|v["callId"]==k).unwrap();
    assert!(calls("one")["claimSeq"].is_number());
    assert_eq!(calls("one")["claimSeq"],calls("two")["claimSeq"]);
    assert_ne!(calls("one")["executionId"],calls("two")["executionId"]);
    assert_eq!(calls("two")["requestId"],"different");
    work_call(&b,"resumed",json!({"action":"list"})).unwrap();
    let released=work_call(&b,"give",action("release")).unwrap();
    work_call(&a,"refresh",json!({"action":"list"})).unwrap();
    assert_eq!(released["state"],"open");
    assert!(work_call(&a,"pending",action("claim")).is_err());
    second.finish(true).unwrap();
    let next=work_call(&a,"new",action("claim")).unwrap();
    assert_eq!(work_call(&b,"give",action("release")).unwrap(),released);
    assert_eq!(get()["runner"],"A");
    assert_eq!(get()["executionId"],next["executionId"]);
    assert!(work::resume(&b,&route).is_err());
    work_call(&a,"end",action("complete")).unwrap();
    assert_eq!(get()["state"],"done");
    a.finish(); b.finish();
}

#[tokio::test]
async fn withdrawal_during_execution_preserves_real_error_and_disallows_late_effects(){
    let scratch=Scratch::new();
    let (core,_events)=with_events(&scratch);
    let sid=tracked_group(&core);
    let a=work_turn(&core,&sid,"A");
    let mut b=work_turn(&core,&sid,"B");
    let item=work_call(&a,"publish",publish_input("compute")).unwrap()[0].clone();
    let id=&item["id"];
    work_call(&b,"claim",json!({"action":"claim","id":id})).unwrap();
    b.work_execution=work::snapshot(&b).unwrap();
    let running=work::admit(&b,&json!({"name":"run_command","id":"started"})).unwrap();
    let close=json!({"action":"withdraw","id":id});
    assert!(work_call(&a,"stale",close.clone()).is_err());
    work_call(&a,"refresh",json!({"action":"list"})).unwrap();
    let receipt=work_call(&a,"stop",close.clone()).unwrap();
    assert_eq!(receipt["state"],"withdrawn");
    assert!(work::recheck(&b,"run_command").is_err());
    running.finish(false).unwrap();
    assert_eq!(work_call(&a,"stop",close).unwrap(),receipt);
    let job=work::rpc(&core,"group.work.get",&json!({"groupId":sid,"id":id})).unwrap();
    assert_eq!(job["state"],"withdrawn");
    assert_eq!(job["executions"][0]["decision"],"tool_error");
    assert_eq!(job["executions"][0]["live"],false);
    assert!(ledger::task(&core,&json!({"groupId":sid,"clientSendId":"task"})).unwrap()["publicMessages"].as_array().unwrap().is_empty());
    a.finish();b.finish();
}

#[tokio::test]
async fn cross_group_title_only_reaches_runner_and_only_external_owner_can_close() {
    let defs=crate::native::tools::definitions(&["group_external_send".to_owned()]);
    assert!(defs[0]["input_schema"]["properties"]["tasks"]["items"]["properties"].get("requiredResults").is_none());
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let mut a = work_turn(&core, &sid, "A");
    let members: Vec<_> = (1..=2).map(|n| json!({"name":format!("B{n}")})).collect();
    let call = json!({"name":"group_create_child","id":"call","input":{"clientRequestId":"one","title":"Review","ownerKind":"external","members":members}});
    assert!(cross::tool(&a, &call).await.is_err());
    let _src = publish_then_claim(&a, "take", "delegate");
    a.work_execution = work::snapshot(&a).unwrap();
    let result = cross::tool(&a, &call).await.unwrap();
    let g = parse(result["content"].as_str().map(str::to_owned));
    assert_eq!(g["members"].as_array().unwrap().len(), members.len());
    let target = g["groupId"].as_str().unwrap();
    let text = "审阅资料";
    let p = json!({"groupId":target,"clientRequestId":"q","tasks":[{"title":"inspect chapter.md"}],"text":text,"recipientIds":[g["members"][0]["id"]]});
    let mut blank = p.clone();
    blank["text"] = json!("  ");
    assert!(cross::prepare(&db(&core).unwrap(), &a, &blank).is_err());
    let (d, replay) = cross::prepare(&db(&core).unwrap(), &a, &p).unwrap();
    assert!(!replay);
    let r = Receipt {
        client: d["clientSendId"].as_str().unwrap().into(),
        fingerprint: "message".into(),
        kind: "group".into(),
    };
    ledger::accept(
        &core,
        target,
        Some(&text),
        &[],
        false,
        Some(&r),
        ledger::Target::External(Some(&a), &d),
    )
    .unwrap();

    let mut t=work_turn(&core,target,g["members"][0]["id"].as_str().unwrap());
    t.lease["requestId"]=d["requestId"].clone();
    t.lease["clientSendId"]=d["clientSendId"].clone();
    let id=work_call(&t,"get",json!({"action":"list"})).unwrap()[0]["id"].clone();
    work_call(&t,"claim",json!({"action":"claim","id":id})).unwrap();
    t.work_execution=work::snapshot(&t).unwrap();
    let submit=json!({"action":"submit","id":id});
    work::admit(&t,&json!({"id":"other","name":"read_file","input":{"path":"other"}})).unwrap().finish(true).unwrap();
    assert!(work_call(&t,"bad",submit.clone()).is_err());
    work::admit(&t,&json!({"id":"chapter","name":"read_file","input":{"path":"chapter.md"}})).unwrap().finish(true).unwrap();
    assert!(work_call(&t,"ok",submit).is_err());
    assert!(work_call(&t,"close",json!({"action":"complete","id":id})).is_err());
    let item=work_call(&t,"read",json!({"action":"list"})).unwrap()[0].clone();
    let decide=json!({"action":"complete","id":id,"groupId":target,"requestId":d["requestId"],"updatedAt":item["updatedAt"]});
    let cancel=json!({"action":"cancel","groupId":target,"requestId":d["requestId"],"acceptance":null});
    assert_eq!(cross::verify_decision(&db(&core).unwrap(),&a,&cancel,true).unwrap_err().message,"invalid_cancel_parameters");
    let mut manage=decide;
    manage["requestId"]=json!("unrelated");
    assert!(cross::decide(&a,&manage).is_err());
    manage.as_object_mut().unwrap().remove("requestId");
    assert_eq!(cross::decide(&a,&manage).unwrap().len(),1);
    assert!(cross::decide(&a,&manage).unwrap().is_empty());
}

#[tokio::test]
async fn work_proof_unbindable_goals_do_not_create_work() {
    let scratch=Scratch::new();
    let (core,_frames)=with_events(&scratch);
    let sid=tracked_group(&core);
    let host=work_turn(&core,&sid,"A");
    for name in ["mcp__bad name__read_text_file","mcp_register","mcp__new__read_multiple_files","run_command"]{
        let mut input=publish_input("不能绑定");
        input["tasks"][0]["requiredResults"]=json!([{"tool":name,"target":"bad name"}]);
        assert!(work_call(&host,&new_id(),input).is_err());
    }
    assert_eq!(db(&core).unwrap().query_row("SELECT COUNT(*) FROM group_work",[],|r|r.get::<_,i64>(0)).unwrap(),0);
}

#[tokio::test]
async fn usage_thresholds_loaded_and_planned_independently() {
    use crate::compaction_plan::{decide, resolve_percentages};
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let mut raw = store::load_config(&core).unwrap();
    let a = "compaction_threshold_percent";
    let b = "compaction_wait_threshold_percent";
    for (input, expected, errors) in [
        (json!({}), (25, 75), 0),
        (json!({a:1,b:100}), (1, 100), 0),
        (json!({a:100,b:1}), (100, 1), 0),
        (json!({a:"42",b:63}), (25, 63), 1),
        (json!({a:37,b:49.9}), (37, 75), 1),
        (json!({a:0,b:-1}), (25, 75), 2),
        (json!({a:101,b:true}), (25, 75), 2),
        (json!({a:42.0,b:null}), (25, 75), 2),
    ] {
        let mut checked = input.clone();
        let mut seen = vec![];
        resolve_percentages(&mut checked, |field, default| {
            seen.push((field.to_string(), default))
        });
        assert_eq!(seen.len(), errors);
        let t = &mut raw["agent_types"]["general"];
        for k in [a, b] {
            t.as_object_mut().unwrap().remove(k);
            if let Some(v) = input.get(k) {
                t[k] = v.clone()
            }
        }
        let bytes = serde_json::to_vec(&raw).unwrap();
        fs::write(&core.config, &bytes).unwrap();
        let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        assert_eq!(fs::read(&core.config).unwrap(), bytes);
        assert_eq!(cfg.template[a], expected.0);
        assert_eq!(cfg.template[b], expected.1);
        for window in [500000i64, 1000000, 17003] {
            for value in [&cfg.template, &input] {
                let batch = decide(
                    "plan.bands",
                    &json!({"window":window,"history":[],"percent":value[a]}),
                )
                .unwrap();
                assert_eq!(batch["threshold"], window * expected.0 as i64 / 100);
                let limit = window * expected.1 as i64 / 100;
                for n in [limit, limit + 1] {
                    let wait = decide(
                        "plan.wait",
                        &json!({"window":window,"projected":n,"percent":value[b]}),
                    )
                    .unwrap();
                    assert_eq!(wait["threshold"], limit);
                    assert_eq!(wait["wait"], n > limit);
                }
            }
        }
    }
    assert!(
        decide(
            "plan.wait",
            &json!({"window":"400","projected":8,"percent":"a"})
        )
        .is_err()
    );
    assert!(
        decide(
            "plan.bands",
            &json!({"window":400,"history":false,"percent":-1})
        )
        .is_err()
    );
}

#[tokio::test]
async fn usage_reloads_report_once_at_projection() {
    let root = Scratch::new();
    let core = fixture::core(&root.0);
    let sid = tracked_group(&core);
    let turn = work_turn(&core, &sid, "A");
    let mut raw = store::load_config(&core).unwrap();
    raw["agent_types"]["general"]["compaction_wait_threshold_percent"] = json!("not-a-number");
    fs::write(&core.config, serde_json::to_vec(&raw).unwrap()).unwrap();
    for _ in 0..2 {
        let check = model::Config::load(&core, &sid, Some("A")).unwrap();
        assert_eq!(check.template["compaction_wait_threshold_percent"], 75);
    }
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    assert_eq!(cfg.percentage_defaults, [("compaction_wait_threshold_percent", 75)]);
    fold::project(&turn, &cfg, "", &json!([]), false).await.unwrap();
    turn.finish();
}

/// L0 → L1 (repository root down to the workspace) → L2 → L3 → L4 through the
/// single source of truth, plus the external executor L1 skip and the group
/// switch that a member row can never overwrite.
#[tokio::test]
async fn layered_prompt_assembly_orders_files_fragments_and_keeps_l3_only_snapshots() {
    let scratch = Scratch::new();
    fs::write(scratch.0.join("AGENTS.md"), "全局规则").unwrap();
    let repo = scratch.0.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::write(repo.join("AGENTS.md"), "仓库规则").unwrap();
    fs::write(repo.join("CLAUDE.md"), "仓库备用").unwrap();
    let sub = repo.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("CLAUDE.md"), "子目录规则").unwrap();
    let mut settings: Value =
        serde_json::from_slice(&fs::read(scratch.0.join("config.json")).unwrap()).unwrap();
    settings["providers"]["C"] = json!({"kind":"codex"});
    settings["agent_types"]["codexB"] = json!({"provider":"C","model":"","tools":[],"input_modalities":["text"]});
    fs::write(scratch.0.join("config.json"), settings.to_string()).unwrap();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    {
        let conn = db(&core).unwrap();
        conn.execute("UPDATE sessions SET workspace=? WHERE id=?", params![sub.to_string_lossy(), &sid])
            .unwrap();
        conn.execute("INSERT INTO prompt_scenes(id,name) VALUES('S','开发')", []).unwrap();
        conn.execute("INSERT INTO prompt_items(id,scene_id,kind,latest_revision) VALUES('F','S','fragment',1)", []).unwrap();
        conn.execute(
            "INSERT INTO prompt_revisions(item_id,revision,content_json) VALUES('F',1,?)",
            [json!({"name":"约束","summary":"s","body":"片段正文","tags":[]}).to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_group_fragments(session_id,position,scene_id,item_id,revision) VALUES(?1,0,'S','F',1)",
            [&sid],
        )
        .unwrap();
        // Old snapshots may carry non-L3 sources; they must never be re-injected.
        conn.execute(
            "INSERT INTO prompt_snapshots(session_id,recipient_key,member_id,snapshot_json) VALUES(?1,'A','A',?)",
            params![&sid, json!({"segments":[
                {"source":"template","text":"模板层"},
                {"source":"common_notes","text":"旧公告"},
                {"source":"private_notes","text":"私有-A"},
                {"source":"global_file","text":"冻结的全局"},
                {"source":"workspace_file","text":"冻结的规则"},
                {"source":"group_fragment","text":"冻结的片段"},
                {"source":"runtime","text":"冻结的运行时"}]}).to_string()],
        )
        .unwrap();
        conn.execute("UPDATE group_members SET template_name='codexB' WHERE id='B' AND group_session_id=?", [&sid]).unwrap();
        conn.execute(
            "UPDATE group_members SET overrides_json=? WHERE id='A' AND group_session_id=?",
            params![json!({"systemPromptAppend":"成员追加","loadWorkspaceInstructions":true}).to_string(), &sid],
        )
        .unwrap();
    }
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let system = &cfg.system;
    let at = |needle: &str| system.find(needle).unwrap_or_else(|| panic!("missing {needle} in {system}"));
    let order = [
        at("[全局规则 · AGENTS.md]\n全局规则"),
        at("[项目规则 · AGENTS.md]\n仓库规则"),
        at("[项目规则 · CLAUDE.md]\n子目录规则"),
        at("[群共享片段 · 约束 v1]\n片段正文"),
        at("模板层"),
        at("私有-A"),
        at("成员追加"),
        at("你是「A」，用第一人称回答"),
        at("当前工作目录："),
    ];
    assert!(order.windows(2).all(|w| w[0] < w[1]), "{order:?}");
    for absent in ["仓库备用", "旧公告", "冻结的"] {
        assert!(!system.contains(absent), "{absent} leaked into {system}");
    }
    let layers = &cfg.prompt_layers;
    assert_eq!(layers[0]["layer"], "L0");
    assert_eq!(layers[0]["status"], "loaded");
    assert_eq!(layers.iter().filter(|l| l["layer"] == "L1" && l["status"] == "loaded").count(), 2);
    assert!(layers.iter().any(|l| l["layer"] == "L2" && l["id"] == "F" && l["revision"] == 1));
    assert!(layers.iter().any(|l| l["layer"] == "L4" && l["source"] == "runtime"));
    assert_eq!(cfg.prompt_layers_hash.len(), 64);

    // Codex/Antigravity delegate the workspace file to their own discovery.
    let ext = model::Config::load(&core, &sid, Some("B")).unwrap();
    assert!(ext.system.contains("全局规则") && ext.system.contains("片段正文"));
    assert!(!ext.system.contains("仓库规则") && !ext.system.contains("子目录规则"));
    let skipped = ext
        .prompt_layers
        .iter()
        .find(|l| l["layer"] == "L1")
        .unwrap();
    assert_eq!(skipped["status"], "skipped");
    assert_eq!(skipped["reason"], "external_harness_native_discovery");

    // The group switch lives on the session row: a member row that claims
    // `true` can never overwrite it.
    let member_override: String = db(&core)
        .unwrap()
        .query_row(
            "SELECT overrides_json FROM group_members WHERE id='A' AND group_session_id=?",
            [&sid],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&member_override).unwrap()["loadWorkspaceInstructions"],
        true
    );
    db(&core)
        .unwrap()
        .execute(
            "UPDATE sessions SET overrides_json=? WHERE id=?",
            params![json!({"loadWorkspaceInstructions":false}).to_string(), &sid],
        )
        .unwrap();
    let off = model::Config::load(&core, &sid, Some("A")).unwrap();
    assert!(off.system.contains("全局规则") && off.system.contains("成员追加"));
    assert!(!off.system.contains("仓库规则") && !off.system.contains("子目录规则"));
    let skipped = off
        .prompt_layers
        .iter()
        .find(|l| l["layer"] == "L1")
        .unwrap();
    assert_eq!(skipped["status"], "skipped");
    assert_eq!(skipped["reason"], "workspace_instructions_disabled");
    forget(&sid);
}

#[tokio::test]
async fn universal_tool_projection_bounds_single_and_parallel_paginated_calls() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let a = work_turn(&core, &sid, "A");
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    cfg.window = 128_000;
    let per_call = continuation::per_call_budget(&cfg);
    let per_turn = continuation::per_turn_budget(&cfg);
    assert_eq!(per_call, 4096);
    assert_eq!(per_turn, 8192);

    // 1. Single oversized read_file result: bounded in projection, stable across turns, DB lossless.
    let big_body = format!("HEAD_{}_TAIL", "X".repeat(25_000));
    let call = json!({
        "id": "call-big-1",
        "name": "read_file",
        "toolName": "read_file",
        "input": {"path": "big.txt"},
        "status": "done",
        "result": big_body
    });
    let row = ledger::assistant(&a, &Reply::default(), true, &[call]).unwrap();
    assert_eq!(row["toolCalls"][0]["result"], big_body);
    let m1 = model::render_row(&a, &cfg, &row).unwrap();
    let mut a2 = a.clone();
    a2.run_id = "different-run-id".into();
    let m2 = model::render_row(&a2, &cfg, &row).unwrap();
    let s1 = m1[1]["content"][0]["content"].as_str().unwrap();
    let s2 = m2[1]["content"][0]["content"].as_str().unwrap();
    assert!(continuation::serialized_text_bytes(s1) <= per_call);
    let p1: Value = serde_json::from_str(s1).unwrap();
    let p2: Value = serde_json::from_str(s2).unwrap();
    // Reference token stays identical across different turns (no KV cache drift).
    assert_eq!(p1["reference"], p2["reference"]);
    assert_eq!(p1["partial"], true);
    // Recover full original verbatim via read_tool_result.
    let mut joined = p1["text"].as_str().unwrap().to_owned();
    let mut cur = p1;
    while cur["nextOffset"].is_number() {
        let req = json!({
            "id": "cont",
            "name": "read_tool_result",
            "input": {"reference": cur["reference"], "offset": cur["nextOffset"], "limit": 4096}
        });
        let r = continuation::read(&a, &cfg, &req).unwrap();
        cur = serde_json::from_str(r["content"].as_str().unwrap()).unwrap();
        joined += cur["text"].as_str().unwrap();
    }
    assert_eq!(joined, big_body);

    // 2. 15 parallel paginated tool calls in one turn (read_tool_result + read_spill + read_file)
    //    must stay within per_turn budget and NEVER recursively wrap read_tool_result or read_spill.
    let mut parallel_calls = Vec::new();
    for i in 0..5 {
        let rtr = json!({
            "partial": true,
            "reference": format!("tok-{i}"),
            "offset": 0,
            "nextOffset": 3000,
            "totalBytes": 10000,
            "text": "R".repeat(3000),
            "tool": "read_tool_result"
        })
        .to_string();
        parallel_calls.push(json!({
            "id": format!("rtr-{i}"),
            "name": "read_tool_result",
            "toolName": "read_tool_result",
            "input": {"reference": format!("tok-{i}"), "offset": 0},
            "status": "done",
            "result": rtr
        }));
    }
    for i in 0..5 {
        let spill = json!({
            "ok": true,
            "text": "S".repeat(3000),
            "bytes_read": 3000,
            "total_bytes": 12000,
            "next_offset": 3000
        })
        .to_string();
        parallel_calls.push(json!({
            "id": format!("spill-{i}"),
            "name": "read_spill",
            "toolName": "read_spill",
            "input": {"ref": "x", "offset": 0, "limit": 3000},
            "status": "done",
            "result": spill
        }));
    }
    for i in 0..5 {
        parallel_calls.push(json!({
            "id": format!("rf-{i}"),
            "name": "read_file",
            "toolName": "read_file",
            "input": {"path": format!("f{i}.txt")},
            "status": "done",
            "result": "F".repeat(3000)
        }));
    }
    let row_par = ledger::assistant(&a, &Reply::default(), true, &parallel_calls).unwrap();
    let msgs_par = model::render_row(&a, &cfg, &row_par).unwrap();
    let results = msgs_par[1]["content"].as_array().unwrap();
    assert_eq!(results.len(), 15);
    let total_ser: usize = results
        .iter()
        .map(|b| continuation::serialized_text_bytes(b["content"].as_str().unwrap()))
        .sum();
    assert!(total_ser <= per_turn, "total_ser={total_ser} > per_turn={per_turn}");
    // Verify read_tool_result kept original reference (no recursive wrapping) and accurate nextOffset.
    for i in 0..5 {
        let body: Value = serde_json::from_str(results[i]["content"].as_str().unwrap()).unwrap();
        assert_eq!(body["reference"], format!("tok-{i}"));
        let kept = body["text"].as_str().unwrap().len();
        assert_eq!(body["nextOffset"], kept);
    }
    // Verify read_spill kept native schema (not wrapped in read_tool_result) and accurate next_offset.
    for i in 5..10 {
        let body: Value = serde_json::from_str(results[i]["content"].as_str().unwrap()).unwrap();
        assert_eq!(body["ok"], true);
        assert!(body.get("reference").is_none());
        let kept = body["text"].as_str().unwrap().len();
        assert_eq!(body["bytes_read"], kept);
        assert_eq!(body["next_offset"], kept);
    }
    forget(&sid);
}

#[test]
fn resolve_output_clamps_conservatively_without_degenerating_to_null() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let sid = tracked_group(&core);
    let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    cfg.window = 100_000;
    cfg.provider = json!({
        "base_url": "https://api.anthropic.com",
        "models": [{"id": cfg.model, "max_output_tokens": 16_000}]
    });
    // candidate > localInput while local_remaining > 0: shrinks requestedMaxTokens, never null.
    let mut b = json!({
        "inputTokens": 90_000,
        "localInputTokens": 90_000,
        "candidateTokens": 98_500,
        "reservedOutputTokens": 16_000,
        "fits": true
    });
    cfg.resolve_output(&mut b, false);
    assert_eq!(b["requestedMaxTokens"], 1_500);
    assert_eq!(b["fits"], true);

    // Even when candidate >= window while local_remaining > 0, clamps to 1 instead of null.
    let mut b2 = json!({
        "inputTokens": 90_000,
        "localInputTokens": 90_000,
        "candidateTokens": 120_000,
        "reservedOutputTokens": 8_000,
        "fits": true
    });
    cfg.resolve_output(&mut b2, false);
    assert_eq!(b2["requestedMaxTokens"], 1);
}


