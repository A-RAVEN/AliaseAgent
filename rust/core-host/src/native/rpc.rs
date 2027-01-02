use super::*;
use rusqlite::OptionalExtension;

pub(super) fn compact(params: &Value) -> Value {
    store::compact(params)
}

fn error(id: &Value, err: RpcError) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":err.wire()})
}
fn close(core: &Core, id: u64, code: u16, reason: &str) {
    core.cancel_peer_listener(id);
    core.peers.lock().unwrap().remove(&id);
    let _ = core.emit(json!({"kind":"close","id":id,"code":code,"reason":reason}));
}
pub(crate) fn close_peer(core: &Core, id: u64, code: u16, reason: &str) {
    close(core, id, code, reason);
}
pub(super) fn incoming(core: &Core, mut frame: Value) {
    let Some(id) = frame["id"].as_u64() else {
        return;
    };
    match frame["kind"].as_str() {
        Some("open") => {
            let device = if let Some(permit) = frame["mobilePermit"].as_str() {
                match core.mobile.consume(id, permit) {
                    Some(device) => Some(device),
                    None => {
                        close(core, id, 4001, "renew");
                        return;
                    }
                }
            } else {
                None
            };
            core.peers.lock().unwrap().insert(
                id,
                Peer {
                    participant:(frame["participant"]==true).then(Default::default),
                    workspace: None,
                    compact: frame["compact"].as_bool().unwrap_or(false),
                    device,
                    pending: Arc::new(tokio::sync::Semaphore::new(64)),
                },
            );
        }
        Some("close") => {
            core.cancel_peer_listener(id);
            core.peers.lock().unwrap().remove(&id);
        }
        Some("binary" | "text") => {
            let Some((device, slots, restricted)) = core
                .peers
                .lock()
                .unwrap()
                .get(&id)
                .map(|p| (p.device.clone(), p.pending.clone(),p.participant.is_some()))
            else {
                return;
            };
            let Ok(slot) = slots.try_acquire_owned() else {
                close(core, id, 1013, "Too many requests");
                return;
            };
            if device.as_ref().is_some_and(|d| !core.mobile.valid(d)) {
                close(core, id, 4001, "renew");
                return;
            }
            let core = core.clone();
            let text = frame["text"].take();
            tokio::spawn(async move {
                let _permit = slot;
                let Ok(request) = serde_json::from_str::<Value>(text.as_str().unwrap_or("")) else {
                    core.send(
                        id,
                        &error(&Value::Null, RpcError::new(-32700, "Parse error")).to_string(),
                    );
                    return;
                };
                let key = &request["id"];
                let method = request["method"].as_str().unwrap_or("");
                if request["jsonrpc"] != "2.0"
                    || method.is_empty()
                    || !(key.is_null() || key.is_number() || key.is_string())
                {
                    core.send(
                        id,
                        &error(&Value::Null, RpcError::new(-32600, "Invalid request")).to_string(),
                    );
                    return;
                }
                let empty = json!({});
                let params = request.get("params").unwrap_or(&empty);
                // Wait only from this bounded request task. No database,
                // group, peer or pipe-reader lock is held during admission.
                let _history_slot = if matches!(method, "message.query" | "tool.detail") {
                    tokio::select! {
                        _ = core.tx.closed() => return,
                        slot = core.output.history.acquire() => slot.ok(),
                    }
                } else { None };
                let mut result = if restricted {
                    chat::independent::restricted(&core, id, key, method, params).await
                } else if params.is_object()
                    || (method == "music.midi.setPreviewConfig" && params.is_null())
                {
                    route(&core, id, device.as_deref(), method, params).await.map(Some)
                } else {
                    Err(RpcError::invalid("Expected named parameters"))
                };
                if let Ok(Some(value)) = &mut result {
                    enrich_presence(&core, value);
                }
                // A paired device never receives internal caller identity, not
                // even from a single-session reply such as `session.rename`,
                // `group.update`, `group.setWorkspace` or `group.member.*`.
                // Local desktop/CLI replies and errors stay untouched.
                if device.is_some()
                    && let Ok(Some(value)) = &mut result
                {
                    strip_internal(value);
                }
                #[cfg(feature = "mobile-fixture")]
                if core.profile == "test" && device.is_some() && method == "core.ping"
                    && result.is_ok()
                    && core.peers.lock().unwrap().get_mut(&id)
                        .and_then(|peer| peer.workspace.as_mut())
                        .is_some_and(|window| std::mem::take(&mut window.drop_ping))
                {
                    eprintln!("[fixture] withheld one heartbeat reply peer={id}");
                    return;
                }
                let shutdown = method == "core.shutdown" && result.is_ok() && device.is_none();
                if request.get("id").is_some() {
                    let body = match result {
                        Ok(Some(result)) => Some(json!({"jsonrpc":"2.0","id":key,"result":result})),
                        Ok(None) => None,
                        Err(err) => Some(error(key, err)),
                    };
                    if let Some(body) = body
                        && device.as_ref().is_none_or(|d| core.mobile.valid(d))
                        && core.peers.lock().unwrap().contains_key(&id)
                    {
                        let control=matches!(method, "agent.cancel"|"core.ping"|"core.shutdown"|"group.work.cancel"|"group.step.end"|"group.step.skip"|"group.job.kill");
                        core.reply(id, key, &body.to_string(),control).await;
                    }
                }
                if shutdown {
                    #[cfg(windows)]
                    desktop::signal_shutdown(&core.generation);
                    core.shutdown.notify_one();
                }
            });
        }
        _ => {}
    }
}

