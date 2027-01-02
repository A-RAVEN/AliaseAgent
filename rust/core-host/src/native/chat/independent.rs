//! Independent local callers. Binding proves identity, never group access.
use super::*;

const SOURCE: &str = "@caller";
const DENIED: &str = "此身份没有有效授权，请核对调用环境和群权限";
#[derive(Default)]
pub(in crate::native) struct Channel {
    id: Option<String>,
    challenge: Option<String>,
}
fn only(p: &Value, keys: &str) -> Result<(), RpcError> {
    if !p
        .as_object()
        .is_some_and(|o| o.keys().all(|k| keys.split_whitespace().any(|s| s == k)))
    {
        return Err(invalid("此入口不接受额外参数或指定作者"));
    }
    Ok(())
}
fn caller(c: &Connection, id: &str) -> Result<String, RpcError> {
    c.query_row(
        "SELECT name FROM independent_callers WHERE id=? AND revoked IS NULL",
        [id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| invalid(DENIED))
}
const DEFAULT_MAX_ACTIVE_GROUPS: i64 = 20;
/// Registration grants nothing: a caller without a policy row keeps these defaults.
fn default_policy() -> Value {
    json!({
        "canCreateGroup": false,
        "canArchiveOwnGroup": false,
        "maxActiveGroups": DEFAULT_MAX_ACTIVE_GROUPS,
        "allowedWorkspaces": [],
        "allowedTemplates": []
    })
}
fn list_json(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(Value::is_array)
        .unwrap_or_else(|| json!([]))
}
fn policy(c: &Connection, id: &str) -> Result<Value, RpcError> {
    let row = c
        .query_row(
            "SELECT can_create_group,can_archive_own_group,max_active_groups,allowed_workspaces_json,allowed_templates_json FROM caller_group_policies WHERE caller=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    Ok(match row {
        Some((create, archive, max, workspaces, templates)) => json!({
            "canCreateGroup": create != 0,
            "canArchiveOwnGroup": archive != 0,
            "maxActiveGroups": max,
            "allowedWorkspaces": list_json(&workspaces),
            "allowedTemplates": list_json(&templates)
        }),
        None => default_policy(),
    })
}
/// Active owned groups are the ones not soft-archived: archiving frees quota.
fn active_owned(c: &Connection, id: &str) -> Result<i64, RpcError> {
    Ok(c.query_row(
        "SELECT count(*) FROM session_ownership o JOIN sessions s ON s.id=o.session_id
         LEFT JOIN session_archives a ON a.session_id=o.session_id
         WHERE o.created_by_caller_id=?1 AND a.session_id IS NULL",
        [id],
        |r| r.get(0),
    )?)
}
/// Workspace allowlists store canonical local directories, without the Windows
/// verbatim prefix that `fs::canonicalize` returns.
fn canonical_dir(raw: &str) -> Result<String, RpcError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(invalid("目录不能为空"));
    }
    let path = std::path::Path::new(s);
    if !path.is_absolute() || !path.is_dir() {
        return Err(invalid(format!("目录不存在或不是本机绝对目录：{s}")));
    }
    let clean = std::fs::canonicalize(path)
        .map_err(|e| invalid(format!("目录无法规范化：{s}：{e}")))?;
    let text = clean.to_string_lossy().into_owned();
    Ok(match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text
            .strip_prefix(r"\\?\")
            .map(str::to_owned)
            .unwrap_or(text),
    })
}
fn part_bool(p: &Value, current: &Value, key: &str) -> Result<bool, RpcError> {
    match &p[key] {
        Value::Null => current[key]
            .as_bool()
            .ok_or_else(|| invalid(format!("{key} 必须是布尔值"))),
        Value::Bool(value) => Ok(*value),
        _ => Err(invalid(format!("{key} 必须是布尔值"))),
    }
}
fn policy_set(c: &Connection, cfg: &Value, p: &Value) -> RpcResult {
    only(
        p,
        "callerId canCreateGroup canArchiveOwnGroup maxActiveGroups allowedWorkspaces allowedTemplates",
    )?;
    let id = required(p, "callerId")?;
    // A revoked or unknown caller never receives a policy row.
    caller(c, id)?;
    let current = policy(c, id)?;
    let create = part_bool(p, &current, "canCreateGroup")?;
    let archive = part_bool(p, &current, "canArchiveOwnGroup")?;
    // Shrinking below the current count only blocks new groups: nothing is archived.
    let max = match &p["maxActiveGroups"] {
        Value::Null => current["maxActiveGroups"]
            .as_i64()
            .unwrap_or(DEFAULT_MAX_ACTIVE_GROUPS),
        value => value
            .as_i64()
            .filter(|n| (1..=200).contains(n))
            .ok_or_else(|| invalid("maxActiveGroups 必须是 1..200 的整数"))?,
    };
    let workspaces = match &p["allowedWorkspaces"] {
        Value::Null => current["allowedWorkspaces"].clone(),
        value => {
            let list = value
                .as_array()
                .ok_or_else(|| invalid("allowedWorkspaces 必须是字符串数组"))?;
            let mut kept: Vec<String> = Vec::new();
            for item in list {
                let raw = item
                    .as_str()
                    .ok_or_else(|| invalid("allowedWorkspaces 必须是字符串数组"))?;
                let dir = canonical_dir(raw)?;
                if !kept.contains(&dir) {
                    kept.push(dir);
                }
            }
            json!(kept)
        }
    };
    let templates = match &p["allowedTemplates"] {
        Value::Null => current["allowedTemplates"].clone(),
        value => {
            let list = value
                .as_array()
                .ok_or_else(|| invalid("allowedTemplates 必须是字符串数组"))?;
            let mut kept: Vec<String> = Vec::new();
            for item in list {
                let name = item
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| invalid("allowedTemplates 每一项必须是非空模板名"))?;
                if !cfg["agent_types"].get(name).is_some_and(Value::is_object) {
                    return Err(invalid(format!("template_not_found: Agent 模板 \"{name}\" 不存在")));
                }
                if !kept.iter().any(|kept| kept == name) {
                    kept.push(name.to_owned());
                }
            }
            json!(kept)
        }
    };
    c.execute(
        "INSERT INTO caller_group_policies(caller,can_create_group,can_archive_own_group,max_active_groups,allowed_workspaces_json,allowed_templates_json,updated_at)
         VALUES(?,?,?,?,?,?,?)
         ON CONFLICT(caller) DO UPDATE SET can_create_group=excluded.can_create_group,can_archive_own_group=excluded.can_archive_own_group,
           max_active_groups=excluded.max_active_groups,allowed_workspaces_json=excluded.allowed_workspaces_json,
           allowed_templates_json=excluded.allowed_templates_json,updated_at=excluded.updated_at",
        params![
            id,
            i64::from(create),
            i64::from(archive),
            max,
            workspaces.to_string(),
            templates.to_string(),
            now_ms()
        ],
    )?;
    Ok(json!({
        "callerId": id,
        "policy": {
            "canCreateGroup": create,
            "canArchiveOwnGroup": archive,
            "maxActiveGroups": max,
            "allowedWorkspaces": workspaces,
            "allowedTemplates": templates
        },
        "activeOwnedGroups": active_owned(c, id)?
    }))
}
/// A restricted action needs an explicit grant on an active caller. Refusals
/// share one `DENIED` so no template, directory or quota detail leaks.
fn granted(c: &Connection, id: &str, right: &str) -> Result<Value, RpcError> {
    caller(c, id)?;
    let policy = policy(c, id)?;
    if policy[right] != true {
        return Err(invalid(DENIED));
    }
    Ok(policy)
}
const MEMBER_KEYS: &str = "name templateName rolePreset overrides";
const CREATE_KEYS: &str = "clientRequestId title workspace owner members commonNotes reactionsEnabled parallelEnabled maxRounds loadWorkspaceInstructions";
/// `participant templates`: narrow discovery inside the caller's allowlist.
fn caller_templates(core: &Core, id: &str, input: &Value) -> RpcResult {
    only(input, "")?;
    let cfg = store::load_config(core)?;
    let c = db(core)?;
    let policy = granted(&c, id, "canCreateGroup")?;
    let mut templates = Vec::new();
    for name in policy["allowedTemplates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if let Some(t) = cfg["agent_types"].get(name).filter(|v| v.is_object()) {
            templates.push(store::caller_summary(&cfg, name, t));
        }
    }
    Ok(json!({
        "templates": templates,
        "rolePresets": store::role_presets(),
        "allowedWorkspaces": policy["allowedWorkspaces"],
        "maxActiveGroups": policy["maxActiveGroups"],
        "activeOwnedGroups": active_owned(&c, id)?
    }))
}
/// A workspace must stay inside an allowed directory. Both sides are canonical,
/// then compared by path component so `..`, junctions and `Repo2` vs `Repo`
/// prefix collisions cannot escape.
fn caller_workspace(raw: &str, allowed: &[String]) -> Result<String, RpcError> {
    let workspace = canonical_dir(raw)?;
    if allowed.is_empty() {
        return Err(invalid("workspace_not_allowed: 该调用者没有获准的工作区"));
    }
    let target = path_parts(&workspace);
    if !allowed.iter().any(|base| {
        let base = path_parts(base);
        !base.is_empty() && target.len() >= base.len() && target[..base.len()] == base[..]
    }) {
        return Err(invalid("workspace_not_allowed: 该目录不在获准的工作区内"));
    }
    Ok(workspace)
}
fn path_parts(plain: &str) -> Vec<String> {
    plain
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn strip_verbatim(text: String) -> String {
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text
            .strip_prefix(r"\\?\")
            .map(str::to_owned)
            .unwrap_or(text),
    }
}
/// Normalizes a workspace path for containment checks: uses `canonical_dir` when
/// the directory still exists on disk (eliminating Windows 8.3 short paths and
/// symlinks), and falls back to lexical normalization when a reclaimed worktree
/// directory no longer exists on disk.
fn normalize_workspace_for_check(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(canon) = canonical_dir(trimmed) {
        return Some(canon);
    }
    let clean = strip_verbatim(trimmed.to_owned());
    let path = std::path::Path::new(&clean);
    if !path.is_absolute() {
        return None;
    }
    let mut normalized = std::path::PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    let out = normalized.to_string_lossy().into_owned();
    if out.is_empty() { None } else { Some(out) }
}
fn workspace_key(canonical: &str) -> String {
    path_parts(canonical).join("/")
}
fn path_in_allowed(candidate: &str, allowed: &[String]) -> bool {
    let target = path_parts(candidate);
    if target.is_empty() {
        return false;
    }
    allowed.iter().any(|base| {
        let base_norm = normalize_workspace_for_check(base).unwrap_or_else(|| base.clone());
        let base_parts = path_parts(&base_norm);
        !base_parts.is_empty()
            && target.len() >= base_parts.len()
            && target[..base_parts.len()] == base_parts[..]
    })
}
fn derive_workspace_caller_name(c: &Connection, canonical: &str) -> Result<String, RpcError> {
    let base_label = std::path::Path::new(canonical)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let trimmed = canonical
                .trim_matches(['\\', '/', ':'])
                .chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                .collect::<String>();
            if trimmed.is_empty() {
                "workspace".to_owned()
            } else {
                format!("drive-{}", trimmed.to_lowercase())
            }
        });
    let base_name = format!("Agent-{base_label}");
    let exists = |name: &str| -> Result<bool, RpcError> {
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM independent_callers WHERE name=? AND revoked IS NULL)",
            [name],
            |r| r.get::<_, bool>(0),
        )?)
    };
    if !exists(&base_name)? {
        return Ok(base_name);
    }
    let short_hash: String = digest(&json!(workspace_key(canonical)))
        .chars()
        .take(4)
        .collect();
    let hashed = format!("{base_name}-{short_hash}");
    if !exists(&hashed)? {
        return Ok(hashed);
    }
    for idx in 2..=9999u32 {
        let candidate = format!("{hashed}-{idx}");
        if !exists(&candidate)? {
            return Ok(candidate);
        }
    }
    Err(invalid("无法为该工作区生成唯一调用者名称"))
}
/// Enforces workspace scope for a caller whose `allowedWorkspaces` is non-empty.
/// Always allows the caller's own 1-on-1 direct room (`external_direct_rooms`),
/// and checks both `sessions.workspace` and `group_workspaces.source_root` so
/// active and reclaimed `git_worktree` child groups remain authorized.
pub(in crate::native) fn enforce_caller_workspace_scope(
    c: &Connection,
    caller_id: &str,
    group_id: &str,
) -> Result<(), RpcError> {
    let pol = policy(c, caller_id)?;
    let allowed: Vec<String> = pol["allowedWorkspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if allowed.is_empty() {
        return Ok(());
    }
    let is_own_direct = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM external_direct_rooms WHERE session_id=?1 AND caller_id=?2)",
        params![group_id, caller_id],
        |r| r.get::<_, bool>(0),
    )?;
    if is_own_direct {
        return Ok(());
    }
    let group_ws: Option<String> = c
        .query_row(
            "SELECT workspace FROM sessions WHERE id=?1",
            [group_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let source_root: Option<String> = c
        .query_row(
            "SELECT source_root FROM group_workspaces WHERE session_id=?1",
            [group_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let candidates: Vec<&str> = [group_ws.as_deref(), source_root.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if candidates.is_empty() {
        return Err(invalid(format!(
            "caller_workspace_mismatch: 调用者受限于工作区 {}，禁止访问无工作区的目标群",
            json!(allowed)
        )));
    }
    let matched = candidates.iter().any(|raw| {
        normalize_workspace_for_check(raw).is_some_and(|norm| path_in_allowed(&norm, &allowed))
    });
    if !matched {
        return Err(invalid(format!(
            "caller_workspace_mismatch: 调用者受限于工作区 {}，禁止跨工作区操作目标群工作区 {}",
            json!(allowed),
            json!(candidates)
        )));
    }
    Ok(())
}
fn member_name(raw: &Value) -> Result<String, RpcError> {
    match raw["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => Ok(name.to_owned()),
        None => Ok(required(raw, "templateName")?.trim().to_owned()),
    }
}
/// Validates one member against the caller allowlists and folds an optional role
/// preset into the stored overrides. Preset tools only ever narrow the template
/// tool set; the caller's own `overrides` are validated by `templates::overrides`.
fn prepare_member(
    cfg: &Value,
    raw: &Value,
    allowed_templates: &[String],
    name: &str,
) -> Result<(Value, Option<Value>), RpcError> {
    if !raw.is_object() {
        return Err(invalid("成员必须是对象"));
    }
    only(raw, MEMBER_KEYS)?;
    let template = required(raw, "templateName")?;
    if !allowed_templates.iter().any(|t| t == template) {
        return Err(invalid("template_not_allowed: 此模板不在调用者获准的范围内"));
    }
    let t = cfg["agent_types"]
        .get(template)
        .filter(|v| v.is_object())
        .ok_or_else(|| invalid(format!("template_not_found: Agent 模板 \"{template}\" 不存在")))?;
    let mut overrides = if raw["overrides"].is_null() {
        json!({})
    } else {
        raw["overrides"].clone()
    };
    if !overrides.is_object() {
        return Err(invalid("overrides 必须是对象"));
    }
    let mut applied = None;
    if let Some(preset_name) = opt(raw, "rolePreset")? {
        let presets = store::role_presets();
        let preset = presets
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["name"] == preset_name)
            .ok_or_else(|| invalid(format!("rolePreset \"{preset_name}\" 不存在")))?;
        let template_tools: Vec<Value> = store::resolved_tools(cfg, t)["tools"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let requested_tools: Option<Vec<String>> = match overrides.get("toolsSubset") {
            None | Some(Value::Null) => None,
            Some(Value::Array(items)) => {
                let mut names = Vec::with_capacity(items.len());
                for item in items {
                    let tool_name = item
                        .as_str()
                        .ok_or_else(|| invalid("overrides.toolsSubset 必须是字符串数组"))?;
                    if !template_tools.iter().any(|t| t.as_str() == Some(tool_name)) {
                        return Err(invalid(format!(
                            "overrides.toolsSubset 包含模板未开放的工具 \"{tool_name}\""
                        )));
                    }
                    names.push(tool_name.to_owned());
                }
                Some(names)
            }
            Some(_) => return Err(invalid("overrides.toolsSubset 必须是字符串数组")),
        };
        let requested_append: Option<&str> = match overrides.get("systemPromptAppend") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.as_str()),
            Some(_) => return Err(invalid("overrides.systemPromptAppend 必须是字符串")),
        };
        let narrowed: Vec<Value> = template_tools
            .into_iter()
            .filter(|tool| preset["tools"].as_array().is_some_and(|list| list.contains(tool)))
            .filter(|tool| {
                requested_tools
                    .as_ref()
                    .is_none_or(|list| tool.as_str().is_some_and(|name| list.iter().any(|x| x == name)))
            })
            .collect();
        let mut prompt = preset["systemPrompt"].as_str().unwrap_or("").to_owned();
        if let Some(append) = requested_append.map(str::trim).filter(|s| !s.is_empty()) {
            if !prompt.is_empty() {
                prompt.push('\n');
            }
            prompt.push_str(append);
        }
        overrides["toolsSubset"] = json!(narrowed);
        if prompt.is_empty() {
            overrides.as_object_mut().unwrap().remove("systemPromptAppend");
        } else {
            overrides["systemPromptAppend"] = json!(prompt);
        }
        if overrides.get("writablePaths").is_none()
            && preset["writablePaths"].is_array()
        {
            overrides["writablePaths"] = preset["writablePaths"].clone();
        }
        applied = Some(json!({"member": name, "preset": preset_name, "tools": narrowed}));
    }
    let mut member = json!({"name": name, "templateName": template});
    if overrides != json!({}) {
        member["overrides"] = overrides;
    }
    Ok((member, applied))
}
fn created_receipt(
    row: &Value,
    group_id: &str,
    participant_id: &str,
    key: &str,
    caller_id: &str,
    replayed: bool,
    applied: Value,
) -> Value {
    let mut out = json!({
        "groupId": group_id,
        "title": row["title"],
        "workspace": row["workspace"],
        "ownerMemberId": row["ownerMemberId"],
        "members": row["members"],
        "participantId": participant_id,
        "clientRequestId": key,
        "createdByCallerId": caller_id,
        "replayed": replayed
    });
    if !row["commonNotes"].is_null() {
        out["commonNotes"] = row["commonNotes"].clone();
    }
    // Echo the stored group switch so the caller can read back what it asked for.
    // `row` comes from `group_view`, which always reports it.
    if row.get("loadWorkspaceInstructions").is_some() {
        out["loadWorkspaceInstructions"] = row["loadWorkspaceInstructions"].clone();
    }
    if !applied.is_null() {
        out["appliedPresets"] = applied;
    }
    out
}
/// `participant create`: one transaction builds the group, records immutable
/// ownership, stores the `caller/<callerId>` idempotency receipt and grants this
/// caller only. Replays never consume quota and never re-grant a revoked caller.
fn caller_create(core: &Core, id: &str, input: &Value) -> RpcResult {
    use sha2::{Digest, Sha256};
    only(input, CREATE_KEYS)?;
    let cfg = store::load_config(core)?;
    let mut c = db(core)?;
    let caller_name = caller(&c, id)?;
    let policy = granted(&c, id, "canCreateGroup")?;
    let key = required(input, "clientRequestId")?;
    if key.len() > 256 || key.chars().any(char::is_control) {
        return Err(invalid("clientRequestId 不能为空或超过 256 字节"));
    }
    let digest = format!("{:x}", Sha256::digest(input.to_string()));
    let scope = format!("caller/{id}");
    let tx = c.transaction()?;
    let saved = tx
        .query_row(
            "SELECT digest,group_id FROM group_create_receipts WHERE scope=? AND request_id=?",
            params![scope, key],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    if let Some((saved, group_id)) = saved {
        if saved != digest {
            return Err(invalid("request_conflict: 同一 clientRequestId 的建群内容不同"));
        }
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?)",
            [&group_id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(invalid("group_deleted: 该请求创建的群已删除"));
        }
        // A replay never resurrects a revoked grant.
        let granted_row = tx
            .query_row(
                "SELECT id,revoked FROM external_participants WHERE target=? AND source='@caller' AND member=? ORDER BY rowid DESC LIMIT 1",
                params![group_id, id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)),
            )
            .optional()?;
        return match granted_row {
            Some((participant_id, None)) => {
                let row = store::group_view(&tx, &cfg, &group_id)?;
                Ok(created_receipt(&row, &group_id, &participant_id, key, id, true, Value::Null))
            }
            _ => Err(invalid(DENIED)),
        };
    }
    let workspace = caller_workspace(
        required(input, "workspace")?,
        &policy["allowedWorkspaces"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    )?;
    let allowed_templates: Vec<String> = policy["allowedTemplates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    if !input["owner"].is_object() {
        return Err(invalid(
            r#"owner_required: participant create 需要 owner，例如 {"owner":{"name":"甲","templateName":"general"}}"#,
        ));
    }
    let members_input: Vec<Value> = match input.get("members") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(list)) => list.clone(),
        Some(_) => return Err(invalid("members 必须为数组")),
    };
    // Final names are resolved first: the caller's own name and internal
    // duplicates would collide with the external participant name or confuse authors.
    let mut names = vec![member_name(&input["owner"])?];
    for raw in &members_input {
        if !raw.is_object() {
            return Err(invalid("members 必须为对象数组"));
        }
        names.push(member_name(raw)?);
    }
    if names.iter().any(|name| *name == caller_name) {
        return Err(invalid("成员名称不能与调用者同名"));
    }
    let mut seen = std::collections::HashSet::new();
    if names.iter().any(|name| !seen.insert(name.clone())) {
        return Err(invalid("成员名称不能重复"));
    }
    let mut applied: Vec<Value> = Vec::new();
    let (owner, preset) = prepare_member(&cfg, &input["owner"], &allowed_templates, &names[0])?;
    if let Some(preset) = preset {
        applied.push(preset);
    }
    let mut members = Vec::new();
    for (index, raw) in members_input.iter().enumerate() {
        let (member, preset) = prepare_member(&cfg, raw, &allowed_templates, &names[index + 1])
            .map_err(|e| invalid(format!("members[{index}]: {}", e.message)))?;
        if let Some(preset) = preset {
            applied.push(preset);
        }
        members.push(member);
    }
    let max = policy["maxActiveGroups"]
        .as_i64()
        .unwrap_or(DEFAULT_MAX_ACTIVE_GROUPS);
    if active_owned(&tx, id)? >= max {
        return Err(invalid(format!(
            "group_quota_exceeded: 活跃自建群已达上限 {max}，请先归档空闲的自建群"
        )));
    }
    let mut payload = json!({"owner": owner, "workspace": workspace});
    for field in [
        "title",
        "commonNotes",
        "reactionsEnabled",
        "parallelEnabled",
        "maxRounds",
        "loadWorkspaceInstructions",
    ] {
        if !input[field].is_null() {
            payload[field] = input[field].clone();
        }
    }
    if !members.is_empty() {
        payload["members"] = json!(members);
    }
    let created = store::create_in(&tx, &cfg, &payload, true)?;
    let group = &created["group"];
    let group_id = group["id"]
        .as_str()
        .ok_or_else(|| invalid("建群结果缺少群 ID"))?
        .to_owned();
    // Immutable ownership: plain INSERT only. `immutable_session_owner` blocks
    // UPDATE, so an upsert would silently bypass the tamper protection.
    tx.execute(
        "INSERT INTO session_ownership(session_id,created_by_caller_id,created_at) VALUES(?,?,?)",
        params![group_id, id, now_ms()],
    )?;
    let member_ids: Vec<&str> = group["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .collect();
    tx.execute(
        "INSERT INTO group_create_receipts(scope,request_id,digest,group_id,member_ids) VALUES(?,?,?,?,?)",
        params![scope, key, digest, group_id, json!(member_ids).to_string()],
    )?;
    let participant_id = new_id();
    tx.execute(
        "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES(?1,?2,'@caller',?3,?4,1,1,1,0)",
        params![participant_id, group_id, id, caller_name],
    )?;
    tx.commit()?;
    drop(c);
    event(core, &group_id, true, None, "session.list.changed", json!({}));
    Ok(created_receipt(
        group,
        &group_id,
        &participant_id,
        key,
        id,
        false,
        if applied.is_empty() {
            Value::Null
        } else {
            json!(applied)
        },
    ))
}
/// `participant archive`: soft archive of an own idle group. Ownership and grant
/// are checked before the idempotent short-circuit; every refusal is `DENIED`
/// so a foreign group, a user group and a missing group are indistinguishable.
fn caller_archive(core: &Core, id: &str, input: &Value) -> RpcResult {
    only(input, "groupId")?;
    let group_id = required(input, "groupId")?;
    let c = db(core)?;
    caller(&c, id)?;
    if policy(&c, id)?["canArchiveOwnGroup"] != true {
        return Err(invalid(DENIED));
    }
    if !c.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_ownership o JOIN sessions s ON s.id=o.session_id
            WHERE o.session_id=? AND o.created_by_caller_id=?)",
        params![group_id, id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid(DENIED));
    }
    if let Some(at) = store::archived_at(&c, group_id)? {
        return Ok(json!({"groupId":group_id,"archived":true,"archivedAt":at,"alreadyArchived":true}));
    }
    // The seven idle preconditions of `group.archive`, reusing the same check.
    let _idle = store::archive_ready(core, &c, group_id)?;
    if let Some(at) = store::archived_at(&c, group_id)? {
        return Ok(json!({"groupId":group_id,"archived":true,"archivedAt":at,"alreadyArchived":true}));
    }
    let at = now_ms();
    store::archive_write(&c, group_id, "caller", Some(id), at)?;
    drop(c);
    event(core, group_id, true, None, "session.list.changed", json!({"archived":true}));
    Ok(json!({"groupId":group_id,"archived":true,"archivedAt":at,"alreadyArchived":false}))
}
pub(in crate::native) fn admin(core: &Core, method: &str, p: &Value) -> RpcResult {
    // The template allowlist is checked against the live configuration, read
    // before the database lock is taken.
    let cfg = if method == "caller.policy.set" {
        store::load_config(core)?
    } else {
        Value::Null
    };
    let mut c = db(core)?;
    let tx = c.transaction()?;
    let v = match method {
        "caller.register" => {
            only(p, "name")?;
            let name = required(p, "name")?.trim();
            if name.chars().any(char::is_control) || tx.query_row("SELECT EXISTS(SELECT 1 FROM independent_callers WHERE name=? AND revoked IS NULL)",[name],|r|r.get::<_,bool>(0))?{return Err(invalid("请使用可区分的单行名称"))}
            let id = new_id();
            tx.execute(
                "INSERT INTO independent_callers(id,name,created) VALUES(?,?,?)",
                params![id, name, now_ms()],
            )?;
            if !crate::caller_key::create(&core.profile, &id) {
                return Err(invalid(
                    "无法创建 Windows 本机绑定，请核对当前系统账户的凭据存储",
                ));
            }
            json!({"callerId":id,"name":name})
        }
        "caller.ensure" => {
            only(p, "workspace name")?;
            let canonical = canonical_dir(required(p, "workspace")?)?;
            let key = workspace_key(&canonical);
            let requested_name = match p.get("name") {
                None | Some(Value::Null) => None,
                Some(Value::String(raw)) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                        return Err(invalid("请使用可区分的单行名称"));
                    }
                    Some(trimmed.to_owned())
                }
                _ => return Err(invalid("name 必须是字符串")),
            };
            let existing: Option<(String, String, String, Option<i64>)> = tx
                .query_row(
                    "SELECT b.caller_id, b.workspace_path, c.name, c.revoked
                     FROM caller_workspace_bindings b
                     JOIN independent_callers c ON c.id = b.caller_id
                     WHERE b.workspace_key = ?1",
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            if let Some((cid, ws_path, cname, revoked)) = existing {
                if revoked.is_none() {
                    let pol = policy(&tx, &cid)?;
                    tx.commit()?;
                    drop(c);
                    return Ok(json!({
                        "callerId": cid,
                        "name": cname,
                        "workspace": ws_path,
                        "created": false,
                        "policy": pol,
                    }));
                }
                tx.execute(
                    "DELETE FROM caller_workspace_bindings WHERE workspace_key = ?1",
                    [&key],
                )?;
            }
            let name = match requested_name {
                Some(n) => {
                    if tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM independent_callers WHERE name=? AND revoked IS NULL)",
                        [&n],
                        |r| r.get::<_, bool>(0),
                    )? {
                        return Err(invalid("请使用可区分的单行名称"));
                    }
                    n
                }
                None => derive_workspace_caller_name(&tx, &canonical)?,
            };
            let id = new_id();
            let now = now_ms();
            let workspaces_json = json!([canonical]).to_string();
            tx.execute(
                "INSERT INTO independent_callers(id,name,created) VALUES(?,?,?)",
                params![id, name, now],
            )?;
            tx.execute(
                "INSERT INTO caller_workspace_bindings(workspace_key,workspace_path,caller_id,created_at) VALUES(?,?,?,?)",
                params![key, canonical, id, now],
            )?;
            tx.execute(
                "INSERT INTO caller_group_policies(caller,can_create_group,can_archive_own_group,max_active_groups,allowed_workspaces_json,allowed_templates_json,updated_at)
                 VALUES(?,0,0,?,?,?,?)",
                params![id, DEFAULT_MAX_ACTIVE_GROUPS, workspaces_json, "[]", now],
            )?;
            if !crate::caller_key::create(&core.profile, &id) {
                return Err(invalid(
                    "无法创建 Windows 本机绑定，请核对当前系统账户的凭据存储",
                ));
            }
            let pol = policy(&tx, &id)?;
            json!({
                "callerId": id,
                "name": name,
                "workspace": canonical,
                "created": true,
                "policy": pol,
            })
        }
        "caller.list" => {
            let mut q =
                tx.prepare("SELECT id,name,revoked FROM independent_callers ORDER BY rowid")?;
            let rows=q.query_map([],|r|Ok(json!({"callerId":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"revokedAt":r.get::<_,Option<i64>>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
            drop(q);
            let mut callers = Vec::new();
            for mut row in rows {
                let id = row["callerId"].as_str().unwrap_or_default().to_owned();
                row["policy"] = policy(&tx, &id)?;
                row["activeOwnedGroups"] = json!(active_owned(&tx, &id)?);
                row["online"] = json!(core.is_caller_online(&id));
                let bound_ws: Option<String> = tx
                    .query_row(
                        "SELECT workspace_path FROM caller_workspace_bindings WHERE caller_id = ?1",
                        [&id],
                        |r| r.get(0),
                    )
                    .optional()?;
                row["boundWorkspace"] = json!(bound_ws);
                let direct_gid: Option<String> = tx
                    .query_row(
                        "SELECT r.session_id
                         FROM external_direct_rooms r
                         JOIN external_participants e ON e.id = r.participant_id
                         LEFT JOIN session_archives a ON a.session_id = r.session_id
                         WHERE r.caller_id = ?1 AND e.revoked IS NULL AND a.session_id IS NULL
                         ORDER BY r.created_at DESC LIMIT 1",
                        [&id],
                        |r| r.get(0),
                    )
                    .optional()?;
                row["directGroupId"] = json!(direct_gid);
                callers.push(row);
            }
            return Ok(json!({"callers":callers}));
        }
        "caller.direct.open" => {
            only(p, "callerId title")?;
            let id = required(p, "callerId")?;
            let caller_name = caller(&tx, id)?;
            let existing: Option<(String, String)> = tx
                .query_row(
                    "SELECT r.session_id, r.participant_id
                     FROM external_direct_rooms r
                     JOIN external_participants e ON e.id = r.participant_id
                     LEFT JOIN session_archives a ON a.session_id = r.session_id
                     WHERE r.caller_id = ?1 AND e.revoked IS NULL AND a.session_id IS NULL
                     ORDER BY r.created_at DESC LIMIT 1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (gid, pid, created) = if let Some((gid, pid)) = existing {
                (gid, pid, false)
            } else {
                let title = opt(p, "title")?
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&caller_name);
                if title.chars().any(char::is_control) {
                    return Err(invalid("直聊房标题不能包含控制字符"));
                }
                let gid = new_id();
                let pid = new_id();
                let now = now_ms();
                tx.execute(
                    "INSERT INTO sessions(id,title,auto_title,agent_type,created_at,updated_at,kind,reactions_enabled,parallel_enabled,owner_member_id)
                     VALUES(?1,?2,0,'general',?3,?3,'group',0,0,NULL)",
                    params![gid, title, now],
                )?;
                tx.execute(
                    "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                     VALUES(?1,?2,'@caller',?3,?4,1,1,0,0)",
                    params![pid, gid, id, caller_name],
                )?;
                tx.execute(
                    "INSERT INTO external_direct_rooms(session_id,caller_id,participant_id,created_at)
                     VALUES(?1,?2,?3,?4)",
                    params![gid, id, pid, now],
                )?;
                (gid, pid, true)
            };
            let cfg = store::load_config(core)?;
            let group_row = store::group_view(&tx, &cfg, &gid)?;
            let out = json!({
                "groupId": gid,
                "participantId": pid,
                "callerId": id,
                "created": created,
                "group": group_row,
            });
            tx.commit()?;
            drop(c);
            if created {
                event(core, &gid, true, None, "session.list.changed", json!({}));
            }
            return Ok(out);
        }
        "caller.policy.set" => policy_set(&tx, &cfg, p)?,
        "caller.revoke" => {
            only(p, "callerId")?;
            let id = required(p, "callerId")?;
            caller(&tx, id)?;
            let now = now_ms();
            tx.execute(
                "UPDATE independent_callers SET revoked=? WHERE id=?",
                params![now, id],
            )?;
            let n=tx.execute("UPDATE external_participants SET revoked=? WHERE source='@caller' AND member=? AND revoked IS NULL",params![now,id])?;
            json!({"revoked":true,"groups":n,"callerId":id})
        }
        _ => return Err(invalid(DENIED)),
    };
    tx.commit()?;
    drop(c);
    if method == "caller.revoke"
        && let Some(revoked_id) = v["callerId"].as_str()
    {
        for peer_id in core.disconnect_caller_listeners(revoked_id) {
            crate::native::rpc::close_peer(core, peer_id, 4003, "revoked");
        }
    }
    event(core,"",false,None,"session.list.changed",json!({"participantsChanged":true}));
    Ok(v)
}
struct PresenceGuard {
    core: Core,
    caller_id: String,
    peer_id: u64,
}
impl Drop for PresenceGuard {
    fn drop(&mut self) {
        if self.core.unregister_caller_listener(&self.caller_id, self.peer_id) {
            self.core.notify_caller_presence(&self.caller_id, false);
        }
    }
}

pub(in crate::native) async fn restricted(
    core: &Core,
    peer: u64,
    req_id: &Value,
    method: &str,
    p: &Value,
) -> Result<Option<Value>, RpcError> {
    let (id, nonce) = {
        let mut peers = core.peers.lock().unwrap();
        let ch = peers
            .get_mut(&peer)
            .and_then(|a| a.participant.as_mut())
            .ok_or_else(|| invalid(DENIED))?;
        if method == "participant.hello" {
            let id = required(p, "callerId")?;
            if ch.id.as_deref().is_some_and(|old| old != id) {
                return Err(invalid(DENIED));
            }
            ch.id = Some(id.to_owned());
            ch.challenge = Some(new_id());
            return Ok(Some(
                json!({"profile":core.profile,"rootTag":crate::caller_key::root_tag(&core.root),"challenge":ch.challenge}),
            ));
        }
        if method != "participant.invoke" {
            return Err(invalid("调用者不能使用管理接口"));
        }
        (
            ch.id.clone().ok_or_else(|| invalid(DENIED))?,
            ch.challenge.take().ok_or_else(|| invalid(DENIED))?,
        )
    };
    let action = required(p, "action")?;
    if !crate::caller_key::verify(
        &core.profile,
        &id,
        &nonce,
        action,
        &p["input"],
        required(p, "proof")?,
    ) {
        return Err(invalid(DENIED));
    }
    if action == "listen" {
        return listen(core, peer, req_id, &id, &p["input"]).await;
    }
    invoke(core, &id, action, &p["input"]).await.map(Some)
}

fn parse_caller_cursor(
    c: &Connection,
    caller_id: &str,
    filter_pid: Option<&str>,
    cursor: Option<&str>,
) -> Result<i64, RpcError> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let caller_prefix = format!("caller:{caller_id}:");
    if let Some(rest) = cursor.strip_prefix(&caller_prefix) {
        let after = rest
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("游标格式无效"))?;
        if after > 0
            && !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM participation_events n
                 JOIN external_participants e ON e.id = n.participant
                 WHERE e.source='@caller' AND e.member=?1 AND n.seq=?2)",
                params![caller_id, after],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid("事件游标已失效"));
        }
        return Ok(after);
    }
    if let Some(pid) = filter_pid
        && let Some(rest) = cursor.strip_prefix(&format!("{pid}:"))
    {
        let after = rest
            .parse::<i64>()
            .ok()
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("游标与当前参与身份不符"))?;
        if after > 0
            && !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM participation_events WHERE participant=?1 AND seq=?2)",
                params![pid, after],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid("事件游标已失效"));
        }
        return Ok(after);
    }
    Err(invalid("游标与当前参与身份不符"))
}

