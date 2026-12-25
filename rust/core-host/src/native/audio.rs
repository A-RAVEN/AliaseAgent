//! Authenticated group media adapter. No member, path or DB in signal processors.
use super::*;
use audio_contract::{Chunk, Event, Format, Processor, Request};
use std::sync::{Arc, Mutex, OnceLock, atomic::AtomicBool};
use video::{Video, decoder::transcode};
fn bad(s: &str) -> RpcError {
    RpcError::invalid(s)
}
pub fn extension(filename: Option<&str>) -> bool {
    filename.is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().rsplit('.').next(),
            Some("wav" | "mp3" | "flac")
        )
    })
}
fn kind(b: &[u8]) -> Result<(&'static str, &'static str), RpcError> {
    if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") {
        Ok(("wav", "audio/wav"))
    } else if b.starts_with(b"fLaC") {
        Ok(("flac", "audio/flac"))
    } else if b.starts_with(b"ID3") || b.len() > 2 && b[0] == 255 && b[1] & 224 == 224 {
        Ok(("mp3", "audio/mpeg"))
    } else if b.get(4..8) == Some(b"ftyp") {
        Ok(("mov", "video/mp4"))
    } else {
        Err(bad("无法读取音频，请选择有效的 WAV、FLAC 或 MP3 文件"))
    }
}
pub fn info(v: &Video) -> Value {
    json!({"editAvailable":editing::enabled(),"notesAvailable":transcription::enabled(),"musicAvailable":music::enabled(),"audioId":v.id,"videoId":v.id,"filename":v.index.filename,"bytes":v.bytes.len(),"sha256":v.sha,"hasAudio":true,"durationMs":v.index.end as f64/1000.,"mimeType":kind(&v.bytes).map(|t|t.1).unwrap_or("")})
}

#[derive(Clone)]
struct Span {
    format: Format,
    first: u64,
    end: u64,
}
impl Span {
    fn end_ms(&self) -> f64 {
        self.format.ms(self.end)
    }
    fn describe(&self) -> Value {
        let mut value = json!(self.format);
        value["startMs"] = json!(self.format.ms(self.first));
        value["endMs"] = json!(self.end_ms());
        value["frames"] = json!(self.end - self.first);
        value
    }
}

async fn span(core: &Core, b: &[u8], track: u32) -> Result<Span, RpcError> {
    let (fmt, _) = kind(b)?;
    let (_, first, permit) = transcode(
        core,
        b,
        &["-frames:a", "1", "-af", "ashowinfo", "-f", "null", "-"],
        1024,
        Some((fmt, track)),
    )
    .await?;
    drop(permit);
    let f = audio_local::decoded_format(&first, track).map_err(|e| bad(&e))?;
    // Measure in the same sample domain as selection(). The resampler
    // accounts for a positive PTS gap, so never add the offset twice.
    let (_,log,_permit)=transcode(core,b,&["-af","aresample=first_pts=0,astats=measure_perchannel=none:measure_overall=Number_of_samples","-f","null","-"],1024,Some((fmt,track))).await?;
    let end = log
        .lines()
        .filter_map(|l| {
            l.split_once("Number of samples: ")?
                .1
                .trim()
                .parse::<u64>()
                .ok()
        })
        .max()
        .ok_or_else(|| bad("无法确定音轨长度"))?;
    let first = (f.offset_us.max(0) as f64 * f.rate as f64 / 1e6).round() as u64;
    if end <= first {
        return Err(bad("该音轨没有可用采样"));
    }
    Ok(Span {
        format: f,
        first,
        end,
    })
}
type Spans = std::collections::BTreeMap<(String, u32), Span>;
async fn selected(core: &Core, v: &Video, p: &Value) -> Result<Span, RpcError> {
    if !v.index.audio {
        return Err(bad("该媒体没有音轨"));
    }
    let track = p
        .get("track")
        .map_or(Some(0), Value::as_u64)
        .and_then(|i| u32::try_from(i).ok())
        .ok_or_else(|| bad("请指定有效音轨"))?;
    static CACHE: OnceLock<Mutex<Spans>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = (v.sha.clone(), track);
    if let Some(s) = cache.lock().unwrap().get(&key).cloned() {
        return Ok(s);
    }
    let s = span(core, &v.bytes, track).await?;
    let mut entries = cache.lock().unwrap();
    if entries.len() >= 128 {
        entries.pop_first();
    }
    entries.insert(key, s.clone());
    Ok(s)
}
const PCM_BYTES: usize = 96 * 1024 * 1024;
fn capacity(f: &Format) -> u64 {
    PCM_BYTES as u64 / 4 / f.channels as u64
}
pub(super) fn context_frames(f: &Format) -> u64 {
    f.frame(300.).min(capacity(f) / 4)
}
fn segment_limit(span: &Span, start: f64, end: f64) -> f64 {
    let f = &span.format;
    let first = f.frame(start).max(span.first);
    let length = (capacity(f) - 2 * context_frames(f)).min(60 * f.rate as u64);
    end.min(f.ms(first.saturating_add(length)))
}
pub(super) async fn segment_end(
    core: &Core,
    v: &Video,
    p: &Value,
    start: f64,
    end: f64,
) -> Result<f64, RpcError> {
    Ok(segment_limit(&selected(core, v, p).await?, start, end))
}
#[test]
fn music_delayed_start_and_context_fit_pcm_budget() {
    let mut span = Span {
        format: Format {
            rate: 96000,
            channels: 8,
            track: 1,
            offset_us: 65000000,
            layout: "7.1".into(),
        },
        first: 65 * 96000,
        end: 180 * 96000,
    };
    assert_eq!(segment_limit(&span, 0., 80000.), 80000.);
    let stop = span.format.frame(segment_limit(&span, 0., 180000.));
    assert_eq!(
        stop - span.first + 2 * context_frames(&span.format),
        capacity(&span.format)
    );
    span.format.channels = 1;
    assert_eq!(segment_limit(&span, 0., 180000.), 125000.);
}
pub(super) async fn end_ms(core: &Core, v: &Video, p: &Value) -> Result<f64, RpcError> {
    Ok(selected(core, v, p).await?.end_ms())
}

