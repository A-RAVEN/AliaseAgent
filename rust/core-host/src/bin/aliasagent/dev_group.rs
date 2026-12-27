//! Client-composed `dev-group` workflows for external coding agents.
use super::*;
use uuid::Uuid;

/// Reuses the existing `task wait` 60-second default timeout.
pub(super) const DEFAULT_WAIT_TIMEOUT_MS: u64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MemberSpec {
    pub name: String,
    pub template_name: String,
    pub role_preset: Option<String>,
}

/// Which member slot a resolved preset override belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresetSlot {
    Owner,
    Member(usize),
}

/// One role preset resolved against `template.list`, ready to be embedded atomically.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct AppliedPreset {
    pub slot: PresetSlot,
    pub name: String,
    pub template_name: String,
    pub role_preset: String,
    pub tools_subset: Vec<String>,
    pub omitted_tools: Vec<String>,
    pub overrides: Value,
}

impl AppliedPreset {
    pub(super) fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "templateName": self.template_name,
            "rolePreset": self.role_preset,
            "toolsSubset": self.tools_subset,
            "omittedTools": self.omitted_tools,
        })
    }
}

/// The narrow-only override derived from one `rolePresets` entry.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PresetOverrides {
    pub tools_subset: Vec<String>,
    pub omitted_tools: Vec<String>,
    pub overrides: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenArgs {
    pub title: String,
    pub workspace: Option<String>,
    pub owner: MemberSpec,
    pub members: Vec<MemberSpec>,
    pub caller_id: Option<String>,
    pub client_request_id: String,
    pub common_notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DelegateWaitArgs {
    pub group: String,
    pub text: String,
    pub client_request_id: String,
    pub previous_request_id: Option<String>,
    pub caller_id: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ListArgs {
    pub workspace: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WaitArgs {
    pub group: String,
    pub client_request_id: String,
    pub caller_id: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SummaryArgs {
    pub group: String,
    pub request_id: Option<String>,
    pub send_id: Option<String>,
    pub limit: u64,
}

/// Backwards compatible `<名称>:<模板>[:<角色预设>]` member spec parser.
fn parse_member_spec(raw: &str, flag: &str) -> Result<MemberSpec> {
    const FORMAT: &str = "<名称>:<模板>[:<角色预设>]";
    let parts = raw.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&parts.len()) {
        return Err(Error::Input(format!("{flag} 需要 {FORMAT} 格式")));
    }
    let segments = parts.iter().map(|s| s.trim()).collect::<Vec<_>>();
    if segments.iter().any(|s| s.is_empty()) {
        return Err(Error::Input(format!(
            "{flag} 的 {FORMAT} 各段均不能为空"
        )));
    }
    Ok(MemberSpec {
        name: segments[0].to_owned(),
        template_name: segments[1].to_owned(),
        role_preset: segments.get(2).map(|s| (*s).to_owned()),
    })
}

pub(super) fn parse_open_args(args: &[String]) -> Result<OpenArgs> {
    let mut title = None;
    let mut workspace = None;
    let mut owner = None;
    let mut members = Vec::new();
    let mut caller_id = None;
    let mut client_request_id = None;
    let mut common_notes = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--title" => {
                if title.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --title".into()));
                }
            }
            "--workspace" => {
                if workspace.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --workspace".into()));
                }
            }
            "--owner" => {
                if owner.replace(parse_member_spec(val, "--owner")?).is_some() {
                    return Err(Error::Input("重复选项 --owner".into()));
                }
            }
            "--member" => members.push(parse_member_spec(val, "--member")?),
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --client-request-id".into()));
                }
            }
            "--common-notes" => {
                if common_notes.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --common-notes".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(OpenArgs {
        title: title.ok_or_else(|| Error::Input("dev-group open 需要 --title".into()))?,
        workspace,
        owner: owner
            .ok_or_else(|| Error::Input("dev-group open 需要 --owner <名称>:<模板>[:<角色预设>]".into()))?,
        members,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        common_notes,
    })
}

