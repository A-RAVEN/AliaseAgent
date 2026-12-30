use super::*;
use crate::native::chat::tests::Scratch;
use std::io::Write;
use base64::{Engine,engine::general_purpose::STANDARD};

fn worker_replies(core: &Core, run: &Value, messages: Vec<Value>) {
    let end = messages.len() + 1;
    for (index, message) in messages.into_iter().enumerate() {
        core.event(json!({"generation":core.generation,"run":run,"sequence":index+1,
            "event":{"kind":"message","frame":STANDARD.encode(format!("{}\n",message)),"message":message}}));
    }
    core.event(json!({"generation":core.generation,"run":run,"sequence":end,"event":{"kind":"complete"}}));
}

fn calls(rx: &mut tokio::sync::mpsc::Receiver<crate::native::output::Frame>) -> Vec<String> {
    let mut methods = vec![];
    while let Ok(frame) = rx.try_recv() {
        let frame: Value = serde_json::from_slice(&frame).unwrap();
        if frame["action"] == "write" {
            methods.push(frame["payload"]["message"]["method"].as_str().unwrap().to_string());
        }
    }
    methods
}

#[tokio::test]
async fn codex_storage_guarded_delivery_and_archive_counts() {
    use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
    for failure in ["wrong-path", "cancelled", "watermark", "changed", "cancel-read", "none"] {
        let fixture = SingleDisplay::new().await;
        let mut core = fixture.turn.core.clone();
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        cfg.provider = json!({"kind":"codex"});
        let id = new_id();
        let scratch = Scratch::new();
        let (desktop, index, home, source) = seed(&scratch.0, &id, "aliasagent");
        let original = fs::read(&source).unwrap();
        let import = Migration::copy(&desktop, &index, &home, &id).unwrap().unwrap();
        let target = import.target.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        core.tx = tx;
        if matches!(failure, "changed" | "cancel-read" | "none") {
            bind(&index.join("codex-state"), &id, &target);
            File::options().append(true).open(&target).unwrap().write_all(b"continuation").unwrap();
            if failure == "changed" {
                File::options().append(true).open(&source).unwrap().write_all(b"other").unwrap();
            }
            let before = (fs::read(&source).unwrap(), fs::read(&target).unwrap());
            let server = Server::protocol_test(&core);
            let start: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let respond = async {
                let read: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
                assert_eq!(read["payload"]["message"]["method"], "thread/read");
                if failure == "cancel-read" {
                    turn.state.active.lock().unwrap().get("A").unwrap().send(true).unwrap();
                }
                worker_replies(&core, &start["run"], vec![
                    json!({"id":1,"result":{"thread":{"id":id,"path":source}}}),
                    json!({"id":2,"result":{}}),
                ]);
            };
            let (outcome, ()) = tokio::join!(import.archive_with(&turn, server), respond);
            assert_eq!(outcome.is_ok(), failure == "none");
            if failure == "cancel-read" { assert_eq!(outcome.unwrap_err().message, "cancelled"); }
            let expected = if failure == "none" { vec!["thread/archive"] } else { vec![] };
            assert_eq!(calls(&mut rx), expected);
            assert_eq!(before, (fs::read(&source).unwrap(), fs::read(&target).unwrap()));
        } else {
            db(&core).unwrap().execute("UPDATE group_members SET external_thread_id=?1, external_last_seq=3 WHERE id='A'", [&id]).unwrap();
            let mut server = Server::protocol_migration(&core, home, import);
            let start: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let returned = if failure == "wrong-path" { &source } else { &target };
            worker_replies(&core, &start["run"], vec![
                json!({"id":1,"result":{"thread":{"id":id,"path":returned},"sandbox":{"type":"readOnly"}}}),
                json!({"id":2,"result":{"turn":{"id":"t"}}}),
                json!({"method":"item/agentMessage/delta","params":{"threadId":id,"turnId":"t","itemId":"i","delta":"ok"}}),
                json!({"method":"turn/completed","params":{"threadId":id,"turn":{"id":"t","status":"completed"}}}),
            ]);
            let guard = Guard::register(&turn, &cfg, &json!([]));
            let opened = open_thread(&mut server, &cfg, "", Some(&id), false, true, &guard).await;
            if failure == "wrong-path" {
                assert!(opened.is_err());
            } else {
                let opened = opened.unwrap();
                assert_eq!(opened.id, id);
                assert!(!opened.fresh);
                assert!(!opened.recovered);
                if failure == "cancelled" {
                    turn.state.active.lock().unwrap().get("A").unwrap().send(true).unwrap();
                } else {
                    db(&core).unwrap().execute_batch("CREATE TRIGGER fail_save BEFORE UPDATE OF external_last_seq ON group_members BEGIN SELECT RAISE(ABORT,'watermark'); END;").unwrap();
                }
                let delivery = Delivery { previous:Some(id.clone()), watermark:Some(11), thread:Some(id.clone()),
                    retry:false, bootstrap:"full".into(), increment:"delta".into(), trigger_seq: None };
                let outcome = deliver(&turn, &cfg, &mut Meter::default(), &mut model::Attempt::default(),
                    delivery, vec![], (Runner::Codex(server), guard, ThreadOpen{ id: id.clone(), fresh: false, recovered: false })).await;
                assert!(outcome.is_err());
                if failure == "watermark" {
                    assert!(outcome.err().unwrap().message.contains("watermark"));
                }
            }
            let expected = if failure == "watermark" { vec!["thread/resume","turn/start"] } else { vec!["thread/resume"] };
            assert_eq!(calls(&mut rx), expected);
            let saved: (String,i64) = db(&core).unwrap().query_row(
                "SELECT external_thread_id,external_last_seq FROM group_members WHERE id='A'",[],
                |r| Ok((r.get(0)?,r.get(1)?))).unwrap();
            assert_eq!(saved, (id,3));
            assert_eq!(fs::read(source).unwrap(), original);
            assert_eq!(fs::read(target).unwrap(), original);
        }
        turn.finish();
    }
}

