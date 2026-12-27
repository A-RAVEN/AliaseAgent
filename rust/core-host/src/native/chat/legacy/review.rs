//! A local request can display the native question. The transport has no
//! operation for accepting it. Never prompt during startup, preview or tests.
use super::*;
#[cfg(all(windows, debug_assertions, feature = "legacy-maintenance"))]
mod maintenance;
use crate::native::{isolation, resources};
#[cfg(all(windows, debug_assertions, feature = "legacy-maintenance"))]
pub(in crate::native) use maintenance::maintain;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(PartialEq)]
struct Plan {
    ids: Vec<String>,
    files: BTreeMap<PathBuf, String>,
    report: Value,
}

fn plain(path: &Path) -> Result<(), RpcError> {
    let info = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let link = {
        use std::os::windows::fs::MetadataExt;
        info.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let link = info.is_symlink();
    if link {
        return Err(invalid("检测到链接，无法核实清理范围"));
    }
    Ok(())
}

pub(super) fn identity(core: &Core) -> Result<(), RpcError> {
    plain(&core.root)?;
    let path = core.root.join("aliasagent.db");
    plain(&path)?;
    isolation::single_link(&fs::File::open(&path)?, &path)?;
    Ok(())
}

fn checked_file(root: &Path, path: &Path, deleting: bool) -> Result<(fs::File, String), RpcError> {
    let mut next = root.to_owned();
    for part in path
        .strip_prefix(root)
        .map_err(|_| invalid("文件不在开发版目录"))?
        .components()
    {
        if !matches!(part, std::path::Component::Normal(_)) {
            return Err(invalid("无效的托管路径"));
        }
        next.push(part);
        plain(&next)?;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if deleting {
            options.access_mode(0x80000000 | 0x10000);
        }
    }
    let mut file = options.open(path)?;
    let info = file.metadata()?;
    if !info.is_file() {
        return Err(invalid("托管文件类型变动"));
    }
    isolation::single_link(&file, path)?;
    let mut hash = Sha256::new();
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        let mut name = [0u16; 32768];
        let mut data = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file is live and buffers have the stated capacity.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                name.as_mut_ptr(),
                name.len() as u32,
                0,
            )
        } as usize;
        if len == 0
            || len >= name.len()
            || PathBuf::from(String::from_utf16_lossy(&name[..len]))
                != root.canonicalize()?.join(path.strip_prefix(root).unwrap())
            || unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut data) } == 0
            || data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(invalid("文件身份无法核实"));
        }
        for n in [
            data.dwVolumeSerialNumber,
            data.nFileIndexHigh,
            data.nFileIndexLow,
        ] {
            hash.update(n.to_le_bytes());
        }
    }
    hash.update(format!("{:?} {:?}", info.created().ok(), info.modified()?));
    std::io::copy(&mut file, &mut hash)?;
    Ok((file, format!("{:x}", hash.finalize())))
}

#[cfg(windows)]
fn unlink(file: fs::File) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: mark only the same open handle whose identity and digest matched.
    unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&disposition as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&disposition) as u32,
        ) != 0
    }
}
#[cfg(not(windows))]
fn unlink(_: fs::File) -> bool {
    false
}

fn paths(core: &Core, db: &Connection) -> Result<std::collections::BTreeSet<PathBuf>, RpcError> {
    let mut paths = std::collections::BTreeSet::new();
    let mut stmt=db.prepare("SELECT DISTINCT json_extract(j.value,'$.path') FROM messages m,json_each(NULLIF(m.attachments,'')) j
       WHERE m.session_id IN (SELECT sid FROM legacy_scope) AND j.type='object' AND json_type(j.value,'$.path')='text'")?;
    for p in stmt.query_map([], |r| r.get::<_, String>(0))? {
        let path = PathBuf::from(p?);
        if path.starts_with(core.root.join("attachments")) {
            paths.insert(path);
        }
    }
    let mut scopes=db.prepare("SELECT id,NULL FROM sessions WHERE id IN (SELECT sid FROM legacy_scope)
      UNION ALL SELECT group_session_id,id FROM group_members WHERE group_session_id IN (SELECT sid FROM legacy_scope)")?;
    for row in scopes.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })? {
        let (sid, mid) = row?;
        let owner = resources::owner_dir(core, &sid, mid.as_deref());
        let key = mid.map_or_else(|| sid.clone(), |m| format!("{sid}::{m}"));
        let spill = core.root.join("spill").join(history::spill_dir(&key));
        for dir in [owner, spill] {
            if !dir.try_exists()? {
                continue;
            }
            plain(dir.parent().unwrap())?;
            plain(&dir)?;
            for entry in fs::read_dir(&dir)? {
                let path = entry?.path();
                if path.file_name().is_some_and(|n| n == "calls")
                    && path.starts_with(core.root.join("generated-images"))
                {
                    plain(&path)?;
                    for request in fs::read_dir(path)? {
                        let request = request?.path();
                        plain(&request)?;
                        for receipt in fs::read_dir(request)? {
                            paths.insert(receipt?.path());
                        }
                    }
                } else {
                    paths.insert(path);
                }
            }
        }
    }
    Ok(paths)
}

