//! Group-level isolated workspace metadata and lifecycle (backend-neutral schema;
//! Phase G1a implements the `git_worktree` backend).
use super::super::chat;
use super::*;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub(crate) const RECLAIMED_MSG: &str = "workspace_reclaimed: 该群隔离工作区已回收，当前仅保留只读历史；如需继续开发，请先通过 group.setWorkspace 重新绑定可用工作区";

#[derive(Debug, Clone)]
pub(crate) struct IsolationRequest {
    pub mode: String,
    pub base_ref: Option<String>,
    pub branch: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct PreparedWorktree {
    pub mode: String,
    pub source_root: String,
    pub workspace_path: String,
    pub branch: String,
    pub base_ref: String,
    pub created_at: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct IsolationRecord {
    pub session_id: String,
    pub mode: String,
    pub source_root: String,
    pub workspace_path: String,
    pub branch: Option<String>,
    pub base_ref: Option<String>,
    pub state: String,
    pub created_at: i64,
    pub reclaimed_at: Option<i64>,
}

impl IsolationRecord {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "mode": self.mode,
            "state": self.state,
            "branch": self.branch,
            "baseRef": self.base_ref,
            "sourceRoot": self.source_root,
            "workspacePath": self.workspace_path,
            "createdAt": self.created_at,
            "reclaimedAt": self.reclaimed_at,
        })
    }
}

impl PreparedWorktree {
    pub(crate) fn insert(&self, tx: &Connection, session_id: &str) -> Result<(), RpcError> {
        tx.execute(
            "INSERT INTO group_workspaces(session_id,mode,source_root,workspace_path,branch,base_ref,state,created_at,reclaimed_at)
             VALUES(?1,?2,?3,?4,?5,?6,'active',?7,NULL)",
            params![
                session_id,
                self.mode,
                self.source_root,
                self.workspace_path,
                self.branch,
                self.base_ref,
                self.created_at,
            ],
        )?;
        Ok(())
    }

    pub(crate) fn rollback(&self) -> Result<(), String> {
        cleanup_failed_worktree(&self.source_root, &self.workspace_path, &self.branch)
    }
}

pub(crate) fn redact_mobile_value(v: &mut Value) {
    if let Some(obj) = v.as_object_mut() {
        obj.remove("sourceRoot");
        obj.remove("workspacePath");
        if let Some(iso) = obj.get_mut("workspaceIsolation").and_then(Value::as_object_mut) {
            iso.remove("sourceRoot");
            iso.remove("workspacePath");
        }
    }
}

pub(crate) fn parse_request(v: &Value) -> Result<Option<IsolationRequest>, RpcError> {
    if v.is_null() {
        return Ok(None);
    }
    let obj = v
        .as_object()
        .ok_or_else(|| invalid("workspaceIsolation 必须是对象"))?;
    for key in obj.keys() {
        if !matches!(key.as_str(), "mode" | "baseRef" | "branch") {
            return Err(invalid(format!("workspaceIsolation 包含未知字段：{key}")));
        }
    }
    let mode = obj
        .get("mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("workspaceIsolation.mode 必须是非空字符串"))?;
    match mode {
        "git_worktree" => {}
        "isolated_dir" => {
            return Err(invalid(
                "unsupported_isolation_mode: 当前版本仅支持 git_worktree 隔离模式，isolated_dir 暂未实现",
            ));
        }
        _ => {
            return Err(invalid(format!(
                "invalid_isolation_mode: 不支持的隔离模式 \"{mode}\""
            )));
        }
    }
    let base_ref = match obj.get("baseRef") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Some(_) => return Err(invalid("workspaceIsolation.baseRef 必须是字符串")),
    };
    let branch = match obj.get("branch") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        }
        Some(_) => return Err(invalid("workspaceIsolation.branch 必须是字符串")),
    };
    Ok(Some(IsolationRequest {
        mode: mode.to_owned(),
        base_ref,
        branch,
    }))
}

fn run_git(dir: Option<&str>, args: &[&str]) -> Result<std::process::Output, RpcError> {
    let mut cmd = Command::new("git");
    if let Some(d) = dir {
        cmd.arg("-C").arg(d);
    }
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
        .map_err(|e| invalid(format!("git_unavailable: 无法执行 git 命令：{e}")))
}

