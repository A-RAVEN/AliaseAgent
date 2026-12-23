//! Authorized local music operations. The DSP cache contains no attachment IDs.
use super::video::Video;
use super::*;
pub const NAMES: [&str; 3] = ["music_overview", "read_music_section", "compare_music"];
pub fn capability() -> audio_contract::Capability {
    #[cfg(feature = "music")]
    let mut cap = music_analysis::capability();
    #[cfg(not(feature = "music"))]
    let mut cap = audio_contract::Capability {
        name: "music".into(),
        version: String::new(),
        major: 1,
        minor: 0,
        ready: false,
        enabled: true,
    };
    cap.enabled = std::env::var_os("ALIASAGENT_DISABLE_MUSIC").is_none();
    cap
}
pub fn enabled() -> bool {
    capability().status(true) == "ready"
}
fn invalid(s: &str) -> RpcError {
    RpcError::invalid(s)
}
pub fn other<'a>(op: &str, p: &'a Value) -> Result<Option<&'a str>, RpcError> {
    if matches!(op, "compare_music" | "music.compare")
        || matches!(
            op,
            "music_notes" | "music.notes" | "music_parts" | "music.parts"
        ) && (p.get("other_id").is_some() || p.get("otherId").is_some())
    {
        return p["other_id"]
            .as_str()
            .or(p["otherId"].as_str())
            .filter(|s| s.starts_with("vid_"))
            .map(Some)
            .ok_or_else(|| invalid("需要第二份音频引用"));
    }
    Ok(None)
}
pub async fn dispatch(
    core: &Core,
    name: &str,
    v: &Video,
    b: Option<&Video>,
    p: &Value,
) -> RpcResult {
    if transcription::NAMES.contains(&name)
        || matches!(name, "music.notes" | "music.midi" | "music.parts")
    {
        transcription::run(core, name, v, b, p).await
    } else {
        run(core, v, b, p).await
    }
}
type Pending =
    std::collections::HashMap<(String, String, String), tokio::sync::oneshot::Sender<()>>;
static CALLS: std::sync::LazyLock<std::sync::Mutex<Pending>> =
    std::sync::LazyLock::new(Default::default);