fn unknown() -> RpcError {
    RpcError::new(-32601, "Method not found")
}
pub(super) fn check_mobile(core: &Core, device: &str, method: &str, params: &Value) -> Result<(), RpcError> {
    if !matches!(
        method,
        "agent.cancel"
            | "agent.send"
            | "attachment.read"
            | "attachment.upload"
            | "video.upload.begin" | "video.upload.part" | "video.upload.finish" | "video.upload.abort"
            | "music.cancel"|"music.overview"|"music.section"|"music.compare"
            | "music.notes"|"music.parts"|"music.midi"
            | "audio.edit"|"audio.versions"|"audio.export"|"audio.cancel"
            | "audio.preview" | "audio.inspect" | "audio.range" | "audio.overview" | "audio.capabilities"
            | "video.capability" | "video.inspect" | "video.read" | "video.remove" | "video.overview" | "video.frames"
            | "browser.screenshot"
            | "config.get"
            | "config.save"
            | "context.detail"
            | "context.retention.get"
            | "context.retention.set"
            | "context.retention.list"
            | "context.source.read"
            | "core.ping"
            | "generatedImage.read"
            | "group.chain"
            | "group.create"
            | "group.create.status"
            | "group.delete"
            | "group.list"
            | "group.member.add"
            | "group.member.remove"
            | "group.member.update"
            | "group.send"
            | "group.setWorkspace"
            | "group.step.end"
            | "group.step.retry"
            | "group.task.get"
            | "group.update"
            | "group.view"
            | "group.reading"
            | "group.workspace.status"
            | "group.workspaceDirectories"
            | "videoAnalysis.setDefault"
            | "videoGeneration.setDefault"
            | "imageGeneration.setDefault"
            | "mcp.status"
            | "message.query"
            | "profile.save"
            | "prompt.archive"
            | "prompt.layers.inspect"
            | "prompt.preview"
            | "prompt.publish"
            | "prompt.read"
            | "prompt.save"
            | "prompt.search"
            | "prompt.snapshot"
            | "provider.probe"
            | "provider.probeFetch"
            | "reference.preview"
            | "scene.create"
            | "scene.list"
            | "send.status"
            | "session.create"
            | "session.delete"
            | "session.imageCapability"
            | "session.list"
            | "session.rename"
            | "session.setWorkspace"
            | "session.switchTemplate"
            | "compactionStyle.save"
            | "compactionStyle.delete"
            | "template.delete"
            | "template.derive"
            | "template.list"
            | "template.patch"
            | "template.peerNotes.draft"
            | "template.save"
            | "tool.detail"
            | "workspace.listDirs"
    ) {
        return Err(unknown());
    }
    match method {
        "session.create"
        | "session.setWorkspace"
        | "group.create"
        | "group.create.status"
        | "group.setWorkspace"
        | "workspace.listDirs"
        | "group.workspaceDirectories" => {
            if method == "group.create"
                && (!params["workspaceIsolation"].is_null()
                    || params["workspaceIsolationEnabled"] == json!(true))
            {
                return Err(RpcError::invalid("移动端不支持创建隔离工作区或开启统筹群模式，请在电脑端操作"));
            }
            let field = if method.ends_with("Dirs") || method.ends_with("Directories") {
                "path"
            } else {
                "workspace"
            };
            if let Some(value) = params[field].as_str() {
                let p = value.trim().trim_matches('"');
                if !p.is_empty()
                    && p != "@drives"
                    && !(p.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                        && p.as_bytes().get(1) == Some(&b':')
                        && matches!(p.as_bytes().get(2), Some(b'/' | b'\\')))
                {
                    return Err(RpcError::invalid("请选择电脑上的本地目录"));
                }
            }
        }
        "agent.send" | "group.send" => {
            if let Some(items) = params["attachments"].as_array() {
                for value in items {
                    resources::allow_attachment(core, device, value.as_str().unwrap_or(""))?;
                }
            }
        }
        "group.update" => {
            if params.get("workspaceIsolationEnabled").is_some() {
                return Err(RpcError::invalid(
                    "移动端不支持修改统筹群隔离开发开关，请在电脑端操作",
                ));
            }
        }
        "group.member.add" | "group.member.update" => {
            if method == "group.member.add" {
                if !params["overrides"]["writablePaths"].is_null() {
                    return Err(RpcError::invalid(
                        "移动端不支持配置成员写入路径白名单，请在电脑端操作",
                    ));
                }
            } else if let (Some(gid), Some(mid)) = (
                params["groupId"].as_str(),
                params["memberId"].as_str(),
            ) {
                let existing_wp: Option<Value> = core
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| {
                        db.query_row(
                            "SELECT overrides_json FROM group_members WHERE group_session_id=? AND id=?",
                            rusqlite::params![gid, mid],
                            |r| r.get::<_, Option<String>>(0),
                        )
                        .ok()
                        .flatten()
                    })
                    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
                    .and_then(|v| v.get("writablePaths").cloned())
                    .filter(|v| !v.is_null());
                let clear = params["clearOverrides"] == json!(true);
                let has_overrides = !params["overrides"].is_null();
                let incoming_wp = params["overrides"]
                    .get("writablePaths")
                    .cloned()
                    .filter(|v| !v.is_null());
                if clear && existing_wp.is_some() {
                    return Err(RpcError::invalid(
                        "移动端不支持清除成员写入路径白名单，请在电脑端操作",
                    ));
                }
                if has_overrides && incoming_wp != existing_wp {
                    return Err(RpcError::invalid(
                        "移动端不支持修改成员写入路径白名单，请在电脑端操作",
                    ));
                }
            }
        }
        "group.task.get" => {
            if params["publicOnly"] != json!(true) {
                return Err(RpcError::invalid("移动端仅允许读取公开任务过程"));
            }
        }
        // Paired devices only ever see the active list: archiving stays local.
        "session.list" | "group.list" => {
            for key in ["includeArchived", "archivedOnly"] {
                if params[key] == json!(true) {
                    return Err(RpcError::invalid("移动端仅允许查看活跃列表"));
                }
            }
        }
        "attachment.read" | "profile.save" | "template.save" | "template.derive"
        | "template.patch" => {
            let value = match method {
                "attachment.read" => &params["path"],
                "template.derive" | "template.patch" => &params["changes"]["avatarPath"],
                _ => &params["avatarPath"],
            };
            if let Some(p) = value.as_str().filter(|s| !s.is_empty()) {
                resources::allow_attachment(core, device, p)?;
            }
        }
"prompt.layers.inspect" | "prompt.preview" => {
            if params["workspace"].is_string() {
                return Err(RpcError::invalid("配对设备不能按主机目录探测规则文件"));
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) async fn route(core: &Core, id: u64, device: Option<&str>, method: &str, p: &Value) -> RpcResult {
    tools::ready(method, p).await;
    let permit = device;
    let resolved = device
        .map(|hash| {
            core.mobile
                .device(hash)
                .ok_or_else(|| RpcError::invalid("移动访问已失效"))
        })
        .transpose()?;
    let device = resolved.as_deref();
    if matches!(method, "workspace.attach" | "workspace.report") {
        if device.is_some() && !(cfg!(feature = "mobile-fixture") && core.profile == "test") {
            return Err(unknown());
        }
        return workspace::from_window(core, id, method, p);
    }
    if let Some(device) = device {
        check_mobile(core, device, method, p)?;
        #[cfg(feature = "mobile-fixture")]
        if core.profile == "test"
            && let Some(i) = ["group.create", "group.send", "group.member.add"]
                .iter().position(|&name| method == name)
        {
            core.mobile.writes.lock().unwrap()[i] += 1;
        }
    }
    let mut outcome = match method {
        "codex.auth.start" | "codex.auth.status" | "codex.auth.cancel" | "codex.auth.logout"
            if device.is_none() =>
        {
            chat::external::auth::rpc(core, method, p).await
        }
        "external.guide"
        | "feedback.token.status"
        | "feedback.token.set"
        | "feedback.token.clear"
        | "feedback.github.device.start"
        | "feedback.github.device.poll"
        | "feedback.github.device.cancel"
        | "feedback.github.importGh"
        | "feedback.prepare"
        | "feedback.submit"
            if device.is_none() =>
        {
            feedback::rpc(core, method, p).await
        }
        "context.retention.get"
        | "context.retention.set"
        | "context.retention.list"
        | "context.source.read" => chat::recall::rpc(core, method, p, device),
        "group.create" | "group.create.status" => {
            let mut params = p.clone();
            if !params.is_object() {
                return Err(RpcError::invalid("建群参数必须为对象"));
            }
            // The scope is derived from the authenticated transport, never the client.
            params["_createScope"] = json!(
                device
                    .map(|d| format!("mobile/{d}"))
                    .unwrap_or_else(|| "local".into())
            );
            store::handle(core, method, &params)
                .await
                .ok_or_else(unknown)?
        }
        "caller.register"|"caller.ensure"|"caller.list"|"caller.revoke"|"caller.policy.set"|"caller.direct.open" if device.is_none()=>chat::independent::admin(core,method,p),
        "group.archive"|"group.restore" if device.is_none()=>store::handle(core,method,p).await.ok_or_else(unknown)?,
        "group.workspace.status" => store::group_workspace_status(core, p, device.is_some()),
        "group.workspace.merge" if device.is_none() => store::merge_group_workspace(core, p, false),
        "group.workspace.reclaim" if device.is_none() => store::reclaim_group_workspace(core, p, false),
        "group.reading" => chat::brief::rpc(core, permit, p).await,
        "group.list" if device.is_none()=>{
            let mut page=store::handle(core,method,p).await.ok_or_else(unknown)??;
            let data=chat::independent::admin(core,"caller.list",&json!({}))?;
            let video_groups = super::video_jobs::groups_with_jobs(core)?;
            if let Some(groups)=page["groups"].as_array_mut(){
                for g in groups {
                    g["hasVideoJobs"] = json!(video_groups.contains(g["id"].as_str().unwrap_or("")));
                    if g["directExternal"] == true {
                        continue;
                    }
                    let mut available=vec![];
                    for a in data["callers"].as_array().into_iter().flatten().filter(|a|a["revokedAt"].is_null()){
                        if !g["externalParticipants"].as_array().into_iter().flatten().any(|m|m["revokedAt"].is_null() && m["callerId"]==a["callerId"]){available.push(a.clone())}
                    }
                    if !available.is_empty(){g["availableCallers"]=json!(available);}
                }
            }
            Ok(page)
        }
        "group.list" | "session.list" if device.is_some() => {
            let mut page = store::handle(core, method, p).await.ok_or_else(unknown)??;
            enrich_presence(core, &mut page);
            filter_group_links(
                &mut page[if method == "group.list" {
                    "groups"
                } else {
                    "sessions"
                }],
            );
            Ok(page)
        }
        "config.save" if device.is_some() => store::save_mobile_config(core, p).await,
        "core.ping" => {
            core.wait_for_debug_stall().await;
            if let Some(compact) = p["compactEvents"].as_bool() {
                if let Some(peer) = core.peers.lock().unwrap().get_mut(&id) {
                    peer.compact = compact;
                }
            }
            let mut ping = json!({"ok":true,"service":"alias-agent-headless-core","protocolVersion":1,
                "atomicGroupCreate":true,"groupCreateStatus":true,"sessionListEvents":true,"historyChunks":true,"profile":core.profile});
            if let Some(device) = device {
                core.mobile.mobile_ping();
                ping["dataRoot"] = json!(format!("mobile/{device}"));
            } else {
                ping["dataRoot"] = json!(core.root);
                ping["pid"] = json!(std::process::id());
                if p["activityCounts"] == true {
                    ping["activityCounts"]=core.db.lock().unwrap().query_row(
                        "SELECT (SELECT count(*) FROM messages),(SELECT count(*) FROM gateway_attempts)",
                        [],|r|Ok(json!({"messages":r.get::<_,i64>(0)?,"gatewayAttempts":r.get::<_,i64>(1)?})))?;
                }
                if let Some(record) = core.desktop.upgrade() {
                    if let Some(proof) = p["desktopChallenge"]
                        .as_str()
                        .and_then(|challenge| record.proof(challenge))
                    {
                        ping["desktopProof"] = json!(proof);
                    }
                } else {
                    ping["launchId"] = json!(core.generation);
                }
            }
            Ok(ping)
        }
        "core.shutdown" => Ok(json!({"ok":true})),
        "debug.stall" => {
            let settings: Value = serde_json::from_slice(&fs::read(&core.config)?)?;
            if settings["core"]["debug_hooks"] != true {
                return Err(RpcError::invalid("debug.stall 需要 core.debug_hooks=true"));
            }
            let secs = p["seconds"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(|| RpcError::invalid("seconds 必须是正整数"))?;
            eprintln!("[rust-worker] requested debug stall {secs}s");
            let end = tokio::time::Instant::now()
                .checked_add(Duration::from_secs(secs))
                .ok_or_else(|| RpcError::invalid("seconds 超出范围"))?;
            *core.stalled.lock().unwrap() = Some(end);
            core.wait_for_debug_stall().await;
            Ok(json!({"ok":true,"stalledSeconds":secs}))
        }
        #[cfg(feature = "mobile-fixture")]
        "workspace.paired" if core.profile == "test" && device.is_none() => workspace::paired(core, p),
        "group.draft.attachVideo" if device.is_none() => {
            let mut args=p.clone();
            let map=args.as_object_mut().ok_or_else(unknown)?;
            if map.contains_key("id") || map.contains_key("target"){return Err(unknown());}
            let group=map.remove("groupId").ok_or_else(unknown)?;
            map.insert("id".into(),group);
            map.insert("target".into(),json!("groupComposer"));
            workspace::editor(core,method,&args).await
        }
        "workspace.inspect" => workspace::editor(core, method, p).await,
        "workspace.show" if workspace::is_editor(p) => workspace::editor(core, method, p).await,
        "workspace.show" => {
            let fields = p.as_object().unwrap().len();
            match p["target"].as_str() {
                Some("mobileAccess") if fields == 1 => {}
                Some("compactionTemplate") if fields == 2 => {
                    let name = p["id"]
                        .as_str()
                        .ok_or_else(|| RpcError::invalid("缺少模板名"))?;
                    super::store::load_template(core, name)?;
                }
                Some(target @ ("group" | "session"))
                    if fields == 2
                        || (target == "group" && p["id"].is_string() && p["memberId"].is_string()
                        && (fields == 3 || (fields == 4 && p["sourceRef"].is_string()))) =>
                {
                    let key = p["id"]
                        .as_str()
                        .ok_or_else(|| RpcError::invalid("缺少 id"))?;
                    let kind = core
                        .db
                        .lock()
                        .unwrap()
                        .query_row(
                            "SELECT kind FROM sessions WHERE id=?1 AND parent_session_id IS NULL",
                            [key],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()?;
                    if let Some(member)=p["memberId"].as_str()
                        && !core.db.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=?1 AND id=?2 AND removed_at IS NULL)",[key,member],|r|r.get::<_,bool>(0))? {
                        return Err(RpcError::invalid("成员不可用"));
                    }
                    if let Some(reference)=p.get("sourceRef") {
                        if target!="group" || fields!=4 {return Err(RpcError::invalid("来源需要指定群和成员"))}
                        let scope=json!({"sessionId":key,"memberId":p["memberId"],"sourceRef":reference});
                        chat::recall::rpc(core,"context.source.read",&scope,device)?;
                    }
                    if kind.is_none_or(|k| (k == "group") != (target == "group")) {
                        return Err(RpcError::invalid(
                            "指定的顶层会话或群不存在，或类型与 target 不符",
                        ));
                    }
                }
                _ => return Err(RpcError::invalid("无效的目标或参数")),
            }
            core.notify_checked(method, p.clone())?;
            Ok(json!({"requested":true}))
        }
        "workspace.listDirs" | "group.workspaceDirectories" => {
            if method == "group.workspaceDirectories" {
                if device.is_none() {
                    return Err(unknown());
                }
                let group = p["groupId"]
                    .as_str()
                    .ok_or_else(|| RpcError::invalid("缺少群 ID"))?;
                if !core.db.lock().unwrap().query_row(
                    "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND kind='group')",
                    [group],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(RpcError::invalid("指定群不存在"));
                }
            }
            let root = core.root.clone();
            let path = p["path"].clone();
            tokio::task::spawn_blocking(move || directories(&root, path))
                .await
                .map_err(|_| RpcError::internal("Directory query interrupted"))?
        }
        "music.cancel"|"music.overview"|"music.section"|"music.compare"=>music::rpc(core,method,p,device).await,
        "music.notes"|"music.parts"|"music.midi"=>music::rpc(core,method,p,device).await,
        "music.compose"|"music.midi.render"|"music.midi.setPreviewConfig" if device.is_none() => {
            transcription::rpc(core, method, p).await
        }
        "config.get" => {
            let mut args = p.clone();
            if !args.is_object() {
                return Err(RpcError::invalid("Expected named parameters"));
            }
            args["_showPreviewPaths"] = json!(device.is_none());
            store::handle(core, "config.get", &args).await.ok_or_else(unknown)?
        }
        "audio.edit"|"audio.versions"|"audio.export"|"audio.cancel"=>editing::rpc(core,method,p,device).await,
        "audio.preview" if p.get("version").is_some()=>editing::rpc(core,method,p,device).await,
        "audio.capabilities"|"audio.preview"|"audio.inspect"|"audio.range"|"audio.overview"=>audio::rpc(core,method,p,device).await,
        "video.capability"=>chat::member_info(core,p["groupId"].as_str().ok_or_else(unknown)?,p["memberId"].as_str().ok_or_else(unknown)?),
        "video.upload.begin" | "video.upload.part" | "video.upload.finish" | "video.upload.abort"
        | "video.inspect" | "video.read" | "video.remove" | "video.overview" | "video.frames" => video::rpc(core,method,p,device).await,
        "group.send" if p.get("videoIds").is_some() || p.get("_videoScope").is_some() => {
            let mut args=p.clone();
            args["_videoScope"]=json!(video::scope(device));
            chat::handle(core,method,&args).await.ok_or_else(unknown)?
        }
        "attachment.read" | "attachment.upload" | "generatedImage.read" | "reference.preview" => {
            resources::rpc(core, device, method, p).await
        }
        "mcp.register" | "mcp.unregister" if device.is_none() => {
            super::mcp::manage(core, &method.replace('.', "_"), p, |_|Ok(())).await
        }
        "mcp.status" | "browser.screenshot" => tools::status(core, method, p).await,
        "context.detail" => chat::context_detail(core, p, device.is_none()),
        // Layered prompt diagnostics stay explicitly routed so the paired
        // device boundary is enforced with the device in hand.
        "prompt.layers.inspect" | "prompt.preview" => {
            store::prompt_diagnostics(core, method, p, device)
        }
        _ => {
            if let Some(result) = store::handle(core, method, p).await {
                result
            } else if let Some(result) = chat::handle(core, method, p).await {
                result
            } else {
                Err(unknown())
            }
        }
    };
    if device.is_some()
        && let Ok(ref mut value) = outcome
    {
        chat::sanitize_mobile_rpc_response(method, value);
    }
    outcome
}

fn directories(root: &Path, value: Value) -> RpcResult {
    let path = match value {
        Value::Null => root.to_owned(),
        Value::String(s) if s == "@drives" => {
            let dirs: Vec<Value> = (b'A'..=b'Z')
                .map(|c| format!("{}:\\", c as char))
                .filter(|d| Path::new(d).is_dir())
                .map(|d| json!({"name":d,"path":d}))
                .collect();
            return Ok(
                json!({"path":"@drives","parent":null,"directories":dirs,"exists":true,"isDirectory":false}),
            );
        }
        Value::String(s) if s.trim().is_empty() => root.to_owned(),
        Value::String(s) => PathBuf::from(s.trim().trim_matches('"')),
        _ => return Err(RpcError::invalid("path 必须是字符串")),
    };
    if !path.is_absolute() {
        return Err(RpcError::invalid("请提供绝对路径"));
    }
    let path = std::path::absolute(path)?;
    let mut folders: Vec<_> = fs::read_dir(&path)
        .map_err(|e| RpcError::invalid(e.to_string()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| json!({"name":e.file_name().to_string_lossy(),"path":e.path()}))
        .collect();
    folders.sort_by_cached_key(|d| d["name"].as_str().unwrap_or("").to_lowercase());
    let parent = path
        .parent()
        .map(|d| json!(d))
        .unwrap_or_else(|| json!("@drives"));
    Ok(json!({"path":path,"parent":parent,"directories":folders,"exists":true,"isDirectory":true}))
}

// Links can reference a deleted group, a revoked invite or a group outside
// the device's current list. Do not turn a stale link into a new capability.
pub(super) fn scope_seed(id:&str)->String{
    use sha2::{Sha256,Digest};
    format!("{:x}",Sha256::digest(id.as_bytes()))
}
/// Internal caller identity never crosses to a paired device, at any depth of a
/// response. Only `createdByCallerId` and `archivedById` are dropped: the
/// readable display name `createdByCallerName` and every other archive field
/// stay, and the rest of the link filtering remains in `filter_group_links`.
fn enrich_presence(core: &Core, value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(cid) = map.get("callerId").and_then(Value::as_str).map(str::to_owned) {
                let is_independent = map
                    .get("sourceKind")
                    .and_then(Value::as_str)
                    .is_none_or(|k| k == "independent");
                if is_independent && !map.contains_key("online") {
                    map.insert("online".into(), json!(core.is_caller_online(&cid)));
                }
            }
            for child in map.values_mut() {
                enrich_presence(core, child);
            }
        }
        Value::Array(items) => {
            for child in items {
                enrich_presence(core, child);
            }
        }
        _ => {}
    }
}

pub(crate) fn strip_internal(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("callerId");
            map.remove("createdByCallerId");
            map.remove("archivedById");
            if let Some(iso) = map
                .get_mut("workspaceIsolation")
                .and_then(Value::as_object_mut)
            {
                iso.remove("sourceRoot");
                iso.remove("workspacePath");
            }
            // A paired device can read live progress but never skip a step.
            if let Some(Value::Array(items)) = map.get_mut("backgroundJobs") {
                for item in items {
                    if let Some(entry) = item.as_object_mut() {
                        entry.insert("canKill".into(), json!(false));
                    }
                }
            }
            if let Some(Value::Array(items)) = map.get_mut("runningSteps") {
                for item in items {
                    if let Some(entry) = item.as_object_mut() {
                        entry.insert("canSkip".into(), json!(false));
                    }
                }
            }
            for child in map.values_mut() {
                strip_internal(child);
            }
        }
        Value::Array(items) => {
            for child in items {
                strip_internal(child);
            }
        }
        _ => {}
    }
}
fn filter_group_links(rows: &mut Value) {
    let Some(groups) = rows.as_array_mut() else {
        return;
    };
    let visible: std::collections::HashSet<_> = groups
        .iter()
        .filter(|g| g["kind"] == "group")
        .filter_map(|g| g["id"].as_str().map(str::to_owned))
        .collect();
    let allowed = |v: &Value| v.as_str().is_some_and(|id| visible.contains(id));
    for group in groups {
        store::redact_mobile_workspace_isolation(group);
        if !allowed(&group["parentGroupId"]) {
            group["parentGroupId"] = Value::Null;
        }
        if let Some(dp) = group.get_mut("directParticipant").and_then(Value::as_object_mut)
            && dp.get("sourceKind").and_then(Value::as_str) == Some("independent")
            && let Some(cid) = dp.get("callerId").and_then(Value::as_str)
            && !cid.is_empty()
        {
            dp.insert("avatarSeed".into(), json!(scope_seed(cid)));
        }
        if let Some(items) = group["externalParticipants"].as_array_mut() {
            for p in items {
                if p["sourceKind"]=="independent" {
                    if let Some(cid) = p["callerId"].as_str().filter(|s| !s.is_empty()) {
                        p["avatarSeed"] = json!(scope_seed(cid));
                    }
                    p.as_object_mut().unwrap().remove("callerId");
                }
                if !p["revokedAt"].is_null() || !allowed(&p["sourceGroupId"]) {
                    p["sourceGroupId"] = Value::Null;
                    p["sourceMemberId"] = Value::Null;
                    p["sourceTemplate"] = Value::Null;
                }
            }
        }
        // Internal caller identity never crosses to a paired device.
        strip_internal(group);
        if let Some(records) = group["delegations"].as_array_mut() {
            records.retain(|r| allowed(&r["groupId"]) && allowed(&r["sourceGroupId"]));
            for row in records {
                for key in ["sourceClientSendId", "clientSendId", "reason"] {
                    row.as_object_mut().unwrap().remove(key);
                }
            }
        }
    }
}

