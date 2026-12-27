//! The one-time boundary belongs to the dev profile. No management RPC can
//! grant consent, move the boundary or bypass native confirmation.
use super::*;
mod review;
#[cfg(all(windows, debug_assertions, feature = "legacy-maintenance"))]
pub(in crate::native) use review::maintain;
pub(in crate::native) use review::open;

fn development(core: &Core) -> bool {
    core.profile == "dev"
        && core.config == core.root.join("config.json")
        && review::identity(core).is_ok()
        && !core.program.join("release-manifest.json").exists()
        && core.program.join("rust/core-host/Cargo.toml").is_file()
        && std::env::var_os("USERPROFILE").is_some_and(|home| {
            let expected = PathBuf::from(home).join(".aliasagent-dev");
            expected
                .canonicalize()
                .is_ok_and(|root| core.root.canonicalize().ok() == Some(root))
        })
}

pub(in crate::native) fn initialize(core: &Core) -> Result<(), RpcError> {
    if development(core) {
        freeze(core, &mut *db(core)?)?;
    }
    Ok(())
}

fn freeze(core: &Core, conn: &mut Connection) -> Result<(), RpcError> {
    let tx = conn.transaction()?;
    crate::native::video_jobs::ensure(&tx)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS legacy_boundary(
      singleton INTEGER PRIMARY KEY CHECK(singleton=1),created INTEGER NOT NULL,completed INTEGER);
      CREATE TABLE IF NOT EXISTS legacy_scope(
      sid TEXT PRIMARY KEY,category TEXT NOT NULL,changed INTEGER NOT NULL DEFAULT 0);",
    )?;
    if tx.execute(
        "INSERT OR IGNORE INTO legacy_boundary(singleton,created) VALUES(1,?)",
        [now_ms()],
    )? == 1
    {
        tx.execute("INSERT INTO legacy_scope(sid,category) SELECT id,
            CASE WHEN parent_session_id IS NOT NULL THEN 'run' WHEN parent_group_id IS NOT NULL THEN 'child'
            WHEN kind='group' THEN 'group' ELSE 'single' END FROM sessions",[])?;
    }
    // Keep a tombstone for a removed session. New roots are never enrolled.
    for (table, column) in [
        ("sessions", "id"),
        ("sessions", "parent_group_id"),
        ("sessions", "parent_session_id"),
        ("group_members", "group_session_id"),
        ("messages", "session_id"),
        ("summary_nodes", "session_id"),
        ("gateway_attempts", "session_id"),
        ("history_events", "session_id"),
        ("group_work", "sid"),
        ("group_tasks", "group_id"),
        ("group_create_receipts", "group_id"),
        ("work_events", "sid"),
        ("work_policy", "sid"),
        ("work_reviews", "sid"),
        ("automatic_work", "sid"),
        ("tool_deliveries", "sid"),
        ("prompt_common_notes", "session_id"),
        ("prompt_snapshots", "session_id"),
        ("group_readers", "sid"),
        ("history_restricted", "sid"),
        ("history_heads", "sid"),
        ("summary_legacy_ranges", "sid"),
        ("history_bytes", "session_id"),
        ("history_materials", "sid"),
        ("history_messages", "sid"),
        ("summary_inputs", "session_id"),
        ("compaction_parts", "session_id"),
        ("context_retention", "session_id"),
        ("delegation_audit", "source"),
        ("delegation_audit", "target"),
        ("work_audit", "sid"),
        ("send_receipts", "session_id"),
        ("group_activities", "group_id"),
        ("group_task_evidence", "group_id"),
        ("group_briefs", "sid"),
        ("videos", "session_id"),
        ("videos", "draft_group"),
        ("video_uploads", "group_id"),
        ("delegations", "source"),
        ("delegations", "target"),
        ("external_participants", "target"),
        ("external_participants", "source"),
        ("caller_receipts", "target"),
        ("audio_outputs", "sid"),
        ("video_jobs", "sid"),
    ] {
        if !tx.table_exists(None, table)? {
            continue;
        }
        for (op, refs) in [("insert", "NEW"), ("delete", "OLD"), ("update", "OLD,NEW")] {
            let ids = refs
                .split(',')
                .map(|r| format!("{r}.{column}"))
                .collect::<Vec<_>>()
                .join(",");
            tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS boundary_{table}_{column}_{op}
               AFTER {op} ON {table} BEGIN UPDATE legacy_scope SET changed=1 WHERE changed=0 AND sid IN ({ids}); END;"))?;
        }
    }
    for (table, key, lookup) in [
        (
            "audio_versions",
            "anchor",
            "SELECT coalesce(session_id,draft_group) FROM videos WHERE id",
        ),
        (
            "participation_events",
            "participant",
            "SELECT target FROM external_participants WHERE id",
        ),
        ("work_grants", "work", "SELECT sid FROM group_work WHERE id"),
        (
            "video_job_events",
            "job",
            "SELECT sid FROM video_jobs WHERE id",
        ),
        (
            "summary_originals",
            "node",
            "SELECT session_id FROM summary_nodes WHERE id",
        ),
        (
            "work_proofs",
            "audit",
            "SELECT sid FROM work_audit WHERE seq",
        ),
        ("work_goals", "work", "SELECT sid FROM group_work WHERE id"),
        (
            "work_proof_identity",
            "audit",
            "SELECT sid FROM work_audit WHERE seq",
        ),
        (
            "work_read_receipts",
            "audit",
            "SELECT sid FROM work_audit WHERE seq",
        ),
        (
            "work_retry_evidence",
            "work",
            "SELECT sid FROM group_work WHERE id",
        ),
        (
            "history_labels",
            "message",
            "SELECT session_id FROM messages WHERE id",
        ),
        (
            "automatic_artifacts",
            "execution",
            "SELECT sid FROM automatic_work WHERE execution",
        ),
        (
            "work_reports",
            "execution",
            "SELECT w.sid FROM group_work w JOIN work_grants g ON g.work=w.id WHERE g.execution",
        ),
        (
            "summary_dependencies",
            "node_id",
            "SELECT session_id FROM summary_nodes WHERE id",
        ),
        (
            "summary_dependencies",
            "source_id",
            "SELECT session_id FROM summary_nodes WHERE id",
        ),
        (
            "context_sources",
            "node_id",
            "SELECT session_id FROM summary_nodes WHERE id",
        ),
    ] {
        for (op, alias) in [
            ("INSERT", "NEW"),
            ("DELETE", "OLD"),
            ("UPDATE", "OLD"),
            ("UPDATE", "NEW"),
        ] {
            tx.execute_batch(&format!("CREATE TRIGGER IF NOT EXISTS boundary_{table}_{key}_{op}_{alias}
             AFTER {op} ON {table} BEGIN UPDATE legacy_scope SET changed=1 WHERE changed=0 AND sid IN ({lookup}={alias}.{key});END;"))?;
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS legacy_residue(
       path TEXT PRIMARY KEY,digest TEXT NOT NULL
    );",
    )?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS legacy_inventory(path TEXT PRIMARY KEY,digest TEXT NOT NULL);
       CREATE TABLE IF NOT EXISTS legacy_inventory_state(singleton INTEGER PRIMARY KEY CHECK(singleton=1),stage TEXT NOT NULL);")?;
    if tx.execute(
        "INSERT OR IGNORE INTO legacy_inventory_state VALUES(1,'frozen')",
        [],
    )? == 1
    {
        // On upgrade of a pre-inventory boundary, file timestamps and
        // membership must independently predate the original boundary.
        let result = review::freeze_files(core, &tx);
        if result.is_err() {
            tx.execute("UPDATE legacy_inventory_state SET stage='unknown'", [])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(super) fn preview(core: &Core, p: &Value) -> RpcResult {
    if !development(core) || !p.as_object().is_some_and(|v| v.is_empty()) {
        return Err(invalid("仅本机开发版可预览旧记录范围，不接受任何操作参数"));
    }
    review::preview(core)
}
fn counts(conn: &Connection, generation: &str) -> RpcResult {
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    let active:i64=conn.query_row("SELECT count(*) FROM legacy_scope l WHERE
       EXISTS(SELECT 1 FROM gateway_attempts a WHERE a.session_id=l.sid AND a.status='pending')
       OR EXISTS(SELECT 1 FROM work_grants a JOIN group_work w ON w.id=a.work WHERE w.sid=l.sid AND a.live=1)
       OR EXISTS(SELECT 1 FROM group_work w WHERE w.sid=l.sid AND w.state IN ('active','stopping'))
       OR EXISTS(SELECT 1 FROM group_tasks g WHERE g.group_id=l.sid AND g.status IN ('accepted','running'))
       OR EXISTS(SELECT 1 FROM work_audit w WHERE w.sid=l.sid AND w.decision IN ('started','unknown'))
       OR EXISTS(SELECT 1 FROM group_briefs b WHERE b.sid=l.sid AND b.state='pending' AND b.generation=?1)
       OR EXISTS(SELECT 1 FROM video_uploads u WHERE u.group_id=l.sid)",[generation],|r|r.get(0))?;
    let jobs = if conn.table_exists(None, "video_jobs")? {
        count(
            "SELECT count(*) FROM video_jobs JOIN legacy_scope USING(sid) WHERE status NOT IN ('ready','failed','cancelled')",
        )?
    } else {
        0
    };
    let links=count("SELECT count(*) FROM sessions s LEFT JOIN legacy_scope l ON s.id=l.sid
       WHERE l.sid IS NULL AND (s.parent_session_id IN (SELECT sid FROM legacy_scope) OR s.parent_group_id IN (SELECT sid FROM legacy_scope))")?;
    let cross=count("WITH scope AS (SELECT sid FROM legacy_scope),links AS (
        SELECT source,target FROM delegations UNION ALL SELECT source,target FROM external_participants
        UNION ALL SELECT source,target FROM delegation_audit)
        SELECT count(*) FROM links WHERE source IS NOT NULL AND target IS NOT NULL AND source<>'@caller'
        AND source IN (SELECT id FROM sessions) AND target IN (SELECT id FROM sessions)
        AND ((source IN scope)<>(target IN scope))")?;
    // A row can reference more than one owning table. Check both sides
    // before cascading, because foreign_key_check cannot detect a lost row.
    let cross=cross+count("WITH scope AS (SELECT sid FROM legacy_scope), links(a,b) AS (
      SELECT t.sid,m.session_id FROM tool_deliveries t JOIN messages m ON t.message=m.id
      UNION ALL SELECT p.session_id,g.session_id FROM compaction_parts p JOIN gateway_attempts g ON g.attempt_id=p.attempt_id
      UNION ALL SELECT a.sid,coalesce(v.session_id,v.draft_group,'') FROM audio_outputs a JOIN videos v ON v.id=a.id
      UNION ALL SELECT r.session_id,m.group_session_id FROM context_retention r JOIN group_members m ON m.id=r.member_id
      UNION ALL SELECT a.group_id,m.group_session_id FROM group_activities a JOIN group_members m ON m.id=a.member_id
      UNION ALL SELECT p.session_id,m.group_session_id FROM prompt_snapshots p JOIN group_members m ON m.id=p.member_id
      UNION ALL SELECT e.session_id,b.session_id FROM history_events e JOIN history_bytes b ON e.payload=b.id
      UNION ALL SELECT a.session_id,b.session_id FROM summary_nodes a JOIN summary_nodes b ON a.parent_id=b.id
      UNION ALL SELECT a.session_id,b.session_id FROM summary_dependencies d JOIN summary_nodes a ON a.id=d.node_id JOIN summary_nodes b ON b.id=d.source_id
      UNION ALL SELECT coalesce(v.session_id,v.draft_group,''),m.session_id FROM videos v JOIN messages m ON m.id=v.message_id
      UNION ALL SELECT session_id,draft_group FROM videos WHERE session_id IS NOT NULL AND draft_group IS NOT NULL)
      SELECT count(*) FROM links WHERE (a IN scope)<>(b IN scope)")?;
    let mixed = count(
        "WITH scope AS (SELECT sid FROM legacy_scope),
        media AS (SELECT id FROM videos WHERE session_id IN scope OR draft_group IN scope)
        SELECT count(*) FROM audio_versions v,json_each(v.info,'$.origins') o
        WHERE (v.anchor IN media)<>(json_extract(o.value,'$.audioId') IN media)",
    )?;
    Ok(json!({
        "crossLinks":cross,"mixedAudio":mixed,
        "residue":count("SELECT count(*) FROM legacy_residue")?,
        "frozenAt":count("SELECT created FROM legacy_boundary")?,
        "completed":count("SELECT completed IS NOT NULL FROM legacy_boundary")?!=0,
        "groups":count("SELECT count(*) FROM legacy_scope WHERE category='group'")?,
        "children":count("SELECT count(*) FROM legacy_scope WHERE category='child'")?,
        "singles":count("SELECT count(*) FROM legacy_scope WHERE category='single'")?,
        "runs":count("SELECT count(*) FROM legacy_scope WHERE category='run'")?,
        "remaining":count("SELECT count(*) FROM sessions JOIN legacy_scope ON sid=id")?,
        "excluded":count("SELECT count(*) FROM sessions WHERE id NOT IN (SELECT sid FROM legacy_scope)")?,
        "changed":count("SELECT count(*) FROM legacy_scope WHERE changed<>0")?,
        "messages":count("SELECT count(*) FROM messages JOIN legacy_scope ON sid=session_id")?,
        "summaries":count("SELECT count(*) FROM summary_nodes JOIN legacy_scope ON sid=session_id")?,
        "requests":count("SELECT count(*) FROM gateway_attempts JOIN legacy_scope ON sid=session_id")?,
        "attachments":count("SELECT count(*) FROM messages JOIN legacy_scope ON sid=session_id WHERE attachments NOT IN ('','[]','null')")?,
        "media":count("SELECT count(*) FROM videos JOIN legacy_scope ON sid=coalesce(session_id,draft_group)")?,
        "unsettledSessions":active,"unsettledVideos":jobs,"newChildren":links,"readOnly":true
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{chat::tests::Scratch, fixture};
    #[test]
    fn boundary_never_adds_new_groups_or_releases_drift() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        assert!(preview(&core, &json!({})).is_err());
        let mut conn = db(&core).unwrap();
        conn.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('a','group',1,1),('b','single',2,2);").unwrap();
        freeze(&core, &mut conn).unwrap();
        conn.execute_batch("INSERT INTO sessions(id,kind,parent_group_id,created_at,updated_at) VALUES('c','group','a',3,3);
          INSERT INTO messages(id,session_id,seq,created_at,role,content) VALUES('x','b',1,4,'user','保留');").unwrap();
        freeze(&core, &mut conn).unwrap();
        let result = counts(&conn, &core.generation).unwrap();
        assert_eq!(result["groups"], 1);
        assert_eq!(result["changed"], 2);
        assert_eq!(result["newChildren"], 1);
        assert_eq!(result["excluded"], 1);
        assert_eq!(result["messages"], 1);
        assert_eq!(result["remaining"], 2);
    }
}