struct Job((String, String, String));
impl Drop for Job {
    fn drop(&mut self) {
        CALLS.lock().unwrap().remove(&self.0);
    }
}
pub async fn rpc(core: &Core, method: &str, p: &Value, device: Option<&str>) -> RpcResult {
    let id = p["audioId"]
        .as_str()
        .ok_or_else(|| invalid("需要音频引用"))?;
    let owner = video::scope(device);
    let load = |id: &str| video::load(core, id, &owner, None);
    let v = load(id)?;
    let token = p["requestId"].as_str().unwrap_or_default();
    let key = (owner.clone(), id.to_string(), token.to_string());
    if method == "music.cancel" {
        return Ok(
            json!({"cancelled":CALLS.lock().unwrap().remove(&key).is_some_and(|ch|ch.send(()).is_ok())}),
        );
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let _job = if !token.is_empty() {
        let mut map = CALLS.lock().unwrap();
        if map.contains_key(&key) {
            return Err(invalid("该分析还在进行"));
        }
        map.insert(key.clone(), tx);
        Some(Job(key))
    } else {
        None
    };
    let b = other(method, p)?.map(load).transpose()?;
    let mut result = tokio::select! {
       biased;
       Ok(())=rx=>return Err(invalid("分析已取消，已完成区间可继续使用")),
       r=dispatch(core,method,&v,b.as_ref(),p)=>r?
    };
    load(id)?;
    if let Some(w) = b {
        load(&w.id)?;
    }
    if method=="music.midi" {audio_outputs::export(core,&owner,None,&mut result,true)?;}
    Ok(result)
}
#[cfg(not(feature = "music"))]
pub async fn run(_: &Core, _: &Video, _: Option<&Video>, _: &Value) -> RpcResult {
    Err(invalid("当前构建不包含音乐分析"))
}
#[cfg(feature = "music")]
pub async fn run(core: &Core, v: &Video, b: Option<&Video>, p: &Value) -> RpcResult {
    if !enabled() {
        return Err(invalid("音乐分析已停用"));
    }
    let mut result = local::one(core, v, p).await?;
    if let Some(w) = b {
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
        let second = local::one(core, w, &q).await?;
        result["comparison"] = music_analysis::compare(&result["music"], &second["music"]);
        result["other"] = second;
    }
    Ok(result)
}
#[cfg(feature = "music")]
mod local {
    use super::*;
    use music_analysis::{Analysis, extract, report};
    use std::sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    };
    type Cache = std::collections::VecDeque<(String, Arc<Analysis>)>;
    fn cache_key(
        sha: &str,
        track: u32,
        start: u64,
        len: usize,
        rate: u32,
        version: &str,
    ) -> String {
        format!("{sha}:{track}:{start}:{len}:{rate}:{version}:ffmpeg7")
    }
    static LOCAL: OnceLock<Mutex<Cache>> = OnceLock::new();
    struct Cancel(Arc<AtomicBool>);
    impl Drop for Cancel {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release)
        }
    }
    #[test]
    fn music_key_separates_versions_and_tracks() {
        assert_ne!(
            cache_key("x", 1, 0, 20, 44, "v1"),
            cache_key("x", 1, 0, 20, 44, "v2")
        );
        assert_ne!(
            cache_key("x", 1, 0, 20, 44, "v1"),
            cache_key("x", 0, 0, 20, 44, "v1")
        );
    }
    pub(super) async fn one(core: &Core, v: &Video, p: &Value) -> RpcResult {
        let mut q = p.clone();
        let start = p["startMs"].as_f64().unwrap_or(0.);
        let end = p["endMs"].as_f64().unwrap_or(v.index.end as f64 / 1000.);
        if end > v.index.end as f64 / 1000. + 0.001 {
            return Err(invalid("选段超出原片"));
        }
        q["endMs"] = json!(end.min(start + 60000.));
        let mut c = audio::decode(core, v, &q).await?;
        let mut view = audio::coverage(v, &c, &q);
        let flag = Cancel(Arc::new(AtomicBool::new(false)));
        let cancel = flag.0.clone();
        let mut key = cache_key(
            &v.sha,
            c.format.track,
            c.first,
            c.len(),
            c.format.rate,
            music_analysis::VERSION,
        );
        let origin = c.time(0);
        let through = c.time(c.len());
        let more = end > through + 0.1;
        let resumed = p["continueFromMs"].as_f64();
        if more || resumed.is_some() {
            key.push_str(":continuous")
        }
        let mut prior = vec![];
        if let Some(mut pos) = resumed {
            if pos < 0. || pos >= start || p.get("startBeat").is_some() {
                return Err(invalid("续读范围无效"));
            }
            while pos + 0.05 < start {
                let next = (pos
                    + (60000f64).min(
                        96000000. / 4. / c.format.channels as f64 * 1000. / c.format.rate as f64,
                    ))
                .min(start);
                let mut k = cache_key(
                    &v.sha,
                    c.format.track,
                    c.format.frame(pos),
                    (c.format.frame(next) - c.format.frame(pos)) as usize,
                    c.format.rate,
                    music_analysis::VERSION,
                );
                k.push_str(":continuous");
                let cached = LOCAL
                    .get_or_init(|| Mutex::new(Cache::new()))
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(s, _)| s == &k)
                    .map(|r| r.1.clone());
                let a = if let Some(r) = cached {
                    r
                } else {
                    // Eviction limits memory usage, never how far a caller can continue.
                    let previous=audio::decode(core,v,&json!({"startMs":(pos-300.).max(0.),"endMs":(next+300.).min(v.index.end as f64/1000.),"track":c.format.track})).await?;
                    let flag = cancel.clone();
                    tokio::task::spawn_blocking(move || {
                        let mut a = extract(&previous, &flag)?;
                        a.hits.retain(|h| h.ms >= pos && h.ms < next);
                        a.windows.retain(|w| w.ms >= pos && w.ms < next);
                        Ok::<_, String>(Arc::new(a))
                    })
                    .await
                    .map_err(|_| invalid("前段读取被中断"))?
                    .map_err(|e| invalid(&e))?
                };
                prior.push(a);
                pos = next;
            }
        }
        let cache = LOCAL.get_or_init(|| Mutex::new(Cache::new()));
        let ready = cache
            .lock()
            .unwrap()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, a)| a.clone());
        // Inspect both sides of a page boundary without duplicating events.
        let halo = if ready.is_none() && (resumed.is_some() || more) {
            let mut context = q.clone();
            context["startMs"] = json!((origin - 300.).max(0.));
            context["endMs"] = json!((through + 300.).min(v.index.end as f64 / 1000.));
            Some(audio::decode(core, v, &context).await?)
        } else {
            None
        };
        let opts = json!({"beatsMs":p["beatsMs"],"cursor":p["cursor"]});
        let beat = p["startBeat"].as_u64().zip(p["endBeat"].as_u64());
        if beat.is_none() && (p.get("startBeat").is_some() || p.get("endBeat").is_some()) {
            return Err(invalid("需要起止拍序号"));
        }
        let (r, first, n) = tokio::task::spawn_blocking(move || -> Result<_, String> {
            let a = match ready {
                Some(a) => a,
                None => {
                    let mut measured=extract(&c,&cancel)?;
                    if let Some(context)=halo{
                       let extended=extract(&context,&cancel)?;
                       if context.time(context.len())>=through-0.01{
                          measured.hits=extended.hits.into_iter().filter(|h|h.ms>=origin&&h.ms<through).collect();
                       }
                    }
                    let a=Arc::new(measured);
                    let mut rows = cache.lock().unwrap();
                    rows.push_front((key, a.clone()));
                    rows.truncate(12);
                    a
                }
            };
            if let Some((i, j)) = beat {
                let marks = opts["beatsMs"]
                    .as_array()
                    .map(|v| v.iter().filter_map(Value::as_f64).collect::<Vec<_>>())
                    .or_else(|| {
                        music_analysis::pulse(&a.hits)
                            .map(|_| a.hits.iter().map(|h| h.ms).collect())
                    })
                    .ok_or("没有稳定拍点，请按秒选段")?;
                if i >= j || j as usize > marks.len() || marks.windows(2).any(|p| p[0] >= p[1]) {
                    return Err("拍点范围无效".into());
                }
                let f = &c.format;
                let x = f.frame(marks[i as usize]);
                let y = marks
                    .get(j as usize)
                    .map_or(c.first + c.len() as u64, |m| f.frame(*m));
                if x < c.first || y > c.first + c.len() as u64 || x >= y {
                    return Err("拍点超出当前范围".into());
                }
                let at = |k: u64| (k - c.first) as usize * f.channels as usize;
                c = Arc::new(audio_contract::Chunk {
                    first: x,
                    format: f.clone(),
                    samples: c.samples[at(x)..at(y)].to_vec(),
                });
                let subset = extract(&c, &cancel)?;
                let sub = if opts["beatsMs"].is_array() {
                    json!({"beatsMs":&marks[i as usize..j as usize]})
                } else {
                    json!({})
                };
                return Ok((report(&c, &subset, &sub)?, c.first, c.len()));
            }
            let mut r=report(&c,&a,&opts)?;
            if !prior.is_empty(){
               let mut hits=vec![];let mut windows=vec![];
               for part in prior.iter().chain(std::iter::once(&a)){
                music_analysis::merge(&mut hits,&part.hits);
                windows.extend_from_slice(&part.windows);
               }
               let step=music_analysis::pulse(&hits).unwrap_or(500.);
               r["combined"]=json!({"startMs":resumed,"endMs":through,"onsetCount":hits.len(),"repeatedCandidates":music_analysis::repeat(&windows,step,through)});
            }
            Ok((r,c.first,c.len()))
        })
        .await
        .map_err(|_| invalid("音乐计算中断"))?
        .map_err(|s| invalid(&s))?;
        let rate = view["track"]["rate"].as_f64().unwrap();
        if beat.is_some() {
            view["startMs"] = json!(first as f64 * 1000. / rate);
            view["endMs"] = json!((first + n as u64) as f64 * 1000. / rate);
            view["listen"] = audio::listen(v, first as f64 * 1000. / rate,
                (first + n as u64) as f64 * 1000. / rate,
                view["track"]["track"].as_u64().unwrap_or_default() as u32,
                n * view["track"]["channels"].as_u64().unwrap_or(1) as usize);
            view["firstSample"] = json!(first);
            view["frames"] = json!(n);
        } else if end > q["endMs"].as_f64().unwrap() && view["nextMs"].is_null() {
            view["nextMs"] = view["endMs"].clone();
        }
        view["engine"] = json!(format!("music-analysis/{}", music_analysis::VERSION));
        view["throughMs"] = view["endMs"].clone();
        view["music"] = r;
        view["scope"] = json!(if start > 0.
            || end < v.index.end as f64 / 1000.
            || !view["nextMs"].is_null()
            || beat.is_some()
        {
            "section"
        } else {
            "whole"
        });
        Ok(view)
    }
}

