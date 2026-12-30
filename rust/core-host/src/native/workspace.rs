//! A live query is scoped to a single attached socket. Never retain drafts.
use super::*;
use tokio::sync::oneshot;

#[derive(Default)]
pub(super) struct Window {
    query: Option<(String, oneshot::Sender<Value>)>,
    pub(super) active_session_id: Option<String>,
    #[cfg(feature = "mobile-fixture")]
    pub(super) drop_ping: bool,
}

pub(super) fn is_editor(p: &Value) -> bool {
    matches!(
        p["target"].as_str(),
        Some("groupTool" | "reference" | "video" | "groupParticipant" | "groupSettings" | "groupChild" | "templateEditor" | "groupCreate" | "groupInvite" | "groupComposer" | "codexAccount" | "commandSettings" | "videoGeneration" | "promptLibrary")
    )
}

const TEMPLATE_EDITOR_FIELDS: &[&str] = &[
    "name", "model", "systemPrompt", "maxContextTokens", "toolSearch", "lastTool",
    "memoryStyle", "videoModel",
];

fn template_provider_available(cfg: &Value, name: &str, detected: impl FnOnce(&str) -> bool) -> bool {
    // As in template.list, a configured name takes precedence over local discovery.
    if let Some(spec) = cfg["providers"].get(name) {
        return spec.is_object() && spec.get("kind").is_none_or(|kind| {
            matches!(kind.as_str(), Some("" | "codex" | "antigravity"))
        });
    }
    matches!(name, "@local/codex" | "@local/antigravity")
        && (cfg["agent_types"].as_object().is_some_and(|types| {
            types.values().any(|template| template["provider"] == name)
        }) || detected(name))
}

fn desktop_only_template(p: &Value) -> bool {
    p["target"] == "templateEditor" && matches!(p["action"].as_str(), Some("create" | "close"))
}