fn git_stdout(dir: Option<&str>, args: &[&str]) -> Result<String, RpcError> {
    let out = run_git(dir, args)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(invalid(format!("git_error: {detail}")));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

pub(crate) fn check_git_version() -> Result<(), RpcError> {
    let out = git_stdout(None, &["--version"])?;
    // Example: "git version 2.47.0.windows.2"
    let ver = out
        .split_whitespace()
        .find(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .ok_or_else(|| invalid(format!("git_version_unsupported: 无法解析 Git 版本：{out}")))?;
    let mut nums = ver.split('.');
    let major: u32 = nums.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u32 = nums.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    if (major, minor) < (2, 17) {
        return Err(invalid(format!(
            "git_version_unsupported: 隔离工作区需要 Git >= 2.17（支持 git worktree remove），当前版本为 {ver}"
        )));
    }
    Ok(())
}

fn normalize_path(path: &Path) -> String {
    let mut clean = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    clean.to_string_lossy().into_owned()
}

pub(crate) fn resolve_source_root(path: &str) -> Result<String, RpcError> {
    let dir = Path::new(path);
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(invalid(format!("工作路径不存在或不是目录：{path}")));
    }
    let out = run_git(Some(path), &["rev-parse", "--show-toplevel"])?;
    if !out.status.success() {
        return Err(invalid(format!(
            "not_a_git_repo: 目标目录不是合法的 Git 仓库：{path}"
        )));
    }
    let raw = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if raw.is_empty() {
        return Err(invalid(format!(
            "not_a_git_repo: 无法解析 Git 仓库根目录：{path}"
        )));
    }
    Ok(normalize_path(Path::new(&raw)))
}

fn sanitize_slug(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 24 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    let base = if trimmed.is_empty() { "group" } else { trimmed };
    let suffix = &new_id().replace('-', "")[..6];
    format!("{base}-{suffix}")
}

fn cleanup_failed_worktree(source_root: &str, workspace_path: &str, branch: &str) -> Result<(), String> {
    let mut residuals = Vec::new();
    let wp = Path::new(workspace_path);
    if wp.exists() {
        let rm = run_git(Some(source_root), &["worktree", "remove", "--force", workspace_path]);
        if !matches!(rm, Ok(ref o) if o.status.success()) && wp.exists() {
            if let Err(e) = std::fs::remove_dir_all(wp) {
                residuals.push(format!("目录 {workspace_path} 清理失败：{e}"));
            }
        }
    }
    let _ = run_git(Some(source_root), &["worktree", "prune"]);
    let branch_exists = run_git(
        Some(source_root),
        &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
    )
    .is_ok_and(|o| o.status.success());
    if branch_exists {
        let del = run_git(Some(source_root), &["branch", "-D", branch]);
        if !matches!(del, Ok(ref o) if o.status.success()) {
            residuals.push(format!("分支 {branch} 清理失败"));
        }
    }
    if residuals.is_empty() {
        Ok(())
    } else {
        Err(residuals.join("；"))
    }
}

pub(crate) fn prepare_git_worktree(
    source_path: &str,
    title_hint: &str,
    req: &IsolationRequest,
) -> Result<PreparedWorktree, RpcError> {
    check_git_version()?;
    let source_root = resolve_source_root(source_path)?;
    // Verify base_ref exists as a commit.
    let base_ref = match &req.base_ref {
        Some(r) => {
            let verify = run_git(Some(&source_root), &["rev-parse", "--verify", &format!("{r}^{{commit}}")])?;
            if !verify.status.success() {
                return Err(invalid(format!("invalid_base_ref: 基线引用 \"{r}\" 不存在或不是有效提交")));
            }
            r.clone()
        }
        None => {
            let head_commit = run_git(Some(&source_root), &["rev-parse", "--verify", "HEAD^{commit}"])?;
            if !head_commit.status.success() {
                return Err(invalid("empty_git_repo: 源仓库尚无任何提交，无法创建 Git Worktree"));
            }
            let sym = run_git(Some(&source_root), &["symbolic-ref", "--short", "HEAD"])?;
            if sym.status.success() {
                let name = String::from_utf8_lossy(&sym.stdout).trim().to_owned();
                if !name.is_empty() {
                    name
                } else {
                    String::from_utf8_lossy(&head_commit.stdout).trim().to_owned()
                }
            } else {
                String::from_utf8_lossy(&head_commit.stdout).trim().to_owned()
            }
        }
    };

    let slug = sanitize_slug(title_hint);
    let branch = match &req.branch {
        Some(b) => {
            let check = run_git(Some(&source_root), &["check-ref-format", "--branch", b])?;
            if !check.status.success() {
                return Err(invalid(format!("invalid_branch: 非法分支名 \"{b}\"")));
            }
            b.clone()
        }
        None => format!("aliasagent/{slug}"),
    };

    let ref_exists = run_git(
        Some(&source_root),
        &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")],
    )?
    .status
    .success();
    if ref_exists {
        return Err(invalid(format!("branch_exists: 分支 \"{branch}\" 已存在，请换一个分支名")));
    }

    let root_path = Path::new(&source_root);
    let parent = root_path
        .parent()
        .ok_or_else(|| invalid(format!("无法定位源仓库上级目录：{source_root}")))?;
    let repo_name = root_path
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("repo");
    let container = parent.join(format!("{repo_name}-worktrees"));
    std::fs::create_dir_all(&container)?;
    let target_dir = container.join(&slug);
    let workspace_path = normalize_path(&target_dir);
    if Path::new(&workspace_path).exists() {
        return Err(invalid(format!("worktree_path_exists: 目标目录已存在：{workspace_path}")));
    }

    let add = run_git(
        Some(&source_root),
        &["worktree", "add", "-b", &branch, &workspace_path, &base_ref],
    )?;
    if !add.status.success() {
        let stderr = String::from_utf8_lossy(&add.stderr).trim().to_owned();
        let cleanup_note = match cleanup_failed_worktree(&source_root, &workspace_path, &branch) {
            Ok(()) => String::new(),
            Err(residual) => format!("（自动回滚清理未完全成功：{residual}）"),
        };
        return Err(invalid(format!(
            "worktree_create_failed: 创建 Git Worktree 失败：{stderr}{cleanup_note}"
        )));
    }

    Ok(PreparedWorktree {
        mode: req.mode.clone(),
        source_root,
        workspace_path,
        branch,
        base_ref,
        created_at: now_ms(),
    })
}

pub(crate) fn record_for(db: &Connection, session_id: &str) -> Result<Option<IsolationRecord>, RpcError> {
    Ok(db
        .query_row(
            "SELECT session_id,mode,source_root,workspace_path,branch,base_ref,state,created_at,reclaimed_at
             FROM group_workspaces WHERE session_id=?",
            [session_id],
            |r| {
                Ok(IsolationRecord {
                    session_id: r.get(0)?,
                    mode: r.get(1)?,
                    source_root: r.get(2)?,
                    workspace_path: r.get(3)?,
                    branch: r.get(4)?,
                    base_ref: r.get(5)?,
                    state: r.get(6)?,
                    created_at: r.get(7)?,
                    reclaimed_at: r.get(8)?,
                })
            },
        )
        .optional()?)
}

pub(crate) fn decorate(db: &Connection, row: &mut Value) -> Result<(), RpcError> {
    let Some(id) = row["id"].as_str() else {
        return Ok(());
    };
    if let Some(rec) = record_for(db, id)? {
        row["workspaceIsolation"] = rec.to_json();
    }
    Ok(())
}

pub(crate) fn decorate_view(db: &Connection, id: &str, out: &mut Value) -> Result<(), RpcError> {
    if let Some(rec) = record_for(db, id)? {
        out["workspaceIsolation"] = rec.to_json();
    }
    Ok(())
}

/// Parent source root when creating an isolated child group: if the parent itself
/// is an isolated workspace, flatten back to `source_root` so worktrees never nest.
pub(crate) fn parent_source_root(db: &Connection, parent_id: &str) -> Result<Option<String>, RpcError> {
    if let Some(rec) = record_for(db, parent_id)? {
        return Ok(Some(rec.source_root));
    }
    Ok(db
        .query_row("SELECT workspace FROM sessions WHERE id=?", [parent_id], |r| {
            r.get::<_, Option<String>>(0)
        })
        .optional()?
        .flatten()
        .filter(|s| !s.trim().is_empty()))
}

pub(crate) fn require_not_active_for_delete(db: &Connection, id: &str) -> Result<(), RpcError> {
    if let Some(rec) = record_for(db, id)?
        && rec.state == "active"
    {
        return Err(invalid(
            "workspace_isolation_active: 该群仍有活跃的隔离工作区，请先安全回收工作区后再删除群",
        ));
    }
    Ok(())
}

pub(crate) fn require_not_active_for_rebind(db: &Connection, id: &str) -> Result<(), RpcError> {
    if let Some(rec) = record_for(db, id)?
        && rec.state == "active"
    {
        return Err(invalid(
            "workspace_isolation_active: 活跃的隔离工作区群禁止直接切换目录，请先安全回收工作区后再重新绑定",
        ));
    }
    Ok(())
}

pub(crate) fn require_not_reclaimed(db: &Connection, id: &str) -> Result<(), RpcError> {
    if let Some(rec) = record_for(db, id)?
        && rec.state == "reclaimed"
    {
        return Err(invalid(RECLAIMED_MSG));
    }
    Ok(())
}

pub(crate) fn clear_reclaimed_on_rebind(tx: &Connection, id: &str) -> Result<(), RpcError> {
    tx.execute(
        "DELETE FROM group_workspaces WHERE session_id=? AND state='reclaimed'",
        [id],
    )?;
    Ok(())
}

fn parse_porcelain_files(porcelain: &str) -> Vec<String> {
    porcelain
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            if l.len() > 3 {
                l[3..].trim().to_owned()
            } else {
                l.trim().to_owned()
            }
        })
        .collect()
}

