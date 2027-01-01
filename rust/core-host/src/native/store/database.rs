//! Schema changes run inside one SQLite transaction after a verified backup.
//! The caller already owns the exclusive lock for the entire data root.
use super::*;
use rusqlite::OpenFlags;
use std::fs;

pub(super) const VERSION: i64 = 37;
// v37 only adds evidence tables and replaces triggers transactionally.
// Never copy a v36 conversation store for this additive update.
const LEGACY_REWRITE:i64=36;
const SCHEMA: &str = include_str!("schema.sql");

pub fn open(root: &Path, config: &Path) -> Result<Connection, RpcError> {
    fs::create_dir_all(root)?;
    let path = root.join("aliasagent.db");
    let mut db = Connection::open(&path)?;
    db.busy_timeout(std::time::Duration::from_secs(10))?;
    let _: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))
        .and_then(|mode: String| {
            if mode.eq_ignore_ascii_case("wal") {
                Ok(mode)
            } else {
                db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
            }
        })?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "foreign_keys", true)?;
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if !(0..=VERSION).contains(&version) {
        return Err(internal(format!(
            "拒绝打开数据库 {}，版本 {version}，当前支持 {VERSION}",
            path.display()
        )));
    }
    if version==0 && db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%')",[],|r|r.get::<_,bool>(0))? {
        return Err(internal(format!("已有数据库缺少版本号，保留原文件：{}",path.display())));
    }
    let backup = if version > 0 && version < LEGACY_REWRITE {
        let folder = root
            .join("backups")
            .join(format!("v{version}-{}", new_id()));
        fs::create_dir_all(&folder)?;
        let snapshot = folder.join("aliasagent.db");
        let pending = folder.join("aliasagent.db.partial");
        // VACUUM INTO reads the WAL through SQLite, including uncheckpointed
        // commits. Never expose the final filename until the check succeeds.
        db.execute("VACUUM INTO ?1", [pending.to_string_lossy().as_ref()])?;
        let saved = Connection::open_with_flags(&pending, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let check: String = saved.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        let copied: i64 = saved.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if check != "ok" || copied != version {
            return Err(internal(format!(
                "迁移备份校验失败：{}，{check}，版本 {copied}",
                pending.display()
            )));
        }
        drop(saved);
        fs::rename(&pending, &snapshot)?;
        eprintln!(
            "[store] migration snapshot version={version} path={}",
            snapshot.display()
        );
        Some(snapshot)
    } else {
        None
    };
    if let Err(e) = initialize(&mut db, version) {
        let recovery = backup
            .map(|p| format!("。关闭应用后可从备份恢复：{}", p.display()))
            .unwrap_or_default();
        return Err(internal(format!(
            "打开数据库 {} 失败：{e}{recovery}",
            path.display()
        )));
    }
    if config.exists() {
        config::read(config)?;
    }
    Ok(db)
}