fn recognized(root: &Path, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let id = |s: &str| uuid::Uuid::parse_str(s).is_ok_and(|v| v.to_string() == s);
    if path.parent() == Some(root.join("attachments").as_path()) {
        return name.split_once('_').is_some_and(|(key, _)| id(key));
    }
    if path.starts_with(root.join("spill")) {
        return name.split_once('-').is_some_and(|(n, s)| {
            n.len() >= 6
                && n.parse::<u32>().is_ok()
                && matches!(s, "stdout.txt" | "stderr.txt" | "content.txt" | "skill.txt")
        });
    }
    path.starts_with(root.join("generated-images"))
        && (name.strip_prefix("img_").is_some_and(id)
            || name.strip_suffix(".json").is_some_and(id)
                && path
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .is_some_and(id))
}

// Reconcile actual application references. A plausible file name only
// identifies a candidate, never permission to remove an arbitrary file.
fn proven(
    core: &Core,
    conn: &Connection,
    candidates: &std::collections::BTreeSet<PathBuf>,
) -> Result<std::collections::BTreeSet<PathBuf>, RpcError> {
    let mut owned = std::collections::BTreeSet::new();
    let mut scopes=conn.prepare("SELECT id,NULL FROM sessions WHERE id IN (SELECT sid FROM legacy_scope)
      UNION ALL SELECT group_session_id,id FROM group_members WHERE group_session_id IN (SELECT sid FROM legacy_scope)")?;
    for row in scopes.query_map([], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })? {
        let (sid, mid) = row?;
        let owner = resources::owner_dir(core, &sid, mid.as_deref());
        for path in candidates.iter().filter(|p| p.parent() == Some(&owner)) {
            if !recognized(&core.root, path) {
                continue;
            }
            checked_file(&core.root, path, false)?;
            let bytes = resources::bounded_read(path, 32 * 1024 * 1024)?;
            if resources::probe(&bytes).is_err() {
                continue;
            }
            let hash = format!("{:x}", Sha256::digest(&bytes));
            let expected = owner.join(format!("img_{}", resources::key(json!([sid, mid, hash]))));
            if *path == expected {
                owned.insert(path.clone());
            }
        }
        // The picture tool keys its receipts by the lease request, not the
        // client send id. Resolve the request through the grant or the step.
        let mut receipts=conn.prepare("SELECT DISTINCT g.scope,a.call_id FROM work_audit a
           JOIN work_grants g ON g.execution=a.execution AND g.member=a.member
           WHERE a.sid=?1 AND a.member IS ?2 AND a.tool='generate_image'
           UNION SELECT DISTINCT json_extract(s.detail,'$.requestId'),a.call_id
             FROM group_activities a JOIN group_task_evidence e ON e.group_id=a.group_id AND e.ref=a.id AND e.kind='toolSummaries'
             JOIN group_task_evidence s ON s.group_id=e.group_id AND s.client_send_id=e.client_send_id AND s.kind='steps'
             WHERE a.group_id=?1 AND a.member_id IS ?2 AND a.tool_name='generate_image'
              AND json_extract(s.detail,'$.memberId')=?2 AND json_type(s.detail,'$.requestId')='text'
           UNION SELECT json_extract(t.value,'$.runId'),json_extract(t.value,'$.id')
             FROM messages m,json_each(NULLIF(m.tool_calls,'')) t WHERE m.session_id=?1 AND ?2 IS NULL
              AND json_extract(t.value,'$.name')='generate_image' AND json_type(t.value,'$.runId')='text'
              AND json_type(t.value,'$.id')='text'")?;
        for row in receipts.query_map(params![sid, mid], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (request, call) = row?;
            {
                let path = owner
                    .join("calls")
                    .join(resources::key(json!([request])))
                    .join(resources::key(json!([call])))
                    .with_extension("json");
                if !candidates.contains(&path) {
                    continue;
                }
                checked_file(&core.root, &path, false)?;
                let Ok(receipt) =
                    serde_json::from_slice::<Value>(&resources::bounded_read(&path, 1024 * 1024)?)
                else {
                    continue;
                };
                if receipt["ok"] == false
                    && receipt["unknown"] != true
                    && receipt["error"].is_string()
                    && receipt["attachment_id"].is_null()
                {
                    owned.insert(path);
                    continue;
                }
                let Some(id) = receipt["attachment_id"].as_str() else {
                    continue;
                };
                let Some(image) = resources::path_for(core, &sid, mid.as_deref(), id) else {
                    continue;
                };
                if !candidates.contains(&image) || receipt["ok"] != true {
                    continue;
                }
                let Ok(info) =
                    resources::probe(&resources::bounded_read(&image, 32 * 1024 * 1024)?)
                else {
                    continue;
                };
                if info["mediaType"]==receipt["media_type"] &&
                   conn.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND author IS ?2 AND
                   (instr(tool_calls,?3) OR instr(attachments,?3)))",params![sid,mid,id],|r|r.get::<_,bool>(0))?{
                    owned.insert(path);owned.insert(image);
                }
            }
        }
    }
    for path in candidates {
        if !recognized(&core.root, path) || !path.try_exists()? {
            continue;
        }
        if path.starts_with(core.root.join("attachments")) {
            checked_file(&core.root, path, false)?;
            if conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages m,json_each(NULLIF(m.attachments,'')) j WHERE
                m.session_id IN (SELECT sid FROM legacy_scope) AND m.role='user' AND j.type='object'
                AND json_extract(j.value,'$.path')=?)",
                [path.to_str()],
                |r| r.get::<_, bool>(0),
            )? && resources::probe(&resources::bounded_read(path, 32 * 1024 * 1024)?).is_ok()
            {
                owned.insert(path.clone());
            }
        } else if path.starts_with(core.root.join("spill")) {
            if conn.query_row("SELECT EXISTS(SELECT 1 FROM messages m WHERE m.session_id IN (SELECT sid FROM legacy_scope)
               AND instr(m.tool_calls,?1) AND EXISTS(SELECT 1 FROM json_tree(m.tool_calls) j WHERE j.value=?2))",
                params![path.file_name().and_then(|s|s.to_str()),path.to_str()],|r|r.get::<_,bool>(0))?{owned.insert(path.clone());}
        }
    }
    Ok(owned)
}

