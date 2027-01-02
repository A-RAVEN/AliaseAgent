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

fn strip_unc_prefix(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p
}

fn is_valid_glob_pattern(pattern: &str) -> bool {
    if pattern.is_empty() || pattern.contains('\0') {
        return false;
    }
    let mut in_bracket = false;
    for ch in pattern.chars() {
        if ch == '[' {
            if in_bracket {
                return false;
            }
            in_bracket = true;
        } else if ch == ']' {
            if !in_bracket {
                return false;
            }
            in_bracket = false;
        }
    }
    !in_bracket
}

/// Validates and normalizes member `overrides.writablePaths`.
/// - `null` => `Ok(None)` (unrestricted)
/// - `[]` => `Ok(Some(vec![]))` (explicit read-only / zero writable paths)
/// - non-empty array => relative glob/prefix patterns using `/` separators.
pub(crate) fn validate_writable_paths(v: &Value) -> Result<Option<Vec<String>>, RpcError> {
    if v.is_null() {
        return Ok(None);
    }
    let arr = v
        .as_array()
        .ok_or_else(|| invalid("writablePaths 必须是字符串数组或 null"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let raw = item
            .as_str()
            .ok_or_else(|| invalid(format!("writablePaths[{idx}] 必须是字符串")))?
            .trim();
        if raw.is_empty() {
            return Err(invalid(format!("writablePaths[{idx}] 不能为空字符串")));
        }
        if raw.contains('\0') {
            return Err(invalid(format!("writablePaths[{idx}] 包含非法空字符")));
        }
        // Reject absolute paths (POSIX `/`, Windows `\` or `X:` drive prefix).
        let bytes = raw.as_bytes();
        let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
        if has_drive || raw.starts_with('/') || raw.starts_with('\\') || Path::new(raw).is_absolute() {
            return Err(invalid(format!(
                "writablePaths[{idx}] 禁止绝对路径：\"{raw}\""
            )));
        }
        let normalized = raw.replace('\\', "/");
        let normalized = normalized.trim_end_matches('/').to_owned();
        if normalized.is_empty() {
            return Err(invalid(format!("writablePaths[{idx}] 不能为空路径")));
        }
        for seg in normalized.split('/') {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err(invalid(format!(
                    "writablePaths[{idx}] 包含非法路径段（禁止 ..、. 或空段）：\"{raw}\""
                )));
            }
        }
        if !is_valid_glob_pattern(&normalized) {
            return Err(invalid(format!(
                "writablePaths[{idx}] 包含非法通配模式：\"{raw}\""
            )));
        }
        if !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    Ok(Some(out))
}

fn seg_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let eq = |a: char, b: char| -> bool {
        #[cfg(windows)]
        {
            a.to_ascii_lowercase() == b.to_ascii_lowercase()
        }
        #[cfg(not(windows))]
        {
            a == b
        }
    };
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || eq(p[pi], t[ti])) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn glob_segments_match(pats: &[&str], segs: &[&str]) -> bool {
    let (m, n) = (pats.len(), segs.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;
    for i in 1..=m {
        if pats[i - 1] == "**" {
            dp[i][0] = dp[i - 1][0];
        }
        for j in 1..=n {
            if pats[i - 1] == "**" {
                dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
            } else if seg_match(pats[i - 1], segs[j - 1]) {
                dp[i][j] = dp[i - 1][j - 1];
            }
        }
    }
    dp[m][n]
}

fn matches_writable_pattern(rel: &str, pattern: &str) -> bool {
    let pats: Vec<&str> = pattern.split('/').collect();
    let segs: Vec<&str> = rel.split('/').collect();
    if glob_segments_match(&pats, &segs) {
        return true;
    }
    // Also treat a plain directory prefix without wildcards (e.g. "Docs") as matching files under it.
    if !pattern.contains('*') && !pattern.contains('?') && segs.len() > pats.len() {
        return glob_segments_match(&pats, &segs[..pats.len()]);
    }
    false
}

/// Physical write-allowlist guard executed before `write_file` / `edit_file` touch disk.
/// Resolves existing prefixes/symlinks via `canonicalize` to block `..` and symlink/Junction escape.
pub(crate) fn check_writable_path(
    workspace: &Path,
    target: &str,
    patterns: &[String],
) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("writable_paths_denied: 目标路径不能为空或包含非法字符".to_owned());
    }
    let canonical_ws = strip_unc_prefix(
        std::fs::canonicalize(workspace)
            .map_err(|e| format!("writable_paths_denied: 无法规范化工作区路径：{e}"))?,
    );
    let target_path = Path::new(trimmed);
    let mut current = if target_path.is_absolute() {
        PathBuf::new()
    } else {
        canonical_ws.clone()
    };
    for comp in target_path.components() {
        match comp {
            Component::Prefix(p) => current.push(p.as_os_str()),
            Component::RootDir => current.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !current.pop() {
                    return Err(format!(
                        "writable_paths_denied: 路径 \"{trimmed}\" 试图越出工作区根目录"
                    ));
                }
            }
            Component::Normal(seg) => {
                current.push(seg);
                if std::fs::symlink_metadata(&current).is_ok() {
                    current = strip_unc_prefix(std::fs::canonicalize(&current).map_err(|_| {
                        format!(
                            "writable_paths_denied: 路径 \"{trimmed}\" 包含不可解析的符号链接"
                        )
                    })?);
                }
            }
        }
    }
    let rel_path = {
        #[cfg(windows)]
        {
            let ws_str = canonical_ws.to_string_lossy().to_string();
            let cur_str = current.to_string_lossy().to_string();
            let ws_low = ws_str.to_ascii_lowercase();
            let cur_low = cur_str.to_ascii_lowercase();
            if cur_low == ws_low {
                return Err(format!(
                    "writable_paths_denied: 路径 \"{trimmed}\" 指向工作区根目录本身"
                ));
            }
            let prefix = if ws_low.ends_with('\\') || ws_low.ends_with('/') {
                ws_low
            } else {
                format!("{ws_low}\\")
            };
            if !cur_low.starts_with(&prefix) {
                return Err(format!(
                    "writable_paths_denied: 路径 \"{trimmed}\" 解析后越出工作区根目录"
                ));
            }
            cur_str[prefix.len()..].replace('\\', "/")
        }
        #[cfg(not(windows))]
        {
            let rel = current.strip_prefix(&canonical_ws).map_err(|_| {
                format!("writable_paths_denied: 路径 \"{trimmed}\" 解析后越出工作区根目录")
            })?;
            let s = rel.to_string_lossy().replace('\\', "/");
            if s.is_empty() {
                return Err(format!(
                    "writable_paths_denied: 路径 \"{trimmed}\" 指向工作区根目录本身"
                ));
            }
            s
        }
    };

    if patterns.iter().any(|pat| matches_writable_pattern(&rel_path, pat)) {
        return Ok(());
    }
    let allowed = if patterns.is_empty() {
        "无（只读）".to_owned()
    } else {
        patterns.join(", ")
    };
    Err(format!(
        "writable_paths_denied: 路径 \"{rel_path}\" 不在允许写入的白名单内（允许范围：{allowed}）"
    ))
}

