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

async fn tracks(core: &Core, b: &[u8]) -> Result<Vec<Format>, RpcError> {
    let (fmt, _) = kind(b)?;
    let (_, log, _permit) = transcode(
        core,
        b,
        &["-frames:a", "1", "-af", "ashowinfo", "-f", "null", "-"],
        1024,
        Some((fmt, 0)),
    )
    .await?;
    drop(_permit);
    let mut tracks = audio_local::formats(&log).map_err(|s| bad(&s))?;
    for f in &mut tracks {
        let next;
        let current = if f.track == 0 {
            &log
        } else {
            next = transcode(
                core,
                b,
                &["-af", "ashowinfo", "-frames:a", "1", "-f", "null", "-"],
                1024,
                Some((fmt, f.track)),
            )
            .await?
            .1;
            &next
        };
        f.offset_us = current
            .lines()
            .find_map(|l| {
                l.split_once("pts_time:")?
                    .1
                    .split_whitespace()
                    .next()?
                    .parse::<f64>()
                    .ok()
            })
            .map(|t| (t * 1e6).round() as i64)
            .ok_or_else(|| bad("无法确定音轨起点"))?;
    }
    Ok(tracks)
}
pub async fn probe(core: &Core, b: &[u8]) -> Result<video::Index, RpcError> {
    let (fmt, _) = kind(b)?;
    if fmt == "mov" {
        return Err(bad("请用原始 MP4 文件名附加视频"));
    }
    let f = tracks(core, b).await?.remove(0);
    let (_, log, _permit) = transcode(
        core,
        b,
        &[
            "-af",
            "astats=measure_perchannel=none:measure_overall=Number_of_samples",
            "-f",
            "null",
            "-",
        ],
        1024,
        Some((fmt, 0)),
    )
    .await?;
    let end = log
        .lines()
        .filter_map(|l| {
            l.split_once("Number of samples: ")?
                .1
                .trim()
                .parse::<i64>()
                .ok()
        })
        .max()
        .filter(|n| *n > 0)
        .map(|samples| (samples as f64 * 1e6 / f.rate as f64).round() as i64)
        .ok_or_else(|| bad("音频为空或格式损坏"))?;
    if f.rate == 0 {
        return Err(bad("采样率无效"));
    }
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
    decode_at(core,v,p,None).await
}
pub async fn decode_at(core:&Core,v:&Video,p:&Value,bounds:Option<(u64,u64)>)->Result<Arc<Chunk>,RpcError>{
    if !v.index.audio {
        return Err(bad("该媒体没有音轨"));
    }
    let track = p
        .get("track")
        .map_or(Some(0), Value::as_u64)
        .ok_or_else(|| bad("请指定有效音轨"))?;
    let f = tracks(core, &v.bytes)
        .await?
        .into_iter()
        .nth(track as usize)
        .ok_or_else(|| bad("未找到所选音轨"))?;
    let start = p
        .get("startMs")
        .map_or(Some(0.), Value::as_f64)
        .ok_or_else(|| bad("开始时间无效"))?;
    let end = p
        .get("endMs")
        .map_or(Some(v.index.end as f64 / 1000.), Value::as_f64)
        .ok_or_else(|| bad("结束时间无效"))?;
    if !(start >= 0. && end > start && end <= v.index.end as f64 / 1000. + 0.001) {
        return Err(bad("请指定原片内的有效起止时间"));
    }
    let origin = (f.offset_us.max(0) as f64 * f.rate as f64 / 1e6).round() as u64;
    let (a,limit)=bounds.unwrap_or_else(||(f.frame(start).max(origin),f.frame(end)));
    if a<origin||a>=limit||limit>f.frame(end){return Err(bad("采样范围不在音轨内"))}

    if f.frame(end) <= origin {
        return Err(bad("所选时间在音轨开始前，没有音频覆盖"));
    }
    let max = 96 * 1024 * 1024;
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
// Preserve exact comparison windows. A longer analysis than the preview
// transport supports still supplies a point cue, as in historical replies.
pub fn listen(v:&Video,start:f64,end:f64,track:u32,samples:usize)->Value {
    let tail=if samples<=2*1024*1024 {format!("&end={}",end.min(v.index.end as f64/1000.))}else{String::new()};
    json!(format!("[回听](#audio={}&t={start}&track={track}{tail})",v.id))
}
pub fn coverage(v: &Video, c: &Chunk, p: &Value) -> Value {
    let frames = |ms: f64| {
        let time = (ms * 1000.).round() as i64;
        let i = v.index.pts.partition_point(|&t| t < time);
        json!({"beforeUs":i.checked_sub(1).and_then(|k|v.index.pts.get(k)),"afterUs":v.index.pts.get(i)})
    };
    let end = p["endMs"].as_f64().unwrap_or(v.index.end as f64 / 1000.);
    let through = c.first + c.len() as u64;
    let mut value = json!({"requestedStartMs":p["startMs"].as_f64().unwrap_or_default(),"requestedEndMs":end,"audioId":v.id,"track":c.format,"durationMs":v.index.end as f64/1000.,"firstSample":c.first,"frames":c.len(),"startMs":c.time(0),"endMs":c.time(c.len()),"engine":"audio-local/1","samplePrecisionMs":1000./c.format.rate as f64});
    value["listen"] = listen(v,c.time(0),c.time(c.len()),c.format.track,c.samples.len());
    if c.format.frame(end) > through + 1
        && c.len() + 1 >= 96 * 1024 * 1024 / 4 / c.format.channels as usize
    {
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
    let mut result = coverage(v, &c, p);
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
        return Ok(json!({"status":cap.status(true),"module":cap,"music":music::enabled(),"musicModule":music::capability(),"musicStatus":music::capability().status(true)}));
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
            value["tracks"] = json!(tracks(core, &v.bytes).await?)
        }
        value
    } else if method=="audio.preview" {
        let c=decode(core,&v,p).await?;
        if c.samples.len()>2*1024*1024{return Err(bad("试听片段过长，请缩短范围"))}
        let mut value=coverage(&v,&c,p);
        use base64::Engine;
        let mean_square=c.samples.iter().map(|s|f64::from(*s).powi(2)).sum::<f64>()/c.samples.len().max(1) as f64;
        value["rmsDb"]=json!(10.*mean_square.max(1e-12).log10());
        value["wav"]=json!(base64::engine::general_purpose::STANDARD.encode(wave(&c)));
        value
    } else {
        analyze(core, &v, p).await?
    };
    video::load(core, id, &owner, None)?;
    Ok(result)
}

#[cfg(test)]
#[test]
fn audio_missing_dependency_and_cancel(){
    let root=std::env::temp_dir().join(new_id());
    let mut core=fixture::core(&root);
    core.program=root.clone();
    let (mut cap,_)=meter(&core);
    assert!(!cap.ready);
    cap.enabled=false;
    assert_eq!(cap.status(true),"disabled");
    let token=Arc::new(AtomicBool::new(false));
    drop(Stop(token.clone()));
    assert!(token.load(std::sync::atomic::Ordering::Acquire));
    drop(core);std::fs::remove_dir_all(root).unwrap();
}
