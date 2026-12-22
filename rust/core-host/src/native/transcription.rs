//! Host authorization surrounds this module in music::rpc and chat::model::media.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use video::Video;
pub const NAMES: [&str; 3] = ["music_notes", "music_parts", "music_midi"];
pub fn enabled() -> bool {
    cfg!(feature = "transcription")
        && music::enabled()
        && std::env::var_os("ALIASAGENT_DISABLE_TRANSCRIPTION").is_none()
}
fn invalid(s: &str) -> RpcError {
    RpcError::invalid(s)
}
pub fn save_private(core: &Core, r: &mut Value) -> Result<(), RpcError> {
    use std::io::Write;
    let bytes = STANDARD
        .decode(r["midi"].as_str().ok_or_else(|| invalid("缺少 MIDI"))?)
        .map_err(|_| invalid("编码无效"))?;
    let folder = core
        .config
        .parent()
        .ok_or_else(|| invalid("未找到资料目录"))?
        .join("audio-exports");
    let path = folder.join(format!(
        "{}-{}.mid",
        r["version"].as_str().unwrap_or("draft"),
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&folder)
        .and_then(|_| std::fs::File::create_new(&path)?.write_all(&bytes))
        .map_err(|_| invalid("无法保存私有草稿"))?;
    r.as_object_mut().unwrap().remove("midi");
    r["privateFile"] = json!(path.file_name().unwrap().to_string_lossy());
    Ok(())
}
#[cfg(not(feature = "transcription"))]
pub async fn run(_: &Core, _: &str, _: &Video, _: Option<&Video>, _: &Value) -> RpcResult {
    Err(invalid("当前构建没有读谱模块"))
}
#[cfg(feature = "transcription")]
pub use local::run;
#[cfg(feature = "transcription")]
#[allow(unused_imports)]
pub(crate) use local::{disable, register};
#[cfg(feature = "transcription")]
mod local {
    use super::*;
    use music_transcription::{
        self as mt,
        parts::{KINDS, Kind, Registry, similarity},
    };
    use sha2::{Digest, Sha256};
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
        let end = q
            .get("endMs")
            .map_or(Some(v.index.end as f64 / 1000.), Value::as_f64)
            .ok_or_else(|| invalid("结束时间无效"))?;
        if end > v.index.end as f64 / 1000. + 0.001 {
            return Err(invalid("选段超过原片"));
        }
        q["endMs"] = json!(end.min(start + 60000.));
        let c = audio::decode(core, v, &q).await?;
        let mut view = audio::coverage(v, &c, p);
        if c.time(c.len()) + 0.1 < end {
            view["nextMs"] = json!(c.time(c.len()));
        }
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
}