fn source_merge_gate(source_root: &str) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock, Weak};
    static GATES: OnceLock<Mutex<HashMap<String, Weak<Mutex<()>>>>> = OnceLock::new();
    let key = source_root.to_ascii_lowercase();
    let mut map = GATES.get_or_init(Default::default).lock().unwrap();
    map.retain(|_, v| v.strong_count() > 0);
    if let Some(g) = map.get(&key).and_then(|w| w.upgrade()) {
        return g;
    }
    let gate = Arc::new(Mutex::new(()));
    map.insert(key, Arc::downgrade(&gate));
    gate
}

/// Controlled merge of an active `git_worktree` child group's branch back into its
/// `source_root` (`git merge --no-ff`). Never auto-resolves conflicts: aborts cleanly
/// on conflict and returns `conflictFiles`.
pub(crate) fn merge_into_source(core: &Core, p: &Value, mobile: bool) -> RpcResult {
    if mobile {
        return Err(RpcError::new(-32601, "Method not found"));
    }
    let id = text(p, "groupId")?;
    let commit_message = optional(p, "commitMessage")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    // Phase 1: check active worktree record and hold child idle guard.
    let (rec, _idle_guard) = {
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
        if rec.state != "active" || rec.mode != "git_worktree" {
            return Err(invalid(format!(
                "workspace_not_active: 群 \"{id}\" 的隔离工作区当前状态为 \"{}\"，无法合并",
                rec.state
            )));
        }
        if core.is_busy(id) {
            return Err(invalid("busy: 目标子群正在运行，请等待结束后再合并"));
        }
        if !chat::running(id).is_empty() {
            return Err(invalid("busy: 目标子群成员正在回答，请等待结束后再合并"));
        }
        let idle = chat::idle(id)?;
        chat::archive_idle(id)?;
        sessions::check_stopping(&db, id)?;
        (rec, idle)
    };

    let branch = rec
        .branch
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("branch_missing: 该隔离工作区缺少分支记录"))?;
    let wp = &rec.workspace_path;
    if !Path::new(wp).is_dir() {
        return Err(invalid(format!(
            "worktree_missing: 目标子群工作区目录不存在：{wp}"
        )));
    }
    if !Path::new(&rec.source_root).is_dir() {
        return Err(invalid(format!(
            "source_repo_missing: 源主仓目录不存在：{}",
            rec.source_root
        )));
    }

    // Serialize merges touching the same source repository.
    let gate = source_merge_gate(&rec.source_root);
    let _source_lock = gate.lock().map_err(|_| internal("主仓合并锁不可用"))?;

    // Check child worktree is clean and on its recorded branch.
    let child_porcelain = run_git(Some(wp), &["status", "--porcelain"])?;
    if !child_porcelain.status.success() {
        return Err(invalid("child_git_status_failed: 无法读取子群工作区 Git 状态"));
    }
    let child_dirty = parse_porcelain_files(&String::from_utf8_lossy(&child_porcelain.stdout));
    if !child_dirty.is_empty() {
        let preview = child_dirty.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
        return Err(invalid(format!(
            "child_worktree_dirty: 子群工作区存在 {} 个未提交改动（{preview}），请先在子群分支提交后再合并",
            child_dirty.len()
        )));
    }
    let actual_branch = git_stdout(Some(wp), &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if actual_branch != branch {
        return Err(invalid(format!(
            "branch_mismatch: 子群实际检出分支 \"{actual_branch}\" 与登记分支 \"{branch}\" 不一致，已拒绝合并"
        )));
    }

    // Check source main repo is clean.
    let src_porcelain = run_git(Some(&rec.source_root), &["status", "--porcelain"])?;
    if !src_porcelain.status.success() {
        return Err(invalid("source_git_status_failed: 无法读取源主仓 Git 状态"));
    }
    let src_dirty = parse_porcelain_files(&String::from_utf8_lossy(&src_porcelain.stdout));
    if !src_dirty.is_empty() {
        let preview = src_dirty.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
        return Err(invalid(format!(
            "source_repo_dirty: 源主仓存在 {} 个未提交改动（{preview}），请先提交或清理主仓工件后再合并",
            src_dirty.len()
        )));
    }

    // Idempotent check: if branch is already an ancestor of source HEAD, return alreadyMerged.
    let already = run_git(
        Some(&rec.source_root),
        &["merge-base", "--is-ancestor", branch, "HEAD"],
    )?;
    if already.status.success() {
        let head_sha = git_stdout(Some(&rec.source_root), &["rev-parse", "HEAD"]).unwrap_or_default();
        return Ok(json!({
            "groupId": id,
            "merged": true,
            "alreadyMerged": true,
            "conflicted": false,
            "mergeCommit": head_sha,
            "branch": branch,
            "sourceRoot": rec.source_root,
            "diffStat": "",
        }));
    }

    let msg = commit_message.unwrap_or_else(|| format!("merge: {branch}"));
    let merge = run_git(
        Some(&rec.source_root),
        &["merge", "--no-ff", "-m", &msg, branch],
    )?;
    if merge.status.success() {
        let merge_commit = git_stdout(Some(&rec.source_root), &["rev-parse", "HEAD"])?;
        let diff_stat = run_git(Some(&rec.source_root), &["diff", "--stat", "HEAD~1..HEAD"])
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_default();
        return Ok(json!({
            "groupId": id,
            "merged": true,
            "alreadyMerged": false,
            "conflicted": false,
            "mergeCommit": merge_commit,
            "branch": branch,
            "sourceRoot": rec.source_root,
            "diffStat": diff_stat,
        }));
    }

    // Merge failed: inspect unmerged files and ALWAYS abort to keep source repo clean.
    let conflict_files: Vec<String> = run_git(
        Some(&rec.source_root),
        &["diff", "--name-only", "--diff-filter=U"],
    )
    .ok()
    .filter(|o| o.status.success())
    .map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default();

    let abort = run_git(Some(&rec.source_root), &["merge", "--abort"]);
    let abort_ok = matches!(abort, Ok(ref o) if o.status.success());

    let stdout_s = String::from_utf8_lossy(&merge.stdout);
    let stderr_s = String::from_utf8_lossy(&merge.stderr);
    if !conflict_files.is_empty()
        || stdout_s.contains("CONFLICT")
        || stderr_s.contains("CONFLICT")
    {
        if !abort_ok {
            return Err(internal(format!(
                "merge_abort_failed: 合并分支 \"{branch}\" 发生冲突且自动 `git merge --abort` 失败，请手动检查主仓 {}",
                rec.source_root
            )));
        }
        return Ok(json!({
            "groupId": id,
            "merged": false,
            "alreadyMerged": false,
            "conflicted": true,
            "conflictFiles": conflict_files,
            "branch": branch,
            "sourceRoot": rec.source_root,
        }));
    }

    Err(invalid(format!(
        "merge_failed: 合并分支 \"{branch}\" 失败：{}",
        stderr_s.trim()
    )))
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

    #[test]
    fn g1b_writable_paths_validation_glob_traversal_and_symlink_escape() {
        assert_eq!(validate_writable_paths(&Value::Null).unwrap(), None);
        assert_eq!(validate_writable_paths(&json!([])).unwrap(), Some(vec![]));
        assert_eq!(
            validate_writable_paths(&json!(["Docs\\**", "openspec/**", "*.md", "Docs/**"]))
                .unwrap(),
            Some(vec![
                "Docs/**".to_owned(),
                "openspec/**".to_owned(),
                "*.md".to_owned()
            ])
        );
        for bad in [
            json!("Docs/**"),
            json!([""]),
            json!(["/etc/passwd"]),
            json!(["C:\\Windows\\win.ini"]),
            json!(["../outside.md"]),
            json!(["Docs/../src/app.rs"]),
            json!(["Docs/[unclosed"]),
        ] {
            assert!(
                validate_writable_paths(&bad).is_err(),
                "expected invalid writablePaths: {bad}"
            );
        }

        let base = std::env::temp_dir().join(format!("aa-g1b-wp-{}", new_id()));
        let ws = base.join("ws");
        std::fs::create_dir_all(ws.join("Docs/sub")).unwrap();
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::write(ws.join("src/app.rs"), "fn main() {}\n").unwrap();

        let pats = vec![
            "openspec/**".to_owned(),
            "Docs/**".to_owned(),
            "docs/**".to_owned(),
            "*.md".to_owned(),
        ];
        assert!(check_writable_path(&ws, "Docs/spec.md", &pats).is_ok());
        assert!(check_writable_path(&ws, "Docs/sub/deep.md", &pats).is_ok());
        assert!(check_writable_path(&ws, "openspec/changes/x/tasks.md", &pats).is_ok());
        assert!(check_writable_path(&ws, "README.md", &pats).is_ok());

        for denied in [
            "src/app.rs",
            "src/notes.md",
            "Docs/../src/app.rs",
            "../escape.md",
            "C:\\Windows\\win.ini",
        ] {
            let err = check_writable_path(&ws, denied, &pats).unwrap_err();
            assert!(err.starts_with("writable_paths_denied:"), "{denied} => {err}");
        }

        // Explicit empty [] denies everything.
        assert!(
            check_writable_path(&ws, "README.md", &[])
                .unwrap_err()
                .starts_with("writable_paths_denied:")
        );

        // Symlink / Windows Junction escape: Docs\link -> ws\src must be blocked!
        let link = ws.join("Docs").join("link");
        let link_created = {
            #[cfg(windows)]
            {
                let status = Command::new("cmd")
                    .args([
                        "/C",
                        "mklink",
                        "/J",
                        link.to_str().unwrap(),
                        ws.join("src").to_str().unwrap(),
                    ])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                status
            }
            #[cfg(not(windows))]
            {
                std::os::unix::fs::symlink(ws.join("src"), &link).is_ok()
            }
        };
        assert!(link_created, "junction/symlink setup failed");
        let esc_err = check_writable_path(&ws, "Docs/link/app.rs", &pats).unwrap_err();
        assert!(
            esc_err.starts_with("writable_paths_denied:"),
            "symlink/junction escape must be denied: {esc_err}"
        );

        // Cleanup junction safely before remove_dir_all
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn g1b_coordinator_workflow_child_creation_auth_merge_conflict_and_reclaim() {
        let base = std::env::temp_dir().join(format!("aa-g1b-coord-{}", new_id()));
        let data_root = base.join("data");
        let repo_dir = base.join("coord-repo");
        let non_git = base.join("plain-dir");
        std::fs::create_dir_all(&data_root).unwrap();
        std::fs::create_dir_all(&non_git).unwrap();
        init_temp_git_repo(&repo_dir);
        std::fs::create_dir_all(repo_dir.join("Docs")).unwrap();
        std::fs::create_dir_all(repo_dir.join("src")).unwrap();
        std::fs::write(repo_dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        git_stdout(Some(repo_dir.to_str().unwrap()), &["add", "-A"]).unwrap();
        git_stdout(
            Some(repo_dir.to_str().unwrap()),
            &["commit", "-m", "add src and Docs"],
        )
        .unwrap();

        let core = fixture::core(&data_root);
        let all_coord_tools = json!([
            "read_file",
            "write_file",
            "edit_file",
            "list_dir",
            "glob_file",
            "grep_file",
            "find_symbol",
            "get_current_time",
            "read_spill",
            "run_command",
            "job_output",
            "job_list",
            "job_kill",
            "group_create_child",
            "group_external_send",
            "group_external_read",
            "group_external_decide",
            "group_workspace_status",
            "group_workspace_merge",
            "group_workspace_reclaim"
        ]);
        std::fs::write(
            &core.config,
            serde_json::to_string_pretty(&json!({
                "providers": {
                    "gateway": {
                        "api_key": "test-key",
                        "base_url": "https://example.invalid/v1",
                        "models": [{"id": "m1", "context_window": 32768}]
                    }
                },
                "agent_types": {
                    "coord_tmpl": {
                        "provider": "gateway",
                        "model": "m1",
                        "tools": all_coord_tools,
                        "tools_explicit": true,
                        "max_context_tokens": 32768
                    },
                    "plain_default": {
                        "provider": "gateway",
                        "model": "m1",
                        "tools": ["read_file", "write_file", "edit_file", "list_dir", "get_current_time", "glob_file", "grep_file", "read_image", "run_command", "read_spill", "spawn_subagent"],
                        "max_context_tokens": 32768
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();
        *core.config_guard.lock().unwrap() = None;

        // Ordinary default templates must NOT auto-enable group_workspace_merge / reclaim.
        let cfg_live = super::super::load_config(&core).unwrap();
        let plain_resolved = super::super::resolved_tools(&cfg_live, &cfg_live["agent_types"]["plain_default"]);
        let plain_tools = plain_resolved["tools"].as_array().unwrap();
        assert!(!plain_tools.iter().any(|t| t == "group_workspace_merge"));
        assert!(!plain_tools.iter().any(|t| t == "group_workspace_reclaim"));

        // 1. Create coordinator group with default workspaceIsolationEnabled = false.
        let coord = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "统筹群",
                "workspace": repo_dir.to_str().unwrap(),
                "clientRequestId": "g1b-coord-create-1",
                "owner": {
                    "name": "统筹群主",
                    "templateName": "coord_tmpl",
                    "overrides": {
                        "toolsSubset": [
                            "read_file", "list_dir", "glob_file", "grep_file",
                            "group_create_child", "group_external_send", "group_external_read",
                            "group_external_decide", "group_workspace_status",
                            "group_workspace_merge", "group_workspace_reclaim"
                        ]
                    }
                },
                "members": [
                    {
                        "name": "规划员",
                        "templateName": "coord_tmpl",
                        "overrides": {
                            "toolsSubset": ["read_file", "write_file", "edit_file", "list_dir"],
                            "writablePaths": ["openspec/**", "Docs/**", "docs/**", "*.md"]
                        }
                    },
                    {
                        "name": "审查员",
                        "templateName": "coord_tmpl",
                        "overrides": {
                            "toolsSubset": ["read_file", "list_dir", "group_external_read", "group_workspace_status"]
                        }
                    }
                ]
            }),
        )
        .await
        .unwrap();
        let coord_gid = coord["group"]["id"].as_str().unwrap().to_owned();
        let owner_mid = coord["initialMemberIds"][0].as_str().unwrap().to_owned();
        let planner_mid = coord["initialMemberIds"][1].as_str().unwrap().to_owned();
        let reviewer_mid = coord["initialMemberIds"][2].as_str().unwrap().to_owned();
        assert_eq!(coord["group"]["workspaceIsolationEnabled"], false);

        // Mobile guards: reject workspaceIsolationEnabled, group.workspace.merge, and writablePaths edits.
        assert_eq!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.create",
                &json!({"workspace": repo_dir.to_str().unwrap(), "workspaceIsolationEnabled": true, "owner": {"name": "A", "templateName": "coord_tmpl"}})
            )
            .unwrap_err()
            .code,
            -32602
        );
        assert_eq!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.update",
                &json!({"groupId": coord_gid, "workspaceIsolationEnabled": true})
            )
            .unwrap_err()
            .code,
            -32602
        );
        assert_eq!(
            rpc::check_mobile(&core, "phone", "group.workspace.merge", &json!({"groupId": coord_gid}))
                .unwrap_err()
                .code,
            -32601
        );
        assert_eq!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.member.update",
                &json!({"groupId": coord_gid, "memberId": planner_mid, "overrides": {"peerNotes": "note"}})
            )
            .unwrap_err()
            .code,
            -32602
        );
        assert_eq!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.member.update",
                &json!({"groupId": coord_gid, "memberId": planner_mid, "clearOverrides": true})
            )
            .unwrap_err()
            .code,
            -32602
        );
        // Mobile CAN update peerNotes if it preserves existing writablePaths verbatim.
        assert!(
            rpc::check_mobile(
                &core,
                "phone",
                "group.member.update",
                &json!({
                    "groupId": coord_gid,
                    "memberId": planner_mid,
                    "overrides": {
                        "peerNotes": "ok",
                        "writablePaths": ["openspec/**", "Docs/**", "docs/**", "*.md"]
                    }
                })
            )
            .is_ok()
        );

        // Non-git group cannot enable workspaceIsolationEnabled.
        let non_git_grp = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "非Git群",
                "workspace": non_git.to_str().unwrap(),
                "owner": {"name": "甲", "templateName": "coord_tmpl"}
            }),
        )
        .await
        .unwrap();
        let non_git_err = rpc::route(
            &core,
            1,
            None,
            "group.update",
            &json!({"groupId": non_git_grp["group"]["id"], "workspaceIsolationEnabled": true}),
        )
        .await
        .unwrap_err();
        assert!(
            non_git_err.message.contains("not_a_git_repo"),
            "{}",
            non_git_err.message
        );

        // 2. Physical writablePaths enforcement via model::tool (covers both gateway & external bridge).
        let denied_write = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &planner_mid,
            &json!({"id": "c-deny-src", "name": "write_file", "input": {"path": "src/main.rs", "content": "HACKED"}}),
        )
        .await
        .unwrap();
        assert_eq!(denied_write["ok"], false);
        assert!(
            denied_write["error"].as_str().unwrap().contains("writable_paths_denied"),
            "{denied_write}"
        );
        assert_eq!(std::fs::read_to_string(repo_dir.join("src/main.rs")).unwrap(), "fn main() {}\n");

        // 3. Default workspaceIsolationEnabled == false rejects group_create_child(git_worktree) & logs audit.
        let disabled_err = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({
                "id": "c-child-disabled",
                "name": "group_create_child",
                "input": {
                    "title": "子群A",
                    "clientRequestId": "child-req-disabled",
                    "workspaceMode": "git_worktree",
                    "members": [{"name": "编码员", "rolePreset": "dev-coder"}]
                }
            }),
        )
        .await
        .unwrap_err();
        assert!(
            disabled_err.message.contains("workspace_isolation_disabled"),
            "{}",
            disabled_err.message
        );
        let audit_decision: String = core
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT decision FROM delegation_audit WHERE call_id='c-child-disabled'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audit_decision, "denied:workspace_isolation_disabled");

        // 4. Enable workspaceIsolationEnabled via group.update and spawn isolated child with dev-coder + same-named 审查员.
        let updated = rpc::route(
            &core,
            1,
            None,
            "group.update",
            &json!({"groupId": coord_gid, "workspaceIsolationEnabled": true}),
        )
        .await
        .unwrap();
        assert_eq!(updated["group"]["workspaceIsolationEnabled"], true);

        let child1_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({
                "id": "c-child-1",
                "name": "group_create_child",
                "input": {
                    "title": "子群A",
                    "clientRequestId": "child-req-1",
                    "workspaceMode": "git_worktree",
                    "branch": "aliasagent/g1b-child-a",
                    "members": [
                        {"name": "编码员", "rolePreset": "dev-coder"},
                        {"name": "审查员", "rolePreset": "dev-reviewer"}
                    ]
                }
            }),
        )
        .await
        .unwrap();
        let child1: Value = serde_json::from_str(child1_res["content"].as_str().unwrap()).unwrap();
        let child1_id = child1["groupId"].as_str().unwrap().to_owned();
        let child1_ws = PathBuf::from(child1["workspace"].as_str().unwrap());
        assert_eq!(child1["workspaceMode"], "git_worktree");
        assert_eq!(child1["branch"], "aliasagent/g1b-child-a");
        assert!(child1_ws.is_dir());

        // Verify child1 coder received write_file/run_command (NOT owner's zero-write subset).
        let child1_coder_id = child1["members"][0]["id"].as_str().unwrap();
        let child1_coder_names = chat::test_member_tool_names(&core, &child1_id, child1_coder_id).unwrap();
        assert!(child1_coder_names.iter().any(|n| n == "write_file"));
        assert!(child1_coder_names.iter().any(|n| n == "run_command"));

        // 5. Coordinator sibling 审查员 (same name as child member!) auto-received read-only external_participants!
        let rev_st = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &reviewer_mid,
            &json!({"id": "c-rev-st", "name": "group_workspace_status", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap();
        let rev_st_json: Value = serde_json::from_str(rev_st["content"].as_str().unwrap()).unwrap();
        assert_eq!(rev_st_json["branch"], "aliasagent/g1b-child-a");
        // Reviewer lacks send/delegate so merge must be denied.
        assert!(
            chat::test_member_tool_call(
                &core,
                &coord_gid,
                &reviewer_mid,
                &json!({"id": "c-rev-merge", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
            )
            .await
            .is_err()
        );

        // 6. Dirty child worktree -> merge denied (`child_worktree_dirty`), Agent reclaim denied (`workspace_dirty`), `force` param rejected.
        std::fs::write(child1_ws.join("src/feat_a.rs"), "pub fn a() -> i32 { 1 }\n").unwrap();
        let dirty_merge_err = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-dirty", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap_err();
        assert!(
            dirty_merge_err.message.contains("child_worktree_dirty"),
            "{}",
            dirty_merge_err.message
        );
        let dirty_reclaim_err = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-reclaim-dirty", "name": "group_workspace_reclaim", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap_err();
        assert!(
            dirty_reclaim_err.message.contains("workspace_dirty"),
            "{}",
            dirty_reclaim_err.message
        );
        assert!(
            chat::test_member_tool_call(
                &core,
                &coord_gid,
                &owner_mid,
                &json!({"id": "c-reclaim-force", "name": "group_workspace_reclaim", "input": {"groupId": child1_id, "force": true}}),
            )
            .await
            .is_err()
        );

        // 7. Commit in child1; verify branch_mismatch guard when child switches branch, then switch back.
        git_stdout(Some(child1_ws.to_str().unwrap()), &["add", "-A"]).unwrap();
        git_stdout(Some(child1_ws.to_str().unwrap()), &["commit", "-m", "feat a"]).unwrap();
        git_stdout(Some(child1_ws.to_str().unwrap()), &["checkout", "-b", "stray-branch"]).unwrap();
        let mismatch_err = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-mismatch", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap_err();
        assert!(
            mismatch_err.message.contains("branch_mismatch"),
            "{}",
            mismatch_err.message
        );
        git_stdout(Some(child1_ws.to_str().unwrap()), &["checkout", "aliasagent/g1b-child-a"]).unwrap();

        // 8. Dirty source main repo (`Docs/plan.md`) -> merge denied (`source_repo_dirty`), then commit Docs/plan.md.
        std::fs::write(repo_dir.join("Docs/plan.md"), "# Plan\n").unwrap();
        let src_dirty_err = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-srcdirty", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap_err();
        assert!(
            src_dirty_err.message.contains("source_repo_dirty"),
            "{}",
            src_dirty_err.message
        );
        git_stdout(Some(repo_dir.to_str().unwrap()), &["add", "-A"]).unwrap();
        git_stdout(Some(repo_dir.to_str().unwrap()), &["commit", "-m", "docs: add plan"]).unwrap();

        // 9. Revoking owner's external_participants denies merge/reclaim even though parent_group_id still points to coord_gid!
        let owner_pid: String = core
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT id FROM external_participants WHERE target=?1 AND source=?2 AND member=?3 AND revoked IS NULL",
                params![child1_id, coord_gid, owner_mid],
                |r| r.get(0),
            )
            .unwrap();
        core.db
            .lock()
            .unwrap()
            .execute(
                "UPDATE external_participants SET revoked=?1 WHERE id=?2",
                params![now_ms(), owner_pid],
            )
            .unwrap();
        assert!(
            chat::test_member_tool_call(
                &core,
                &coord_gid,
                &owner_mid,
                &json!({"id": "c-merge-revoked", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
            )
            .await
            .is_err()
        );
        core.db
            .lock()
            .unwrap()
            .execute(
                "UPDATE external_participants SET revoked=NULL WHERE id=?1",
                params![owner_pid],
            )
            .unwrap();

        // 10. Clean merge succeeds, and re-running is idempotent (`alreadyMerged: true`).
        let merged_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-ok", "name": "group_workspace_merge", "input": {"groupId": child1_id, "commitMessage": "merge: child a"}}),
        )
        .await
        .unwrap();
        let merged: Value = serde_json::from_str(merged_res["content"].as_str().unwrap()).unwrap();
        assert_eq!(merged["merged"], true);
        assert_eq!(merged["alreadyMerged"], false);
        assert!(repo_dir.join("src/feat_a.rs").is_file());

        let merged_again_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-idem", "name": "group_workspace_merge", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap();
        let merged_again: Value = serde_json::from_str(merged_again_res["content"].as_str().unwrap()).unwrap();
        assert_eq!(merged_again["merged"], true);
        assert_eq!(merged_again["alreadyMerged"], true);

        // 11. Merge conflict test: auto `git merge --abort` keeps source repo clean and returns `conflictFiles`.
        let child2_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({
                "id": "c-child-2",
                "name": "group_create_child",
                "input": {
                    "title": "子群冲突",
                    "clientRequestId": "child-req-2",
                    "workspaceMode": "git_worktree",
                    "branch": "aliasagent/g1b-child-conflict",
                    "members": [{"name": "编码员2", "rolePreset": "dev-coder"}]
                }
            }),
        )
        .await
        .unwrap();
        let child2: Value = serde_json::from_str(child2_res["content"].as_str().unwrap()).unwrap();
        let child2_id = child2["groupId"].as_str().unwrap().to_owned();
        let child2_ws = PathBuf::from(child2["workspace"].as_str().unwrap());

        std::fs::write(child2_ws.join("hello.txt"), "child2-change\n").unwrap();
        git_stdout(Some(child2_ws.to_str().unwrap()), &["add", "-A"]).unwrap();
        git_stdout(Some(child2_ws.to_str().unwrap()), &["commit", "-m", "child2 edit"]).unwrap();

        std::fs::write(repo_dir.join("hello.txt"), "main-change\n").unwrap();
        git_stdout(Some(repo_dir.to_str().unwrap()), &["add", "-A"]).unwrap();
        git_stdout(Some(repo_dir.to_str().unwrap()), &["commit", "-m", "main edit"]).unwrap();

        let conflict_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-merge-conflict", "name": "group_workspace_merge", "input": {"groupId": child2_id}}),
        )
        .await
        .unwrap();
        let conflict: Value = serde_json::from_str(conflict_res["content"].as_str().unwrap()).unwrap();
        assert_eq!(conflict["merged"], false);
        assert_eq!(conflict["conflicted"], true);
        assert_eq!(conflict["conflictFiles"], json!(["hello.txt"]));
        // Source repo must be completely clean after automatic `git merge --abort`.
        let src_status = git_stdout(Some(repo_dir.to_str().unwrap()), &["status", "--porcelain"]).unwrap();
        assert!(src_status.is_empty(), "source repo must be clean after abort: {src_status}");

        // 12. Clean reclaim on child1 and child2 removes worktrees while keeping history intact.
        let rec1_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({"id": "c-reclaim-1", "name": "group_workspace_reclaim", "input": {"groupId": child1_id}}),
        )
        .await
        .unwrap();
        let rec1: Value = serde_json::from_str(rec1_res["content"].as_str().unwrap()).unwrap();
        assert_eq!(rec1["state"], "reclaimed");
        assert!(!child1_ws.exists());

        let rec2 = rpc::route(
            &core,
            1,
            None,
            "group.workspace.reclaim",
            &json!({"groupId": child2_id}),
        )
        .await
        .unwrap();
        assert_eq!(rec2["state"], "reclaimed");
        assert!(!child2_ws.exists());

        drop(core);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn group_create_child_rejects_readonly_template_for_dev_coder_and_lists_candidates() {
        use crate::native::{chat, fixture, rpc};
        let base = std::env::temp_dir().join(format!("aliasagent-child-preset-{}", crate::native::new_id()));
        let repo_dir = base.join("repo");
        let data_root = base.join("data");
        std::fs::create_dir_all(&repo_dir).unwrap();
        std::fs::create_dir_all(&data_root).unwrap();
        init_temp_git_repo(&repo_dir);

        let (core, _rx) = fixture::with_pipe(&data_root);
        let cfg = json!({
            "providers": {
                "gateway": {
                    "api_key": "test-key",
                    "base_url": "https://example.invalid/v1",
                    "models": [
                        {"id": "gpt-4o", "context_window": 32768},
                        {"id": "secret-model-name", "context_window": 32768}
                    ]
                }
            },
            "agent_types": {
                "coord_readonly": {
                    "provider": "gateway",
                    "model": "gpt-4o",
                    "system_prompt": "readonly coordinator",
                    "tools": ["read_file", "list_dir", "group_create_child", "group_external_send", "group_external_read", "group_workspace_status", "group_workspace_merge", "group_workspace_reclaim"],
                    "tools_explicit": true,
                    "max_context_tokens": 32768
                },
                "dev_gw_full": {
                    "provider": "gateway",
                    "model": "secret-model-name",
                    "system_prompt": "gw dev",
                    "tools": ["read_file", "write_file", "edit_file", "run_command", "list_dir"],
                    "tools_explicit": true,
                    "max_context_tokens": 32768
                },
                "dev_codex_full": {
                    "provider": "@local/codex",
                    "model": "gpt-6.3-astra",
                    "system_prompt": "codex dev",
                    "tools": ["read_file", "write_file", "edit_file", "run_command", "list_dir"],
                    "tools_explicit": true
                },
                "codex_readonly": {
                    "provider": "@local/codex",
                    "model": "gpt-6.3-astra",
                    "system_prompt": "codex readonly",
                    "tools": ["read_file", "run_command"],
                    "tools_explicit": true
                }
            }
        });
        std::fs::write(&core.config, serde_json::to_vec_pretty(&cfg).unwrap()).unwrap();
        *core.config_guard.lock().unwrap() = None;

        let created = rpc::route(
            &core,
            1,
            None,
            "group.create",
            &json!({
                "title": "Readonly Coord Parent",
                "workspace": repo_dir.to_string_lossy(),
                "workspaceIsolationEnabled": true,
                "owner": {"name": "统筹群主", "templateName": "coord_readonly"}
            }),
        )
        .await
        .unwrap();
        let coord_gid = created["group"]["id"].as_str().unwrap().to_owned();
        let owner_mid = created["group"]["ownerMemberId"].as_str().unwrap().to_owned();

        // 1. Omitting templateName inherits coord_readonly -> hard rejected with missing tools & candidates.
        let rej = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({
                "id": "c-reject-coder",
                "name": "group_create_child",
                "input": {
                    "title": "Broken Child",
                    "workspaceMode": "git_worktree",
                    "clientRequestId": "req-broken-1",
                    "members": [
                        {"name": "编码员", "rolePreset": "dev-coder"}
                    ]
                }
            }),
        )
        .await
        .unwrap_err();
        let rej_text = rej.message.as_str();
        assert!(rej_text.contains("preset_required_tools_missing"), "{rej_text}");
        assert!(rej_text.contains("write_file"), "{rej_text}");
        assert!(rej_text.contains("edit_file"), "{rej_text}");
        assert!(rej_text.contains("run_command"), "{rej_text}");
        assert!(rej_text.contains("dev_gw_full"), "{rej_text}");
        assert!(rej_text.contains("dev_codex_full"), "{rej_text}");
        assert!(!rej_text.contains("codex_readonly"), "missing write/edit must not be listed: {rej_text}");
        assert!(!rej_text.contains("secret-model-name"), "must never leak model/provider: {rej_text}");
        // Verify zero child groups or worktrees were created on rejection.
        let wt_parent = base.join("repo-worktrees");
        assert!(!wt_parent.exists() || std::fs::read_dir(&wt_parent).unwrap().count() == 0);

        // 2. Passing explicit writable templateName (both gateway and @local/codex) succeeds!
        let ok_res = chat::test_member_tool_call(
            &core,
            &coord_gid,
            &owner_mid,
            &json!({
                "id": "c-ok-coder",
                "name": "group_create_child",
                "input": {
                    "title": "Valid Child",
                    "workspaceMode": "git_worktree",
                    "clientRequestId": "req-valid-1",
                    "members": [
                        {"name": "子群主", "rolePreset": "dev-owner", "templateName": "dev_codex_full"},
                        {"name": "编码员", "rolePreset": "dev-coder", "templateName": "dev_gw_full"}
                    ]
                }
            }),
        )
        .await
        .unwrap();
        let ok_json: Value = serde_json::from_str(ok_res["content"].as_str().unwrap()).unwrap();
        let child_id = ok_json["groupId"].as_str().unwrap();
        let _ = rpc::route(&core, 1, None, "group.workspace.reclaim", &json!({"groupId": child_id})).await;

        drop(core);
        let _ = std::fs::remove_dir_all(&base);
    }
}
