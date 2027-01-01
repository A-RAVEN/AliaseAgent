//! Administrative operations. A relationship never confers message access.
use super::*;
use crate::native::{chat, resources::key};

fn group(c: &Connection, id: &str) -> RpcResult {
    let row = sessions::get(c, id)?;
    if row["kind"] != "group" || !row["parentSessionId"].is_null() {
        return Err(invalid("ordinary_group_required"));
    }
    Ok(row)
}
pub(crate) fn is_direct_external(c: &Connection, id: &str) -> Result<bool, RpcError> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM external_direct_rooms WHERE session_id=?1)",
        [id],
        |r| r.get(0),
    )?)
}

pub(crate) fn direct_external_info(
    c: &Connection,
    id: &str,
) -> Result<Option<(String, String, String, Option<i64>)>, RpcError> {
    Ok(c.query_row(
        "SELECT r.caller_id, r.participant_id, e.name, e.revoked
         FROM external_direct_rooms r
         JOIN external_participants e ON e.id = r.participant_id
         WHERE r.session_id = ?1",
        [id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        },
    )
    .optional()?)
}

pub(crate) fn reject_direct_external(c: &Connection, id: &str) -> Result<(), RpcError> {
    if is_direct_external(c, id)? {
        return Err(invalid(
            "direct_room_fixed_participants: 外部直聊房参与者固定，不支持此操作",
        ));
    }
    Ok(())
}