fn validate(core: &Core, method: &str, p: &Value) -> Result<(), RpcError> {
    let invalid = || RpcError::invalid("无效的编辑器、字段或参数");
    let target = p["target"].as_str().ok_or_else(invalid)?;
    if target == "templateEditor" && p["action"] == "create" {
        let args = p.as_object().ok_or_else(invalid)?;
        if method == "workspace.inspect" {
            return if args.len() == 2 { Ok(()) } else { Err(invalid()) };
        }
        if method != "workspace.show"
            || args.keys().any(|key| !matches!(key.as_str(), "target" | "action" | "provider" | "focus"))
            || p.get("focus").is_some_and(|v| v.as_str().is_none_or(|f| !TEMPLATE_EDITOR_FIELDS.contains(&f)))
        {
            return Err(invalid());
        }
        if let Some(provider) = p.get("provider") {
            let name = provider.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(invalid)?;
            let cfg = store::load_config(core)?;
            if !template_provider_available(&cfg, name, |local| match local {
                "@local/codex" => chat::external::codex_path().is_some(),
                "@local/antigravity" => chat::external::acp::path().is_some(),
                _ => false,
            }) {
                return Err(RpcError::invalid("模板 provider 未配置、类型不受支持或本机不可用"));
            }
        }
        return Ok(());
    }
    if p.get("provider").is_some() {
        return Err(invalid());
    }
    if method=="group.draft.attachVideo" {
        if target!="groupComposer" || p["draftVersion"].as_str().is_none_or(|s|uuid::Uuid::parse_str(s).is_err())
            || p["id"].as_str().is_none() {return Err(invalid())}
        let action=p.get("action").map_or(Some("attach"),Value::as_str).ok_or_else(invalid)?;
        if action == "parse" {
            return if p.as_object().is_some_and(|m| m.len()==5)
                && p["text"].as_str().is_some_and(|s| !s.is_empty() && s.encode_utf16().count()<=4096)
            { Ok(()) } else { Err(invalid()) };
        }
        if p["videoId"].as_str().is_none() {return Err(invalid())}
        let keys=match action {
            "attach"=> {
                let start=p["start"].as_u64().ok_or_else(invalid)?;
                let end=p["end"].as_u64().ok_or_else(invalid)?;
                // The editor indexes UTF-16 code units. If text is omitted, the live
                // editor validates the range against its versioned draft.
                if start >= end
                    || end > (1_u64 << 53) - 1
                    || p.get("text").is_some_and(|v| {
                        v.as_str().is_none_or(|s| end > s.encode_utf16().count() as u64)
                    })
                {
                    return Err(invalid());
                }
                &["start","end","text"][..]
            }
            "textOnly"|"remove"=>&[][..],
            _=>return Err(invalid())
        };
        if p.as_object().unwrap().keys().any(|k|!["action","target","id","videoId","draftVersion"].contains(&k.as_str())&&!keys.contains(&k.as_str())) {return Err(invalid())}
        let own=core.db.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM videos v JOIN sessions s ON s.id=v.draft_group WHERE v.id=? AND s.id=? AND s.kind='group' AND v.scope='local' AND v.session_id IS NULL AND v.author IS NULL)",
            [p["videoId"].as_str().unwrap(),p["id"].as_str().unwrap()],|row|row.get::<_,bool>(0))?;
        return if own {Ok(())} else {Err(RpcError::invalid("没有属于目标群的本地视频草稿"))}
    }
    if target=="groupTool" {
        if p.as_object().unwrap().len()!=5 {return Err(invalid())}
        let sid=p["id"].as_str().ok_or_else(invalid)?;
        let member=p["memberId"].as_str().ok_or_else(invalid)?;
        let call=p["toolCallId"].as_str().ok_or_else(invalid)?;
        let seq=p["messageSeq"].as_i64().filter(|&s|s>0).ok_or_else(invalid)?;
        let ok=core.db.lock().unwrap().query_row(
            "SELECT EXISTS(SELECT 1 FROM messages m,json_each(m.tool_calls) j WHERE m.session_id=? AND m.author=? AND m.seq=? AND m.visibility='private-to-author' AND json_extract(j.value,'$.id')=?)",
            rusqlite::params![sid,member,seq,call],|r|r.get::<_,bool>(0))?;
        return if ok {Ok(())}else{Err(invalid())}
    }
    if target == "reference" {
        let sid = p["id"].as_str().filter(|s|!s.is_empty()).ok_or_else(invalid)?;
        let len = p.as_object().unwrap().len();
        if method == "workspace.inspect" {
            return if len == 2 { Ok(()) } else { Err(invalid()) };
        }
        match p["action"].as_str() {
            Some("previous" | "next" | "close") if len == 3 => return Ok(()),
            Some("open") if len == 5 && p["reference"].as_str().is_some_and(|s|!s.trim().is_empty()) => {
                let seq = p["seq"].as_i64().filter(|s|(1..1_i64<<53).contains(s)).ok_or_else(invalid)?;
                if core.db.lock().unwrap().query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=? AND seq=? AND visibility='public')",
                    rusqlite::params![sid,seq],|r|r.get::<_,bool>(0))? { return Ok(()); }
            }
            _ => {}
        }
        return Err(invalid());
    }
    if target=="video"{
        let id=p["id"].as_str().filter(|id|id.starts_with("vid_")).ok_or_else(invalid)?;
        if method=="workspace.inspect"{
            if p.as_object().is_none_or(|o|o.len()!=2){return Err(invalid())}
            return Ok(())
        }
        let action=p.get("action").map_or(Some("open"),Value::as_str).ok_or_else(invalid)?;
        if action=="mix"{
            if p.as_object().is_none_or(|o|o.keys().any(|k|!matches!(k.as_str(),"target"|"id"|"action"|"version"|"mode")))||!matches!(p["mode"].as_str(),None|Some("loop"|"open"|"play")){return Err(invalid())}
            video::load(core,id,"local",None)?;
            return Ok(())
        }
        if matches!(action,"music"|"notes"|"clip"){
            if p.as_object().is_none_or(|o|o.keys().any(|k|!matches!(k.as_str(),"target"|"id"|"action"|"mode"|"otherId"|"startMs"|"endMs"|"timeMs"|"track"|"otherTrack"|"otherStartMs"|"otherEndMs"))) {return Err(invalid())}
            if p.get("mode").is_some()&&!matches!(p["mode"].as_str(),Some("open"|"switch"|"loop"|"match"|"pause")){return Err(invalid())}
            for key in ["id","otherId"]{
              if let Some(value)=p.get(key){video::load(core,value.as_str().ok_or_else(invalid)?,"local",None)?;}
            }
            for key in ["timeMs","startMs","endMs","otherStartMs","otherEndMs","track","otherTrack"]{
              if let Some(value)=p.get(key){if value.as_f64().is_none_or(|n|n<0.){return Err(invalid())}}
            }
            return Ok(())
        }
        let seek=action=="seek";
        if !matches!(action,"open"|"play"|"pause"|"seek"|"close") ||
            p.as_object().is_none_or(|o|o.len()!=2+usize::from(p.get("action").is_some())+usize::from(seek)) {return Err(invalid())}
        if action!="close" {
            let v=video::load(core,id,"local",None)?;
            if seek && p["timeMs"].as_f64().is_none_or(|t|t<0.||t>=v.index.end as f64/1000.){return Err(invalid())}
        }
        return Ok(())
    }
    if target == "groupComposer" && ["clientSendId","messageSeq","expanded","display"].iter().any(|k| p.get(k).is_some()) {
        let sid = p["id"].as_str().ok_or_else(invalid)?;
        let check = |k:&str| p.get(k).is_some();
        if p.as_object().unwrap().keys().any(|k| !matches!(k.as_str(),"target"|"id"|"display"|"clientSendId"|"messageSeq"|"expanded"))
            || check("display") && !matches!(p["display"].as_str(),Some("all"|"default"|"brief"))
            || check("expanded") && !p["expanded"].is_boolean()
            || check("messageSeq") && (p["messageSeq"].as_i64().is_none_or(|s|s<=0) || p["expanded"]==false) {
            return Err(invalid());
        }
        if method=="workspace.show" && p["display"]=="brief" {
            super::chat::brief::check_desktop(core,sid)?;
        }
        let db=core.db.lock().unwrap();
        if !check("clientSendId") {
            return if !check("messageSeq") && !check("expanded") && db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",[sid],|r|r.get::<_,bool>(0))? {Ok(())} else {Err(invalid())};
        }
        let send = p["clientSendId"].as_str().filter(|s| !s.trim().is_empty()).ok_or_else(invalid)?;
        if let Some(seq)=p["messageSeq"].as_i64() {
            if !db.query_row("SELECT EXISTS(SELECT 1 FROM group_task_evidence e JOIN messages m ON m.session_id=e.group_id
                AND m.seq=?3 AND m.visibility='public' AND m.role='assistant'
                WHERE e.group_id=?1 AND e.kind='publicMessages' AND e.ref=CAST(?3 AS TEXT)
                AND (e.client_send_id=?2 OR EXISTS(SELECT 1 FROM send_receipts r WHERE r.session_id=?1 AND r.kind='group'
                AND r.client_send_id=?2 AND r.user_seq=CASE WHEN json_valid(e.detail) THEN json_extract(e.detail,'$.answeredSeq') END)))",
                rusqlite::params![sid,send,seq],|r|r.get::<_,bool>(0))? {return Err(invalid());}
            if !check("expanded") {return Ok(())}
        }
        let found: bool = db.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM group_task_evidence e JOIN sessions s ON s.id=e.group_id
             WHERE e.group_id=?1 AND e.client_send_id=?2 AND s.kind='group'
             AND {})", super::chat::PROCESS_EVIDENCE),
            [sid,send], |r|r.get(0))?;
        return if found || super::chat::presentation::has_folded(&db,sid,send) { Ok(()) } else { Err(RpcError::invalid("本次发送没有可定位的过程记录")) };
    }
    if target == "videoGeneration" {
        // 只读定位/读回：全局视频目标设置（groupId 缺省或 global）或指定群的视频作业卡。
        let map = p.as_object().ok_or_else(invalid)?;
        if map.keys().any(|k| !matches!(k.as_str(), "target" | "groupId" | "jobId")) {
            return Err(invalid());
        }
        if let Some(group) = p.get("groupId") {
            let id = group.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(invalid)?;
            if !core.db.lock().unwrap().query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
                [id], |r| r.get::<_, bool>(0))? {
                return Err(RpcError::invalid("群不存在"));
            }
        }
        if let Some(job) = p.get("jobId") {
            if p.get("groupId").is_none() || job.as_str().is_none_or(|s| !s.trim().starts_with("vjob_") || s.trim().len() <= 5) {
                return Err(invalid());
            }
        }
        return Ok(());
    }
    if matches!(target,"groupParticipant"|"groupSettings"|"groupChild") || (target=="templateEditor" && (p.get("modelId").is_some() || p.get("action").is_some())) {
        let arg=|k:&str| p[k].as_str().filter(|s|!s.trim().is_empty()).ok_or_else(invalid);
        let id=arg("id")?;
        let count=p.as_object().ok_or_else(invalid)?.len();
        let close=method=="workspace.show" && p["action"]=="close" && count==3;
        if target=="templateEditor" {
            if !close && (count!=3 || arg("modelId").is_err()) {return Err(invalid())}
            store::load_template(core,id)?;
        } else {
            if !core.db.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",[id],|r|r.get::<_,bool>(0))? {return Err(invalid())}
            if target=="groupParticipant" && count!=2 {
                if count!=3 || !core.db.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM external_participants WHERE target=? AND id=? AND revoked IS NULL)",[id,arg("participantId")?],|r|r.get::<_,bool>(0))? { return Err(invalid()) }
            } else if !close && target=="groupChild" && (method=="workspace.show" || count!=2) {
                if count!=4 {return Err(invalid())}
                store::load_template(core,arg("templateName")?)?;
                if !core.db.lock().unwrap().query_row("SELECT EXISTS(SELECT 1 FROM group_members WHERE group_session_id=? AND id=? AND removed_at IS NULL)",
                    [id,arg("sourceMemberId")?],|r|r.get::<_,bool>(0))? {return Err(invalid())}
            } else if !close && count!=2 {return Err(invalid())}
        }
        return Ok(());
    }
    let fields: &[&str] = match target {
        "templateEditor" => TEMPLATE_EDITOR_FIELDS,
        "groupCreate" => &["ownerName", "commonNotes"],
        "codexAccount" | "commandSettings" | "promptLibrary" => &[],
        "groupInvite" => &["name", "template"],
        "groupComposer" => &["message"],
        _ => return Err(invalid()),
    };
    let focus = p.get("focus");
    if focus
        .is_some_and(|f| method != "workspace.show" || !fields.contains(&f.as_str().unwrap_or("")))
        || p.as_object().ok_or_else(invalid)?.len()
            != 1 + usize::from(!matches!(target, "groupCreate" | "codexAccount" | "commandSettings" | "promptLibrary")) + usize::from(focus.is_some())
    {
        return Err(invalid());
    }
    if matches!(target, "groupCreate" | "codexAccount" | "commandSettings" | "promptLibrary") {
        return Ok(());
    }
    let id = p["id"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(invalid)?;
    if target == "templateEditor" {
        store::load_template(core, id)?;
    } else if !core.db.lock().unwrap().query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1 AND kind='group' AND (parent_session_id IS NULL OR ?2='groupComposer'))",
        [id,target], |row| row.get::<_,bool>(0))? {
        return Err(RpcError::invalid("群不存在"));
    }
    Ok(())
}