#[cfg(test)]
mod cross_access {
    use super::*;
    #[test]
    fn cross_group_hidden_ancestor() {
        let mut data = json!([{"kind":"group","id":"target","parentGroupId":"hidden","externalParticipants":[
        {"id":"p","sourceGroupId":"hidden","sourceMemberId":"secret","name":"historical"}],
        "delegations":[{"sourceGroupId":"hidden","groupId":"target"}]}]);
        filter_group_links(&mut data);
        assert!(!data.to_string().contains("hidden"));
        assert!(!data.to_string().contains("secret"));
        assert_eq!(data[0]["externalParticipants"][0]["name"], "historical");
    }
    #[test]
    fn paired_replies_never_carry_internal_caller_identity() {
        let mut data = json!({
            "group": {
                "id": "g", "ownerKind": "external",
                "createdByCallerId": "caller-secret", "createdByCallerName": "Codex",
                "archivedById": "caller-secret", "archivedByKind": "caller", "archivedAt": 7
            },
            "members": [{"id":"m","createdByCallerId":"caller-secret","archivedById":"caller-secret"}],
            "runningSteps": [{"stepId":"s","memberId":"m","canSkip":true}],
            "backgroundJobs": [{"jobId":"j","canKill":true}],
            "groups": [{"id":"g2","createdByCallerId":"caller-secret"}]
        });
        strip_internal(&mut data);
        assert!(!data.to_string().contains("caller-secret"));
        assert_eq!(data["runningSteps"][0]["canSkip"], false);
        assert_eq!(data["backgroundJobs"][0]["canKill"], false);
        // The readable display name and the archive state stay visible.
        assert_eq!(data["group"]["createdByCallerName"], "Codex");
        assert_eq!(data["group"]["archivedByKind"], "caller");
        assert_eq!(data["group"]["archivedAt"], 7);
        assert_eq!(data["group"]["id"], "g");
        assert_eq!(data["groups"][0]["id"], "g2");
    }
    #[cfg(feature = "mobile-fixture")]
    #[tokio::test]
    async fn paired_actions_require_isolated_profile_and_exact_business_fields() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        let call = "workspace.paired";
        let counts = json!({"action":"counts"});
        assert_eq!(route(&core, 0, None, call, &counts).await.unwrap(),
            json!({"create":0,"send":0,"add":0}));
        for bad in [
            json!({"action":"counts","script":"not allowed"}),
            json!({"action":"sendMessage","text":"not allowed"}),
            json!({"action":"joinMember","id":"missing"}),
            json!({"action":"scan"}),
            json!({"action":"expire"}),
        ] {
            assert!(route(&core, 0, None, call, &bad).await.is_err());
        }
        for id in [7,8] {
            incoming(&core, json!({"kind":"open","id":id}));
            workspace::from_window(&core, id, "workspace.attach", &json!({})).unwrap();
            assert!(route(&core, 0, None, call, &json!({"action":"prepareGroup"})).await.is_err());
        }
        for profile in ["dev","daily"] {
            core.profile = profile.into();
            assert_eq!(route(&core, 0, None, call, &counts).await.unwrap_err().code, -32601);
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_account_change_notification_excludes_mobile() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, mut rx) = crate::native::fixture::with_pipe(&root);
        for id in [7, 8] {
            incoming(&core, json!({"kind":"open","id":id}));
        }
        core.peers.lock().unwrap().get_mut(&8).unwrap().device = Some("phone".into());
        core.notify("codex.auth.changed", json!({}));
        let frame: Value = serde_json::from_slice(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(frame["id"], 7);
        let msg: Value = serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(msg, json!({"jsonrpc":"2.0","method":"codex.auth.changed","params":{}}));
        assert!(rx.try_recv().is_err());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cross_group_desktop_only() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        for method in [
            "codex.auth.status",
            "codex.auth.start",
            "codex.auth.cancel",
            "codex.auth.logout",
            "workspace.show",
            "workspace.inspect",
            "group.draft.attachVideo",
            "workspace.paired",
            "workspace.attach",
            "workspace.report",
            "group.participant.grant",
            "group.participant.revoke",
            "group.child.create",
            "group.parent.set",
            "group.owner.transfer",
            "group.delegation.get",
            "group.archive",
            "group.restore",
            "music.compose",
            "music.midi.render",
            "music.midi.setPreviewConfig",
            "caller.policy.set",
            "caller.ensure",
            "context.usage.list",
            "group.external.send",
            "group.step.skip",
            "group.job.kill",
            "mcp.register",
            "mcp.unregister",
            "external.guide",
            "feedback.token.status",
            "feedback.token.set",
            "feedback.token.clear",
            "feedback.prepare",
            "feedback.submit",
            "feedback.github.device.start",
            "feedback.github.device.poll",
            "feedback.github.device.cancel",
            "feedback.github.importGh",
        ] {
            assert_eq!(
                check_mobile(&core, "phone", method, &json!({}))
                    .unwrap_err()
                    .code,
                -32601
            );
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn check_mobile_rejects_feedback_github_device_flow_methods() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        for (method, params) in [
            ("feedback.github.device.start", json!({})),
            ("feedback.github.device.poll", json!({"flowId": "flow-1"})),
            ("feedback.github.device.cancel", json!({"flowId": "flow-1"})),
            ("feedback.github.importGh", json!({})),
        ] {
            assert_eq!(
                check_mobile(&core, "phone", method, &params)
                    .unwrap_err()
                    .code,
                -32601,
                "{method}"
            );
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mobile_allows_public_group_task_get_and_video_analysis_default() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        assert!(
            check_mobile(
                &core,
                "phone",
                "group.task.get",
                &json!({"groupId": "g1", "clientSendId": "c1", "publicOnly": true})
            )
            .is_ok()
        );
        for bad in [
            json!({"groupId": "g1", "clientSendId": "c1"}),
            json!({"groupId": "g1", "clientSendId": "c1", "publicOnly": false}),
            json!({"groupId": "g1", "clientSendId": "c1", "publicOnly": "true"}),
        ] {
            assert_eq!(
                check_mobile(&core, "phone", "group.task.get", &bad)
                    .unwrap_err()
                    .code,
                -32602
            );
        }
        assert!(
            check_mobile(
                &core,
                "phone",
                "videoAnalysis.setDefault",
                &json!({"target": null})
            )
            .is_ok()
        );
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn mobile_list_rejects_archive_queries_but_keeps_the_active_list() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        // A paired device never sees the archive view, on either list method.
        for (method, params) in [
            ("session.list", json!({"includeArchived": true})),
            ("group.list", json!({"archivedOnly": true})),
            ("session.list", json!({"includeArchived": true, "archivedOnly": true})),
        ] {
            assert_eq!(
                check_mobile(&core, "phone", method, &params)
                    .unwrap_err()
                    .code,
                -32602,
                "{method} {params}"
            );
        }
        // Without the archive flags the active list stays available to the device.
        for (method, params) in [
            ("session.list", json!({})),
            (
                "group.list",
                json!({"includeArchived": false, "archivedOnly": false}),
            ),
        ] {
            assert!(
                check_mobile(&core, "phone", method, &params).is_ok(),
                "{method} {params}"
            );
        }
        // Only a real boolean `true` is stopped at the device gate. A string or
        // number passes it and is refused by `sessions::list` itself.
        for (method, params) in [
            ("session.list", json!({"includeArchived": "true"})),
            ("group.list", json!({"archivedOnly": 1})),
        ] {
            assert!(
                check_mobile(&core, "phone", method, &params).is_ok(),
                "{method} {params}"
            );
            let err = crate::native::store::handle(&core, method, &params)
                .await
                .unwrap()
                .unwrap_err();
            assert_eq!(err.code, -32602, "{method} {params}");
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mobile_allows_read_only_peer_notes_draft_and_still_rejects_unknown_methods() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        assert!(check_mobile(&core, "phone", "template.peerNotes.draft",
            &json!({"templateName":"general"})).is_ok());
        assert_eq!(
            check_mobile(&core, "phone", "template.peerNotes.draft.unknown", &json!({}))
                .unwrap_err()
                .code,
            -32601
        );
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn mobile_config_get_redacts_midi_preview_and_rejects_compose_methods() {
        let root = std::env::temp_dir().join(crate::native::new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        std::fs::write(
            &core.config,
            serde_json::to_vec(&json!({
                "providers": {}, "agent_types": {},
                "midi_preview": {
                    "fluidsynthPath": "C:/secret/fluidsynth.exe",
                    "soundfontPath": "C:/secret/theme.sf2"
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let phone = core.mobile.grant_test_session(&root);
        let desktop = route(&core, 0, None, "config.get", &json!({})).await.unwrap();
        assert_eq!(desktop["midi_preview"]["configured"], true);
        assert_eq!(desktop["midi_preview"]["fluidsynthPath"], "C:/secret/fluidsynth.exe");
        assert_eq!(desktop["midi_preview"]["soundfontPath"], "C:/secret/theme.sf2");
        let mobile = route(
            &core,
            0,
            Some(&phone),
            "config.get",
            &json!({"_showPreviewPaths": true}),
        )
        .await
        .unwrap();
        assert_eq!(mobile["midi_preview"], json!({"configured": true}));
        assert!(!mobile.to_string().contains("secret"));
        for method in ["music.compose", "music.midi.render", "music.midi.setPreviewConfig"] {
            assert_eq!(
                check_mobile(&core, "phone", method, &json!({})).unwrap_err().code,
                -32601
            );
            assert_eq!(
                route(&core, 0, Some(&phone), method, &json!({}))
                    .await
                    .unwrap_err()
                    .code,
                -32601
            );
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }
}
