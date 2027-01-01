//! Attach media only while the authorized gateway request is being assembled.
use super::*;
#[cfg(test)]
mod tests;
use crate::native::{video,audio,music};
use base64::{Engine, engine::general_purpose::STANDARD};

#[derive(Default)]
pub(in crate::native::chat) struct Delivery {
    // One in-flight page per member. Other members have their own lane.
    lane: std::sync::Arc<tokio::sync::Mutex<()>>,
    files: HashMap<String, private::Snapshot>,
    pending: HashMap<String, Vec<Value>>,
    cache: Option<(String, Value)>,
}

pub fn native(cfg: &Config) -> bool {
    !cfg.external()
        && video::messages_route(&cfg.provider)
        && cfg.provider["models"]
            .as_array()
            .and_then(|a| a.iter().find(|e| e["id"] == cfg.model))
            .is_some_and(|e| video::declaration(e) == "declared" && e["kind"] != "video")
}
pub fn member_info(core: &Core, sid: &str, mid: &str) -> RpcResult {
    let cfg = Config::load(core, sid, Some(mid))?;
    let catalog = cfg.provider["models"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["id"] == cfg.model))
        .unwrap_or(&Value::Null);
    let frames = cfg.names.iter().any(|n| n == "read_video_frames");
    let overview = cfg.names.iter().any(|n| n == "video_overview");
    let enabled = work::policy(&*db(core)?,sid)?.contains(work::ATTACHMENT);
    let free:Vec<_>=cfg.names.iter().filter(|n| enabled && direct(&cfg,n)).collect();
    let config = store::load_config(core)?;
    let proxy = video::analysis_target(&config, &config["video_analysis_default"]).is_ok();
    let mut states = store::resolved_tools(&config,&cfg.template)["toolStates"].clone();
    for (name,state) in states.as_object_mut().unwrap() {
        if state["enabled"] == true && !cfg.names.contains(name) {
            state["enabled"]=json!(false);
            state["reason"]=json!(if matches!(name.as_str(),"audio_overview"|"read_audio_section") && std::env::var_os("ALIASAGENT_DISABLE_AUDIO_ANALYSIS").is_some() {"本地音频分析已停用"} else {"成员工具子集未包含此项"});
        }
    }
    let protocol = if cfg.external() {
        "external"
    } else {
        "messages"
    };
    Ok(
        json!({"audioDeclaration":video::modality(catalog,"audio"),"audioNative":direct(&cfg,"read_audio"),"audioLocal":direct(&cfg,"audio_overview")||direct(&cfg,"read_audio_section"),"memberId":mid,"tools":cfg.names,"providerId":cfg.provider["provider_id"],"model":cfg.model,"source":cfg.provider["discovered_at"],
       "attachmentReaders":free,"toolStates":states,"canReadPath":cfg.names.iter().any(|n|n=="read_file"),"protocol":protocol,"inlineBytes":NATIVE_LIMIT,"declaration":video::declaration(catalog),"native":native(&cfg),"images":pictures(&cfg),
       "frames":frames,"overview":overview,"proxy":proxy,"mode":if native(&cfg){"优先发送原片，整条消息过大时可按权限查看画面"}else if video::declaration(catalog)=="declared"&&!cfg.external(){"当前接口不兼容原生视频，按权限查看画面"}else if !frames&&!overview{"未启用视频工具"}
        else if pictures(&cfg){"按需查看画面"}else if proxy{"视觉委托"}else{"仅元数据"}}),
    )
}
pub(super) fn pictures(cfg: &Config) -> bool {
    if !cfg.external() {
        return cfg.images;
    }
    cfg.provider["kind"] == "codex"
        && cfg.template["input_modalities"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == "image"))
}
pub(in crate::native::chat) fn direct(cfg:&Config,name:&str)->bool {
    cfg.names.iter().any(|n| n==name) && match name {
        "read_image"|"read_video_frames"|"video_overview"=>pictures(cfg),
        "read_video"=>native(cfg),
        "audio_preview"|"music_notes"|"music_parts"|"music_overview"|"read_music_section"|"compare_music"|"audio_overview"|"read_audio_section"=>true,
        "read_audio"=> !cfg.external() && cfg.provider["models"].as_array()
           .and_then(|a|a.iter().find(|e|e["id"]==cfg.model)).is_some_and(|e|video::audio_route(&cfg.provider,e)),
        _=>false
    }
}

pub(in crate::native::chat) fn local_turn(turn:&Turn, conn:&Connection)->Result<bool,RpcError>{
    if turn.delegated_by.is_some() || turn.member().is_none(){return Ok(false)}
    let Some(id)=turn.lease["requestId"].as_str() else{return Ok(true)};
    Ok(!conn.query_row("SELECT EXISTS(SELECT 1 FROM delegations WHERE target=? AND id=?)",
        params![turn.sid,id],|row|row.get::<_,bool>(0))?)
}

fn recipient(cfg:&Config)->String {
    digest(&json!([cfg.template_name,cfg.model,cfg.provider["kind"],cfg.provider["provider_id"],cfg.provider["base_url"]]))
}

fn current(turn:&Turn,cfg:&Config,name:&str)->Result<Config,RpcError>{
    turn.check()?;
    let fresh=Config::load(&turn.core,&turn.sid,turn.member())?;
    if recipient(cfg)!=recipient(&fresh) || !fresh.names.iter().any(|n|n==name)
        || direct(cfg,name)!=direct(&fresh,name) {
        return Err(invalid("成员的附件权限或接收方已变化，请重新查看"));
    }
    Ok(fresh)
}

fn reference<'a>(name:&str,input:&'a Value)->Option<&'a str>{
    if name=="read_image" {
        if input.as_object()?.len()!=1{return None}
        return input["path"].as_str()?
            .strip_prefix("attachment:").filter(|id| id.starts_with("img_"));
    }
    if matches!(name,"audio_edit"|"audio_export"|"audio_preview"|"music_notes"|"music_parts"|"music_midi"|"music_overview"|"read_music_section"|"compare_music"|"audio_overview"|"read_audio_section"|"read_audio") && input.get("path").is_none(){
        return input["audio_id"].as_str().filter(|id|id.starts_with("vid_"))
    }
    if !matches!(name,"video_overview"|"read_video_frames"|"read_video")
        || input.get("path").is_some() {return None}
    input["video_id"].as_str().filter(|id|id.starts_with("vid_"))
}

