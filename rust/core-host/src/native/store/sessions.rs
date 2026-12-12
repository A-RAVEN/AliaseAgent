use super::super::{chat, tools::contexts};
use super::*;

pub(super) async fn delete(core: &Core, method: &str, p: &Value) -> RpcResult {
    let group = method == "group.delete";
    let id = text(p, if group { "groupId" } else { "sessionId" })?;
    {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let session = get(&db, id)?;
        if group && session["kind"] != "group" {
            return Err(invalid(format!("group_not_found: {id} 不是组会话")));
        }
    }
    // Admission stays closed until every in-flight writer has finished and
    // the delete has committed. Failure leaves the row and its slot intact.
    let _drained = chat::drain(core, id).await?;
    // SQLite also cascades the deletion to delegated sessions. They have
    // their own sidecar contexts, including after their chat slot is gone.
    let descendants = {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        get(&db, id)?;
        let mut query = db.prepare(
            "WITH RECURSIVE subtree(id) AS (
            SELECT ?1 UNION SELECT s.id FROM sessions s JOIN subtree t ON s.parent_session_id=t.id
        ) SELECT id FROM subtree WHERE id<>?1 ORDER BY id",
        )?;
        query
            .query_map([id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut children = Vec::new();
    for child in &descendants {
        children.push(chat::drain(core, child).await?);
    }
    for child in &descendants {
        contexts::dispose(core, child, None).await?;
    }
    contexts::dispose(core, id, None).await?;
    let result = handle(core, method, p)?;
    for child in &descendants {
        chat::forget(child);
    }
    chat::forget(id);
    Ok(result)
}

pub(super) async fn edit_member(core: &Core, method: &str, p: &Value) -> RpcResult {
    let id = text(p, "groupId")?;
    let member = text(p, "memberId")?;
    // Reject stale revisions and invalid edits without touching live resources.
    // Validate again inside the final transaction after the asynchronous drain.
    let cfg = if method == "group.member.update" {
        load_config(core)?
    } else {
        Value::Null
    };
    let _idle = {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let group = get(&db, id)?;
        if group["kind"] != "group" {
            return Err(invalid(format!("group_not_found: {id} 不是组会话")));
        }
        if core.is_busy(id) {
            return Err(invalid(format!("busy: {id} 正在运行，未改动")));
        }
        let idle = chat::idle(id)?;
        members::prepare(&db, &cfg, &group, method, p)?;
        idle
    };
    contexts::dispose(core, id, Some(member)).await?;
    handle(core, method, p)
}

pub(super) fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    let cfg = match method {
        "session.create"
        | "session.switchTemplate"
        | "session.imageCapability"
        | "group.list"
        | "group.view"
        | "group.member.add"
        | "group.member.update" => load_config(core)?,
        _ => Value::Null,
    };
    let mut db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    match method {
        "session.list" | "group.list" => return list(core, &db, &cfg, method == "group.list"),
        "session.create" | "group.create" => {
            return create(core, &mut db, &cfg, p, method == "group.create");
        }
        _ => {}
    }
    let group_method = method.starts_with("group.");
    let id = text(p, if group_method { "groupId" } else { "sessionId" })?;
    let session = get(&db, id)?;
    let group = session["kind"] == "group";
    if group_method && !group {
        return Err(invalid(format!("group_not_found: {id} 不是组会话")));
    }
    let busy = || {
        if core.is_busy(id) {
            Err(invalid(format!("busy: {id} 正在运行，未改动")))
        } else {
            Ok(())
        }
    };
    match method {
        "message.query" => {
            let mut page = messages::query(&db, p, id, group)?;
            drop(db);
            if group {
                legacy_images::restore(core, id, session["workspace"].as_str(), &mut page)?;
            }
            Ok(page)
        }
        "tool.detail" => messages::detail(&db, p, id, group),
        "session.delete" | "group.delete" => {
            busy()?;
            if db.execute("DELETE FROM sessions WHERE id=?", [id])? != 1 {
                return Err(invalid("删除会话失败"));
            }
            event(core, id, "session.list.changed", json!({"deleted":true}));
            Ok(if group_method {
                json!({"groupId":id,"deleted":true})
            } else {
                json!({"sessionId":id,"deleted":true})
            })
        }
        "session.rename" => {
            let title = text(p, "title")?.trim();
            db.execute(
                "UPDATE sessions SET title=?,updated_at=? WHERE id=?",
                params![title, now_ms(), id],
            )?;
            let result = get(&db, id)?;
            event(core, id, "session.title", json!({"title":result["title"]}));
            Ok(json!({"session":result}))
        }
        "session.setWorkspace" | "group.setWorkspace" => {
            if group != group_method {
                return Err(invalid("组的工作路径请用 group.setWorkspace"));
            }
            let path =
                workspace(text(p, "workspace")?)?.ok_or_else(|| invalid("工作路径不能为空"))?;
            busy()?;
            if db.execute(
                "UPDATE sessions SET workspace=? WHERE id=?",
                params![path, id],
            )? != 1
            {
                return Err(invalid("未更新到唯一工作路径"));
            }
            let row = get(&db, id)?;
            if group {
                settings_event(core, id);
                Ok(json!({"group":row}))
            } else {
                Ok(json!({"session":row}))
            }
        }
        "session.switchTemplate" => {
            if group {
                return Err(invalid("组会话请修改成员模板"));
            }
            let name = text(p, "templateName")?;
            let t = template(&cfg, name)?;
            busy()?;
            if let Some(path) = session["workspace"].as_str() {
                workspace(path)?;
            }
            templates::effective(&cfg, t, &session["overrides"])?;
            let retained = has_snapshot(&db, id, "")?;
            let clear = templates::external(&cfg, t)
                || templates::external(&cfg, &cfg["agent_types"][field(&session, "agentType")]);
            db.execute("UPDATE sessions SET agent_type=?1,updated_at=?2,external_thread_id=CASE WHEN ?3 THEN NULL ELSE external_thread_id END,
            external_last_seq=CASE WHEN ?3 THEN NULL ELSE external_last_seq END WHERE id=?4",params![name,now_ms(),clear,id])?;
            let mut out = json!({"sessionId":id,"agentType":name,"templateName":name});
            if retained {
                out["promptSnapshotRetained"] = json!(true);
            }
            event(core, id, "session.list.changed", json!({}));
            Ok(out)
        }
        "session.imageCapability" => {
            if group {
                return Err(invalid("单聊会话不存在"));
            }
            let name = field(&session, "agentType");
            let t = template(&cfg, name)?;
            templates::effective(&cfg, t, &session["overrides"])?;
            let yes = !templates::external(&cfg, t)
                && t["input_modalities"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|v| v == "image"));
            Ok(json!({"templateName":name,"imagesSupported":yes}))
        }
        "group.update" => update_group(core, &mut db, id, &session, p),
        "group.view" => {
            let member = text(p, "memberId")?;
            let m = members::get(&db, &cfg, id, member)?;
            let mut out = json!({"groupId":id,"memberId":member,"snapshot":null});
            if templates::external(&cfg, &cfg["agent_types"][field(&m, "template")]) {
                out["external"] = json!(true);
                out["note"] = json!(
                    "上下文由 Codex 原生 thread 管理：本视图不显示占用环；thread 丢失后更早的 native 历史不可恢复。"
                );
            } else if let Some(mut v) = chat::snapshot(id, Some(member)) {
                if p["compact"] == true {
                    messages::compact_snapshot(&mut v, id, Some(member));
                }
                out["snapshot"] = v;
            }
            Ok(out)
        }
        "group.member.add" | "group.member.update" | "group.member.remove" => {
            if method != "group.member.add" {
                busy()?;
            }
            let result = members::modify(&mut db, &cfg, &session, method, p)?;
            settings_event(core, id);
            Ok(result)
        }
        _ => Err(invalid("未知会话方法")),
    }
}

fn settings_event(core: &Core, id: &str) {
    event(core, id, "group.settings.changed", json!({}));
}

pub(super) fn template<'a>(cfg: &'a Value, name: &str) -> Result<&'a Value, RpcError> {
    cfg["agent_types"]
        .get(name)
        .filter(|v| v.is_object())
        .ok_or_else(|| invalid(format!("template_not_found: Agent 模板 \"{name}\" 不存在")))
}

