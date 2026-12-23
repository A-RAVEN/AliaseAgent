//! Local media. Only the authenticated transport may mutate drafts. Agent tools
//! use a message/roster check independent of RPC upload ownership.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
pub(super) mod decoder;
mod read;
#[cfg(test)]
pub(crate) mod tests;
pub(super) use decoder::{Index,probe};
const PART: usize = 512 * 1024;
pub const MAX_BYTES: usize = 32 * 1024 * 1024;
fn bad(s: &str) -> RpcError {
    RpcError::invalid(s)
}
fn key<'a>(p: &'a Value, k: &str) -> Result<&'a str, RpcError> {
    p[k].as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad(k))
}
fn missing() -> RpcError {
    bad("视频不存在或无权读取")
}
pub fn scope(device: Option<&str>) -> String {
    device
        .map(|s| format!("device/{s}"))
        .unwrap_or("local".into())
}
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub struct Video {
    pub id: String,
    pub sha: String,
    pub index: Index,
    pub bytes: Vec<u8>,
}
impl Video {
    pub fn audio_only(&self)->bool {self.index.width==0 && self.index.audio && self.index.pts.is_empty()}
    pub fn midi(&self)->bool {self.index.width==0 && !self.index.audio && self.bytes.starts_with(b"MThd")}
    pub fn info(&self) -> Value {
        if self.midi(){return json!({"videoId":self.id,"filename":self.index.filename,"sha256":self.sha,"bytes":self.bytes.len(),"mimeType":"audio/midi","hasAudio":false})}
        if self.audio_only(){return audio::info(self)}
        json!({"editAvailable":editing::enabled(),"notesAvailable":transcription::enabled(),"musicAvailable":music::enabled(),"videoId":self.id,"filename":self.index.filename,"sha256":self.sha,"bytes":self.bytes.len(),"width":self.index.width,"height":self.index.height,
        "durationMs":self.index.end as f64/1000.,"frames":self.index.pts.len(),"hasAudio":self.index.audio,"mimeType":"video/mp4"})
    }
    pub async fn clip(&self, core: &Core, p: &Value) -> Result<(Vec<u8>, i64, i64), RpcError> {
        if self.audio_only()||self.midi(){return Err(bad("音频没有画面"))}
        let (a, b) = read::range(&self.index, p, false)?;
        if a == 0 && b == self.index.end {
            return Ok((self.bytes.clone(), a, b));
        }
        let start = self
            .index
            .pts
            .iter()
            .copied()
            .find(|t| *t >= a && *t < b)
            .ok_or_else(|| bad("区间内无视频帧"))?;
        Ok((decoder::clip(core, &self.bytes, start, b).await?, start, b))
    }
}
pub(super) const VISIBLE:&str = " FROM videos v LEFT JOIN messages m ON m.id=v.message_id AND m.session_id=v.session_id
     WHERE v.id=?1 AND ((?3='' AND v.scope=?2 AND v.session_id IS NULL AND v.author IS NULL)
       OR (m.visibility='public' AND EXISTS(SELECT 1 FROM json_each(m.attachments) WHERE json_extract(value,'$.id')=v.id)
         AND (?3='' OR (m.session_id=?3 AND m.seq<=?5 AND EXISTS(SELECT 1 FROM group_members g
         WHERE g.group_session_id=m.session_id AND g.id=?4 AND g.removed_at IS NULL AND m.seq>coalesce(g.history_after_seq,-1))))))";

pub(super) fn check_visible(core:&Core,id:&str,sid:&str,member:&str,seq:i64)->Result<(),RpcError>{
    let db=core.db.lock().unwrap();
    audio_outputs::check(&db,id,Some((sid,member,seq)),None)?;
    db.query_row(&format!("SELECT 1{VISIBLE}"),
        params![id,"",sid,member,seq],|_|Ok(())).optional()?.ok_or_else(missing)
}

