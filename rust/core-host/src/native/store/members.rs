use super::*;
use sha2::{Digest, Sha256};

fn describe(row: &Row<'_>, cfg: &Value) -> rusqlite::Result<Value> {
    let name: String = row.get("name")?;
    let template: String = row.get("template_name")?;
    let raw: Option<String> = row.get("overrides_json")?;
    let removed: Option<i64> = row.get("removed_at")?;
    let rev = format!(
        "{:x}",
        Sha256::digest(json!([name, template, raw, removed]).to_string().as_bytes())
    );
    let overrides = raw
        .as_deref()
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or(Value::Null);
    let t = &cfg["agent_types"][&template];
    let effective = if t.is_null() {
        Value::Null
    } else {
        templates::effective(cfg, t, &overrides).unwrap_or_else(
            |_| json!({"error":format!("模板 {template} 的 Provider 或窗口配置不可用")}),
        )
    };
    Ok(
        json!({"id":row.get::<_,String>("id")?,"name":name,"template":template,"overrides":overrides,
        "historyAfterSeq":row.get::<_,Option<i64>>("history_after_seq")?,"configRevision":rev,"removedAt":removed,"effective":effective}),
    )
}

pub(super) fn get(db: &Connection, cfg: &Value, id: &str, member: &str) -> RpcResult {
    db.query_row(
        "SELECT * FROM group_members WHERE group_session_id=? AND id=?",
        [id, member],
        |r| describe(r, cfg),
    )
    .optional()?
    .ok_or_else(|| invalid(format!("member_not_found: 组 {id} 里没有成员 {member}")))
}

pub(super) fn list(db: &Connection, cfg: &Value, id: &str) -> RpcResult {
    let mut q = db.prepare(
        "SELECT * FROM group_members WHERE group_session_id=? ORDER BY created_at ASC,rowid ASC",
    )?;
    Ok(Value::Array(
        q.query_map([id], |r| describe(r, cfg))?
            .collect::<rusqlite::Result<Vec<_>>>()?,
    ))
}

pub(super) struct Edit {
    name: String,
    template: String,
    overrides: Option<Value>,
    reset: bool,
    replace: bool,
}

pub(super) fn prepare(
    db: &Connection,
    cfg: &Value,
    group: &Value,
    method: &str,
    p: &Value,
) -> Result<Option<Edit>, RpcError> {
    let id = field(group, "id");
    cross::reject_direct_external(db, id)?;
    let add = method == "group.member.add";
    let member = if add { "" } else { text(p, "memberId")? };
    let old = if add {
        Value::Null
    } else {
        get(db, cfg, id, member)?
    };
    let owner: Option<String> = db.query_row(
        "SELECT owner_member_id FROM sessions WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    if owner.is_none() && !(add && !db.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=? AND removed_at IS NULL)",[id],|r|r.get::<_,bool>(0))?) {
        return Err(invalid("owner_required: 请先从现有成员中选择群主"));
    }
    if method == "group.member.remove" {
        if owner.as_deref() == Some(member) {
            return Err(invalid(
                "owner_required: 请先转让群主，最后一位成员不能移除",
            ));
        }
        cross::check_remove(db, id, member)?;
        return Ok(None);
    }
    if !old["removedAt"].is_null() {
        return Err(invalid("该成员已被移除"));
    }
    if !add && optional(p, "expectedRevision")?.is_some_and(|r| r != field(&old, "configRevision"))
    {
        return Err(invalid(
            "成员配置已在其他窗口更新。请关闭编辑面板并重新打开后再保存。",
        ));
    }
    if let Some(path) = group["workspace"].as_str() {
        sessions::workspace(path)?;
    }
    let name = optional(p, "name")?.unwrap_or(field(&old, "name")).trim();
    let template = optional(p, "templateName")?.unwrap_or(field(&old, "template"));
    if db.query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE target=? AND name=? AND revoked IS NULL)",[id,name],|r|r.get::<_,bool>(0))? {return Err(invalid("外部参与者已使用该名字"))}
    if name.is_empty() {
        return Err(invalid("成员名不能为空"));
    }
    if db.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=? AND name=? AND removed_at IS NULL AND id!=?)",params![id,name,member],|r|r.get::<_,bool>(0))?{
        return Err(invalid(format!("组 {id} 里已有未移除的成员 \"{name}\"，拒绝重名")));
    }
    let t = sessions::template(cfg, template)?;
    let external = templates::external_kind(cfg, t).is_some();
    let clear = !add && boolean(p, "clearOverrides", false)?;
    let incoming = if clear {
        &Value::Null
    } else if p["overrides"].is_null() {
        &old["overrides"]
    } else {
        &p["overrides"]
    };
    let overrides = templates::overrides(cfg, incoming, t, external)?;
    let value = overrides.as_ref().unwrap_or(&Value::Null);
    templates::effective(cfg, t, value)?;
    Ok(Some(Edit {
        name: name.to_owned(),
        template: template.to_owned(),
        overrides,
        reset: external || templates::external(cfg, &cfg["agent_types"][field(&old, "template")]),
        replace: clear || !p["overrides"].is_null(),
    }))
}