fn summary(state: &Value) -> RpcResult {
    let invalid = || RpcError::invalid("无效的工作区状态");
    let map = state.as_object().ok_or_else(invalid)?;
    if !state["matched"].is_boolean() || (state["matched"] == false && map.len() != 1) {
        return Err(invalid());
    }
    for (key, value) in map {
        let ok = match key.as_str() {
            "draftVersion"=>value.as_str().is_some_and(|s|uuid::Uuid::parse_str(s).is_ok()),
            "videoIds"=>value.as_array().is_some_and(|a|a.iter().all(|v|v.as_str().and_then(|s|s.strip_prefix("vid_")).is_some_and(|s|uuid::Uuid::parse_str(s).is_ok()))),
            "display"=>matches!(value.as_str(),Some("all"|"default"|"brief")),
            "firstSeq"|"lastSeq"|"loadedCount"|"messageSeq"=>value.as_u64().is_some(),
            "filled"=>value.is_boolean(),
            "modelSelected"|"imageEnabled"|"needsConfirmation"|"nameConflict"|"automaticName"|"inProcess"|"playable"|"importing"|"expanded"=>value.is_boolean(),
            "jobId"|"status"=>value.as_str().is_some(),
            "groupId"=>value.as_str().is_some(),
            "reason"=>value.is_null() || value.is_string(),
            "targetSource"=>matches!(value.as_str(),Some("catalog"|"manual"|"default"|"unset"|"inherit")),
            "targetConfigured"|"targetAvailable"=>value.is_boolean(),
            "videoId"=>value.as_str().is_some_and(|s|s.starts_with("vid_") && uuid::Uuid::parse_str(&s[4..]).is_ok()),
            "start"|"end"|"textLength"=>value.as_u64().is_some(),
            "startLine"|"endLine"|"startByte"|"endByte"|"decodedFrames"|"readyState"|"mediaError"=>value.as_u64().is_some(),
            "open"|"hasPrevious"|"hasNext"=>value.is_boolean(),
            "sourceId"=>value.as_str().is_some_and(|s|s.starts_with("vid_") && uuid::Uuid::parse_str(&s[4..]).is_ok()),
            "version"|"sha256"=>value.as_str().is_some_and(|s|s.len()==64&&s.bytes().all(|x|x.is_ascii_hexdigit())),
            "periodMs"=>value.as_f64().is_some_and(|n|n>0.),
            "loops"|"crossings"=>value.as_u64().is_some(),
            "matchedVolume"=>value.is_boolean(),
            "switchFromMs"|"switchToMs"|"rangeStartMs"|"rangeEndMs"|"timeMs"|"durationMs"=>value.as_f64().is_some_and(|n|n>=0.&&n<=86400000.),
            "muted"|"paused"|"seeked"|"loading"|"failed"=>value.is_boolean(),
            "advancedOpen" | "matched" | "dirty" | "pending" | "fieldVisible" | "saveVisible" | "cancelVisible" => {
                value.is_boolean()
            }
            "graceMs" | "members" | "attachments" | "viewportHeight" | "saveHeight" | "cancelHeight" => {
                value.as_u64().is_some_and(|n| n <= 1_000_000)
            }
            "focused" => {
                value.is_null()
                    || matches!(
                        value.as_str(),
                        Some(
                            "name"
                                | "model"
                                | "systemPrompt"
                                | "maxContextTokens"
                                | "toolSearch"
                                | "lastTool"
                                | "memoryStyle" | "videoModel"
                                | "ownerName"
                                | "commonNotes"
                                | "template"
                                | "message"
                        )
                    )
            }
            _ => false,
        };
        if !ok {
            return Err(invalid());
        }
    }
    Ok(state.clone())
}

