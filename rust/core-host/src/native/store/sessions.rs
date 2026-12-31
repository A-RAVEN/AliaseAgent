use super::super::{chat, tools::contexts};
use super::*;

pub(super) async fn delete(core: &Core, method: &str, p: &Value) -> RpcResult {
    let group = method == "group.delete";
    let id = text(p, if group { "groupId" } else { "sessionId" })?;
    {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        let session = get(&db, id)?;
        cross::check_delete(&db, id)?;
        workspace_isolation::require_not_active_for_delete(&db, id)?;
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
        chat::forget_deleted(core, child).await;
    }
    chat::forget_deleted(core, id).await;
    Ok(result)
}

pub(super) async fn edit_member(core: &Core, method: &str, p: &Value) -> RpcResult {
    edit(core, method, p, false).await
}

async fn edit(core: &Core, method: &str, p: &Value, solo: bool) -> RpcResult {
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
        check_stopping(&db, id)?;
        if solo && sole_member(&db, id)? != member {
            return Err(invalid("唯一成员已变更"));
        }
        members::prepare(&db, &cfg, &group, method, p)?;
        idle
    };
    contexts::dispose(core, id, Some(member)).await?;
    handle(core, method, p)
}

pub(super) async fn switch_template(core: &Core, p: &Value) -> RpcResult {
    let id = text(p, "sessionId")?;
    let name = text(p, "templateName")?;
    let member = {
        let db = core.db.lock().map_err(|_| internal("数据库锁不可用"))?;
        if get(&db, id)?["kind"] == "group" {
            Some(sole_member(&db, id)?)
        } else {
            None
        }
    };
    let Some(member) = member else {
        return handle(core, "session.switchTemplate", p);
    };
    if optional(p, "expectedMemberId")?.is_some_and(|expected| expected != member) {
        return Err(invalid("唯一成员已变更"));
    }
    let mut params = json!({"groupId":id,"memberId":member,"templateName":name});
    if let Some(revision) = p.get("expectedRevision") {
        params["expectedRevision"] = revision.clone();
    }
    let result = edit(core, "group.member.update", &params, true).await?;
    Ok(
        json!({"sessionId":id,"templateName":name,"agentType":name,"promptSnapshotRetained":result["promptSnapshotRetained"]}),
    )
}

