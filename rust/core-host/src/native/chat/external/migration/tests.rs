use super::*;
use crate::native::chat::tests::Scratch;
use std::io::Write;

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
