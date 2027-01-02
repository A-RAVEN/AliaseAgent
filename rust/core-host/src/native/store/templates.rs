use super::*;
use crate::native::tools as runtime_tools;

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub(super) const DEFAULTS: [&str; 25] = [
    "group_create_child", "group_external_send", "group_external_read", "group_external_decide",
    "read_file",
    "write_file",
    "edit_file",
    "list_dir",
    "get_current_time",
    "glob_file",
    "grep_file",
    "find_symbol",
    "read_image",
    "video_overview",
    "read_video_frames",
    "read_video",
    "run_command",
    "job_output",
    "job_list",
    "job_kill",
    "mcp_list",
    "mcp_register",
    "mcp_unregister",
    "read_spill",
    "spawn_subagent",
];
pub(super) const LOCAL: &str = "@local/codex";
pub(super) const AGY: &str = "@local/antigravity";

pub(super) fn local_kind(cfg: &Value, name: &str) -> Option<&'static str> {
    if cfg["providers"].get(name).is_some() { return None; }
    match name {
        LOCAL => Some("codex"),
        AGY => Some("antigravity"),
        _ => None,
    }
}

pub(super) fn external_kind<'a>(cfg: &'a Value, t: &Value) -> Option<&'a str> {
    let name = field(t, "provider");
    local_kind(cfg,name).or_else(|| cfg["providers"][name]["kind"].as_str()
        .filter(|k| matches!(*k, "codex" | "antigravity")))
}

/// 同伴协作备注的公共服务端校验：去首尾空白；空/纯空白返回 `None`（清除）；
/// 非空时校验 Unicode 字符数 ≤ 1000 且不含除 `\n`/`\t` 外的控制字符。
pub(super) fn peer_notes_text(raw: &str) -> Result<Option<String>, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > 1000 {
        return Err(invalid("peerNotes 不能超过 1000 个字符"));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return Err(invalid("peerNotes 不能包含换行与制表符以外的控制字符"));
    }
    Ok(Some(trimmed.to_owned()))
}