pub(super) fn handle(core: &Core, method: &str, p: &Value) -> RpcResult {
    if matches!(method, "group.create" | "session.create" | "group.update")
        && [
            "parentGroupId",
            "sourceMemberId",
            "sourceGroupId",
            "participantId",
            "ownerKind",
            "externalParticipants",
            "parentSessionId",
        ]
        .iter()
        .any(|k| p.get(*k).is_some())
    {
        return Err(invalid("请使用专用的群关系接口"));
    }
    let cfg = match method {
        "session.create"
        | "group.create"
        | "group.create.status"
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
        "session.list" | "group.list" => return list(core, &db, &cfg, method == "group.list", p),
        "group.archive" | "group.restore" => return archive(core, &mut db, method, p),
        "session.create" | "group.create" | "group.create.status" => {
            return create(
                core,
                &mut db,
                &cfg,
                p,
                method.starts_with("group."),
                method == "group.create.status",
            );
        }
        _ => {}
    }
    let group_method = method.starts_with("group.");
    let id = text(p, if group_method { "groupId" } else { "sessionId" })?;
    let session = get(&db, id)?;
    let group = session["kind"] == "group";
    let notes_only = method == "group.update"
        && p.get("commonNotes").is_some()
        && [
            "ownerMemberId",
            "reactionsEnabled",
            "parallelEnabled",
            "maxRounds",
            "sharedFragments",
            "loadWorkspaceInstructions",
        ]
        .iter()
        .all(|k| p.get(*k).is_none());
    let _exclusive = if !notes_only
        && matches!(
            method,
            "group.member.add"
                | "group.update"
                | "session.setWorkspace"
                | "group.setWorkspace"
                | "session.switchTemplate"
        ) {
        if core.is_busy(id) {
            return Err(invalid("busy: 等待当前工作结束"));
        }
        check_stopping(&db, id)?;
        Some(chat::idle(id)?)
    } else {
        None
    };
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
            messages::wire_page(method, p, page)
        }
        "tool.detail" => {
            let call = messages::detail(&db, p, id, group)?;
            drop(db);
            messages::wire_page(method, p, call)
        }
        "session.delete" | "group.delete" => {
            busy()?;
            cross::check_delete(&db, id)?;
            workspace_isolation::require_not_active_for_delete(&db, id)?;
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
                "UPDATE sessions SET title=?,updated_at=?,auto_title=0 WHERE id=?",
                params![title, now_ms(), id],
            )?;
            let result = get(&db, id)?;
            event(core, id, "session.title", json!({"title":result["title"]}));
            Ok(json!({"session":result}))
        }
        "session.setWorkspace" | "group.setWorkspace" => {
            if group && !group_method {
                sole_member(&db, id)?;
            } else if group != group_method {
                return Err(invalid("组的工作路径请用 group.setWorkspace"));
            }
            let path =
                workspace(text(p, "workspace")?)?.ok_or_else(|| invalid("工作路径不能为空"))?;
            workspace_isolation::require_not_active_for_rebind(&db, id)?;
            busy()?;
            let commit = || {
                db.execute_batch("SAVEPOINT set_workspace_rebind")?;
                let res = (|| -> Result<(), RpcError> {
                    if db.execute(
                        "UPDATE sessions SET workspace=? WHERE id=?",
                        params![path, id],
                    )? != 1
                    {
                        return Err(invalid("未更新到唯一工作路径"));
                    }
                    workspace_isolation::clear_reclaimed_on_rebind(&db, id)?;
                    Ok(())
                })();
                match res {
                    Ok(()) => {
                        db.execute_batch("RELEASE SAVEPOINT set_workspace_rebind")?;
                        Ok(())
                    }
                    Err(err) => {
                        let _ = db.execute_batch(
                            "ROLLBACK TO SAVEPOINT set_workspace_rebind; RELEASE SAVEPOINT set_workspace_rebind",
                        );
                        Err(err)
                    }
                }
            };
            if group && session["workspace"] != path {
                chat::change_workspace(core, id, commit)?;
            } else {
                commit()?;
            }
            let row = get(&db, id)?;
            if group {
                settings_event(core, id);
                if group_method {
                    Ok(json!({"group":row}))
                } else {
                    Ok(json!({"session":row}))
                }
            } else {
                Ok(json!({"session":row}))
            }
        }
        "session.switchTemplate" => {
            if group {
                return Err(invalid("请指定成员修改模板"));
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
                let m = members::get(&db, &cfg, id, &sole_member(&db, id)?)?;
                let name = field(&m, "template");
                let t = template(&cfg, name)?;
                templates::effective(&cfg, t, &m["overrides"])?;
                let yes = !templates::external(&cfg, t)
                    && t["input_modalities"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|x| x == "image"));
                return Ok(json!({"templateName":name,"imagesSupported":yes}));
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
        "group.update" => {
            require_active(&db, id)?;
            update_group(core, &mut db, id, &session, p)
        }
        "group.view" => {
            let member = text(p, "memberId")?;
            let m = members::get(&db, &cfg, id, member)?;
            let mut out = json!({"groupId":id,"memberId":member,"snapshot":null});
            if let Some(kind) =
                templates::external_kind(&cfg, &cfg["agent_types"][field(&m, "template")])
            {
                out["external"] = json!(true);
                out["note"] = json!(if kind == "antigravity" {
                    "上下文由 Antigravity CLI 原生会话管理，不显示占用环。原生会话丢失后无法恢复更早的历史。"
                } else {
                    "上下文由 Codex 原生 thread 管理：本视图不显示占用环；thread 丢失后更早的 native 历史不可恢复。"
                });
            } else if !m["removedAt"].is_null() {
                out["note"]=json!("成员已移除，原记录仍保留");
            } else if let Some(mut v) = chat::history::snapshot_at(&db,id,member,p["attemptId"].as_str(),None)? {
                if p["compact"] == true {
                    messages::compact_snapshot(&mut v, id, Some(member));
                }
                out["snapshot"] = v;
            } else if m["removedAt"].is_null() {
                if p["attemptId"].is_string(){return Err(invalid("未找到该成员的请求原件"));}
                out["lastUsage"] = chat::last_usage(&db, id, member)?;
                if !out["lastUsage"].is_null() {out["historyGap"]=json!(true);}
            }
            if out["external"] != true && m["removedAt"].is_null() {
                let name = field(&m, "template");
                let current = compaction::snapshot(&cfg, name, &cfg["agent_types"][name]);
                if let Err(reason) = &current {
                    out["compactionWarning"] = json!(reason);
                }
                let version = current
                    .ok()
                    .flatten()
                    .map(|s| s.version)
                    .unwrap_or_else(|| "builtin".into());
                let mut recent = vec![];
                for level in [1, 2] {
                    let raw: Option<String> = db
                        .query_row(
                            "SELECT json_extract(summary_json,'$.generation') FROM summary_nodes
                        WHERE session_id=? AND member_id=? AND level=? AND source_proof IS NOT NULL
                        ORDER BY id DESC LIMIT 1",
                            params![id, member, level],
                            |r| r.get(0),
                        )
                        .optional()?
                        .flatten();
                    if let Some(raw) = raw {
                        let mut info: Value = serde_json::from_str(&raw)?;
                        info["currentVersion"] = json!(version);
                        recent.push(info);
                    }
                }
                if !recent.is_empty() {
                    out["recentCompactions"] = json!(recent);
                }
                let last_compaction = db
                    .query_row(
                        "SELECT attempt_id, status, record FROM gateway_attempts
                         WHERE session_id=?1 AND member_id=?2
                           AND json_extract(record,'$.purpose') IN ('l1','l2')
                         ORDER BY ordinal DESC LIMIT 1",
                        params![id, member],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                            ))
                        },
                    )
                    .optional()?;
                if let Some((attempt_id, status, raw)) = last_compaction
                    && let Ok(v) = serde_json::from_str::<Value>(&raw)
                {
                    let outcome = v["compaction"]["outcome"].as_str();
                    let publish_error = v["compaction"]["publishError"].as_str();
                    let bad_outcome = matches!(
                        outcome,
                        Some(
                            "unsafe_tag"
                                | "invalid_identity"
                                | "empty"
                                | "forbidden_tool"
                                | "incomplete"
                                | "repair_failed"
                        )
                    );
                    if status != "completed" || bad_outcome || publish_error.is_some() {
                        let first_marker = if outcome == Some("unsafe_tag") {
                            db.query_row(
                                "SELECT json_extract(payload,'$.text') FROM compaction_parts
                                 WHERE session_id=?1 AND member_id=?2 AND attempt_id=?3 AND fingerprint=?4",
                                params![
                                    id,
                                    member,
                                    &attempt_id,
                                    v["compaction"]["fingerprint"].as_str()
                                ],
                                |r| r.get::<_, String>(0),
                            )
                            .optional()?
                            .map(|body| chat::first_marker_kind(&body))
                        } else {
                            None
                        };
                        out["compactionLastError"] = json!({
                            "attemptId": attempt_id,
                            "purpose": v["purpose"],
                            "status": status,
                            "outcome": outcome,
                            "reason": publish_error.or_else(|| v["reason"].as_str()),
                            "firstMarkerKind": first_marker,
                            "finishedAt": v["finishedAt"],
                        });
                    }
                }
            }
            out["sharedFragments"] = shared_fragments(&db, id)?;
            out["loadWorkspaceInstructions"] =
                json!(super::prompts::load_workspace_instructions(&db, id)?);
            workspace_isolation::decorate_view(&db, id, &mut out)?;
            out["workspaceIsolationEnabled"] = session["workspaceIsolationEnabled"].clone();
            if m["removedAt"].is_null() {
                // Every unremoved member, including the external executor branch,
                // reports the layers it loads. A load failure never breaks the view.
                // The view carries metadata only: bodies and host paths belong to
                // `prompt.layers.inspect` (local) and `prompt.read`.
                let (mut layers, hash) =
                    crate::native::chat::prompt_layers_for(core, id, Some(member), &db)
                        .unwrap_or_else(|_| (Vec::new(), String::new()));
                crate::native::chat::prompt_layers::summary_layers(&mut layers);
                out["promptLayers"] = json!(layers);
                out["promptLayersHash"] = json!(hash);
            }
            Ok(out)
        }
        "group.member.add" | "group.member.update" | "group.member.remove" => {
            if method != "group.member.add" {
                busy()?;
            }
            let result = members::modify(&mut db, &cfg, &session, method, p)?;
            chat::forget_prefixes(id);
            settings_event(core, id);
            Ok(result)
        }
        _ => Err(invalid("未知会话方法")),
    }
}

