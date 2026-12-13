//! Schema changes run inside one SQLite transaction after a verified backup.
//! The caller already owns the exclusive lock for the entire data root.
use super::*;
use rusqlite::OpenFlags;
use std::fs;

const VERSION: i64 = 25;
const SCHEMA: &str = include_str!("schema.sql");

pub fn open(root: &Path, config: &Path) -> Result<Connection, RpcError> {
    fs::create_dir_all(root)?;
    let path = root.join("aliasagent.db");
    let mut db = Connection::open(&path)?;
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
    let backup = if version > 0 && version < VERSION {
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
    if version > 0 && version < VERSION {
        upgrade(&tx, version)?;
    }
    if version < VERSION {
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "user_version", VERSION)?;
    }
    tx.execute("UPDATE group_work SET state=CASE WHEN EXISTS(SELECT 1 FROM work_audit a WHERE a.execution=group_work.execution AND decision='started') THEN 'stopping' ELSE 'failed' END, reason='core_restarted' WHERE state IN ('active','stopping','open','submitted')", [])?;
    tx.execute(
        "UPDATE group_work SET state='rejected',reason='core_restarted' WHERE state='proposed'",
        [],
    )?;
    tx.execute("UPDATE group_work SET state='failed',reason=coalesce(reason,'cancelled') WHERE state='cancelled'", [])?;
    tx.execute(
        "UPDATE group_work SET request_id=NULL WHERE request_id IS NOT NULL",
        [],
    )?;
    // No unfinished delivery can survive a worker generation change.
    tx.execute("UPDATE group_tasks SET status='interrupted',stop_reason='interrupted' WHERE status IN ('accepted','running')",[])?;
    tx.execute(
        "UPDATE send_receipts SET status='interrupted' WHERE status='accepted'",
        [],
    )?;
    tx.commit()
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
                    "group_members" | "summary_nodes" | "work_events" | "group_work"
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