pub(super) fn parse_delegate_wait_args(args: &[String]) -> Result<DelegateWaitArgs> {
    let mut group = None;
    let mut text = None;
    let mut client_request_id = None;
    let mut previous_request_id = None;
    let mut caller_id = None;
    let mut timeout_ms = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--text" => {
                if text.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --text".into()));
                }
            }
            "--request-id" | "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--previous-request-id" => {
                if previous_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --previous-request-id".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(DelegateWaitArgs {
        group: group.ok_or_else(|| Error::Input("dev-group delegate-wait 需要 --group".into()))?,
        text: text.ok_or_else(|| Error::Input("dev-group delegate-wait 需要 --text".into()))?,
        client_request_id: client_request_id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        previous_request_id,
        caller_id: caller_id.or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
    })
}

pub(super) fn parse_list_args(args: &[String]) -> Result<ListArgs> {
    let mut workspace = None;
    let mut limit = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--workspace" => {
                if workspace.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --workspace".into()));
                }
            }
            "--limit" => {
                let parsed = val
                    .trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 200)
                    .ok_or_else(|| Error::Input("--limit 必须是 1..=200 的正整数".into()))?;
                if limit.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --limit".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(ListArgs {
        workspace,
        limit: limit.unwrap_or(20),
    })
}

pub(super) fn parse_wait_args(args: &[String]) -> Result<WaitArgs> {
    let mut group = None;
    let mut client_request_id = None;
    let mut caller_id = None;
    let mut timeout_ms = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" | "--client-request-id" => {
                if client_request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--caller-id" => {
                if caller_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --caller-id".into()));
                }
            }
            "--timeout-ms" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1000)
                    .ok_or_else(|| Error::Input("--timeout-ms 必须是正整数毫秒".into()))?;
                if timeout_ms.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --timeout-ms".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(WaitArgs {
        group: group.ok_or_else(|| Error::Input("dev-group wait 需要 --group".into()))?,
        client_request_id: client_request_id.ok_or_else(|| {
            Error::Input("dev-group wait 需要 --request-id <clientRequestId>".into())
        })?,
        caller_id: caller_id
            .or_else(|| env::var("ALIASAGENT_CALLER").ok().filter(|s| !s.trim().is_empty())),
        timeout_ms: timeout_ms.unwrap_or(DEFAULT_WAIT_TIMEOUT_MS),
    })
}

pub(super) fn normalize_workspace_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced = trimmed.replace('\\', "/");
    let mut collapsed = String::with_capacity(replaced.len());
    let mut prev_slash = false;
    for ch in replaced.chars() {
        if ch == '/' {
            if !prev_slash {
                collapsed.push('/');
            }
            prev_slash = true;
        } else {
            collapsed.push(ch);
            prev_slash = false;
        }
    }
    let bytes = collapsed.as_bytes();
    let is_win_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let normalized = if is_win_drive {
        if collapsed.len() == 2 {
            format!("{collapsed}/")
        } else if collapsed.len() == 3 && collapsed.ends_with('/') {
            collapsed
        } else {
            collapsed.trim_end_matches('/').to_owned()
        }
    } else if collapsed == "/" {
        collapsed
    } else {
        collapsed.trim_end_matches('/').to_owned()
    };
    if cfg!(windows) || is_win_drive {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
}