pub(super) fn freeze_files(core: &Core, conn: &Connection) -> Result<(), RpcError> {
    let boundary: i64 = conn.query_row("SELECT created FROM legacy_boundary", [], |r| r.get(0))?;
    let candidates = paths(core, conn)?;
    for path in proven(core, conn, &candidates)? {
        if !recognized(&core.root, &path) || !path.try_exists()? {
            continue;
        }
        let (file, sum) = checked_file(&core.root, &path, false)?;
        let meta = file.metadata()?;
        if [meta.created()?, meta.modified()?].iter().any(|time| {
            time.duration_since(std::time::UNIX_EPOCH)
                .map_or(true, |t| t.as_millis() > boundary as u128)
        }) {
            continue;
        }
        conn.execute(
            "INSERT INTO legacy_inventory VALUES(?,?)",
            params![path.to_str().ok_or_else(|| invalid("无效托管文件名"))?, sum],
        )?;
    }
    Ok(())
}

fn protected(conn: &Connection, config: &str, name: &str) -> Result<bool, RpcError> {
    if config.to_lowercase().contains(&name.to_lowercase()) {
        return Ok(true);
    }
    Ok(conn.query_row("WITH scope AS (SELECT sid FROM legacy_scope)
     SELECT EXISTS(
       SELECT 1 FROM messages WHERE session_id NOT IN scope AND
         (instr(lower(attachments),lower(?1)) OR instr(lower(content),lower(?1)) OR instr(lower(tool_calls),lower(?1)) OR instr(lower(display_parts),lower(?1)) OR instr(lower(thinking_json),lower(?1)))
       UNION ALL SELECT 1 FROM group_members WHERE group_session_id NOT IN scope AND instr(lower(overrides_json),lower(?1))
       UNION ALL SELECT 1 FROM sessions WHERE id NOT IN scope AND instr(lower(overrides_json),lower(?1))
       UNION ALL SELECT 1 FROM history_messages WHERE sid NOT IN scope AND
        (instr(lower(attachments),lower(?1)) OR instr(lower(content),lower(?1)) OR instr(lower(tools),lower(?1))
         OR instr(lower(display),lower(?1)) OR instr(lower(thinking),lower(?1)))
       UNION ALL SELECT 1 FROM tool_deliveries WHERE sid NOT IN scope AND instr(lower(body),lower(?1))
       UNION ALL SELECT 1 FROM summary_nodes WHERE session_id NOT IN scope AND instr(lower(summary_json),lower(?1))
       UNION ALL SELECT 1 FROM prompt_snapshots WHERE session_id NOT IN scope AND instr(lower(snapshot_json),lower(?1))
       UNION ALL SELECT 1 FROM history_materials WHERE sid NOT IN scope AND instr(lower(reference),lower(?1)))",
       [name], |r|r.get(0))?)
}