fn bind(dir: &Path, id: &str, path: &Path) {
    let db = Connection::open(dir.join("state_5.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,archived INTEGER);",
    )
    .unwrap();
    db.execute(
        "INSERT INTO threads VALUES(?,?,0)",
        params![id, path.to_str()],
    )
    .unwrap();
}

fn seed(root: &Path, id: &str, creator: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let desktop = root.join("user");
    let sessions = desktop.join("sessions/2026/12/17");
    fs::create_dir_all(&sessions).unwrap();
    let source = sessions.join(format!("rollout-2026-12-17T00-00-00-{id}.jsonl"));
    fs::write(
        &source,
        format!(
            "{}\n",
            json!({"type":"session_meta","payload":{"id":id,"originator":creator}})
        ),
    )
    .unwrap();
    let home = storage::child(root, "codex").unwrap();
    let index = storage::member(root, "member").unwrap();
    storage::child(&index, "codex-state").unwrap();
    bind(&index, id, &source);
    (desktop, index, home, source)
}

#[test]
fn codex_storage_directory_redirect_is_not_a_fresh_rollout() {
    let tmp = Scratch::new();
    let home = storage::child(&tmp.0, "codex").unwrap();
    let outside = storage::child(&tmp.0, "unrelated").unwrap();
    let link = home.join("sessions");
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&outside, &link).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let id = new_id();
    let path = link.join(format!("2026/12/17/rollout-2026-12-17T00-00-00-{id}.jsonl"));
    assert!(verify_location(&home, &json!({"id":id,"path":path}), true).is_err());
    assert!(storage::child(&home, "sessions").is_err());
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
}