pub(super) fn filter_and_sort_groups(
    listing: &Value,
    workspace: Option<&str>,
    limit: usize,
) -> Value {
    let filter_norm = workspace
        .map(normalize_workspace_path)
        .filter(|s| !s.is_empty());
    let mut matched = listing
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| match &filter_norm {
            None => true,
            Some(target) => g["workspace"]
                .as_str()
                .map(normalize_workspace_path)
                .filter(|s| !s.is_empty())
                .is_some_and(|ws| ws == *target),
        })
        .collect::<Vec<_>>();

    matched.sort_by(|a, b| {
        let ta = a["updatedAt"].as_i64().unwrap_or(0);
        let tb = b["updatedAt"].as_i64().unwrap_or(0);
        tb.cmp(&ta)
    });

    let total_matched = matched.len();
    let items = matched
        .into_iter()
        .take(limit)
        .map(|g| {
            let member_count = g
                .get("members")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter(|m| m["removedAt"].is_null()).count())
                .unwrap_or(0);
            json!({
                "groupId": g["id"],
                "title": g["title"],
                "workspace": g["workspace"],
                "ownerMemberId": g["ownerMemberId"],
                "memberCount": member_count,
                "updatedAt": g["updatedAt"],
            })
        })
        .collect::<Vec<_>>();

    json!({
        "groups": items,
        "totalMatched": total_matched,
    })
}

pub(super) async fn run_list(endpoint: &Endpoint, args: ListArgs) -> Result<Value> {
    let listing = call(endpoint, "group.list", &json!({}), false).await?;
    Ok(filter_and_sort_groups(
        &listing,
        args.workspace.as_deref(),
        args.limit,
    ))
}

pub(super) fn parse_summary_args(args: &[String]) -> Result<SummaryArgs> {
    let mut group = None;
    let mut request_id = None;
    let mut send_id = None;
    let mut limit = None;
    let mut i = 0;
    while i < args.len() {
        let key = args[i].as_str();
        let val = args
            .get(i + 1)
            .ok_or_else(|| Error::Input(format!("选项 {key} 缺少参数")))?;
        if val.trim().is_empty() {
            return Err(Error::Input(format!("选项 {key} 参数不能为空")));
        }
        match key {
            "--group" => {
                if group.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --group".into()));
                }
            }
            "--request-id" => {
                if request_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --request-id".into()));
                }
            }
            "--send-id" => {
                if send_id.replace(val.clone()).is_some() {
                    return Err(Error::Input("重复选项 --send-id".into()));
                }
            }
            "--limit" => {
                let parsed = val
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0 && *n <= 200)
                    .ok_or_else(|| Error::Input("--limit 必须是 1..=200 的正整数".into()))?;
                if limit.replace(parsed).is_some() {
                    return Err(Error::Input("重复选项 --limit".into()));
                }
            }
            _ => return Err(Error::Input(format!("未知选项：{key}"))),
        }
        i += 2;
    }
    Ok(SummaryArgs {
        group: group.ok_or_else(|| Error::Input("dev-group summary 需要 --group".into()))?,
        request_id,
        send_id,
        limit: limit.unwrap_or(20),
    })
}

/// Validated string array from a `template.list` object field (missing or non-array is an error).
fn tool_names(value: &Value, label: &str) -> Result<Vec<String>> {
    let items = value
        .as_array()
        .ok_or_else(|| Error::Input(format!("{label} 必须是字符串数组")))?;
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .as_str()
            .ok_or_else(|| Error::Input(format!("{label} 必须是字符串数组")))?;
        names.push(name.to_owned());
    }
    Ok(names)
}

