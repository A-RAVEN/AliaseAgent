use super::*;
use crate::native::fixture;
use std::fs;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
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
        fs::remove_dir_all(&self.0).unwrap()
    }
}

fn tracked_group(core: &Core) -> String {
    let group = new_id();
    {
        let conn = db(core).unwrap();
        conn.execute(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?1,'group',1,1)",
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

fn with_events(scratch: &Scratch) -> (Core, tokio::sync::mpsc::Receiver<Vec<u8>>) {
    let (core, frames) = fixture::with_pipe(&scratch.0);
    core.peers.lock().unwrap().insert(
        1,
        crate::native::Peer {
            compact: true,
            device: None,
            pending: Arc::new(tokio::sync::Semaphore::new(1)),
        },
    );
    (core, frames)
}

pub(super) struct SingleDisplay {
    pub turn: Turn,
    frames: tokio::sync::mpsc::Receiver<Vec<u8>>,
    _scratch: Scratch,
}

impl SingleDisplay {
    pub async fn new() -> Self {
        let scratch = Scratch::new();
        let (core, frames) = with_events(&scratch);
        let created = store::handle(&core, "session.create", &json!({}))
            .await
            .unwrap()
            .unwrap();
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
    let created = store::handle(&core, "session.create", &json!({}))
        .await
        .unwrap()
        .unwrap();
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
async fn default_session_reaches_projected_model_request_and_replays_receipt() {
    let scratch = Scratch::new();
    let core = fixture::core(&scratch.0);
    let created = store::handle(&core, "session.create", &json!({}))
        .await
        .unwrap()
        .unwrap();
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
            .fit(&cfg, &system, &mut messages, &defs, None)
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
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES(?,'group',1,1)",
            [&sid],
        )
        .unwrap();
    for member in ["A", "B"] {
        db(&core).unwrap().execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'general',1)",params![member,sid]).unwrap();
    }
    let id = crate::native::resources::import_local(&core, &sid, Some("B"), &file).unwrap();
    let cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
    let mut turn = Turn::begin(&core, &sid, json!({"memberId":"A","visibilitySeq":1})).unwrap();
    let call = json!({"name":"read_image","input":{"path":format!("attachment:{id}")}});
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
        INSERT INTO sessions(id,created_at,updated_at) VALUES ('first',0,0),('second',0,0);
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
