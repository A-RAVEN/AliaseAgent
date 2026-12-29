use super::*;
use crate::native::tools as runtime_tools;

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub(super) const DEFAULTS: [&str; 24] = [
    "group_create_child", "group_external_send", "group_external_read", "group_external_decide",
    "read_file",
    "write_file",
    "edit_file",
    "list_dir",
    "get_current_time",
    "glob_file",
    "grep_file",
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
    if let Some(effort) = optional(p, "thinkingEffort")? {
        if !external && !effort.is_empty() && !EFFORTS.contains(&effort) {
            return Err(invalid("thinkingEffort 不是合法档位"));
        }
        out["thinkingEffort"] = json!(effort);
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
        .filter(|tool| {
            kind == "gateway"
                || !matches!(
                    *tool,
                    "read_file"
                        | "list_dir"
                        | "glob_file"
                        | "grep_file"
                        | "write_file"
                        | "edit_file"
                        | "run_command" | "job_output" | "job_list" | "job_kill"
                )
        })
        .collect::<Vec<_>>();
    json!({"provider":name,"kind":kind,"models":models,"modelRequired":!matches!(kind, "localCodex" | "localAntigravity"),"recommendedTools":tools})
}

fn preset_tools(list: &[&str]) -> Vec<&'static str> {
    DEFAULTS
        .into_iter()
        .filter(|tool| list.contains(tool) && runtime_tools::available(tool))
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
        "get_current_time",
        "run_command",
        "read_spill",
        "job_output",
        "job_list",
        "job_kill",
    ];
    json!([
        {
            "name": "dev-owner",
            "label": "开发群主（统筹与验收）",
            "description": "拆解开发需求、协调编码与审查分工、运行校验命令并验收交付。",
            "systemPrompt": "你是软件开发群的群主，负责拆解需求、明确派工给编码员与审查员、在验收前核对测试与审查结论，只汇报实质进展与最终交付结果。",
            "tools": preset_tools(&owner_and_reviewer),
        },
        {
            "name": "dev-coder",
            "label": "开发编码员（实现与自测）",
            "description": "阅读源码、实施代码改动并运行构建与单元测试后汇报修改和验证结果。",
            "systemPrompt": "你是软件开发群的编码员，改动前先读取相关源码，保持变更聚焦并遵循项目规范；改完后运行构建与单元测试，清晰汇报修改文件、测试命令与实际结果。",
            "tools": preset_tools(&coder),
        },
        {
            "name": "dev-reviewer",
            "label": "代码审查员（只读核查与验证）",
            "description": "独立审查代码改动、核对规格边界并运行只读检查或测试，不直接修改源文件。",
            "systemPrompt": "你是软件开发群的独立代码审查员，只读检查 diff、规格边界与潜在缺陷，必要时运行只读校验或测试，按文件与行号明确指出阻断项与风险，不直接修改代码。",
            "tools": preset_tools(&owner_and_reviewer),
        }
    ])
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

fn check_unused(core: &Core, name: &str) -> Result<(), RpcError> {
    let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    let refs: String = db.query_row(
        "SELECT coalesce(group_concat(title||'（'||id||'）','、'),'') FROM sessions
         WHERE agent_type=?1 OR id IN (SELECT group_session_id FROM group_members WHERE template_name=?1 AND removed_at IS NULL)",
        [name], |r| r.get(0))?;
    if !refs.is_empty() {
        return Err(invalid(format!("模板 {name} 被 {refs} 引用，不能删除或改名")));
    }
    Ok(())
}

pub(super) fn modify(core: &Core, cfg: &mut Value, method: &str, p: &Value) -> RpcResult {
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
        check_unused(core, name)?;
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
        check_unused(core, old)?;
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
            t["avatar_path"] = json!(config::avatar(core, avatar.trim())?);
        }
    } else if !source["avatar_path"].is_null() {
        t["avatar_path"] = source["avatar_path"].clone();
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
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        prompts::resolve(&db, composition)?;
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