pub(super) fn from_window(core: &Core, id: u64, method: &str, p: &Value) -> RpcResult {
    let mut peers = core.peers.lock().unwrap();
    let peer = peers
        .get_mut(&id)
        .ok_or_else(|| RpcError::invalid("工作区已断开"))?;
    if method == "workspace.attach" {
        let map = p
            .as_object()
            .ok_or_else(|| RpcError::invalid("无效的工作区附加参数"))?;
        if map.keys().any(|k| k != "activeSessionId") {
            return Err(RpcError::invalid("无效的工作区附加参数"));
        }
        let next_active = match map.get("activeSessionId") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) if !s.trim().is_empty() => Some(Some(s.trim().to_owned())),
            Some(_) => return Err(RpcError::invalid("无效的工作区附加参数")),
        };
        let window = peer.workspace.get_or_insert_with(Window::default);
        if let Some(active) = next_active {
            window.active_session_id = active;
        }
        return Ok(json!({"attached":true}));
    }
    let window = peer
        .workspace
        .as_mut()
        .ok_or_else(|| RpcError::invalid("工作区未登记"))?;
    if !window
        .query
        .as_ref()
        .is_some_and(|(token, _)| p["token"].as_str() == Some(token.as_str()))
    {
        return Err(RpcError::invalid("工作区查询已失效"));
    }
    let state = summary(&p["state"])?;
    let (_, tx) = window.query.take().unwrap();
    tx.send(state)
        .map_err(|_| RpcError::invalid("工作区查询已结束"))?;
    Ok(json!({"received":true}))
}