// No media decoding, work admission, forwarding or filesystem reads here.
// Execution still repeats authorization after acquiring the real work grant.
fn compose_base<'a>(name: &str, input: &'a Value) -> Result<Option<&'a str>, RpcError> {
    if name != "music_compose_midi" {
        return Ok(None);
    }
    match input.get("baseMidiId") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.starts_with("vid_") && s.len() > 4 => Ok(Some(s)),
        _ => Err(invalid("baseMidiId 需要有效的 MIDI 文件引用")),
    }
}

fn guard_compose(turn: &Turn, cfg: &Config, call: &Value) -> Result<Option<i64>, RpcError> {
    let name = required(call, "name")?;
    if name != "music_compose_midi" {
        return Ok(None);
    }
    let member = turn.member().ok_or_else(|| invalid("需要群成员身份"))?;
    if turn.work_execution.is_none() {
        return Err(invalid("execution_permission_required"));
    }
    work::recheck(turn, name)?;
    current(turn, cfg, name)?;
    match compose_base(name, &call["input"])? {
        Some(id) => {
            let seq = attachment_limit(turn, id)?;
            crate::native::audio_outputs::load_member_midi(&turn.core, id, &turn.sid, member, seq)?;
            Ok(Some(seq))
        }
        None => Ok(Some(i64::MAX)),
    }
}

pub(super) fn preflight(turn: &Turn, cfg: &Config, call: &Value) -> Result<(), RpcError> {
    let name = required(call, "name")?;
    let input = &call["input"];
    if name == "music_compose_midi" {
        guard_compose(turn, cfg, call)?;
        return Ok(());
    }
    let Some(id) = reference(name, input) else {
        if matches!(name, "audio_overview"|"read_audio_section"|"read_audio"|"music_overview"|
            "read_music_section"|"compare_music"|"music_notes"|"music_parts"|"music_midi"|
            "audio_edit"|"audio_preview"|"audio_export") {
            return Err(invalid("需要本群可见的音频或视频引用"));
        }
        if matches!(name, "read_image"|"read_video"|"video_overview"|"read_video_frames") {
            if turn.auto_ticket.is_none() { work::recheck(turn, name)?; }
            if name != "read_image" {
                if !cfg.names.iter().any(|n|n=="read_file") { return Err(invalid("没有本地文件读取权限")); }
                if turn.auto_ticket.is_none() { work::recheck(turn, "read_file")?; }
            }
        }
        return Ok(());
    };
    let fresh = current(turn, cfg, name)?;
    if turn.work_execution.is_none() && turn.auto_ticket.is_none() {
        if !direct(&fresh, name) || !local_turn(turn, &*db(&turn.core)?)? {
            return Err(invalid("需要当前工作授权"));
        }
        work::recheck(turn, work::ATTACHMENT)?;
    }
    if name == "read_image" {
        if turn.work_execution.is_some() { projection::permitted_image(turn, id)?; }
        else { projection::shared_image(turn, id)?; }
    } else {
        let member = turn.member().ok_or_else(||invalid("需要群成员身份"))?;
        for key in std::iter::once(id).chain(music::other(name, input)?) {
            video::check_visible(&turn.core,key,&turn.sid,member,attachment_limit(turn,key)?)?;
        }
    }
    Ok(())
}

pub(super) fn eligible(turn:&Turn,cfg:&Config,call:&Value)->Result<bool,RpcError>{
    let name=required(call,"name")?;
    if turn.delegated_by.is_some() || turn.member().is_none() {return Ok(false)}
    let Some(id)=reference(name,&call["input"]) else {return Ok(false)};
    let fresh=current(turn,cfg,name)?;
    if turn.work_execution.is_some() || !direct(&fresh,name) || !local_turn(turn,&*db(&turn.core)?)? {return Ok(false)}
    if name=="read_image" {
        projection::shared_image(turn,id)?;
    } else {
        video::check_visible(&turn.core,id,&turn.sid,turn.member().unwrap(),attachment_limit(turn,id)?)?;
    }
    if let Some(second)=music::other(name,&call["input"])?{
        video::check_visible(&turn.core,second,&turn.sid,turn.member().unwrap(),attachment_limit(turn,second)?)?;
    }
    Ok(true)
}

pub(super) fn guard_reference(turn:&Turn,cfg:&Config,name:&str,id:&str)->Result<(),RpcError>{
    if id.starts_with("private_") {
        private::allowed(turn,cfg,name)?;
        return private::allowed(turn,&Config::load(&turn.core,&turn.sid,turn.member())?,name);
    }
    if turn.work_execution.is_some() {
        if name.contains("audio")||matches!(name,"audio_edit"|"audio_export"|"audio_preview"|"music_notes"|"music_parts"|"music_midi"|"music_overview"|"read_music_section"|"compare_music"){current(turn,cfg,name)?;}
        return work::recheck(turn,name)
    }
    let local=local_turn(turn,&*db(&turn.core)?)?;
    if !local || !direct(&current(turn,cfg,name)?,name) {
        return Err(invalid("execution_permission_required"))
    }
    work::recheck(turn,work::ATTACHMENT)?;
    if name=="read_image"{projection::shared_image(turn,id)?;}
    else {video::check_visible(&turn.core,id,&turn.sid,turn.member().unwrap(),attachment_limit(turn,id)?)?;}
    Ok(())
}