pub(super) fn workspace(raw: &str) -> Result<Option<String>, RpcError> {
    let raw = raw.trim();
    let s = raw
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(raw)
        .trim();
    if s.is_empty() {
        return Ok(None);
    }
    let path = Path::new(s);
    if !path.is_absolute() {
        return Err(invalid(format!("工作路径不是绝对路径：{s}")));
    }
    if !path.is_dir() {
        return Err(invalid(format!("工作路径不存在或不是目录：{s}")));
    }
    let mut clean = std::path::PathBuf::new();
    for part in path.components() {
        if part == std::path::Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    Ok(Some(clean.to_string_lossy().into_owned()))
}

fn row(r: &Row<'_>) -> rusqlite::Result<Value> {
    let s = |k: &str| r.get::<_, Option<String>>(k);
    let n = |k: &str| r.get::<_, Option<i64>>(k);
    Ok(json!({
        "id":s("id")?, "title":s("title")?, "agentType":s("agent_type")?,
        "parentSessionId":s("parent_session_id")?, "kind":s("kind")?,
        "createdAt":n("created_at")?, "updatedAt":n("updated_at")?,
        "reactionsEnabled":r.get::<_,bool>("reactions_enabled")?,
        "parallelEnabled":r.get::<_,bool>("parallel_enabled")?,
        "maxRounds":n("max_reaction_rounds")?, "workspace":s("workspace")?,
        "ownerMemberId":s("owner_member_id")?,
        "overrides":s("overrides_json")?.and_then(|s|serde_json::from_str::<Value>(&s).ok()),
    }))
}

fn get(db: &Connection, id: &str) -> RpcResult {
    db.query_row("SELECT * FROM sessions WHERE id=?", [id], row)
        .optional()?
        .ok_or_else(|| invalid(format!("会话 \"{id}\" 不存在")))
}

fn list(core: &Core, db: &Connection, cfg: &Value, groups: bool) -> RpcResult {
    let mut q=db.prepare("SELECT * FROM sessions WHERE parent_session_id IS NULL AND (?=0 OR kind='group') ORDER BY updated_at DESC")?;
    let mut items = q
        .query_map([groups], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !groups {
        return Ok(json!({"sessions":items}));
    }
    for g in &mut items {
        let id = field(g, "id").to_owned();
        let runs = chat::running(&id);
        g["commonNotes"] = json!(notes(db, &id)?);
        g["members"] = members::list(db, cfg, &id)?;
        g["busy"] = json!(core.is_busy(&id));
        g["runningMemberId"] = json!(runs.first());
        g["runningMemberIds"] = json!(runs);
    }
    Ok(json!({"groups":items}))
}

pub(super) fn notes(db: &Connection, id: &str) -> Result<Option<String>, RpcError> {
    Ok(db
        .query_row(
            "SELECT body FROM prompt_common_notes WHERE session_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

fn save_notes(db: &Connection, id: &str, body: &str) -> Result<(), RpcError> {
    if body.trim().is_empty() {
        db.execute("DELETE FROM prompt_common_notes WHERE session_id=?", [id])?;
    } else {
        db.execute(
            "INSERT OR REPLACE INTO prompt_common_notes(session_id,body) VALUES(?,?)",
            [id, body],
        )?;
    }
    Ok(())
}

pub(super) fn has_snapshot(db: &Connection, id: &str, recipient: &str) -> Result<bool, RpcError> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM prompt_snapshots WHERE session_id=? AND recipient_key=?)",
        [id, recipient],
        |r| r.get(0),
    )?)
}

fn rounds(value: &Value) -> Result<Option<i64>, RpcError> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_i64()
        .filter(|n| (1..=50).contains(n))
        .map(Some)
        .ok_or_else(|| invalid("maxRounds 必须是 1..50 的整数或 null"))
}