// No general RPC forwarding or arbitrary form data. A fixture request only
// asks the attached phone to run a normal, guarded business action.
#[cfg(feature = "mobile-fixture")]
pub(super) fn paired(core: &Core, p: &Value) -> RpcResult {
    let invalid = || RpcError::invalid("配对验收操作无效");
    let action = p["action"].as_str().ok_or_else(invalid)?;
    let count = p.as_object().ok_or_else(invalid)?.len();
    match action {
        "counts" if count == 1 => {
            let [create, send, add] = *core.mobile.writes.lock().unwrap();
            return Ok(json!({"create":create,"send":send,"add":add}));
        }
        "peer" | "expire" | "dropPing" | "prepareGroup" | "submitGroup" if count == 1 => {}
        "prepareMessage" | "sendMessage" | "joinMember" if count == 2 => {
            validate(core, "workspace.inspect", &json!({"target":"groupComposer","id":p["id"]}))?;
        }
        _ => return Err(invalid()),
    }
    let mut peers = core.peers.lock().unwrap();
    let mut windows = peers.iter_mut().filter(|(_, peer)| peer.workspace.is_some());
    let (&id, peer) = windows.next().ok_or_else(invalid)?;
    let hash = peer.device.as_deref().ok_or_else(invalid)?;
    if windows.next().is_some() || !core.mobile.valid(hash) {
        return Err(invalid());
    }
    if action == "peer" {
        return Ok(json!({"peer":id,"pendingDrop":peer.workspace.as_ref().ok_or_else(invalid)?.drop_ping}));
    }
    if action == "dropPing" {
        peer.workspace.as_mut().ok_or_else(invalid)?.drop_ping = true;
        return Ok(json!({"requested":true, "peer":id}));
    } else if action == "expire" {
        // Leave device authorization, saved pairing and socket handling intact.
        // The ordinary session sweeper will close the expired connection.
        if !core.mobile.expire_session(hash) {
            return Err(invalid());
        }
    } else {
        core.send(id, &json!({"jsonrpc":"2.0","method":"workspace.paired","params":p}).to_string());
    }
    Ok(json!({"requested":true,"peer":id}))
}