fn query_caller_events(
    c: &Connection,
    caller_id: &str,
    filter_pid: Option<&str>,
    after: i64,
) -> Result<(Vec<Value>, i64), RpcError> {
    let mut q = c.prepare(
        "SELECT n.seq, n.participant, e.target, s.title,
                EXISTS(SELECT 1 FROM external_direct_rooms r WHERE r.session_id = e.target),
                n.kind, n.ref, n.request, n.outcome
         FROM participation_events n
         JOIN external_participants e ON e.id = n.participant
         JOIN sessions s ON s.id = e.target
         LEFT JOIN session_archives a ON a.session_id = e.target
         WHERE e.source = '@caller'
           AND e.member = ?1
           AND e.revoked IS NULL
           AND a.session_id IS NULL
           AND (?2 IS NULL OR e.id = ?2)
           AND n.seq > ?3
           AND ((n.kind = 'mention' AND e.can_read = 1 AND CAST(n.ref AS INTEGER) > e.after_seq)
                OR (n.kind = 'result' AND e.can_send = 1))
         ORDER BY n.seq
         LIMIT 100",
    )?;
    let mut allowed_cache: std::collections::HashMap<String, bool> =
        std::collections::HashMap::new();
    let mut rows = Vec::new();
    let mut scan_after = after;
    loop {
        let raw_batch = q
            .query_map(params![caller_id, filter_pid, scan_after], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(2)?,
                    json!({
                        "eventId": r.get::<_, i64>(0)?,
                        "participantId": r.get::<_, String>(1)?,
                        "groupId": r.get::<_, String>(2)?,
                        "groupTitle": r.get::<_, String>(3)?,
                        "directExternal": r.get::<_, bool>(4)?,
                        "event": r.get::<_, String>(5)?,
                        "ref": r.get::<_, String>(6)?,
                        "requestId": r.get::<_, Option<String>>(7)?,
                        "status": r.get::<_, Option<String>>(8)?,
                    }),
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if raw_batch.is_empty() {
            break;
        }
        let batch_len = raw_batch.len();
        let mut raw_last_seq = scan_after;
        for (seq, gid, mut item) in raw_batch {
            raw_last_seq = seq;
            let allowed = *allowed_cache
                .entry(gid.clone())
                .or_insert_with(|| enforce_caller_workspace_scope(c, caller_id, &gid).is_ok());
            if allowed {
                if item["event"] == "result"
                    && item["status"] == "failed"
                    && let Some(req) = item["requestId"].as_str().map(str::to_owned)
                {
                    cross::attach_delegation_failure_meta(c, &req, &mut item);
                }
                rows.push(item);
                if rows.len() >= 100 {
                    let next = rows
                        .last()
                        .and_then(|m| m["eventId"].as_i64())
                        .unwrap_or(raw_last_seq);
                    return Ok((rows, next));
                }
            }
        }
        scan_after = raw_last_seq;
        if batch_len < 100 {
            break;
        }
    }
    let next = rows
        .last()
        .and_then(|m| m["eventId"].as_i64())
        .unwrap_or(scan_after);
    Ok((rows, next))
}

async fn listen(
    core: &Core,
    peer: u64,
    req_id: &Value,
    caller_id: &str,
    input: &Value,
) -> Result<Option<Value>, RpcError> {
    let p = if input.is_null() { json!({}) } else { input.clone() };
    only(&p, "cursor group groupId maxWaitMs takeover")?;
    let max_wait_ms = match p.get("maxWaitMs") {
        None | Some(Value::Null) => 0u64,
        Some(v) => v
            .as_u64()
            .ok_or_else(|| invalid("maxWaitMs 必须是非负整数"))?,
    };
    let takeover = match p.get("takeover") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(invalid("takeover 必须是布尔值")),
    };
    let (filter_pid, mut after) = {
        let c = db(core)?;
        caller(&c, caller_id)?;
        let mut resolved_gid = opt(&p, "groupId")?.map(str::to_owned);
        if let Some(title) = opt(&p, "group")? {
            if resolved_gid.is_some() {
                return Err(invalid("请选择一个群"));
            }
            let opts: Vec<_> = groups(&c, caller_id)?
                .into_iter()
                .filter(|g| g["title"] == title)
                .collect();
            if opts.len() > 1 {
                return Err(invalid(format!("有同名群，请按 groupId 选择 {}", json!(opts))));
            }
            resolved_gid = Some(
                opts.first()
                    .and_then(|g| g["groupId"].as_str())
                    .ok_or_else(|| invalid(DENIED))?
                    .to_owned(),
            );
        }
        let filter_pid = if let Some(gid) = &resolved_gid {
            let mut probe = json!({"groupId": gid});
            let a = access_read_or_delegate(&c, caller_id, &probe)?;
            probe["participantId"] = a["id"].clone();
            Some(required(&a, "id")?.to_owned())
        } else {
            None
        };
        let after = parse_caller_cursor(&c, caller_id, filter_pid.as_deref(), opt(&p, "cursor")?)?;
        (filter_pid, after)
    };
    let reg = core.register_caller_listener(caller_id, peer, filter_pid.clone(), takeover)?;
    for old_peer in reg.evicted_peers {
        crate::native::rpc::close_peer(core, old_peer, 4008, "taken_over");
    }
    let (cancel, waker, became_online) = (reg.cancel, reg.waker, reg.became_online);
    let _guard = PresenceGuard {
        core: core.clone(),
        caller_id: caller_id.to_owned(),
        peer_id: peer,
    };
    if became_online {
        core.notify_caller_presence(caller_id, true);
    }
    let format_cursor = |seq: i64| format!("caller:{caller_id}:{seq}");

    if max_wait_ms > 0 {
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_millis(max_wait_ms);
        loop {
            if cancel.is_cancelled() {
                return Err(invalid(DENIED));
            }
            let notified = waker.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let (rows, next) = {
                let c = db(core)?;
                if caller(&c, caller_id).is_err() {
                    return Err(invalid(DENIED));
                }
                query_caller_events(&c, caller_id, filter_pid.as_deref(), after)?
            };
            if cancel.is_cancelled() {
                return Err(invalid(DENIED));
            }
            if !rows.is_empty() {
                after = next;
                return Ok(Some(json!({
                    "events": rows,
                    "cursor": format_cursor(after),
                    "timedOut": false,
                })));
            }
            if next > after {
                after = next;
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(Some(json!({
                    "events": [],
                    "cursor": format_cursor(after),
                    "timedOut": true,
                })));
            }
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(invalid(DENIED)),
                _ = &mut notified => {}
                _ = tokio::time::sleep_until(deadline) => {
                    return Ok(Some(json!({
                        "events": [],
                        "cursor": format_cursor(after),
                        "timedOut": true,
                    })));
                }
            }
        }
    }

    if cancel.is_cancelled() {
        return Ok(None);
    }
    // Persistent streaming mode: send initial JSON-RPC result first while holding PresenceGuard.
    let initial = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "result": {
            "listening": true,
            "callerId": caller_id,
            "cursor": format_cursor(after),
            "online": true,
        }
    })
    .to_string();
    core.reply(peer, req_id, &initial, true).await;

    loop {
        if cancel.is_cancelled() {
            break;
        }
        let notified = waker.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let batch = {
            let c = db(core)?;
            if caller(&c, caller_id).is_err() {
                break;
            }
            query_caller_events(&c, caller_id, filter_pid.as_deref(), after)?
        };
        if cancel.is_cancelled() {
            break;
        }
        if !batch.0.is_empty() {
            after = batch.1;
            let frame = json!({
                "jsonrpc": "2.0",
                "method": "participant.events",
                "params": {
                    "events": batch.0,
                    "cursor": format_cursor(after),
                }
            })
            .to_string();
            if !core.peers.lock().unwrap().contains_key(&peer) {
                break;
            }
            core.send_text(peer, &frame, true);
            continue;
        }
        if batch.1 > after {
            after = batch.1;
        }
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            _ = &mut notified => {}
        }
    }
    Ok(None)
}
fn groups(c: &Connection, id: &str) -> Result<Vec<Value>, RpcError> {
    let mut q=c.prepare("SELECT e.target,s.title,e.id,e.can_read,e.can_send,e.can_delegate,e.after_seq,
        EXISTS(SELECT 1 FROM session_ownership o WHERE o.session_id=e.target AND o.created_by_caller_id=e.member),
        EXISTS(SELECT 1 FROM external_direct_rooms r WHERE r.session_id=e.target)
        FROM external_participants e JOIN sessions s ON s.id=e.target
        LEFT JOIN session_archives a ON a.session_id=e.target
        WHERE e.source='@caller' AND e.member=? AND e.revoked IS NULL AND a.session_id IS NULL ORDER BY e.rowid")?;
    Ok(q.query_map([id],|r|Ok(json!({"groupId":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"participantId":r.get::<_,String>(2)?,"read":r.get::<_,bool>(3)?,"send":r.get::<_,bool>(4)?,"delegate":r.get::<_,bool>(5)?,"historyAfterSeq":r.get::<_,i64>(6)?,"createdBySelf":r.get::<_,bool>(7)?,"directExternal":r.get::<_,bool>(8)?})))?.collect::<rusqlite::Result<_>>()?)
}
/// Narrow capability summary: the same numbers the local policy view reports.
fn capabilities(c: &Connection, id: &str) -> Result<Value, RpcError> {
    let policy = policy(c, id)?;
    Ok(json!({
        "canCreateGroup": policy["canCreateGroup"],
        "canArchiveOwnGroup": policy["canArchiveOwnGroup"],
        "maxActiveGroups": policy["maxActiveGroups"],
        "activeOwnedGroups": active_owned(c, id)?
    }))
}
fn access(c: &Connection, id: &str, p: &Value, right: &str) -> RpcResult {
    caller(c, id)?;
    let gid = required(p, "groupId")?;
    let a = participation::access(c, SOURCE, id, gid, right).map_err(|_| invalid(DENIED))?;
    enforce_caller_workspace_scope(c, id, gid)?;
    Ok(a)
}
/// Resolve participation for `events` / `listen` where either `read` or `delegate`
/// suffices, checking participation BEFORE workspace scope so unauthorized probes
/// return `DENIED` while authorized `(read && !delegate)` callers on a mismatched
/// workspace deterministically receive `caller_workspace_mismatch`.
fn access_read_or_delegate(c: &Connection, id: &str, p: &Value) -> RpcResult {
    caller(c, id)?;
    let gid = required(p, "groupId")?;
    let a = participation::access(c, SOURCE, id, gid, "read")
        .or_else(|_| participation::access(c, SOURCE, id, gid, "delegate"))
        .map_err(|_| invalid(DENIED))?;
    enforce_caller_workspace_scope(c, id, gid)?;
    Ok(a)
}
fn events(c: &Connection, a: &Value, p: &Value) -> RpcResult {
    let pid = required(a, "id")?;
    let cursor = opt(p, "cursor")?;
    let mut after = 0;
    if let Some(cursor) = cursor {
        after = cursor
            .strip_prefix(&format!("{pid}:"))
            .and_then(|n| n.parse::<i64>().ok())
            .filter(|n| *n >= 0)
            .ok_or_else(|| invalid("游标与当前参与身份不符"))?;
        if after > 0
            && !c.query_row(
                "SELECT EXISTS(SELECT 1 FROM participation_events WHERE participant=? AND seq=?)",
                params![pid, after],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(invalid("事件游标已失效"));
        }
    }
    let mut q=c.prepare("SELECT seq,kind,ref,request,outcome FROM participation_events WHERE participant=? AND seq>? AND ((kind='mention' AND ? AND CAST(ref AS INTEGER)>?) OR (kind='result' AND ?)) ORDER BY seq LIMIT 100")?;
    let mut rows=q.query_map(params![pid,after,a["read"].as_bool(),a["after"].as_i64(),a["delegate"].as_bool()],|r|{
 let seq=r.get::<_,i64>(0)?;
 Ok(json!({"eventId":seq,"participantId":pid,"groupId":p["groupId"],"event":r.get::<_,String>(1)?,"ref":r.get::<_,String>(2)?,"requestId":r.get::<_,Option<String>>(3)?,"status":r.get::<_,Option<String>>(4)?}))
 })?.collect::<rusqlite::Result<Vec<_>>>()?;
    for row in &mut rows {
        if row["event"] == "result"
            && row["status"] == "failed"
            && let Some(req) = row["requestId"].as_str().map(str::to_owned)
        {
            cross::attach_delegation_failure_meta(c, &req, row);
        }
    }
    let next = rows
        .last()
        .and_then(|m| m["eventId"].as_i64())
        .unwrap_or(after);
    Ok(json!({"events":rows,"cursor":format!("{pid}:{next}")}))
}
fn receipt_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
 "groupId":r.get::<_,String>(1)?,"participantId":r.get::<_,String>(2)?,"triggerSeq":r.get::<_,i64>(3)?,
 "requestId":r.get::<_,Option<String>>(4)?,"clientSendId":r.get::<_,Option<String>>(5)?,"status":r.get::<_,Option<String>>(6)?.unwrap_or_else(||"published".into()),"deadline":r.get::<_,Option<i64>>(7)?,"previousRequestId":r.get::<_,Option<String>>(8)?,"clientRequestId":r.get::<_,String>(0)?
 }))
}
// Receipts always bind the current participant; `clientRequestId`/`requestId`
// only narrow within that boundary and both must hit the same row.
fn receipt(
    c: &Connection,
    a: &Value,
    client_key: Option<&str>,
    request_id: Option<&str>,
) -> RpcResult {
    const HEAD: &str = "SELECT r.client_key,r.target,r.participant,r.seq,r.request,d.target_send,d.status,d.deadline,d.previous FROM caller_receipts r LEFT JOIN delegations d ON r.request=d.id WHERE r.participant=?1";
    let pid = a["id"].as_str();
    let found = match (client_key, request_id) {
        (Some(key), Some(req)) => c
            .query_row(
                &format!("{HEAD} AND r.client_key=?2 AND r.request=?3"),
                params![pid, key, req],
                receipt_row,
            )
            .optional()?,
        (Some(key), None) => c
            .query_row(
                &format!("{HEAD} AND r.client_key=?2"),
                params![pid, key],
                receipt_row,
            )
            .optional()?,
        (None, Some(req)) => c
            .query_row(
                &format!("{HEAD} AND r.request=?2"),
                params![pid, req],
                receipt_row,
            )
            .optional()?,
        (None, None) => return Err(invalid("缺少有效字符串 clientRequestId 或 requestId")),
    };
    let mut row = found.ok_or_else(|| invalid("当前参与身份下找不到这条回执"))?;
    if row["status"] == "failed"
        && let Some(req) = row["requestId"].as_str().map(str::to_owned)
    {
        cross::attach_delegation_failure_meta(c, &req, &mut row);
    }
    Ok(row)
}