pub(super) fn check_stopping(db: &Connection, id: &str) -> Result<(), RpcError> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM group_work w JOIN work_grants g ON w.id=g.work WHERE w.sid=? AND (g.live=1 OR EXISTS(SELECT 1 FROM work_audit a WHERE a.execution=g.execution AND decision IN ('started','unknown'))))",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("busy: 工作仍在执行或等待核对停止"));
    }
    Ok(())
}
pub(super) fn sole_member(db: &Connection, id: &str) -> Result<String, RpcError> {
    db.query_row("SELECT id FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL
        AND EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND owner_member_id IS NOT NULL)
        AND (SELECT count(*) FROM group_members WHERE group_session_id=?1 AND removed_at IS NULL)=1",
        [id],|r|r.get(0)).optional()?.ok_or_else(||invalid("single_member_required: 请使用群聊的成员或工作区接口"))
}
/// All seven idle preconditions shared by `group.archive` and the restricted
/// `participant archive`. The returned guard keeps new sends out until the
/// archive row commits. Nothing here cancels, blocks or deletes anything.
pub(crate) fn archive_ready(
    core: &Core,
    db: &Connection,
    id: &str,
) -> Result<tokio::sync::OwnedRwLockWriteGuard<()>, RpcError> {
    if core.is_busy(id) {
        return Err(invalid("busy: 群正在运行，请等待结束后再归档"));
    }
    if !chat::running(id).is_empty() {
        return Err(invalid("busy: 群成员正在回答，请等待结束后再归档"));
    }
    let idle = chat::idle(id)?;
    // Paused steps live in the group chain; try_lock keeps this path non-blocking.
    chat::archive_idle(id)?;
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM work_cleanup_pending WHERE sid=?)",
        [id], |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("busy: 工作授权待清理，请先查询工作清单完成恢复再归档"));
    }
    check_stopping(db, id)?;
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM delegations WHERE (source=?1 OR target=?1)
            AND status IN ('accepted','running','stopping'))",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("busy: 该群仍有进行中的委托"));
    }
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions s WHERE s.parent_group_id=?1
            AND NOT EXISTS(SELECT 1 FROM session_archives a WHERE a.session_id=s.id))",
        [id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid("has_children: 请先归档或移走未归档的子群"));
    }
    Ok(idle)
}
pub(crate) fn archived_at(db: &Connection, id: &str) -> Result<Option<i64>, RpcError> {
    Ok(db
        .query_row(
            "SELECT archived_at FROM session_archives WHERE session_id=?",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?)
}
/// Soft archive: the session leaves the active list and frees its quota while
/// every message, summary and work original stays untouched.
pub(crate) fn archive_write(
    db: &Connection,
    id: &str,
    kind: &str,
    by: Option<&str>,
    at: i64,
) -> Result<(), RpcError> {
    db.execute(
        "INSERT INTO session_archives(session_id,archived_at,archived_by_kind,archived_by_id) VALUES(?,?,?,?)",
        params![id, at, kind, by],
    )?;
    Ok(())
}
/// `group.archive` / `group.restore`: the local management archive path.
fn archive(core: &Core, db: &mut Connection, method: &str, p: &Value) -> RpcResult {
    let id = text(p, "groupId")?;
    let session = get(db, id)?;
    if session["kind"] != "group" {
        return Err(invalid(format!("group_not_found: {id} 不是组会话")));
    }
    if method == "group.restore" {
        // Restoring never re-grants a revoked caller and ignores their quota.
        if db.execute("DELETE FROM session_archives WHERE session_id=?", [id])? == 0 {
            return Ok(json!({"groupId":id,"restored":true,"alreadyActive":true}));
        }
        event(core, id, "session.list.changed", json!({"restored":true}));
        return Ok(json!({"groupId":id,"restored":true,"alreadyActive":false}));
    }
    if let Some(at) = archived_at(db, id)? {
        return Ok(json!({"groupId":id,"archived":true,"archivedAt":at,"alreadyArchived":true}));
    }
    let _idle = archive_ready(core, db, id)?;
    if let Some(at) = archived_at(db, id)? {
        return Ok(json!({"groupId":id,"archived":true,"archivedAt":at,"alreadyArchived":true}));
    }
    let at = now_ms();
    archive_write(db, id, "user", None, at)?;
    event(core, id, "session.list.changed", json!({"archived":true}));
    Ok(json!({"groupId":id,"archived":true,"archivedAt":at,"alreadyArchived":false}))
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
        "parentGroupId":s("parent_group_id")?, "parentSessionId":s("parent_session_id")?, "kind":s("kind")?,
        "createdAt":n("created_at")?, "updatedAt":n("updated_at")?,
        "reactionsEnabled":r.get::<_,bool>("reactions_enabled")?,
        "parallelEnabled":r.get::<_,bool>("parallel_enabled")?,
        "workspaceIsolationEnabled":r.get::<_,bool>("workspace_isolation_enabled")?,
        "maxRounds":n("max_reaction_rounds")?, "workspace":s("workspace")?,
        "ownerMemberId":s("owner_member_id")?, "ownerRequired":s("kind")?.as_deref()==Some("group") && s("owner_member_id")?.is_none(),
        "overrides":s("overrides_json")?.and_then(|s|serde_json::from_str::<Value>(&s).ok()),
    }))
}

