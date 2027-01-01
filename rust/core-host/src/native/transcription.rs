//! Host authorization surrounds this module in music::rpc and chat::model::media.
use super::*;
#[cfg(feature = "transcription")]
use base64::{Engine, engine::general_purpose::STANDARD};
use video::Video;
pub const NAMES: [&str; 4] = ["music_notes", "music_parts", "music_midi", "music_compose_midi"];
pub fn enabled() -> bool {
    cfg!(feature = "transcription")
        && music::enabled()
        && std::env::var_os("ALIASAGENT_DISABLE_TRANSCRIPTION").is_none()
}
fn invalid(s: &str) -> RpcError {
    RpcError::invalid(s)
}
#[cfg(not(feature = "transcription"))]
pub async fn run(_: &Core, _: &str, _: &Video, _: Option<&Video>, _: &Value) -> RpcResult {
    Err(invalid("当前构建没有读谱模块"))
}
#[cfg(not(feature = "transcription"))]
pub async fn rpc(_: &Core, _: &str, _: &Value) -> RpcResult {
    Err(invalid("当前构建没有读谱模块"))
}
#[cfg(not(feature = "transcription"))]
pub async fn compose_member(
    _: &Core,
    _: &str,
    _: &str,
    _: Option<&str>,
    _: i64,
    _: &Value,
) -> RpcResult {
    Err(invalid("当前构建没有读谱模块"))
}
#[cfg(feature = "transcription")]
pub use local::{compose_member, rpc, run};
#[cfg(feature = "transcription")]
#[allow(unused_imports)]
pub(crate) use local::{disable, register};
#[cfg(feature = "transcription")]
mod local {
    use super::*;
    use music_transcription::{
        self as mt,
        compose::{self, ComposeOutput},
        parts::{KINDS, Kind, Registry, similarity},
    };
    use sha2::{Digest, Sha256};
    use std::process::Stdio;
    use std::sync::RwLock;
    use std::sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    };
    static ENGINES: LazyLock<RwLock<Registry>> = LazyLock::new(Default::default);
    // Trusted in-process integrations only. No dynamic library loading or RPC registration.
    #[allow(dead_code)]
    pub(crate) fn register(engine: Box<dyn mt::parts::Engine>) {
        ENGINES.write().unwrap().register(engine);
    }
    #[allow(dead_code)]
    pub(crate) fn disable(kind: Kind) {
        ENGINES.write().unwrap().disable(kind);
    }
    fn markers(p: &Value, key: &str) -> Result<Option<Vec<f64>>, RpcError> {
        p.get(key)
            .map(|x| serde_json::from_value(x.clone()).map_err(|_| invalid("拍点列表无效")))
            .transpose()
    }
    fn registered(
        c: &audio_contract::Chunk,
        b: Option<&audio_contract::Chunk>,
        p: &Value,
        stop: &AtomicBool,
    ) -> RpcResult {
        let list = ENGINES.read().map_err(|_| invalid("声部引擎不可用"))?;
        parts(&list, c, b, p, stop)
    }
    #[cfg(test)]
    #[test]
    fn audio_registered_engine() {
        use audio_contract::{Chunk, Format};
        use mt::parts::{Engine as Adapter, Finding, Model};
        struct TestEngine;
        impl Adapter for TestEngine {
            fn ready(&self) -> bool {
                true
            }
            fn model(&self) -> Model {
                Model {
                    kind: Kind::Stems,
                    major: 1,
                    name: "channel".into(),
                    version: "1".into(),
                    objective: "protocol".into(),
                }
            }
            fn read(&self, c: &Chunk, _: &AtomicBool) -> Result<Vec<Finding>, String> {
                Ok(vec![Finding {
                    from: c.time(0),
                    until: c.time(c.len()),
                    label: "test".into(),
                    confidence: 0.4,
                    stem: Some(c.clone()),
                    midi: None,
                    vector: None,
                }])
            }
        }
        let c = Chunk {
            first: 40,
            format: Format {
                track: 1,
                channels: 2,
                layout: "stereo".into(),
                rate: 8000,
                offset_us: 0,
            },
            samples: vec![0.25, -0.25, 0.5, -0.5],
        };
        let f = || {
            registered(
                &c,
                None,
                &json!({"kind":"stems","index":0}),
                &AtomicBool::new(false),
            )
            .unwrap()
        };
        super::register(Box::new(TestEngine));
        let result = f();
        assert_eq!(result["stems"]["candidates"][0]["candidate"], "test");
        assert_eq!(result["wav"], STANDARD.encode(audio::wave(&c)));
        super::disable(Kind::Stems);
        assert_eq!(f()["stems"]["ready"], false);
    }
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release)
        }
    }
    fn parts(
        r: &Registry,
        c: &audio_contract::Chunk,
        b: Option<&audio_contract::Chunk>,
        p: &Value,
        stop: &AtomicBool,
    ) -> RpcResult {
        let mut result = json!({});
        for k in KINDS {
            let name = json!(k);
            let key = name.as_str().unwrap();
            if let Some(choice) = p.get("kind") {
                if *choice != name {
                    continue;
                }
            }
            let model = match r.status(k) {
                Ok(e) => e.model(),
                Err(reason) => {
                    result[key] = json!({"ready":false,"reason":reason});
                    continue;
                }
            };
            result[key] = json!({"ready":true,"model":model});
            if p.get("kind").is_none() {
                continue;
            }
            let findings = r.read(k, c, stop).map_err(|e| invalid(&e))?;
            let other = b
                .filter(|_| k == Kind::Style)
                .map(|s| r.read(k, s, stop))
                .transpose()
                .map_err(|e| invalid(&e))?;
            result[key]["candidates"]=json!(findings.iter().map(|f|{
     let scores=f.vector.as_ref().and_then(|x|other.as_ref().map(|list|list.iter().map(|g|similarity(&model,x,&model,g.vector.as_ref().unwrap())).collect::<Vec<_>>()));
     json!({"candidate":f.label,"confidence":f.confidence,"startMs":f.from,"endMs":f.until,"midi":f.midi,"similarity":scores,"audition":f.stem.is_some()})
    }).collect::<Vec<_>>());
            if let Some(i) = p.get("index") {
                let s = i
                    .as_u64()
                    .and_then(|n| findings.get(n as usize))
                    .and_then(|v| v.stem.as_ref())
                    .ok_or_else(|| invalid("无此试听声部"))?;
                if s.samples.len() > 4_000_000 {
                    return Err(invalid("试听超过单次传输容量，请缩短选段"));
                }
                result["wav"] = json!(STANDARD.encode(audio::wave(s)));
            }
        }
        if result.as_object().unwrap().is_empty() {
            return Err(invalid("未知声部引擎"));
        }
        Ok(result)
    }
    async fn page(
        core: &Core,
        v: &Video,
        p: &Value,
    ) -> Result<(Arc<audio_contract::Chunk>, Value), RpcError> {
        let mut q = p.clone();
        let start = q
            .get("startMs")
            .map_or(Some(0.), Value::as_f64)
            .ok_or_else(|| invalid("开始时间无效"))?;
        let duration = audio::end_ms(core, v, p).await?;
        let end = q
            .get("endMs")
            .map_or(Some(duration), Value::as_f64)
            .ok_or_else(|| invalid("结束时间无效"))?;
        if end > duration + 0.001 {
            return Err(invalid("选段超过原片"));
        }
        q["endMs"] = json!(audio::segment_end(core, v, p, start, end).await?);
        let c = audio::decode(core, v, &q).await?;
        let mut view = audio::coverage(v, &c, p, duration);
        view["sha256"] = json!(v.sha);
        view["engine"] = json!(format!("dominant/{}", mt::VERSION));
        Ok((c, view))
    }
    pub async fn run(
        core: &Core,
        name: &str,
        v: &Video,
        b: Option<&Video>,
        p: &Value,
    ) -> RpcResult {
        if !enabled() {
            return Err(invalid("音符细读已停用"));
        }
        let (a, mut out) = page(core, v, p).await?;
        let right = if let Some(w) = b {
            let mut q = p.clone();
            for (key, alt) in [
                ("track", "otherTrack"),
                ("startMs", "otherStartMs"),
                ("endMs", "otherEndMs"),
            ] {
                if let Some(x) = p.get(alt) {
                    q[key] = x.clone()
                }
            }
            let (c, view) = page(core, w, &q).await?;
            out["other"] = view;
            Some(c)
        } else {
            None
        };
        let stop = Stop(Arc::new(AtomicBool::new(false)));
        let flag = stop.0.clone();
        let p = p.clone();
        let is_parts = matches!(name, "music.parts" | "music_parts");
        let midi = matches!(name, "music.midi" | "music_midi");
        tokio::task::spawn_blocking(move || {
            if is_parts {
                let mut info = registered(&a, right.as_deref(), &p, &flag)?;
                if let Some(w) = info.as_object_mut().unwrap().remove("wav") {
                    out["wav"] = w
                }
                out["parts"] = info;
                return Ok(out);
            }
            let mut edits: Vec<mt::Edit> =
                serde_json::from_value(p.get("edits").cloned().unwrap_or(json!([])))
                    .map_err(|_| invalid("校正列表无效"))?;
            edits.sort_by_key(|e| e.index);
            let draft = mt::with_beats(&a, &flag, markers(&p, "beatsMs")?.as_deref())
                .map_err(|s| invalid(&s))?
                .revise(&edits)
                .map_err(|s| invalid(&s))?;
            if let Some(w) = right {
                let other = mt::with_beats(&w, &flag, markers(&p, "otherBeatsMs")?.as_deref())
                    .map_err(|s| invalid(&s))?;
                out["comparison"] = mt::compare(&draft, &other);
                out["other"]["score"] = json!(other);
            }
            if midi {
                out["midi"] = json!(STANDARD.encode(draft.smf().map_err(|e| invalid(&e))?))
            }
            let key = json!([
                out["sha256"],
                out["track"],
                out["firstSample"],
                out["frames"],
                out["engine"],
                draft.tempo,
                p["beatsMs"],
                draft.notes,
                edits
            ]);
            out["version"] = json!(format!("{:x}", Sha256::digest(key.to_string())));
            out["edits"] = json!(edits);
            out["score"] = json!(draft);
            Ok(out)
        })
        .await
        .map_err(|_| invalid("读谱被中断"))?
    }

    const RENDER_TIMEOUT: Duration = Duration::from_secs(30);
    const RENDER_MAX_BYTES: u64 = 32 * 1024 * 1024;

    struct Composed {
        output: ComposeOutput,
        title: Option<String>,
        base_midi_id: Option<String>,
    }

    fn base_midi_input(p: &Value) -> Result<Option<String>, RpcError> {
        match p.get("baseMidiId") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.starts_with("vid_") && s.len() > 4 => Ok(Some(s.clone())),
            _ => Err(invalid("baseMidiId 需要有效的 MIDI 文件引用")),
        }
    }

    fn request_title(p: &Value, revision: bool) -> Result<Option<String>, RpcError> {
        let value = p
            .get("title")
            .filter(|v| !v.is_null())
            .or_else(|| {
                revision.then(|| p.get("score").and_then(|s| s.get("title")))
                    .flatten()
                    .filter(|v| !v.is_null())
            });
        let Some(value) = value else {
            return Ok(None);
        };
        let text = value
            .as_str()
            .ok_or_else(|| invalid("title 必须是字符串"))?
            .trim();
        if text.is_empty() {
            return Ok(None);
        }
        if text.chars().count() > 200 {
            return Err(invalid("title 过长"));
        }
        Ok(Some(text.to_string()))
    }

    fn compose_from_params(
        p: &Value,
        base: Option<&Video>,
        base_id: Option<&str>,
    ) -> Result<Composed, RpcError> {
        match (base, base_id) {
            (Some(video), Some(id)) => {
                let patches = p
                    .get("patchTracks")
                    .filter(|v| !v.is_null())
                    .ok_or_else(|| invalid("修订模式需要 patchTracks"))?;
                let patches = compose::parse_patch_tracks(patches).map_err(|e| invalid(&e))?;
                let title = request_title(p, true)?;
                let output = compose::revise(&video.bytes, &patches, title.as_deref())
                    .map_err(|e| invalid(&e))?;
                let title = title.or_else(|| {
                    compose::parse_midi(&video.bytes)
                        .ok()
                        .and_then(|doc| doc.title)
                });
                Ok(Composed {
                    output,
                    title,
                    base_midi_id: Some(id.to_string()),
                })
            }
            (None, None) => {
                let spec_value = p
                    .get("score")
                    .filter(|v| v.is_object())
                    .unwrap_or(p);
                let spec = compose::parse_spec(spec_value).map_err(|e| invalid(&e))?;
                let title = spec.title.clone();
                let output = compose::compile(&spec).map_err(|e| invalid(&e))?;
                Ok(Composed {
                    output,
                    title,
                    base_midi_id: None,
                })
            }
            _ => Err(invalid("无效的 MIDI 修订参数")),
        }
    }

    fn origins_for(base: Option<&Video>, base_id: Option<&str>) -> Value {
        match (base, base_id) {
            (Some(video), Some(id)) => json!([{"audioId": id, "sha256": video.sha}]),
            _ => json!([]),
        }
    }

    fn compose_result(
        composed: &Composed,
        attachment_id: &str,
        sha: &str,
        published: bool,
        include_bytes: bool,
    ) -> Value {
        let mut out = json!({
            "attachmentId": attachment_id,
            "published": published,
            "sha256": sha,
            "version": sha,
            "midiBytes": STANDARD.encode(&composed.output.midi),
            "trackCount": composed.output.track_count,
            "barCount": composed.output.bar_count,
            "noteCount": composed.output.note_count,
            "durationMs": composed.output.duration_ms,
            "warnings": composed.output.warnings,
            "mimeType": "audio/midi",
        });
        if !include_bytes {
            out.as_object_mut().unwrap().remove("midiBytes");
        }
        if let Some(title) = &composed.title {
            out["title"] = json!(title);
        }
        if let Some(base) = &composed.base_midi_id {
            out["baseMidiId"] = json!(base);
        }
        out
    }

    pub async fn compose_member(
        core: &Core,
        sid: &str,
        member: &str,
        execution: Option<&str>,
        seq: i64,
        p: &Value,
    ) -> RpcResult {
        if !enabled() {
            return Err(invalid("当前构建没有读谱模块"));
        }
        if !p.is_object() {
            return Err(invalid("编曲参数必须是对象"));
        }
        let execution = execution.ok_or_else(|| invalid("execution_permission_required"))?;
        let base_id = base_midi_input(p)?;
        let base = match &base_id {
            Some(id) => Some(audio_outputs::load_member_midi(core, id, sid, member, seq)?),
            None => None,
        };
        let composed = compose_from_params(p, base.as_ref(), base_id.as_deref())?;
        let origins = origins_for(base.as_ref(), base_id.as_deref());
        let sha = video::digest(&composed.output.midi);
        let owner = format!("member/{sid}/{member}");
        let (id, published) = audio_outputs::store_media(
            core,
            audio_outputs::MediaDraft {
                owner: &owner,
                author: Some(audio_outputs::Author {
                    sid,
                    member,
                    execution,
                }),
                group: None,
                version: &sha,
                mime: "audio/midi",
                origins: &origins,
                data: &composed.output.midi,
                filename: composed.title.as_deref(),
                duration_ms: composed.output.duration_ms,
                draft_group: None,
            },
        )?;
        Ok(compose_result(&composed, &id, &sha, published, false))
    }

    fn preview_config(core: &Core) -> Result<Option<(String, String)>, RpcError> {
        let cfg = store::load_config(core)?;
        let preview = &cfg["midi_preview"];
        if !preview.is_object() {
            return Ok(None);
        }
        let fluidsynth = preview["fluidsynthPath"]
            .as_str()
            .filter(|s| !s.is_empty());
        let soundfont = preview["soundfontPath"]
            .as_str()
            .filter(|s| !s.is_empty());
        match (fluidsynth, soundfont) {
            (Some(fluidsynth), Some(soundfont)) => {
                Ok(Some((fluidsynth.to_string(), soundfont.to_string())))
            }
            _ => Ok(None),
        }
    }

    fn check_preview_files(fluidsynth: &str, soundfont: &str) -> Result<(), RpcError> {
        if !Path::new(fluidsynth).is_file() || !Path::new(soundfont).is_file() {
            return Err(invalid(
                "FluidSynth 或 SoundFont 文件不存在，请重新配置 midi_preview",
            ));
        }
        Ok(())
    }

    fn parse_preview_params(p: &Value) -> Result<Option<(String, String)>, RpcError> {
        if p.is_null() {
            return Ok(None);
        }
        let object = p
            .as_object()
            .ok_or_else(|| invalid("试听配置需要 {fluidsynthPath, soundfontPath} 或 null"))?;
        if let Some(clear) = object.get("clear").filter(|v| !v.is_null()) {
            if clear == &json!(true) {
                return Ok(None);
            }
            if clear != &json!(false) {
                return Err(invalid("clear 必须是布尔值"));
            }
        }
        let value = if object.contains_key("fluidsynthPath")
            || object.contains_key("soundfontPath")
        {
            p
        } else if let Some(inner) = ["preview", "midi_preview", "config"]
            .iter()
            .find_map(|key| object.get(*key).filter(|v| !v.is_null()))
        {
            inner
        } else {
            p
        };
        if value.is_null() {
            return Ok(None);
        }
        let object = value
            .as_object()
            .ok_or_else(|| invalid("试听配置必须是对象或 null"))?;
        if object.is_empty() {
            return Ok(None);
        }
        let fluidsynth = object
            .get("fluidsynthPath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("缺少 fluidsynthPath"))?
            .to_string();
        let soundfont = object
            .get("soundfontPath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("缺少 soundfontPath"))?
            .to_string();
        Ok(Some((fluidsynth, soundfont)))
    }

    fn set_preview_rpc(core: &Core, p: &Value) -> RpcResult {
        match parse_preview_params(p)? {
            Some((fluidsynth, soundfont)) => {
                if !Path::new(&fluidsynth).is_absolute() || !Path::new(&soundfont).is_absolute() {
                    return Err(invalid("请提供 FluidSynth 与 SoundFont 的绝对路径"));
                }
                if !Path::new(&fluidsynth).is_file() || !Path::new(&soundfont).is_file() {
                    return Err(invalid(
                        "FluidSynth 或 SoundFont 文件不存在，请重新配置 midi_preview",
                    ));
                }
                core.set_midi_preview(Some((&fluidsynth, &soundfont)))
            }
            None => core.set_midi_preview(None),
        }
    }

    async fn render_wav(
        core: &Core,
        midi: &[u8],
        fluidsynth: &str,
        soundfont: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>, RpcError> {
        let dir = core.root.join("midi-render");
        fs::create_dir_all(&dir).map_err(|_| invalid("无法准备 MIDI 渲染目录"))?;
        let tag = new_id();
        let midi_path = dir.join(format!("{tag}.mid"));
        let wav_path = dir.join(format!("{tag}.wav"));
        struct Cleanup(Vec<PathBuf>);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                for path in &self.0 {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let _cleanup = Cleanup(vec![midi_path.clone(), wav_path.clone()]);
        fs::write(&midi_path, midi).map_err(|_| invalid("无法写入临时 MIDI 文件"))?;
        // Arguments are passed as argv directly; never build a shell string.
        let mut command = tokio::process::Command::new(fluidsynth);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        command
            .arg("-ni")
            .arg("-F")
            .arg(&wav_path)
            .arg("-r")
            .arg("44100")
            .arg("-g")
            .arg("0.8")
            .arg(soundfont)
            .arg(&midi_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|_| invalid("无法启动 FluidSynth，请检查 midi_preview 配置"))?;
        let status = match tokio::time::timeout(timeout, child.wait()).await {
            Ok(Ok(status)) => status,
            Ok(Err(_)) => {
                let _ = child.start_kill();
                return Err(invalid("FluidSynth 渲染失败"));
            }
            Err(_) => {
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Err(invalid("FluidSynth 渲染超时"));
            }
        };
        if !status.success() {
            return Err(invalid(&format!(
                "FluidSynth 渲染失败（退出码 {}）",
                status.code().unwrap_or(-1)
            )));
        }
        let metadata = fs::metadata(&wav_path).map_err(|_| invalid("FluidSynth 没有生成 WAV 文件"))?;
        if metadata.len() == 0 || metadata.len() > RENDER_MAX_BYTES {
            return Err(invalid("试听 WAV 大小超出限制"));
        }
        let bytes = fs::read(&wav_path).map_err(|_| invalid("无法读取试听渲染结果"))?;
        if !(bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")) {
            return Err(invalid("渲染输出不是有效的 WAV 文件"));
        }
        Ok(bytes)
    }

    async fn render_preview_draft(
        core: &Core,
        midi: &[u8],
        fluidsynth: &str,
        soundfont: &str,
        timeout: Duration,
    ) -> Result<Value, RpcError> {
        let bytes = render_wav(core, midi, fluidsynth, soundfont, timeout).await?;
        let index = audio::probe(core, &bytes).await?;
        if !index.audio || index.end <= 0 {
            return Err(invalid("试听 WAV 没有可用音轨"));
        }
        let duration_ms = index.end as f64 / 1000.0;
        let sha = video::digest(&bytes);
        let origins = json!([]);
        let (id, published) = audio_outputs::store_media(
            core,
            audio_outputs::MediaDraft {
                owner: "local",
                author: None,
                group: None,
                version: &sha,
                mime: "audio/wav",
                origins: &origins,
                data: &bytes,
                filename: None,
                duration_ms,
                draft_group: None,
            },
        )?;
        Ok(json!({
            "attachmentId": id,
            "published": published,
            "sha256": sha,
            "bytes": bytes.len(),
            "durationMs": duration_ms,
            "mimeType": "audio/wav",
        }))
    }

    async fn compose_rpc(core: &Core, p: &Value) -> RpcResult {
        if !p.is_object() {
            return Err(invalid("编曲参数必须是对象"));
        }
        let render_preview = match p.get("renderPreview") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => return Err(invalid("renderPreview 必须是布尔值")),
        };
        let group = match p.get("groupId") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            _ => return Err(invalid("groupId 必须是非空字符串")),
        };
        let base_id = base_midi_input(p)?;
        let base = match &base_id {
            Some(id) => Some(audio_outputs::load_local_midi(core, id, group.as_deref())?),
            None => None,
        };
        let composed = compose_from_params(p, base.as_ref(), base_id.as_deref())?;
        let origins = origins_for(base.as_ref(), base_id.as_deref());
        let sha = video::digest(&composed.output.midi);
        let (id, published) = audio_outputs::store_media(
            core,
            audio_outputs::MediaDraft {
                owner: "local",
                author: None,
                group: group.as_deref(),
                version: &sha,
                mime: "audio/midi",
                origins: &origins,
                data: &composed.output.midi,
                filename: composed.title.as_deref(),
                duration_ms: composed.output.duration_ms,
                draft_group: None,
            },
        )?;
        let mut result = compose_result(&composed, &id, &sha, published, true);
        if render_preview {
            match preview_config(core)? {
                None => {
                    result["previewSkippedReason"] =
                        json!("未配置 midi_preview（FluidSynth 与 SoundFont），已仅保存 MIDI");
                }
                Some((fluidsynth, soundfont)) => {
                    match check_preview_files(&fluidsynth, &soundfont) {
                        Err(error) => {
                            result["previewSkippedReason"] =
                                json!(format!("试听渲染失败：{}", error.message));
                        }
                        Ok(()) => match render_preview_draft(
                            core,
                            &composed.output.midi,
                            &fluidsynth,
                            &soundfont,
                            RENDER_TIMEOUT,
                        )
                        .await
                        {
                            Ok(preview) => result["preview"] = preview,
                            Err(error) => {
                                result["previewSkippedReason"] =
                                    json!(format!("试听渲染失败：{}", error.message));
                            }
                        },
                    }
                }
            }
        }
        Ok(result)
    }

    async fn render_rpc(core: &Core, p: &Value) -> RpcResult {
        let midi_id = p
            .get("midiId")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| invalid("midiId 必填"))?;
        let video = audio_outputs::load_local_midi(core, midi_id, None)?;
        let (fluidsynth, soundfont) = preview_config(core)?.ok_or_else(|| {
            invalid("未配置 midi_preview，请先通过 music.midi.setPreviewConfig 配置 FluidSynth 与 SoundFont 路径")
        })?;
        check_preview_files(&fluidsynth, &soundfont)?;
        let mut out = render_preview_draft(
            core,
            &video.bytes,
            &fluidsynth,
            &soundfont,
            RENDER_TIMEOUT,
        )
        .await?;
        out["midiId"] = json!(video.id);
        Ok(out)
    }

    pub async fn rpc(core: &Core, method: &str, p: &Value) -> RpcResult {
        if !enabled() {
            return Err(invalid("当前构建没有读谱模块"));
        }
        match method {
            "music.compose" => compose_rpc(core, p).await,
            "music.midi.render" => render_rpc(core, p).await,
            "music.midi.setPreviewConfig" => set_preview_rpc(core, p),
            _ => Err(invalid("不支持的 MIDI 编曲方法")),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::native::{fixture, rpc};
        use audio_contract::{Chunk, Format};
        use base64::{Engine, engine::general_purpose::STANDARD};
        use rusqlite::params;
        use std::time::Instant;

        fn setup() -> (PathBuf, Core) {
            let root = std::env::temp_dir().join(format!("aliasagent-midi-{}", new_id()));
            fs::create_dir_all(&root).unwrap();
            fs::write(
                root.join("config.json"),
                json!({
                    "version": 1,
                    "providers": {"P": {"provider_id":"prov-p","api_key":"test","base_url":"https://example.invalid/v1",
                        "models":[{"id":"m","context_window":128000}]}},
                    "agent_types": {"general": {"provider":"P","model":"m","system_prompt":"fixture",
                        "input_modalities":["text"],"max_context_tokens":8192,"tools":["read_file","music_compose_midi"]}}
                })
                .to_string(),
            )
            .unwrap();
            let core = fixture::core(&root);
            (root, core)
        }

        fn cleanup(root: PathBuf, core: Core) {
            drop(core);
            let _ = fs::remove_dir_all(root);
        }

        fn group(core: &Core) -> (String, String, String) {
            let sid = new_id();
            let a = format!("A-{}", new_id());
            let b = format!("B-{}", new_id());
            let db = core.db.lock().unwrap();
            db.execute(
                "INSERT INTO sessions(id,kind,created_at,updated_at,owner_member_id) VALUES(?1,'group',1,1,?2)",
                params![sid, a],
            )
            .unwrap();
            for member in [&a, &b] {
                db.execute(
                    "INSERT INTO group_members(id,group_session_id,name,template_name,created_at) VALUES(?1,?2,?1,'general',1)",
                    params![member, sid],
                )
                .unwrap();
            }
            (sid, a, b)
        }

        fn score() -> Value {
            json!({
                "title": "小样",
                "bpm": 120,
                "timeSignature": "4/4",
                "keySignature": "C",
                "tracks": [
                    {"name": "旋律", "channel": 0, "program": 0, "events": [
                        {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C4", "velocity": 96},
                        {"bar": 2, "beat": 1, "durationBeats": 1, "pitch": "D4"},
                        {"bar": 3, "beat": 1, "durationBeats": 1, "pitch": "E4"},
                        {"bar": 4, "beat": 1, "durationBeats": 1, "pitch": "F4"},
                        {"bar": 1, "beat": 1, "cc": 64, "value": 127}
                    ]},
                    {"name": "和弦", "channel": 1, "program": 48, "events": [
                        {"bar": 1, "beat": 1, "durationBeats": 4, "notes": ["C4", "E4", "G4"], "velocity": 70}
                    ]},
                    {"name": "鼓", "drums": true, "events": [
                        {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C2", "velocity": 110}
                    ]}
                ]
            })
        }

        fn count(core: &Core, sql: &str) -> i64 {
            core.db.lock().unwrap().query_row(sql, [], |row| row.get(0)).unwrap()
        }

        #[tokio::test]
        async fn cli_compose_revise_share_and_isolation() {
            let (root, core) = setup();
            let (g1, a1, b1) = group(&core);
            let (g2, a2, _b2) = group(&core);

            let r1 = rpc(&core, "music.compose", &json!({"groupId": g1, "score": score()}))
                .await
                .unwrap();
            let id1 = r1["attachmentId"].as_str().unwrap().to_string();
            assert!(id1.starts_with("vid_"));
            assert_eq!(r1["published"], false);
            assert_eq!(r1["trackCount"], 3);
            assert_eq!(r1["barCount"], 4);
            assert_eq!(r1["noteCount"], 8);
            assert_eq!(r1["durationMs"], 6500.0);
            assert_eq!(r1["title"], "小样");
            let bytes1 = STANDARD.decode(r1["midiBytes"].as_str().unwrap()).unwrap();
            assert_eq!(video::digest(&bytes1), r1["sha256"].as_str().unwrap());
            let doc1 = compose::parse_midi(&bytes1).unwrap();
            assert_eq!(doc1.format, 1);
            assert_eq!(doc1.tracks.len(), 3);
            assert_eq!(
                doc1.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                ["旋律", "和弦", "鼓"]
            );
            assert_eq!(doc1.tracks[2].channel, 9);
            {
                let db = core.db.lock().unwrap();
                let row: (String, Option<String>, Option<String>, Option<String>, String, String) = db
                    .query_row(
                        "SELECT scope,draft_group,session_id,author,sha,timeline FROM videos WHERE id=?",
                        [&id1],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                    )
                    .unwrap();
                assert_eq!(row.0, "local");
                assert_eq!(row.1.as_deref(), Some(g1.as_str()));
                assert!(row.2.is_none() && row.3.is_none());
                assert_eq!(row.4, r1["sha256"].as_str().unwrap());
                assert!(row.5.contains("小样.mid"));
                let ao: (String, String, String, String) = db
                    .query_row(
                        "SELECT sid,owner,execution,origins FROM audio_outputs WHERE id=?",
                        [&id1],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .unwrap();
                assert_eq!(ao, (g1.clone(), "local".into(), String::new(), "[]".into()));
            }
            assert!(audio_outputs::load_local_midi(&core, &id1, Some(&g1)).is_ok());
            assert!(audio_outputs::load_local_midi(&core, &id1, Some(&g2)).is_err());
            assert!(audio_outputs::load_local_midi(&core, &id1, None).is_ok());
            assert!(audio_outputs::load_member_midi(&core, &id1, &g1, &a1, i64::MAX).is_err());

            let r_local = rpc(&core, "music.compose", &json!({"score": score()}))
                .await
                .unwrap();
            let id_local = r_local["attachmentId"].as_str().unwrap().to_string();
            {
                let db = core.db.lock().unwrap();
                let (dg, sid, author): (Option<String>, Option<String>, Option<String>) = db
                    .query_row(
                        "SELECT draft_group,session_id,author FROM videos WHERE id=?",
                        [&id_local],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .unwrap();
                assert!(dg.is_none() && sid.is_none() && author.is_none());
                let ao: i64 = db
                    .query_row("SELECT count(*) FROM audio_outputs WHERE id=?", [&id_local], |r| r.get(0))
                    .unwrap();
                assert_eq!(ao, 0);
            }

            let patch = json!([{
                "name": "旋律", "fromBar": 3, "toBar": 4,
                "events": [
                    {"bar": 3, "beat": 1, "durationBeats": 1, "pitch": "C5"},
                    {"bar": 4, "beat": 1, "durationBeats": 2, "pitch": 74, "velocity": 100}
                ]
            }]);
            let r2 = rpc(
                &core,
                "music.compose",
                &json!({"groupId": g1, "baseMidiId": id1, "patchTracks": patch, "title": "修订版"}),
            )
            .await
            .unwrap();
            let id2 = r2["attachmentId"].as_str().unwrap().to_string();
            assert_ne!(id2, id1);
            assert_eq!(r2["baseMidiId"], id1);
            assert_eq!(r2["title"], "修订版");
            let bytes2 = STANDARD.decode(r2["midiBytes"].as_str().unwrap()).unwrap();
            let doc2 = compose::parse_midi(&bytes2).unwrap();
            assert_eq!(doc2.title.as_deref(), Some("修订版"));
            let early: Vec<_> = doc2.tracks[0]
                .notes
                .iter()
                .filter(|n| n.start_tick < 3840)
                .map(|n| n.pitch)
                .collect();
            assert_eq!(early, vec![60, 62]);
            let late: Vec<_> = doc2.tracks[0]
                .notes
                .iter()
                .filter(|n| n.start_tick >= 3840)
                .map(|n| (n.pitch, n.start_tick, n.end_tick, n.velocity))
                .collect();
            assert_eq!(late, vec![(72, 3840, 4320, 90), (74, 5760, 6720, 100)]);
            assert_eq!(doc2.tracks[1].notes, doc1.tracks[1].notes);
            assert_eq!(doc2.tracks[0].controls, doc1.tracks[0].controls);
            assert_eq!(audio_outputs::load_local_midi(&core, &id1, Some(&g1)).unwrap().bytes, bytes1);
            {
                let db = core.db.lock().unwrap();
                let origins: String = db
                    .query_row("SELECT origins FROM audio_outputs WHERE id=?", [&id2], |r| r.get(0))
                    .unwrap();
                assert_eq!(
                    origins,
                    json!([{"audioId": id1, "sha256": r1["sha256"]}]).to_string()
                );
            }

            let before = count(&core, "SELECT count(*) FROM videos");
            let before_ao = count(&core, "SELECT count(*) FROM audio_outputs");
            for bad in [
                json!({"score": {"bpm": 120, "tracks": [{"name":"a","events":[{"bar":1,"durationBeats":1,"pitch":"H4"}]}]}}),
                json!({"baseMidiId": id1, "groupId": g1, "patchTracks": [{"name":"不存在","fromBar":1,"toBar":1,"events":[]}]}),
                json!({"baseMidiId": id1, "groupId": g2, "patchTracks": patch}),
                json!({"baseMidiId": "vid_missing", "groupId": g1, "patchTracks": patch}),
                json!({"score": score(), "groupId": "missing-group"}),
                json!({"score": score(), "renderPreview": "yes"}),
            ] {
                assert!(rpc(&core, "music.compose", &bad).await.is_err(), "{bad}");
            }
            assert_eq!(count(&core, "SELECT count(*) FROM videos"), before);
            assert_eq!(count(&core, "SELECT count(*) FROM audio_outputs"), before_ao);

            // Share the revised output into g1; its origins point at the user's
            // unshared g1 draft, which stays private yet resolves for the group.
            // The fixture core has no worker pipe, so dispatch notification may
            // fail after the message and attachment ledger are committed.
            let _ = rpc::route(
                &core,
                1,
                None,
                "group.send",
                &json!({"groupId": g1, "videoIds": [id2], "clientSendId": "share-1", "text": "交付成品"}),
            )
            .await;
            let message_id: String = core
                .db
                .lock()
                .unwrap()
                .query_row("SELECT message_id FROM videos WHERE id=?", [&id2], |r| r.get(0))
                .unwrap();
            assert!(!message_id.is_empty());
            assert!(audio_outputs::load_member_midi(&core, &id2, &g1, &a1, i64::MAX).is_ok());
            assert!(audio_outputs::load_member_midi(&core, &id2, &g1, &b1, i64::MAX).is_ok());
            assert!(audio_outputs::load_member_midi(&core, &id2, &g2, &a2, i64::MAX).is_err());
            assert!(audio_outputs::load_member_midi(&core, &id1, &g1, &a1, i64::MAX).is_err());

            // Desktop user revises the now-public base inside g1, and is denied
            // when naming another group.
            let chord_patch = json!([{
                "name": "和弦", "fromBar": 1, "toBar": 1,
                "events": [{"bar": 1, "beat": 1, "durationBeats": 4, "notes": ["D4", "F#4", "A4"]}]
            }]);
            let r3 = rpc(
                &core,
                "music.compose",
                &json!({"groupId": g1, "baseMidiId": id2, "patchTracks": chord_patch}),
            )
            .await
            .unwrap();
            let id3 = r3["attachmentId"].as_str().unwrap().to_string();
            let doc3 = compose::parse_midi(&STANDARD.decode(r3["midiBytes"].as_str().unwrap()).unwrap()).unwrap();
            assert_eq!(doc3.tracks[0].notes, doc2.tracks[0].notes);
            let chord_pitches: Vec<_> = doc3.tracks[1].notes.iter().map(|n| n.pitch).collect();
            assert_eq!(chord_pitches, vec![62, 66, 69]);
            assert!(
                rpc(
                    &core,
                    "music.compose",
                    &json!({"groupId": g2, "baseMidiId": id2, "patchTracks": chord_patch})
                )
                .await
                .is_err()
            );
            let r4 = rpc(
                &core,
                "music.compose",
                &json!({"baseMidiId": id3, "patchTracks": [{"name":"鼓","fromBar":1,"toBar":1,"events":[{"bar":1,"beat":1,"durationBeats":1,"pitch":38}]}]}),
            )
            .await
            .unwrap();
            let id4 = r4["attachmentId"].as_str().unwrap().to_string();
            assert_eq!(
                count(&core, &format!("SELECT count(*) FROM audio_outputs WHERE id='{id4}'")),
                0
            );
            assert!(audio_outputs::load_local_midi(&core, &id4, None).is_ok());
            cleanup(root, core);
        }

        #[tokio::test]
        async fn member_private_drafts_are_isolated() {
            let (root, core) = setup();
            let (g1, a1, b1) = group(&core);
            let (g2, a2, _b2) = group(&core);
            let spec = compose::parse_spec(&score()).unwrap();
            let out = compose::compile(&spec).unwrap();
            let bytes = out.midi.clone();
            let sha = video::digest(&bytes);
            let id_a = format!("vid_{}", new_id());
            let owner = format!("member/{g1}/{a1}");
            let index = video::Index {
                filename: Some("私有.mid".into()),
                width: 0,
                height: 0,
                audio: false,
                end: (out.duration_ms * 1000.0).round() as i64,
                pts: vec![],
            };
            {
                let db = core.db.lock().unwrap();
                db.execute(
                    "INSERT INTO videos(id,scope,draft_group,session_id,author,sha,media,timeline,created_at) VALUES(?1,?2,?3,?3,?4,?5,?6,?7,1)",
                    params![id_a, owner, g1, a1, sha, bytes, serde_json::to_string(&index).unwrap()],
                )
                .unwrap();
                db.execute(
                    "INSERT INTO audio_outputs(id,sid,owner,execution,version,mime,origins,sha,bytes) VALUES(?1,?2,?3,'exec-a','v-a','audio/midi','[]',?4,?5)",
                    params![id_a, g1, owner, sha, bytes.len()],
                )
                .unwrap();
            }
            assert!(audio_outputs::load_member_midi(&core, &id_a, &g1, &a1, i64::MAX).is_ok());
            assert!(audio_outputs::load_member_midi(&core, &id_a, &g1, &b1, i64::MAX).is_err());
            assert!(audio_outputs::load_member_midi(&core, &id_a, &g2, &a2, i64::MAX).is_err());
            assert!(audio_outputs::load_local_midi(&core, &id_a, Some(&g1)).is_err());
            assert!(audio_outputs::load_local_midi(&core, &id_a, None).is_err());
            let before = count(&core, "SELECT count(*) FROM videos");
            let patch = json!([{"name":"旋律","fromBar":1,"toBar":1,"events":[{"bar":1,"beat":1,"durationBeats":1,"pitch":60}]}]);
            for group_id in [&g1, &g2] {
                assert!(
                    rpc(
                        &core,
                        "music.compose",
                        &json!({"groupId": group_id, "baseMidiId": id_a, "patchTracks": patch})
                    )
                    .await
                    .is_err()
                );
            }
            assert_eq!(count(&core, "SELECT count(*) FROM videos"), before);
            cleanup(root, core);
        }

        #[tokio::test]
        async fn preview_config_degrades_and_render_requires_config() {
            let (root, core) = setup();
            let r = rpc(
                &core,
                "music.compose",
                &json!({"score": score(), "renderPreview": true}),
            )
            .await
            .unwrap();
            let midi_id = r["attachmentId"].as_str().unwrap().to_string();
            assert!(r["previewSkippedReason"].as_str().unwrap().contains("未配置"));
            assert!(r.get("preview").is_none());

            let render = rpc(&core, "music.midi.render", &json!({"midiId": midi_id}))
                .await
                .unwrap_err();
            assert!(render.message.contains("未配置"), "{}", render.message);
            let relative = rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": "tools/fluidsynth.exe", "soundfontPath": "tools/theme.sf2"}),
            )
            .await
            .unwrap_err();
            assert!(relative.message.contains("绝对路径"), "{}", relative.message);
            let missing = root.join("missing-binary.exe");
            let missing_sf = root.join("missing-theme.sf2");
            let err = rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": missing, "soundfontPath": missing_sf}),
            )
            .await
            .unwrap_err();
            assert!(err.message.contains("不存在"), "{}", err.message);
            let cfg = rpc::route(&core, 0, None, "config.get", &json!({})).await.unwrap();
            assert_eq!(cfg["midi_preview"], json!({"configured": false}));

            let fake_exe = root.join("fluidsynth.exe");
            let sf2 = root.join("theme.sf2");
            fs::write(&fake_exe, b"fake").unwrap();
            fs::write(&sf2, b"sf2").unwrap();
            let configured = rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": fake_exe, "soundfontPath": sf2}),
            )
            .await
            .unwrap();
            assert_eq!(configured["configured"], true);
            assert_eq!(configured["fluidsynthPath"], fake_exe.to_string_lossy().as_ref());
            let cfg = rpc::route(&core, 0, None, "config.get", &json!({})).await.unwrap();
            assert_eq!(cfg["midi_preview"]["configured"], true);
            assert_eq!(cfg["midi_preview"]["soundfontPath"], sf2.to_string_lossy().as_ref());
            let raw = fs::read_to_string(&core.config).unwrap();
            assert!(raw.contains("midi_preview") && raw.contains("fluidsynth.exe"));

            fs::remove_file(&sf2).unwrap();
            assert!(store::load_config(&core).is_ok());
            let render = rpc(&core, "music.midi.render", &json!({"midiId": midi_id}))
                .await
                .unwrap_err();
            assert!(render.message.contains("不存在"), "{}", render.message);
            let degraded = rpc(
                &core,
                "music.compose",
                &json!({"score": score(), "renderPreview": true, "groupId": new_id()}),
            )
            .await;
            assert!(degraded.is_err());
            let degraded = rpc(
                &core,
                "music.compose",
                &json!({"score": score(), "renderPreview": true}),
            )
            .await
            .unwrap();
            assert!(degraded["attachmentId"].is_string());
            assert!(degraded["midiBytes"].is_string());
            assert!(degraded["previewSkippedReason"].as_str().unwrap().contains("试听渲染失败"));
            assert!(degraded.get("preview").is_none());

            let cleared = rpc::route(&core, 0, None, "music.midi.setPreviewConfig", &Value::Null)
                .await
                .unwrap();
            assert_eq!(cleared["configured"], false);
            let cfg = rpc::route(&core, 0, None, "config.get", &json!({})).await.unwrap();
            assert_eq!(cfg["midi_preview"], json!({"configured": false}));
            let _ = rpc::route(&core, 0, None, "music.midi.setPreviewConfig", &json!({"clear": true}))
                .await
                .unwrap();
            cleanup(root, core);
        }

        #[cfg(windows)]
        #[tokio::test]
        async fn render_command_validates_output_and_times_out() {
            let (root, mut core) = setup();
            core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap();
            let tone = audio::wave(&Chunk {
                first: 0,
                format: Format {
                    rate: 8000,
                    channels: 1,
                    track: 0,
                    offset_us: 0,
                    layout: "mono".into(),
                },
                samples: (0..8000)
                    .map(|i| 0.2 * (i as f32 * std::f32::consts::TAU * 440. / 8000.).sin())
                    .collect(),
            });
            let tone_path = root.join("tone.wav");
            fs::write(&tone_path, &tone).unwrap();
            let sf2 = root.join("theme.sf2");
            fs::write(&sf2, b"sf2").unwrap();
            let script = |name: &str, body: &str| -> PathBuf {
                let path = root.join(name);
                fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
                path
            };
            let good = script(
                "good.cmd",
                &format!("copy /Y \"{}\" \"%~3\" >nul\r\nexit /b 0", tone_path.display()),
            );

            rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": good, "soundfontPath": sf2}),
            )
            .await
            .unwrap();
            let composed = rpc(
                &core,
                "music.compose",
                &json!({"score": score(), "renderPreview": true}),
            )
            .await
            .unwrap();
            let midi_id = composed["attachmentId"].as_str().unwrap().to_string();
            let preview_id = composed["preview"]["attachmentId"].as_str().unwrap().to_string();
            assert_eq!(composed["preview"]["mimeType"], "audio/wav");
            assert_eq!(composed["preview"]["sha256"], video::digest(&tone));
            assert_eq!(composed["preview"]["bytes"], tone.len());
            assert_eq!(composed["preview"]["durationMs"], 1000.0);
            let preview = rpc::route(&core, 0, None, "video.inspect", &json!({"videoId": preview_id}))
                .await
                .unwrap();
            assert_eq!(preview["mimeType"], "audio/wav");
            assert_eq!(preview["durationMs"], 1000.0);
            let preview_index: video::Index = {
                let meta: String = core
                    .db
                    .lock()
                    .unwrap()
                    .query_row("SELECT timeline FROM videos WHERE id=?", [&preview_id], |r| r.get(0))
                    .unwrap();
                serde_json::from_str(&meta).unwrap()
            };
            assert!(preview_index.audio && preview_index.width == 0 && preview_index.pts.is_empty());
            assert!(preview_index.filename.as_deref().unwrap().starts_with("试听"));
            assert_eq!(
                count(&core, &format!("SELECT count(*) FROM audio_outputs WHERE id='{preview_id}'")),
                0
            );
            let rendered = rpc(&core, "music.midi.render", &json!({"midiId": midi_id}))
                .await
                .unwrap();
            assert_eq!(rendered["midiId"], midi_id);
            assert_eq!(rendered["sha256"], video::digest(&tone));
            assert_ne!(rendered["attachmentId"].as_str().unwrap(), preview_id);

            let bad = script("bad.cmd", "echo notawav > \"%~3\"\r\nexit /b 0");
            rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": bad, "soundfontPath": sf2}),
            )
            .await
            .unwrap();
            let before = count(&core, "SELECT count(*) FROM videos");
            let err = rpc(&core, "music.midi.render", &json!({"midiId": midi_id}))
                .await
                .unwrap_err();
            assert!(err.message.contains("WAV"), "{}", err.message);
            assert_eq!(count(&core, "SELECT count(*) FROM videos"), before);

            let failing = script("fail.cmd", "exit /b 3");
            rpc(
                &core,
                "music.midi.setPreviewConfig",
                &json!({"fluidsynthPath": failing, "soundfontPath": sf2}),
            )
            .await
            .unwrap();
            let err = rpc(&core, "music.midi.render", &json!({"midiId": midi_id}))
                .await
                .unwrap_err();
            assert!(err.message.contains("退出码 3"), "{}", err.message);

            let slow = script("slow.cmd", "ping -n 10 127.0.0.1 >nul\r\nexit /b 0");
            let midi_bytes = STANDARD
                .decode(composed["midiBytes"].as_str().unwrap())
                .unwrap();
            let started = Instant::now();
            let err = render_preview_draft(
                &core,
                &midi_bytes,
                slow.to_string_lossy().as_ref(),
                sf2.to_string_lossy().as_ref(),
                Duration::from_millis(250),
            )
            .await
            .unwrap_err();
            assert!(err.message.contains("超时"), "{}", err.message);
            assert!(started.elapsed() < Duration::from_secs(5));
            assert_eq!(count(&core, "SELECT count(*) FROM videos"), before);
            let leftovers = fs::read_dir(root.join("midi-render"))
                .map(|d| d.count())
                .unwrap_or(0);
            assert_eq!(leftovers, 0);
            cleanup(root, core);
        }
    }
}