/// 成员私有成品（生成后已取回、尚未公开）：只放行本机可信入口的 video.inspect / video.read，
/// 按视频 ID 核对；设备入口不回退（不得自报 groupId/memberId 读别人的私有成品）。
fn member_artifact(core: &Core, id: &str, local: bool, allowed: bool) -> Option<Video> {
    if !local || !allowed {
        return None;
    }
    let (sha, meta, bytes): (String, String, Vec<u8>) = {
        let db = core.db.lock().unwrap();
        db.query_row(
            "SELECT v.sha,v.timeline,v.media FROM videos v JOIN video_jobs j ON j.video=v.id AND j.sid=v.session_id AND j.member=v.author AND j.status='ready' WHERE v.id=?1 AND v.message_id IS NULL",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional().ok()??
    };
    Some(Video { id: id.into(), sha, index: serde_json::from_str(&meta).ok()?, bytes })
}

pub fn load(
    core: &Core,
    id: &str,
    scope: &str,
    member: Option<(&str, &str, i64)>,
) -> Result<Video, RpcError> {
    let db = core.db.lock().unwrap();
    audio_outputs::check(&db,id,member,None)?;
    let (sid, mid, seq) = member.unwrap_or_default();
    let (sha,meta,bytes):(String,String,Vec<u8>)=db.query_row(
    &format!("SELECT v.sha,v.timeline,v.media{VISIBLE}"),
    params![id,scope,sid,mid,seq],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?.ok_or_else(missing)?;
    drop(db);
    Ok(Video {
        id: id.into(),
        sha,
        bytes,
        index: serde_json::from_str(&meta)?,
    })
}
fn begin(core: &Core, p: &Value, owner: &str) -> RpcResult {
    let len = p["bytes"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= MAX_BYTES as u64)
        .ok_or_else(|| bad("视频须在 32 MiB 以内"))?;
    let group = p["groupId"].as_str();
    let sha = p["sha256"].as_str();
    if sha.is_some_and(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(bad("无效 SHA-256"));
    }
    let db = core.db.lock().unwrap();
    db.execute(
        "DELETE FROM video_uploads WHERE touched<?",
        [now_ms() - 3600000],
    )?;
    if let Some(g) = group
        && !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=? AND kind='group')",
            [g],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(bad("群不存在"));
    }
    if db.query_row(
        "SELECT COUNT(*) FROM video_uploads WHERE scope=?",
        [owner],
        |r| r.get::<_, usize>(0),
    )? >= 4
    {
        return Err(bad("未完成的视频上传过多"));
    }
    let id = format!("vid_{}", new_id());
    db.execute(
        "INSERT INTO video_uploads VALUES(?,?,?,?,?,?)",
        params![id, owner, group, len, sha, now_ms()],
    )?;
    Ok(
        json!({"uploadId":id,"partBytes":PART,"maxBytes":MAX_BYTES,"maxFrames":decoder::MAX_FRAMES,"maxDurationMs":600000,"maxPixels":8294400}),
    )
}
fn part(core: &Core, p: &Value, owner: &str, id: &str) -> RpcResult {
    let n = p["part"]
        .as_u64()
        .filter(|n| *n < 64)
        .ok_or_else(|| bad("无效分块编号"))?;
    let raw = key(p, "data")?;
    if raw.len() > PART.div_ceil(3) * 4 {
        return Err(bad("分块过大"));
    }
    let data = STANDARD.decode(raw).map_err(|_| bad("视频分块编码错误"))?;
    let db = core.db.lock().unwrap();
    let len = db
        .query_row(
            "SELECT expected FROM video_uploads WHERE id=? AND scope=?",
            params![id, owner],
            |r| r.get::<_, usize>(0),
        )
        .optional()?
        .ok_or_else(missing)?;
    if data.is_empty() || data.len() != len.saturating_sub(n as usize * PART).min(PART) {
        return Err(bad("分块长度不符"));
    }
    let total = db.query_row(
        "SELECT COUNT(*) FROM video_parts WHERE upload=?",
        [id],
        |r| r.get::<_, u64>(0),
    )?;
    if n == total {
        db.execute(
            "INSERT INTO video_parts VALUES(?,?,?)",
            params![id, n, data],
        )?;
    } else if n > total
        || !db.query_row(
            "SELECT data=? FROM video_parts WHERE upload=? AND part=?",
            params![data, id, n],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(bad("分块乱序或内容冲突"));
    }
    db.execute(
        "UPDATE video_uploads SET touched=? WHERE id=?",
        params![now_ms(), id],
    )?;
    Ok(json!({"accepted":n}))
}
async fn finish(core: &Core, id: &str, owner: &str, filename:Option<&str>) -> RpcResult {
    let (bytes, expected) = {
        let db = core.db.lock().unwrap();
        let Some((size, sha)) = db
            .query_row(
                "SELECT expected,sha FROM video_uploads WHERE id=? AND scope=?",
                params![id, owner],
                |r| Ok((r.get::<_, usize>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?
        else {
            drop(db);
            return Ok(load(core, id, owner, None)?.info());
        };
        let mut bytes = Vec::with_capacity(size);
        let mut q = db.prepare("SELECT data FROM video_parts WHERE upload=? ORDER BY part")?;
        for b in q.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
            bytes.extend(b?)
        }
        if bytes.len() != size {
            return Err(bad("分块尚未上传完毕"));
        }
        (bytes, sha)
    };
    let sha = digest(&bytes);
    let probe = if expected.is_some_and(|s| !s.eq_ignore_ascii_case(&sha)) {
        Err(bad("视频指纹不符"))
    } else {
        (if audio::extension(filename) {audio::probe(core,&bytes).await} else {decoder::probe(core,&bytes).await}).map(|mut index| {
            index.filename=filename.filter(|s|!s.is_empty() && s.len()<=1024 && !s.contains(['/', '\\',':']) && !s.chars().any(char::is_control)).map(str::to_owned);
            index
        })
    };
    let mut db = core.db.lock().unwrap();
    let tx = db.transaction()?;
    if let Ok(index) = &probe {
        tx.execute("INSERT INTO videos(id,scope,draft_group,sha,media,timeline,created_at) SELECT id,scope,group_id,?,?,?,? FROM video_uploads WHERE id=? AND scope=?",params![sha,bytes,serde_json::to_string(index)?,now_ms(),id,owner])?;
    }
    let removed = tx.execute(
        "DELETE FROM video_uploads WHERE id=? AND scope=?",
        params![id, owner],
    )?;
    tx.commit()?;
    if removed == 0 {
        return Err(missing());
    }
    Ok(Video {
        id: id.into(),
        sha,
        index: probe?,
        bytes,
    }
    .info())
}
pub async fn rpc(core: &Core, method: &str, p: &Value, device: Option<&str>) -> RpcResult {
    let owner = scope(device);
    if method == "video.upload.begin" {
        return begin(core, p, &owner);
    }
    if method.starts_with("video.upload.") {
        let id = key(p, "uploadId")?;
        return match method {
            "video.upload.part" => part(core, p, &owner, id),
            "video.upload.finish" => finish(core, id, &owner,p["filename"].as_str()).await,
            "video.upload.abort" => {
                core.db.lock().unwrap().execute(
                    "DELETE FROM video_uploads WHERE id=? AND scope=?",
                    params![id, owner],
                )?;
                Ok(json!({"aborted":true}))
            }
            _ => Err(bad("未知视频上传操作")),
        };
    }
    let id = key(p, "videoId")?;
    if method == "video.remove" {
        let db=core.db.lock().unwrap();
        if db.query_row("SELECT EXISTS(SELECT 1 FROM audio_outputs o JOIN videos v USING(id) WHERE id=? AND o.owner=? AND v.session_id IS NULL AND v.author IS NULL)",params![id,owner],|r|r.get::<_,bool>(0))? {
            return Ok(json!({"removed":true}))
        }
        if db.execute(
            "DELETE FROM videos WHERE id=? AND scope=? AND session_id IS NULL AND author IS NULL",
            params![id, owner],
        )? != 1
        {
            return Err(missing());
        }
        return Ok(json!({"removed":true}));
    }
    let v = match load(core, id, &owner, None) {
        Ok(v) => v,
        Err(err) => match member_artifact(core, id, device.is_none(), matches!(method, "video.inspect" | "video.read")) {
            Some(v) => v,
            None => return Err(err),
        },
    };
    match method {
        "video.inspect" => {
            let mut info=v.info();
            audio_outputs::describe(core,&owner,&v,p,&mut info)?;
            Ok(info)
        },
        "video.read" => {
            let a = p["offset"].as_u64().unwrap_or(0) as usize;
            let n = p["length"].as_u64().unwrap_or(PART as u64) as usize;
            if a >= v.bytes.len() || n == 0 || n > PART {
                return Err(bad("读取范围无效"));
            }
            let end = (a + n).min(v.bytes.len());
            Ok(
                json!({"data":STANDARD.encode(&v.bytes[a..end]),"nextOffset":end,"eof":end==v.bytes.len()}),
            )
        }
        "video.overview" | "video.frames" => {
            if v.audio_only()||v.midi(){return Err(bad("音频没有画面"))}
            let page = read::page(
                core,
                &v,
                p,
                method == "video.overview",
                &owner,
                31,
                12 * 1024 * 1024,
            )
            .await?;
            load(core, id, &owner, None)?;
            Ok(page)
        }
        _ => Err(bad("未知视频操作")),
    }
}
pub use read::page;

// The normal gateway adds /v1/messages to a configured root. A direct
// endpoint for another protocol cannot accept that envelope.
pub fn messages_route(provider: &Value) -> bool {
    if !provider["kind"].as_str().unwrap_or("").is_empty() {
        return false;
    }
    let Some(base) = provider["base_url"].as_str() else {
        return false;
    };
    let Ok(url) = reqwest::Url::parse(base) else {
        return false;
    };
    let path = url.path().trim_end_matches('/').to_ascii_lowercase();
    matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.query().is_none()
        && url.fragment().is_none()
        && ![
            "/messages",
            "/chat/completions",
            "/responses",
            ":generatecontent",
        ]
        .iter()
        .any(|suffix| path.ends_with(suffix))
}

/// Resolve an already recorded tool call against the actual attempt, never
/// against the last request made by this member. This is read-only metadata.
pub fn annotate(
    db: &rusqlite::Connection,
    sid: &str,
    member: &str,
    call: &mut Value,
) -> Result<(), RpcError> {
    let key_name=if call["audioRead"].is_object(){"audioRead"}else{"videoRead"};
    if !call[key_name].is_object() {
        return Ok(());
    }
    let (Some(run), Some(key)) = (call["runId"].as_str(), call["id"].as_str()) else {
        return Ok(());
    };
    let row=db.query_row("SELECT status,json_extract(record,'$.uploaded'),json_extract(record,'$.stage'),attempt_id
       FROM gateway_attempts g WHERE session_id=? AND member_id=? AND run_id=?
       AND EXISTS(SELECT 1 FROM json_each(g.record,'$.videoDeliveries') d WHERE json_extract(d.value,'$.callId')=?)
       ORDER BY ordinal DESC LIMIT 1",params![sid,member,run,key],|r|Ok((r.get::<_,String>(0)?,r.get::<_,bool>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?))).optional()?;
    if let Some((status, uploaded, stage, attempt)) = row {
        call[key_name]["attempt"] =
            json!({"status":status,"uploaded":uploaded,"stage":stage,"attemptId":attempt});
    }
    Ok(())
}

pub fn declaration(entry: &Value) -> &'static str {
    modality(entry,"video")
}
pub fn audio_route(provider:&Value,entry:&Value)->bool{
 messages_route(provider)&&modality(entry,"audio")=="declared" &&
 entry["native_endpoints"].as_array().is_some_and(|a|a.iter().any(|x|x=="/v1/messages"))
}
pub fn modality(entry:&Value,kind:&str)->&'static str{
    match entry["modalities"]["input"].as_array() {
        Some(a)
            if !a.is_empty()
                && a.iter()
                    .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty())) =>
        {
            if a.iter().any(|s| s == kind) {
                "declared"
            } else {
                "unsupported"
            }
        }
        _ => "unknown",
    }
}

pub fn analysis_target<'a>(cfg: &'a Value, t: &'a Value) -> Result<(&'a Value, &'a str), RpcError> {
    let id = key(t, "provider_id")?;
    let model = key(t, "model")?;
    let provider = cfg["providers"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .find(|p| {
            p["provider_id"] == id
                && messages_route(p)
                && p["models"].as_array().is_some_and(|entries| {
                    entries.iter().any(|e| {
                        e["id"] == model
                            && e["context_window"].as_i64().is_some_and(|v| v > 0)
                            && e["kind"] != "video"
                            && declaration(e) != "unknown"
                            && e["modalities"]["input"]
                                .as_array()
                                .is_some_and(|a| a.iter().any(|v| v == "image"))
                    })
                })
        })
        .ok_or_else(|| bad("请指定目录中支持图片的视觉目标"))?;
    Ok((provider, model))
}