fn plan(core: &Core, conn: &Connection, config: &str) -> Result<Plan, RpcError> {
    let mut report = counts(conn, &core.generation)?;
    let ids: Vec<String> = conn
        .prepare("SELECT sid FROM legacy_scope ORDER BY sid")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut files = BTreeMap::new();
    let mut shared = std::collections::BTreeSet::new();
    let mut changed = 0;
    let mut outside = BTreeMap::<String, usize>::new();
    let mut uncertain = std::collections::BTreeSet::new();
    let stage: String =
        conn.query_row("SELECT stage FROM legacy_inventory_state", [], |r| r.get(0))?;
    let retry = stage == "files";
    report["filesOnly"] = json!(retry);
    report["inventoryReady"] = json!(stage != "unknown");
    let mut inventory = BTreeMap::new();
    let mut stmt = conn.prepare(if retry {
        "SELECT path,digest FROM legacy_residue INTERSECT SELECT path,digest FROM legacy_inventory"
    } else {
        "SELECT path,digest FROM legacy_inventory"
    })?;
    for row in stmt.query_map([], |r| {
        Ok((
            PathBuf::from(r.get::<_, String>(0)?),
            r.get::<_, String>(1)?,
        ))
    })? {
        let (path, sum) = row?;
        inventory.insert(path, sum);
    }
    if retry && report["residue"] != inventory.len() {
        return Err(invalid("残留清单与冻结范围不符"));
    }
    let mut current = std::collections::BTreeSet::new();
    if !retry && report["completed"] == false {
        current = paths(core, conn)?;
    }
    if report["completed"] == false {
        current.extend(inventory.keys().cloned());
    }
    for path in current {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid("文件名无法识别"))?;
        if protected(conn, config, name)? {
            shared.insert(path);
            continue;
        }
        if !path.try_exists()? {
            continue;
        }
        if !recognized(&core.root, &path) || !inventory.contains_key(&path) {
            if inventory.contains_key(&path) {
                changed += 1;
            } else {
                let kind = if path.extension().is_some_and(|e| e == "pending") {
                    "pending"
                } else if path.starts_with(core.root.join("spill")) {
                    "spill"
                } else if path.starts_with(core.root.join("attachments")) {
                    "attachment"
                } else if path.extension().is_some_and(|e| e == "json") {
                    "receipt"
                } else {
                    "generated"
                };
                let class = if recognized(&core.root, &path) {
                    "notFrozen"
                } else {
                    "unknownName"
                };
                *outside.entry(format!("{kind}.{class}")).or_default() += 1;
            }
            uncertain.insert(path);
            continue;
        }
        let (_, sum) = checked_file(&core.root, &path, false)?;
        if inventory.get(&path) != Some(&sum) {
            changed += 1;
            uncertain.insert(path);
            continue;
        }
        files.insert(path, sum);
    }
    report["exclusiveFiles"] = json!(files.len());
    report["sharedFiles"] = json!(shared.len());
    report["unverifiedFiles"] = json!(uncertain.len());
    report["fileConflicts"] = json!(changed);
    report["outsideInventory"] = json!(outside);
    if conn.table_exists(None, "legacy_retained")? {
        let kept: Option<String> = conn
            .query_row(
                "SELECT counts FROM legacy_retained WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(raw) = kept {
            report["retainedOutsideInventory"] = serde_json::from_str(&raw)?;
        }
    }
    report["scopeId"] = json!(digest(&json!([ids, files, shared, uncertain, report])));
    Ok(Plan { ids, files, report })
}

fn configuration(core: &Core) -> Result<String, RpcError> {
    let raw = fs::read_to_string(&core.config)?;
    let value: Value = serde_json::from_str(&raw)?;
    if !value.is_object() {
        return Err(invalid("无法核实附件共享关系"));
    }
    Ok(value.to_string())
}

pub(super) fn preview(core: &Core) -> RpcResult {
    let config = configuration(core)?;
    Ok(plan(core, &*db(core)?, &config)?.report)
}

fn eligible(p: &Plan) -> Result<(), RpcError> {
    let r = &p.report;
    if r["inventoryReady"] != true {
        return Err(invalid("原文件清单不完整，已停止清理"));
    }
    if r["filesOnly"] == true
        && r["remaining"] == 0
        && r["unverifiedFiles"] == 0
        && r["completed"] == false
    {
        return Ok(());
    }
    if r["completed"] != false
        || p.ids.is_empty()
        || r["remaining"] != p.ids.len()
        || [
            "changed",
            "unsettledSessions",
            "unsettledVideos",
            "newChildren",
            "crossLinks",
            "mixedAudio",
            "residue",
            "unverifiedFiles",
        ]
        .iter()
        .any(|k| r[*k] != 0)
    {
        return Err(invalid(
            "范围已变动、存在跨群引用、未决操作或文件归属不明。未执行清理，请查看范围预览",
        ));
    }
    Ok(())
}

