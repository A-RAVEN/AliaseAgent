//! Cross-group requests always run with the original member's current grant.
//! No target turn, thread, private transcript or implicit directory is inherited.
use super::*;
use std::collections::HashSet;
use std::time::Duration;
use store::cross as admin;

// Revocation is effective at the next effect boundary, even before
// the monitor acquires the scheduler lock to drain the request.
pub(super) fn live(c: &Connection, t: &Turn) -> Result<(), RpcError> {
    if let Some(id) = t.lease["requestId"].as_str()
        && c.query_row(
            "SELECT EXISTS(SELECT 1 FROM delegations WHERE id=? AND target=?)",
            params![id, t.sid],
            |r| r.get::<_, bool>(0),
        )?
        && delegation_still_authorized(c, id)? != Some(true)
    {
        return Err(invalid("delegation_expired"));
    }
    Ok(())
}
fn authority(c: &Connection, t: &Turn) -> Result<(), RpcError> {
    t.validate(c)?;
    if t.delegated_by.is_some()
        || !c.query_row(
            "SELECT EXISTS(SELECT 1
            FROM group_work
            WHERE sid=?
            AND runner=?
            AND execution=?
            AND state='active' AND execution IN (SELECT execution FROM temp.usable_work_grants WHERE scope=?))",
            params![t.sid, t.member(), t.work_execution,t.lease["requestId"].as_str()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("execution_grant_expired"));
    }
    Ok(())
}
pub(super) fn access(c: &Connection, t: &Turn, p: &Value, right: &str) -> RpcResult {
    authority(c, t)?;
    let target = required(p, "groupId")?;
    participation::access(c,&t.sid, t.member().ok_or_else(||invalid("member_required"))?,target,right)
}
fn origin(t: &Turn, p: &Value) -> Value {
    json!({"sourceGroupId":t.sid,"sourceMemberId":t.member(),"sourceClientSendId":t.task(),"executionId":t.work_execution,"stepId":t.lease["stepId"],"clientRequestId":p["clientRequestId"],"groupId":p["groupId"],"requestId":p["requestId"]})
}
fn create(t: &Turn, p: &Value) -> RpcResult {
    let cfg = store::load_config(&t.core)?;
    let mut c = db(&t.core)?;
    let tx = c.transaction()?;
    authority(&tx, t)?;
    let (template, overrides, path, isolation_enabled): (String, Option<String>, Option<String>, bool) =
        tx.query_row(
            "SELECT m.template_name,m.overrides_json,s.workspace,s.workspace_isolation_enabled
            FROM group_members m
            JOIN sessions s ON s.id=m.group_session_id
            WHERE m.id=?
            AND s.id=?",
            params![t.member(), t.sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let share_opt = match p.get("shareWorkspace") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(invalid("shareWorkspace 必须是布尔值")),
    };
    let mode_opt = opt(p, "workspaceMode")?;
    if let Some(m) = mode_opt {
        if !matches!(m, "default" | "shared" | "git_worktree") {
            return Err(invalid(format!("invalid_workspace_mode: 不支持的 workspaceMode \"{m}\"")));
        }
    }
    if let (Some(share), Some(mode)) = (share_opt, mode_opt) {
        if (share && mode != "shared") || (!share && mode == "shared") {
            return Err(invalid(
                "workspace_mode_conflict: shareWorkspace 与 workspaceMode 语义冲突",
            ));
        }
    }
    let mode = mode_opt.unwrap_or(if share_opt == Some(true) {
        "shared"
    } else {
        "default"
    });
    if mode != "git_worktree" && (!p["baseRef"].is_null() || !p["branch"].is_null()) {
        return Err(invalid(
            "invalid_workspace_isolation_params: 仅 workspaceMode = git_worktree 允许指定 baseRef 或 branch",
        ));
    }
    if mode == "git_worktree" && !isolation_enabled {
        return Err(invalid(
            "workspace_isolation_disabled: 当前群未开启隔离开发子群模式（workspaceIsolationEnabled）",
        ));
    }
    let mut args = origin(t, p);
    let mut members = Vec::new();
    let presets = if mode == "git_worktree" {
        Some(store::role_presets())
    } else {
        None
    };
    for item in p["members"]
        .as_array()
        .ok_or_else(|| invalid("members_required"))?
    {
        if mode != "git_worktree" {
            if item
                .as_object()
                .is_none_or(|m| m.keys().any(|k| k != "name"))
            {
                return Err(invalid("name_only"));
            }
            let mut child = json!({"name":required(item,"name")?,"templateName":template});
            let scope = parse(overrides.clone());
            if scope["toolsSubset"].is_array() {
                child["overrides"] = json!({"toolsSubset":scope["toolsSubset"]});
            }
            members.push(child);
        } else {
            if item.as_object().is_none_or(|m| {
                m.keys()
                    .any(|k| !matches!(k.as_str(), "name" | "rolePreset" | "templateName"))
            }) {
                return Err(invalid(
                    "invalid_child_member: git_worktree 子群成员仅支持 name、rolePreset、templateName",
                ));
            }
            let member_name = required(item, "name")?;
            let target_template = opt(item, "templateName")?.unwrap_or(template.as_str());
            let tmpl_cfg = cfg["agent_types"]
                .get(target_template)
                .filter(|v| v.is_object())
                .ok_or_else(|| {
                    invalid(format!(
                        "template_not_found: Agent 模板 \"{target_template}\" 不存在"
                    ))
                })?;
            let mut child = json!({"name": member_name, "templateName": target_template});
            if let Some(preset_name) = opt(item, "rolePreset")? {
                if !matches!(preset_name, "dev-owner" | "dev-coder" | "dev-reviewer") {
                    return Err(invalid(format!(
                        "invalid_role_preset: 隔离子群仅允许 dev-owner / dev-coder / dev-reviewer，收到 \"{preset_name}\""
                    )));
                }
                let preset = presets
                    .as_ref()
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|v| v["name"] == preset_name)
                    .ok_or_else(|| invalid(format!("rolePreset \"{preset_name}\" 不存在")))?;
                let template_tools = store::resolved_tools(&cfg, tmpl_cfg)["tools"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let narrowed: Vec<Value> = template_tools
                    .into_iter()
                    .filter(|tool| {
                        preset["tools"]
                            .as_array()
                            .is_some_and(|list| list.contains(tool))
                    })
                    .collect();
                let mut child_overrides = json!({"toolsSubset": narrowed});
                if let Some(prompt) = preset["systemPrompt"].as_str().filter(|s| !s.is_empty()) {
                    child_overrides["systemPromptAppend"] = json!(prompt);
                }
                child["overrides"] = child_overrides;
            } else {
                let scope = parse(overrides.clone());
                if scope["toolsSubset"].is_array() {
                    child["overrides"] = json!({"toolsSubset": scope["toolsSubset"]});
                }
            }
            members.push(child);
        }
    }
    args["parentGroupId"] = json!(t.sid);
    args["members"] = json!(members);
    args["title"] = json!(required(p, "title")?);
    args["ownerKind"] = p["ownerKind"].clone();
    let mut created = None;
    if mode == "git_worktree" {
        let mut iso = json!({"mode": "git_worktree"});
        if let Some(base_ref) = opt(p, "baseRef")? {
            iso["baseRef"] = json!(base_ref);
        }
        if let Some(branch) = opt(p, "branch")? {
            iso["branch"] = json!(branch);
        }
        args["workspaceIsolation"] = iso;
        args["grantParentReadOnly"] = json!(true);
    } else if mode == "shared" {
        args["workspace"] = json!(path.ok_or_else(|| invalid("explicit_workspace_required"))?);
    } else {
        let directory = t.core.root.join("child-workspaces").join(digest(&json!([
            t.sid,
            t.member(),
            required(p, "clientRequestId")?
        ])));
        args["workspace"] = json!(directory);
        if !directory.exists() {
            std::fs::create_dir_all(&directory)?;
            created = Some(directory);
        }
    }
    let v = admin::create(&tx, &cfg, &args).inspect_err(|_| {
        if let Some(path) = created {
            let _ = std::fs::remove_dir(path);
        }
    })?;
    let g = &v["group"];
    let id = required(g, "id")?;
    let roster = group::roster(&tx, id)?
        .iter()
        .map(|m| json!({"id":m.id,"name":m.name}))
        .collect::<Vec<_>>();
    tx.commit()?;
    drop(c);
    event(&t.core, id, true, None, "session.list.changed", json!({}));
    let mut out = json!({
        "groupId": id,
        "requestId": v["requestId"],
        "members": roster,
        "ownerKind": g["ownerKind"],
        "workspaceShared": mode == "shared",
    });
    if mode == "git_worktree" {
        out["workspaceMode"] = json!("git_worktree");
        out["workspace"] = g["workspace"].clone();
        out["branch"] = g["workspaceIsolation"]["branch"].clone();
    }
    Ok(out)
}
// Follow the actual send chain. Work is bounded by its grant, not by elapsed time.
pub(super) fn check_ancestry(c: &Connection, t: &Turn, target: &str) -> Result<(), RpcError> {
    let mut group = t.sid.clone();
    let mut client = t.task().map(str::to_owned);
    let mut visited = HashSet::new();
    let mut parent = c.prepare(
        "SELECT source,source_send FROM delegations WHERE target=? AND target_send=?",
    )?;
    loop {
        if group == target || !visited.insert(group.clone()) {
            return Err(invalid("delegation_cycle"));
        }
        let Some(send) = client else { return Ok(()) };
        let Some(origin) = parent
            .query_row(params![group, send], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
        else {
            return Ok(());
        };
        (group, client) = origin;
    }
}
pub(super) fn prepare(c: &Connection, t: &Turn, p: &Value) -> Result<(Value, bool), RpcError> {
    let a = access(c, t, p, "send")?;
    let sid = required(p, "groupId")?;
    let key = required(p, "clientRequestId")?;
    if !p["tasks"].is_null()
        && (a["delegate"] != true || admin::owner(c, sid)?.as_deref() != a["id"].as_str())
    {
        return Err(invalid("external_owner_required"));
    }
    required(p, "text")?;
    if let Some(prev) = opt(p, "previousRequestId")?
        && !c.query_row(
            "SELECT EXISTS(SELECT 1
            FROM delegations
            WHERE id=?
            AND participant=?
            AND operation='send')",
            params![prev, a["id"].as_str()],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(invalid("invalid_reference"));
    }
    let fp = digest(p);
    let saved = c
        .query_row(
            "SELECT id,target_send,fingerprint,participant
            FROM delegations
            WHERE source=?
            AND member=?
            AND client_key=?",
            params![t.sid, t.member(), key],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )
        .optional()?;
    let mut d = p.clone();
    d["participantId"] = a["id"].clone();
    d["name"] = a["name"].clone();
    if let Some((id, client, hash, participant)) = saved {
        if fp != hash || a["id"] != participant {
            return Err(invalid("idempotency_conflict"));
        }
        d["requestId"] = json!(id);
        d["clientSendId"] = json!(client);
        return Ok((d, true));
    }
    if p.get("continueWork").is_some() {
        if a["delegate"]!=true || p.get("tasks").is_some() {return Err(invalid("external_owner_required"))}
        let link=work::link(c,sid,required(&a,"id")?,required(p,"continueWork")?)?;
        if link["version"]!=p["updatedAt"] {return Err(invalid("work_version_changed"))}
        let target=json!([link["runner"]]);
        if !p["recipientIds"].is_null() && p["recipientIds"]!=target {return Err(invalid("invalid_recipient"))}
        d["recipientIds"]=target;
        d["_resume"]=link;
    }
    d["requestId"] = json!(new_id());
    d["clientSendId"] = json!(new_id());
    check_ancestry(c, t, sid)?;
    d["fingerprint"] = json!(fp);
    Ok((d, false))
}
pub(super) fn record(
    c: &Connection,
    t: &Turn,
    d: &Value,
    seq: i64,
) -> Result<Vec<Value>, RpcError> {
    let a = access(c, t, d, "send")?;
    if a["id"] != d["participantId"] {
        return Err(invalid("authorization_changed"));
    }
    let s = |k: &str| d[k].as_str();
    c.execute("INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,previous,status,created) VALUES(?,?,?,?,?,?,?,'send',?,?,?,?,?,'accepted',?)",params![s("requestId"),t.sid,t.member(),t.task(),t.work_execution,s("clientRequestId"),s("fingerprint"),s("groupId"),s("participantId"),s("clientSendId"),seq,s("previousRequestId"),now_ms()])?;
    if d["tasks"].is_null() {
        return Ok(vec![]);
    }
    if a["delegate"] != true {
        return Err(invalid("delegate_required"));
    }
    work::external_action(c, d, &json!({"action":"publish","tasks":d["tasks"]}))
}
pub(super) fn receipt(c: &Connection, t: &Turn, p: &Value) -> RpcResult {
    let a = access(c, t, p, "send")?;
    c.query_row("SELECT id,target,target_send,trigger_seq,status
            FROM delegations
            WHERE id=?
            AND participant=?",params![required(p,"requestId")?,a["id"].as_str()],|r|Ok(json!({"requestId":r.get::<_,String>(0)?,"groupId":r.get::<_,String>(1)?,"clientSendId":r.get::<_,String>(2)?,"triggerSeq":r.get::<_,i64>(3)?,"status":r.get::<_,String>(4)?}))).optional()?.ok_or_else(||invalid("unknown_request"))
}

fn attachment_metadata_list(raw: Option<&str>) -> Vec<Value> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return vec![];
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) else {
        return vec![];
    };
    let mut out = Vec::new();
    for item in items {
        let Some(path_str) = item.get("path").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let path = std::path::Path::new(path_str);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path_str)
            .to_owned();
        let mime = crate::native::resources::files::guess_mime_from_name(&name);
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => {
                out.push(json!({
                    "path": path_str,
                    "name": name,
                    "mime": mime,
                    "size": meta.len(),
                }));
            }
            _ => {
                out.push(json!({
                    "path": path_str,
                    "name": name,
                    "mime": mime,
                    "missing": true,
                }));
            }
        }
    }
    out
}