/// Resolves one role preset against a `template.list` response: narrow only, never expand.
pub(super) fn resolve_preset_overrides(
    listing: &Value,
    template_name: &str,
    role_preset: &str,
) -> Result<PresetOverrides> {
    let presets = listing
        .get("rolePresets")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| Error::Input("核心未提供模板角色预设 rolePresets，请升级核心".into()))?;
    let available = presets
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect::<Vec<_>>();
    let preset = presets
        .iter()
        .find(|row| row["name"].as_str() == Some(role_preset))
        .ok_or_else(|| {
            Error::Input(format!(
                "未知角色预设 {role_preset}，可用预设：{}",
                if available.is_empty() {
                    "（无）".to_owned()
                } else {
                    available.join("、")
                }
            ))
        })?;
    let preset_tools = tool_names(&preset["tools"], &format!("角色预设 {role_preset} 的 tools"))?;
    let templates = listing
        .get("templates")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Input("核心 template.list 未返回 templates 数组".into()))?;
    let template = templates
        .iter()
        .find(|row| row["name"].as_str() == Some(template_name))
        .ok_or_else(|| Error::Input(format!("模板 {template_name} 不存在")))?;
    let template_tools = tool_names(&template["tools"], &format!("模板 {template_name} 的 tools"))?;
    let mut tools_subset = Vec::new();
    let mut omitted_tools = Vec::new();
    for tool in preset_tools {
        if template_tools.contains(&tool) {
            if !tools_subset.contains(&tool) {
                tools_subset.push(tool);
            }
        } else if !omitted_tools.contains(&tool) {
            omitted_tools.push(tool);
        }
    }
    let mut overrides = json!({ "toolsSubset": tools_subset });
    if let Some(prompt) = preset["systemPrompt"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        overrides["systemPromptAppend"] = json!(prompt);
    }
    Ok(PresetOverrides {
        tools_subset,
        omitted_tools,
        overrides,
    })
}

/// Resolves every member that asked for a preset, owner first then `members` order.
pub(super) fn resolve_open_presets(args: &OpenArgs, listing: &Value) -> Result<Vec<AppliedPreset>> {
    let mut applied = Vec::new();
    let mut slots = vec![(PresetSlot::Owner, &args.owner)];
    slots.extend(
        args.members
            .iter()
            .enumerate()
            .map(|(index, member)| (PresetSlot::Member(index), member)),
    );
    for (slot, member) in slots {
        let Some(role_preset) = member.role_preset.as_deref() else {
            continue;
        };
        let resolved = resolve_preset_overrides(listing, &member.template_name, role_preset)?;
        applied.push(AppliedPreset {
            slot,
            name: member.name.clone(),
            template_name: member.template_name.clone(),
            role_preset: role_preset.to_owned(),
            tools_subset: resolved.tools_subset,
            omitted_tools: resolved.omitted_tools,
            overrides: resolved.overrides,
        });
    }
    Ok(applied)
}

pub(super) fn build_create_params(args: &OpenArgs) -> Value {
    build_create_params_with_presets(args, &[])
}

pub(super) fn build_create_params_with_presets(args: &OpenArgs, applied: &[AppliedPreset]) -> Value {
    let mut params = json!({
        "title": args.title,
        "clientRequestId": args.client_request_id,
        "reactionsEnabled": true,
        "parallelEnabled": true,
        "owner": {
            "name": args.owner.name,
            "templateName": args.owner.template_name,
        }
    });
    if let Some(ws) = &args.workspace {
        params["workspace"] = json!(ws);
    }
    if let Some(notes) = &args.common_notes {
        params["commonNotes"] = json!(notes);
    }
    if !args.members.is_empty() {
        params["members"] = json!(
            args.members
                .iter()
                .map(|m| json!({"name": m.name, "templateName": m.template_name}))
                .collect::<Vec<_>>()
        );
    }
    for preset in applied {
        match preset.slot {
            PresetSlot::Owner => params["owner"]["overrides"] = preset.overrides.clone(),
            PresetSlot::Member(index) => {
                if let Some(member) = params["members"].get_mut(index) {
                    member["overrides"] = preset.overrides.clone();
                }
            }
        }
    }
    params
}

pub(super) fn build_grant_params(group_id: &str, caller_id: &str) -> Value {
    json!({
        "groupId": group_id,
        "callerId": caller_id,
        "read": true,
        "send": true,
        "delegate": true,
    })
}