pub(crate) fn status(core: &Core, p: &Value, mobile: bool) -> RpcResult {
    let id = text(p, "groupId")?;
    let rec = {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let session = sessions::get(&db, id)?;
        if session["kind"] != "group" {
            return Err(invalid(format!("group_not_found: {id} 不是组会话")));
        }
        record_for(&db, id)?.ok_or_else(|| {
            invalid(format!(
                "workspace_not_isolated: 群 \"{id}\" 未绑定隔离工作区"
            ))
        })?
    };

    let wp = &rec.workspace_path;
    let exists = Path::new(wp).is_dir();
    let (current_branch, ahead, behind, dirty, dirty_files, diff_stat, branch_diff_stat) = if exists {
        let cur = run_git(Some(wp), &["rev-parse", "--abbrev-ref", "HEAD"])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .filter(|s| !s.is_empty());

        let (ahead, behind) = if let Some(base) = rec.base_ref.as_deref() {
            let range = format!("{base}...HEAD");
            run_git(Some(wp), &["rev-list", "--left-right", "--count", &range])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| {
                    let txt = String::from_utf8_lossy(&o.stdout);
                    let mut parts = txt.split_whitespace();
                    let behind_n: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    let ahead_n: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    (ahead_n, behind_n)
                })
                .unwrap_or((0, 0))
        } else {
            (0, 0)
        };

        let branch_diff = if let Some(base) = rec.base_ref.as_deref() {
            let range = format!("{base}...HEAD");
            run_git(Some(wp), &["diff", "--stat", &range])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let porcelain = run_git(Some(wp), &["status", "--porcelain"])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        let files = parse_porcelain_files(&porcelain);
        let is_dirty = !files.is_empty();

        let working_diff = run_git(Some(wp), &["diff", "--stat"])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();

        (cur, ahead, behind, is_dirty, files, working_diff, branch_diff)
    } else {
        (None, 0, 0, false, Vec::new(), String::new(), String::new())
    };

    let mut out = json!({
        "groupId": rec.session_id,
        "mode": rec.mode,
        "state": rec.state,
        "sourceRoot": rec.source_root,
        "workspacePath": rec.workspace_path,
        "branch": rec.branch,
        "baseRef": rec.base_ref,
        "createdAt": rec.created_at,
        "reclaimedAt": rec.reclaimed_at,
        "exists": exists,
        "currentBranch": current_branch,
        "ahead": ahead,
        "behind": behind,
        "dirty": dirty,
        "dirtyCount": dirty_files.len(),
        "dirtyFiles": dirty_files,
        "diffStat": diff_stat,
        "branchDiffStat": branch_diff_stat,
    });
    if mobile {
        redact_mobile_value(&mut out);
    }
    Ok(out)
}