pub(super) fn get(db: &Connection, id: &str) -> RpcResult {
    let mut v = db
        .query_row("SELECT * FROM sessions WHERE id=?", [id], row)
        .optional()?
        .ok_or_else(|| invalid(format!("会话 \"{id}\" 不存在")))?;
    cross::decorate(db, &mut v)?;
    workspace_isolation::decorate(db, &mut v)?;
    Ok(v)
}

/// Decorated group row with its roster and notes, shared by `group.create`
/// replay and the restricted `participant create` receipt.
pub(crate) fn group_view(db: &Connection, cfg: &Value, id: &str) -> RpcResult {
    let mut row = get(db, id)?;
    row["members"] = members::list(db, cfg, id)?;
    row["commonNotes"] = json!(notes(db, id)?);
    row["sharedFragments"] = shared_fragments(db, id)?;
    row["loadWorkspaceInstructions"] = json!(super::prompts::load_workspace_instructions(db, id)?);
    Ok(row)
}

/// Ordered group-level shared fragments read back with their current names.
fn shared_fragments(db: &Connection, id: &str) -> RpcResult {
    let mut query = db.prepare(
        "SELECT g.scene_id,g.item_id,g.revision,r.content_json FROM prompt_group_fragments g
         LEFT JOIN prompt_revisions r ON r.item_id=g.item_id AND r.revision=g.revision
         WHERE g.session_id=?1 ORDER BY g.position",
    )?;
    let mut out = Vec::new();
    for row in query.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })? {
        let (scene, item, revision, raw) = row?;
        let mut value = json!({"sceneId":scene,"id":item,"revision":revision});
        if let Some(name) = raw
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .and_then(|c| c["name"].as_str().map(str::to_owned))
        {
            value["name"] = json!(name);
        }
        out.push(value);
    }
    Ok(Value::Array(out))
}