pub(super) async fn run_open(endpoint: &Endpoint, args: OpenArgs) -> Result<Value> {
    // Zero presets keeps the legacy path: no extra `template.list` RPC at all.
    let applied = if args.owner.role_preset.is_some()
        || args.members.iter().any(|m| m.role_preset.is_some())
    {
        let listing = call(endpoint, "template.list", &json!({}), false).await?;
        resolve_open_presets(&args, &listing)?
    } else {
        Vec::new()
    };
    let create_params = if applied.is_empty() {
        build_create_params(&args)
    } else {
        build_create_params_with_presets(&args, &applied)
    };
    let created = call(endpoint, "group.create", &create_params, false).await?;
    let group_id = created["group"]["id"]
        .as_str()
        .ok_or_else(|| Error::Method(json!("group.create 未返回 group.id")))?
        .to_owned();
    let mut participant_id = Value::Null;
    if let Some(caller_id) = &args.caller_id {
        let grant_params = build_grant_params(&group_id, caller_id);
        let granted = call(endpoint, "group.participant.grant", &grant_params, false).await?;
        participant_id = granted["participantId"].clone();
    }
    let members = created["group"]
        .get("members")
        .or_else(|| created.get("members"))
        .cloned()
        .unwrap_or_else(|| json!([]));
    let mut out = json!({
        "groupId": group_id,
        "title": created["group"]["title"],
        "workspace": created["group"]["workspace"],
        "ownerMemberId": created["group"]["ownerMemberId"],
        "members": members,
        "callerId": args.caller_id,
        "participantId": participant_id,
        "clientRequestId": args.client_request_id,
    });
    if !applied.is_empty() {
        out["appliedPresets"] = json!(
            applied
                .iter()
                .map(AppliedPreset::to_json)
                .collect::<Vec<_>>()
        );
    }
    Ok(out)
}

fn delegation_exit_code(status: &str) -> Option<u8> {
    match status {
        "completed" => Some(0),
        "failed" | "cancelled" | "interrupted" | "superseded" | "indeterminate" | "unavailable" => {
            Some(6)
        }
        _ => None,
    }
}

pub(super) async fn wait_for_delegation_with<F, Fut, N>(
    group: &str,
    caller_id: &str,
    client_request_id: &str,
    initial_request_id: Option<String>,
    timeout_ms: u64,
    mut on_wait_notice: N,
    mut invoke: F,
) -> Result<(u8, Value)>
where
    F: FnMut(&'static str, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
    N: FnMut(),
{
    let started = Instant::now();
    let budget = Duration::from_millis(timeout_ms);
    let mut cursor: Option<String> = None;
    let mut notice_emitted = false;

    let mut latest = invoke(
        "receipt",
        json!({"groupId": group, "clientRequestId": client_request_id}),
    )
    .await?;

    let mut request_id = initial_request_id
        .or_else(|| latest["requestId"].as_str().map(str::to_owned));

    if request_id.is_none() && latest["status"].as_str() == Some("published") {
        return Err(Error::Input(format!(
            "请求 {client_request_id} 属于普通发言（published）而非委托，无法等待执行终态"
        )));
    }

    let mut terminal_code = latest["status"].as_str().and_then(delegation_exit_code);
    while terminal_code.is_none() {
        let remaining = budget.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            break;
        }
        if !notice_emitted {
            on_wait_notice();
            notice_emitted = true;
        }
        let mut ev_input = json!({
            "groupId": group,
            "waitMs": remaining.min(Duration::from_millis(2000)).as_millis() as u64,
        });
        if let Some(c) = &cursor {
            ev_input["cursor"] = json!(c);
        }
        let ev_res = invoke("events", ev_input).await?;
        if let Some(next_c) = ev_res["cursor"].as_str() {
            cursor = Some(next_c.to_owned());
        }
        let matched_event_code = ev_res["events"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|ev| {
                ev["event"] == "result"
                    && request_id
                        .as_deref()
                        .is_some_and(|req| ev["requestId"].as_str() == Some(req))
            })
            .filter_map(|ev| ev["status"].as_str().and_then(delegation_exit_code))
            .next_back();

        latest = invoke(
            "receipt",
            json!({"groupId": group, "clientRequestId": client_request_id}),
        )
        .await?;
        if request_id.is_none() {
            request_id = latest["requestId"].as_str().map(str::to_owned);
        }
        if request_id.is_none() && latest["status"].as_str() == Some("published") {
            return Err(Error::Input(format!(
                "请求 {client_request_id} 属于普通发言（published）而非委托，无法等待执行终态"
            )));
        }
        terminal_code = latest["status"]
            .as_str()
            .and_then(delegation_exit_code)
            .or(matched_event_code);
    }

    let Some(code) = terminal_code else {
        return Ok((
            5,
            json!({
                "groupId": group,
                "callerId": caller_id,
                "clientRequestId": client_request_id,
                "requestId": request_id,
                "clientSendId": latest["clientSendId"],
                "status": latest["status"],
                "timedOut": true,
                "receipt": latest,
            }),
        ));
    };

    let messages = if let Some(req) = &request_id {
        match invoke("read", json!({"groupId": group, "requestId": req})).await {
            Ok(v) => v["messages"].clone(),
            Err(_) => Value::Null,
        }
    } else {
        Value::Null
    };

    let mut out = json!({
        "groupId": group,
        "callerId": caller_id,
        "clientRequestId": client_request_id,
        "requestId": request_id,
        "clientSendId": latest["clientSendId"],
        "status": latest["status"],
        "receipt": latest,
    });
    if let Some(delivery) = latest.get("delivery") {
        out["delivery"] = delivery.clone();
    }
    if !messages.is_null() {
        out["messages"] = messages;
    }
    Ok((code, out))
}