/// 成员在当前群的生效同伴协作备注：优先取非空群内覆盖 `overrides.peerNotes`，
/// 其次取模板 `peer_notes`；两者都空返回 `None`。
pub(crate) fn effective_peer_notes(
    cfg: &Value,
    template_name: &str,
    overrides_json: Option<&str>,
) -> Option<String> {
    if let Some(notes) = overrides_json
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .as_ref()
        .and_then(|o| o["peerNotes"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(notes.to_owned());
    }
    cfg["agent_types"]
        .get(template_name)
        .and_then(|t| t["peer_notes"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn tools() -> Vec<String> {
    runtime_tools::names()
}

fn checked_tools(value: &Value) -> Result<Vec<String>, RpcError> {
    let tools = strings(value, "tools")?;
    for t in &tools {
        if !runtime_tools::available(t) {
            return Err(invalid(format!("未知工具：{t}")));
        }
    }
    Ok(tools)
}

pub(super) fn overrides(cfg: &Value, p: &Value, t: &Value, external: bool) -> Result<Option<Value>, RpcError> {
    if p.is_null() {
        return Ok(None);
    }
    let raw = p
        .as_object()
        .ok_or_else(|| invalid("overrides 必须是对象"))?;
    for key in raw.keys() {
        if key.starts_with("compaction") || matches!(
            key.as_str(),
            "model"
                | "provider"
                | "maxContextTokens"
                | "max_context_tokens"
                | "systemPrompt"
                | "system_prompt"
                | "inputModalities"
                | "input_modalities"
        ) {
            return Err(invalid(format!("覆盖层不开放替换字段 {key}")));
        }
    }
    let mut out = json!({});
    if !p["toolsSubset"].is_null() {
        let tools = checked_tools(&p["toolsSubset"])?;
        let effective = video_tools::resolve(cfg,t);
        for (i, tool) in tools.iter().enumerate() {
            if tools[..i].contains(tool)
                || !effective["tools"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|n| n == tool))
            {
                return Err(invalid(format!("覆盖层工具 {tool} 重复或不在模板内")));
            }
        }
        out["toolsSubset"] = json!(tools);
    }
    if let Some(append) = optional(p, "systemPromptAppend")? {
        out["systemPromptAppend"] = json!(append);
    }
    // 群内同伴协作备注覆盖：空串/纯空白不写入键（清除覆盖、回退模板值）。
    if let Some(notes) = optional(p, "peerNotes")? {
        if let Some(text) = peer_notes_text(notes)? {
            out["peerNotes"] = json!(text);
        }
    }
    if let Some(effort) = optional(p, "thinkingEffort")? {
        if !external && !effort.is_empty() && !EFFORTS.contains(&effort) {
            return Err(invalid("thinkingEffort 不是合法档位"));
        }
        out["thinkingEffort"] = json!(effort);
    }
    if let Some(raw_paths) = p.get("writablePaths") {
        if let Some(patterns) = workspace_isolation::validate_writable_paths(raw_paths)? {
            out["writablePaths"] = json!(patterns);
        }
    }
    Ok((out != json!({})).then_some(out))
}

pub(super) fn external(cfg: &Value, t: &Value) -> bool {
    external_kind(cfg, t).is_some()
}

pub(super) fn effective_tools(t: &Value, o: &Value) -> Vec<Value> {
    t["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| o["toolsSubset"].as_array().is_none_or(|a| a.contains(tool)))
        .cloned()
        .collect()
}

pub(super) fn effective(cfg: &Value, t: &Value, o: &Value) -> RpcResult {
    let resolved = video_tools::resolve(cfg,t);
    let available_tools = effective_tools(&resolved,o);
    let provider = field(t, "provider");
    let p = &cfg["providers"][provider];
    let explicit = o["thinkingEffort"]
        .as_str()
        .or_else(|| t["thinking_effort"].as_str());
    if let Some(kind) = external_kind(cfg, t) {
        return Ok(
            json!({"providerKind":kind,"tools":available_tools,"model":t["model"],"thinkingEffort":explicit.filter(|e|!e.is_empty())}),
        );
    }
    if p.is_null() || !field(p, "kind").is_empty() {
        return Err(invalid(format!("provider {provider} 不存在或类型不受支持")));
    }
    let entry = p["models"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| m["id"] == t["model"])
        .unwrap_or(&Value::Null);
    let window = entry["context_window"]
        .as_i64()
        .filter(|n| *n > 0)
        .or_else(|| t["max_context_tokens"].as_i64().filter(|n| *n > 0))
        .ok_or_else(|| invalid("上下文窗口未知，请配置 max_context_tokens 或探测模型目录"))?;
    let levels: Vec<_> = EFFORTS
        .into_iter()
        .filter(|effort| {
            entry["supported_reasoning_levels"]
                .as_array()
                .is_some_and(|a| a.iter().any(|e| e["effort"] == *effort))
        })
        .collect();
    let effort = explicit
        .or_else(|| levels.get(levels.len().saturating_sub(1) / 2).copied())
        .filter(|e| EFFORTS.contains(e))
        .unwrap_or("");
    let system = [field(t, "system_prompt"), field(o, "systemPromptAppend")]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(
        json!({"model":t["model"],"maxContextTokens":window,"systemPrompt":system,"tools":available_tools,
        "thinkingMode":if effort.is_empty(){"disabled"}else{"adaptive"},"thinkingEffort":effort}),
    )
}

pub(super) fn public(name: &str, t: &Value) -> Value {
    let mut out = json!({
        "name":name,"provider":t["provider"],"model":t["model"],"system_prompt":field(t,"system_prompt"),
        "tools":[],"input_modalities":["text"],
    });
    for key in [
        "tools",
        "input_modalities",
        "tools_explicit",
        "max_context_tokens",
        "thinking_effort",
        "standing_requirements",
        "prompt_composition",
        "image_generation_model",
        "video_generation_model",
        "avatar_path",
        "peer_notes",
    ] {
        if !t[key].is_null() {
            out[key] = t[key].clone();
        }
    }
    for (_, column) in compaction::FIELDS {
        if let Some(value) = t.get(column) {
            out[column] = value.clone();
        }
    }
    for (key,_) in crate::compaction_plan::PERCENT_FIELDS{
        if let Some(raw)=t.get(key){out[key]=raw.clone()}
    }
    crate::compaction_plan::resolve_percentages(&mut out,|_,_|{});
    out
}

pub(super) fn listed(cfg: &Value, name: &str, t: &Value) -> Value {
    let mut row = public(name, t);
    let resolved = video_tools::resolve(cfg,t);
    for key in ["tools","toolOverrides","toolStates"] { row[key] = resolved[key].clone(); }
    if !t["prompt_composition"].is_null() {
        row["promptComposition"] = t["prompt_composition"].clone();
    }
    row
}

fn execution_target(name: &str, kind: &str, models: &Value) -> Value {
    let tools = DEFAULTS
        .into_iter()
        .filter(|tool| runtime_tools::available(tool))
        .collect::<Vec<_>>();
    json!({"provider":name,"kind":kind,"models":models,"modelRequired":!matches!(kind, "localCodex" | "localAntigravity"),"recommendedTools":tools})
}

#[test]
fn local_recommendations_match_gateway_even_without_installed_clients() {
    let gateway = execution_target("gateway", "gateway", &json!([]));
    for (name, kind) in [(LOCAL, "localCodex"), (AGY, "localAntigravity")] {
        let target = execution_target(name, kind, &json!([]));
        assert_eq!(target["recommendedTools"], gateway["recommendedTools"]);
        for tool in ["read_file", "write_file", "edit_file", "run_command"] {
            assert!(target["recommendedTools"].as_array().unwrap().iter().any(|v| v == tool));
        }
    }
}

fn preset_tools(list: &[&'static str]) -> Vec<&'static str> {
    list.iter()
        .copied()
        .filter(|tool| runtime_tools::available(tool))
        .collect()
}

/// Narrow template summary for the restricted `participant templates` action.
/// Never carries provider, model, base URL, API key or system prompt.
pub(crate) fn caller_summary(cfg: &Value, name: &str, t: &Value) -> Value {
    let resolved = video_tools::resolve(cfg, t);
    json!({"name": name, "tools": resolved["tools"], "external": external(cfg, t)})
}

pub(crate) fn role_presets() -> Value {
    let owner_and_reviewer = [
        "read_file",
        "list_dir",
        "glob_file",
        "grep_file",
        "find_symbol",
        "get_current_time",
        "run_command",
        "read_spill",
        "job_output",
        "job_list",
        "job_kill",
    ];
    let coder = [
        "read_file",
        "write_file",
        "edit_file",
        "list_dir",
        "glob_file",
        "grep_file",
        "find_symbol",
        "get_current_time",
        "run_command",
        "read_spill",
        "job_output",
        "job_list",
        "job_kill",
    ];
    let coord_owner = [
        "read_file",
        "list_dir",
        "glob_file",
        "grep_file",
        "find_symbol",
        "get_current_time",
        "read_spill",
        "group_create_child",
        "group_external_send",
        "group_external_read",
        "group_external_decide",
        "group_workspace_status",
        "group_workspace_merge",
        "group_workspace_reclaim",
    ];
    let coord_planner = [
        "read_file",
        "write_file",
        "edit_file",
        "list_dir",
        "glob_file",
        "grep_file",
        "find_symbol",
        "get_current_time",
        "read_spill",
    ];
    let coord_reviewer = [
        "read_file",
        "list_dir",
        "glob_file",
        "grep_file",
        "find_symbol",
        "get_current_time",
        "read_spill",
        "group_external_read",
        "group_workspace_status",
    ];
    json!([
        {
            "name": "dev-owner",
            "label": "开发群主（统筹与验收）",
            "description": "拆解开发需求、协调编码与审查分工、运行校验命令并验收交付。",
            "systemPrompt": "你是软件开发群的群主，负责拆解需求、明确派工给编码员与审查员、在验收前核对测试与审查结论，只汇报实质进展与最终交付结果。发布工单后须在同轮明确 @ 对应编码员或审查员接手，不得仅留下未派工的 open 工单就结束本轮。",
            "tools": preset_tools(&owner_and_reviewer),
        },
        {
            "name": "dev-coder",
            "label": "开发编码员（实现与自测）",
            "description": "阅读源码、实施代码改动并运行构建与单元测试后汇报修改和验证结果。",
            "systemPrompt": "你是软件开发群的编码员，改动前先读取相关源码，保持变更聚焦并遵循项目规范；改完后运行构建与单元测试，清晰汇报修改文件、测试命令与实际结果。当前工作回合无单轮工具次数上限，尽量在同轮完成修改与验证后再汇报。",
            "tools": preset_tools(&coder),
        },
        {
            "name": "dev-reviewer",
            "label": "代码审查员（只读核查与验证）",
            "description": "独立审查代码改动、核对规格边界并运行只读检查或测试，不直接修改源文件。",
            "systemPrompt": "你是软件开发群的独立代码审查员，只读检查 diff、规格边界与潜在缺陷，必要时运行只读校验或测试，按文件与行号明确指出阻断项与风险，不直接修改代码。",
            "tools": preset_tools(&owner_and_reviewer),
        },
        {
            "name": "coordinator-owner",
            "label": "统筹群主（派发、合并与回收）",
            "description": "在统筹群内拆解任务、并行拉起隔离 Worktree 开发子群、监督交付并执行受控合并与回收；物理无命令行与写文件权限。",
            "systemPrompt": "你是多职能统筹群的群主，先与规划员和审查员对齐方案与文件边界；无强依赖且文件边界不重叠的任务，应一次并行调用 group_create_child(workspaceMode=\"git_worktree\") 与 group_external_send 派发后结束当前步等待，子群终态时系统会自动唤醒，无需循环轮询。创建隔离子群时，若自身模板为只读模板，务必为 dev-coder / dev-owner / dev-reviewer 成员显式指定具备写文件或命令执行权限的 templateName（省略会继承自身模板并在工具不足时被拒绝）。子群先完先交由审查员核查，审查通过后用 group_workspace_merge 逐个受控合回主仓并用 group_workspace_reclaim 回收目录（日常统筹中确认该子群已合入且无需继续留在活跃列表时，可自主传 archiveGroup: true 软归档收起，原件永久保留），全部合入后提醒在主仓做统一构建与回归验证。你没有写文件与命令行权限，不得尝试直接改动源码。",
            "tools": preset_tools(&coord_owner),
        },
        {
            "name": "coordinator-planner",
            "label": "规划与工件员（文档/规格白名单）",
            "description": "起草与修订规格、设计与文档工件；受 writablePaths 物理白名单限制且无命令行权限，无法改动业务源码。",
            "systemPrompt": "你是统筹群的规划与工件员，负责阅读代码库并编写/修订规格与文档工件。你的写文件权限受 writablePaths 白名单硬性限定在文档与规格目录内，且无命令行权限；业务代码实施应交由统筹群主拉起隔离开发子群完成。",
            "tools": preset_tools(&coord_planner),
            "writablePaths": ["openspec/**", "Docs/**", "docs/**", "*.md"],
        },
        {
            "name": "coordinator-reviewer",
            "label": "统筹审查员（只读分支与规格复审）",
            "description": "只读审查规划工件、子群公开汇报与隔离分支差异（group_workspace_status），物理无写文件与命令行权限。",
            "systemPrompt": "你是统筹群的独立审查员，负责只读核查规划工件、通过 group_external_read 与 group_workspace_status 审查隔离子群进展与已提交分支差异，明确给出通过或阻断意见，不修改任何文件。",
            "tools": preset_tools(&coord_reviewer),
        }
    ])
}

/// Core mutating/execution tools that a `git_worktree` child role preset strictly requires
/// to function without silently degenerating into a read-only member.
pub(crate) fn preset_required_tools(name: &str) -> &'static [&'static str] {
    match name {
        "dev-coder" => &["write_file", "edit_file", "run_command"],
        "dev-owner" | "dev-reviewer" => &["run_command"],
        _ => &[],
    }
}

pub(super) fn list(_core: &Core, cfg: &Value, p: &Value) -> RpcResult {
    if let Some(draft) = p.get("compactionPreview") {
        return Ok(json!({"compactionPreview":compaction::preview(cfg,draft)?}));
    }
    let mut out: Value = serde_json::from_str(include_str!("template_fields.json"))?;
    let names = tools();
    if let Some(groups) = out["toolGroups"].as_array_mut() {
        groups.retain_mut(|group| {
            let entries = group["tools"].as_array_mut().expect("invalid tool group");
            entries.retain(|entry| names.iter().any(|name| entry["name"] == name.as_str()));
            !entries.is_empty()
        });
    }
    let types = cfg["agent_types"].as_object().unwrap();
    let providers = cfg["providers"].as_object().unwrap();
    let mut targets = vec![];
    for (name, spec) in providers {
        let kind = match field(spec, "kind") {
            "" => "gateway",
            "codex" => "codex",
            "antigravity" => "antigravity",
            _ => continue,
        };
        targets.push(execution_target(
            name,
            kind,
            &providers::public(spec)["models"],
        ));
    }
    if p["includeLocalCodex"] == true && !providers.contains_key(LOCAL) {
        let available = providers::codex_path().is_some();
        if available || types.values().any(|t| t["provider"] == LOCAL) {
            out["localCodex"] = json!(LOCAL);
        }
        if available {
            targets.push(execution_target(LOCAL, "localCodex", &json!([])));
        }
    }
    if p["includeLocalAntigravity"] == true && !providers.contains_key(AGY) {
        let available = super::super::chat::external::acp::path().is_some();
        if available || types.values().any(|t| t["provider"] == AGY) {
            out["localAntigravity"] = json!(AGY);
        }
        if available {
            targets.push(execution_target(AGY, "localAntigravity", &json!([])));
        }
    }
    out["toolPolicyVersion"] = json!(1);
    out["compactionStyles"] = compaction_styles::list(cfg)?;
    out["executionTargets"] = json!(targets);
    out["templates"] = json!(
        types
            .iter()
            .map(|(n, t)| {
                let mut row = listed(cfg,n, t);
                let kind = external_kind(cfg, t);
                row["providerKind"] = json!(kind.unwrap_or("gateway"));
                let entry = providers
                    .get(field(t, "provider"))
                    .and_then(|p| p["models"].as_array())
                    .and_then(|models| models.iter().find(|m| m["id"] == t["model"]));
                if let Some(levels) = entry.and_then(|e| e["supported_reasoning_levels"].as_array())
                {
                    row["supportedEfforts"] = json!(
                        levels
                            .iter()
                            .filter_map(|v| v["effort"].as_str())
                            .filter(|level| kind.is_some() || EFFORTS.contains(level))
                            .collect::<Vec<_>>()
                    );
                }
                if let Ok(actual) = effective(cfg, t, &Value::Null) {
                    row["effectiveEffort"] = actual["thinkingEffort"].clone();
                }
                row
            })
            .collect::<Vec<_>>()
    );
    out["providers"] = json!(providers.keys().collect::<Vec<_>>());
    out["tools"] = json!(names);
    out["defaultTools"] = json!(DEFAULTS);
    out["rolePresets"] = role_presets();
    out["thinkingEfforts"] = json!(EFFORTS);
    out["allowedModalities"] = json!(["text", "image"]);
    out["effectiveNote"] =
        json!("视频工具在下一次成员请求时重新计算，已有成员的工具子集仍然有效。推理强度从下一条消息起生效。");
    Ok(out)
}

fn check_unused(db: &Connection, name: &str) -> Result<(), RpcError> {
    let refs: String = db.query_row(
        "SELECT coalesce(group_concat(title||'（'||id||'）','、'),'') FROM sessions
         WHERE agent_type=?1 OR id IN (SELECT group_session_id FROM group_members WHERE template_name=?1 AND removed_at IS NULL)",
        [name], |r| r.get(0))?;
    if !refs.is_empty() {
        return Err(invalid(format!("模板 {name} 被 {refs} 引用，不能删除或改名")));
    }
    Ok(())
}

pub(super) fn modify(root: &Path, db: &Connection, cfg: &mut Value, method: &str, p: &Value) -> RpcResult {
    let types = &cfg["agent_types"];
    if method == "template.delete" {
        let name = text(p, "templateName")?;
        if name == "general" {
            return Err(invalid("general 模板不可删"));
        }
        sessions::template(cfg, name)?;
        let users = compaction::users(cfg, name);
        if !users.is_empty() {
            return Err(invalid(format!("整理模板 {name} 被 {} 引用，不能删除", users.join("、"))));
        }
        check_unused(db, name)?;
        cfg["agent_types"].as_object_mut().unwrap().remove(name);
        return Ok(json!({"templateName":name,"deleted":true}));
    }
    if p.get("kind").is_some() {
        return Err(invalid("template.save 不接受模板级 kind"));
    }
    let name = text(p, "name")?.trim();
    let original = optional(p, "originalName")?.map(str::trim);
    let created = method == "template.derive" || (method == "template.save" && original.is_none());
    let rename = original.filter(|old| method == "template.save" && *old != name);
    if let Some(old) = rename {
        if old == "general" || types.get(name).is_some() || compaction::users(cfg, old).is_empty() {
            return Err(invalid("只允许将未被会话使用的整理模板改为新名称"));
        }
        check_unused(db, old)?;
    }
    if created && types.get(name).is_some() {
        return Err(invalid(format!("模板 {name} 已存在")));
    }
    let source = match method {
        "template.derive" => sessions::template(cfg, text(p, "source")?.trim())?,
        _ if !created => sessions::template(cfg, rename.unwrap_or(name))?,
        _ => &Value::Null,
    };
    let base = if source.is_null() {
        &types["general"]
    } else {
        source
    };
    let selection=if method=="template.save"{p}else{&p["changes"]};
    if selection.get("tools").is_some_and(|v|!v.is_array()) {
        return Err(invalid("tools 必须为数组，清空请使用空数组"));
    }
    if selection.get("toolOverrides").is_some_and(|v|!v.is_object()) {
        return Err(invalid("toolOverrides 必须为对象，恢复继承请将对应项设为 null"));
    }
    let mut draft = p.clone();
    if method != "template.save" {
        let allowed: Value = serde_json::from_str(include_str!("template_fields.json"))?;
        let changes = p["changes"]
            .as_object()
            .ok_or_else(|| invalid("changes 必须是 JSON 对象"))?;
        draft = json!({"provider":source["provider"],"model":source["model"],"thinkingEffort":source["thinking_effort"],
            "systemPrompt":source["system_prompt"],"tools":source["tools"],"maxContextTokens":source["max_context_tokens"]});
        for (key, value) in changes {
            if key != "compactionRoute" && allowed["fields"].get(key).is_none() {
                return Err(invalid(format!("changes.{key} 不是可编辑的模板字段")));
            }
            if !value.is_null()
                || compaction::FIELDS.iter().any(|(k,_)| key == k)
                || matches!(key.as_str(), "imageGenerationModel" | "videoGenerationModel" | "promptComposition")
            {
                draft[key] = value.clone();
            }
        }
    }
    if !source.is_null() && draft.get("tools").is_none() {
        draft["tools"] = source["tools"].clone();
    }
    let provider = text(&draft, "provider")?.trim();
    let model = optional(&draft, "model")?.unwrap_or("").trim();
    let provider_cfg = &cfg["providers"][provider];
    let local = local_kind(cfg,provider).is_some();
    if !local && (provider_cfg.is_null() || !matches!(field(provider_cfg, "kind"), "" | "codex" | "antigravity")) {
        return Err(invalid(format!("provider {provider} 未定义或类型不受支持")));
    }
    let external = local || matches!(field(provider_cfg,"kind"),"codex" | "antigravity");
    if !local && model.is_empty() {
        return Err(invalid("模型不能为空"));
    }
    let effort = optional(&draft, "thinkingEffort")?.unwrap_or("").trim();
    if !external && !effort.is_empty() && !EFFORTS.contains(&effort) {
        return Err(invalid("推理强度不合法"));
    }
    let tools = if draft["tools"].is_null() {
        vec![]
    } else {
        checked_tools(&draft["tools"])?
    };
    let mut t = json!({"provider":provider,"model":model,"system_prompt":optional(&draft,"systemPrompt")?.unwrap_or(""),"tools":tools});
    if source["tools_explicit"] == true || name == "general"
        && tools.len() == 2
        && tools.iter().any(|t| t == "read_file")
        && tools.iter().any(|t| t == "list_dir")
    {
        t["tools_explicit"] = json!(true);
    }
    if !effort.is_empty() {
        t["thinking_effort"] = json!(effort);
    }
    let w = &draft["maxContextTokens"];
    let window = match w {
        Value::Null => None,
        Value::String(s) if s.trim().is_empty() => None,
        Value::String(s) => Some(s.trim().parse::<i64>().unwrap_or(0)),
        _ if w.is_i64() => w.as_i64(),
        _ => return Err(invalid("maxContextTokens 必须是整数或字符串")),
    };
    if let Some(n) = window {
        if n > 0 {
            t["max_context_tokens"] = json!(n);
        } else if !external {
            return Err(invalid("上下文窗口必须是正整数"));
        }
    }
    let stored = base;
    let base = public(name, base);
    if external && w.is_null() && !base["max_context_tokens"].is_null() { t["max_context_tokens"]=base["max_context_tokens"].clone(); }
    for key in [
        "standing_requirements",
    ] {
        if !base[key].is_null() {
            t[key] = base[key].clone();
        }
    }
    for (key, column) in [
        ("compactionThresholdPercent", "compaction_threshold_percent"),
        (
            "compactionWaitThresholdPercent",
            "compaction_wait_threshold_percent",
        ),
    ] {
        // A patch to another field must not overwrite a legacy value
        // or turn an absent setting into an explicit null.
        if !created && selection.get(key).is_none() {
            if let Some(raw)=stored.get(column){t[column]=raw.clone()}
        }else{t[column]=base[column].clone()}
        if selection.get(key).is_some_and(Value::is_null) && !external{
            return Err(invalid(format!("{key} 必须是整数")));
        }
        if !draft[key].is_null() {
            let n = draft[key]
                .as_i64()
                .ok_or_else(|| invalid(format!("{key} 必须是整数")))?;
            if (1..=100).contains(&n) {
                t[column] = json!(n);
            } else if !external {
                return Err(invalid(format!("{key} 必须是 1 到 100 的整数")));
            }
        }
    }
    if draft["inputModalities"].is_null() {
        t["input_modalities"] = base["input_modalities"].clone();
    } else {
        let mut modes = vec![];
        for m in strings(&draft["inputModalities"], "inputModalities")? {
            if !matches!(m.as_str(), "image" | "text") {
                return Err(invalid(format!("输入模态不支持 {m}")));
            }
            if !modes.contains(&m) {
                modes.push(m);
            }
        }
        if modes.is_empty() {
            modes.push("text".into());
        }
        t["input_modalities"] = json!(modes);
    }
    if let Some(avatar) = optional(&draft, "avatarPath")? {
        if !avatar.trim().is_empty() {
            t["avatar_path"] = json!(config::avatar(root, avatar.trim())?);
        }
    } else if !source["avatar_path"].is_null() {
        t["avatar_path"] = source["avatar_path"].clone();
    }
    // 同伴协作备注四态：省略或 null 只在修改既有模板时保留原值；新建与 `template.derive`
    // 一律不写入，绝不继承 `general` 或源模板的 `peer_notes`；空串/纯空白移除键；
    // 非字符串由 `optional` 以 `-32602` 拒绝并点名 peerNotes。
    match optional(&draft, "peerNotes")? {
        Some(raw) => {
            if let Some(text) = peer_notes_text(raw)? {
                t["peer_notes"] = json!(text);
            }
        }
        None => {
            if method != "template.derive" && !created && !source["peer_notes"].is_null() {
                t["peer_notes"] = source["peer_notes"].clone();
            }
        }
    }
    let image = match draft.get("imageGenerationModel") {
        Some(v) => config::target(cfg, v)?,
        None => source["image_generation_model"].clone(),
    };
    if !image.is_null() {
        t["image_generation_model"] = image;
    }
    // 视频生成目标：null 跟随全局，固定目标覆盖；不改变生图目标。
    let video = match draft.get("videoGenerationModel") {
        Some(v) => config::video_target(cfg, v)?,
        None => source["video_generation_model"].clone(),
    };
    if !video.is_null() {
        t["video_generation_model"] = video;
    }
    let composition = draft
        .get("promptComposition")
        .unwrap_or(&source["prompt_composition"]);
    if !composition.is_null() {
        prompts::resolve(db, composition)?;
        t["prompt_composition"] = composition.clone();
    }
    compaction::bind(cfg, name, &mut t, source, &draft)?;
    if rename.is_some_and(|old| t["compaction_template"] == old) {
        return Err(invalid("整理模板不能通过改名引用自身"));
    }
    let users = compaction::users(cfg, rename.unwrap_or(name));
    if !users.is_empty() {
        if external {
            return Err(invalid(format!("{} 使用此整理模板，不能切换到外部目标", users.join("、"))));
        }
        effective(cfg, &t, &Value::Null)?;
    }
    video_tools::save(&mut t,source,&draft, if method == "template.save" {p} else {&p["changes"]}, method=="template.save")?;
    if let Some(old) = rename {
        cfg["agent_types"].as_object_mut().unwrap().remove(old);
        for user in users {
            cfg["agent_types"][user]["compaction_template"] = json!(name);
        }
    }
    let result = json!({"template":listed(cfg,name,&t),"created":created});
    cfg["agent_types"][name] = t;
    Ok(result)
}

/// 只读草稿统计的备注文本：只读既有持久化表，不写配置也不写数据库。
const PEER_NOTES_NOTE: &str =
    "草稿仅基于近期本地协作统计生成，不会自动保存；请按实际体验删改后手动保存。";
const PEER_NOTES_EMPTY: &str =
    "暂无该模板的群协作历史记录，请先积累几轮真实协作后再生成草稿，或直接手动填写。";

/// `template.peerNotes.draft`：按模板（及可选 groupId/memberId）汇总近期步证据的
/// 客观统计，返回可编辑中文草稿。严格只读，调用方不得写盘或广播事件。
pub(super) fn peer_notes_draft(db: &Connection, cfg: &Value, p: &Value) -> RpcResult {
    const SAMPLE_STEPS: i64 = 50;
    let template = text(p, "templateName")?.trim();
    if cfg["agent_types"].get(template).is_none() {
        return Err(invalid(format!("Agent 模板 \"{template}\" 不存在")));
    }
    let group = optional(p, "groupId")?.map(str::trim).filter(|s| !s.is_empty());
    let member = optional(p, "memberId")?.map(str::trim).filter(|s| !s.is_empty());
    struct Sample {
        group: String,
        send: String,
        member: String,
        id: i64,
        status: String,
        reason: String,
        corrections: i64,
        run: Option<String>,
    }
    let mut samples: Vec<Sample> = vec![];
    {
        // 先在 SQL 里按成员与模板（及可选群/成员）过滤，再在目标模板历史内限量取最近样本；
        // 不能先全库截断，否则其他群噪声会把有历史的模板挤成零样本。
        let mut stmt = db.prepare(
            "SELECT e.id, e.group_id, e.client_send_id, e.detail \
             FROM group_task_evidence e \
             JOIN group_members m ON m.group_session_id = e.group_id \
               AND m.id = json_extract(e.detail, '$.memberId') \
             WHERE e.kind='steps' AND m.template_name=?1 \
               AND (?2 IS NULL OR e.group_id=?2) \
               AND (?3 IS NULL OR m.id=?3) \
             ORDER BY e.id DESC LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![template, group, member, SAMPLE_STEPS], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        for row in rows {
            let (id, group_id, send, detail) = row?;
            let detail = detail
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                .unwrap_or(Value::Null);
            samples.push(Sample {
                group: group_id,
                send,
                member: detail["memberId"].as_str().unwrap_or("").to_owned(),
                id,
                status: detail["status"].as_str().unwrap_or("").to_owned(),
                reason: detail["reasonCode"].as_str().unwrap_or("").to_owned(),
                corrections: detail["correctionsUsed"].as_i64().unwrap_or(0),
                run: detail["runId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            });
        }
    }
    let (mut failed, mut skipped, mut corrected, mut tools_total) = (0usize, 0usize, 0usize, 0usize);
    {
        // 新步的步证据带真实 runId：直接按该 run 统计 control=0 的工具与纠偏。
        // 旧步记录没有 runId：退回相邻步证据区间，用区间内 toolSummaries 的 ref 定位活动与 run。
        let mut previous = db.prepare(
            "SELECT coalesce(max(id),0) FROM group_task_evidence WHERE kind='steps' \
             AND group_id=?1 AND client_send_id=?2 AND json_extract(detail,'$.memberId')=?3 AND id<?4",
        )?;
        let mut run_tools = db.prepare(
            "SELECT a.id FROM group_activities a WHERE a.group_id=?1 AND a.member_id=?2 \
             AND a.run_id=?3 AND a.control=0",
        )?;
        let mut activities = db.prepare(
            "SELECT a.id, a.run_id, a.control FROM group_task_evidence ts \
             JOIN group_activities a ON a.id = ts.ref WHERE ts.kind='toolSummaries' \
             AND ts.group_id=?1 AND ts.client_send_id=?2 AND ts.id>?3 AND ts.id<?4 AND a.member_id=?5",
        )?;
        let mut correction = db.prepare(
            "SELECT EXISTS(SELECT 1 FROM gateway_attempts WHERE session_id=?1 AND member_id=?2 \
             AND run_id=?3 AND json_extract(record,'$.purpose')='correction')",
        )?;
        // 旧步回退：同群同成员同一发送的全部历史步证据计数，以及该发送的网关尝试 run 集合。
        // 仅当二者都唯一时才能把纠偏归到该步，多步或跑多 run 一律不串算。
        let mut steps_of_send = db.prepare(
            "SELECT count(*) FROM group_task_evidence WHERE kind='steps' AND group_id=?1 \
             AND client_send_id=?2 AND json_extract(detail,'$.memberId')=?3",
        )?;
        let mut runs_of_send = db.prepare(
            "SELECT DISTINCT run_id FROM gateway_attempts WHERE session_id=?1 AND member_id=?2 \
             AND client_send_id=?3 AND run_id IS NOT NULL",
        )?;
        for sample in &samples {
            if sample.status == "failed" {
                failed += 1;
            }
            if sample.reason == "user_skipped" {
                skipped += 1;
            }
            let mut tools = std::collections::HashSet::new();
            let mut runs = std::collections::HashSet::new();
            if let Some(run) = &sample.run {
                runs.insert(run.clone());
                let rows = run_tools.query_map(
                    params![sample.group, sample.member, run],
                    |r| r.get::<_, String>(0),
                )?;
                for row in rows {
                    tools.insert(row?);
                }
            } else {
                let before: i64 = previous.query_row(
                    params![sample.group, sample.send, sample.member, sample.id],
                    |r| r.get(0),
                )?;
                let rows = activities.query_map(
                    params![sample.group, sample.send, before, sample.id, sample.member],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?,
                        ))
                    },
                )?;
                for row in rows {
                    let (id, run, control) = row?;
                    runs.insert(run);
                    if control == 0 {
                        tools.insert(id);
                    }
                }
            }
            tools_total += tools.len();
            if runs.is_empty() {
                // 旧步可能只成功调用过被摘要过滤的控制工具，因而既无 toolSummaries 也无 runId。
                // 只有全部历史里同群同成员同一发送仅此一步、且该发送的网关尝试只有唯一 run 时
                // 才能唯一归属；否则可能串算到其他步，宁可不计。
                let steps: i64 = steps_of_send.query_row(
                    params![sample.group, sample.send, sample.member],
                    |r| r.get(0),
                )?;
                if steps == 1 {
                    let mut found: Vec<String> = vec![];
                    let rows = runs_of_send.query_map(
                        params![sample.group, sample.member, sample.send],
                        |r| r.get::<_, String>(0),
                    )?;
                    for row in rows {
                        found.push(row?);
                    }
                    if found.len() == 1 {
                        runs.insert(found.remove(0));
                    }
                }
            }
            // 两种纠偏来源（步骤自身计数与网关纠偏尝试）同一步只计一次。
            let mut is_correction = sample.corrections > 0;
            if !is_correction {
                for run in &runs {
                    if correction.query_row(
                        params![sample.group, sample.member, run],
                        |r| r.get::<_, bool>(0),
                    )? {
                        is_correction = true;
                        break;
                    }
                }
            }
            if is_correction {
                corrected += 1;
            }
        }
    }
    let sample_steps = samples.len();
    let avg = if sample_steps == 0 {
        0.0
    } else {
        (tools_total as f64 / sample_steps as f64 * 10.0).round() / 10.0
    };
    let (draft, note) = if sample_steps == 0 {
        (String::new(), PEER_NOTES_EMPTY)
    } else {
        let mut parts = vec![format!("近期协作 {sample_steps} 步，平均每步调用 {avg:.1} 次工具")];
        if corrected > 0 {
            parts.push(format!("出现 {corrected} 次交卷纠正"));
        }
        if skipped > 0 {
            parts.push(format!("有 {skipped} 次人工跳过"));
        }
        if failed > 0 {
            parts.push(format!("有 {failed} 步失败"));
        }
        let advice = if corrected > 0 {
            "派工时建议一次写清验收边界与自测命令，并提醒其在同轮完成修改与验证后再交卷。"
        } else {
            "派工时建议保持清晰的验收标准与自测要求，交付前核对其实际修改与验证结果。"
        };
        (format!("{}；{advice}", parts.join("，")), PEER_NOTES_NOTE)
    };
    Ok(json!({
        "templateName": template,
        "sampleSteps": sample_steps,
        "stats": {
            "avgToolsPerStep": avg,
            "correctionSteps": corrected,
            "skippedSteps": skipped,
            "failedSteps": failed,
        },
        "draft": draft,
        "note": note,
    }))
}
