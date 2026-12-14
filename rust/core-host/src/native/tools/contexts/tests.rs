use super::*;
use crate::native::{fixture, store};
use std::io::Write;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("AliasAgent-sidecar-{}", new_id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn core(&self) -> Core {
        let core = fixture::core(&self.0);
        core.contexts.lock().unwrap().dispose = Some(success);
        core
    }
    fn released(&self) -> Vec<String> {
        let mut rows: Vec<_> = fs::read_to_string(self.0.join("released.txt"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        rows.sort();
        rows
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn success(root: &Path, handle: &str) -> RpcResult {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("released.txt"))?;
    writeln!(file, "{handle}")?;
    Ok(json!({"ok":true,"handle":handle,"disposed":true}))
}
fn refused(_: &Path, _: &str) -> RpcResult {
    Ok(json!({"ok":false,"code":"dispose_not_drained","error":"pending"}))
}
fn opened(core: &Core, sid: &str, member: Option<&str>) -> Lease {
    let lease = enter(core, sid, member, false).unwrap();
    lease.register(&core.root);
    lease
}
fn session(core: &Core, kind: &str, parent: Option<&str>) -> String {
    let sid = new_id();
    core.db.lock().unwrap().execute("INSERT INTO sessions(id,kind,created_at,updated_at,parent_session_id) VALUES(?,?,1,1,?)",rusqlite::params![sid,kind,parent]).unwrap();
    sid
}
async fn run(core: &Core, method: &str, p: Value) -> RpcResult {
    store::handle(core, method, &p).await.unwrap()
}

#[tokio::test]
async fn rc4_dispose_failure_keeps_database_and_context_until_retry() {
    let env = Temp::new();
    let core = env.core();
    let sid = session(&core, "single", None);
    drop(opened(&core, &sid, None));
    core.contexts.lock().unwrap().dispose = Some(refused);
    let p = json!({"sessionId":sid});
    let err = run(&core, "session.delete", p.clone()).await.unwrap_err();
    assert!(err.message.contains("dispose_not_drained"));
    let list = run(&core, "session.list", json!({})).await.unwrap();
    assert_eq!(list["sessions"][0]["id"], sid);
    assert!(enter(&core, &sid, None, true).is_ok());
    core.contexts.lock().unwrap().dispose = Some(success);
    run(&core, "session.delete", p.clone()).await.unwrap();
    let error = crate::native::tools::status(&core, "browser.screenshot", &p)
        .await
        .unwrap_err();
    assert!(error.message.contains("no_session"));
    assert_eq!(env.released(), vec![sid]);
    assert!(core.contexts.lock().unwrap().entries.is_empty());
}

#[tokio::test]
async fn rc4_member_edits_validate_before_release_and_only_close_affected_handle() {
    let env = Temp::new();
    let core = env.core();
    let sid = session(&core, "group", None);
    let cfg = json!({"agent_types":{"m":{"model":"M","provider":"p","tools":["read_file"],"max_context_tokens":200}},
        "providers":{"p":{"api_key":"placeholder","models":[{"id":"M","context_window":300}]}}});
    fs::write(&core.config, cfg.to_string()).unwrap();
    for member in ["a", "b"] {
        core.db.lock().unwrap().execute("INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'m',1)",[member,&sid]).unwrap();
        drop(opened(&core, &sid, Some(member)));
    }
    core.db
        .lock()
        .unwrap()
        .execute("UPDATE sessions SET owner_member_id='a' WHERE id=?", [&sid])
        .unwrap();
    let mut p = json!({"groupId":sid,"memberId":"a","name":"A2","expectedRevision":"stale"});
    assert_eq!(
        run(&core, "group.member.update", p.clone())
            .await
            .unwrap_err()
            .code,
        -32602
    );
    p["expectedRevision"] = Value::Null;
    let busy = chat::idle(&sid).unwrap();
    assert!(run(&core, "group.member.update", p.clone()).await.is_err());
    drop(busy);
    assert!(env.released().is_empty());
    let reply = run(&core, "group.member.update", p.clone()).await.unwrap();
    assert_eq!(reply["member"]["name"], "A2");
    assert_eq!(env.released(), vec![format!("{sid}::a")]);
    assert!(enter(&core, &sid, Some("b"), true).is_ok());
    p["memberId"] = json!("b");
    run(&core, "group.member.remove", p).await.unwrap();
    assert_eq!(
        env.released(),
        vec![format!("{sid}::a"), format!("{sid}::b")]
    );
    run(&core, "group.delete", json!({"groupId":sid}))
        .await
        .unwrap();
    assert_eq!(env.released().len(), 2);
}

#[tokio::test]
async fn rc4_delete_waits_for_cancelled_reader_and_releases_cascaded_contexts() {
    let env = Temp::new();
    let core = env.core();
    let sid = session(&core, "group", None);
    let child = session(&core, "single", Some(&sid));
    let lease = opened(&core, &child, None);
    drop(opened(&core, &sid, Some("a")));
    drop(opened(&core, &sid, Some("b")));
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = tokio::sync::oneshot::channel();
    let reader = tokio::spawn(async move {
        tokio::task::spawn_blocking(move || {
            let _lease = lease;
            started.send(()).unwrap();
            let _ = wait.blocking_recv();
        })
        .await
        .unwrap();
    });
    ready.await.unwrap();
    reader.abort();
    assert!(reader.await.unwrap_err().is_cancelled());
    let pending = run(&core, "group.delete", json!({"groupId":sid}));
    tokio::pin!(pending);
    tokio::select! {biased;
        result=&mut pending=>panic!("deleted before the real worker returned: {result:?}"),
        _=std::future::ready(())=>{}
    }
    assert!(env.released().is_empty());
    assert!(enter(&core, &child, None, true).is_err());
    release.send(()).unwrap();
    pending.await.unwrap();
    let mut expected = vec![child, format!("{sid}::a"), format!("{sid}::b")];
    expected.sort();
    assert_eq!(env.released(), expected);
    assert_eq!(
        core.db
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn rc4_shutdown_refuses_new_calls_drains_existing_and_is_idempotent() {
    let env = Temp::new();
    let core = env.core();
    let first = opened(&core, "single", None);
    let screenshot = enter(&core, "single", None, true).unwrap();
    drop(first);
    let pending = stop(&core);
    tokio::pin!(pending);
    tokio::select! {biased;
        result=&mut pending=>panic!("released an active screenshot: {result:?}"),
        _=std::future::ready(())=>{}
    }
    assert!(enter(&core, "other", None, false).is_err());
    assert!(enter(&core, "single", None, true).is_err());
    assert!(env.released().is_empty());
    drop(screenshot);
    pending.await.unwrap();
    stop(&core).await.unwrap();
    assert_eq!(env.released(), vec!["single"]);
}
