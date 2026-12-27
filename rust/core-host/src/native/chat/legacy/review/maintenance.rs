//! Offline-only admin operation. Never registered on the RPC dispatcher.
use super::*;

fn count(db: &Connection, sql: &str) -> Result<i64, RpcError> {
    Ok(db.query_row(sql, [], |r| r.get(0))?)
}

fn breakdown(db: &Connection) -> RpcResult {
    let mut v = json!({});
    for (key,sql) in [
        ("pendingGateway","SELECT count(*) FROM gateway_attempts JOIN legacy_scope ON session_id=sid WHERE status='pending'"),
        ("liveGrant","SELECT count(*) FROM work_grants g JOIN group_work w ON g.work=w.id JOIN legacy_scope l ON w.sid=l.sid WHERE live=1"),
        ("heldWork","SELECT count(*) FROM group_work JOIN legacy_scope USING(sid) WHERE state IN ('active','stopping')"),
        ("unclosedSend","SELECT count(*) FROM group_tasks JOIN legacy_scope ON group_id=sid WHERE status IN ('accepted','running')"),
        ("startedTool","SELECT count(*) FROM work_audit JOIN legacy_scope USING(sid) WHERE decision='started'"),
        ("unknownTool","SELECT count(*) FROM work_audit JOIN legacy_scope USING(sid) WHERE decision='unknown'"),
        ("pendingBrief","SELECT count(*) FROM group_briefs JOIN legacy_scope USING(sid) WHERE state='pending'"),
        ("uploads","SELECT count(*) FROM video_uploads JOIN legacy_scope ON group_id=sid"),
        ("summaryMismatch","SELECT count(*) FROM summary_nodes n JOIN legacy_scope l ON n.session_id=l.sid LEFT JOIN summary_originals o ON n.id=o.node
           WHERE o.node IS NULL OR o.document IS NOT n.summary_json OR (n.source_proof IS NOT NULL AND n.source_proof IS NOT o.proof)"),
    ] {
        v[key]=json!(count(db,sql)?);
    }
    let mut q = db.prepare(
        "SELECT tool,decision,count(*) FROM work_audit JOIN legacy_scope USING(sid)
        WHERE decision IN ('unknown','started') GROUP BY tool,decision ORDER BY tool,decision",
    )?;
    let decisions=q.query_map([],|r|Ok(json!({"tool":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?})))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    v["unresolvedByTool"] = json!(decisions);
    Ok(v)
}

// No raw record is exported. Check boundary-external identity and counts
// both before and after applying the same transaction.
fn retained(db: &Connection) -> RpcResult {
    let mut q = db.prepare(
        "SELECT id, (SELECT count(*) FROM messages WHERE session_id=s.id),
      (SELECT count(*) FROM history_events WHERE session_id=s.id),
      (SELECT count(*) FROM summary_nodes WHERE session_id=s.id),
      (SELECT count(*) FROM videos WHERE session_id=s.id OR draft_group=s.id),
      (SELECT count(*) FROM gateway_attempts WHERE session_id=s.id),
      (SELECT count(*) FROM group_members WHERE group_session_id=s.id)
      FROM sessions s WHERE s.id NOT IN (SELECT sid FROM legacy_scope) ORDER BY s.id",
    )?;
    let rows = q
        .query_map([], |r| {
            Ok(json!([
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?
            ]))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!(rows))
}

fn residual(db: &Connection) -> Result<i64, RpcError> {
    count(db,"WITH scope AS (SELECT sid FROM legacy_scope) SELECT
     (SELECT count(*) FROM sessions WHERE id IN scope) +
     (SELECT count(*) FROM delegation_audit WHERE source IN scope OR target IN scope) +
     (SELECT count(*) FROM delegations WHERE source IN scope OR target IN scope) +
     (SELECT count(*) FROM video_uploads WHERE group_id IN scope) +
     (SELECT count(*) FROM videos WHERE draft_group IN scope OR session_id IN scope) +
     (SELECT count(*) FROM group_create_receipts WHERE group_id IN scope AND member_ids<>'[]') +
     (SELECT count(*) FROM caller_receipts WHERE target IN scope AND (participant<>'' OR seq<>0 OR request IS NOT NULL)) +
     (SELECT count(*) FROM audio_versions v WHERE NOT EXISTS(SELECT 1 FROM videos WHERE id=v.anchor))")
}

fn inspect(core: &Core, db: &Connection, config: &str) -> Result<Plan, RpcError> {
    let mut p = plan(core, db, config)?;
    let r = &mut p.report;
    r["sources"] = breakdown(db)?;
    r["unremovedLinks"] = json!(residual(db)?);
    r["scopeId"] = json!(digest(&json!([
        "offline",
        core.root,
        r,
        retained(db)?,
        digest(&json!(config))
    ])));
    Ok(p)
}

fn allowed(p: &Plan, id: &str) -> Result<(), RpcError> {
    let r = &p.report;
    if r["scopeId"] != id
        || r["outsideInventory"].get("pending.unknownName").is_some()
        || r["completed"] != false
        || r["inventoryReady"] != true
        || p.ids.is_empty()
        || r["remaining"]
            != if r["filesOnly"] == true {
                0
            } else {
                p.ids.len()
            }
        || [
            "changed",
            "newChildren",
            "crossLinks",
            "mixedAudio",
            "fileConflicts",
            "unsettledVideos",
        ]
        .iter()
        .any(|k| r[*k] != 0 && (*k != "changed" || r["filesOnly"] != true))
        || (r["filesOnly"] != true && r["residue"] != 0)
        || [
            "summaryMismatch",
            "pendingGateway",
            "startedTool",
            "unknownTool",
            "liveGrant",
            "pendingBrief",
        ]
        .iter()
        .any(|k| r["sources"][*k] != 0)
    {
        return Err(invalid(
            "原范围或依赖不符、存在未决副作用、或已经维护。未授权执行",
        ));
    }
    Ok(())
}

pub(in crate::native) fn maintain(core: &Core, scope: Option<&str>) -> RpcResult {
    if !development(core) {
        return Err(invalid("非开发版"));
    }
    let mut conn = db(core)?;
    let config = configuration(core)?;
    let Some(scope) = scope else {
        return Ok(inspect(core, &conn, &config)?.report);
    };
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let before = retained(&tx)?;
    let p = inspect(core, &tx, &config)?;
    allowed(&p, scope)?;
    if p.report["filesOnly"] == false {
        tx.execute_batch("CREATE TABLE legacy_retained(singleton INTEGER PRIMARY KEY CHECK(singleton=1),counts TEXT NOT NULL);")?;
        tx.execute(
            "INSERT INTO legacy_retained VALUES(1,?)",
            [p.report["outsideInventory"].to_string()],
        )?;
    }
    remove_authorized(&tx, &p)?;
    if before != retained(&tx)?
        || residual(&tx)? != 0
        || tx.prepare("PRAGMA foreign_key_check")?.exists([])?
        || configuration(core)? != config
        || !development(core)
    {
        return Err(failed("保留对象或关联核验失败，已回滚"));
    }
    tx.commit()?;
    finish_files(core, &mut conn, &p)?;
    let after = inspect(core, &conn, &configuration(core)?)?;
    Ok(after.report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{chat::tests::Scratch, fixture};
    #[test]
    fn offline_old_held_work_unverified_files_and_new_deliveries() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let mut db = db(&core).unwrap();
        db.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('old','group',1,1);
            INSERT INTO messages(id,session_id,role,created_at,content) VALUES('m','old','user',1,'a');
            INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
             VALUES('w','old','activity','speaker','active','member','stale',2);
            INSERT INTO video_uploads(id,scope,group_id,expected,touched) VALUES('u','x','old',3,1);
            INSERT INTO video_parts VALUES('u',1,X'010203');").unwrap();
        let owner = resources::owner_dir(&core, "old", None);
        fs::create_dir_all(&owner).unwrap();
        let keep = owner.join(format!("img_{}", new_id()));
        fs::write(&keep, b"outside").unwrap();
        freeze(&core, &mut db).unwrap();
        db.execute_batch(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('new','group',5,5);",
        )
        .unwrap();
        let p = inspect(&core, &db, "{}").unwrap();
        let id = p.report["scopeId"].as_str().unwrap();
        assert_eq!(p.report["sources"]["heldWork"], 1);
        assert_eq!(p.report["sources"]["uploads"], 1);
        assert_eq!(p.report["unverifiedFiles"], 1);
        assert!(allowed(&p, "bad").is_err());
        assert!(eligible(&p).is_err());
        allowed(&p, id).unwrap();
        {
            let tx = db.transaction().unwrap();
            tx.execute_batch(
                "INSERT INTO tool_deliveries(token,sid,revision,run,call_id,tool,scope,message)
                VALUES('delivery','new','v','run','call','name','scope','m')",
            )
            .unwrap();
            let mixed = inspect(&core, &tx, "{}").unwrap();
            assert!(allowed(&mixed, mixed.report["scopeId"].as_str().unwrap()).is_err());
            assert_eq!(mixed.report["crossLinks"], 1);
        }
        let tx = db.transaction().unwrap();
        let kept = retained(&tx).unwrap();
        remove_authorized(&tx, &p).unwrap();
        assert_eq!(residual(&tx).unwrap(), 0);
        assert_eq!(count(&tx, "SELECT count(*) FROM video_parts").unwrap(), 0);
        assert_eq!(retained(&tx).unwrap(), kept);
        tx.commit().unwrap();
        assert_eq!(fs::read(keep).unwrap(), b"outside");
        assert!(allowed(&inspect(&core, &db, "{}").unwrap(), id).is_err());
    }
}
