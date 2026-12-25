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
    if method == "music.midi" {
        audio_outputs::export(core, &owner, None, &mut result, true)?;
    }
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
    let Some(w) = b else {
        return local::one(core, v, p, false).await;
    };
    let mut left = p.clone();
    let mut right = p.clone();
    for (key, alt) in [
        ("track", "otherTrack"),
        ("startMs", "otherStartMs"),
        ("endMs", "otherEndMs"),
    ] {
        if let Some(x) = p.get(alt) {
            right[key] = x.clone()
        }
    }
    for (source, item) in [(v, &mut left), (w, &mut right)] {
        let duration = audio::end_ms(core, source, item).await?;
        let num = |key: &str, default: f64| {
            item.get(key)
                .map_or(Some(default), Value::as_f64)
                .ok_or_else(|| invalid("选段时间无效"))
        };
        let (start, end) = (num("startMs", 0.)?, num("endMs", duration)?);
        if start < 0. || end <= start || end > duration + 0.001 {
            return Err(invalid("请核对双方实际音轨选段"));
        }
        item["startMs"] = json!(start);
        item["endMs"] = json!(end);
    }
    let mut origins = [
        left["startMs"].as_f64().unwrap(),
        right["startMs"].as_f64().unwrap(),
    ];
    let starts = origins;
    let ends = [
        left["endMs"].as_f64().unwrap(),
        right["endMs"].as_f64().unwrap(),
    ];
    if p.get("continueFromMs").is_some() {
        let original = p["continueFromMs"]
            .as_f64()
            .ok_or_else(|| invalid("续读起点无效"))?;
        if starts[0] != starts[1] || ends[0] != ends[1] || p.get("comparisonCursor").is_some() {
            return Err(invalid("两侧选段不同，请从原选段使用双侧续读凭据"));
        }
        origins = [original; 2];
    }
    let key = json!([
        v.id,
        v.sha,
        w.id,
        w.sha,
        origins,
        ends,
        left["track"],
        right["track"],
        p["beatsMs"],
        p["startBeat"],
        p["endBeat"],
        music_analysis::VERSION
    ]);
    let stamp = |progress: &Value| video::digest(json!([key, progress]).to_string().as_bytes());
    if let Some(token) = p.get("comparisonCursor") {
        let progress = &token["positions"];
        if token["binding"] != stamp(progress) {
            return Err(invalid("两侧来源或选段已改变，请重新比较"));
        }
        for (i, item) in [&mut left, &mut right].into_iter().enumerate() {
            let start = progress[i]
                .as_f64()
                .filter(|n| *n >= origins[i] && *n < ends[i])
                .ok_or_else(|| invalid("续读位置无效"))?;
            if start > origins[i] {
                item["continueFromMs"] = json!(origins[i]);
                item["startMs"] = json!(start);
            }
        }
    }
    let mut result = local::one(core, v, &left, true).await?;
    let mut second = local::one(core, w, &right, true).await?;
    let mut next = [0.; 2];
    let mut more = [false; 2];
    let mut series = vec![];
    for (i, (page, item)) in [(&mut result, &left), (&mut second, &right)]
        .into_iter()
        .enumerate()
    {
        let through = page["endMs"].as_f64().unwrap();
        let start = item["startMs"].as_f64().unwrap();
        more[i] = page["nextMs"].is_number();
        next[i] = if more[i] { through } else { start };
        if more[i] && through <= start {
            return Err(invalid("音轨没有可续读的采样"));
        }
        series.push(
            page["music"]
                .as_object_mut()
                .unwrap()
                .remove("_series")
                .ok_or_else(|| invalid("起音分析结果缺失"))?,
        );
    }
    let mut comparison = music_analysis::compare(&series[0], &series[1]);
    comparison["complete"] = json!(!more[0] && !more[1]);
    comparison["coverage"] = json!([result["selection"], second["selection"]]);
    comparison["levelScope"] = json!("当前各侧解码段");
    if more[0] || more[1] {
        let pos = json!(next);
        result["nextComparison"] = json!({"positions":pos,"binding":stamp(&pos)});
    }
    result["comparison"] = comparison;
    result["other"] = second;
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
    // Use exactly the same PCM window and event context after cache eviction.
    async fn measure(
        core: &Core,
        v: &Video,
        c: Arc<audio_contract::Chunk>,
        duration: f64,
        continuous: bool,
        cancel: Arc<AtomicBool>,
    ) -> Result<Arc<Analysis>, RpcError> {
        let mut key = cache_key(
            &v.sha,
            c.format.track,
            c.first,
            c.len(),
            c.format.rate,
            music_analysis::VERSION,
        );
        if continuous {
            key.push_str(":continuous")
        }
        let cache = LOCAL.get_or_init(|| Mutex::new(Cache::new()));
        if let Some((_, a)) = cache.lock().unwrap().iter().find(|(k, _)| *k == key) {
            return Ok(a.clone());
        }
        let origin = c.time(0);
        let through = c.time(c.len());
        let context = if continuous {
            let pad = audio::context_frames(&c.format);
            let from = c.format.ms(c.first.saturating_sub(pad));
            let to = c.format.ms(c.first + c.len() as u64 + pad).min(duration);
            let extended = audio::decode(
                core,
                v,
                &json!({"track":c.format.track,"startMs":from,"endMs":to}),
            )
            .await?;
            if extended.first + (extended.len() as u64) < c.format.frame(to) {
                return Err(invalid("起音分析前后文不完整"));
            }
            Some(extended)
        } else {
            None
        };
        let a = tokio::task::spawn_blocking(move || {
            let mut measured = extract(&c, &cancel)?;
            if let Some(context) = context {
                let extended = extract(&context, &cancel)?;
                measured.hits = extended
                    .hits
                    .into_iter()
                    .filter(|h| h.ms >= origin && h.ms < through)
                    .collect();
            }
            Ok::<_, String>(Arc::new(measured))
        })
        .await
        .map_err(|_| invalid("音乐计算中断"))?
        .map_err(|e| invalid(&e))?;
        let mut rows = cache.lock().unwrap();
        rows.push_front((key, a.clone()));
        rows.truncate(12);
        Ok(a)
    }
    pub(super) async fn one(core: &Core, v: &Video, p: &Value, comparing: bool) -> RpcResult {
        let mut q = p.clone();
        let duration = audio::end_ms(core, v, p).await?;
        let start = p
            .get("startMs")
            .map_or(Some(0.), Value::as_f64)
            .ok_or_else(|| invalid("开始时间无效"))?;
        if p.get("endMs").is_some_and(|v| !v.is_number())
            || p.get("continueFromMs").is_some_and(|v| !v.is_number())
            || p.get("beatsMs").is_some_and(|v| {
                v.as_array()
                    .is_none_or(|a| a.iter().any(|b| !b.is_number()))
            })
        {
            return Err(invalid("选段时间或拍点无效"));
        }
        let end = p["endMs"].as_f64().unwrap_or(duration);
        if end > duration + 0.001 {
            return Err(invalid("选段超出原片"));
        }
        q["endMs"] = json!(audio::segment_end(core, v, p, start, end).await?);
        let mut c = audio::decode(core, v, &q).await?;
        let mut view = audio::coverage(v, &c, p, duration);
        let flag = Cancel(Arc::new(AtomicBool::new(false)));
        let cancel = flag.0.clone();
        let through = c.time(c.len());
        let more = view["nextMs"].is_number();
        if more && p.get("startBeat").is_some() {
            return Err(invalid("请先选择包含所需拍点的时间段"));
        }
        let resumed = p["continueFromMs"].as_f64();
        let mut prior = vec![];
        if let Some(mut pos) = resumed {
            if pos < 0. || pos >= start || p.get("startBeat").is_some() {
                return Err(invalid("续读范围无效"));
            }
            while c.format.frame(pos) < c.first {
                let previous = audio::decode(
                    core,
                    v,
                    &json!({"track":c.format.track,"startMs":pos,"endMs":audio::segment_end(core,v,p,pos,start).await?}),
                )
                .await?;
                let next = previous.time(previous.len());
                if next <= pos || previous.first + previous.len() as u64 > c.first {
                    return Err(invalid("续读前段不连续"));
                }
                prior.push(measure(core, v, previous, duration, true, cancel.clone()).await?);
                pos = next;
            }
        }
        let a = measure(
            core,
            v,
            c.clone(),
            duration,
            more || resumed.is_some(),
            cancel.clone(),
        )
        .await?;
        let opts = json!({"beatsMs":p["beatsMs"],"cursor":p["cursor"]});
        let beat = p["startBeat"].as_u64().zip(p["endBeat"].as_u64());
        if beat.is_none() && (p.get("startBeat").is_some() || p.get("endBeat").is_some()) {
            return Err(invalid("需要起止拍序号"));
        }
        let (r, first, n) = tokio::task::spawn_blocking(move || -> Result<_, String> {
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
                if marks.iter().any(|&m|m<0. || f.frame(m)<c.first || f.frame(m)>=c.first+c.len() as u64)
                    || marks.windows(2).any(|p|f.frame(p[0])>=f.frame(p[1])) {return Err("拍点越界或重复".into());}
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
                let mut sub = if opts["beatsMs"].is_array() {
                    json!({"beatsMs":&marks[i as usize..j as usize]})
                } else {
                    json!({})
                };
                sub["cursor"]=opts["cursor"].clone();
                let mut r=report(&c,&subset,&sub)?;
                if comparing {r["_series"]=music_analysis::series(&r,&subset.hits,&subset.windows)}
                return Ok((r,c.first,c.len()));
            }
            let mut r=report(&c,&a,&opts)?;
            if comparing && prior.is_empty(){r["_series"]=music_analysis::series(&r,&a.hits,&a.windows)}
            if !prior.is_empty(){
               let mut hits=vec![];let mut windows=vec![];
               for part in prior.iter().chain(std::iter::once(&a)){
                music_analysis::merge(&mut hits,&part.hits);
                windows.extend_from_slice(&part.windows);
               }
               if comparing{r["_series"]=music_analysis::series(&r,&hits,&windows)}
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
            view["listen"] = audio::listen(
                v,
                first as f64 * 1000. / rate,
                (first + n as u64) as f64 * 1000. / rate,
                view["track"]["track"].as_u64().unwrap_or_default() as u32,
                n * view["track"]["channels"].as_u64().unwrap_or(1) as usize,
            );
            view["firstSample"] = json!(first);
            view["frames"] = json!(n);
            view["selection"] = json!({"startMs":view["startMs"],"endMs":view["endMs"],"throughMs":view["endMs"],"complete":true});
        }
        view["engine"] = json!(format!("music-analysis/{}", music_analysis::VERSION));
        view["throughMs"] = view["endMs"].clone();
        view["music"] = r;
        view["scope"] =
            json!(
                if start > 0. || end < duration || !view["nextMs"].is_null() || beat.is_some() {
                    "section"
                } else {
                    "whole"
                }
            );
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
    let r = run(
        &core,
        &v,
        None,
        &json!({"beatsMs":[1000.01,1500.45,1850.1],"startBeat":0,"endBeat":2}),
    )
    .await
    .unwrap();
    assert_eq!(
        r["firstSample"],
        (1000.01_f64 * r["track"]["rate"].as_f64().unwrap() / 1000.).ceil() as u64
    );
    let marks: Vec<_> = (0..140).map(|i| 250 + i * 50).collect();
    let mut options = json!({"beatsMs":marks,"startBeat":2,"endBeat":137});
    let first = run(&core, &v, None, &options).await.unwrap();
    let cursor = first["music"]["nextCursor"].as_u64().unwrap();
    options["cursor"] = json!(cursor);
    let next = run(&core, &v, None, &options).await.unwrap();
    let beats = next["music"]["beatsMs"].as_array().unwrap();
    assert_eq!(beats[0].as_f64(), Some(marks[2 + cursor as usize] as f64));
    assert_eq!(beats.len() + cursor as usize, 135);
    assert!(next["music"]["nextCursor"].is_null());
    for invalid in [
        json!({"endMs":"8000"}),
        json!({"endMs":-1}),
        json!({"startMs":5000,"endMs":4000}),
        json!({"beatsMs":[100.,-4.]}),
    ] {
        assert!(run(&core, &v, None, &invalid).await.is_err());
    }
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}