pub(in crate::native::chat) fn guard_call(turn:&Turn,cfg:&Config,call:&Value)->Result<(),RpcError>{
    let name=required(call,"name")?;
    if name == "music_compose_midi" {
        guard_compose(turn, cfg, call)?;
        return Ok(());
    }
    if let Some(second)=music::other(name,&call["input"])?{
        guard_reference(turn,cfg,name,second)?;
        authorized(turn,second)?;
    }
    if let Some(id)=reference(name,&call["input"]) {
        if turn.work_execution.is_some(){
            current(turn,cfg,name)?;
            if name=="read_image" {projection::permitted_image(turn,id)?;}
            else {authorized(turn,id)?;}
        }
        guard_reference(turn,cfg,name,id)
    }else{work::recheck(turn,name)}
}
mod private;
// A supplemental grant is for this exact video only, never the interval.
fn attachment_limit(turn: &Turn, id: &str) -> Result<i64,RpcError> {
    let floor = turn.lease["visibilitySeq"].as_i64().unwrap_or(i64::MAX);
    let seqs = work::assignment_seqs(turn);
    if seqs.is_empty() { return Ok(floor); }
    let granted = db(&turn.core)?.query_row("SELECT m.seq FROM messages m JOIN videos v ON v.message_id=m.id
        WHERE v.id=? AND m.session_id=? AND m.author=? AND m.visibility='public'
        AND m.seq IN (SELECT value FROM json_each(?))",
        params![id,turn.sid,turn.lease["assignmentAuthor"].as_str(),json!(seqs).to_string()],
        |r|r.get::<_,i64>(0)).optional()?;
    Ok(floor.max(granted.unwrap_or(floor)))
}
fn authorized(turn: &Turn, id: &str) -> Result<video::Video, RpcError> {
    turn.check()?;
    turn.validate(&*db(&turn.core)?)?;
    let mid = turn.member().ok_or_else(|| invalid("需要群成员身份"))?;
    if id.starts_with("private_") { return private::load(turn,id); }
    video::load(
        &turn.core,
        id,
        "",
        Some((
            &turn.sid,
            mid,
            attachment_limit(turn,id)?,
        )),
    )
}
pub fn note(turn: &Turn, cfg: &Config, id: &str) -> String {
    match authorized(turn, id) {
        Err(_) => format!("[视频 {id} 不可用]"),
        Ok(v) if v.midi()=>"[MIDI 乐谱，可下载]".into(),
        Ok(v) if v.audio_only()=>format!("[音频 audio_id={id}，{} ms，{}{}]",v.index.end as f64/1000.,v.info()["mimeType"],
            v.index.filename.as_ref().map(|n|format!("，文件名 {}",json!(n))).unwrap_or_default()),
        Ok(v) => format!(
            "[video_id={id}，{}×{}，{} ms，{}。{}]",
            v.index.width,
            v.index.height,
            v.index.end as f64 / 1000.,
            if v.index.audio {
                "含音轨，处理情况未知"
            } else {
                "无音轨"
            },
            {
                let names=cfg.names.iter().filter(|n|matches!(n.as_str(),"read_video"|"video_overview"|"read_video_frames"))
                    .map(String::as_str).collect::<Vec<_>>();
                let audio=if v.index.audio{format!("音轨 audio_id={id}。")}else{String::new()};
                let initial=if native(cfg) {"新视频优先使用原生输入。"} else {""};
                let available=if names.is_empty() {"未启用画面回看工具。".to_owned()} else {
                    format!("按权限使用 {}，抽样不能排除短暂事件。",names.join("、"))
                };
                format!("{initial}{available}{audio}")
            }
        ),
    }
}

// This is only the theoretical maximum before the rest of the request.
const NATIVE_LIMIT: usize = crate::gateway::MAX_REQUEST_BYTES / 4 * 3;
fn native_block(id: &str, bytes: &[u8], a: i64, b: i64) -> Result<Value, RpcError> {
    if bytes.len() > NATIVE_LIMIT {
        return Err(invalid(
            "视频超过本地 Messages 内联上限，可选取更短片段或用连续帧查看",
        ));
    }
    Ok(
        json!({"type":"video","source":{"type":"base64","media_type":"video/mp4","data":STANDARD.encode(bytes)},
        "_video":{"videoId":id,"mode":"native","startMs":a as f64/1000.,"endMs":b as f64/1000.,"bytes":bytes.len(),
        "reserve":((b-a+999999)/1000000)*1024,"frames":"unknown","audio":"unknown","transcript":"unknown"}}),
    )
}