const REPEAT_POLL_WAIT: Duration = Duration::from_millis(1500);
const REPEAT_POLL_STEP: Duration = Duration::from_millis(150);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReadPollSnapshot {
    status: String,
    after_seq: Option<i64>,
    msg_count: usize,
    has_more: bool,
    work_versions: Vec<(String, String, i64)>,
}

impl ReadPollSnapshot {
    fn from_read(v: &Value) -> Self {
        let messages = v["messages"].as_array();
        let work_versions = v["work"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|j| {
                (
                    j["id"].as_str().unwrap_or_default().to_owned(),
                    j["state"].as_str().unwrap_or_default().to_owned(),
                    j["updatedAt"].as_i64().unwrap_or(0),
                )
            })
            .collect();
        Self {
            status: v["status"].as_str().unwrap_or_default().to_owned(),
            after_seq: v["afterSeq"].as_i64(),
            msg_count: messages.map_or(0, Vec::len),
            has_more: v["hasMore"] == true,
            work_versions,
        }
    }
}

pub(super) fn public_read(c:&Connection,a:&Value,p:&Value,consume:bool,include_attachments:bool)->RpcResult{
    public_read_with_origin(c, a, p, consume, include_attachments).map(|(v, _)| v)
}

fn public_read_with_origin(
    c: &Connection,
    a: &Value,
    p: &Value,
    consume: bool,
    include_attachments: bool,
) -> Result<(Value, bool), RpcError> {
    let sid = required(p, "groupId")?;
    let request = opt(p, "requestId")?;
    let mut status = None;
    let mut is_origin_sender = false;

    if let Some(id) = request {
        let (st, origin_match): (String, bool) = c
            .query_row(
                "SELECT d.status, d.participant = caller.id
                 FROM delegations d
                 JOIN external_participants caller
                   ON caller.id = ?2 AND caller.target = ?3 AND caller.revoked IS NULL
                 WHERE d.id = ?1
                   AND d.target = ?3
                   AND d.operation = 'send'
                   AND (
                     d.participant = caller.id
                     OR (
                       caller.source <> '@caller'
                       AND d.source = caller.source
                       AND EXISTS (
                         SELECT 1
                         FROM external_participants sender
                         WHERE sender.id = d.participant
                           AND sender.target = ?3
                           AND sender.source = caller.source
                           AND sender.revoked IS NULL
                       )
                     )
                   )",
                params![id, a["id"].as_str(), sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| invalid("invalid_reference"))?;
        status = Some(st);
        is_origin_sender = origin_match;
    }
    let jobs=if a["delegate"]==true && admin::owner(c,sid)?.as_deref()==a["id"].as_str(){
        work::external_list(c,sid,required(a,"id")?,request)?.as_array().cloned().unwrap_or_default()
    }else{vec![]};
    let after = p["afterSeq"]
        .as_i64()
        .unwrap_or(0)
        .max(a["after"].as_i64().unwrap());
    let limit = p["limit"].as_i64().unwrap_or(20).clamp(1, 50);
    let sql = if include_attachments {
        "SELECT m.seq,m.author,m.content,coalesce(g.name,e.name),e.id IS NOT NULL,e.source='@caller',m.attachments FROM messages m
 LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
 LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
 WHERE m.session_id=?1 AND m.seq>?2 AND m.visibility='public' AND (m.content<>'' OR (m.attachments IS NOT NULL AND m.attachments<>'' AND m.attachments<>'[]')) AND
 (?3 IS NULL OR EXISTS(SELECT 1 FROM group_task_evidence ev JOIN delegations d ON d.target=ev.group_id AND d.target_send=ev.client_send_id WHERE d.id=?3 AND ev.kind='publicMessages' AND ev.ref=cast(m.seq AS TEXT)))
 ORDER BY m.seq LIMIT ?4"
    } else {
        "SELECT m.seq,m.author,m.content,coalesce(g.name,e.name),e.id IS NOT NULL,e.source='@caller',NULL FROM messages m
 LEFT JOIN group_members g ON g.group_session_id=m.session_id AND g.id=m.author
 LEFT JOIN external_participants e ON e.target=m.session_id AND e.id=m.author
 WHERE m.session_id=?1 AND m.seq>?2 AND m.visibility='public' AND m.content<>'' AND
 (?3 IS NULL OR EXISTS(SELECT 1 FROM group_task_evidence ev JOIN delegations d ON d.target=ev.group_id AND d.target_send=ev.client_send_id WHERE d.id=?3 AND ev.kind='publicMessages' AND ev.ref=cast(m.seq AS TEXT)))
 ORDER BY m.seq LIMIT ?4"
    };
    let mut q=c.prepare(sql)?;
    let rows=q.query_map(params![sid,after,request,limit+1],|r|{
        let mut obj = json!({"seq":r.get::<_,i64>(0)?,"author":r.get::<_,Option<String>>(1)?,"text":r.get::<_,String>(2)?,"name":r.get::<_,Option<String>>(3)?,"external":r.get::<_,bool>(4)?,"independent":r.get::<_,Option<bool>>(5)?.unwrap_or(false)});
        if include_attachments {
            let att_raw: Option<String> = r.get(6)?;
            let atts = attachment_metadata_list(att_raw.as_deref());
            if !atts.is_empty() {
                obj["attachments"] = json!(atts);
            }
        }
        Ok(obj)
    })?;
    let mut messages = vec![];
    let mut bytes = 0;
    let mut more = false;
    for row in rows {
        let row = row?;
        if messages.len() >= limit as usize || bytes >= 24576 {
            more = true;
            break;
        }
        bytes += row.to_string().len();
        messages.push(row);
    }
    if consume {participation::read_back(c,a,request,status.as_deref(),&jobs,&messages)?;}
    Ok((
        json!({"source":"external_public_data","groupId":sid,"requestId":request,"status":status,"work":jobs,"afterSeq":messages.last().map(|v|&v["seq"]),"hasMore":more,"messages":messages}),
        is_origin_sender,
    ))
}
fn wait_duration(p:&Value)->Result<Duration,RpcError>{
    let ms=match p.get("waitMs"){
        None=>0,
        Some(v)=>v.as_u64().filter(|&x|x<=9_007_199_254_740_991)
            .ok_or_else(||invalid("waitMs 须为可无损传输的非负整数毫秒数"))?,
    };
    Ok(Duration::from_millis(ms))
}

fn finalize_read(
    tx: &Connection,
    t: &Turn,
    call: &Value,
    a: &Value,
    mut v: Value,
    is_origin: bool,
    unchanged: bool,
) -> RpcResult {
    let in_flight = matches!(v["status"].as_str(), Some("accepted" | "running"));
    if is_origin && in_flight {
        v["autoWakeOnTerminal"] = json!(true);
    }
    if unchanged {
        v["unchanged"] = json!(true);
    }
    let jobs = v["work"].as_array().unwrap();
    let messages = v["messages"].as_array().unwrap();
    let scope = json!({
        "groupId": call["input"]["groupId"],
        "participant": a,
        "execution": t.work_execution,
        "jobs": !jobs.is_empty(),
    });
    continuation::save(tx, t, call, &v.to_string(), scope, None)?;
    t.check()?;
    participation::read_back(
        tx,
        a,
        v["requestId"].as_str(),
        v["status"].as_str(),
        jobs,
        messages,
    )?;
    Ok(v)
}

fn record_read_poll(t: &Turn, group_id: &str, request_id: &str, v: &Value) {
    let key = (group_id.to_owned(), request_id.to_owned());
    let mut polls = t.external_read_polls.lock().unwrap();
    if matches!(v["status"].as_str(), Some("accepted" | "running")) {
        polls.insert(key, ReadPollSnapshot::from_read(v));
    } else {
        polls.remove(&key);
    }
}

async fn wait_repeat_zero(
    t: &Turn,
    call: &Value,
    group_id: &str,
    request_id: &str,
    prev_snap: ReadPollSnapshot,
    start: tokio::time::Instant,
) -> RpcResult {
    let p = &call["input"];
    let mut stop = t.stop.clone();
    loop {
        if *stop.borrow() {
            return Err(failed("cancelled"));
        }
        let pause = REPEAT_POLL_WAIT
            .saturating_sub(start.elapsed())
            .min(REPEAT_POLL_STEP);
        if !pause.is_zero() {
            tokio::select! {
                biased;
                _ = stop.changed() => return Err(failed("cancelled")),
                _ = tokio::time::sleep(pause) => {}
            }
        }
        let mut conn = db(&t.core)?;
        let tx = conn.transaction()?;
        let a = access(&tx, t, p, "read")?;
        let (v, is_origin) = public_read_with_origin(&tx, &a, p, false, false)?;
        let snap = ReadPollSnapshot::from_read(&v);
        let in_flight = matches!(v["status"].as_str(), Some("accepted" | "running"));
        let changed = snap != prev_snap || !in_flight;
        if changed || start.elapsed() >= REPEAT_POLL_WAIT {
            let unchanged = !changed && in_flight;
            let out = finalize_read(&tx, t, call, &a, v, is_origin, unchanged)?;
            tx.commit()?;
            record_read_poll(t, group_id, request_id, &out);
            return Ok(out);
        }
    }
}

async fn wait(t:&Turn,call:&Value)->RpcResult {
    let p=&call["input"];
    let duration=wait_duration(p)?;
    let req_key = opt(p, "requestId")?
        .and_then(|req| required(p, "groupId").ok().map(|gid| (gid.to_owned(), req.to_owned())));
    if duration.is_zero()
        && let Some((group_id, request_id)) = &req_key
    {
        let prev_snap = t
            .external_read_polls
            .lock()
            .unwrap()
            .get(&(group_id.clone(), request_id.clone()))
            .cloned();
        if let Some(prev) = prev_snap {
            let start = tokio::time::Instant::now();
            let should_wait = {
                let mut conn = db(&t.core)?;
                let tx = conn.transaction()?;
                let a = access(&tx, t, p, "read")?;
                let (v, is_origin) = public_read_with_origin(&tx, &a, p, false, false)?;
                let snap = ReadPollSnapshot::from_read(&v);
                let in_flight = matches!(v["status"].as_str(), Some("accepted" | "running"));
                if snap == prev && in_flight {
                    true
                } else {
                    let out = finalize_read(&tx, t, call, &a, v, is_origin, false)?;
                    tx.commit()?;
                    record_read_poll(t, group_id, request_id, &out);
                    return Ok(out);
                }
            };
            if should_wait {
                return wait_repeat_zero(t, call, group_id, request_id, prev, start).await;
            }
        }
    }
    let start=tokio::time::Instant::now();
    let mut initial=None;
    let mut stop = t.stop.clone();
    loop {
        {
            let mut conn=db(&t.core)?;
            let tx=conn.transaction()?;
            let a=access(&tx,t,p,"read")?;
            let (v, is_origin)=public_read_with_origin(&tx,&a,p,false,false)?;
            let jobs=v["work"].as_array().unwrap();
            let messages=v["messages"].as_array().unwrap();
            let latest=messages.last().and_then(|m|m["seq"].as_i64()).unwrap_or(0);
            let advanced=latest>*initial.get_or_insert(latest);
            if start.elapsed()>=duration || advanced || v["hasMore"]==true
                || (v["status"].is_string() && !matches!(v["status"].as_str(),Some("running"|"accepted")))
                || jobs.iter().any(|j|matches!(j["state"].as_str(),Some("proposed")))
                || ((!v["status"].is_string() || p.get("afterSeq").is_some()) && !messages.is_empty()) {
                let out = finalize_read(&tx, t, call, &a, v, is_origin, false)?;
                tx.commit()?;
                if let Some((group_id, request_id)) = &req_key {
                    record_read_poll(t, group_id, request_id, &out);
                }
                return Ok(out)
            }
        }
        if *stop.borrow() {
            return Err(failed("cancelled"));
        }
        let pause=duration.saturating_sub(start.elapsed()).min(Duration::from_millis(200));
        tokio::select! {
            biased;
            _ = stop.changed() => return Err(failed("cancelled")),
            _ = tokio::time::sleep(pause) => {}
        }
    }
}
pub(super) fn verify_decision(c: &Connection, t: &Turn, p: &Value, cancel: bool) -> RpcResult {
    if cancel && !p.as_object().is_some_and(|o|o.keys().all(|k|matches!(k.as_str(),"action"|"groupId"|"requestId"|"reason"|"id"|"updatedAt"))) {
        return Err(invalid("invalid_cancel_parameters"));
    }
    let a = access(c, t, p, if cancel { "send" } else { "delegate" })?;
    let mut d = p.clone();
    d["participantId"] = a["id"].clone();
    if p.get("requestId").is_none() && matches!(p["action"].as_str(),Some("complete"|"withdraw")) {
        return Ok(d)
    }
    d["clientSendId"] = json!(
        c.query_row(
            "SELECT CASE WHEN status IN ('accepted','running') THEN target_send END
            FROM delegations
            WHERE id=?
            AND participant=? AND target=? AND operation='send'
            AND (NOT ? OR (execution=? AND status='running'))",
            params![
                required(p, "requestId")?,
                a["id"].as_str(),p["groupId"].as_str(),cancel,
                t.work_execution
            ],
            |r| r.get::<_, Option<String>>(0)
        )
        .optional()?
        .ok_or_else(|| invalid("decision_expired"))?
    );
    Ok(d)
}
pub(super) fn decide(t: &Turn, p: &Value) -> Result<Vec<Value>, RpcError> {
    let mut c = db(&t.core)?;
    let tx = c.transaction()?;
    let d = verify_decision(&tx, t, p, false)?;
    let stop=work::cancellation(&tx,required(p,"groupId")?,d["participantId"].as_str(),p)?;
    let msgs = work::external_action(&tx, &d, p)?;
    tx.commit()?;
    if !msgs.is_empty() && let Some(turn) = stop {
        turn.cancel(&t.core);
    }
    Ok(msgs)
}
// The source step's grant can be handed off (step_ended) or renewed under the
// same claim while its delegated child groups keep working. Only the exact
// same assignment, member and instance may use that continuation branch.
fn delegation_still_authorized(c: &Connection, id: &str) -> Result<Option<bool>, RpcError> {
    Ok(c.query_row(
        "SELECT e.revoked IS NULL
        AND (
          d.source = '@caller'
          OR EXISTS(
            SELECT 1
            FROM group_work w
            WHERE w.sid = d.source
              AND w.execution = d.execution
              AND w.state = 'active'
              AND w.execution IN (SELECT execution FROM temp.usable_work_grants)
          )
          OR EXISTS(
            SELECT 1
            FROM work_grants g
            JOIN group_work w
              ON w.id = g.work
             AND w.sid = d.source
             AND w.runner = d.member
             AND w.state = 'active'
            JOIN work_grants cg
              ON cg.execution = w.execution
             AND cg.work = w.id
             AND cg.member = d.member
            WHERE g.execution = d.execution
              AND g.member = d.member
              AND g.same_instance = 1
              AND g.ended = 'step_ended'
              AND cg.same_instance = 1
              AND (
                cg.execution = g.execution
                OR (g.claim_seq IS NOT NULL AND cg.claim_seq = g.claim_seq)
              )
              AND (
                cg.execution IN (SELECT execution FROM temp.usable_work_grants)
                OR (
                  cg.ended = 'step_ended'
                  AND NOT EXISTS (
                    SELECT 1 FROM temp.work_cleanup_blocked b WHERE b.execution = cg.execution
                  )
                )
              )
              AND EXISTS(
                SELECT 1
                FROM group_tasks t
                WHERE t.group_id = d.source
                  AND t.client_send_id = d.source_send
                  AND t.status IN ('accepted', 'running')
              )
          )
        )
        FROM delegations d
        JOIN external_participants e ON e.id = d.participant
        WHERE d.id = ?
          AND d.status IN ('accepted', 'running')",
        [id],
        |r| r.get::<_, bool>(0),
    )
    .optional()?)
}

pub(super) fn supervise(core: Core, sid: String, id: String) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let state = db(&core).and_then(|c| delegation_still_authorized(&c, &id));
            match state {
                Ok(None) => break,
                Ok(Some(true)) => continue,
                Err(err) => eprintln!("delegation monitor {id}: {err}"),
                Ok(Some(false)) => {}
            }
            if let Err(err) = group::expire(&core, &sid, &id).await {
                eprintln!("delegation stop {id}: {err}")
            } else {
                break;
            }
        }
    });
}
fn same_repo_root(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let trimmed = s.trim().trim_end_matches(&['/', '\\'][..]).replace('\\', "/");
        #[cfg(windows)]
        {
            trimmed.to_ascii_lowercase()
        }
        #[cfg(not(windows))]
        {
            trimmed
        }
    };
    norm(a) == norm(b)
}