#[test]
fn codex_storage_unchanged_verified_source_only_after_continuation() {
    let tmp = Scratch::new();
    let id = new_id();
    let (desktop, index, home, source) = seed(&tmp.0, &id, "aliasagent");
    assert!(
        Migration::copy(&desktop, &index, &home, &new_id())
            .unwrap()
            .is_none()
    );
    let import = Migration::copy(&desktop, &index, &home, &id)
        .unwrap()
        .unwrap();
    let saved = fs::read(&source).unwrap();
    assert_eq!(fs::read(&import.target).unwrap(), saved);
    assert!(
        import
            .verify(&json!({"id":id,"path":source}), false)
            .is_err()
    );
    assert!(
        import
            .verify(&json!({"id":"another","path":import.target}), false)
            .is_err()
    );
    assert!(
        import
            .verify(&json!({"id":id,"path":import.target}), false)
            .is_ok()
    );
    assert!(!import.can_archive().unwrap());
    bind(&index.join("codex-state"), &id, &import.target);
    assert!(!import.can_archive().unwrap());
    File::options()
        .append(true)
        .open(&import.target)
        .unwrap()
        .write_all(b"next-turn\n")
        .unwrap();
    assert!(import.can_archive().unwrap());
    let again = Migration::copy(&desktop, &index, &home, &id)
        .unwrap()
        .unwrap();
    assert!(again.can_archive().unwrap());
    assert_eq!(fs::read(&source).unwrap(), saved);
    File::options()
        .append(true)
        .open(&source)
        .unwrap()
        .write_all(b"user-edit\n")
        .unwrap();
    assert!(!again.can_archive().unwrap());
    assert!(Migration::copy(&desktop, &index, &home, &id).is_err());
    assert!(fs::read(&import.target).unwrap().ends_with(b"next-turn\n"));
}

#[test]
fn codex_storage_personal_or_redirected_source_remains_untouched() {
    let tmp = Scratch::new();
    let id = new_id();
    let (desktop, index, home, source) = seed(&tmp.0, &id, "desktop");
    let bytes = fs::read(&source).unwrap();
    assert!(Migration::copy(&desktop, &index, &home, &id).is_err());
    assert!(!home.join("sessions").exists());
    let alternate = storage::child(&tmp.0, "another").unwrap();
    assert!(
        Migration::copy(&alternate, &index, &home, &id)
            .unwrap()
            .is_none()
    );
    assert_eq!(bytes, fs::read(&source).unwrap());
}

#[test]
fn codex_storage_v26_index_and_alias_guard() {
    let tmp = Scratch::new();
    let id = new_id();
    let (desktop, legacy, home, source) = seed(&tmp.0, &id, "aliasagent");
    let new = storage::member(&tmp.0, "new").unwrap();
    let state = storage::child(&new, "codex-state").unwrap();
    let migration = Migration::resolve(&desktop, &new, Some(&legacy), &home, &id)
        .unwrap()
        .unwrap();
    assert!(!migration.can_archive().unwrap());
    bind(&state, &id, &migration.target);
    File::options()
        .append(true)
        .open(&migration.target)
        .unwrap()
        .write_all(b"continued")
        .unwrap();
    assert!(migration.can_archive().unwrap());
    let target = json!({"id":id,"path":migration.target});
    assert!(verify_location(&home, &target, false).is_ok());
    assert!(verify_location(&home, &json!({"path":source,"id":id}), false).is_err());
    fs::hard_link(&migration.target, tmp.0.join("alias")).unwrap();
    assert!(verify_location(&home, &target, false).is_err());
    assert!(Migration::resolve(&desktop, &new, Some(&legacy), &home, &id).is_err());
    assert!(migration.can_archive().is_err());
}

#[test]
fn codex_storage_missing_is_distinct_from_unproven_or_conflicting() {
    let tmp = Scratch::new();
    let id = new_id();
    let (desktop, legacy, home, source) = seed(&tmp.0, &id, "aliasagent");
    let current = storage::member(&tmp.0, "current").unwrap();
    let state = storage::child(&current, "codex-state").unwrap();
    assert!(Migration::resolve(&desktop, &current, None, &home, &id).is_err());
    let target = home.join(source.strip_prefix(&desktop).unwrap());
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::copy(&source, &target).unwrap();
    File::options()
        .append(true)
        .open(&target)
        .unwrap()
        .write_all(b"unproven")
        .unwrap();
    assert!(Migration::resolve(&desktop, &current, Some(&legacy), &home, &id).is_err());
    fs::remove_file(&target).unwrap();
    bind(&state, &id, &target);
    assert!(
        Migration::resolve(&desktop, &current, None, &home, &id)
            .unwrap()
            .is_none()
    );
    assert!(source.is_file());
}