async fn run_delegate_wait_mode(
    endpoint: &Endpoint,
    args: DelegateWaitArgs,
    emit_cli_notice: bool,
) -> Result<(u8, Value)> {
    let caller_id = args.caller_id.ok_or_else(|| {
        Error::Input("dev-group delegate-wait 需要 --caller-id 或设置 ALIASAGENT_CALLER".into())
    })?;
    let mut delegate_input = json!({
        "groupId": args.group,
        "clientRequestId": args.client_request_id,
        "text": args.text,
    });
    if let Some(prev) = &args.previous_request_id {
        delegate_input["previousRequestId"] = json!(prev);
    }
    let initial =
        participant::invoke_action_quiet(endpoint, &caller_id, "delegate", delegate_input).await?;
    let request_id = initial["requestId"].as_str().map(str::to_owned);
    let caller_owned = caller_id.clone();
    wait_for_delegation_with(
        &args.group,
        &caller_id,
        &args.client_request_id,
        request_id,
        args.timeout_ms,
        || {
            if emit_cli_notice {
                eprintln!("正在等待委托完成，按 Ctrl+C 可停止等待");
            }
        },
        move |action, input| {
            let caller = caller_owned.clone();
            async move { participant::invoke_action_quiet(endpoint, &caller, action, input).await }
        },
    )
    .await
}

pub(super) async fn run_delegate_wait(
    endpoint: &Endpoint,
    args: DelegateWaitArgs,
) -> Result<(u8, Value)> {
    run_delegate_wait_mode(endpoint, args, true).await
}

pub(super) async fn run_delegate_wait_quiet(
    endpoint: &Endpoint,
    args: DelegateWaitArgs,
) -> Result<(u8, Value)> {
    run_delegate_wait_mode(endpoint, args, false).await
}

async fn run_wait_mode(
    endpoint: &Endpoint,
    args: WaitArgs,
    emit_cli_notice: bool,
) -> Result<(u8, Value)> {
    let caller_id = args.caller_id.ok_or_else(|| {
        Error::Input("dev-group wait 需要 --caller-id 或设置 ALIASAGENT_CALLER".into())
    })?;
    let caller_owned = caller_id.clone();
    wait_for_delegation_with(
        &args.group,
        &caller_id,
        &args.client_request_id,
        None,
        args.timeout_ms,
        || {
            if emit_cli_notice {
                eprintln!("正在等待委托完成，按 Ctrl+C 可停止等待");
            }
        },
        move |action, input| {
            let caller = caller_owned.clone();
            async move { participant::invoke_action_quiet(endpoint, &caller, action, input).await }
        },
    )
    .await
}