fn verify_workspace_manage_auth(t: &Turn, target: &str) -> Result<(), RpcError> {
    let c = db(&t.core)?;
    authority(&c, t)?;
    let mid = t.member().ok_or_else(|| invalid("member_required"))?;
    participation::access(&c, &t.sid, mid, target, "read")?;
    participation::access(&c, &t.sid, mid, target, "send")?;
    participation::access(&c, &t.sid, mid, target, "delegate")?;
    let enabled: bool = c
        .query_row(
            "SELECT workspace_isolation_enabled FROM sessions WHERE id=?",
            [&t.sid],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !enabled {
        return Err(invalid(
            "workspace_isolation_disabled: 当前群未开启隔离开发子群模式（workspaceIsolationEnabled）",
        ));
    }
    let parent_ws = store::group_parent_source_root(&c, &t.sid)?.ok_or_else(|| {
        invalid("workspace_required: 当前统筹群未绑定有效工作目录")
    })?;
    let rec = store::group_workspace_record(&c, target)?.ok_or_else(|| {
        invalid(format!("workspace_not_isolated: 群 \"{target}\" 未绑定隔离工作区"))
    })?;
    drop(c);
    let parent_root = store::resolve_git_source_root(&parent_ws)?;
    if !same_repo_root(&parent_root, &rec.source_root) {
        return Err(invalid(
            "source_repo_mismatch: 目标隔离子群不属于当前统筹群对应的源仓库",
        ));
    }
    Ok(())
}

fn workspace_status(t: &Turn, p: &Value) -> RpcResult {
    let target = required(p, "groupId")?;
    {
        let c = db(&t.core)?;
        access(&c, t, p, "read")?;
    }
    store::group_workspace_status(&t.core, &json!({"groupId": target}), false)
}

fn workspace_merge(t: &Turn, p: &Value) -> RpcResult {
    let target = required(p, "groupId")?;
    verify_workspace_manage_auth(t, target)?;
    let mut args = json!({"groupId": target});
    if let Some(msg) = opt(p, "commitMessage")? {
        args["commitMessage"] = json!(msg);
    }
    store::merge_group_workspace(&t.core, &args, false)
}

fn workspace_reclaim(t: &Turn, p: &Value) -> RpcResult {
    let target = required(p, "groupId")?;
    verify_workspace_manage_auth(t, target)?;
    // Agent side ALWAYS hardcodes `force: false` — never lets model force-delete dirty trees.
    let mut args = json!({"groupId": target, "force": false});
    if let Some(b) = p.get("deleteBranch").and_then(Value::as_bool) {
        args["deleteBranch"] = json!(b);
    }
    if let Some(b) = p.get("archiveGroup").and_then(Value::as_bool) {
        args["archiveGroup"] = json!(b);
    }
    store::reclaim_group_workspace(&t.core, &args, false)
}

pub(super) async fn tool(t: &Turn, call: &Value) -> RpcResult {
    let name = required(call, "name")?;
    let p = &call["input"];
    let keys = match name {
        "group_create_child" => {
            "title members clientRequestId ownerKind shareWorkspace workspaceMode baseRef branch"
        }
        "group_external_send" => {
            "groupId text clientRequestId previousRequestId tasks recipientIds continueWork updatedAt"
        }
        "group_external_read" => "groupId requestId afterSeq limit waitMs",
        "group_external_decide" => "groupId requestId id updatedAt action reason acceptance",
        "group_workspace_status" => "groupId",
        "group_workspace_merge" => "groupId commitMessage",
        "group_workspace_reclaim" => "groupId deleteBranch archiveGroup",
        _ => return Err(invalid("invalid_tool")),
    };
    let mut entry = origin(t, p);
    entry["callId"] = call["id"].clone();
    let result = if p
        .as_object()
        .is_none_or(|o| o.keys().any(|k| !keys.split_whitespace().any(|x| x == k)))
    {
        Err(invalid("reserved_identity_or_unknown_parameter"))
    } else {
        match name {
            "group_create_child" => create(t, p),
            "group_external_send" => group::incoming(t, p).await,
            "group_external_read" => wait(t, call).await,
            "group_workspace_status" => workspace_status(t, p),
            "group_workspace_merge" => workspace_merge(t, p),
            "group_workspace_reclaim" => workspace_reclaim(t, p),
            _ => group::decision(t, p).await,
        }
    };
    if let Ok(v) = &result {
        if v["groupId"].is_string() {
            entry["groupId"] = v["groupId"].clone();
        }
        entry["requestId"] = v["requestId"].clone();
    }
    // Persist only a stable error code. Provider text and private paths stay local.
    let decision = match &result {
        Ok(_) => "allowed".to_owned(),
        Err(err) => {
            let code = err.message.split(':').next().unwrap_or_default();
            if !code.is_empty()
                && code.len() <= 64
                && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                format!("denied:{code}")
            } else {
                "denied".to_owned()
            }
        }
    };
    admin::audit(&*db(&t.core)?, &entry, name, &decision)?;
    Ok(json!({"ok":true,"content":result?.to_string()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_read_allows_same_parent_readonly_reviewer_and_blocks_cross_parent_caller_or_revoked() {
        let root = std::env::temp_dir().join(format!("aa-cross-read-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let conn = db(&core).unwrap();
        let now = now_ms();

        // Seed parent group A, another parent group B, and child group C.
        for (sid, title) in [("parent-a", "统筹群A"), ("parent-b", "统筹群B"), ("child-c", "子群C")] {
            conn.execute(
                "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at) VALUES(?1,?2,'group','general',?3,?3)",
                params![sid, title, now],
            )
            .unwrap();
        }
        // Participants on child-c:
        // - p-owner: parent-a owner (read/send/delegate)
        // - p-rev: parent-a sibling reviewer (read-only, after_seq = 1)
        // - p-other: parent-b member (read-only)
        // - p-indep: @caller independent participant (read-only)
        // - p-noread: parent-a member without read right
        conn.execute(
            "INSERT INTO independent_callers(id,name,created) VALUES('caller-1','外部独立',?1)",
            params![now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
             VALUES
             ('p-owner','child-c','parent-a','m-owner','统筹群主',1,1,1,0),
             ('p-rev','child-c','parent-a','m-rev','审查员',1,0,0,1),
             ('p-other','child-c','parent-b','m-other','异父审查员',1,0,0,0),
             ('p-indep','child-c','@caller','caller-1','外部独立',1,0,0,0),
             ('p-noread','child-c','parent-a','m-noread','无读权',0,0,0,0)",
            [],
        )
        .unwrap();

        // Seed delegation from p-owner to child-c and two public messages (seq 1 before reviewer after_seq, seq 2 after).
        conn.execute(
            "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
             VALUES('req-1','parent-a','m-owner','ck-1','fp-1','send','child-c','p-owner','t-send-1',1,'completed',?1)",
            params![now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at,author)
             VALUES
             ('msg-1','child-c',1,'assistant','授权前消息','public',?1,'m-coder'),
             ('msg-2','child-c',2,'assistant','子群交付正文','public',?1,'m-coder')",
            params![now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
             VALUES('child-c','t-send-1','group','fp-1',1,'accepted')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref)
             VALUES
             ('child-c','t-send-1','publicMessages','1'),
             ('child-c','t-send-1','publicMessages','2')",
            [],
        )
        .unwrap();

        // 1. Same-parent read-only reviewer can read by requestId, respects after_seq=1, and receives empty work list.
        let rev_access = participation::access(&conn, "parent-a", "m-rev", "child-c", "read").unwrap();
        let rev_res = public_read(
            &conn,
            &rev_access,
            &json!({"groupId": "child-c", "requestId": "req-1"}),
            false,
            false,
        )
        .unwrap();
        assert_eq!(rev_res["status"], "completed");
        assert_eq!(rev_res["work"], json!([]));
        let msgs = rev_res["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["seq"], 2);
        assert_eq!(msgs[0]["text"], "子群交付正文");

        // 2. Delegation owner can still read by requestId.
        let owner_access = participation::access(&conn, "parent-a", "m-owner", "child-c", "read").unwrap();
        let owner_res = public_read(
            &conn,
            &owner_access,
            &json!({"groupId": "child-c", "requestId": "req-1"}),
            false,
            false,
        )
        .unwrap();
        assert_eq!(owner_res["status"], "completed");
        assert_eq!(owner_res["messages"].as_array().unwrap().len(), 2);

        // 3. Cross-parent member is denied with invalid_reference.
        let other_access = participation::access(&conn, "parent-b", "m-other", "child-c", "read").unwrap();
        assert_eq!(
            public_read(
                &conn,
                &other_access,
                &json!({"groupId": "child-c", "requestId": "req-1"}),
                false,
                false,
            )
            .unwrap_err()
            .message,
            "invalid_reference"
        );

        // 4. Independent @caller participant is denied with invalid_reference.
        let indep_access = participation::access(&conn, "@caller", "caller-1", "child-c", "read").unwrap();
        assert_eq!(
            public_read(
                &conn,
                &indep_access,
                &json!({"groupId": "child-c", "requestId": "req-1"}),
                false,
                false,
            )
            .unwrap_err()
            .message,
            "invalid_reference"
        );

        // 5. Missing read permission is denied by access().
        assert_eq!(
            participation::access(&conn, "parent-a", "m-noread", "child-c", "read")
                .unwrap_err()
                .message,
            "permission_denied"
        );

        // 6. Revoking the sender denies same-parent sibling reviewer lookup.
        conn.execute("UPDATE external_participants SET revoked=?1 WHERE id='p-owner'", params![now])
            .unwrap();
        assert_eq!(
            public_read(
                &conn,
                &rev_access,
                &json!({"groupId": "child-c", "requestId": "req-1"}),
                false,
                false,
            )
            .unwrap_err()
            .message,
            "invalid_reference"
        );

        // 7. Restoring sender and revoking the caller denies both access() and public_read().
        conn.execute("UPDATE external_participants SET revoked=NULL WHERE id='p-owner'", [])
            .unwrap();
        conn.execute("UPDATE external_participants SET revoked=?1 WHERE id='p-rev'", params![now])
            .unwrap();
        assert_eq!(
            participation::access(&conn, "parent-a", "m-rev", "child-c", "read")
                .unwrap_err()
                .message,
            "participant_unavailable"
        );
        assert_eq!(
            public_read(
                &conn,
                &rev_access,
                &json!({"groupId": "child-c", "requestId": "req-1"}),
                false,
                false,
            )
            .unwrap_err()
            .message,
            "invalid_reference"
        );

        drop(conn);
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn reset_handoff_fixture(c: &Connection) {
        c.execute_batch(
            "DELETE FROM temp.work_cleanup_blocked;
             DELETE FROM work_grants;
             DELETE FROM group_work;
             DELETE FROM delegations;
             DELETE FROM send_receipts;
             DELETE FROM external_participants;
             DELETE FROM independent_callers;
             DELETE FROM group_members;
             DELETE FROM sessions;",
        )
        .unwrap();
        let now = now_ms();
        c.execute(
            "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at,owner_member_id)
             VALUES('parent','统筹群','group','general',?1,?1,'m-owner')",
            params![now],
        )
        .unwrap();
        c.execute(
            "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at)
             VALUES('child','子群','group','general',?1,?1)",
            params![now],
        )
        .unwrap();
        c.execute(
            "INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
             VALUES('m-owner','parent','统筹群主','general',1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
             VALUES('p-owner','child','parent','m-owner','统筹群主',1,1,1,0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
             VALUES('parent','send-parent','group','fp-parent',1,'accepted'),
                   ('child','send-child','group','fp-child',1,'accepted')",
            [],
        )
        .unwrap();
        c.execute(
            "UPDATE group_tasks SET status='running' WHERE group_id='parent' AND client_send_id='send-parent'",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
             VALUES('W1','parent','并行子群任务','m-owner','active','m-owner','exec-1',?1)",
            params![now],
        )
        .unwrap();
        c.execute(
            "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,ended,started_at,ended_at)
             VALUES('exec-1','W1','m-owner',5,'scope-1','step-1',0,1,'step_ended',?1,?1)",
            params![now],
        )
        .unwrap();
        c.execute(
            "INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
             VALUES('req-1','parent','m-owner','send-parent','exec-1','ck-1','fp-1','send','child','p-owner','send-child',1,'accepted',?1)",
            params![now],
        )
        .unwrap();
        c.execute(
            "UPDATE group_tasks SET status='running' WHERE group_id='child' AND client_send_id='send-child'",
            [],
        )
        .unwrap();
    }

    #[test]
    fn delegation_survival_covers_handoff_renewal_and_termination_guards() {
        let root = std::env::temp_dir().join(format!("aa-cross-supervise-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let c = db(&core).unwrap();
        reset_handoff_fixture(&c);
        // 1. 正常交棒（step_ended）+ 父链 running：在途子群继续存活。
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(true));
        // 2. 群主 continueWork 以同 claim_seq 续签新 execution 期间继续存活。
        let now = now_ms();
        c.execute(
            "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,started_at)
             VALUES('exec-2','W1','m-owner',5,'scope-2','step-2',1,1,?1)",
            params![now],
        )
        .unwrap();
        c.execute("UPDATE group_work SET execution='exec-2' WHERE id='W1'", []).unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(true));
        // 续签后的新执行步再次正常结束（step_ended）仍存活；清理阻塞则不存活。
        c.execute(
            "UPDATE work_grants SET live=0,ended='step_ended',ended_at=?1 WHERE execution='exec-2'",
            params![now],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(true));
        c.execute(
            "INSERT INTO temp.work_cleanup_blocked(execution,sid,work,member,scope)
             VALUES('exec-2','parent','W1','m-owner','scope-2')",
            [],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        // 3. step_ended 后成员变更/移除导致 same_instance = 0：立即终止。
        reset_handoff_fixture(&c);
        c.execute(
            "UPDATE group_members SET template_name='changed' WHERE id='m-owner' AND group_session_id='parent'",
            [],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        // 4. 释放后重领产生新 claim_seq（以及尚未写入 claim_seq）都不再存活。
        reset_handoff_fixture(&c);
        c.execute(
            "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,started_at)
             VALUES('exec-2','W1','m-owner',NULL,'scope-2','step-2',1,1,?1)",
            params![now],
        )
        .unwrap();
        c.execute("UPDATE group_work SET execution='exec-2' WHERE id='W1'", []).unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        c.execute("UPDATE work_grants SET claim_seq=9 WHERE execution='exec-2'", []).unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        // 5. 父链已 completed / failed 立即终止；accepted 仍允许。
        reset_handoff_fixture(&c);
        c.execute(
            "UPDATE group_tasks SET status='accepted' WHERE group_id='parent' AND client_send_id='send-parent'",
            [],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(true));
        for status in ["completed", "failed"] {
            c.execute(
                "UPDATE group_tasks SET status=?1 WHERE group_id='parent' AND client_send_id='send-parent'",
                params![status],
            )
            .unwrap();
            assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        }
        // 6. ended = cancelled / core_restarted 等异常终止立即失效。
        reset_handoff_fixture(&c);
        for ended in ["cancelled", "core_restarted", "failed", "revoked"] {
            c.execute(
                "UPDATE work_grants SET ended=?1 WHERE execution='exec-1'",
                params![ended],
            )
            .unwrap();
            assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        }
        // 7. 父工单完成/脱离 active 立即终止。
        reset_handoff_fixture(&c);
        c.execute("UPDATE group_work SET state='done' WHERE id='W1'", []).unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        // 8. 参与关系撤销立即终止，@caller 放行。
        reset_handoff_fixture(&c);
        c.execute(
            "UPDATE external_participants SET revoked=?1 WHERE id='p-owner'",
            params![now],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), Some(false));
        reset_handoff_fixture(&c);
        c.execute(
            "INSERT INTO independent_callers(id,name,created) VALUES('caller-1','外部独立',?1)",
            params![now],
        )
        .unwrap();
        c.execute(
            "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
             VALUES('p-caller','child','@caller','caller-1','外部独立',1,1,1,0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO delegations(id,source,member,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
             VALUES('req-caller','@caller','caller-1','ck-c','fp-c','send','child','p-caller','send-caller',1,'accepted',?1)",
            params![now],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-caller").unwrap(), Some(true));
        c.execute(
            "UPDATE external_participants SET revoked=?1 WHERE id='p-caller'",
            params![now],
        )
        .unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-caller").unwrap(), Some(false));
        // 已结束或不存在的委托不再被监管循环处理；同时核对 cross::live() 与之保持同源一致。
        reset_handoff_fixture(&c);
        drop(c);
        let mut child_turn = Turn::begin(
            &core,
            "child",
            json!({"mode":"reaction","memberId":"m-child","requestId":"req-1","stepId":"cs-1"}),
        )
        .unwrap();
        let c = db(&core).unwrap();
        assert!(live(&c, &child_turn).is_ok());
        c.execute(
            "UPDATE external_participants SET revoked=?1 WHERE id='p-owner'",
            params![now],
        )
        .unwrap();
        assert_eq!(live(&c, &child_turn).unwrap_err().message, "delegation_expired");
        child_turn.lease["requestId"] = json!("ordinary-send-id");
        assert!(live(&c, &child_turn).is_ok());
        drop(c);
        child_turn.finish();

        let c = db(&core).unwrap();
        reset_handoff_fixture(&c);
        c.execute("UPDATE delegations SET status='completed' WHERE id='req-1'", []).unwrap();
        assert_eq!(delegation_still_authorized(&c, "req-1").unwrap(), None);
        assert_eq!(delegation_still_authorized(&c, "missing").unwrap(), None);
        drop(c);
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn group_external_read_auto_wake_and_repeat_zero_wait_suppression() {
        let root = std::env::temp_dir().join(format!("aa-cross-poll-{}", new_id()));
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let now = now_ms();
        let (owner_rev, rev_rev) = {
            let c = db(&core).unwrap();
            for (sid, title, owner_id) in [
                ("parent", "统筹群", Some("m-owner")),
                ("child", "子群", Some("p-owner")),
            ] {
                c.execute(
                    "INSERT INTO sessions(id,title,kind,agent_type,created_at,updated_at,owner_member_id)
                     VALUES(?1,?2,'group','general',?3,?3,?4)",
                    params![sid, title, now, owner_id],
                )
                .unwrap();
            }
            c.execute(
                "INSERT INTO group_members(id,group_session_id,name,template_name,created_at)
                 VALUES('m-owner','parent','统筹群主','general',1),
                       ('m-rev','parent','审查员','general',2)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO external_participants(id,target,source,member,name,can_read,can_send,can_delegate,after_seq)
                 VALUES('p-owner','child','parent','m-owner','统筹群主',1,1,1,0),
                       ('p-rev','child','parent','m-rev','审查员',1,0,0,0)",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
                 VALUES('child','t-send-1','group','fp-1',1,'accepted')",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO delegations(id,source,member,source_send,execution,client_key,fingerprint,operation,target,participant,target_send,trigger_seq,status,created)
                 VALUES('req-1','parent','m-owner','p-send-1','exec-owner','ck-1','fp-1','send','child','p-owner','t-send-1',1,'running',?1)",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO messages(id,session_id,seq,role,content,visibility,created_at,author)
                 VALUES('m1','child',1,'assistant','进度1','public',?1,'c1'),
                       ('m2','child',2,'assistant','进度2','public',?1,'c1')",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref)
                 VALUES('child','t-send-1','publicMessages','1'),
                       ('child','t-send-1','publicMessages','2')",
                [],
            )
            .unwrap();
            c.execute(
                "INSERT INTO group_work(id,sid,title,publisher,state,runner,execution,updated)
                 VALUES('W-owner','parent','统筹','m-owner','active','m-owner','exec-owner',?1),
                       ('W-rev','parent','审查','m-owner','active','m-rev','exec-rev',?1)",
                params![now],
            )
            .unwrap();
            c.execute(
                "INSERT INTO work_grants(execution,work,member,claim_seq,scope,step,live,same_instance,started_at)
                 VALUES('exec-owner','W-owner','m-owner',1,'scope-p','step-o',1,1,?1),
                       ('exec-rev','W-rev','m-rev',2,'scope-p','step-r',1,1,?1)",
                params![now],
            )
            .unwrap();
            let roster = group::roster(&c, "parent").unwrap();
            let o = roster.iter().find(|m| m.id == "m-owner").unwrap().revision.clone();
            let r = roster.iter().find(|m| m.id == "m-rev").unwrap().revision.clone();
            (o, r)
        };

        let mut owner_turn = Turn::begin(
            &core,
            "parent",
            json!({"mode":"owner","memberId":"m-owner","configRevision":owner_rev,"requestId":"scope-p","stepId":"step-o","clientSendId":"p-send-1"}),
        )
        .unwrap();
        owner_turn.work_execution = Some("exec-owner".into());

        let mut rev_turn = Turn::begin(
            &core,
            "parent",
            json!({"mode":"reaction","memberId":"m-rev","configRevision":rev_rev,"requestId":"scope-p","stepId":"step-r","clientSendId":"p-send-1"}),
        )
        .unwrap();
        rev_turn.work_execution = Some("exec-rev".into());

        // 1. Same-parent read-only reviewer does NOT receive autoWakeOnTerminal.
        let rev_call = json!({"id":"rev-1","name":"group_external_read","input":{"groupId":"child","requestId":"req-1","limit":1}});
        let rev_res = wait(&rev_turn, &rev_call).await.unwrap();
        assert_eq!(rev_res["status"], "running");
        assert!(rev_res.get("autoWakeOnTerminal").is_none(), "{rev_res}");

        // 2. Origin sender 1st zero-wait call returns immediately with autoWakeOnTerminal=true (even with hasMore=true).
        let call1 = json!({"id":"own-1","name":"group_external_read","input":{"groupId":"child","requestId":"req-1","limit":1}});
        let t0 = tokio::time::Instant::now();
        let res1 = wait(&owner_turn, &call1).await.unwrap();
        assert!(t0.elapsed() < Duration::from_millis(800), "first call must not throttle");
        assert_eq!(res1["status"], "running");
        assert_eq!(res1["hasMore"], true);
        assert_eq!(res1["autoWakeOnTerminal"], true);
        assert!(res1.get("unchanged").is_none(), "{res1}");

        // 3. Origin sender 2nd zero-wait call on identical unchanged state (even with hasMore=true)
        //    sleeps ~1500ms and writes both autoWakeOnTerminal and unchanged BEFORE saving receipt.
        let call2 = json!({"id":"own-2","name":"group_external_read","input":{"groupId":"child","requestId":"req-1","limit":1}});
        let t1 = tokio::time::Instant::now();
        let res2 = wait(&owner_turn, &call2).await.unwrap();
        assert!(
            t1.elapsed() >= Duration::from_millis(1300),
            "repeat unchanged zero-wait should wait ~1500ms, got {:?}",
            t1.elapsed()
        );
        assert_eq!(res2["autoWakeOnTerminal"], true);
        assert_eq!(res2["unchanged"], true);
        let saved_body: String = db(&core)
            .unwrap()
            .query_row(
                "SELECT body FROM tool_deliveries WHERE call_id='own-2' AND tool='group_external_read'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let saved_json: Value = serde_json::from_str(&saved_body).unwrap();
        assert_eq!(saved_json["autoWakeOnTerminal"], true);
        assert_eq!(saved_json["unchanged"], true);

        // 4. 3rd zero-wait call exits early when child transitions to terminal during the 1500ms window.
        let core_bg = core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(220)).await;
            db(&core_bg)
                .unwrap()
                .execute("UPDATE delegations SET status='completed' WHERE id='req-1'", [])
                .unwrap();
        });
        let call3 = json!({"id":"own-3","name":"group_external_read","input":{"groupId":"child","requestId":"req-1","limit":1}});
        let t2 = tokio::time::Instant::now();
        let res3 = wait(&owner_turn, &call3).await.unwrap();
        assert!(
            t2.elapsed() < Duration::from_millis(1200),
            "state change should wake early, got {:?}",
            t2.elapsed()
        );
        assert_eq!(res3["status"], "completed");
        assert!(res3.get("autoWakeOnTerminal").is_none(), "{res3}");
        assert!(res3.get("unchanged").is_none(), "{res3}");

        owner_turn.finish();
        rev_turn.finish();
        crate::native::chat::forget("parent");
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }
}
