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
    sources: &std::collections::BTreeMap<String, (String, String)>,
) -> Option<Option<&'a str>> {
    if name.starts_with("mcp__") {
        let (binding, generation) = sources.get(name)?;
        let source = &cfg.template["_mcpSources"][name];
        let key = source[0].as_str()?;
        if key != binding || source[1].as_str()? != generation {
            return None;
        }
        Some(Some(key))
    } else {
        let cap = crate::native::mcp::capability(name);
        if live.template_name != cfg.template_name || !live.names.iter().any(|n| n == cap) {
            return None;
        }
        Some(Some(cap))
    }
}

pub(in crate::native::chat) fn has_template_tool(
    turn: &Turn,
    cfg: &model::Config,
    name: &str,
) -> bool {
    if is_control_tool(name) {
        return false;
    }
    let Some(member) = turn.member() else {
        return false;
    };
    let Ok(live) = model::Config::load(&turn.core, &turn.sid, Some(member)) else {
        return false;
    };
    let sources = crate::native::mcp::live_sources();
    live_capability_key(name, cfg, &live, &sources).is_some()
}

/// External clients may cache their first tools/list for the entire turn.
/// Append discoverable tools only after surface() has resolved the live grant.
pub(in crate::native::chat) fn append_deferred_external_tools(
    turn: &Turn,
    cfg: &model::Config,
    catalog: &[Value],
    defs: &mut Value,
) -> Result<(), RpcError> {
    let Some(member) = turn.member() else { return Ok(()) };
    if dispatch::pending(turn) || dispatch::stopped(turn) {
        return Ok(());
    }
    if let Some(execution) = turn.work_execution.as_deref() {
        let automated = turn.dispatch.lock().unwrap().automated;
        let c = db(&turn.core)?;
        if outcome_unknown(&c, Some(execution))? || !automated {
            return Ok(());
        }
    }

    let live = model::Config::load(&turn.core, &turn.sid, Some(member))?;
    let sources = crate::native::mcp::live_sources();
    let tools = defs.as_array_mut().ok_or_else(|| invalid("invalid_tool_catalog"))?;
    const CLAIM: &str = "【需先通过 group_work(claim) 认领工单授权】";
    for item in catalog {
        let Some(name) = item["name"].as_str() else { continue };
        if is_control_tool(name)
            || tools.iter().any(|tool| tool["name"] == name)
            || live_capability_key(name, cfg, &live, &sources).is_none()
        {
            continue;
        }
        let mut description = item["description"].as_str().unwrap_or_default();
        while let Some(rest) = [
            CLAIM, "【需当前任务授权】", "【免认领】",
            "【本群可见附件直读免认领，本机路径和其他服务需任务授权】",
        ].iter().find_map(|prefix| description.strip_prefix(*prefix)) {
            description = rest;
        }
        let mut tool = item.clone();
        tool["description"] = json!(format!("{CLAIM}{description}"));
        tools.push(tool);
    }
    Ok(())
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
    let sources = crate::native::mcp::live_sources();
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
        let Some(key) = live_capability_key(name, &cfg, &cfg, &sources) else {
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
    _system: &mut String,
    defs: &mut Value,
) -> Result<(), RpcError> {
    let Some(member) = turn.member().map(str::to_owned) else {
        return Ok(());
    };
    let live = model::Config::load(&turn.core, &turn.sid, Some(&member))?;
    let sources = crate::native::mcp::live_sources();
    let c = db(&turn.core)?;
    let sid = &turn.sid;
    let current = active(&c, turn, &member)?;
    turn.work_execution = current.as_ref().map(|v| v.1.clone());
    let has_work = current.is_some();
    let owner = owner(&c, sid)?.as_deref() == Some(&member);
    let busy = grants::blocked(&c, sid, &member)?;
    let auto = !has_work && owner && !busy && automatic::eligible(&c, turn)?;
    turn.auto_ticket = auto.then(new_id);
    let automated = has_work && automatic::current(&c, turn)?.is_some();
    let can_publish = owner && !automated;
    {
        let mut dispatch = turn.dispatch.lock().unwrap();
        dispatch.publish_disabled = !can_publish;
        dispatch.automated = automated;
        dispatch.active = turn.work_execution.clone();
    }
    // Keep control-tool schemas strictly static per member role so peer work
    // transitions or per-step progress never mutate `tools` and bust KV cache.
    // `work::manage` and `handoff` enforce all runtime state-machine rules.
    let actions: Vec<&'static str> = if owner {
        vec![
            "list", "publish", "claim", "release", "approve", "reject", "complete", "withdraw",
        ]
    } else {
        vec!["list", "propose", "claim", "release"]
    };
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
    let tools = defs
        .as_array_mut()
        .ok_or_else(|| invalid("invalid_tool_catalog"))?;
    let recipients = if owner && !automated {
        dispatch::candidates(turn, cfg, &live)
    } else {
        vec![]
    };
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
                "tasks" => owner,
                "title" => true,
                "message" | "audience" | "attention" => true,
                "id" => true,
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
        detail.push_str("release 主动放弃本人认领。");
        if owner {
            detail.push_str("complete/withdraw 仅群主可操作。执行成员在普通轮直接回复，在反应轮用 group_react 汇报结果，由群主核实后用 complete 结单或 withdraw 撤回。");
            if props["tasks"]["items"].is_object() {
                props["task"] = props["tasks"]["items"].clone();
                props["tasks"]["description"] =
                    json!("仅批量发布多项独立工作时使用，与单项字段二选一。");
            }
            detail.push_str("publish 用 title 描述一项工作，批量用 tasks。");
        }
        detail.push_str("claim 每次只领一项。");
        if !owner {
            detail.push_str("propose 用 title 提议。complete/withdraw 仅群主可操作，完成任务后，普通轮直接回复，反应轮用 group_react 汇报结果，由群主核实结单。");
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
        let Some(key) = live_capability_key(name, cfg, &live, &sources) else {
            return false;
        };
        if has_work && unknown && !permits_while_unknown(name)
            && (name == "generate_video" || !key.is_some_and(|k| allowed.contains(k))) {
            return false;
        }
        // Solo-owner automatic direct work: keep Step 1 (`auto`) and Step 2
        // (`has_work && automated`) tool descriptions identical so KV cache
        // survives the automatic work creation transition.
        if (automated || auto) && automatic::supports(name) && (!automated || automatic::permits(name)) {
            let desc = item["description"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches("【需当前任务授权】")
                .trim_start_matches("【本群可见附件直读免认领，本机路径和其他服务需任务授权】");
            item["description"] = json!(desc);
            return true;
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
        if media {
            return true;
        }
        // The host adds the generic skill loader to every template. Its
        // presence alone says nothing about the skills this member can use.
        // Keep Step 1 (`auto`) and Step 2 (`automated`) disclosure identical so
        // non-auto capabilities (MCP, child/cross-group) never flip `group_work`.
        let formal_work = has_work && !automated;
        if name != "load_skill" {
            needs_work = true;
            locked_command |= name == "run_command";
            if !formal_work {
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
            if !formal_work && turn.delegated_by.is_none() {
                match name {
                    "group_create_child" => create_child = true,
                    "group_external_read" => cross_group.push("跨群读取"),
                    "group_external_send" => cross_group.push("跨群发送"),
                    "group_external_decide" => cross_group.push("跨群处理工作"),
                    "group_workspace_status" => cross_group.push("查询隔离工作区状态"),
                    "group_workspace_merge" => cross_group.push("合并隔离分支"),
                    "group_workspace_reclaim" => cross_group.push("回收隔离工作区"),
                    _ => {}
                }
            }
        }
        false
    });
    if needs_work {
        if let Some(work) = tools.iter_mut().find(|d| d["name"] == "group_work") {
            let detail = work["description"].as_str().unwrap_or_default();
            let has_target_scope = !cross_group.is_empty();
            let has_mcp = locked_mcp_register || locked_mcp_list || locked_mcp_tools;
            let has_web = locked_web_fetch || locked_web_search;
            let solo_owner = owner && !(has_work && !automated) && live.members.len() == 1;
            let access = if create_child || has_target_scope || has_mcp || has_web || (locked_command && solo_owner) {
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
                if solo_owner {
                    format!(
                        "本人已配置{}，但当前无活跃工作；请先 publish 工作并结束本步，系统会立即安排下一步供本人 claim 解锁这些操作{scope}。",
                        caps.join("、")
                    )
                } else {
                    format!("本人获得工作授权后可{}{scope}。", caps.join("、"))
                }
            } else if locked_command {
                "认领后可执行命令。".to_owned()
            } else if solo_owner {
                "请先 publish 工作并结束本步，系统会立即安排下一步供本人 claim 以按工作权限开放其他操作。".to_owned()
            } else {
                "认领后按工作权限开放其他操作。".to_owned()
            };
            work["description"] = json!(format!("{detail} {access}"));
        }
    }
    dispatch::constrain(&c, turn, tools);
    Ok(())
}

/// Consistent refusal when a member holds active work but this step has no
/// execution grant. Owners must renew through `group_route` with `members: []`
/// because the route schema excludes their own display name; ordinary members
/// keep the existing hand-off prompting text.
pub(in crate::native::chat) fn held_ungranted_hint(turn: &Turn, wid: &str) -> String {
    if turn.mode() == "owner" {
        format!(
            "你作为群主持有进行中工作 {wid}，但本轮尚未续签执行授权（当前仅开放只读/基础工具），本次操作未执行。请直接调用 group_route，members 传空数组 [] 并传入 continueWork: \"{wid}\"（或 continueWorks: [\"{wid}\"]，勿与其他成员混传）续签授权后再调用该工具（勿原地重复重试），或按需先 release 原工作。"
        )
    } else {
        format!(
            "你名下有进行中工作 {wid}，但本轮未获得执行授权（当前仅开放只读工具），本次操作未执行。请用 group_react 说明进展并请群主用 continueWork/continueWorks 续签授权，或按需先 release 原工作。"
        )
    }
}

/// Optional trailing user/tool notice for dynamic per-step conditions that
/// previously mutated `system` (solo-owner post-publish handoff, background
/// running job notice). Never appended to `system`.
pub(in crate::native::chat) fn step_notices(turn: &Turn) -> Result<Vec<String>, RpcError> {
    let Some(member) = turn.member() else {
        return Ok(vec![]);
    };
    let held = if turn.mode() == "owner" {
        held_active_id(turn)?
    } else {
        None
    };
    let c = db(&turn.core)?;
    let sid = &turn.sid;
    let current = active(&c, turn, member)?;
    let is_owner = owner(&c, sid)?.as_deref() == Some(member);
    let mut notes = Vec::new();
    if let Some((_, exec)) = &current {
        let running: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='started')",
            [exec],
            |r| r.get(0),
        )?;
        if running {
            notes.push("后台作业仍在运行，完成后会通知你。".to_owned());
        }
    } else if is_owner {
        let step = turn.lease["stepId"].as_str().unwrap_or(&turn.run_id);
        let key = json!([turn.task(), step]).to_string();
        let published_here: bool = c.query_row(
            "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action='publish')",
            params![sid, member, key],
            |r| r.get(0),
        )?;
        if published_here {
            let member_count: i64 = c.query_row(
                "SELECT count(*) FROM group_members WHERE group_session_id=? AND removed_at IS NULL",
                [sid],
                |r| r.get(0),
            )?;
            if member_count == 1 {
                notes.push("本步骤已发布工作，同一步不能认领；请先结束本步骤（如调用 group_route 传 pass=true），系统会立即安排下一步供你认领并解锁工具。".to_owned());
            } else if turn.mode() == "owner" {
                // Match the scheduler's current opening, including busy or removed invitees.
                drop(c);
                let offers = handoff::offers(turn)?;
                let c = db(&turn.core)?;
                let mut unassigned = false;
                let mut routed = false;
                for offer in offers.iter().filter(|o| o["publishedHere"] == true) {
                    if let Some(id) = offer["invited"].as_str() {
                        routed |= id != member && offer["unavailable"][id].is_null();
                    } else if offer["previous"].is_null() && offer["unavailable"][member].is_null() {
                        unassigned |= c.query_row(
                            "SELECT EXISTS(SELECT 1 FROM group_work w JOIN messages m
                             ON m.session_id=w.sid AND m.seq=w.published_seq
                             WHERE w.sid=? AND w.id=? AND w.state='open' AND m.visibility='work-event'
                             AND m.author=? AND json_extract(m.content,'$.action')='publish'
                             AND json_extract(m.content,'$.stepId')=? AND json_extract(m.content,'$.invited') IS NULL)",
                            params![sid, offer["id"].as_str(), member, step], |r| r.get::<_,bool>(0),
                        )?;
                    }
                }
                if unassigned && !routed {
                    notes.push("本步骤已发布未指派他人的开放工作，同一步不能认领；若要派给其他成员请在 group_route 选择对应成员，若要亲自认领执行请不选其他成员结束本步骤（在剩余轮次预算内系统会安排下一步供认领）。".to_owned());
                }
            }
        }
    }
    if current.is_none() && is_owner && let Some(wid) = held {
        notes.push(format!(
            "你名下有进行中工作 {wid}，本轮尚未续签执行授权；若需调用跨群、工作区或其他受限工具，请先调用 group_route，members 传空数组 [] 并传入 continueWork: \"{wid}\"（或 continueWorks: [\"{wid}\"]，勿与其他成员混传）续签授权。"
        ));
    }
    Ok(notes)
}