pub(super) async fn run_wait(endpoint: &Endpoint, args: WaitArgs) -> Result<(u8, Value)> {
    run_wait_mode(endpoint, args, true).await
}

pub(super) async fn run_wait_quiet(endpoint: &Endpoint, args: WaitArgs) -> Result<(u8, Value)> {
    run_wait_mode(endpoint, args, false).await
}

pub(super) async fn run_summary(endpoint: &Endpoint, args: SummaryArgs) -> Result<Value> {
    let mut resolved_send_id = args.send_id.clone();
    let mut delegation_status = Value::Null;
    if resolved_send_id.is_none()
        && let Some(req_id) = &args.request_id
    {
        if let Ok(found) = call(
            endpoint,
            "group.delegation.get",
            &json!({"requestId": req_id}),
            false,
        )
        .await
            && let Some(first) = found["requests"].as_array().and_then(|arr| {
                arr.iter()
                    .find(|item| item["groupId"].as_str() == Some(args.group.as_str()))
                    .or_else(|| arr.first())
            })
        {
            resolved_send_id = first["clientSendId"].as_str().map(str::to_owned);
            delegation_status = first["status"].clone();
        }
        if resolved_send_id.is_none()
            && let Ok(caller_id) = env::var("ALIASAGENT_CALLER")
            && !caller_id.trim().is_empty()
            && let Ok(rec) = participant::invoke_action(
                endpoint,
                &caller_id,
                "receipt",
                json!({"groupId": args.group, "clientRequestId": req_id}),
            )
            .await
        {
            resolved_send_id = rec["clientSendId"].as_str().map(str::to_owned);
            delegation_status = rec["status"].clone();
        }
    }

    let mut work_params = json!({"groupId": args.group});
    if let Some(send_id) = &resolved_send_id {
        work_params["clientSendId"] = json!(send_id);
    }
    let work_resp = call(endpoint, "group.work.list", &work_params, false).await?;
    let works = work_resp
        .get("work")
        .cloned()
        .unwrap_or_else(|| json!([]));

    let (status, public_messages) = if let Some(send_id) = &resolved_send_id {
        let task_resp = call(
            endpoint,
            "group.task.get",
            &json!({"groupId": args.group, "clientSendId": send_id}),
            false,
        )
        .await?;
        let st = if !delegation_status.is_null() {
            delegation_status
        } else {
            task_resp["status"].clone()
        };
        (st, task_resp["publicMessages"].clone())
    } else {
        let query_resp = call(
            endpoint,
            "message.query",
            &json!({"sessionId": args.group, "publicOnly": true, "pageSize": args.limit}),
            false,
        )
        .await?;
        (delegation_status, query_resp["messages"].clone())
    };

    Ok(json!({
        "groupId": args.group,
        "requestId": args.request_id,
        "clientSendId": resolved_send_id,
        "status": status,
        "works": works,
        "publicMessages": public_messages,
    }))
}

pub(super) async fn execute(endpoint: &Endpoint, args: &[String]) -> Result<u8> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest = args.get(1..).unwrap_or(&[]);
    match sub {
        "open" => {
            let parsed = parse_open_args(rest)?;
            let value = run_open(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "list" => {
            let parsed = parse_list_args(rest)?;
            let value = run_list(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        "delegate-wait" => {
            let parsed = parse_delegate_wait_args(rest)?;
            let (code, value) = run_delegate_wait(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "wait" => {
            let parsed = parse_wait_args(rest)?;
            let (code, value) = run_wait(endpoint, parsed).await?;
            println!("{value}");
            Ok(code)
        }
        "summary" => {
            let parsed = parse_summary_args(rest)?;
            let value = run_summary(endpoint, parsed).await?;
            println!("{value}");
            Ok(0)
        }
        _ => Err(Error::Input(
            "dev-group open | list | delegate-wait | wait | summary。详见 --help。".into(),
        )),
    }
}