#[cfg(all(test, windows, feature = "music"))]
#[tokio::test]
async fn music_resume_with_evicted_page() {
    let root = std::env::temp_dir().join(new_id());
    let mut core = fixture::core(&root);
    core.program = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let c = audio_contract::Chunk {
        format: audio_contract::Format {
            rate: 8000,
            channels: 1,
            track: 0,
            layout: "mono".into(),
            offset_us: 0,
        },
        first: 0,
        samples: (0..64000)
            .map(|k| {
                if k % 4000 < 1500 {
                    (k as f32 * 0.2).sin()
                } else {
                    0.
                }
            })
            .collect(),
    };
    let bytes = audio::wave(&c);
    let v = Video {
        id: "test".into(),
        sha: video::digest(&bytes),
        index: audio::probe(&core, &bytes).await.unwrap(),
        bytes,
    };
    let r = run(&core, &v, None, &json!({"startMs":4000,"continueFromMs":0}))
        .await
        .unwrap();
    assert_eq!(r["music"]["combined"]["onsetCount"], 16);
    assert_eq!(r["music"]["combined"]["endMs"], 8000.);
    let r = run(
        &core,
        &v,
        None,
        &json!({"startMs":4000,"beatsMs":[4000,4505,5000,5500,6000,6500,7000,7500]}),
    )
    .await
    .unwrap();
    assert_eq!(r["startMs"], 4000.);
    assert_eq!(r["music"]["beatsMs"][1], 4505.);
    assert_ne!(r["music"]["onsetsMs"], r["music"]["beatsMs"]);
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}