fn create(core: &Core, db: &mut Connection, cfg: &Value, p: &Value, group: bool) -> RpcResult {
    let title = optional(p, "title")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if group { "新组" } else { "New Chat" });
    let path = workspace(optional(p, "workspace")?.unwrap_or(""))?;
    let common = optional(p, "commonNotes")?.filter(|s| !s.trim().is_empty());
    let id = new_id();
    let now = now_ms();
    let name = if group {
        "general"
    } else {
        optional(p, "agentType")?.unwrap_or("general")
    };
    let t = if !group && p["agentType"].is_string() {
        template(cfg, name)?
    } else {
        &cfg["agent_types"][name]
    };
    let overrides = if group {
        None
    } else {
        templates::overrides(&p["overrides"], t, templates::external(cfg, t))?
    };
    let (kind, reactions, parallel, max) = if group {
        (
            "group",
            boolean(p, "reactionsEnabled", true)?,
            boolean(p, "parallelEnabled", true)?,
            rounds(&p["maxRounds"])?,
        )
    } else {
        ("single", true, true, None)
    };
    let tx = db.transaction()?;
    tx.execute("INSERT INTO sessions(id,title,agent_type,kind,created_at,updated_at,workspace,reactions_enabled,max_reaction_rounds,parallel_enabled,overrides_json)
        VALUES(?1,?2,?3,?4,?5,?5,?6,?7,?8,?9,?10)",params![id,title,name,kind,now,path,reactions,max,parallel,overrides.as_ref().map(Value::to_string)])?;
    if let Some(body) = common {
        save_notes(&tx, &id, body)?;
    }
    if !group {
        prompts::bind(
            &tx,
            &id,
            None,
            p,
            t,
            overrides.as_ref().unwrap_or(&Value::Null),
        )?;
    }
    let mut row = get(&tx, &id)?;
    tx.commit()?;
    event(core, &id, "session.list.changed", json!({}));
    if group {
        row["commonNotes"] = json!(common);
        Ok(json!({"group":row}))
    } else {
        Ok(json!({"session":row}))
    }
}