fn remove_rows(tx: &Connection, plan: &Plan) -> Result<(), RpcError> {
    eligible(plan)?;
    remove_authorized(tx, plan)
}

fn remove_authorized(tx: &Connection, plan: &Plan) -> Result<(), RpcError> {
    if plan.report["filesOnly"] == true {
        return Ok(());
    }
    tx.execute("UPDATE legacy_inventory_state SET stage='files'", [])?;
    // Foreign keys alone do not cover idempotency receipts / cross-group
    // audits / drafts / edit versions. Remove only rows bound to this scope.
    tx.execute_batch("DELETE FROM video_uploads WHERE group_id IN (SELECT sid FROM legacy_scope);
       UPDATE group_create_receipts SET member_ids='[]' WHERE group_id IN (SELECT sid FROM legacy_scope);
       UPDATE caller_receipts SET participant='',seq=0,request=NULL WHERE target IN (SELECT sid FROM legacy_scope);
       DELETE FROM delegation_audit WHERE target IN (SELECT sid FROM legacy_scope) OR source IN (SELECT sid FROM legacy_scope);
       DELETE FROM delegations WHERE target IN (SELECT sid FROM legacy_scope) OR source IN (SELECT sid FROM legacy_scope);
       DELETE FROM audio_versions WHERE anchor IN (SELECT id FROM videos WHERE session_id IN (SELECT sid FROM legacy_scope)
         OR draft_group IN (SELECT sid FROM legacy_scope));
       DELETE FROM videos WHERE session_id IS NULL AND draft_group IN (SELECT sid FROM legacy_scope);")?;
    // Always remove leaves first. Never detach, reparent or cancel a writer.
    while tx.execute("DELETE FROM sessions WHERE id IN (SELECT sid FROM legacy_scope)
      AND NOT EXISTS(SELECT 1 FROM sessions c WHERE c.parent_session_id=sessions.id OR c.parent_group_id=sessions.id)",[])?!=0 {}
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id IN (SELECT sid FROM legacy_scope))",
        [],
        |r| r.get::<_, bool>(0),
    )? || tx.prepare("PRAGMA foreign_key_check")?.exists([])?
    {
        return Err(failed("关联记录核对失败，已停止清理"));
    }
    for (path, sum) in &plan.files {
        tx.execute(
            "INSERT INTO legacy_residue VALUES(?,?)",
            params![path.to_str().ok_or_else(|| invalid("无效托管文件名"))?, sum],
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn ask(program: &Path, gesture: uuid::Uuid, report: &Value) -> bool {
    use std::{
        io::Read,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    };
    let mut path = [0u16; 32768];
    let mut count = path.len() as u32;
    let mut pid = 0;
    let mut window_pid = 0;
    let pipe = format!(r"\\.\pipe\AliasAgent.Review.{gesture}");
    let start = std::time::Instant::now();
    let mut channel = loop {
        // SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION
        match fs::OpenOptions::new()
            .read(true)
            .custom_flags(0x110000)
            .open(&pipe)
        {
            Ok(p) => break p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && start.elapsed().as_secs() < 3 => {
                std::thread::sleep(std::time::Duration::from_millis(25))
            }
            _ => return false,
        }
    };
    // SAFETY: the pipe stays open, the writable path buffer is sized in UTF16
    // characters and the owned process handle is always released.
    let owner = unsafe {
        if GetNamedPipeServerProcessId(channel.as_raw_handle(), &mut pid) == 0 {
            return false;
        }
        let owner = GetForegroundWindow();
        if owner.is_null() {
            return false;
        }
        GetWindowThreadProcessId(owner, &mut window_pid);
        if window_pid != pid {
            return false;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut count);
        CloseHandle(process);
        if ok == 0 {
            return false;
        }
        owner
    };
    let exe = PathBuf::from(String::from_utf16_lossy(&path[..count as usize]));
    let expected = program.join("shell/dist/AliasAgent.Desktop.exe");
    if !expected.is_file() || exe.canonicalize().ok() != expected.canonicalize().ok() {
        return false;
    }
    let mut scope = [0u8; 64];
    if channel.read_exact(&mut scope).is_err()
        || Some(scope.as_slice()) != report["scopeId"].as_str().map(str::as_bytes)
    {
        return false;
    }

    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
    };
    let title: Vec<_> = "AliasAgent 开发版 · 清理旧对话\0".encode_utf16().collect();
    let message = format!(
        "永久删除开发版升级前的 {} 个会话（含 {} 个子群）、{} 条消息、{} 次请求、{} 个摘要、{} 个媒体条目和 {} 个独占文件？\n\n保留 {} 个共享文件、新会话、配置和登录。无法撤销。选择“否”不做任何更改。\0",
        report["remaining"],
        report["children"],
        report["messages"],
        report["requests"],
        report["summaries"],
        report["media"],
        report["exclusiveFiles"],
        report["sharedFiles"]
    );
    let body: Vec<_> = message.encode_utf16().collect();
    // SAFETY: Both buffers are terminated and live through the synchronous call.
    unsafe {
        MessageBoxW(
            owner,
            body.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
    }
}
#[cfg(not(windows))]
fn ask(_: &Path, _: uuid::Uuid, _: &Value) -> bool {
    false
}

fn live(core: &Core, id: u64, peer: &Arc<tokio::sync::Semaphore>) -> bool {
    !core.tx.is_closed()
        && !core.failing.load(std::sync::atomic::Ordering::Acquire)
        && core.peers.lock().unwrap().get(&id).is_some_and(|p| {
            p.device.is_none() && p.participant.is_none() && Arc::ptr_eq(&p.pending, peer)
        })
}

fn apply(core: &Core, expected: &Plan, id: u64, peer: &Arc<tokio::sync::Semaphore>) -> RpcResult {
    let mut conn = db(core)?;
    let _config = core
        .config_guard
        .try_lock()
        .map_err(|_| invalid("配置正在变动"))?;
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if !development(core)
        || *expected != plan(core, &tx, &configuration(core)?)?
        || expected.ids.iter().any(|s| core.is_busy(s))
    {
        return Err(invalid("范围或执行状态已改变，未清理"));
    }
    remove_rows(&tx, expected)?;
    if !live(core, id, peer) {
        return Err(invalid("发起连接已断开，未清理"));
    }
    tx.commit()?;
    finish_files(core, &mut conn, expected)
}

fn finish_files(core: &Core, conn: &mut Connection, expected: &Plan) -> RpcResult {
    for (path, sum) in &expected.files {
        if let Ok((file, current)) = checked_file(&core.root, path, true)
            && &current == sum
            && unlink(file)
        {
            conn.execute(
                "DELETE FROM legacy_residue WHERE path=? AND digest=?",
                params![path.to_str(), sum],
            )?;
        }
    }
    // Recovery may see a file which was removed before the previous
    // acknowledgement. A now-shared file is always retained.
    let tx = conn.transaction()?;
    let remaining = plan(core, &tx, &configuration(core)?)?;
    if remaining.files.is_empty() && remaining.report["unverifiedFiles"] == 0 {
        tx.execute("DELETE FROM legacy_residue", [])?;
        tx.execute("DELETE FROM legacy_inventory", [])?;
        tx.execute("UPDATE legacy_inventory_state SET stage='done'", [])?;
        tx.execute(
            "UPDATE legacy_boundary SET completed=? WHERE completed IS NULL",
            [now_ms()],
        )?;
    }
    tx.commit()?;
    counts(conn, &core.generation)
}

pub(in crate::native) async fn open(core: &Core, id: u64, p: &Value) -> RpcResult {
    static REVIEW: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    if !development(core)
        || !p.as_object().is_some_and(|v| {
            v.keys()
                .all(|k| matches!(k.as_str(), "scopeId" | "gesture"))
                && v.get("scopeId").is_some_and(Value::is_string)
        })
    {
        return Err(invalid("请先在开发版查看范围，不能通过命令确认删除"));
    }
    let peer = core
        .peers
        .lock()
        .unwrap()
        .get(&id)
        .map(|v| v.pending.clone())
        .ok_or_else(|| invalid("没有本机连接"))?;
    if !live(core, id, &peer) {
        return Err(invalid("此操作仅限本机"));
    }
    let _permit = REVIEW.try_lock().map_err(|_| invalid("已有确认正在进行"))?;
    let expected = plan(core, &*db(core)?, &configuration(core)?)?;
    if expected.report["scopeId"] != p["scopeId"] {
        return Err(invalid("范围已变动，请重新查看"));
    }
    eligible(&expected)?;
    let Some(key) = p.get("gesture") else {
        return Ok(json!({"awaitingOwner":true,"scope":expected.report,
           "message":"请在开发版窗口的旧会话范围中主动打开本机确认。命令不能代为确认。"}));
    };
    let gesture = key
        .as_str()
        .and_then(|s| uuid::Uuid::parse_str(s).ok())
        .ok_or_else(|| invalid("请通过开发版窗口主动操作"))?;
    let report = expected.report.clone();
    let program = core.program.clone();
    if !tokio::task::spawn_blocking(move || ask(&program, gesture, &report))
        .await
        .map_err(|_| failed("无法确认"))?
    {
        return Ok(json!({"cancelled":true}));
    }
    if !live(core, id, &peer) {
        return Err(invalid("连接已中断，未清理"));
    }
    let mut guards = vec![];
    for sid in &expected.ids {
        if core.is_busy(sid) {
            return Err(invalid("存在运行中的任务，未清理"));
        }
        guards.push(idle(sid)?);
    }
    tools::contexts::no_contexts(core, &expected.ids)?;
    let result = apply(core, &expected, id, &peer)?;
    for sid in &expected.ids {
        forget_deleted(core, sid).await;
        core.notify(
            "agent.event",
            json!({"sessionId":sid,"type":"session.list.changed","data":{"deleted":true}}),
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{chat::tests::Scratch, fixture};
    #[test]
    fn generated_receipts_use_server_scope_and_keep_failed_delivery() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let sid = crate::native::chat::tests::tracked_group(&core);
        let dir = resources::owner_dir(&core, &sid, Some("A"));
        let calls = dir.join("calls").join(resources::key(json!(["request"])));
        fs::create_dir_all(&calls).unwrap();
        let id = format!("img_{}", new_id());
        fs::write(dir.join(&id),b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;").unwrap();
        let mut conn = db(&core).unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,author,role,created_at,content,attachments)
          VALUES('image',?,'A','assistant',1,'',?)",
            params![sid, json!([{"attachment_id":id}]).to_string()],
        )
        .unwrap();
        conn.execute("INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,status) VALUES(?,'client','group','hash','completed')",[&sid]).unwrap();
        conn.execute(
            "UPDATE group_tasks SET status='completed' WHERE group_id=?",
            [&sid],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail)
          VALUES(?,'client','steps','step',?)",
            params![
                sid,
                json!({"requestId":"request","memberId":"A"}).to_string()
            ],
        )
        .unwrap();
        for (call, result) in [
            (
                "yes",
                json!({"ok":true,"attachment_id":id,"media_type":"image/gif"}),
            ),
            ("no", json!({"ok":false,"error":"provider declined"})),
        ] {
            conn.execute("INSERT INTO group_activities(id,group_id,member_id,run_id,process_id,call_id,tool_name,position,after_seq,status,control)
             VALUES(?1,?2,'A','run','process',?1,'generate_image',1,0,'done',0)",params![call,sid]).unwrap();
            conn.execute("INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref) VALUES(?,'client','toolSummaries',?)",params![sid,call]).unwrap();
            fs::write(
                calls
                    .join(resources::key(json!([call])))
                    .with_extension("json"),
                result.to_string(),
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO group_briefs(sid,reader,cache_id,request,generation,started,origin,state)
          VALUES(?1,'desktop','cache','brief','old',0,'{}','pending')",
            [&sid],
        )
        .unwrap();
        freeze(&core, &mut conn).unwrap();
        let plan = plan(&core, &conn, "{}").unwrap();
        assert_eq!(plan.files.len(), 3);
        assert_eq!(plan.report["unsettledSessions"], 0);
        assert_eq!(counts(&conn, "old").unwrap()["unsettledSessions"], 1);
    }
    #[test]
    fn frozen_files_no_late_additions_and_residue_scoped() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let mut conn = db(&core).unwrap();
        let dir = resources::owner_dir(&core, "old", None);
        let calls = dir.join("calls").join(new_id());
        fs::create_dir_all(&calls).unwrap();
        let receipt = calls.join(format!("{}.json", new_id()));
        let image=b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0;";
        let generated = dir.join(resources::import_bytes(&core, "old", None, image).unwrap());
        let upload = core
            .root
            .join("attachments")
            .join(format!("{}_photo.png", new_id()));
        fs::create_dir_all(upload.parent().unwrap()).unwrap();
        fs::write(&upload, image).unwrap();
        fs::write(&receipt, b"original").unwrap();
        conn.execute_batch("INSERT INTO sessions(id,created_at,updated_at) VALUES('old',1,1);")
            .unwrap();
        conn.execute("INSERT INTO messages(id,session_id,role,created_at,content,attachments) VALUES('m','old','user',1,'',?)",
            [json!([{"path":upload}]).to_string()]).unwrap();
        freeze(&core, &mut conn).unwrap();
        let plan_a = plan(&core, &conn, "{}").unwrap();
        assert_eq!(plan_a.files.len(), 2);
        assert!(eligible(&plan_a).is_err());
        assert!(!plan_a.files.contains_key(&receipt));
        fs::remove_file(&receipt).unwrap();
        let plan_a = plan(&core, &conn, "{}").unwrap();
        eligible(&plan_a).unwrap();
        let added = dir.join(format!("img_{}", new_id()));
        fs::write(&added, b"late").unwrap();
        freeze(&core, &mut conn).unwrap();
        let drift = plan(&core, &conn, "{}").unwrap();
        assert!(!drift.files.contains_key(&added));
        assert!(eligible(&drift).is_err());
        fs::remove_file(&added).unwrap();
        let tx = conn.transaction().unwrap();
        remove_rows(&tx, &plan_a).unwrap();
        tx.commit().unwrap();
        let retry = plan(&core, &conn, "{}").unwrap();
        assert_eq!(retry.report["filesOnly"], true);
        assert_eq!(retry.files, plan_a.files);
        fs::write(&added, b"later").unwrap();
        fs::write(&generated, b"replaced").unwrap();
        assert!(eligible(&plan(&core, &conn, "{}").unwrap()).is_err());
        assert!(added.is_file());
        #[cfg(windows)]
        {
            let (file, digest) = checked_file(&core.root, &upload, true).unwrap();
            assert_eq!(digest, plan_a.files[&upload]);
            assert!(unlink(file));
            assert!(!upload.exists());
            assert!(generated.is_file());
        }
    }

    #[test]
    fn frozen_tree_shared_avatar_receipts_rollback_and_new_data() {
        let root = Scratch::new();
        let core = fixture::core(&root.0);
        let mut conn = db(&core).unwrap();
        conn.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('top','group',1,1),('solo','single',2,2);
          INSERT INTO sessions(id,kind,created_at,updated_at,parent_group_id) VALUES('nested','group',1,1,'top');
          INSERT INTO sessions(id,kind,created_at,updated_at,parent_session_id) VALUES('tool','single',1,1,'nested');
          INSERT INTO group_create_receipts VALUES('local','req','hash','nested','[]');
          INSERT INTO delegation_audit(source,target,action,decision,at) VALUES('top','nested','test','test',1);
          INSERT INTO messages(id,session_id,role,created_at,content) VALUES('m','nested','user',1,'abc');").unwrap();
        let avatar = core.root.join("attachments").join("shared.jpg");
        fs::create_dir_all(avatar.parent().unwrap()).unwrap();
        fs::write(&avatar, b"avatar").unwrap();
        conn.execute(
            "UPDATE messages SET attachments=?",
            [json!([{"path":avatar}]).to_string()],
        )
        .unwrap();
        freeze(&core, &mut conn).unwrap();
        conn.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('new','group',3,3);
          INSERT INTO messages(id,session_id,role,created_at,content) VALUES('k','new','user',3,'new');").unwrap();
        assert!(eligible(&plan(&core, &conn, "{}").unwrap()).is_err());
        let cfg = json!({"profile":{"avatar_path":avatar}}).to_string();
        let initial = plan(&core, &conn, &cfg).unwrap();
        assert_eq!(initial.report["sharedFiles"], 1);
        assert_eq!(initial.ids.len(), 4);
        assert!(eligible(&initial).is_ok());
        assert!(!live(&core, 10, &Arc::new(tokio::sync::Semaphore::new(1))));
        {
            let tx = conn.transaction().unwrap();
            tx.execute_batch("UPDATE messages SET content='xyz' WHERE id='m';")
                .unwrap();
            let drift = plan(&core, &tx, &cfg).unwrap();
            assert!(drift != initial && eligible(&drift).is_err());
            tx.execute_batch("INSERT INTO delegation_audit(source,target,action,decision,at) VALUES('new','top','test','test',2);").unwrap();
            assert_eq!(counts(&tx, &core.generation).unwrap()["crossLinks"], 1);
        }
        {
            let tx = conn.transaction().unwrap();
            tx.execute_batch("CREATE TEMP TRIGGER disk_full BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT,'full'); END;").unwrap();
            assert!(remove_rows(&tx, &initial).is_err());
        }
        assert!(plan(&core, &conn, &cfg).unwrap() == initial);
        let tx = conn.transaction().unwrap();
        remove_rows(&tx, &initial).unwrap();
        tx.commit().unwrap();
        freeze(&core, &mut conn).unwrap();
        let after = plan(&core, &conn, &cfg).unwrap();
        assert_eq!(after.report["filesOnly"], true);
        assert!(after.files.is_empty());
        assert!(eligible(&after).is_ok());
        conn.execute("UPDATE legacy_boundary SET completed=5", [])
            .unwrap();
        assert!(eligible(&plan(&core, &conn, &cfg).unwrap()).is_err());
        assert_eq!(after.report["remaining"], 0);
        assert_eq!(after.report["excluded"], 1);
        assert_eq!(
            conn.query_row("SELECT content FROM messages", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "new"
        );
        assert_eq!(
            conn.query_row("SELECT member_ids FROM group_create_receipts", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "[]"
        );
        for table in ["delegation_audit"] {
            assert_eq!(
                conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
}