fn save_shared_fragments(
    tx: &Connection,
    id: &str,
    rows: &[(String, String, i64)],
) -> Result<(), RpcError> {
    tx.execute("DELETE FROM prompt_group_fragments WHERE session_id=?", [id])?;
    for (position, (scene, item, revision)) in rows.iter().enumerate() {
        tx.execute(
            "INSERT INTO prompt_group_fragments(session_id,position,scene_id,item_id,revision) VALUES(?,?,?,?,?)",
            params![id, position as i64, scene, item, revision],
        )?;
    }
    Ok(())
}

/// The group switch lives in `sessions.overrides_json`, where no member row
/// can overwrite it; other session overrides are preserved.
fn set_load_workspace(tx: &Connection, id: &str, value: bool) -> Result<(), RpcError> {
    let raw: Option<String> = tx
        .query_row("SELECT overrides_json FROM sessions WHERE id=?", [id], |r| r.get(0))
        .optional()?
        .flatten();
    let mut overrides = raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    overrides["loadWorkspaceInstructions"] = json!(value);
    tx.execute(
        "UPDATE sessions SET overrides_json=? WHERE id=?",
        params![overrides.to_string(), id],
    )?;
    Ok(())
}

fn list(core: &Core, db: &Connection, cfg: &Value, groups: bool, p: &Value) -> RpcResult {
    let flag = |key: &str| -> Result<bool, RpcError> {
        match &p[key] {
            Value::Null => Ok(false),
            Value::Bool(value) => Ok(*value),
            _ => Err(invalid(format!("{key} 必须是布尔值"))),
        }
    };
    let include_archived = flag("includeArchived")?;
    let archived_only = flag("archivedOnly")?;
    if include_archived && archived_only {
        return Err(invalid("includeArchived 与 archivedOnly 不能同时为 true"));
    }
    let visible = if archived_only {
        "AND EXISTS(SELECT 1 FROM session_archives a WHERE a.session_id=s.id)"
    } else if include_archived {
        ""
    } else {
        "AND NOT EXISTS(SELECT 1 FROM session_archives a WHERE a.session_id=s.id)"
    };
    let mut q=db.prepare(&format!("SELECT s.* FROM sessions s WHERE s.parent_session_id IS NULL AND (?1=0 OR s.kind='group') {visible} ORDER BY s.updated_at DESC"))?;
    let mut items = q
        .query_map([groups], row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let archived_count: i64 = db.query_row(
        "SELECT count(*) FROM sessions s WHERE s.parent_session_id IS NULL AND (?1=0 OR s.kind='group')
            AND EXISTS(SELECT 1 FROM session_archives a WHERE a.session_id=s.id)",
        [groups],
        |r| r.get(0),
    )?;

    let mut latest_seqs = std::collections::HashMap::<String, i64>::new();
    {
        let mut seq_q = db.prepare(
            "SELECT session_id, MAX(seq) FROM messages \
             WHERE visibility='public' AND seq IS NOT NULL \
               AND (trim(content) != '' OR attachments IS NOT NULL) \
             GROUP BY session_id",
        )?;
        let rows = seq_q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (sid, seq) = row?;
            latest_seqs.insert(sid, seq);
        }
    }

    let mut attention = std::collections::HashMap::<String, (bool, Option<String>)>::new();
    {
        let mut att_q = db.prepare(
            "SELECT t.group_id, t.client_send_id, t.status \
             FROM group_tasks t \
             JOIN (SELECT group_id, MAX(rowid) AS max_rowid FROM group_tasks GROUP BY group_id) latest \
               ON t.group_id = latest.group_id AND t.rowid = latest.max_rowid",
        )?;
        let rows = att_q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (gid, client_send_id, status) = row?;
            if status == "failed" {
                attention.insert(gid, (true, Some(client_send_id)));
            } else {
                attention.insert(gid, (false, None));
            }
        }
    }

    for g in &mut items {
        cross::decorate(db, g)?;
        workspace_isolation::decorate(db, g)?;
        let id = field(g, "id").to_owned();
        let is_grp = g["kind"] == "group";
        let busy = core.is_busy(&id);
        let runs = if is_grp { chat::running(&id) } else { Vec::new() };
        let running_count = if is_grp {
            if !runs.is_empty() {
                runs.len()
            } else {
                usize::from(busy)
            }
        } else {
            usize::from(busy)
        };
        let latest_public_seq = latest_seqs.get(&id).copied().unwrap_or(0);
        let (needs_attention, attention_key) = if is_grp {
            attention.get(&id).cloned().unwrap_or((false, None))
        } else {
            (false, None)
        };
        g["busy"] = json!(busy);
        g["runningCount"] = json!(running_count);
        g["latestPublicSeq"] = json!(latest_public_seq);
        g["needsAttention"] = json!(needs_attention);
        g["attentionKey"] = json!(attention_key);
        if groups {
            g["commonNotes"] = json!(notes(db, &id)?);
            g["members"] = members::list(db, cfg, &id)?;
            g["runningMemberId"] = json!(runs.first());
            g["runningMemberIds"] = json!(runs);
            g["sharedFragments"] = shared_fragments(db, &id)?;
            g["loadWorkspaceInstructions"] =
                json!(super::prompts::load_workspace_instructions(db, &id)?);
        }
    }
    if !groups {
        return Ok(json!({"sessions":items,"archivedCount":archived_count}));
    }
    Ok(json!({"groups":items,"archivedCount":archived_count}))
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
        .filter(|n| (1..=100).contains(n))
        .map(Some)
        .ok_or_else(|| invalid("maxRounds 必须是 1..100 的整数或 null"))
}