pub(super) fn modify(
    db: &mut Connection,
    cfg: &Value,
    group: &Value,
    method: &str,
    p: &Value,
) -> RpcResult {
    let tx = db.transaction()?;
    let result = modify_in(&tx, cfg, group, method, p)?;
    tx.commit()?;
    Ok(result)
}

pub(super) fn modify_in(
    tx: &Connection,
    cfg: &Value,
    group: &Value,
    method: &str,
    p: &Value,
) -> RpcResult {
    let id = field(group, "id");
    let add = method == "group.member.add";
    let member = if add {
        new_id()
    } else {
        text(p, "memberId")?.to_owned()
    };
    let Some(Edit {
        name,
        template,
        overrides,
        reset,
        replace,
    }) = prepare(tx, cfg, group, method, p)?
    else {
        tx.execute("UPDATE external_participants SET revoked=? WHERE source=? AND member=? AND revoked IS NULL",params![now_ms(),id,member])?;
        tx.execute("UPDATE group_members SET removed_at=? WHERE group_session_id=? AND id=? AND removed_at IS NULL",params![now_ms(),id,member])?;
        tx.execute("UPDATE sessions SET agent_type=(SELECT template_name FROM group_members WHERE removed_at IS NULL AND group_session_id=?1)
            WHERE id=?1 AND (SELECT count(*) FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL)=1",[id])?;
        return Ok(json!({"groupId":id,"memberId":member,"removed":true}));
    };
    let raw = overrides.as_ref().map(Value::to_string);
    if add {
        tx.execute("INSERT INTO group_members(id,group_session_id,name,template_name,overrides_json,created_at,history_after_seq) VALUES(?1,?2,?3,?4,?5,?6,(SELECT coalesce(max(seq),0) FROM messages WHERE session_id=?2))",
            params![member,id,name,template,raw,now_ms()])?;
        tx.execute(
            "UPDATE sessions SET owner_member_id=? WHERE id=? AND owner_member_id IS NULL",
            params![member, id],
        )?;
        prompts::bind(
            cfg,
            tx,
            id,
            Some(&member),
            p,
            &cfg["agent_types"][&template],
            overrides.as_ref().unwrap_or(&Value::Null),
        )?;
    } else {
        if reset {
            tx.execute("UPDATE work_grants SET same_instance=0,live=0,ended=coalesce(ended,'member_changed')
                WHERE member=? AND work IN (SELECT id FROM group_work WHERE sid=? AND state='active')",params![member,id])?;
        }
        tx.execute(
            "UPDATE group_members SET name=?1,template_name=?2,
            overrides_json=CASE WHEN ?3 THEN ?4 ELSE overrides_json END,
            external_thread_id=CASE WHEN ?5 THEN NULL ELSE external_thread_id END,
            external_last_seq=CASE WHEN ?5 THEN NULL ELSE external_last_seq END
            WHERE group_session_id=?6 AND id=?7",
            params![name, template, replace, raw, reset, id, member],
        )?;
    }
    tx.execute(
        "UPDATE sessions SET agent_type=? WHERE id=? AND EXISTS(SELECT 1 FROM group_members WHERE id=? AND removed_at IS NULL) AND
        (SELECT count(*) FROM group_members WHERE group_session_id=? AND removed_at IS NULL)=1",
        params![template, id, member, id],
    )?;
    let row = get(tx, cfg, id, &member)?;
    let mut out = json!({"groupId":id,"member":row});
    if !add {
        out["configRevision"] = row["configRevision"].clone();
        if sessions::has_snapshot(tx, id, &member)? {
            out["promptSnapshotRetained"] = json!(true);
        }
    }
    Ok(out)
}