fn delivery_summary(c: &Connection, a: &Value, base: &Value) -> RpcResult {
    let sid = required(base, "groupId")?;
    let after = a["after"].as_i64().unwrap_or(0);
    let Some(req_id) = base["requestId"].as_str() else {
        return Ok(json!({"publicSeqs": [], "works": []}));
    };
    let mut seq_q = c.prepare(
        "SELECT DISTINCT m.seq
         FROM messages m
         JOIN group_task_evidence ev
           ON ev.group_id = m.session_id
          AND ev.kind = 'publicMessages'
          AND ev.ref = cast(m.seq AS TEXT)
         JOIN delegations d
           ON d.target = ev.group_id
          AND d.target_send = ev.client_send_id
         WHERE m.session_id = ?1
           AND m.seq > ?2
           AND m.visibility = 'public'
           AND m.content <> ''
           AND d.id = ?3
         ORDER BY m.seq",
    )?;
    let public_seqs: Vec<i64> = seq_q
        .query_map(params![sid, after, req_id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut work_q = c.prepare(
        "SELECT w.id,
                CASE WHEN w.reason = 'withdrawn' THEN 'withdrawn' ELSE w.state END,
                w.title
         FROM group_work w
         WHERE w.sid = ?1
           AND (w.request_id = ?2 OR EXISTS(SELECT 1 FROM work_grants g WHERE g.work = w.id AND g.scope = ?2))
           AND NOT EXISTS(SELECT 1 FROM automatic_work a WHERE a.work = w.id)
           AND coalesce(w.published_seq, 0) > ?3
         ORDER BY w.updated, w.rowid",
    )?;
    let works: Vec<Value> = work_q
        .query_map(params![sid, req_id, after], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "state": r.get::<_, String>(1)?,
                "title": r.get::<_, String>(2)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"publicSeqs": public_seqs, "works": works}))
}
pub(super) async fn invoke(core: &Core, id: &str, action: &str, input: &Value) -> RpcResult {
    // Group lifecycle actions own their transaction and configuration read.
    match action {
        "templates" => return caller_templates(core, id, input),
        "create" => return caller_create(core, id, input),
        "archive" => return caller_archive(core, id, input),
        _ => {}
    }
    let mut p = input.clone();
    {
        let c = db(core)?;
        let name = caller(&c, id)?;
        let keys = match action {
            "whoami" => {
                only(&p, "")?;
                return Ok(json!({"callerId":id,"name":name,"groups":groups(&c,id)?,"capabilities":capabilities(&c,id)?}));
            }
            "read" => "afterSeq limit requestId",
            "post" => "clientRequestId text notifyParticipantId",
            "delegate" => "clientRequestId text previousRequestId",
            "receipt" => "clientRequestId requestId",
            "events" => "cursor",
            _ => return Err(invalid("调用者不能执行此操作")),
        };
        only(&p, &format!("group groupId {keys}"))?;
        if let Some(title) = opt(&p, "group")? {
            if p.get("groupId").is_some() {
                return Err(invalid("请选择一个群"));
            }
            let opts: Vec<_> = groups(&c, id)?
                .into_iter()
                .filter(|g| g["title"] == title)
                .collect();
            if opts.len() > 1 {
                return Err(invalid(format!(
                    "有同名群，请按 groupId 选择 {}",
                    json!(opts)
                )));
            }
            p["groupId"] = opts.first().ok_or_else(|| invalid(DENIED))?["groupId"].clone();
            p.as_object_mut().unwrap().remove("group");
        }
        if action == "events" {
            if p.get("groupId").is_none() {
                let after = parse_caller_cursor(&c, id, None, opt(&p, "cursor")?)?;
                let (rows, next) = query_caller_events(&c, id, None, after)?;
                return Ok(json!({"events": rows, "cursor": format!("caller:{id}:{next}")}));
            }
            let a = access_read_or_delegate(&c, id, &p)?;
            return events(&c, &a, &p);
        }
        if action == "read" {
            let a = access(&c, id, &p, "read")?;
            let mut v = cross::public_read(&c, &a, &p, false, true)?;
            let mut q=c.prepare("SELECT id,name FROM external_participants WHERE target=? AND revoked IS NULL AND can_read AND id<>?")?;
            let targets = q
                .query_map(params![p["groupId"].as_str(), a["id"].as_str()], |r| {
                    Ok(json!({"participantId":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v["canNotify"] = json!(targets);
            return Ok(v);
        }
        let a = access(&c, id, &p, "send")?;
        if action == "receipt" {
            let mut v = receipt(
                &c,
                &a,
                opt(&p, "clientRequestId")?,
                opt(&p, "requestId")?,
            )?;
            if a["read"] == true {
                v["delivery"] = delivery_summary(&c, &a, &v)?;
            }
            return Ok(v);
        }
        p["participantId"] = a["id"].clone();
    }
    group::independent_send(core, id, action, &p).await
}

pub(super) fn prepare(
    c: &Connection,
    id: &str,
    action: &str,
    p: &Value,
) -> Result<(Value, bool), RpcError> {
    let a = access(c, id, p, "send")?;
    if a["id"] != p["participantId"] || (action == "delegate" && a["delegate"] != true) {
        return Err(invalid(DENIED));
    }
    let key = required(p, "clientRequestId")?;
    required(p, "text")?;
    let hash = digest(&json!([action, p]));
    if let Some(saved) = c
        .query_row(
            "SELECT fingerprint FROM caller_receipts WHERE caller=? AND client_key=?",
            params![id, key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
    {
        if saved != hash {
            return Err(invalid("同一发送键已用于其他请求"));
        }
        return Ok((receipt(c, &a, Some(key), None)?, true));
    }
    let mut d = p.clone();
    d["callerId"] = json!(id);
    d["fingerprint"] = json!(hash);
    if action == "delegate" {
        if let Some(prev)=opt(p,"previousRequestId")? && !c.query_row("SELECT EXISTS(SELECT 1 FROM delegations WHERE id=? AND participant=? AND operation='send')",params![prev,a["id"].as_str()],|r|r.get::<_,bool>(0))?{return Err(invalid("无法引用此请求"))}
        d["requestId"] = json!(new_id());
        d["clientSendId"] = json!(new_id());
    }
    Ok((d, false))
}
// This runs under the same transaction as the public message and rechecks
// the grant after waiting for the floor.
pub(super) fn record(c: &Connection, d: &Value, seq: i64) -> Result<Vec<Value>, RpcError> {
    let s = |k: &str| d[k].as_str();
    let id = required(d, "callerId")?;
    let a = access(c, id, d, "send")?;
    if a["id"] != d["participantId"] {
        return Err(invalid(DENIED));
    }
    if let Some(req) = s("requestId") {
        if a["delegate"] != true {
            return Err(invalid(DENIED));
        }
        c.execute("INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,previous,status,created)
    VALUES(?,'@caller',?,?,?,'send',?,?,?,?,?,'accepted',?)",params![req,id,s("clientRequestId"),s("fingerprint"),s("groupId"),s("participantId"),s("clientSendId"),seq,s("previousRequestId"),now_ms()])?;
        // Replace the trigger's ordinary caller label only for this new delegation.
        c.execute(
            "INSERT INTO history_labels(message, label, at_upgrade)
             SELECT m.id, '应用外委托方（已获本群委托权限） '||e.name||' ['||e.id||']', 0
             FROM messages m JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
             WHERE m.session_id=?1 AND m.seq=?2 AND e.id=?3
               AND e.source='@caller' AND e.can_delegate=1 AND e.revoked IS NULL
             ON CONFLICT(message) DO UPDATE SET label=excluded.label, at_upgrade=excluded.at_upgrade",
            params![s("groupId"), seq, s("participantId")],
        )?;
    }
    if let Some(recipient) = opt(d, "notifyParticipantId")? {
        if recipient==required(&a,"id")? || !c.query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE id=? AND target=? AND revoked IS NULL AND can_read)",params![recipient,s("groupId")],|r|r.get::<_,bool>(0))?{return Err(invalid("请选择本群可接收通知的其他参与者"))}
        participation::mention(c, required(d, "groupId")?, recipient, seq)?;
    }
    c.execute("INSERT INTO caller_receipts(caller,client_key,fingerprint,participant,target,seq,request) VALUES(?,?,?,?,?,?,?)",params![id,s("clientRequestId"),s("fingerprint"),s("participantId"),s("groupId"),seq,s("requestId")])?;
    Ok(vec![])
}
pub(super) fn result(c: &Connection, id: &str, d: &Value) -> RpcResult {
    let a = access(c, id, d, "send")?;
    receipt(c, &a, Some(required(d, "clientRequestId")?), None)
}

#[cfg(test)]
mod tests;