fn create(
    core: &Core,
    db: &mut Connection,
    cfg: &Value,
    p: &Value,
    group: bool,
    lookup: bool,
) -> RpcResult {
    use sha2::{Digest, Sha256};
    let tx = db.transaction()?;
    let request = if group {
        let key = optional(p, "clientRequestId")?;
        if key.is_some_and(|k| k.trim().is_empty() || k.len() > 256) {
            return Err(invalid("clientRequestId 不能为空或超过 256 字节"));
        }
        if let Some(input) = p.get("members") {
            let list = input
                .as_array()
                .ok_or_else(|| invalid("members 必须为数组"))?;
            if !list.is_empty() && key.is_none() {
                return Err(invalid("多人建群必须提供 clientRequestId"));
            }
        }
        key
    } else {
        None
    };
    let scope = optional(p, "_createScope")?.unwrap_or("local");
    let digest = request.map(|_| format!("{:x}", Sha256::digest(p.to_string())));
    if let (Some(key), Some(hash)) = (request, digest.as_ref()) {
        let previous = tx.query_row(
            "SELECT digest,group_id,member_ids FROM group_create_receipts WHERE scope=? AND request_id=?",
            params![scope,key], |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))
        ).optional()?;
        if let Some((saved, id, ids)) = previous {
            if &saved != hash {
                return Err(invalid(
                    "request_conflict: 同一 clientRequestId 的建群内容不同",
                ));
            }
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?)",
                [&id],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(invalid("group_deleted: 该请求创建的群已删除"));
            }
            let mut row = get(&tx, &id)?;
            row["members"] = members::list(&tx, cfg, &id)?;
            row["commonNotes"] = json!(notes(&tx, &id)?);
            row["sharedFragments"] = shared_fragments(&tx, &id)?;
            row["loadWorkspaceInstructions"] =
                json!(super::prompts::load_workspace_instructions(&tx, &id)?);
            let ids: Vec<String> =
                serde_json::from_str(&ids).map_err(|_| internal("建群记录无效"))?;
            return Ok(json!({"group":row,"initialMemberIds":ids,"replayed":true}));
        }
    }
    if lookup {
        if request.is_none() {
            return Err(invalid("核对建群结果需要原 clientRequestId"));
        }
        return Ok(json!({"found":false}));
    }
    let prepared = if group && !p["workspaceIsolation"].is_null() {
        let iso_req = workspace_isolation::parse_request(&p["workspaceIsolation"])?;
        if let Some(req) = iso_req {
            let source_path = workspace(optional(p, "workspace")?.unwrap_or(""))?.ok_or_else(
                || invalid("workspace_required: 创建隔离工作区需要指定源仓库工作路径"),
            )?;
            let title_hint = optional(p, "title")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("group");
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
    let effective_p = if let Some(ref wt) = prepared {
        let mut cloned = p.clone();
        cloned["workspace"] = json!(wt.workspace_path);
        cloned
    } else {
        p.clone()
    };
    let create_res: Result<Value, RpcError> = (|| {
        let mut result = create_in(&tx, cfg, &effective_p, group)?;
        if let Some(ref wt) = prepared {
            let group_id = field(&result["group"], "id").to_owned();
            wt.insert(&tx, &group_id)?;
            result["group"]["workspaceIsolation"] = json!({
                "mode": wt.mode,
                "state": "active",
                "branch": wt.branch,
                "baseRef": wt.base_ref,
                "sourceRoot": wt.source_root,
                "workspacePath": wt.workspace_path,
                "createdAt": wt.created_at,
                "reclaimedAt": null,
            });
        }
        if let (Some(key), Some(hash)) = (request, digest) {
            let row = &result["group"];
            let ids: Vec<_> = row["members"]
                .as_array()
                .ok_or_else(|| internal("建群结果缺少成员名单"))?
                .iter()
                .map(|m| field(m, "id"))
                .collect();
            tx.execute("INSERT INTO group_create_receipts(scope,request_id,digest,group_id,member_ids) VALUES(?,?,?,?,?)",
                params![scope,key,hash,field(row,"id"),json!(ids).to_string()])?;
            result["initialMemberIds"] = json!(ids);
        }
        Ok(result)
    })();
    let result = match create_res {
        Ok(res) => match tx.commit() {
            Ok(()) => res,
            Err(err) => {
                if let Some(ref wt) = prepared {
                    if let Err(residual) = wt.rollback() {
                        return Err(internal(format!(
                            "{err}（自动回滚清理未完全成功：{residual}）"
                        )));
                    }
                }
                return Err(err.into());
            }
        },
        Err(err) => {
            drop(tx);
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
    };
    event(
        core,
        field(&result[if group { "group" } else { "session" }], "id"),
        "session.list.changed",
        json!({}),
    );
    Ok(result)
}

pub(crate) fn create_in(tx: &Connection, cfg: &Value, p: &Value, group: bool) -> RpcResult {
    let explicit = optional(p, "title")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let path = workspace(optional(p, "workspace")?.unwrap_or(""))?;
    let common = optional(p, "commonNotes")?.filter(|s| !s.trim().is_empty());
    // Group-level shared fragments: `kind='fragment'`, unique item ids and a
    // canonical scene id, all validated before anything is written.
    let fragments = if group && !p["sharedFragments"].is_null() {
        super::prompts::resolve_group_fragments(tx, &p["sharedFragments"])?
    } else {
        Vec::new()
    };
    let load_workspace = match p.get("loadWorkspaceInstructions") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return Err(invalid("loadWorkspaceInstructions 必须是布尔值")),
    };
    let id = new_id();
    let now = now_ms();
    let mut first = if group {
        if !p["owner"].is_object() {
            return Err(invalid(
                r#"owner_required: group.create 需要 owner，例如 {"owner":{"name":"甲","templateName":"general"}}"#,
            ));
        }
        p["owner"].clone()
    } else {
        let mut value = p.clone();
        value["templateName"] = json!(optional(p, "agentType")?.unwrap_or("general"));
        value
    };
    if first.get("id").is_some()
        || first.get("memberId").is_some()
        || p.get("ownerMemberId").is_some()
    {
        return Err(invalid("新成员 ID 由核心生成"));
    }
    let name = text(&first, "templateName")?.to_owned();
    if first.get("name").is_none() {
        first["name"] = json!(name);
    }
    let reactions = boolean(p, "reactionsEnabled", true)?;
    let parallel = boolean(p, "parallelEnabled", true)?;
    let isolation_enabled = if group {
        boolean(p, "workspaceIsolationEnabled", false)?
    } else {
        false
    };
    if isolation_enabled {
        let ws = path.as_deref().ok_or_else(|| {
            invalid("git_repository_required: 开启隔离开发子群模式必须绑定有效的 Git 仓库工作目录")
        })?;
        workspace_isolation::resolve_source_root(ws)?;
    }
    let max = rounds(&p["maxRounds"])?;
    tx.execute("INSERT INTO sessions(id,title,agent_type,kind,created_at,updated_at,workspace,reactions_enabled,max_reaction_rounds,parallel_enabled,workspace_isolation_enabled)
        VALUES(?1,?2,?3,'group',?4,?4,?5,?6,?7,?8,?9)",params![id,explicit.unwrap_or(&name),name,now,path,reactions,max,parallel,isolation_enabled])?;
    if let Some(body) = common {
        save_notes(&tx, &id, body)?;
    }
    if !fragments.is_empty() {
        save_shared_fragments(tx, &id, &fragments)?;
    }
    if let Some(value) = load_workspace {
        set_load_workspace(tx, &id, value)?;
    }
    let member = members::modify_in(&tx, cfg, &get(&tx, &id)?, "group.member.add", &first)?;
    let mut roster = vec![member["member"].clone()];
    if group {
        for (index, input) in p["members"].as_array().into_iter().flatten().enumerate() {
            if !input.is_object()
                || ["id", "memberId", "ownerMemberId", "groupId"]
                    .iter()
                    .any(|k| input.get(*k).is_some())
            {
                return Err(invalid(format!(
                    "members[{index}] 成员参数无效，ID 由核心生成"
                )));
            }
            let mut item = input.clone();
            if item.get("name").is_none() {
                item["name"] = item["templateName"].clone();
            }
            let added = members::modify_in(tx, cfg, &get(tx, &id)?, "group.member.add", &item)
                .map_err(|e| invalid(format!("members[{index}]: {}", e.message)))?;
            roster.push(added["member"].clone());
        }
    }
    if explicit.is_none() {
        let names = roster
            .iter()
            .map(|m| field(m, "name"))
            .collect::<Vec<_>>()
            .join("、");
        let title = names.chars().take(40).collect::<String>();
        tx.execute(
            "UPDATE sessions SET title=?,auto_title=1 WHERE id=?",
            params![title, id],
        )?;
    }
    let mut row = get(tx, &id)?;
    row["members"] = json!(roster);
    row["commonNotes"] = json!(common);
    row["sharedFragments"] = shared_fragments(tx, &id)?;
    row["loadWorkspaceInstructions"] = json!(load_workspace.unwrap_or(true));
    if group {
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
    cross::reject_direct_external(db, id)?;
    let changes = [
        "ownerMemberId",
        "maxRounds",
        "parallelEnabled",
        "reactionsEnabled",
        "workspaceIsolationEnabled",
        "sharedFragments",
        "loadWorkspaceInstructions",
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
        Some(text(p, "ownerMemberId")?.trim())
    };
    let tx = db.transaction()?;
    if owner.is_none() {
        return Err(invalid("owner_required: 请指定有效群主"));
    }
    if current["ownerKind"] == "external" {
        if p.get("ownerMemberId").is_some() {
            return Err(invalid(
                "external_owner: 请升级客户端并使用 group.owner.transfer",
            ));
        }
    } else if let Some(owner) = owner {
        let found:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE id=? AND group_session_id=? AND removed_at IS NULL)",[owner,id],|r|r.get(0))?;
        if !found {
            return Err(invalid(format!(
                "invalid_owner_member: 群主 {owner} 不属于该组或已被移除"
            )));
        }
    }
    if changes {
        let max = rounds(p.get("maxRounds").unwrap_or(&current["maxRounds"]))?;
        let isolation_enabled = flag("workspaceIsolationEnabled")?;
        if p.get("workspaceIsolationEnabled") == Some(&json!(true)) {
            let ws = current["workspace"].as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| {
                invalid("git_repository_required: 开启隔离开发子群模式必须先绑定有效的 Git 仓库工作目录")
            })?;
            workspace_isolation::resolve_source_root(ws)?;
        }
        tx.execute("UPDATE sessions SET owner_member_id=?,max_reaction_rounds=?,parallel_enabled=?,reactions_enabled=?,workspace_isolation_enabled=? WHERE id=?",
            params![owner,max,flag("parallelEnabled")?,flag("reactionsEnabled")?,isolation_enabled,id])?;
    }
    // An omitted list keeps the current binding; `[]` clears it.
    if p.get("sharedFragments").is_some() && !p["sharedFragments"].is_null() {
        let rows = super::prompts::resolve_group_fragments(&tx, &p["sharedFragments"])?;
        save_shared_fragments(&tx, id, &rows)?;
    }
    if p.get("loadWorkspaceInstructions").is_some() && !p["loadWorkspaceInstructions"].is_null() {
        let value = p["loadWorkspaceInstructions"]
            .as_bool()
            .ok_or_else(|| invalid("loadWorkspaceInstructions 必须是布尔值"))?;
        set_load_workspace(&tx, id, value)?;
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
    row["sharedFragments"] = shared_fragments(&tx, id)?;
    row["loadWorkspaceInstructions"] = json!(super::prompts::load_workspace_instructions(&tx, id)?);
    tx.commit()?;
    settings_event(core, id);
    Ok(json!({"group":row}))
}
