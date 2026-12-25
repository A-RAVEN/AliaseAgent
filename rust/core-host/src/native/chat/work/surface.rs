//! Build a capability view for one request, without changing the template.
use super::*;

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
    let scope = turn.lease["requestId"].as_str();
    let current = active(&c, turn, &member)?;
    turn.work_execution = current.as_ref().map(|v| v.1.clone());
    let has_work = current.is_some();
    let owner = owner(&c, sid)?.as_deref() == Some(&member);
    let busy: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM group_work WHERE sid=? AND runner=? AND state IN ('active','stopping'))",
        params![sid,member], |r|r.get(0))?;
    let auto = !has_work && owner && !busy && automatic::eligible(&c, turn)?;
    turn.auto_ticket = auto.then(new_id);
    let key = json!([turn.task(), turn.lease["stepId"]]).to_string();
    let did = |action: &str| -> Result<bool, RpcError> {
        Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_events WHERE sid=? AND actor=? AND turn_key=? AND action=?)",
        params![sid,member,key,action],|r|r.get(0))?)
    };
    let automated = has_work && automatic::current(&c, turn)?.is_some();
    let review = if automated {
        automatic::needs_review(&c, turn.work_execution.as_ref().unwrap())?
    } else {
        false
    };
    let can_publish = owner && !automated && !did("claim")?;
    {
        let mut dispatch=turn.dispatch.lock().unwrap();
        dispatch.publish_disabled=!can_publish;
        dispatch.automated=automated;
        dispatch.active=turn.work_execution.clone();
    }
    let can_claim = !busy && (!owner || !did("publish")?);
    let mut actions = vec!["list"];
    if can_publish {
        actions.push("publish");
    }
    if !owner {
        actions.push("propose");
    }
    let mut states = BTreeSet::new();
    let mut stmt = c.prepare("SELECT state,runner,id FROM group_work WHERE sid=? AND (request_id=? OR request_id IS NULL)
      AND coalesce(published_seq,0)>coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=? AND id=?),-1)")?;
    let mut rows = stmt.query(params![sid, scope, sid, member])?;
    let mut running = false;
    while let Some(row) = rows.next()? {
        let state = row.get::<_, String>(0)?;
        let mine = row.get::<_, Option<String>>(1)?.as_deref() == Some(&member);
        if state == "active" && mine {
            if let Some((_, exec)) = &current {
                running = c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM work_audit WHERE execution=? AND decision='started')",
                    [exec], |r|r.get(0))?;
            }
            if !running && (!automated || review) {
                actions.push("submit");
            }
        }
        if owner || mine || state == "open" {
            states.insert(state);
        }
    }
    if can_claim && states.contains("open") {
        actions.push("claim");
    }
    if owner {
        if states.contains("proposed") {
            actions.extend(["approve", "reject"]);
        }
        if states.contains("submitted") {
            actions.push("confirm");
        }
        if ["done", "failed", "cancelled", "submitted"]
            .iter()
            .any(|k| states.contains(*k))
        {
            actions.push("reopen");
        }
        if ["proposed", "open", "failed", "submitted"]
            .iter()
            .any(|k| states.contains(*k))
        {
            actions.push("delete");
        }
    }
    if ["active", "open", "submitted"]
        .iter()
        .any(|k| states.contains(*k))
        && (owner || has_work)
    {
        actions.extend(["fail", "cancel"]);
    }
    let allowed = policy(&c, sid)?;
    let local = model::media::local_turn(turn, &c)?;
    let mut needs_work = false;
    let mut direct = false;
    let tools = defs
        .as_array_mut()
        .ok_or_else(|| invalid("invalid_tool_catalog"))?;
    let recipients = if can_publish { dispatch::candidates(turn,cfg,&live) } else { vec![] };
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
                "title" => !owner,
                "reason" => actions.contains(&"fail") || actions.contains(&"reopen"),
                "message" | "audience" | "attention" => {
                    actions.contains(&"claim") || actions.contains(&"submit")
                }
                "id" => actions
                    .iter()
                    .any(|a| !matches!(*a, "list" | "publish" | "propose")),
                _ => true,
            });
        }
        let mut detail = String::from("单独调用，按 id 操作。");
        if !recipients.is_empty() && actions.contains(&"reopen"){
            props["inviteMember"]=json!({"type":"string","enum":recipients,"description":"退回时改派的接手人"});
        }
        if !recipients.is_empty() {
            props["tasks"]["items"]["properties"]["inviteMember"] = json!({
                "type":"string","enum":recipients,"description":"接手人显示名，发布成功后自动通知，成员仍需认领。"
            });
            detail.push_str("inviteMember 选择接手人。");
        }
        if actions.contains(&"submit") {
            detail.push_str("submit 提交工作，message 可直接交付成果。无法完成用 fail 和 reason。");
        }
        if actions.contains(&"confirm"){
            detail.push_str("confirm 验收，reopen 退回。");
        }
        if can_publish {
            if props["tasks"]["items"].is_object() {
                props["task"]=props["tasks"]["items"].clone();
                props["tasks"]["description"]=json!("仅批量发布多项独立工作时使用，与单项字段二选一。");
            }
            detail.push_str("publish 一项用 task，含 title 和 acceptance。可用 requiredResults 核对多个操作。多项才用 tasks。");
        }
        if actions.contains(&"claim"){
            detail.push_str("claim 每次只领一项。");
        }
        if !owner {
            detail.push_str("propose 用 title 提议。");
        }
        item["description"] = json!(detail);
    }
    let awaiting_decision = review_pending(&c, turn)?;
    tools.retain_mut(|item| {
        let Some(name) = item["name"].as_str() else {
            return false;
        };
        // control() cannot release a member with unfinished explicit work.
        // Keep speech, failure and job waits available, and restore the control
        // immediately after the active grant ends.
        if (awaiting_decision || (has_work && !automated && !running && turn.speech.is_some()))
            && matches!(name,"group_react"|"group_route"){
            return false;
        }
        if matches!(
            name,
            "group_work"
                | "group_read"
                | "group_send"
                | "group_route"
                | "group_react"
                | "read_tool_result"
                | "claim_work"
        ) {
            return true;
        }
        let key = if name.starts_with("mcp__") {
            let binding = cfg.template["_mcpSources"][name][0].as_str();
            if binding.is_none() || binding != bindings.get(name).map(String::as_str) {
                return false;
            }
            binding
        } else {
            let name=crate::native::mcp::capability(name);
            if live.template_name != cfg.template_name || !live.names.iter().any(|n| n == name) {
                return false;
            }
            Some(name)
        };
        if (has_work && (!automated || automatic::permits(name)))
            || (name != "generate_video" && key.is_some_and(|k| allowed.contains(k)))
        {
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
        }
        false
    });
    if review {
        system.push_str("\n文件变更需核对后提交并验收。");
    } else if automated {
        system.push_str("\n本次工作由系统记录，完成后直接答复。");
    }
    if direct {
        system.push_str("\n可直接使用当前工具，系统自动记录工作。");
    }
    if needs_work {
        if let Some(work) = tools.iter_mut().find(|d| d["name"] == "group_work") {
            let detail = work["description"].as_str().unwrap_or_default();
            work["description"] = json!(format!("{detail} 认领后按工作权限开放其他操作。"));
        }
    }
    dispatch::constrain(&c,turn,tools);
    if running {
        system.push_str("\n后台作业仍在运行，完成后会通知你。");
    }
    Ok(())
}