fn update_group(
    core: &Core,
    db: &mut Connection,
    id: &str,
    current: &Value,
    p: &Value,
) -> RpcResult {
    let changes = [
        "ownerMemberId",
        "maxRounds",
        "parallelEnabled",
        "reactionsEnabled",
    ]
    .iter()
    .any(|k| p.get(*k).is_some());
    if !changes && p.get("commonNotes").is_none() {
        return Err(invalid("group.update 至少要给一个字段"));
    }
    if changes && core.is_busy(id) {
        return Err(invalid("busy: 组有成员正在运行"));
    }
    let flag = |key: &str| {
        p.get(key)
            .unwrap_or(&current[key])
            .as_bool()
            .ok_or_else(|| invalid(format!("{key} 必须是布尔值")))
    };
    let owner = if p.get("ownerMemberId").is_none() {
        current["ownerMemberId"].as_str()
    } else {
        optional(p, "ownerMemberId")?.map(str::trim)
    };
    let tx = db.transaction()?;
    if let Some(owner) = owner {
        let found:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE id=? AND group_session_id=? AND removed_at IS NULL)",[owner,id],|r|r.get(0))?;
        if !found {
            return Err(invalid(format!(
                "invalid_owner_member: 群主 {owner} 不属于该组或已被移除"
            )));
        }
    }
    if changes {
        let max = rounds(p.get("maxRounds").unwrap_or(&current["maxRounds"]))?;
        tx.execute("UPDATE sessions SET owner_member_id=?,max_reaction_rounds=?,parallel_enabled=?,reactions_enabled=? WHERE id=?",
            params![owner,max,flag("parallelEnabled")?,flag("reactionsEnabled")?,id])?;
    }
    if let Some(notes) = p.get("commonNotes") {
        save_notes(
            &tx,
            id,
            notes
                .as_str()
                .ok_or_else(|| invalid("commonNotes 必须是字符串"))?,
        )?;
    }
    let mut row = get(&tx, id)?;
    row["commonNotes"] = json!(notes(&tx, id)?);
    tx.commit()?;
    settings_event(core, id);
    Ok(json!({"group":row}))
}