pub(crate) fn reclaim(core: &Core, p: &Value, mobile: bool) -> RpcResult {
    if mobile {
        return Err(RpcError::new(-32601, "Method not found"));
    }
    let id = text(p, "groupId")?;
    let force = boolean(p, "force", false)?;
    let delete_branch = boolean(p, "deleteBranch", false)?;
    let archive_group = boolean(p, "archiveGroup", false)?;

    // Phase 1: hold idle guard & pre-validate DB/archive conditions before touching disk.
    let (rec, _idle_guard, already_reclaimed, already_archived) = {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let session = sessions::get(&db, id)?;
        if session["kind"] != "group" {
            return Err(invalid(format!("group_not_found: {id} 不是组会话")));
        }
        let rec = record_for(&db, id)?.ok_or_else(|| {
            invalid(format!(
                "workspace_not_isolated: 群 \"{id}\" 未绑定隔离工作区"
            ))
        })?;
        let archived_before = sessions::archived_at(&db, id)?.is_some();
        if rec.state == "reclaimed" {
            if archive_group && !archived_before {
                let guard = sessions::archive_ready(core, &db, id)?;
                (rec, Some(guard), true, false)
            } else {
                (rec, None, true, archived_before)
            }
        } else {
            let guard = if archive_group && !archived_before {
                // Full archive preconditions checked BEFORE removing any worktree directory.
                sessions::archive_ready(core, &db, id)?
            } else {
                if core.is_busy(id) {
                    return Err(invalid("busy: 群正在运行，请等待结束后再回收工作区"));
                }
                if !chat::running(id).is_empty() {
                    return Err(invalid("busy: 群成员正在回答，请等待结束后再回收工作区"));
                }
                let idle = chat::idle(id)?;
                chat::archive_idle(id)?;
                sessions::check_stopping(&db, id)?;
                idle
            };
            (rec, Some(guard), false, archived_before)
        }
    };

    if already_reclaimed {
        let mut archived_now = already_archived;
        if archive_group && !already_archived {
            let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
            sessions::archive_write(&db, id, "user", None, now_ms())?;
            archived_now = true;
            event(core, id, "session.list.changed", json!({"archived": true}));
        }
        return Ok(json!({
            "groupId": id,
            "state": "reclaimed",
            "reclaimedAt": rec.reclaimed_at,
            "alreadyReclaimed": true,
            "archived": archived_now,
            "branchDeleted": false,
        }));
    }

    // Phase 2: remove worktree directory on disk (check dirty tree unless force).
    check_git_version()?;
    let wp_path = Path::new(&rec.workspace_path);
    if wp_path.is_dir() {
        if !force {
            let porcelain = run_git(Some(&rec.workspace_path), &["status", "--porcelain"])?;
            if !porcelain.status.success() {
                let err = String::from_utf8_lossy(&porcelain.stderr).trim().to_owned();
                return Err(invalid(format!("git_status_failed: 无法检查工作区状态：{err}")));
            }
            let files = parse_porcelain_files(&String::from_utf8_lossy(&porcelain.stdout));
            if !files.is_empty() {
                return Err(invalid(format!(
                    "workspace_dirty: 工作区存在 {} 个未提交或未跟踪改动（{}），请先提交或清理，或显式传 force: true 强制回收",
                    files.len(),
                    files.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
                )));
            }
        }
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push(&rec.workspace_path);
        let rm = run_git(Some(&rec.source_root), &args)?;
        if !rm.status.success() {
            let err = String::from_utf8_lossy(&rm.stderr).trim().to_owned();
            return Err(invalid(format!(
                "worktree_remove_failed: 回收 Worktree 失败（数据库仍保持 active 态）：{err}"
            )));
        }
    } else {
        // Directory already removed externally; prune stale git metadata and proceed.
        let _ = run_git(Some(&rec.source_root), &["worktree", "prune"]);
    }

    // Phase 3: commit reclaimed state (+ optional archive) immediately in one DB tx.
    let reclaimed_at = now_ms();
    let mut archived_now = already_archived;
    {
        let mut db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let tx = db.transaction()?;
        tx.execute(
            "UPDATE group_workspaces SET state='reclaimed', reclaimed_at=?1 WHERE session_id=?2",
            params![reclaimed_at, id],
        )?;
        if archive_group && !already_archived {
            sessions::archive_write(&tx, id, "user", None, reclaimed_at)?;
            archived_now = true;
        }
        tx.commit()?;
    }

    // Phase 4: optional branch deletion AFTER DB state is safely persisted.
    let mut branch_deleted = false;
    let mut branch_delete_warning: Option<String> = None;
    if delete_branch
        && let Some(branch) = rec.branch.as_deref()
    {
        let flag = if force { "-D" } else { "-d" };
        let del = run_git(Some(&rec.source_root), &["branch", flag, branch]);
        match del {
            Ok(out) if out.status.success() => branch_deleted = true,
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                branch_delete_warning = Some(format!("工作区已回收，但保留了未删除的分支 \"{branch}\"：{err}"));
            }
            Err(e) => {
                branch_delete_warning = Some(format!("工作区已回收，但分支 \"{branch}\" 删除失败：{}", e.message));
            }
        }
    }

    // Emit existing Web events so open windows refresh immediately.
    event(core, id, "group.settings.changed", json!({}));
    if archive_group && !already_archived {
        event(core, id, "session.list.changed", json!({"archived": true}));
    }

    let mut out = json!({
        "groupId": id,
        "state": "reclaimed",
        "reclaimedAt": reclaimed_at,
        "alreadyReclaimed": false,
        "archived": archived_now,
        "branchDeleted": branch_deleted,
    });
    if let Some(warning) = branch_delete_warning {
        out["branchDeleteWarning"] = json!(warning);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::fixture;
    use crate::native::rpc;

    fn init_temp_git_repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "# Temp Repo Rule\n").unwrap();
        std::fs::write(dir.join("hello.txt"), "v1\n").unwrap();
        let d = dir.to_str().unwrap();
        git_stdout(Some(d), &["init", "-b", "main"]).unwrap();
        git_stdout(Some(d), &["config", "user.name", "Tester"]).unwrap();
        git_stdout(Some(d), &["config", "user.email", "tester@local.test"]).unwrap();
        git_stdout(Some(d), &["add", "-A"]).unwrap();
        git_stdout(Some(d), &["commit", "-m", "init"]).unwrap();
    }

    #[tokio::test]
    async fn g1a_worktree_lifecycle_guards_and_readonly_degradation() {
        let base = std::env::temp_dir().join(format!("aa-g1a-{}", new_id()));
        let data_root = base.join("data");
        let repo_dir = base.join("demo-repo");
        let other_dir = base.join("other-dir");
        std::fs::create_dir_all(&data_root).unwrap();
        std::fs::create_dir_all(&other_dir).unwrap();
        init_temp_git_repo(&repo_dir);
        let core = fixture::core(&data_root);
        std::fs::write(
            &core.config,
            serde_json::to_string_pretty(&json!({
                "providers": {
                    "gateway": {
                        "base_url": "http://127.0.0.1:1",
                        "api_key": "test-key",
                        "models": [{"id": "test-model", "context_window": 128000}]
                    }
                },
                "agent_types": {
                    "general": {
                        "provider": "gateway",
                        "model": "test-model",
                        "system_prompt": "Test assistant",
                        "tools": ["read_file"]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        // 1) Non-git directory and unsupported mode are rejected without creating directories.
        let non_git_err = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "Bad Repo",
                "workspace": other_dir.to_str().unwrap(),
                "workspaceIsolation": {"mode": "git_worktree"},
                "owner": {"name": "Owner", "templateName": "general"},
                "clientRequestId": "non-git-1",
            }),
        )
        .await
        .unwrap_err();
        assert!(non_git_err.message.contains("not_a_git_repo"), "{}", non_git_err.message);

        let unsup_err = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "Bad Mode",
                "workspace": repo_dir.to_str().unwrap(),
                "workspaceIsolation": {"mode": "isolated_dir"},
                "owner": {"name": "Owner", "templateName": "general"},
                "clientRequestId": "bad-mode-1",
            }),
        )
        .await
        .unwrap_err();
        assert!(
            unsup_err.message.contains("unsupported_isolation_mode"),
            "{}",
            unsup_err.message
        );

        // 2) Transaction failure (unknown template) rolls back created worktree & branch cleanly.
        let wt_container = base.join("demo-repo-worktrees");
        let rollback_err = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "Rollback Test",
                "workspace": repo_dir.to_str().unwrap(),
                "workspaceIsolation": {"mode": "git_worktree", "branch": "aliasagent/rollback-test"},
                "owner": {"name": "Owner", "templateName": "does-not-exist"},
                "clientRequestId": "rollback-1",
            }),
        )
        .await
        .unwrap_err();
        assert!(rollback_err.message.contains("template_not_found"), "{}", rollback_err.message);
        let branch_check = run_git(
            Some(repo_dir.to_str().unwrap()),
            &["show-ref", "--verify", "--quiet", "refs/heads/aliasagent/rollback-test"],
        )
        .unwrap();
        assert!(!branch_check.status.success(), "rollback should delete branch");
        if wt_container.exists() {
            assert_eq!(std::fs::read_dir(&wt_container).unwrap().count(), 0);
        }

        // 3) Create isolated group + idempotent replay does not create a second worktree.
        let create_payload = json!({
            "title": "Feature Alpha",
            "workspace": repo_dir.to_str().unwrap(),
            "workspaceIsolation": {"mode": "git_worktree"},
            "owner": {"name": "Owner", "templateName": "general"},
            "clientRequestId": "iso-create-1",
        });
        let created = rpc::route(&core, 1, None, "group.create", &create_payload)
            .await
            .unwrap();
        let gid = created["group"]["id"].as_str().unwrap().to_owned();
        let owner_id = created["group"]["ownerMemberId"].as_str().unwrap().to_owned();
        let wt_path = created["group"]["workspace"].as_str().unwrap().to_owned();
        let branch = created["group"]["workspaceIsolation"]["branch"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(Path::new(&wt_path).is_dir());
        assert!(wt_path.contains("demo-repo-worktrees"));
        assert_eq!(created["group"]["workspaceIsolation"]["state"], "active");

        let replayed = rpc::route(&core, 1, None, "group.create", &create_payload)
            .await
            .unwrap();
        assert_eq!(replayed["replayed"], true);
        assert_eq!(replayed["group"]["id"], gid);
        assert_eq!(replayed["group"]["workspace"], wt_path);

        // 4) Child group created from an isolated parent flattens to sibling directory (never nested).
        let child = rpc::route(
            &core,
            1,
            None,
            "group.child.create",
            &json!({
                "parentGroupId": gid,
                "sourceMemberId": owner_id,
                "clientRequestId": "child-iso-1",
                "title": "Subtask Beta",
                "ownerKind": "internal",
                "members": [{"name": "SubCoder", "templateName": "general"}],
                "workspaceIsolation": {"mode": "git_worktree"},
            }),
        )
        .await
        .unwrap();
        let child_gid = child["group"]["id"].as_str().unwrap().to_owned();
        let child_wt = child["group"]["workspace"].as_str().unwrap().to_owned();
        assert!(Path::new(&child_wt).is_dir());
        assert!(!child_wt.starts_with(&wt_path), "child worktree must never nest inside parent worktree");
        assert!(child_wt.contains("demo-repo-worktrees"));

        // 5) Active isolated group blocks delete (both group.delete & session.delete) and setWorkspace.
        // Use child_gid (a leaf group with no children) so cross::check_delete does not mask the active-isolation guard.
        for (method, key) in [("group.delete", "groupId"), ("session.delete", "sessionId")] {
            let err = rpc::route(&core, 1, None, method, &json!({ key: child_gid }))
                .await
                .unwrap_err();
            assert!(
                err.message.contains("workspace_isolation_active"),
                "{method}: {}",
                err.message
            );
        }
        for (method, key) in [
            ("group.setWorkspace", "groupId"),
            ("session.setWorkspace", "sessionId"),
        ] {
            let err = rpc::route(
                &core,
                1,
                None,
                method,
                &json!({ key: gid, "workspace": other_dir.to_str().unwrap() }),
            )
            .await
            .unwrap_err();
            assert!(
                err.message.contains("workspace_isolation_active"),
                "{method}: {}",
                err.message
            );
        }

        // 6) Committed branch change appears in branchDiffStat & ahead=1; dirty file blocks non-force reclaim.
        std::fs::write(Path::new(&wt_path).join("hello.txt"), "v2\n").unwrap();
        git_stdout(Some(&wt_path), &["add", "hello.txt"]).unwrap();
        git_stdout(Some(&wt_path), &["commit", "-m", "update hello"]).unwrap();
        std::fs::write(Path::new(&wt_path).join("untracked.tmp"), "dirty\n").unwrap();

        let st = rpc::route(&core, 1, None, "group.workspace.status", &json!({ "groupId": gid }))
            .await
            .unwrap();
        assert_eq!(st["exists"], true);
        assert_eq!(st["ahead"], 1);
        assert_eq!(st["dirty"], true);
        assert_eq!(st["dirtyCount"], 1);
        assert!(
            st["branchDiffStat"].as_str().unwrap().contains("hello.txt"),
            "branchDiffStat should reflect committed changes: {}",
            st["branchDiffStat"]
        );

        // Mobile status redacts absolute host paths.
        let st_mobile = status(&core, &json!({ "groupId": gid }), true).unwrap();
        assert!(st_mobile.get("sourceRoot").is_none());
        assert!(st_mobile.get("workspacePath").is_none());
        assert_eq!(st_mobile["branch"], branch);

        // Dirty tree without force is rejected; directory remains intact.
        let dirty_err = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({ "groupId": gid }),
        )
        .await
        .unwrap_err();
        assert!(dirty_err.message.contains("workspace_dirty"), "{}", dirty_err.message);
        assert!(Path::new(&wt_path).is_dir());

        // Reclaim with archiveGroup=true fails BEFORE deleting directory because child_gid is unarchived!
        std::fs::remove_file(Path::new(&wt_path).join("untracked.tmp")).unwrap();
        let archive_precheck_err = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({ "groupId": gid, "archiveGroup": true }),
        )
        .await
        .unwrap_err();
        assert!(
            archive_precheck_err.message.contains("has_children"),
            "{}",
            archive_precheck_err.message
        );
        assert!(Path::new(&wt_path).is_dir(), "directory must remain intact when archive precheck fails");

        // Reclaim child first (clean + archive), then reclaim parent with deleteBranch=true (unmerged -> warns but stays reclaimed).
        let child_rec = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({ "groupId": child_gid, "archiveGroup": true }),
        )
        .await
        .unwrap();
        assert_eq!(child_rec["state"], "reclaimed");
        assert_eq!(child_rec["archived"], true);
        assert!(!Path::new(&child_wt).exists());

        let parent_rec = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({ "groupId": gid, "deleteBranch": true }),
        )
        .await
        .unwrap();
        assert_eq!(parent_rec["state"], "reclaimed");
        assert_eq!(parent_rec["branchDeleted"], false);
        assert!(parent_rec["branchDeleteWarning"].as_str().is_some());
        assert!(!Path::new(&wt_path).exists());

        // Idempotent second reclaim succeeds.
        let parent_rec2 = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({ "groupId": gid }),
        )
        .await
        .unwrap();
        assert_eq!(parent_rec2["alreadyReclaimed"], true);

        // 7) Post-reclaim: prompt.layers.inspect & group.view gracefully degrade L1 -> workspace_unavailable while keeping L0/L3/L4!
        let inspect = rpc::route(
            &core,
            1,
            None,
            "prompt.layers.inspect",
            &json!({ "groupId": gid, "memberId": owner_id }),
        )
        .await
        .unwrap();
        let layers = inspect["layers"].as_array().unwrap();
        let l1 = layers.iter().find(|l| l["layer"] == "L1").unwrap();
        assert_eq!(l1["status"], "skipped");
        assert_eq!(l1["reason"], "workspace_unavailable");
        assert!(layers.iter().any(|l| l["layer"] == "L4" && l["status"] == "loaded"));

        let view = rpc::route(
            &core,
            1,
            None,
            "group.view",
            &json!({ "groupId": gid, "memberId": owner_id }),
        )
        .await
        .unwrap();
        assert_eq!(view["workspaceIsolation"]["state"], "reclaimed");
        let view_l1 = view["promptLayers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["layer"] == "L1")
            .unwrap();
        assert_eq!(view_l1["reason"], "workspace_unavailable");

        // 8) Reclaimed group rejects new sends; rebinding via group.setWorkspace clears reclaimed state atomically.
        let send_err = rpc::route(
            &core,
            1,
            None,
            "group.send",
            &json!({ "groupId": gid, "text": "hello after reclaim" }),
        )
        .await
        .unwrap_err();
        assert!(
            send_err.message.contains("workspace_reclaimed"),
            "{}",
            send_err.message
        );

        let rebound = rpc::route(
            &core,
            1,
            None,
            "group.setWorkspace",
            &json!({ "groupId": gid, "workspace": other_dir.to_str().unwrap() }),
        )
        .await
        .unwrap();
        assert!(rebound["group"].get("workspaceIsolation").is_none());

        drop(core);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mobile_gate_allows_status_and_rejects_reclaim_and_isolated_create() {
        let root = std::env::temp_dir().join(format!("aa-g1a-mob-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let core = fixture::core(&root);
        assert!(
            rpc::check_mobile(&core, "phone", "group.workspace.status", &json!({"groupId": "g1"}))
                .is_ok()
        );
        assert_eq!(
            rpc::check_mobile(&core, "phone", "group.workspace.reclaim", &json!({"groupId": "g1"}))
                .unwrap_err()
                .code,
            -32601
        );
        assert_eq!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.create",
                &json!({
                    "workspace": "C:\\demo",
                    "workspaceIsolation": {"mode": "git_worktree"},
                    "owner": {"name": "A", "templateName": "general"}
                })
            )
            .unwrap_err()
            .code,
            -32602
        );
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }
}