pub fn initial(turn: &Turn, cfg: &Config, messages: &mut [Value]) -> Result<(), RpcError> {
    if !native(cfg) || turn.member().is_none() {
        return Ok(());
    }
    let Some(seq) = turn.lease["triggerSeq"].as_i64() else {
        return Ok(());
    };
    let raw:Option<String>=db(&turn.core)?.query_row("SELECT attachments FROM messages WHERE session_id=? AND seq=? AND visibility='public' AND role='user'",params![turn.sid,seq],|r|r.get::<_,Option<String>>(0)).optional()?.flatten();
    let mut encoded = 0;
    for id in parse(raw)
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["id"].as_str().filter(|s| s.starts_with("vid_")))
    {
        // The same public trigger may produce a fresh lease (a reminder or a resume).
        // A persisted dispatch is sufficient to suppress even an unconfirmed retry.
        let dispatched:bool=db(&turn.core)?.query_row(
           "SELECT EXISTS(SELECT 1 FROM gateway_attempts g, json_each(g.record,'$.videoDeliveries') d
            WHERE g.session_id=? AND g.member_id=? AND json_extract(g.record,'$.triggerSeq')=?
            AND json_extract(d.value,'$.mode')='native' AND json_extract(d.value,'$.tool') IS NULL
            AND json_extract(d.value,'$.videoId')=?)",
            params![turn.sid,turn.member(),seq,id],|r|r.get(0))?;
        if dispatched {
            continue;
        }
        let v = authorized(turn, id)?;
        if v.audio_only()||v.midi(){continue}
        let Some(blocks) = messages
            .iter_mut()
            .rev()
            .filter(|m| m["role"] == "user")
            .find_map(|m| {
                m["content"].as_array_mut().filter(|a| {
                    a.iter().any(|b| {
                        b["text"]
                            .as_str()
                            .is_some_and(|t| t.starts_with(&format!("[video_id={id}，")))
                    })
                })
            })
        else {
            continue;
        };
        let size = v.bytes.len().div_ceil(3) * 4;
        let block = if encoded + size > crate::gateway::MAX_REQUEST_BYTES {
            json!({"type":"text","text":"视频超过 Messages 内联上限，未提交原片。可用概览或精读。"})
        } else {
            encoded += size;
            native_block(id, &v.bytes, 0, v.index.end)?
        };
        blocks.push(block);
    }
    Ok(())
}
pub fn attach_results(turn: &Turn, messages: &mut Vec<Value>) {
    let mut state = turn.video.lock().unwrap();
    if state.pending.is_empty() {
        return;
    }
    let mut extra = vec![];
    for block in messages
        .iter_mut()
        .rev()
        .flat_map(|m| m["content"].as_array_mut().into_iter().flatten())
    {
        if block["type"] != "tool_result" {
            continue;
        }
        if let Some(blocks) = block["tool_use_id"]
            .as_str()
            .and_then(|k| state.pending.remove(k))
        {
            if blocks.first().is_some_and(|b| b["type"] == "video" || b["type"]=="audio") {
                // Messages supports native video in user content, outside tool_result.
                extra.extend(blocks)
            } else {
                let mut parts = vec![json!({"type":"text","text":block["content"]})];
                parts.extend(blocks);
                block["content"] = json!(parts);
            }
        }
    }
    // Results omitted from this projection no longer own a dispatch slot.
    state.pending.clear();
    if !extra.is_empty() {
        messages.push(json!({"role":"user","content":extra}));
    }
}

