//! Build a capability view for one request, without changing the template.
use super::*;

fn is_control_tool(name: &str) -> bool {
    matches!(
        name,
        "group_work"
            | "group_read"
            | "group_send"
            | "group_route"
            | "group_react"
            | "read_tool_result"
            | "claim_work"
    )
}

fn live_capability_key<'a>(
    name: &'a str,
    cfg: &'a model::Config,
    live: &model::Config,
    bindings: &std::collections::BTreeMap<String, String>,
) -> Option<Option<&'a str>> {
    if name.starts_with("mcp__") {
        let binding = cfg.template["_mcpSources"][name][0].as_str();
        if binding.is_none() || binding != bindings.get(name).map(String::as_str) {
            return None;
        }
        Some(binding)
    } else {
        let cap = crate::native::mcp::capability(name);
        if live.template_name != cfg.template_name || !live.names.iter().any(|n| n == cap) {
            return None;
        }
        Some(Some(cap))
    }
}

fn idle_exempt(
    name: &str,
    key: Option<&str>,
    cfg: &model::Config,
    allowed: &BTreeSet<String>,
    local: bool,
) -> bool {
    (name != "generate_video" && key.is_some_and(|k| allowed.contains(k)))
        || (allowed.contains(ATTACHMENT) && local && model::media::direct(cfg, name))
}

/// Compute the exact sorted tool names newly unlocked when transitioning an idle member
/// turn to active work execution, using the same live resolution rules as `surface()`.
pub(super) fn unlocked_tools(
    c: &Connection,
    turn: &Turn,
    member: &str,
) -> Result<Vec<String>, RpcError> {
    let mut cfg = model::Config::load_with(&turn.core, &turn.sid, Some(member), c)?;
    let (_, mut defs) = cfg.surface(turn);
    super::super::super::mcp::refresh(&mut cfg.names, &mut cfg.template, &mut defs);
    let bindings = super::super::super::mcp::bindings();
    let allowed = policy(c, &turn.sid)?;
    let local = model::media::local_turn(turn, c)?;
    let mut unlocked = BTreeSet::new();
    for item in defs.as_array().into_iter().flatten() {
        let Some(name) = item["name"].as_str() else {
            continue;
        };
        if is_control_tool(name) {
            continue;
        }
        let Some(key) = live_capability_key(name, &cfg, &cfg, &bindings) else {
            continue;
        };
        if !idle_exempt(name, key, &cfg, &allowed, local) {
            unlocked.insert(name.to_owned());
        }
    }
    Ok(unlocked.into_iter().collect())
}