fn initialize(db: &mut Connection, version: i64) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    if version > 0 && version < LEGACY_REWRITE {
        upgrade(&tx, version)?;
    }
    if version < LEGACY_REWRITE {
        tx.execute_batch("DROP TRIGGER IF EXISTS revoke_member_work;
            DROP TRIGGER IF EXISTS revoke_workspace_work;
            DROP TRIGGER IF EXISTS notify_review;")?;
        tx.execute_batch(SCHEMA)?;
        if version > 0 && version < 26 {
            unify_chats(&tx)?;
        }
    }
    if version<VERSION {tx.pragma_update(None, "user_version", VERSION)?;}
    tx.execute_batch(include_str!("work_proof.sql"))?;
    // Already-current v36 roots also need the new tables and trigger definitions.
    // Keep immutable evidence separate from mutable projection eligibility.
    let needs_scope:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='history_scopes')",[],|r|r.get(0))?;
    tx.execute_batch(include_str!("history.sql"))?;
    if needs_scope {
        tx.execute_batch("INSERT INTO history_scopes
            SELECT DISTINCT sid,h.owner,attempt,e.run_id,e.request_id FROM history_heads h JOIN history_events e
            ON e.session_id=h.sid AND e.owner=h.owner AND e.attempt_id=h.attempt;")?;
    }
    if version>0 && version<37{
        tx.execute_batch(include_str!("history_migration.sql"))?;
    }
    tx.execute_batch("DROP TRIGGER IF EXISTS invalidate_summary_on_rename;")?;
    // Already-current profiles skip SCHEMA. Install the automatic work ledger
    // additively in the same initialization transaction as tool deliveries.
    tx.execute_batch("
-- Last-resort denial when even the assignment cannot be written.
-- This connection serves the whole core. Reopening always requires normal
-- startup revocation for these executions, with no pending-row exemption.
CREATE TEMP TABLE IF NOT EXISTS work_cleanup_blocked (
  execution TEXT PRIMARY KEY, sid TEXT NOT NULL, work TEXT NOT NULL,
  member TEXT NOT NULL, scope TEXT NOT NULL, terminate INTEGER NOT NULL DEFAULT 1
);
CREATE TEMP VIEW IF NOT EXISTS usable_work_grants AS
  SELECT g.execution,g.work,g.member,g.scope,g.step FROM main.work_grants g
  WHERE g.live=1 AND g.same_instance=1
    AND NOT EXISTS (SELECT 1 FROM work_cleanup_blocked b WHERE b.execution=g.execution);
CREATE TABLE IF NOT EXISTS work_cleanup_pending (
  sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  execution TEXT PRIMARY KEY REFERENCES work_grants(execution) ON DELETE CASCADE,
  work TEXT NOT NULL, member TEXT NOT NULL, client_send_id TEXT, step_id TEXT, attempt_id TEXT
);
CREATE TABLE IF NOT EXISTS automatic_work (
  sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  request_id TEXT NOT NULL, member TEXT NOT NULL, work TEXT NOT NULL,
  execution TEXT NOT NULL UNIQUE, ticket TEXT NOT NULL, delivered INTEGER,
  PRIMARY KEY(sid, request_id)
);
CREATE TABLE IF NOT EXISTS automatic_artifacts (
  execution TEXT NOT NULL REFERENCES automatic_work(execution) ON DELETE CASCADE,
  attachment TEXT NOT NULL, PRIMARY KEY(execution,attachment)
);
CREATE TABLE IF NOT EXISTS group_workspaces (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  mode TEXT NOT NULL,
  source_root TEXT NOT NULL,
  workspace_path TEXT NOT NULL,
  branch TEXT,
  base_ref TEXT,
  state TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  reclaimed_at INTEGER
);
")?;
    // Older pending records came exclusively from user skips. A normal
    // completion must never reopen an unreported formal assignment.
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('work_cleanup_pending') WHERE name='skipped')",
        [], |r| r.get::<_, bool>(0),
    )? {
        tx.execute_batch("ALTER TABLE work_cleanup_pending ADD COLUMN skipped
            INTEGER NOT NULL DEFAULT 1 CHECK(skipped IN (0,1))")?;
    }
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('work_cleanup_pending') WHERE name='end_reason')",
        [], |r| r.get::<_, bool>(0),
    )? {
        tx.execute_batch("ALTER TABLE work_cleanup_pending ADD COLUMN end_reason TEXT")?;
    }
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('sessions') WHERE name='workspace_isolation_enabled')",
        [], |r| r.get::<_, bool>(0),
    )? {
        tx.execute_batch("ALTER TABLE sessions ADD COLUMN workspace_isolation_enabled
            INTEGER NOT NULL DEFAULT 0 CHECK(workspace_isolation_enabled IN (0,1))")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS audio_versions(
      owner TEXT NOT NULL, anchor TEXT NOT NULL, version TEXT NOT NULL, info TEXT NOT NULL,
      wav BLOB NOT NULL, PRIMARY KEY(owner,anchor,version))")?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS audio_outputs(
      id TEXT PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
      sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
      owner TEXT NOT NULL, execution TEXT NOT NULL, version TEXT NOT NULL,
      mime TEXT NOT NULL, origins TEXT NOT NULL, sha TEXT NOT NULL, bytes INTEGER NOT NULL,
      UNIQUE(sid,owner,execution,version,mime,origins));
      CREATE INDEX IF NOT EXISTS audio_output_anchor ON audio_outputs(owner,mime,json_extract(origins,'$[0].audioId'))")?;
    // Additive for existing profiles. A pending receipt survives a failed first
    // delivery. Once attached, the message is the sole copy of its body.
    tx.execute_batch("CREATE TABLE IF NOT EXISTS tool_deliveries(
      token TEXT PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
      member TEXT, revision TEXT NOT NULL, run TEXT NOT NULL, call_id TEXT NOT NULL,
      tool TEXT NOT NULL, scope TEXT NOT NULL, body TEXT, message TEXT REFERENCES messages(id) ON DELETE CASCADE);
      CREATE INDEX IF NOT EXISTS delivery_source ON tool_deliveries(sid, member, run, call_id);")?;
    // Incremental caller-group lifecycle tables. Additive only: existing
    // v37 roots get the same tables and the immutable owner trigger here.
    tx.execute_batch("
CREATE TABLE IF NOT EXISTS caller_group_policies (
  caller TEXT PRIMARY KEY REFERENCES independent_callers(id) ON DELETE CASCADE,
  can_create_group INTEGER NOT NULL DEFAULT 0,
  can_archive_own_group INTEGER NOT NULL DEFAULT 0,
  max_active_groups INTEGER NOT NULL DEFAULT 20 CHECK(max_active_groups BETWEEN 1 AND 200),
  allowed_workspaces_json TEXT NOT NULL DEFAULT '[]',
  allowed_templates_json TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS session_ownership (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  created_by_caller_id TEXT NOT NULL REFERENCES independent_callers(id),
  created_at INTEGER NOT NULL
);
CREATE TRIGGER IF NOT EXISTS immutable_session_owner BEFORE UPDATE ON session_ownership
BEGIN SELECT RAISE(ABORT, 'immutable session owner'); END;
CREATE TABLE IF NOT EXISTS session_archives (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  archived_at INTEGER NOT NULL,
  archived_by_kind TEXT NOT NULL CHECK(archived_by_kind IN ('user', 'caller')),
  archived_by_id TEXT
);")?;
    // Group-level shared prompt fragments, ordered by position. Additive only:
    // already-current v37 roots receive the same table on reopen.
    tx.execute_batch("
CREATE TABLE IF NOT EXISTS prompt_group_fragments (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  scene_id TEXT NOT NULL,
  item_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  PRIMARY KEY (session_id, position)
);
CREATE TABLE IF NOT EXISTS external_direct_rooms (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  caller_id TEXT NOT NULL REFERENCES independent_callers(id),
  participant_id TEXT NOT NULL UNIQUE REFERENCES external_participants(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_external_direct_caller ON external_direct_rooms(caller_id);
CREATE TABLE IF NOT EXISTS caller_workspace_bindings (
  workspace_key TEXT PRIMARY KEY,
  workspace_path TEXT NOT NULL,
  caller_id TEXT NOT NULL UNIQUE REFERENCES independent_callers(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL
);")?;
    crate::native::video_jobs::ensure_schema(&tx)?;
    tx.execute(
        "UPDATE gateway_attempts SET status='interrupted' WHERE status='pending'",
        [],
    )?;
    // Unlike local writes, a video job has a separate durable remote receipt.
    // A restart ends its local watch without authorizing another submission.
    tx.execute("UPDATE work_audit SET decision='unknown' WHERE decision='started' AND tool='generate_video'",[])?;
    if version < 36 {
        tx.execute_batch("
          INSERT OR IGNORE INTO work_grants(execution,work,member,scope,claim_seq,live,ended,started_at)
          SELECT w.execution,w.id,w.runner,coalesce(w.request_id,''),(
            SELECT max(m.seq) FROM messages m WHERE m.session_id=w.sid AND m.visibility='work-event'
             AND json_extract(m.content,'$.action')='claim' AND json_extract(m.content,'$.workId')=w.id
             AND json_extract(m.content,'$.runner')=w.runner
          ),0,'core_restarted',w.updated FROM group_work w WHERE w.state IN ('active','stopping');
          UPDATE group_work SET state='open',runner=NULL,execution=NULL
            WHERE state='submitted' AND NOT EXISTS(SELECT 1 FROM automatic_work a WHERE a.work=group_work.id);
          UPDATE group_work SET state='failed' WHERE state='stopping' AND NOT EXISTS
            (SELECT 1 FROM work_audit a WHERE a.execution=group_work.execution AND decision='started');")?;
    }
    // A pending revocation can be retried after startup only while its exact
    // assignment is quarantined. All other revocations must succeed here.
    let revoke = "UPDATE work_grants SET live=0,ended='core_restarted'
        WHERE (live=1 OR EXISTS (SELECT 1 FROM work_audit a
              WHERE a.execution=work_grants.execution AND a.decision='started'))
          AND ?1 = EXISTS (
              SELECT 1 FROM work_cleanup_pending p JOIN group_work w ON w.id=p.work
              WHERE p.execution=work_grants.execution AND p.work=work_grants.work
                AND p.member=work_grants.member AND w.sid=p.sid AND w.runner=p.member
                AND w.execution=p.execution AND w.state='stopping')";
    tx.execute(revoke, [false])?;
    if let Err(err) = tx.execute(revoke, [true]) {
        if tx.is_autocommit() {
            return Err(err);
        }
        eprintln!("[store] grant remains quarantined until group.work.list: {err}");
    }
    tx.execute_batch("
        UPDATE group_work SET reason='core_restarted' WHERE state='stopping';
        UPDATE group_work SET state='cancelled',reason='interrupted'
          WHERE state IN ('active','submitted') AND EXISTS (SELECT 1 FROM automatic_work a WHERE a.work=group_work.id);")?;
    // No unfinished delivery can survive a worker generation change.
    tx.execute("UPDATE group_tasks SET status='interrupted',stop_reason='interrupted' WHERE status IN ('accepted','running')",[])?;
    tx.execute(
        "UPDATE send_receipts SET status='interrupted' WHERE status='accepted'",
        [],
    )?;
    cleanup_retired_boundary_triggers(&tx)?;
    tx.commit()
}

/// Drops obsolete `boundary_*` triggers left behind by the retired one-time
/// dev `legacy-maintenance` cleanup, strictly when `legacy_boundary.completed`
/// is already populated. Never touches non-`boundary_*` triggers or user rows.
fn cleanup_retired_boundary_triggers(tx: &Connection) -> rusqlite::Result<()> {
    let has_table: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='legacy_boundary')",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(());
    }
    let completed: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM legacy_boundary WHERE completed IS NOT NULL)",
        [],
        |r| r.get(0),
    )?;
    if !completed {
        return Ok(());
    }
    let mut stmt = tx.prepare(
        "SELECT name FROM sqlite_master WHERE type='trigger' AND name LIKE 'boundary_%'",
    )?;
    let names: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    for name in names {
        let escaped = name.replace('"', "\"\"");
        tx.execute(&format!("DROP TRIGGER IF EXISTS \"{escaped}\""), [])?;
    }
    Ok(())
}

// Only top-level chats participate. Child executions keep their original handle.
fn unify_chats(db: &Connection) -> rusqlite::Result<()> {
    let mut q =
        db.prepare("SELECT id FROM sessions WHERE parent_session_id IS NULL AND kind='single'")?;
    let singles = q
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    // An owner-only metadata change invalidates the old proofs via the edit trigger.
    // Keep the original proof (including nulls), verified on load against legacy rows.
    db.execute_batch("CREATE TEMP TABLE old_proofs AS SELECT id,source_proof FROM summary_nodes
      WHERE member_id IS NULL AND session_id IN (SELECT id FROM sessions WHERE parent_session_id IS NULL AND kind='single')")?;
    for id in singles {
        // Stable, domain-separated identity also resolves the original generated-image directory.
        let member = crate::native::resources::key(json!(["v26-owner", id]));
        db.execute("INSERT INTO group_members(id,group_session_id,name,template_name,overrides_json,created_at,external_thread_id,external_last_seq,legacy_until_seq)
             SELECT ?2,id,coalesce(nullif(trim(agent_type),''),'general'),coalesce(nullif(trim(agent_type),''),'general'),
             overrides_json,created_at,external_thread_id,external_last_seq,coalesce((SELECT max(seq) FROM messages WHERE session_id=?1),0)
             FROM sessions WHERE id=?1",params![id,member])?;
        db.execute("UPDATE messages SET author=?2,visibility=CASE
            WHEN tool_calls IS NOT NULL AND tool_calls NOT IN ('[]','null') OR trim(content)='' THEN 'private-to-author'
            ELSE visibility END WHERE session_id=?1 AND role='assistant'",params![id,member])?;
        db.execute(
            "UPDATE summary_nodes SET member_id=?2 WHERE session_id=?1 AND member_id IS NULL",
            params![id, member],
        )?;
        db.execute("UPDATE prompt_snapshots SET member_id=?2,recipient_key=?2,snapshot_json=json_set(snapshot_json,'$.memberId',?2)
            WHERE session_id=?1 AND recipient_key=''",params![id,member])?;
        db.execute(
            "UPDATE sessions SET kind='group',owner_member_id=?2,external_thread_id=NULL,
            external_last_seq=NULL,overrides_json=NULL WHERE id=?1",
            params![id, member],
        )?;
    }
    db.execute_batch("UPDATE summary_nodes SET source_proof=(SELECT source_proof FROM old_proofs WHERE id=summary_nodes.id)
        WHERE id IN (SELECT id FROM old_proofs);
        DROP TABLE old_proofs;
        UPDATE sessions SET owner_member_id=(SELECT CASE WHEN count(*)=1 THEN min(id) END FROM group_members
            WHERE group_session_id=sessions.id AND removed_at IS NULL)
        WHERE parent_session_id IS NULL AND kind='group' AND NOT EXISTS(
            SELECT 1 FROM group_members WHERE group_session_id=sessions.id AND removed_at IS NULL AND id=sessions.owner_member_id);")
}

fn upgrade(db: &Connection, old: i64) -> rusqlite::Result<()> {
    for (since, table, definition) in [
        (2, "messages", "tool_calls TEXT"),
        (3, "messages", "thinking_json TEXT"),
        (4, "messages", "seq INTEGER"),
        (4, "sessions", "tree_version INTEGER NOT NULL DEFAULT 0"),
        (5, "sessions", "dirty_since_seq INTEGER NOT NULL DEFAULT 0"),
        (6, "messages", "output_token_count INTEGER"),
        (7, "messages", "attachments TEXT"),
        (
            8,
            "sessions",
            "parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE",
        ),
        (9, "messages", "author TEXT"),
        (9, "messages", "visibility TEXT NOT NULL DEFAULT 'public'"),
        (9, "sessions", "kind TEXT NOT NULL DEFAULT 'single'"),
        (9, "sessions", "overrides_json TEXT"),
        (9, "summary_nodes", "member_id TEXT"),
        (
            10,
            "sessions",
            "reactions_enabled INTEGER NOT NULL DEFAULT 1",
        ),
        (11, "sessions", "max_reaction_rounds INTEGER"),
        (12, "sessions", "workspace TEXT"),
        (
            13,
            "sessions",
            "parallel_enabled INTEGER NOT NULL DEFAULT 0",
        ),
        (14, "sessions", "owner_member_id TEXT"),
        (15, "sessions", "external_thread_id TEXT"),
        (15, "sessions", "external_last_seq INTEGER"),
        (15, "group_members", "external_thread_id TEXT"),
        (15, "group_members", "external_last_seq INTEGER"),
        (16, "messages", "display_parts TEXT"),
        (20, "summary_nodes", "source_proof TEXT"),
        (23, "work_events", "turn_key TEXT"),
        (23, "work_events", "action TEXT"),
        (24, "group_work", "acceptance TEXT"),
        (25, "group_work", "request_id TEXT"),
        (26, "group_members", "history_after_seq INTEGER"),
        (26, "group_members", "legacy_until_seq INTEGER"),
        (26, "group_work", "published_seq INTEGER"),
        (30, "sessions", "auto_title INTEGER NOT NULL DEFAULT 0"),
        (
            27,
            "sessions",
            "parent_group_id TEXT REFERENCES sessions(id) ON DELETE RESTRICT",
        ),
    ] {
        if old >= since {
            continue;
        }
        // Some early databases lack group or summary tables. They receive
        // the current definitions, including these columns, from schema.sql.
        let col = definition.split_whitespace().next().unwrap();
        let (columns, exists): (i64, bool) = db.query_row(
            "SELECT count(*),coalesce(max(name=?2),0) FROM pragma_table_info(?1)",
            [table, col],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if exists
            || (columns == 0
                && matches!(
                    table,
                    "sessions" | "group_members" | "summary_nodes" | "work_events" | "group_work"
                ))
        {
            continue;
        }
        db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {definition}"))?;
    }
    if old < 4 {
        db.execute("UPDATE messages SET seq=rowid WHERE seq IS NULL", [])?;
    }
    if old < 9 {
        db.execute_batch("DROP INDEX IF EXISTS idx_summary_nodes_span; DROP INDEX IF EXISTS idx_summary_nodes_leaf_owner;")?;
    }
    if old < 10 {
        db.execute(
            "UPDATE sessions SET reactions_enabled=0 WHERE kind='group'",
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod boundary_cleanup_tests {
    use super::*;

    #[test]
    fn retired_boundary_triggers_dropped_only_when_completed_preserving_chats() {
        let dir = std::env::temp_dir().join(format!("aliasagent-boundary-test-{}", new_id()));
        let config = dir.join("config.json");
        let db = open(&dir, &config).unwrap();
        // Seed a real session + message and install both completed=NULL legacy_boundary and boundary_* triggers
        db.execute(
            "INSERT INTO sessions(id,title,kind,created_at,updated_at) VALUES('s1','Keep Chat','group',1,1)",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO messages(id,session_id,role,content,created_at,seq,visibility) VALUES('m1','s1','user','hello',1,1,'public')",
            [],
        )
        .unwrap();
        db.execute_batch(
            "CREATE TABLE legacy_boundary(singleton INTEGER PRIMARY KEY, created INTEGER NOT NULL, completed INTEGER);
             INSERT INTO legacy_boundary(singleton, created, completed) VALUES(1, 100, NULL);
             CREATE TRIGGER boundary_sessions_u AFTER UPDATE ON sessions BEGIN SELECT 1; END;
             CREATE TRIGGER boundary_messages_i AFTER INSERT ON messages BEGIN SELECT 1; END;",
        )
        .unwrap();
        drop(db);

        // When completed IS NULL, boundary_* triggers MUST be preserved
        let db = open(&dir, &config).unwrap();
        let remaining_null: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name LIKE 'boundary_%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining_null, 2);
        let non_boundary_before: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name NOT LIKE 'boundary_%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(non_boundary_before > 0);
        // Mark completed IS NOT NULL and reopen
        db.execute("UPDATE legacy_boundary SET completed=200 WHERE singleton=1", [])
            .unwrap();
        drop(db);

        let db = open(&dir, &config).unwrap();
        let remaining_done: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name LIKE 'boundary_%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(remaining_done, 0);
        let non_boundary_after: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name NOT LIKE 'boundary_%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(non_boundary_after, non_boundary_before);
        // User chat rows & audit table remain untouched
        assert_eq!(
            db.query_row("SELECT count(*) FROM sessions WHERE id='s1'", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_row("SELECT content FROM messages WHERE id='m1'", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "hello"
        );
        assert_eq!(
            db.query_row("SELECT completed FROM legacy_boundary WHERE singleton=1", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            200
        );
        drop(db);

        // Reopen again to confirm idempotency
        let db = open(&dir, &config).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='trigger' AND name LIKE 'boundary_%'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap(),
            0
        );
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }
}