pub async fn probe(core: &Core, b: &[u8]) -> Result<video::Index, RpcError> {
    if kind(b)?.0 == "mov" {
        return Err(bad("请用原始 MP4 文件名附加视频"));
    }
    let end = (span(core, b, 0).await?.end_ms() * 1000.).round() as i64;
    Ok(video::Index {
        filename: None,
        width: 0,
        height: 0,
        audio: true,
        end,
        pts: vec![],
    })
}
type Cached = Option<((String, u32, u64, u64), Arc<Chunk>)>;
static LAST: OnceLock<Mutex<Cached>> = OnceLock::new();
pub async fn decode(core: &Core, v: &Video, p: &Value) -> Result<Arc<Chunk>, RpcError> {
    decode_at(core, v, p, None).await
}
pub async fn decode_at(
    core: &Core,
    v: &Video,
    p: &Value,
    bounds: Option<(u64, u64)>,
) -> Result<Arc<Chunk>, RpcError> {
    if !v.index.audio {
        return Err(bad("该媒体没有音轨"));
    }
    let span = selected(core, v, p).await?;
    let f = span.format.clone();
    let start = p
        .get("startMs")
        .map_or(Some(0.), Value::as_f64)
        .ok_or_else(|| bad("开始时间无效"))?;
    let end = p
        .get("endMs")
        .map_or(Some(span.end_ms()), Value::as_f64)
        .ok_or_else(|| bad("结束时间无效"))?;
    if !(start >= 0. && end > start && end <= span.end_ms() + 0.001) {
        return Err(bad("请指定原片内的有效起止时间"));
    }
    let origin = span.first;
    let (a, limit) =
        bounds.unwrap_or_else(|| (f.frame(start).max(origin), f.frame(end).min(span.end)));
    if a < origin || a >= limit || limit > f.frame(end) {
        return Err(bad("采样范围不在音轨内"));
    }

    if f.frame(end) <= origin {
        return Err(bad("所选时间在音轨开始前，没有音频覆盖"));
    }
    let max = PCM_BYTES;
    let b = limit.min(a.saturating_add(max as u64 / 4 / f.channels as u64));
    if b <= a {
        return Err(bad("选段短于一个采样点"));
    }
    let key = (v.sha.clone(), f.track, a, b);
    let cache = LAST.get_or_init(|| Mutex::new(None));
    if let Some((_, c)) = cache.lock().unwrap().as_ref().filter(|(k, _)| k == &key) {
        return Ok(c.clone());
    }
    let fmt = kind(&v.bytes)?.0;
    let filter = audio_local::selection(a, b);
    let (raw, _, _permit) = transcode(
        core,
        &v.bytes,
        &["-af", &filter, "-c:a", "pcm_f32le", "-f", "f32le", "pipe:1"],
        max,
        Some((fmt, f.track)),
    )
    .await?;
    let samples = raw
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let c = Arc::new(Chunk {
        format: f,
        first: a,
        samples,
    });
    if !c.valid() {
        return Err(bad("所选区间没有可用音频"));
    }
    *cache.lock().unwrap() = Some((key, c.clone()));
    Ok(c)
}
pub fn wave(c: &Chunk) -> Vec<u8> {
    let channels = c.format.channels;
    let bytes = c.samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(bytes as usize + 44);
    out.extend(b"RIFF");
    out.extend((bytes + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(c.format.rate.to_le_bytes());
    out.extend((c.format.rate * channels as u32 * 2).to_le_bytes());
    out.extend((channels * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    for x in &c.samples {
        out.extend(((x.clamp(-1., 1.) * 32768.).round() as i16).to_le_bytes())
    }
    out
}
// Transport pages never change the selected interval.
pub fn listen(v: &Video, start: f64, end: f64, track: u32, _samples: usize) -> Value {
    json!(format!(
        "[回听](#audio={}&t={start}&track={track}&end={end})",
        v.id
    ))
}
pub fn coverage(v: &Video, c: &Chunk, p: &Value, duration: f64) -> Value {
    let frames = |ms: f64| {
        let time = (ms * 1000.).round() as i64;
        let i = v.index.pts.partition_point(|&t| t < time);
        json!({"beforeUs":i.checked_sub(1).and_then(|k|v.index.pts.get(k)),"afterUs":v.index.pts.get(i)})
    };
    let end = p["endMs"].as_f64().unwrap_or(duration);
    let requested = p["continueFromMs"]
        .as_f64()
        .or_else(|| p["startMs"].as_f64())
        .unwrap_or_default();
    let origin = (c.format.offset_us.max(0) as f64 * c.format.rate as f64 / 1e6).round() as u64;
    let first = c.format.frame(requested).max(origin);
    let last = c.format.frame(end.min(duration));
    let through = c.first + c.len() as u64;
    let mut value = json!({"requestedStartMs":requested,"requestedEndMs":end,"audioId":v.id,"track":c.format,"durationMs":duration,"firstSample":c.first,"frames":c.len(),"startMs":c.time(0),"endMs":c.time(c.len()),"engine":"audio-local/1","samplePrecisionMs":1000./c.format.rate as f64});
    value["listen"] = listen(
        v,
        c.format.ms(first),
        c.format.ms(last),
        c.format.track,
        c.samples.len(),
    );
    value["selection"] = json!({"startMs":c.format.ms(first),"endMs":c.format.ms(last),"throughMs":c.time(c.len()),"complete":through>=last});
    if c.format.frame(requested) < origin {
        value["selection"]["missingBefore"] = json!({"startMs":requested,"endMs":c.format.ms(origin),"reason":"这段时间音轨尚未开始"});
    }
    if last > through {
        value["nextMs"] = json!(c.time(c.len()))
    }
    if !v.index.pts.is_empty() {
        value["adjacentFrames"] = json!([frames(p["startMs"].as_f64().unwrap_or(0.)), frames(end)])
    }
    value
}
fn meter(core: &Core) -> (audio_contract::Capability, &'static dyn Processor) {
    let processor: &dyn Processor = &audio_local::Meter;
    let mut cap = processor.describe();
    cap.enabled = std::env::var_os("ALIASAGENT_DISABLE_AUDIO_ANALYSIS").is_none();
    cap.ready = core.program.join("tools/ffmpeg.exe").is_file();
    (cap, processor)
}
struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}
pub async fn analyze(core: &Core, v: &Video, p: &Value) -> RpcResult {
    let (cap, processor) = meter(core);
    if cap.status(true) != "ready" {
        return Err(bad("本地分析已停用或缺少解码组件"));
    }
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let flag = stop.0.clone();
    let c = decode(core, v, p).await?;
    let end = end_ms(core, v, p).await?;
    let mut result = coverage(v, &c, p, end);
    let options =
        json!({"cursor":p["cursor"],"matchStartMs":p["matchStartMs"],"matchEndMs":p["matchEndMs"]});
    result["measurements"] = tokio::task::spawn_blocking(move || {
        let mut out = Value::Null;
        let req = Request {
            operation: "measure".into(),
            major: 1,
            minor: 0,
            options,
        };
        audio_contract::stream(
            processor,
            &req,
            true,
            [Ok(Arc::unwrap_or_clone(c))],
            &flag,
            |ev| {
                match ev {
                    Event::Data(x) => out = x,
                    Event::Progress { through } => out["throughSample"] = json!(through),
                    Event::Stopped(cause) => return Err(cause),
                }
                Ok(())
            },
        )
        .map(|_| out)
    })
    .await
    .map_err(|_| bad("音频分析已中断"))?
    .map_err(|s| bad(&s))?;
    if !v.index.pts.is_empty() {
        for e in result["measurements"]["events"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            let ms = e["peakMs"]
                .as_f64()
                .or(e["atMs"].as_f64())
                .or(e["startMs"].as_f64())
                .unwrap_or_default();
            let i = v
                .index
                .pts
                .partition_point(|&t| t < (ms * 1000.).round() as i64);
            e["adjacentFrames"] = json!({"beforeUs":i.checked_sub(1).and_then(|k|v.index.pts.get(k)), "afterUs":v.index.pts.get(i)});
        }
    }
    Ok(result)
}
pub async fn rpc(core: &Core, method: &str, p: &Value, device: Option<&str>) -> RpcResult {
    if method == "audio.capabilities" {
        let (cap, _) = meter(core);
        return Ok(
            json!({"status":cap.status(true),"module":cap,"music":music::enabled(),"musicModule":music::capability(),"musicStatus":music::capability().status(true)}),
        );
    }
    let id = p["audioId"]
        .as_str()
        .or_else(|| p["videoId"].as_str())
        .ok_or_else(|| bad("需要媒体引用"))?;
    let owner = video::scope(device);
    let v = video::load(core, id, &owner, None)?;
    let result = if method == "audio.inspect" {
        let mut value = v.info();
        value["audioId"] = json!(id);
        if v.index.audio {
            let count = video::decoder::audio_count(core, &v.bytes, kind(&v.bytes)?.0).await?;
            let mut tracks = vec![];
            for track in 0..count {
                tracks.push(match selected(core, &v, &json!({"track":track})).await {
                    Ok(span) => span.describe(),
                    Err(_) => json!({"track":track,"unavailable":true,"reason":"该音轨无法解码"}),
                });
            }
            value["tracks"] = json!(tracks);
        }
        value
    } else if method == "audio.preview" {
        let span = selected(core, &v, p).await?;
        let start = p
            .get("startMs")
            .map_or(Some(0.), Value::as_f64)
            .ok_or_else(|| bad("开始时间无效"))?;
        let end = p
            .get("endMs")
            .map_or(Some(span.end_ms()), Value::as_f64)
            .ok_or_else(|| bad("结束时间无效"))?;
        let first = span.first.max(span.format.frame(start));
        let stop = span.format.frame(end).min(span.end);
        let limit = stop.min(first.saturating_add(2 * 1024 * 1024 / span.format.channels as u64));
        let c = decode_at(core, &v, p, Some((first, limit))).await?;
        let mut value = coverage(&v, &c, p, span.end_ms());
        use base64::Engine;
        let mean_square = c.samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>()
            / c.samples.len().max(1) as f64;
        value["rmsDb"] = json!(10. * mean_square.max(1e-12).log10());
        value["wav"] = json!(base64::engine::general_purpose::STANDARD.encode(wave(&c)));
        value
    } else {
        analyze(core, &v, p).await?
    };
    video::load(core, id, &owner, None)?;
    Ok(result)
}

#[cfg(test)]
#[test]
fn audio_missing_dependency_and_cancel() {
    let root = std::env::temp_dir().join(new_id());
    let mut core = fixture::core(&root);
    core.program = root.clone();
    let (mut cap, _) = meter(&core);
    assert!(!cap.ready);
    cap.enabled = false;
    assert_eq!(cap.status(true), "disabled");
    let token = Arc::new(AtomicBool::new(false));
    drop(Stop(token.clone()));
    assert!(token.load(std::sync::atomic::Ordering::Acquire));
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}