pub(super) async fn editor(core: &Core, method: &str, p: &Value) -> RpcResult {
    validate(core, method, p)?;
    let token = new_id();
    let (id, rx) = {
        let mut peers = core.peers.lock().unwrap();
        let mut windows = peers.iter_mut().filter_map(|(&id, peer)| {
            if (method=="group.draft.attachVideo" || p["target"] == "reference") && peer.device.is_some(){return None;}
            if peer.device.as_ref().is_some_and(|d| matches!(p["target"].as_str(), Some("codexAccount"|"commandSettings"|"groupParticipant"|"groupChild"|"groupSettings"|"promptLibrary")) || p.get("modelId").is_some() || desktop_only_template(p) || !core.mobile.valid(d)) {
                return None;
            }
            peer.workspace.as_mut().map(|window| (id, window))
        });
        let (id, window) = windows
            .next()
            .ok_or_else(|| RpcError::invalid("没有就绪的工作区，请检查窗口与版本"))?;
        if windows.next().is_some() {
            return Err(RpcError::invalid("有多个工作区，无法唯一定位窗口"));
        }
        if method == "workspace.show" {
            core.workspace_output(id,
                &json!({"jsonrpc":"2.0","method":method,"params":p}).to_string())?;
            return Ok(json!({"requested":true}));
        }
        if window.query.as_ref().is_some_and(|(_, tx)| !tx.is_closed()) {
            return Err(RpcError::invalid("工作区正在核对，请稍后重试"));
        }
        let (tx, rx) = oneshot::channel();
        core.workspace_output(id,
            &json!({"jsonrpc":"2.0","method":method,"params":{"token":token,"editor":p}})
                .to_string())?;
        window.query = Some((token.clone(), tx));
        (id, rx)
    };
    match tokio::time::timeout(Duration::from_secs(2), rx).await {
        Ok(Ok(state)) if method=="group.draft.attachVideo" && state["matched"]!=true => Err(RpcError::invalid("目标群或草稿版本已改变，未覆盖输入")),
        Ok(Ok(state)) => Ok(state),
        Ok(Err(_)) => Err(RpcError::invalid("工作区已断开")),
        Err(_) => {
            let mut peers = core.peers.lock().unwrap();
            if let Some(window) = peers.get_mut(&id).and_then(|peer| peer.workspace.as_mut())
                && window
                    .query
                    .as_ref()
                    .is_some_and(|(active, _)| active == &token)
            {
                window.query = None;
            }
            Err(RpcError::invalid("工作区未响应"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{fixture, rpc};

    #[tokio::test]
    async fn video_editor_local_binding() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core,mut rx)=fixture::with_pipe(&root);
        let vid=format!("vid_{}",new_id());
        {
            let db=core.db.lock().unwrap();
            db.execute("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1),('other','group',1,1)",[]).unwrap();
            db.execute("INSERT INTO videos(id,scope,draft_group,sha,media,timeline,created_at) VALUES(?,'local','g','demo',x'01','{}',0)",[&vid]).unwrap();
        }
        let method="group.draft.attachVideo";
        let mut parse=json!({"id":"g","target":"groupComposer","action":"parse","draftVersion":new_id(),"text":"看E:/演示.mp4"});
        validate(&core,method,&parse).unwrap();
        parse["path"]=json!("D:/other.mp4");
        assert!(validate(&core,method,&parse).is_err());
        summary(&json!({"matched":true,"start":1,"end":10})).unwrap();
        assert!(summary(&json!({"matched":true,"path":"D:/other.mp4"})).is_err());
        let params=json!({"id":"g","target":"groupComposer","videoId":vid,"draftVersion":new_id(),"text":"视频.mp4","start":0,"end":6});
        for (key,value) in [("id",json!("other")),("path",json!("private")),("end",json!(0)),("end",json!(7)),("text",json!(1)),("draftVersion",json!(0))] {
            let mut bad=params.clone(); bad[key]=value;
            assert!(validate(&core,method,&bad).is_err());
        }
        let mut long = params.clone();
        let prefix = "说明😀".repeat(17_000);
        long["text"] = json!(format!("{prefix}\n视频.mp4"));
        long["start"] = json!(68_001);
        long["end"] = json!(68_007);
        validate(&core, method, &long).unwrap();
        long["end"] = json!(68_008);
        assert!(validate(&core, method, &long).is_err());
        long.as_object_mut().unwrap().remove("text");
        validate(&core, method, &long).unwrap();
        long["end"] = json!(1_u64 << 53);
        assert!(validate(&core, method, &long).is_err());
        rpc::incoming(&core,json!({"kind":"open","id":4}));
        from_window(&core,4,"workspace.attach",&json!({})).unwrap();
        let worker=core.clone();
        let query=tokio::spawn(async move{editor(&worker,method,&params).await});
        let frame:Value=serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        let event:Value=serde_json::from_str(frame["text"].as_str().unwrap()).unwrap();
        assert_eq!(event["method"],method);
        let mut ids: Vec<_> = (0..4).map(|_| format!("vid_{}", new_id())).collect();
        ids.push(vid);
        let report=json!({"token":event["params"]["token"],"state":{"matched":true,"videoIds":ids,"draftVersion":new_id(),"importing":false,"playable":false}});
        let mut malformed = report["state"].clone();
        malformed["videoIds"][4] = json!("vid_invalid");
        assert!(summary(&malformed).is_err());
        from_window(&core,4,"workspace.report",&report).unwrap();
        assert_eq!(query.await.unwrap().unwrap(),report["state"]);
        assert!(summary(&json!({"matched":true,"path":"private"})).is_err());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_create_accepts_only_desktop_show_and_inspect_parameters() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = fixture::core(&root);
        let config = json!({
            "version":1,
            "providers":{"gateway":{"api_key":"test"},"codex":{"kind":"codex"},
                "agy":{"kind":"antigravity"},"invalid":{"kind":"other"}},
            "agent_types":{"c":{"provider":"@local/codex","model":""},
                "a":{"provider":"@local/antigravity","model":""}}
        });
        std::fs::write(&core.config, config.to_string()).unwrap();
        let create = json!({"target":"templateEditor","action":"create"});
        assert!(desktop_only_template(&create));
        for method in ["workspace.show", "workspace.inspect"] {
            validate(&core, method, &create).unwrap();
            assert!(rpc::check_mobile(&core, "paired", method, &create).is_err());
        }
        for name in ["gateway", "codex", "agy", "@local/codex", "@local/antigravity"] {
            let mut args = create.clone();
            args["provider"] = json!(name);
            validate(&core, "workspace.show", &args).unwrap();
            assert!(validate(&core, "workspace.inspect", &args).is_err());
            args["focus"] = json!("toolSearch");
            validate(&core, "workspace.show", &args).unwrap();
        }
        for field in TEMPLATE_EDITOR_FIELDS {
            let mut args = create.clone();
            args["focus"] = json!(field);
            validate(&core, "workspace.show", &args).unwrap();
            assert!(validate(&core, "workspace.inspect", &args).is_err());
        }
        for (key, value) in [
            ("id", json!("c")), ("id", Value::Null), ("modelId", json!("m")),
            ("focus", json!("script")), ("focus", Value::Null), ("extra", json!(true)),
            ("provider", json!("absent")), ("provider", json!("invalid")),
            ("provider", json!(" ")), ("provider", Value::Null), ("provider", json!(42)),
        ] {
            let mut args = create.clone();
            args[key] = value;
            for method in ["workspace.show", "workspace.inspect"] {
                assert!(validate(&core, method, &args).is_err(), "{method} {args}");
            }
        }
        for mut args in [
            json!({"target":"templateEditor","id":"c"}),
            json!({"target":"templateEditor","id":"c","action":"close"}),
            json!({"target":"templateEditor","id":"c","modelId":"m"}),
        ] {
            validate(&core, "workspace.show", &args).unwrap();
            args["provider"] = json!("gateway");
            assert!(validate(&core, "workspace.show", &args).is_err());
        }
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn template_create_local_provider_needs_detection_or_reference() {
        for name in ["@local/codex", "@local/antigravity"] {
            let mut cfg = json!({"providers":{},"agent_types":{}});
            assert!(!template_provider_available(&cfg, name, |_| false));
            assert!(template_provider_available(&cfg, name, |local| local == name));
            cfg["agent_types"]["existing"] = json!({"provider":name});
            assert!(template_provider_available(&cfg, name, |_| false));
            cfg["providers"][name] = json!({"kind":"unsupported"});
            assert!(!template_provider_available(&cfg, name, |_| true));
        }
    }

    #[test]
    fn prompt_library_target_is_a_ready_editor_goal() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core = fixture::core(&root);
        let show = json!({"target":"promptLibrary"});
        assert!(is_editor(&show));
        validate(&core, "workspace.show", &show).unwrap();
        validate(&core, "workspace.inspect", &show).unwrap();
        // No id, focus or extra field: the library is one global view.
        assert!(validate(&core, "workspace.show", &json!({"target":"promptLibrary","id":"x"})).is_err());
        assert!(validate(&core, "workspace.inspect", &json!({"target":"promptLibrary","focus":"name"})).is_err());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn audio_mix_playback_report(){
      let mut state=json!({"matched":true,"videoId":format!("vid_{}",new_id()),"version":"a".repeat(64),"sha256":"b".repeat(64),"periodMs":3900,"crossings":2,"timeMs":8120.5,"muted":true,"paused":false,"readyState":4,"failed":false});
      assert_eq!(summary(&state).unwrap(),state);
      state["version"]=json!("bad");assert!(summary(&state).is_err());
    }

    #[test]
    fn reference_editor_scope_and_summary() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let core=fixture::core(&root);
        core.db.lock().unwrap().execute_batch(
            "INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
             INSERT INTO messages(id,session_id,seq,role,content,author,visibility,created_at)
             VALUES('msg','g',3,'assistant','[sample](sample.txt:36001)','a','public',1),
             ('other','g',4,'assistant','sample.txt:36001','a','private-to-author',1);").unwrap();
        let mut open=json!({"target":"reference","id":"g","action":"open","seq":3,"reference":"sample.txt:36001"});
        validate(&core,"workspace.show",&open).unwrap();
        assert!(validate(&core,"workspace.inspect",&open).is_err());
        open["seq"]=json!(4);
        assert!(validate(&core,"workspace.show",&open).is_err());
        for action in ["previous","next","close"] {
            validate(&core,"workspace.show",&json!({"target":"reference","id":"g","action":action})).unwrap();
        }
        validate(&core,"workspace.inspect",&json!({"target":"reference","id":"g"})).unwrap();
        summary(&json!({"matched":true,"open":true,"messageSeq":3,"startLine":35990,"endLine":36020,
             "startByte":2900000,"endByte":2950000,"hasPrevious":true,"hasNext":true,"loading":false,"failed":false})).unwrap();
        assert!(summary(&json!({"matched":true,"open":true,"content":"hidden"})).is_err());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn editor_tool_metrics() {
        for focus in ["toolSearch", "lastTool"] {
            let metrics = json!({"matched":true,"focused":focus,"saveHeight":44,"cancelHeight":44});
            assert_eq!(summary(&metrics).unwrap(), metrics);
        }
        for invalid in [json!(-1), json!(1_000_001), json!("private")] {
            assert!(summary(&json!({"matched":true,"cancelHeight":invalid})).is_err());
        }
    }

    #[tokio::test]
    async fn editor_contract() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, mut rx) = fixture::with_pipe(&root);
        let process = json!({"target":"groupComposer","id":"g","clientSendId":"s"});
        {
            let db = core.db.lock().unwrap();
            db.execute_batch("INSERT INTO sessions(id,kind,created_at,updated_at) VALUES('g','group',1,1);
                INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
                VALUES('g','s','group','f',1,'accepted');
                INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref) VALUES('g','s','workEvents','2');").unwrap();
        }
        assert!(validate(&core,"workspace.show",&process).is_ok());
        assert!(validate(&core,"workspace.inspect",&process).is_ok());
        let locate=json!({"target":"groupComposer","id":"g","clientSendId":"s","messageSeq":3});
        assert!(validate(&core,"workspace.show",&locate).is_err());
        {
            let db=core.db.lock().unwrap();
            db.execute_batch("INSERT INTO send_receipts(session_id,client_send_id,kind,fingerprint,user_seq,status)
                VALUES('g','follow','group','g',2,'accepted');
                INSERT INTO messages(id,session_id,seq,role,content,author,visibility,created_at)
                VALUES('msg','g',3,'assistant','answer','a','public',1);").unwrap();
            db.execute("INSERT INTO group_task_evidence(group_id,client_send_id,kind,ref,detail) VALUES('g','s','publicMessages','3',?)",
              [json!({"source":"reply","stepId":"1","author":"a","answeredSeq":2,"audience":"group"}).to_string()]).unwrap();
            let mut rows=vec![json!({"seq":3})];
            super::super::chat::presentation::annotate(&db,"g",&mut rows,&Value::Null);
            assert_eq!(rows[0]["presentation"]["position"],"main");
            assert_eq!(rows[0]["presentation"]["answeredClientSendId"],"follow");
        }
        assert!(validate(&core,"workspace.show",&locate).is_ok());
        let mut alias=locate.clone();
        alias["clientSendId"]=json!("follow");
        assert!(validate(&core,"workspace.show",&alias).is_ok());
        alias["clientSendId"]=json!("other");
        assert!(validate(&core,"workspace.show",&alias).is_err());
        assert!(validate(&core,"workspace.show",&json!({"target":"groupComposer","id":"g","display":"invalid"})).is_err());
        assert!(validate(&core,"workspace.show",&json!({"target":"groupSettings","id":"g"})).is_ok());
        assert!(summary(&json!({"matched":true,"expanded":true})).is_ok());
        let target = json!({"target":"groupCreate"});
        assert!(validate(&core, "workspace.show", &json!({"target":"codexAccount"})).is_ok());
        for p in [
            json!({"target":"codexAccount","action":"start"}),
            json!({"target":"codexAccount","id":"foo"}),
            json!({"target":"codexAccount","focus":"login"}),
            json!({"target":"groupCreate","id":"foo"}),
            json!({"target":"groupComposer","id":"g","clientSendId":"other"}),
            json!({"target":"groupComposer","id":"other","clientSendId":"s"}),
            json!({"target":"groupComposer","id":"g","clientSendId":"s","focus":"message"}),
            json!({"target":"groupCreate","focus":"script"}),
            json!({"target":"groupInvite","id":"missing"}),
            json!({"target":"templateEditor","id":"missing"}),
            json!({"target":"groupComposer","id":"x","focus":"message","save":true}),
        ] {
            assert!(validate(&core, "workspace.show", &p).is_err());
        }
        let show = json!({"target":"groupCreate","focus":"ownerName"});
        assert!(validate(&core, "workspace.inspect", &show).is_err());
        assert!(editor(&core, "workspace.show", &show).await.is_err());
        for id in [4, 5] {
            rpc::incoming(&core, json!({"kind":"open","id":id}));
            from_window(&core, id, "workspace.attach", &json!({})).unwrap();
        }
        assert!(editor(&core, "workspace.show", &show).await.is_err());
        rpc::incoming(&core, json!({"kind":"close","id":5}));
        assert_eq!(
            editor(&core, "workspace.show", &show).await.unwrap()["requested"],
            true
        );
        let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(frame["id"], 4);
        assert_eq!(
            serde_json::from_str::<Value>(frame["text"].as_str().unwrap()).unwrap()["params"],
            show
        );
        let inspect = || {
            let worker = core.clone();
            let params = target.clone();
            tokio::spawn(async move { editor(&worker, "workspace.inspect", &params).await })
        };
        let query = inspect();
        let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        let params =
            serde_json::from_str::<Value>(frame["text"].as_str().unwrap()).unwrap()["params"]
                .clone();
        assert_eq!(params["editor"], target);
        let reply = json!({"token":params["token"],"state":{"matched":true,"focused":"ownerName","dirty":true,"members":2}});
        assert!(
            from_window(
                &core,
                4,
                "workspace.report",
                &json!({"token":params["token"],"state":{"matched":true,"text":"private"}})
            )
            .is_err()
        );
        assert!(
            from_window(
                &core,
                4,
                "workspace.report",
                &json!({"token":"stale","state":{"matched":false}})
            )
            .is_err()
        );
        assert!(from_window(&core, 5, "workspace.report", &reply).is_err());
        from_window(&core, 4, "workspace.report", &reply).unwrap();
        assert_eq!(query.await.unwrap().unwrap(), reply["state"]);
        assert!(from_window(&core, 4, "workspace.report", &reply).is_err());
        assert!(
            inspect()
                .await
                .unwrap()
                .unwrap_err()
                .message
                .contains("未响应")
        );
        rx.recv().await.unwrap();
        let last = inspect();
        rx.recv().await.unwrap();
        rpc::incoming(&core, json!({"kind":"close","id":4}));
        assert!(last.await.unwrap().unwrap_err().message.contains("断开"));
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }
}