fn visit(messages: &mut [Value], mut f: impl FnMut(&mut Value)) {
    for b in messages
        .iter_mut()
        .flat_map(|m| m["content"].as_array_mut().into_iter().flatten())
    {
        if b["type"] == "tool_result" {
            for child in b["content"].as_array_mut().into_iter().flatten() {
                f(child)
            }
        } else {
            f(b)
        }
    }
}
// Budget encoded bytes after the message text, tool catalog and other JSON.
// Count serialized bytes without allocating a second copy of base64 data.
#[derive(Default)]
struct Size(usize);
impl std::io::Write for Size {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

pub fn fit_media(cfg: &Config, system: &str, defs: &Value, messages: &mut [Value]) -> Result<(), RpcError> {
    let mut encoded = 0;
    visit(messages, |b| {
        if matches!(b["type"].as_str(), Some("video" | "image" | "audio")) {
            encoded += b["source"]["data"].as_str().map_or(0, str::len);
        }
    });
    if encoded == 0 { return Ok(()); }
    let overhead = wire_size(cfg,system,defs,messages)?.saturating_sub(encoded);
    fit_pictures(messages, crate::gateway::MAX_REQUEST_BYTES.saturating_sub(overhead))
}

pub(in crate::native::chat) fn wire_size(cfg:&Config,system:&str,defs:&Value,messages:&[Value])->Result<usize,RpcError>{
    // Reserve the 35-byte scoped `aliasagent-<24hex>` user_id length so media
    // budget matches the exact serialized `/v1/messages` envelope.
    let mut envelope = json!({"messages":[], "stream":true,"model":cfg.model,
        "metadata":{"user_id":"aliasagent-000000000000000000000000"},"tools":defs,"thinking":{"type":cfg.thinking}});
    if !system.is_empty() { envelope["system"] = json!(system); }
    if cfg.thinking == "adaptive" {
        envelope["thinking"]["display"] = json!("summarized");
        envelope["output_config"] = json!({"effort":cfg.effort});
    }
    let mut cap = json!({"inputTokens":0});
    cfg.resolve_output(&mut cap, false);
    if cap["requestedMaxTokens"].is_number() {
        envelope["max_tokens"] = cap["requestedMaxTokens"].take();
    }
    // Include local grant metadata conservatively. It is stripped before upload.
    let mut bytes = Size::default();
    serde_json::to_writer(&mut bytes, &envelope)?;
    serde_json::to_writer(&mut bytes, &messages)?;
    Ok(bytes.0 - 2)
}

// The preceding request has already released its video payloads. Recompute
// against what remains, including the catalog, history and output reserve.
pub(super) fn remaining(cfg:&Config,system:&str,defs:&Value,messages:&[Value],call:&mut Value) -> Result<(),RpcError> {
    let budget=fold::budget(cfg,system,messages,defs,&cfg.thinking,0)?;
    let tokens=cfg.window.saturating_sub(budget["inputTokens"].as_i64().unwrap_or(cfg.window))
        .saturating_sub(budget["reservedOutputTokens"].as_i64().unwrap_or_default()).max(0);
    call["mediaCapacity"]=json!({"tokens":tokens,"bytes":crate::gateway::MAX_REQUEST_BYTES.saturating_sub(wire_size(cfg,system,defs,messages)?)});
    Ok(())
}

impl Delivery {
    fn available(&self,call:&Value)->(usize,usize){
        let cap=&call["mediaCapacity"];
        let mut bytes=cap["bytes"].as_u64().unwrap_or(crate::gateway::MAX_REQUEST_BYTES as u64) as usize;
        let mut tokens=cap["tokens"].as_u64().unwrap_or(usize::MAX as u64) as usize;
        // Allow for the tool_use/result wrapper and per-frame timing metadata
        // here. fit_media and Projection::fit recheck the assembled request.
        for block in self.pending.values().flatten() {
            let encoded=block["source"]["data"].as_str().map_or(0,str::len);
            bytes=bytes.saturating_sub(encoded+1024);
            tokens=tokens.saturating_sub(block["_video"]["reserve"].as_u64().unwrap_or(1024) as usize+256);
        }
        (tokens.saturating_sub(512),bytes.saturating_sub(2048))
    }
}

/// Refuse the request intact if a required media block cannot fit.
pub fn fit_pictures(messages: &mut [Value], limit: usize) -> Result<(), RpcError> {
    let mut count = 0;
    let mut bytes = 0;
    visit(messages, |b| {
        if b["type"] == "image" {
            count += 1;
        }
        if matches!(b["type"].as_str(), Some("video" | "image" | "audio")) {
            bytes += b["source"]["data"].as_str().map_or(0, str::len);
        }
    });
    let mut too_wide = false;
    if count >= 15 {
        visit(messages, |b| {
            if b["type"] != "image" {
                return;
            }
            if b.get("_video").is_some() {
                return;
            }
            let data = b["source"]["data"].as_str().unwrap_or_default();
            if let Some(dim) = STANDARD
                .decode(data)
                .ok()
                .and_then(|v| crate::native::resources::probe(&v).ok())
            {
                let (w, h) = (
                    dim["width"].as_u64().unwrap_or(0),
                    dim["height"].as_u64().unwrap_or(0),
                );
                too_wide |= w.max(h)>4096;
            }
        });
    }
    if too_wide {return Err(invalid("本次请求包含至少 15 张图片，单边不能超过 4096 像素。请缩小图片后再发送。"));}
    if bytes > limit {return Err(invalid(format!("媒体超出请求容量 {} 字节，请缩短选段或缩小图片后再发送。", bytes-limit)));}
    Ok(())
}

#[cfg(test)]
pub fn outgoing(turn: &Turn, msgs: &[Value]) -> Result<(String, Vec<Value>), RpcError> {
    outgoing_to(turn,&Config::load(&turn.core,&turn.sid,turn.member())?,msgs)
}

pub(super) fn outgoing_to(turn:&Turn,cfg:&Config,msgs:&[Value])->Result<(String,Vec<Value>),RpcError>{
    if !msgs.iter().any(|m| {
        m["content"].as_array().is_some_and(|a| {
            a.iter().any(|b| {
                b.get("_video").is_some() || b["type"] == "tool_result" && b["content"].is_array()
            })
        })
    }) {
        return Ok((serde_json::to_string(msgs)?, vec![]));
    }
    let mut deliveries = vec![];
    let mut grants = vec![];
    let mut m = msgs.to_vec();
    visit(&mut m, |b| {
        if let Some(info)=b.as_object_mut().and_then(|o|o.remove("_imageAccess")) {
            grants.push(("read_image".to_string(),info["execution"].as_str().map(str::to_owned),info["id"].clone()));
        }
        if let Some(info) = b.as_object_mut().and_then(|o| o.remove("_video")) {
            if let Some(name) = info["tool"].as_str() {
                let grant = b
                    .as_object_mut()
                    .unwrap()
                    .remove("_grant")
                    .unwrap_or_default();
                grants.push((name.to_owned(),grant.as_str().map(str::to_owned),info["videoId"].clone()));
            }
            deliveries.push(info);
        }
    });
    for id in deliveries
        .iter()
        .filter_map(|v| v["videoId"].as_str())
        .collect::<HashSet<_>>()
    {
        authorized(turn, id)?;
    }
    if deliveries.iter().any(|d|d["tool"].is_null()) {
        let fresh=Config::load(&turn.core,&turn.sid,turn.member())?;
        if !native(cfg) || !native(&fresh) || recipient(&fresh)!=recipient(cfg) {
            return Err(invalid("原片接收方或视频能力已变化，未发送"))
        }
    }
    let mut checked=HashSet::new();
    for (name, execution, id) in grants {
        let id=id.as_str().ok_or_else(||invalid("缺少附件引用"))?;
        if !checked.insert((name.clone(),execution.clone(),id.to_owned())){continue}
        let mut original = turn.clone();
        original.work_execution = execution;
        guard_reference(&original,cfg,&name,id)?;
        if original.work_execution.is_some() && !id.starts_with("private_"){
            let fresh=current(&original,cfg,&name)?;
            if !direct(&fresh,&name){return Err(invalid("当前接收方不能直接读取附件"))}
            if name=="read_image"{projection::permitted_image(&original,id)?;}
        }
    }
    if deliveries
        .iter()
        .filter_map(|d| d["bytes"].as_u64())
        .sum::<u64>()
        > NATIVE_LIMIT as u64
    {
        return Err(invalid("媒体合计超过内联上限，未发送"));
    }
    let wire = serde_json::to_string(&m)?;
    if !deliveries.is_empty() && wire.len() > crate::gateway::MAX_REQUEST_BYTES {
        return Err(invalid("媒体超过请求体上限，未发送"));
    }
    Ok((wire, deliveries))
}
pub fn attempted(messages: &[Value]) -> Vec<Value> {
    let mut items = vec![];
    for b in messages
        .iter()
        .flat_map(|m| m["content"].as_array().into_iter().flatten())
    {
        if b["type"] == "tool_result" {
            for part in b["content"].as_array().into_iter().flatten() {
                if let Some(info) = part.get("_video") {
                    items.push(info.clone())
                }
            }
        } else if let Some(info) = b.get("_video") {
            items.push(info.clone())
        }
    }
    items
}
pub fn snapshot(messages: &[Value]) -> Vec<Value> {
    let mut result = messages.to_vec();
    visit(&mut result, |b| {
        if let Some(o)=b.as_object_mut(){o.remove("_imageAccess");}
        if b["_video"].is_object() {
            *b = json!({"type":b["type"],"media":b["_video"]})
        }
    });
    result
}
pub fn release(messages: &mut [Value]) -> bool {
    let mut changed = false;
    visit(messages, |b| {
        if b["_imageAccess"].is_object() {
            // Never carry a completed work grant into the next model step.
            *b = json!({"type":"text","text":"[本次查看的图片不再重复发送]"});
            changed = true;
        } else if b["_video"].is_object() {
            *b = json!({"type":"text","text":format!("[媒体已从后续请求省略 {}]",b["_video"])});
            changed = true;
        }
    });
    changed
}

fn delegated_messages(page: &Value, p: &Value, blocks: &[Value]) -> Vec<Value> {
    let mapping =
        json!({"mode":page["mode"],"samples":page["samples"],"pixelRect":page["pixelRect"]});
    let mut content = vec![
        json!({"type":"text","text":format!("按画面时间描述可见事实。只分析提供的画面，不能推断音轨。{}\n{}",mapping,p["question"].as_str().unwrap_or(""))}),
    ];
    content.extend(
        blocks
            .iter()
            .map(|b| json!({"type":"image","source":b["source"]})),
    );
    vec![json!({"role":"user","content":content})]
}

async fn analyze(
    turn: &Turn,
    source: &Config,
    page: &mut Value,
    p: &Value,
    blocks: &[Value],
    expected: &Value,
) -> Result<String, RpcError> {
    let cfg = store::load_config(&turn.core)?;
    if cfg["video_analysis_default"] != *expected {
        return Err(invalid("视觉委托目标已变更，未发送"));
    }
    let (provider, model) = video::analysis_target(&cfg, expected)?;
    let mut target = source.clone();
    target.provider = provider.clone();
    target.model = model.to_owned();
    target.template["provider"] = provider["provider_id"].clone();
    let entry = provider["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == model)
        .unwrap();
    target.window = entry["context_window"]
        .as_i64()
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("视觉目标上下文窗口未知，未发送"))?;
    target.names.clear();
    target.thinking = "disabled".into();
    target.effort.clear();
    let messages = delegated_messages(page, p, blocks);
    let mut budget = fold::budget(&target, "", &messages, &json!([]), "disabled", 0)?;
    target.resolve_output(&mut budget, false);
    let mut record = usage::Record::begin(turn, &target, "video_analysis", &budget, None)?;
    let mut raw = Value::Null;
    let result = async {
        if budget["fits"] != true {
            return Err(invalid("视觉委托超过目标上下文窗口，未发送"));
        }
        let gw = Gateway::open(&turn.core.sidecar).map_err(|_| failed("视觉委托网关不可用"))?;
        let slot = reserve_gateway(turn, &gw).await?;
        let request = GatewayRequest {
            api_key: provider["api_key"].as_str().unwrap_or_default().into(),
            base_url: provider["base_url"].as_str().map(str::to_owned),
            model: model.to_owned(),
            system_prompt: None,
            messages_json: serde_json::to_string(&messages)?,
            max_tokens: budget["requestedMaxTokens"].as_i64(),
            tools_json: None,
            thinking_mode: Some("disabled".into()),
            thinking_effort: None,
            user_id: None,
        };
        authorized(turn, required(page, "videoId")?)?;
        let name=required(&blocks[0]["_video"], "tool")?;
        work::recheck(turn,name)?;
        current(turn,source,name)?;
        let latest = store::load_config(&turn.core)?;
        if latest["video_analysis_default"] != *expected
            || video::analysis_target(&latest, expected)? != (provider, model)
        {
            return Err(invalid("视觉委托已变更，未发送"));
        }
        record.media_dispatch(turn, blocks.iter().map(|b| b["_video"].clone()).collect())?;
        let mut stream = slot.start_recorded(request, history::Origin::turn(turn,&record.id).writer(&turn.core), super::dispatch_counter(turn))?;
        let mut text = String::new();
        let mut stop = turn.stop.clone();
        loop {
            let ev = tokio::select! {
                _=stop.changed()=>{stream.cancel();return Err(failed("cancelled"))},
                v=stream.next()=>v
            };
            if let Some(event @ (GatewayEvent::Done{..}|GatewayEvent::Uploaded{..}|GatewayEvent::ToolCall{..}))=&ev {
                let kind=match event {GatewayEvent::Done{..}=>"terminal",GatewayEvent::Uploaded{..}=>"uploaded",_=>"tool.requested"};
                history::Origin::turn(turn,&record.id).put(&*db(&turn.core)?,kind,None,&serde_json::to_vec(event)?)?;
            }
            match ev {
                Some(GatewayEvent::Chunk { text: s }) => text.push_str(&s),
                Some(GatewayEvent::Uploaded { sha256, bytes }) => {
                    record.uploaded(turn, sha256, bytes);
                    record.ensure_saved()?;
                }
                Some(GatewayEvent::Thinking { .. }) => {}
                Some(GatewayEvent::Done { code, usage, stop_reason, .. }) => {
                    raw = usage;
                    record.data["gatewayCode"] = json!(code);
                    record.data["stopReason"] = json!(stop_reason);
                    if crate::execution::truncated(&stop_reason) {
                        return Err(failed("视觉分析达到输出限制，结果不完整，可缩小选段后重试"));
                    }
                    if code == 0 && !text.trim().is_empty() {
                        return Ok(format!(
                            "视觉分析 {} / {} · {} 张图片\n{}",
                            provider["provider_id"],
                            model,
                            blocks.len(),
                            text
                        ));
                    }
                    return Err(failed("视觉委托未返回有效描述，未自动重试"));
                }
                _ => return Err(failed("视觉委托响应异常，未自动重试")),
            }
        }
    }
    .await;
    record.finish(
        turn,
        if result.is_ok() {
            "completed"
        } else if turn.cancelled() {
            "cancelled"
        } else {
            "failed"
        },
        &raw,
    );
    record.ensure_saved()?;
    history::Origin::turn(turn,&record.id).put(&*db(&turn.core)?,"finished",None,&serde_json::to_vec(&record.data)?)?;
    page["delegate"] = json!({"target":expected,"attemptId":record.id,"imageTokens":budget["imageTokens"],"uploaded":record.data["uploaded"]});
    result
}

fn delegation_result(mut page: Value, analysis: Result<String, RpcError>) -> RpcResult {
    page["delivery"] = json!("delegated");
    match analysis {
        Ok(text) => Ok(json!({"ok":true,"content":format!("{page}\n{text}"),"videoRead":page})),
        Err(e) if e.message == "cancelled" => Err(e),
        Err(e) => {
            // No description reached the caller. A retry must start on this
            // same page even when the decoder had computed a successor.
            page["cursor"]=page.as_object_mut().unwrap().remove("resumeCursor").unwrap_or_default();
            Ok(json!({"ok":false,"error":e.message,"videoRead":page}))
        }
    }
}

fn register_output(turn:&Turn,result:&mut Value,midi:bool)->Result<(),RpcError>{
    use crate::native::audio_outputs::{Author,export};
    let member=turn.member().ok_or_else(||invalid("需要群成员"))?;
    let execution=turn.work_execution.as_deref().ok_or_else(||invalid("execution_permission_required"))?;
    let owner=format!("member/{}/{member}",turn.sid);
    export(&turn.core,&owner,Some(Author{sid:&turn.sid,member,execution}),result,midi)
}

pub async fn tool(turn: &Turn, cfg: &Config, call: &Value) -> RpcResult {
    let p = &call["input"];
    let name = required(call, "name")?;
    let mut stop=turn.stop.clone();
    turn.check()?;
    let lane=turn.video.lock().unwrap().lane.clone();
    let _reservation=tokio::select! {
        biased;
        _=stop.changed()=>return Err(failed("cancelled")),
        slot=lane.lock()=>slot,
    };
    if name == "music_compose_midi" {
        let member = turn.member().ok_or_else(|| invalid("需要群成员"))?;
        guard_call(turn, cfg, call)?;
        let seq = compose_base(name, p)?
            .map(|id| attachment_limit(turn, id))
            .transpose()?
            .unwrap_or(i64::MAX);
        let mut result = tokio::select! {
            biased;
            _=stop.changed()=>return Err(failed("cancelled")),
            r=crate::native::transcription::compose_member(&turn.core,&turn.sid,member,turn.work_execution.as_deref(),seq,p)=>r?,
        };
        guard_call(turn, cfg, call)?;
        result["source"] = json!("local");
        let text = result.to_string();
        return Ok(json!({"ok":true,"content":text,"audioRead":result}));
    }
    if crate::native::editing::NAMES.contains(&name) {
        let id=reference(name,p).ok_or_else(||invalid("需要首段群附件"))?;
        if name!="audio_preview"&&turn.work_execution.is_none(){return Err(invalid("execution_permission_required"))}
        let owner=format!("member/{}/{}",turn.sid,turn.member().ok_or_else(||invalid("需要群成员"))?);
        let load=|key:&str|{
           if !key.starts_with("vid_"){return Err(invalid("需要可见群附件"))}
           guard_reference(turn,cfg,name,key)?;
           authorized(turn,key)
        };
        guard_call(turn,cfg,call)?;
        let mut q=p.clone();q["audioId"]=json!(id);
        let mut result=tokio::select!{biased;_=stop.changed()=>return Err(failed("cancelled")),r=crate::native::editing::run(&turn.core,name,&q,&owner,load)=>r?};
        guard_call(turn,cfg,call)?;
        if name=="audio_export" {register_output(turn,&mut result,false)?;}
        return Ok(json!({"ok":true,"content":result.to_string(),"audioRead":result}))
    }
    if music::NAMES.contains(&name)||crate::native::transcription::NAMES.contains(&name){
        let id=reference(name,p).ok_or_else(||invalid("需要群附件 audio_id"))?;
        guard_call(turn,cfg,call)?;
        let v=authorized(turn,id)?;
        let b=music::other(name,p)?.map(|id|authorized(turn,id)).transpose()?;
        let mut result=tokio::select!{_=stop.changed()=>return Err(failed("cancelled")),r=music::dispatch(&turn.core,name,&v,b.as_ref(),p)=>r?};
        guard_call(turn,cfg,call)?;
        authorized(turn,id)?;
        result["source"]=json!("local");
        if name=="music_midi" {register_output(turn,&mut result,true)?;}
        result.as_object_mut().unwrap().remove("wav");
        let text=result.to_string();
        result.as_object_mut().unwrap().remove("music");
        if let Some(o)=result["other"].as_object_mut(){o.remove("music");}
        return Ok(json!({"ok":true,"content":text,"audioRead":result}))
    }
    let (tokens,available)=turn.video.lock().unwrap().available(call);
    if matches!(name,"audio_overview"|"read_audio_section"|"read_audio"){
        let id=reference(name,p).ok_or_else(||invalid("需要群附件 audio_id"))?;
        guard_reference(turn,cfg,name,id)?;
        let v=authorized(turn,id)?;
        let mut result=if name=="read_audio"{
            if !direct(cfg,name){return Err(invalid("未声明可用的音频通道"))}
            let c=tokio::select!{_=stop.changed()=>return Err(failed("cancelled")),v=audio::decode(&turn.core,&v,p)=>v?};
            let range=audio::coverage(&v,&c,p,audio::end_ms(&turn.core,&v,p).await?);
            let reserve=((c.len() as u64*1024).div_ceil(c.format.rate as u64)) as usize;
            if reserve>tokens as usize || (44+c.samples.len()*2).div_ceil(3)*4>available{return Err(invalid("音频超过可用预算，请缩短选段"))}
            let bytes=audio::wave(&c);
            let key=required(call,"id")?;
            let block=json!({"type":"audio","source":{"type":"base64","media_type":"audio/wav","data":STANDARD.encode(&bytes)},
             "_grant":turn.work_execution,"_video":{"videoId":id,"audioId":id,"tool":name,"mode":"audio","delivery":"extracted","bytes":bytes.len(),"callId":key,"reserve":reserve,"startMs":range["startMs"],"endMs":range["endMs"]}});
            guard_reference(turn,cfg,name,id)?;
            history::event(turn,"media.extracted",&json!({"id":key,"blocks":[block]}))?;
            turn.video.lock().unwrap().pending.insert(key.into(),vec![block]);
            range
        }else{tokio::select!{_=stop.changed()=>return Err(failed("cancelled")),r=audio::analyze(&turn.core,&v,p)=>r?}};
        authorized(turn,id)?;
        guard_reference(turn,cfg,name,id)?;
        result["source"]=json!(if name=="read_audio"{"extracted"}else{"local"});
        return Ok(json!({"ok":true,"content":result.to_string(),"audioRead":result}))
    }
    if turn.member().is_some() && p.get("video_id").is_some() {
        guard_reference(turn,cfg,name,required(p,"video_id")?)?;
    }
    let v = match (p.get("video_id"), p.get("path")) {
        (Some(_),None) => authorized(turn,required(p,"video_id")?)?,
        (None,Some(_)) => private::open(turn,cfg,name,required(p,"path")?).await?,
        _ => return Err(invalid("请只提供 video_id 或 path 之一")),
    };
    if v.audio_only()||v.midi(){return Err(invalid("音频请使用音频读取工具"))}
    let id = v.id.as_str();
    let key = required(call, "id")?;
    if name == "read_video" {
        if !native(cfg) {
            return Err(invalid("未声明可用的原生视频输入"));
        }
        let (bytes, a, b) = tokio::select! {_=stop.changed()=>return Err(failed("cancelled")),v=v.clip(&turn.core,p)=>v?};
        authorized(turn, id)?;
        guard_reference(turn,cfg,name,id)?;
        let mut block = native_block(id, &bytes, a, b)?;
        block["_grant"] = json!(turn.work_execution);
        block["_video"]["tool"] = json!(name);
        block["_video"]["delivery"] = json!("extracted");
        block["_video"]["callId"] = json!(key);
        let info = block["_video"].clone();
        if block["_video"]["reserve"].as_u64().unwrap_or_default() > tokens as u64
            || block["source"]["data"].as_str().unwrap().len() > available
        {
            return Err(invalid(
                "视频片段超过本次请求容量或剩余上下文，未发送，可缩短范围或读取连续帧",
            ));
        }
        history::event(turn,"media.extracted",&json!({"id":key,"blocks":[block]}))?;
        turn.video.lock().unwrap().pending.insert(key.into(), vec![block]);
        return Ok(
            json!({"ok":true,"content":format!("已提取原生视频片段，待提交 {info}"),"videoRead":info}),
        );
    }
    let direct = pictures(cfg);
    let mut expected = Value::Null;
    if !direct {
        let global = store::load_config(&turn.core)?;
        expected = global["video_analysis_default"].clone();
        if video::analysis_target(&global, &global["video_analysis_default"]).is_err() {
            return Ok(
                json!({"ok":true,"content":format!("{} 仅有元数据。无法接收画面且未授权视觉委托。",v.info())}),
            );
        }
    }
    let overview = name == "video_overview";
    let owner = json!([turn.sid, turn.member(), turn.run_id]).to_string();
    let cache_key = json!([v.sha, id, name, p]).to_string();
    let mut slots=if cfg.external() && !overview { 1 } else { 16 };
    if direct && !cfg.external() {
        slots=if overview { tokens.saturating_sub(1024).div_euclid(256).min(16) }
            else { (tokens/1280).min(16) };
    }
    if !overview {
        slots=slots.min(call["frameLimit"].as_u64().unwrap_or(16) as usize);
    }
    let bytes=available.min(12*1024*1024);
    if slots==0 || bytes==0 {
        return Err(invalid("当前请求的上下文或图片预算不足，未推进游标，可从同一位置继续"));
    }
    let cached = {
        let s=turn.video.lock().unwrap();
        s.cache.as_ref().filter(|(k,_)|k==&cache_key).map(|(_,v)|v.clone())
    };
    let cached=cached.filter(|p| {
        p["samples"].as_array().is_some_and(|a|a.len()<=slots)
            && p["imageBytesBase64"].as_u64().unwrap_or(0) <= bytes as u64
    });
    let hit=cached.is_some();
    let mut page = if let Some(page) = cached {
        page
    } else {
        tokio::select! {_=stop.changed()=>return Err(failed("cancelled")),page=video::page(&turn.core,&v,p,overview,&owner,slots,bytes)=>page?}
    };
    authorized(turn, id)?;
    guard_reference(turn,cfg,name,id)?;
    if !hit {
        turn.video.lock().unwrap().cache = Some((cache_key, page.clone()));
    }
    page["cacheHit"]=json!(hit);
    if hit {page["decodedSelections"]=json!(0);}
    page["callId"] = json!(key);
    let images = page.as_object_mut().unwrap().remove("images").unwrap();
    if images.as_array().is_some_and(Vec::is_empty){
        work::recheck(turn,name)?;
        page["delivery"]=json!("no_picture");
        return Ok(json!({"ok":true,"content":page.to_string(),"videoRead":page}))
    }
    let blocks:Vec<_>=images.as_array().unwrap().iter().enumerate().map(|(i,image)|json!({
        "type":"image","source":{"type":"base64","media_type":"image/jpeg","data":image},
        "_grant":turn.work_execution,"_video":{"videoId":id,"tool":name,"callId":key,"mode":page["mode"],"audio":"not_read","transcript":"not_provided","pixelRect":page["pixelRect"],"samples":if overview{page["samples"].clone()}else{json!([page["samples"][i]])}}
    })).collect();
    if !direct {
        let analysis = analyze(turn, cfg, &mut page, p, &blocks, &expected).await;
        authorized(turn, id)?;
        work::recheck(turn, name)?;
        if analysis.is_err() { page["resumeCursor"]=p["cursor"].clone(); }
        return delegation_result(page, analysis);
    }
    page["delivery"] = json!("extracted");
    if cfg.external() {
        page["delivery"] = json!("bridge");
        return Ok(
            json!({"ok":true,"content":page.to_string(),"videoRead":page,"videoImages":images}),
        );
    }
    history::event(turn,"media.extracted",&json!({"id":key,"blocks":blocks}))?;
    turn.video
        .lock()
        .unwrap()
        .pending
        .insert(key.into(), blocks);
    Ok(json!({"ok":true,"content":page.to_string(),"videoRead":page}))
}