pub(crate) fn owner(c: &Connection, id: &str) -> Result<Option<String>, RpcError> {
    Ok(c.query_row("SELECT owner_member_id FROM sessions s WHERE s.id=?1 AND s.kind='group' AND
 (EXISTS(SELECT 1 FROM group_members m WHERE m.group_session_id=s.id AND m.id=s.owner_member_id AND m.removed_at IS NULL)
 OR EXISTS(SELECT 1 FROM external_participants e JOIN group_members m ON m.id=e.member AND m.group_session_id=e.source WHERE e.target=s.id AND e.id=s.owner_member_id AND e.revoked IS NULL AND m.removed_at IS NULL))",[id],|r|r.get(0)).optional()?)
}
pub(super) fn decorate(c: &Connection, g: &mut Value) -> Result<(), RpcError> {
    let id = field(g, "id");
    let mut q = c.prepare(
        "SELECT id,source,member,name,can_read,can_send,can_delegate,after_seq,revoked,
                (SELECT failure FROM participation_events WHERE participant=external_participants.id AND kind='mention' ORDER BY seq DESC LIMIT 1)
            FROM external_participants
            WHERE target=?
            ORDER BY rowid",
    )?;
    let mut participants=q.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"sourceGroupId":r.get::<_,String>(1)?,"sourceMemberId":r.get::<_,String>(2)?,"name":r.get::<_,String>(3)?,"read":r.get::<_,bool>(4)?,"send":r.get::<_,bool>(5)?,"delegate":r.get::<_,bool>(6)?,"historyAfterSeq":r.get::<_,i64>(7)?,"revokedAt":r.get::<_,Option<i64>>(8)?,"mentionFailure":r.get::<_,Option<String>>(9)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for a in &mut participants {
        if a["sourceGroupId"]=="@caller" {
            a["sourceKind"]=json!("independent");
            a["callerId"]=a["sourceMemberId"].take();
            a["avatarSeed"]=json!(crate::native::rpc::scope_seed(a["callerId"].as_str().unwrap()));
            a["sourceGroupId"]=Value::Null;
        }else{
            a["sourceKind"]=json!("member");
            a["sourceTemplate"]=json!(c.query_row("SELECT template_name FROM group_members WHERE group_session_id=? AND id=?",params![a["sourceGroupId"].as_str(),a["sourceMemberId"].as_str()],|r|r.get::<_,String>(0)).optional()?);
        }
    }
    let external = participants.iter().any(|p| p["id"] == g["ownerMemberId"]);
    let mut q = c.prepare(
        "SELECT id,source,target,source_send,target_send,trigger_seq,previous,status,reason,
            (SELECT failure FROM participation_events WHERE request=delegations.id AND failure IS NOT NULL ORDER BY seq DESC LIMIT 1)
            FROM delegations
            WHERE (target=?1
            OR source=?1)
            AND operation='send'
            ORDER BY rowid DESC",
    )?;
    g["delegations"]=Value::Array(q.query_map([id],|r|Ok(json!({"requestId":r.get::<_,String>(0)?,"sourceGroupId":r.get::<_,String>(1)?,"groupId":r.get::<_,String>(2)?,"sourceClientSendId":r.get::<_,Option<String>>(3)?,"clientSendId":r.get::<_,String>(4)?,"triggerSeq":r.get::<_,i64>(5)?,"previousRequestId":r.get::<_,Option<String>>(6)?,"status":r.get::<_,String>(7)?,"reason":r.get::<_,Option<String>>(8)?,"noticeFailure":r.get::<_,Option<String>>(9)?})))?.collect::<rusqlite::Result<Vec<_>>>()?);
    for d in g["delegations"].as_array_mut().unwrap() {
        if d["sourceGroupId"]=="@caller"{d["sourceGroupId"]=Value::Null;d["sourceKind"]=json!("independent");}
    }
    let direct = direct_external_info(c, field(g, "id"))?;
    g["externalParticipants"] = Value::Array(participants);
    if let Some((caller_id, participant_id, name, revoked_at)) = direct {
        g["directExternal"] = json!(true);
        g["ownerRequired"] = json!(false);
        g["ownerKind"] = json!("none");
        g["directParticipant"] = json!({
            "id": participant_id,
            "name": name,
            "callerId": caller_id,
            "revokedAt": revoked_at,
            "avatarSeed": crate::native::rpc::scope_seed(&caller_id),
        });
    } else {
        g["directExternal"] = json!(false);
        g["ownerKind"] = json!(if external { "external" } else { "internal" });
    }
    // Archive state and the immutable creator travel with every row, so the
    // list and single-session views never disagree.
    let id = field(g, "id");
    let archive = c
        .query_row(
            "SELECT archived_at,archived_by_kind,archived_by_id FROM session_archives WHERE session_id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    let created_by = c
        .query_row(
            "SELECT o.created_by_caller_id,k.name FROM session_ownership o
             JOIN independent_callers k ON k.id=o.created_by_caller_id WHERE o.session_id=?",
            [id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?;
    g["archivedAt"] = json!(archive.as_ref().map(|a| a.0));
    g["archivedByKind"] = json!(archive.as_ref().map(|a| a.1.clone()));
    g["archivedById"] = json!(archive.as_ref().and_then(|a| a.2.clone()));
    g["createdByCallerId"] = json!(created_by.as_ref().map(|o| o.0.clone()));
    g["createdByCallerName"] = json!(created_by.as_ref().map(|o| o.1.clone()));
    Ok(())
}
pub(super) fn check_delete(c: &Connection, id: &str) -> Result<(), RpcError> {
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE parent_group_id=?)",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("has_children: 请先移走子群"));
    }
    check_source(c, id, None)?;
    if c.query_row(
        "SELECT EXISTS(SELECT 1
            FROM delegations
            WHERE (source=?1
            OR target=?1)
            AND status IN ('accepted','running','stopping'))
            OR EXISTS(SELECT 1
            FROM group_work
            WHERE sid=?1
            AND state='stopping')",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("delegation_in_progress"));
    }
    Ok(())
}
fn check_source(c: &Connection, id: &str, m: Option<&str>) -> Result<(), RpcError> {
    if c.query_row(
        "SELECT EXISTS(SELECT 1
            FROM external_participants e
            JOIN sessions s ON s.owner_member_id=e.id
            AND e.target=s.id
            WHERE e.source=?1
            AND (?2 IS NULL
            OR e.member=?2)
            AND e.revoked IS NULL)",
        params![id, m],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("external_owner: 请先转让目标群主"));
    }
    Ok(())
}
pub(super) fn check_remove(c: &Connection, id: &str, m: &str) -> Result<(), RpcError> {
    check_source(c, id, Some(m))?;
    if !c.query_row(
        "SELECT EXISTS(SELECT 1
            FROM group_members
            WHERE group_session_id=?
            AND id<>?
            AND removed_at IS NULL)",
        [id, m],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("last_member: 至少保留一名内部成员"));
    }
    Ok(())
}
fn grant(
    c: &Connection,
    target: &str,
    source: &str,
    member: &str,
    p: &Value,
) -> Result<String, RpcError> {
    let name: String = if source=="@caller" {
        let n: String = c.query_row("SELECT name FROM independent_callers WHERE id=? AND revoked IS NULL",[member],|r|r.get(0)).optional()?.ok_or_else(||invalid("此调用者已失效"))?;
        crate::native::chat::independent::enforce_caller_workspace_scope(c, member, target)?;
        n
    } else {
    group(c, source)?;
    c
        .query_row(
            "SELECT name
            FROM group_members
            WHERE group_session_id=?
            AND id=?
            AND removed_at IS NULL",
            [source, member],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| invalid("source_member_required"))?};
    if target == source
        || c.query_row(
            "SELECT EXISTS(SELECT 1
            FROM group_members
            WHERE group_session_id=?1
            AND name=?2
            AND removed_at IS NULL
            UNION ALL SELECT 1
            FROM external_participants
            WHERE target=?1
            AND (name=?2
            OR (source=?3
            AND member=?4))
            AND revoked IS NULL)",
            params![target, name, source, member],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("participant_conflict: 来源或名字冲突"));
    }
    let id = new_id();
    c.execute("INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,(SELECT coalesce(max(seq),0)
            FROM messages
            WHERE session_id=?2))",params![id,target,source,member,name,boolean(p,"read",false)?,boolean(p,"send",false)?,boolean(p,"delegate",false)?])?;
    Ok(id)
}
fn transfer(c: &Connection, target: &str, id: &str) -> Result<(), RpcError> {
    if !c.query_row(
        "SELECT EXISTS(SELECT 1
            FROM group_members
            WHERE group_session_id=?1
            AND id=?2
            AND removed_at IS NULL
            UNION ALL SELECT 1
            FROM external_participants
            WHERE target=?1
            AND id=?2
            AND revoked IS NULL
            AND source<>'@caller'
            AND can_send
            AND can_read
            AND can_delegate)",
        [target, id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid(
            "invalid_owner_member: 外部群主须有读、发言与委托权限",
        ));
    }
    c.execute(
        "UPDATE sessions SET owner_member_id=? WHERE id=?",
        [id, target],
    )?;
    Ok(())
}