pub(in crate::native::chat) fn surface(
    turn: &mut Turn,
    cfg: &model::Config,
    system: &mut String,
    defs: &mut Value,
) -> Result<(), RpcError> {
    let Some(member) = turn.member().map(str::to_owned) else {
        return Ok(());
    };
    let live = model::Config::load(&turn.core, &turn.sid, Some(&member))?;
    let bindings = super::super::super::mcp::bindings();
    let c = db(&turn.core)?;
    let sid = &turn.sid;
    let current = active(&c, turn, &member)?;
    turn.work_execution = current.as_ref().map(|v| v.1.clone());
    let has_work = current.is_some();
    let owner = owner(&c, sid)?.as_deref() == Some(&member);
    let busy = grants::blocked(&c, sid, &member)?;
    let auto = !has_work && owner && !busy && automatic::eligible(&c, turn)?;
    turn.auto_ticket = auto.then(new_id);
    let step = turn.lease["stepId"].as_str().unwrap_or(&turn.run_id);
    let key = json!([turn.task(), step]).to_string();
    let did = |action: &str| -> Result<bool, RpcError> {
        Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action=?)",
        params![sid,member,key,action],|r|r.get(0))?)
    };
    let automated = has_work && automatic::current(&c, turn)?.is_some();
    let can_publish = owner && !automated && !did("claim")?;
    {
        let mut dispatch = turn.dispatch.lock().unwrap();
        dispatch.publish_disabled = !can_publish;
        dispatch.automated = automated;
        dispatch.active = turn.work_execution.clone();
    }
    let published_here = did("publish")?;
    let can_claim = !busy && (!owner || !published_here);
    let mut actions = vec!["list"];
    if can_publish {
        actions.push("publish");
    }
    if !owner {
        actions.push("propose");
    }
    let rows = visible_work(&c, sid, None, true, Some(&member), None)?;
    let held = rows.as_array().unwrap();
    let has = |state: &str| {
        held.iter()
            .any(|j| j["state"] == state && j["restricted"] != true)
    };
    let running = if let Some((_, exec)) = &current {
        c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='started')",
            [exec],
            |r| r.get::<_, bool>(0),
        )?
    } else {
        false
    };
    if can_claim && has("open") {
        actions.push("claim");
    }
    for item in held {
        if item["runner"] == member && grants::owns(&c, required(item, "id")?, &member)? {
            actions.push("release");
            break;
        }
    }
    if owner {
        if has("proposed") {
            actions.extend(["approve", "reject"]);
        }
        if held
            .iter()
            .any(|j| j["state"] == "active" || j["state"] == "open")
        {
            actions.extend(["complete", "withdraw"]);
        }
    }
    let unknown = outcome_unknown(&c, turn.work_execution.as_deref())?;
    let allowed = policy(&c, sid)?;
    let local = model::media::local_turn(turn, &c)?;
    let mut needs_work = false;
    let mut locked_command = false;
    let mut locked_web_fetch = false;
    let mut locked_web_search = false;
    let mut locked_mcp_register = false;
    let mut locked_mcp_list = false;
    let mut locked_mcp_tools = false;
    let mut cross_group = Vec::new();
    let mut create_child = false;
    let mut direct = false;
    let tools = defs
        .as_array_mut()
        .ok_or_else(|| invalid("invalid_tool_catalog"))?;
    let recipients = if can_publish {
        dispatch::candidates(turn, cfg, &live)
    } else {
        vec![]
    };
    for route in tools.iter_mut().filter(|item| item["name"] == "group_route") {
        let schema = if route["inputSchema"].is_object() { "inputSchema" } else { "input_schema" };
        let Some(props) = route.get_mut(schema).and_then(|s| s.get_mut("properties")) else {
            continue;
        };
        let mut choices = Vec::new();
        if owner && turn.delegated_by.is_none() {
            for job in held {
                if job["state"] == "active" && job["restricted"] != true {
                    let id = required(job, "id")?;
                    if link(&c, sid, &member, id).is_ok() {
                        choices.push(id);
                    }
                }
            }
        }
        if choices.is_empty() {
            if let Some(fields) = props.as_object_mut() {
                fields.remove("continueWork");
            }
        } else {
            props["continueWork"] = json!({
                "type":"string", "enum":choices,
                "description":"安排原负责人继续执行的工作编号。只选接话成员不授予执行权限。"
            });
            route["description"] = json!("结束本轮，公开答复或沉默。members 选接话人，continueWork 选要继续执行的工作。");
        }
    }
    for item in tools.iter_mut().filter(|v| v["name"] == "group_work") {
        let schema = if item["inputSchema"].is_object() {
            &mut item["inputSchema"]
        } else {
            &mut item["input_schema"]
        };
        let props = &mut schema["properties"];
        props["action"]["enum"] = json!(actions);
        if let Some(fields) = props.as_object_mut() {
            fields.retain(|key, _| match key.as_str() {
                "tasks" => can_publish,
                "title" => !owner || can_publish,
                "message" | "audience" | "attention" => actions.contains(&"claim"),
                "id" => actions
                    .iter()
                    .any(|a| !matches!(*a, "list" | "publish" | "propose")),
                _ => true,
            });
        }
        let mut detail = String::from("按 id 操作。仅 list 可与一次 group_read 同用。");
        if !recipients.is_empty() {
            props["tasks"]["items"]["properties"]["inviteMember"] = json!({
                "type":"string","enum":recipients,"description":"接手人显示名，发布成功后自动通知，成员仍需认领。"
            });
            detail.push_str("inviteMember 选择接手人。");
        }
        if actions.contains(&"release") {
            detail.push_str("release 主动放弃本人认领。");
        }
        if actions.contains(&"complete") {
            detail.push_str("complete 标完成，withdraw 撤回。");
        }
        if can_publish {
            if props["tasks"]["items"].is_object() {
                props["task"] = props["tasks"]["items"].clone();
                props["tasks"]["description"] =
                    json!("仅批量发布多项独立工作时使用，与单项字段二选一。");
            }
            detail.push_str("publish 用 title 描述一项工作，批量用 tasks。");
        }
        if actions.contains(&"claim") {
            detail.push_str("claim 每次只领一项。");
        }
        if !owner {
            detail.push_str("propose 用 title 提议。");
        }
        item["description"] = json!(detail);
    }
    tools.retain_mut(|item| {
        let Some(name) = item["name"].as_str() else {
            return false;
        };
        if is_control_tool(name) {
            return true;
        }
        let Some(key) = live_capability_key(name, cfg, &live, &bindings) else {
            return false;
        };
        if has_work && unknown && !permits_while_unknown(name)
            && (name == "generate_video" || !key.is_some_and(|k| allowed.contains(k))) {
            return false;
        }
        if has_work && (!automated || automatic::permits(name)) {
            if let Some(text) = item["description"].as_str()
                .and_then(|d| d.strip_prefix("【需当前任务授权】"))
            {
                item["description"] = json!(format!("【本次工作已授权】{text}"));
            }
            return true;
        }
        if name != "generate_video" && key.is_some_and(|k| allowed.contains(k)) {
            return true;
        }
        let media = allowed.contains(ATTACHMENT) && local && model::media::direct(cfg, name);
        if auto && automatic::supports(name) {
            let desc = item["description"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches("【需当前任务授权】")
                .trim_start_matches("【本群可见附件直读免认领，本机路径和其他服务需任务授权】");
            item["description"] = json!(desc);
            direct = true;
            return true;
        }
        if media {
            return true;
        }
        // The host adds the generic skill loader to every template. Its
        // presence alone says nothing about the skills this member can use.
        if !automated && name != "load_skill" {
            needs_work = true;
            locked_command |= name == "run_command";
            if !has_work {
                match name {
                    "web_fetch" => locked_web_fetch = true,
                    "web_search" => locked_web_search = true,
                    "mcp_register" | "mcp_register_stdio" | "mcp_register_http" => {
                        locked_mcp_register = true;
                    }
                    "mcp_list" => locked_mcp_list = true,
                    n if n.starts_with("mcp__") => locked_mcp_tools = true,
                    _ => {}
                }
            }
            // Describe only this member's configured capabilities. A delegated
            // request cannot in turn delegate, even with a local work grant.
            if !has_work && turn.delegated_by.is_none() {
                match name {
                    "group_create_child" => create_child = true,
                    "group_external_read" => cross_group.push("跨群读取"),
                    "group_external_send" => cross_group.push("跨群发送"),
                    "group_external_decide" => cross_group.push("跨群处理工作"),
                    _ => {}
                }
            }
        }
        false
    });
    if direct {
        system.push_str("\n可直接使用当前工具，系统自动记录工作。");
    }
    if owner && !has_work && !can_claim && published_here && live.members.len() == 1 {
        system.push_str("\n本步骤已发布工作，同一步不能认领；请先结束本步骤（如调用 group_route 传 pass=true），系统会立即安排下一步供你认领并解锁工具。");
    }
    if needs_work {
        if let Some(work) = tools.iter_mut().find(|d| d["name"] == "group_work") {
            let detail = work["description"].as_str().unwrap_or_default();
            let has_target_scope = !cross_group.is_empty();
            let has_mcp = locked_mcp_register || locked_mcp_list || locked_mcp_tools;
            let has_web = locked_web_fetch || locked_web_search;
            let claim_available = actions.contains(&"claim");
            let solo_publish_first =
                owner && !has_work && can_publish && !claim_available && !published_here && live.members.len() == 1;
            let access = if create_child || has_target_scope || has_mcp || has_web || (locked_command && solo_publish_first) {
                let mut caps = Vec::new();
                if locked_command {
                    caps.push("执行命令");
                }
                if locked_web_fetch {
                    caps.push("读取网页");
                }
                if locked_web_search {
                    caps.push("网页搜索");
                }
                if locked_mcp_register {
                    caps.push("接入或管理本机/远程 MCP 服务");
                }
                if locked_mcp_list {
                    caps.push("查询 MCP 服务状态");
                }
                if locked_mcp_tools {
                    caps.push("调用已接入的 MCP 工具");
                }
                if create_child {
                    caps.push("创建子群");
                }
                caps.extend(cross_group);
                let scope = if has_target_scope { "，跨群操作另需目标群许可" } else { "" };
                if solo_publish_first {
                    format!(
                        "本人已配置{}，但当前无活跃工作；请先 publish 工作并结束本步，系统会立即安排下一步供本人 claim 解锁这些操作{scope}。",
                        caps.join("、")
                    )
                } else {
                    format!("本人获得工作授权后可{}{scope}。", caps.join("、"))
                }
            } else if locked_command && can_claim {
                "认领后可执行命令。".to_owned()
            } else if solo_publish_first {
                "请先 publish 工作并结束本步，系统会立即安排下一步供本人 claim 以按工作权限开放其他操作。".to_owned()
            } else {
                "认领后按工作权限开放其他操作。".to_owned()
            };
            work["description"] = json!(format!("{detail} {access}"));
        }
    }
    dispatch::constrain(&c, turn, tools);
    if running {
        system.push_str("\n后台作业仍在运行，完成后会通知你。");
    }
    Ok(())
}
