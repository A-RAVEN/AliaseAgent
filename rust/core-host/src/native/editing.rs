//! Immutable edits. Clients cannot submit rendered bytes, file paths or ownership.
use super::*;
use video::Video;
pub const NAMES: [&str; 3] = ["audio_edit", "audio_preview", "audio_export"];
pub fn enabled() -> bool {
    cfg!(feature = "editing") && env::var_os("ALIASAGENT_DISABLE_AUDIO_EDIT").is_none()
}
fn bad(msg: &str) -> RpcError {
    RpcError::invalid(msg)
}
pub async fn rpc(core: &Core, op: &str, p: &Value, device: Option<&str>) -> RpcResult {
    let owner = video::scope(device);
    run(core, op, p, &owner, |id| {
        video::load(core, id, &owner, None)
    })
    .await
}
#[cfg(not(feature = "editing"))]
pub async fn run(
    _: &Core,
    _: &str,
    _: &Value,
    _: &str,
    _: impl Fn(&str) -> Result<Video, RpcError>,
) -> RpcResult {
    Err(bad("此构建没有音频编辑模块"))
}
#[cfg(feature = "editing")]
pub use local::run;
#[cfg(feature = "editing")]
mod local {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use rusqlite::{OptionalExtension, params};
    use serde::{Deserialize, Serialize};
    use std::sync::LazyLock;
    #[derive(Debug, Deserialize, Serialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Source {
        audio_id: String,
        #[serde(default)]
        track: u32,
        first: u64,
        end: u64,
    }
    type Key = (String, String, String);
    static CALLS: LazyLock<Mutex<HashMap<Key, Arc<AtomicBool>>>> = LazyLock::new(Default::default);
    struct Job(Key, Arc<AtomicBool>);
    impl Drop for Job {
        fn drop(&mut self) {
            self.1.store(true, Ordering::Release);
            CALLS
                .lock()
                .unwrap()
                .retain(|_, v| !Arc::ptr_eq(v, &self.1));
        }
    }
    fn source(p: &Value) -> Result<&str, RpcError> {
        p["audioId"]
            .as_str()
            .or(p["audio_id"].as_str())
            .filter(|a| a.starts_with("vid_"))
            .ok_or_else(|| bad("请选择群音频附件"))
    }
    fn verify(
        info: &Value,
        load: &impl Fn(&str) -> Result<Video, RpcError>,
    ) -> Result<(), RpcError> {
        for entry in info["origins"]
            .as_array()
            .ok_or_else(|| bad("版本资料损坏"))?
        {
            if load(source(entry)?)?.sha != entry["sha256"] {
                return Err(bad("素材已变化，请重新选取"));
            }
        }
        Ok(())
    }
    fn get(
        core: &Core,
        owner: &str,
        id: &str,
        version: &str,
        load: &impl Fn(&str) -> Result<Video, RpcError>,
    ) -> RpcResult {
        let saved: String = core
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT info FROM audio_versions WHERE owner=? AND anchor=? AND version=?",
                params![owner, id, version],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| bad("找不到有权查看的混音版本"))?;
        let info: Value = serde_json::from_str(&saved)?;
        verify(&info, load)?;
        Ok(info)
    }
    fn bytes(
        core: &Core,
        owner: &str,
        id: &str,
        v: &str,
        offset: u64,
        count: u64,
    ) -> Result<Vec<u8>, RpcError> {
        Ok(core.db.lock().unwrap().query_row("SELECT substr(wav,?4+1,?5) FROM audio_versions WHERE owner=?1 AND anchor=?2 AND version=?3",params![owner,id,v,offset,count],|r|r.get(0))?)
    }
    pub async fn run(
        core: &Core,
        op: &str,
        p: &Value,
        owner: &str,
        load: impl Fn(&str) -> Result<Video, RpcError>,
    ) -> RpcResult {
        if !enabled() {
            return Err(bad("剪辑混音未启用"));
        }
        let id = source(p)?;
        let request = p["requestId"].as_str().unwrap_or_default();
        let key = (owner.to_owned(), id.to_owned(), request.to_owned());
        if op == "audio.cancel" {
            let map = CALLS.lock().unwrap();
            let job = map.get(&key);
            if let Some(f) = job {
                f.store(true, Ordering::Release)
            }
            return Ok(json!({"cancelled":job.is_some()}));
        }
        load(id)?;
        if p.get("dest").is_some() || p.get("path").is_some() {
            return Err(bad("保存路径仅能由本机另存指定"));
        }
        if op == "audio.versions" {
            let versions:Vec<String>=core.db.lock().unwrap().prepare("SELECT version FROM audio_versions WHERE owner=? AND anchor=? ORDER BY rowid DESC")?.query_map(params![owner,id],|r|r.get(0))?.collect::<Result<_,_>>()?;
            let mut list = vec![];
            for v in versions {
                if let Ok(info) = get(core, owner, id, &v, &load) {
                    list.push(json!({"version":v,"createdAt":info["createdAt"],"durationMs":info["report"]["durationMs"],"parent":info["parent"]}));
                }
            }
            return Ok(json!({"versions":list}));
        }
        if !matches!(op, "audio.edit" | "audio_edit") {
            let version = p["version"]
                .as_str()
                .ok_or_else(|| bad("请选择一个已保存版本"))?;
            let mut info = get(core, owner, id, version, &load)?;
            let len = info["bytes"].as_u64().ok_or_else(|| bad("成品资料损坏"))?;
            if op == "audio_export" {
                let data = bytes(core, owner, id, version, 0, len)?;
                if video::digest(&data) != info["sha256"] {
                    return Err(bad("成品校验失败"));
                }
                let dir = core.root.join("audio-exports");
                fs::create_dir_all(&dir)?;
                let filename = format!("mix-{}.wav", new_id());
                verify(&info, &load)?;
                let path = dir.join(&filename);
                let mut f = File::create_new(&path)?;
                if let Err(e) = f
                    .write_all(&data)
                    .and_then(|_| f.sync_all())
                    .and_then(|_| verify(&info, &load).map_err(io::Error::other))
                {
                    drop(f);
                    let _ = fs::remove_file(path);
                    return Err(e.into());
                }
                info["privateFile"] = json!(filename);
            } else if matches!(op, "audio.preview" | "audio.export") {
                let start = p
                    .get("offset")
                    .map_or(Some(0), Value::as_u64)
                    .filter(|x| *x < len)
                    .ok_or_else(|| bad("文件位置无效"))?;
                let data = bytes(core, owner, id, version, start, 512 * 1024)?;
                verify(&info, &load)?;
                let end = start + data.len() as u64;
                info["wav"] = json!(STANDARD.encode(&data));
                info["offset"] = json!(start);
                if end < len {
                    info["nextOffset"] = json!(end);
                }
            }
            return Ok(info);
        }
        let src: Vec<Source> = serde_json::from_value(p["sources"].clone())
            .map_err(|_| bad("请选择素材和采样范围"))?;
        let plan: audio_edit::Plan = serde_json::from_value(p["plan"].clone())
            .map_err(|_| bad("编辑参数无效，请检查音量、时间和声道"))?;
        if src.first().is_none_or(|s| s.audio_id != id) || src.len() != plan.clips.len() {
            return Err(bad("首段须来自原片，每个片段都需要对应素材"));
        }
        if !p["parent"].is_null() {
            get(
                core,
                owner,
                id,
                p["parent"].as_str().ok_or_else(|| bad("版本无效"))?,
                &load,
            )?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let key = if request.is_empty() {
            (key.0, key.1, new_id())
        } else {
            key
        };
        {
            let mut map = CALLS.lock().unwrap();
            if map.contains_key(&key) {
                return Err(bad("本次混音已经开始"));
            }
            map.insert(key.clone(), stop.clone());
        }
        let job = Job(key, stop.clone());
        let mut origins = vec![];
        let mut inputs = vec![];
        let mut total = 0usize;
        for s in &src {
            if stop.load(Ordering::Acquire) {
                return Err(bad("混音已取消"));
            }
            let v = load(&s.audio_id)?;
            let c = audio::decode_at(core, &v, &json!({"track":s.track}), Some((s.first, s.end)))
                .await?;
            if c.len() as u64 != s.end - s.first {
                return Err(bad("音轨不足或片段超过解码缓存，请分段选取，原版保留"));
            }
            total += c.samples.len();
            if total > 256 * 1024 * 1024 / 4 {
                return Err(bad("输入超过浮点缓存，请拆段处理，原版保留"));
            }
            origins.push(json!({"audioId":v.id,"sha256":v.sha,"track":c.format,"first":s.first,"end":s.end,"filename":v.index.filename}));
            inputs.push(c);
        }
        let spec = json!(plan);
        let (report, wav) = tokio::task::spawn_blocking(move || {
            let mix = audio_edit::render(&plan, &inputs, &stop).map_err(|e| bad(&e))?;
            Ok::<_, RpcError>((mix.report, audio::wave(&mix.audio)))
        })
        .await
        .map_err(|_| bad("剪辑中断，已保存版本仍可用"))??;
        let mut info = json!({"audioId":id,"parent":p["parent"],"sources":src,"origins":origins,"plan":spec,"report":report,"renderer":audio_edit::VERSION,"bytes":wav.len(),"sha256":video::digest(&wav)});
        let version = video::digest(info.to_string().as_bytes());
        info["version"] = json!(version);
        info["createdAt"] = json!(chrono::Utc::now().to_rfc3339());
        verify(&info, &load)?;
        {
            let mut gate = CALLS.lock().unwrap();
            if job.1.load(Ordering::Acquire) {
                return Err(bad("混音已取消，已保存版本仍可用"));
            }
            core.db.lock().unwrap().execute("INSERT OR IGNORE INTO audio_versions(owner,anchor,version,info,wav) VALUES(?,?,?,?,?)",params![owner,id,version,info.to_string(),wav])?;
            gate.remove(&job.0);
        }
        drop(job);
        get(core, owner, id, &version, &load)
    }
}