pub(crate) fn audit(
    c: &Connection,
    p: &Value,
    action: &str,
    decision: &str,
) -> Result<(), RpcError> {
    let a = |k: &str| p[k].as_str();
    c.execute("INSERT INTO delegation_audit(source,member,source_send,execution,client_key,target,request,step,call_id,action,decision,at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",params![a("sourceGroupId").or(a("parentGroupId")),a("sourceMemberId"),a("sourceClientSendId"),a("executionId"),a("clientRequestId"),a("groupId"),a("requestId"),a("stepId"),a("callId"),action,decision,now_ms()])?;
    Ok(())
}
fn lookup(c: &Connection, p: &Value) -> RpcResult {
    let src = optional(p, "sourceGroupId")?;
    let req = optional(p, "requestId")?;
    let send = optional(p, "sourceClientSendId")?;
    let key = optional(p, "clientRequestId")?;
    if req.is_none() && (src.is_none() || (send.is_none() && key.is_none())) {
        return Err(invalid("需要 requestId 或来源群和发送 ID / 幂等键"));
    }
    let mut q=c.prepare("SELECT id,source,member,source_send,execution,client_key,target,participant,target_send,trigger_seq,previous,status,reason,created,operation
            FROM delegations
            WHERE (?1 IS NULL
            OR source=?1)
            AND (?2 IS NULL
            OR id=?2)
            AND (?3 IS NULL
            OR source_send=?3)
            AND (?4 IS NULL
            OR client_key=?4)
            ORDER BY rowid")?;
    let mut requests=q.query_map(params![src,req,send,key],|r|{
 let s=|i|r.get::<_,Option<String>>(i);
 Ok(json!({"requestId":s(0)?,"sourceGroupId":s(1)?,"sourceMemberId":s(2)?,"sourceClientSendId":s(3)?,"executionId":s(4)?,"clientRequestId":s(5)?,"groupId":s(6)?,"participantId":s(7)?,"clientSendId":s(8)?,"triggerSeq":r.get::<_,Option<i64>>(9)?,"previousRequestId":s(10)?,"status":if s(12)?.as_deref()==Some("target_deleted"){Some("unavailable".to_owned())}else{s(11)?},"lastStatus":s(11)?,"reason":s(12)?,"createdAt":r.get::<_,i64>(13)?,"operation":s(14)?}))
 })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut q = c.prepare(
        "SELECT action,decision,step,call_id,at,request
            FROM delegation_audit
            WHERE (?1 IS NULL
            OR source=?1)
            AND (?2 IS NULL
            OR request=?2)
            AND (?3 IS NULL
            OR source_send=?3)
            AND (?4 IS NULL
            OR client_key=?4)
            ORDER BY seq",
    )?;
    let log = q
        .query_map(params![src, req, send, key], |r| {
            let s = |i| r.get::<_, Option<String>>(i);
            let raw: String = r.get(1)?;
            let (decision, reason) = match raw.split_once(':') {
                Some((d, reason)) => (d, Some(reason)),
                None => (raw.as_str(), None),
            };
            Ok(
                json!({"action":s(0)?,"decision":decision,"reason":reason,"stepId":s(2)?,
            "callId":s(3)?,"at":r.get::<_,i64>(4)?,"requestId":s(5)?}),
            )
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for row in &mut requests {
        if row["sourceGroupId"]=="@caller" {
           row["sourceKind"]=json!("independent");
           row["callerId"]=row["sourceMemberId"].take();
           row["sourceGroupId"]=Value::Null;
        }
    }
    let mut events=vec![];
    for row in &requests {
        let mut q=c.prepare("SELECT seq,kind,ref,version,outcome,consumed,failure FROM participation_events WHERE request=? ORDER BY seq")?;
        for item in q.query_map([row["requestId"].as_str()],|r|Ok(json!({"eventId":r.get::<_,i64>(0)?,"kind":r.get::<_,String>(1)?,"ref":r.get::<_,String>(2)?,"version":r.get::<_,i64>(3)?,"outcome":r.get::<_,Option<String>>(4)?,"consumed":r.get::<_,Option<String>>(5)?,"failure":r.get::<_,Option<String>>(6)?,"requestId":row["requestId"]})))? { events.push(item?); }
    }
    Ok(json!({"requests":requests,"audit":log,"events":events}))
}

pub(crate) fn create(c: &Connection, cfg: &Value, p: &Value) -> RpcResult {
    let src = text(p, "parentGroupId")?;
    let member = text(p, "sourceMemberId")?;
    let client = text(p, "clientRequestId")?;
    group(c, src)?;
    reject_direct_external(c, src)?;
    // An archived parent may not grow new children.
    require_active(c, src)?;
    let mut payload = p.clone();
    for k in ["sourceClientSendId", "executionId", "callId", "stepId"] {
        payload.as_object_mut().unwrap().remove(k);
    }
    let fp = key(json!(["create", payload]));
    let saved = c
        .query_row(
            "SELECT target,id,fingerprint,participant
            FROM delegations
            WHERE source=?
            AND member=?
            AND client_key=?",
            [src, member, client],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let (id, request) = if let Some((id, request, old, participant)) = saved {
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM external_participants WHERE id=? AND revoked IS NULL)",
            [participant],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(invalid("participant_revoked"));
        }
        if old != fp {
            return Err(invalid("idempotency_conflict"));
        }
        (id, request)
    } else {
        let list = p["members"]
            .as_array()
            .filter(|l| !l.is_empty())
            .ok_or_else(|| invalid("internal_member_required"))?;
        if list.iter().any(|m| {
            !m.is_object()
                || [
                    "id",
                    "memberId",
                    "sourceMemberId",
                    "participantId",
                    "ownerMemberId",
                ]
                .iter()
                .any(|k| m.get(*k).is_some())
        }) {
            return Err(invalid("新成员 ID 由核心生成"));
        }
        let kind = optional(p, "ownerKind")?.unwrap_or("internal");
        if !matches!(kind, "external" | "internal") {
            return Err(invalid("invalid_owner_kind"));
        }
        // Resolve omitted names inside the same transaction as membership and
        // the external grant. Replay uses the original request fingerprint.
        let creator: String = c.query_row("SELECT name FROM group_members WHERE group_session_id=? AND id=? AND removed_at IS NULL",
            [src,member],|r|r.get(0)).optional()?.ok_or_else(||invalid("source_member_required"))?;
        let mut list = list.clone();
        let mut occupied=std::collections::HashSet::from([creator.trim().to_owned()]);
        for entry in &list {
            if let Some(name)=optional(entry,"name")?.map(str::trim).filter(|s|!s.is_empty())
                && !occupied.insert(name.to_owned()) {return Err(invalid("participant_conflict: 名字已使用，请换一个名字"))}
        }
        for entry in &mut list {
            if optional(entry,"name")?.is_none_or(|s|s.trim().is_empty()) {
                let base=text(entry,"templateName")?.trim();
                let mut name=base.to_owned();
                let mut n=2;
                while occupied.contains(&name) { name=format!("{base}{n}"); n+=1; }
                occupied.insert(name.clone());
                entry["name"]=json!(name);
            }
        }
        let prepared = if !p["workspaceIsolation"].is_null() {
            let iso_req = workspace_isolation::parse_request(&p["workspaceIsolation"])?;
            if let Some(req) = iso_req {
                let source_path = match optional(p, "workspace")?
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    Some(explicit_ws) => sessions::workspace(explicit_ws)?.ok_or_else(|| {
                        invalid("workspace_required: 创建隔离工作区需要指定源仓库工作路径")
                    })?,
                    None => workspace_isolation::parent_source_root(c, src)?.ok_or_else(|| {
                        invalid("workspace_required: 父群未绑定工作路径，无法创建隔离工作区")
                    })?,
                };
                let title_hint = optional(p, "title")?
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("child");
                Some(workspace_isolation::prepare_git_worktree(
                    &source_path,
                    title_hint,
                    &req,
                )?)
            } else {
                None
            }
        } else {
            None
        };
        let child_workspace = match &prepared {
            Some(wt) => json!(wt.workspace_path),
            None => p["workspace"].clone(),
        };
        let inner_res: Result<(String, String), RpcError> = (|| {
            let created = sessions::create_in(
                c,
                cfg,
                &json!({"title":p["title"],"owner":list[0],"workspace":child_workspace,"maxRounds":p["maxRounds"]}),
                true,
            )?;
            let id = text(&created["group"], "id")?.to_owned();
            if let Some(ref wt) = prepared {
                wt.insert(c, &id)?;
            }
            for m in &list[1..] {
                members::modify_in(c, cfg, &created["group"], "group.member.add", m)?;
            }
            c.execute(
                "UPDATE sessions SET parent_group_id=? WHERE id=?",
                [src, &id],
            )?;
            let participant = grant(
                c,
                &id,
                src,
                member,
                &json!({"send":true,"read":true,"delegate":true}),
            )?;
            if prepared.is_some() && p["grantParentReadOnly"] == true {
                let mut sib_q = c.prepare(
                    "SELECT id, name FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL AND id!=?2 ORDER BY created_at ASC, rowid ASC",
                )?;
                let siblings: Vec<(String, String)> = sib_q
                    .query_map(params![src, member], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                drop(sib_q);
                for (sib_id, sib_name) in siblings {
                    let base = sib_name.trim();
                    let mut candidate = base.to_owned();
                    let mut suffix = 0usize;
                    while c.query_row(
                        "SELECT EXISTS(
                            SELECT 1 FROM group_members WHERE group_session_id=?1 AND name=?2 AND removed_at IS NULL
                            UNION ALL
                            SELECT 1 FROM external_participants WHERE target=?1 AND name=?2 AND revoked IS NULL
                        )",
                        params![&id, &candidate],
                        |r| r.get::<_, bool>(0),
                    )? {
                        suffix += 1;
                        candidate = if suffix == 1 {
                            format!("{base}（统筹）")
                        } else {
                            format!("{base}（统筹{suffix}）")
                        };
                    }
                    let sib_pid = new_id();
                    c.execute(
                        "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                         VALUES(?1,?2,?3,?4,?5,1,0,0,0)",
                        params![sib_pid, &id, src, sib_id, candidate],
                    )?;
                }
            }
            if kind == "external" {
                transfer(c, &id, &participant)?;
            }
            let request = new_id();
            c.execute("INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,status,created) VALUES(?,?,?,?,?,?,?,'create',?,?,'completed',?)",params![request,src,member,p["sourceClientSendId"].as_str(),p["executionId"].as_str(),client,fp,id,participant,now_ms()])?;
            Ok((id, request))
        })();
        match inner_res {
            Ok(pair) => pair,
            Err(err) => {
                if let Some(ref wt) = prepared {
                    if let Err(residual) = wt.rollback() {
                        return Err(RpcError::new(
                            err.code,
                            format!("{}（自动回滚清理未完全成功：{residual}）", err.message),
                        ));
                    }
                }
                return Err(err);
            }
        }
    };
    let mut row = group(c, &id)?;
    row["members"] = members::list(c, cfg, &id)?;
    Ok(json!({"group":row,"requestId":request}))
}

fn change(c: &Connection, method: &str, p: &Value) -> RpcResult {
    let id = text(p, "groupId")?;
    let g = group(c, id)?;
    reject_direct_external(c, id)?;
    match method {
        "group.parent.set" => {
            if p.get("expectedParentGroupId") != Some(&g["parentGroupId"]) {
                return Err(invalid("parent_changed"));
            }
            if p.get("parentGroupId").is_none() {
                return Err(invalid("需要 parentGroupId，移到根层请传 null"));
            }
            let parent = optional(p, "parentGroupId")?;
            if let Some(a) = parent {
                group(c, a)?;
                reject_direct_external(c, a)?;
                // An archived group may not receive new children.
                require_active(c, a)?;
                if c.query_row(
                    "WITH RECURSIVE ancestors(id) AS (SELECT ?1 UNION SELECT s.parent_group_id
            FROM sessions s
            JOIN ancestors a ON s.id=a.id
            WHERE s.parent_group_id IS NOT NULL) SELECT EXISTS(SELECT 1
            FROM ancestors
            WHERE id=?2)",
                    [a, id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(invalid("parent_cycle: 不能挂到自身或后代"));
                }
            }
            c.execute(
                "UPDATE sessions SET parent_group_id=? WHERE id=?",
                params![parent, id],
            )?;
        }
        "group.participant.grant" => {
            let participant = if let Some(caller)=optional(p,"callerId")? {
                if p.get("sourceGroupId").is_some() || p.get("sourceMemberId").is_some() || (boolean(p,"delegate",false)? && !boolean(p,"send",false)?)
                    || !(boolean(p,"send",false)? || boolean(p,"read",false)?) {
                    return Err(invalid("请选择一种来源并核对权限，委托还需发言权限"));
                }
                grant(c,id,"@caller",caller,p)?
            } else {
                let source=text(p,"sourceGroupId")?;
                if source=="@caller"{return Err(invalid("请选择已登记调用者"))}
                grant(c,id,source,text(p,"sourceMemberId")?,p)?
            };
            return Ok(json!({"groupId":id,"participantId":participant}));
        }
        "group.participant.revoke" => {
            let participant = text(p, "participantId")?;
            if g["ownerMemberId"] == participant {
                return Err(invalid("transfer_owner_first"));
            }
            if c.execute(
                "UPDATE external_participants SET revoked=?
            WHERE id=?
            AND target=?
            AND revoked IS NULL",
                params![now_ms(), participant, id],
            )? != 1
            {
                return Err(invalid("participant_not_found"));
            }
        }
        "group.owner.transfer" => {
            if p.get("expectedOwnerMemberId") != Some(&g["ownerMemberId"]) {
                return Err(invalid("owner_changed"));
            }
            transfer(c, id, text(p, "participantId")?)?;
        }
        _ => return Err(invalid("unknown_action")),
    }
    Ok(json!({"group":group(c,id)?}))
}

pub(super) fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    let create_group = method == "group.child.create";
    let cfg = if create_group {
        load_config(core)?
    } else {
        Value::Null
    };
    let _idle = if method == "group.owner.transfer" {
        let id = text(p, "groupId")?;
        if core.is_busy(id) {
            return Err(invalid("busy"));
        }
        Some(chat::idle(id)?)
    } else {
        None
    };
    let mut c = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
    if method == "group.delegation.get" {
        return lookup(&c, p);
    }
    if [
        "sourceClientSendId",
        "ownerMemberId",
        "executionId",
        "stepId",
        "callId",
        "requestId",
    ]
    .iter()
    .any(|k| p.get(*k).is_some())
    {
        return Err(invalid("reserved_identity"));
    }
    let tx = c.transaction()?;
    let result = if create_group {
        create(&tx, &cfg, p)
    } else {
        change(&tx, method, p)
    };
    match result {
        Ok(v) => {
            let mut entry = p.clone();
            if create_group {
                entry["groupId"] = v["group"]["id"].clone();
                entry["requestId"] = v["requestId"].clone();
            }
            audit(&tx, &entry, method, "allowed")?;
            tx.commit()?;
            drop(c);
            if matches!(method,"group.participant.grant"|"group.participant.revoke"|"group.owner.transfer"){
                event(core,field(&entry,"groupId"),"group.settings.changed",json!({}));
            }
            event(
                core,
                field(&entry, "groupId"),
                "session.list.changed",
                json!({}),
            );
            Ok(v)
        }
        Err(e) => {
            tx.rollback()?;
            audit(&c, p, method, "denied")?;
            Err(e)
        }
    }
}
