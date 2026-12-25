//! Decode only local, app-owned MP4 bytes. No paths, protocols or filters from tool input.
use super::*;
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    sync::{Semaphore, SemaphorePermit},
};

static SLOTS: Semaphore = Semaphore::const_new(2);
const IDLE: Duration = Duration::from_secs(25);
pub const MAX_FRAMES: usize = 18000;
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Index {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
    pub end: i64,
    pub pts: Vec<i64>,
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

async fn acquire(slots: &Semaphore) -> Result<SemaphorePermit<'_>, RpcError> {
    slots.acquire().await.map_err(|_| bad("视频解码不可用"))
}

// stdout carries actual media. Only an advancing showinfo frame number
// qualifies as progress on stderr, including when seeking a late selection.
async fn drain(
    mut out: impl AsyncRead + Unpin,
    mut err: impl AsyncRead + Unpin,
    max: usize,
) -> Result<(Vec<u8>, Vec<u8>), RpcError> {
    let (mut data, mut log) = (Vec::new(), Vec::new());
    let (mut bytes, mut lines) = (vec![0; 64 * 1024], vec![0; 16 * 1024]);
    let (mut eof, mut done) = (false, false);
    let (mut offset, mut last) = (0, None);
    let mut deadline = tokio::time::Instant::now() + IDLE;
    while !eof || !done {
        tokio::select! {
            biased;
            _ = tokio::time::sleep_until(deadline) => return Err(bad("视频解码无进展，已停止，可缩小选段后重试")),
            n = out.read(&mut bytes), if !eof => {
                let n=n?;
                eof=n==0;
                if data.len()+n>max {return Err(bad("视频解码结果过大"))}
                if n>0 {deadline=tokio::time::Instant::now()+IDLE;}
                data.extend_from_slice(&bytes[..n]);
            }
            n = err.read(&mut lines), if !done => {
                let n=n?;
                done=n==0;
                if log.len()+n>16*1024*1024 {return Err(bad("视频解码日志过大"))}
                log.extend_from_slice(&lines[..n]);
                while let Some(end)=log[offset..].iter().position(|b|*b==b'\n') {
                    let line=String::from_utf8_lossy(&log[offset..offset+end]);
                    if line.trim_start().starts_with("[Parsed_showinfo_")
                        && let Some((_,num))=line.split_once("] n:")
                        && let Some(frame)=num.split_whitespace().next().and_then(|v|v.parse::<usize>().ok())
                        && last.is_none_or(|old|frame>old) {
                        last=Some(frame);
                        deadline=tokio::time::Instant::now()+IDLE;
                    }
                    offset+=end+1;
                }
            }
        }
    }
    Ok((data, log))
}

// Cancellation drops the waiting future. Retain the slot and source file
// until the child has actually exited, including on Windows.
struct Running(Option<(tokio::process::Child, Temp, SemaphorePermit<'static>)>);
impl Drop for Running {
    fn drop(&mut self) {
        if let Some((mut child, temp, permit)) = self.0.take() {
            let _ = child.start_kill();
            tokio::spawn(async move {
                let _ = child.wait().await;
                drop((temp, permit));
            });
        }
    }
}

async fn run(
    core: &Core,
    bytes: &[u8],
    args: &[&str],
    max: usize,
) -> Result<(Vec<u8>, String, SemaphorePermit<'static>), RpcError> {
    transcode(core,bytes,args,max,None).await
}

pub(crate) async fn transcode(core:&Core,bytes:&[u8],args:&[&str],max:usize,audio:Option<(&str,u32)>)
 -> Result<(Vec<u8>, String, SemaphorePermit<'static>),RpcError>{
    transcode_map(core,bytes,args,max,audio,None).await
}
pub(crate) async fn audio_count(core:&Core,bytes:&[u8],fmt:&str)->Result<usize,RpcError>{
    let (_,log,_permit)=transcode_map(core,bytes,&["-c:a","copy","-frames:a","1","-f","null","-"],1024,Some((fmt,0)),Some("0:a")).await?;
    Ok(log.lines().take_while(|l|!l.contains("Stream mapping:")).filter(|l|l.trim_start().starts_with("Stream #0:") && l.contains("Audio: ")).count())
}

async fn transcode_map(core:&Core,bytes:&[u8],args:&[&str],max:usize,audio:Option<(&str,u32)>,mapping:Option<&str>)
 -> Result<(Vec<u8>, String, SemaphorePermit<'static>),RpcError>{
    let permit = acquire(&SLOTS).await?;
    let dir = core.root.join("video-tmp");
    fs::create_dir_all(&dir)?;
    let temp = Temp(dir.join(format!("{}.mp4", new_id())));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp.0)?;
    f.write_all(bytes)?;
    drop(f);
    let mut cmd = Command::new(core.program.join("tools").join("ffmpeg.exe"));
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args([
            "-hide_banner",
            "-nostdin",
            "-nostats",
            "-xerror",
            "-max_alloc",
            "134217728",
            "-threads",
            "2",
            "-filter_threads",
            "2",
            "-protocol_whitelist",
            "file",
        ]);
    let fmt=audio.map_or("mov",|p|p.0);
    if fmt=="mov"{cmd.args([
            "-enable_drefs",
            "0",
            "-use_absolute_path",
            "0",
        ]);}
    if audio.is_some(){cmd.args(["-copyts","-start_at_zero"]);}
    let stream=audio.map_or("0:V:0".to_owned(),|(_,i)|format!("0:a:{i}"));
    let mut child=cmd.args(["-f",fmt,
            "-max_pixels",
            "8294400",
            "-i",
        ])
        .arg(&temp.0)
        .args(["-map", mapping.unwrap_or(&stream), "-sn", "-dn", "-map_metadata", "-1"])
        .args(args)
        .spawn()
        .map_err(|_| bad("本机视频解码组件不可用"))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let mut running = Running(Some((child, temp, permit)));
    let (data, log) = drain(out, err, max).await?;
    let status = tokio::time::timeout(IDLE, running.0.as_mut().unwrap().0.wait())
        .await
        .map_err(|_| bad("视频解码进程未退出"))??;
    let (_, _, permit) = running.0.take().unwrap();
    if !status.success() {
        return Err(bad(if audio.is_some(){"无法解码音频，请检查文件或所选音轨"}else{"无法解码 MP4 视频或选定片段"}));
    }
    Ok((data, String::from_utf8_lossy(&log).into_owned(), permit))
}

pub async fn probe(core: &Core, bytes: &[u8]) -> Result<Index, RpcError> {
    if bytes.get(4..8) != Some(b"ftyp") {
        return Err(bad("仅支持 MP4/H.264"));
    }
    let (_, log, _permit) = run(
        core,
        bytes,
        &[
            "-an",
            "-vf",
            "showinfo=checksum=0",
            "-frames:v",
            "18001",
            "-fps_mode",
            "passthrough",
            "-f",
            "null",
            "-",
        ],
        0,
    )
    .await?;
    let invalid = || bad("无效的视频轨、尺寸、帧数或时间轴");
    let (mut width, mut height, mut duration) = (0, 0, 0);
    let mut pts = Vec::new();
    let mut base = None;
    let mut scale = None;
    let mut audio = false;
    let mut h264 = false;
    for l in log.lines() {
        let l = l.trim();
        if l.starts_with("Stream #0:") {
            audio |= l.contains("Audio:");
            if l.contains("Video:") && !l.contains("attached pic") && !l.contains("wrapped_avframe")
            {
                if h264 || !l.contains("Video: h264 ") {
                    return Err(bad("需要单路 H.264 视频轨"));
                }
                h264 = true;
            }
        }
        if !l.starts_with("[Parsed_showinfo_") {
            continue;
        }
        if let Some((_, t)) = l.split_once("config in time_base: ") {
            if scale.is_some() {
                return Err(invalid());
            }
            let (n, d) = t
                .split(',')
                .next()
                .and_then(|v| v.split_once('/'))
                .ok_or_else(invalid)?;
            let factor =
                n.parse::<f64>().unwrap_or_default() * 1e6 / d.parse::<f64>().unwrap_or_default();
            if !factor.is_finite() || factor <= 0. {
                return Err(invalid());
            }
            scale = Some(factor);
        }
        if !l.contains("] n:") {
            continue;
        }
        let val = |key: &str| {
            l.split_once(key)
                .and_then(|(_, v)| v.split_whitespace().next())
                .ok_or_else(invalid)
        };
        let (w, h) = val(" s:")?.split_once('x').ok_or_else(invalid)?;
        let (w, h) = (
            w.parse::<u32>().unwrap_or_default(),
            h.parse::<u32>().unwrap_or_default(),
        );
        if w == 0
            || h == 0
            || w > 8192
            || h > 8192
            || w * h > 8294400
            || (!pts.is_empty() && (width, height) != (w, h))
        {
            return Err(invalid());
        }
        (width, height) = (w, h);
        let raw = val(" pts:")?.parse::<i64>().map_err(|_| invalid())?;
        let time = (raw
            .checked_sub(*base.get_or_insert(if audio {raw.min(0)} else {raw}))
            .ok_or_else(invalid)? as f64
            * scale.ok_or_else(invalid)?)
        .round() as i64;
        duration =
            (val(" duration:")?.parse::<f64>().unwrap_or_default() * scale.unwrap()).round() as i64;
        if time < 0
            || time > 600_000_000
            || pts.len() >= MAX_FRAMES
            || pts.last().is_some_and(|p| *p > time)
        {
            return Err(invalid());
        }
        pts.push(time);
    }
    let last = *pts.last().ok_or_else(invalid)?;
    if !h264 {
        return Err(invalid());
    }
    let end = last.saturating_add(duration.max(1));
    if end > 600_000_000 {
        return Err(invalid());
    }
    Ok(Index {
        filename: None,
        width,
        height,
        audio,
        end,
        pts,
    })
}

pub async fn frames(
    core: &Core,
    bytes: &[u8],
    index: &Index,
    ids: &[usize],
) -> Result<(Vec<u8>, SemaphorePermit<'static>), RpcError> {
    let select = ids
        .iter()
        .map(|n| format!("eq(n\\,{n})"))
        .collect::<Vec<_>>()
        .join("+");
    let filter = format!("showinfo=checksum=0,select={select},format=rgb24");
    let max = (index.width * index.height * 3) as usize * ids.len();
    let (out, _, permit) = run(
        core,
        bytes,
        &[
            "-an",
            "-vf",
            &filter,
            "-frames:v",
            &ids.len().to_string(),
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "pipe:1",
        ],
        max,
    )
    .await?;
    if out.len() != max {
        return Err(bad("视频帧不完整"));
    }
    Ok((out, permit))
}

pub async fn clip(core: &Core, bytes: &[u8], start: i64, end: i64) -> Result<Vec<u8>, RpcError> {
    let (data, _, _permit) = run(
        core,
        bytes,
        &[
            "-map",
            "0:a:0?",
            "-ss",
            &format!("{:.6}", start as f64 / 1e6),
            "-t",
            &format!("{:.6}", (end - start) as f64 / 1e6),
            "-vf",
            "showinfo=checksum=0,pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-c:a",
            "aac",
            "-movflags",
            "frag_keyframe+empty_moov",
            "-f",
            "mp4",
            "pipe:1",
        ],
        MAX_BYTES,
    )
    .await?;
    if data.is_empty() {
        return Err(bad("选定片段为空"));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncWriteExt, duplex, empty};
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn video_queue_accepts_slow_release_and_cancellation() {
        let slots = Semaphore::new(1);
        let first = acquire(&slots).await.unwrap();
        tokio::select! {
            _=sleep(Duration::from_secs(6))=>{},
            _=acquire(&slots)=>panic!("busy slot acquired"),
        }
        let (second, _) = tokio::join!(acquire(&slots), async {
            sleep(Duration::from_secs(7)).await;
            drop(first);
        });
        assert_eq!(slots.available_permits(), 0);
        drop(second.unwrap());
        assert_eq!(slots.available_permits(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn video_decoder_counts_bytes_and_real_frames_only() {
        let (out, mut data) = duplex(512);
        let (err, mut log) = duplex(512);
        let produce = async move {
            sleep(Duration::from_secs(20)).await;
            log.write_all(b"[Parsed_showinfo_0 @ 0] n: 12 pts: 345\n")
                .await
                .unwrap();
            sleep(Duration::from_secs(20)).await;
            data.write_all(b"ok").await.unwrap();
            sleep(Duration::from_secs(20)).await;
        };
        let (result, _) = tokio::join!(drain(out, err, 2), produce);
        assert_eq!(result.unwrap().0, b"ok");
        let (err, mut log) = duplex(512);
        let unrelated = async move {
            loop {
                if log
                    .write_all(b"warning\n[Parsed_showinfo_1 @ 0] n: 12 pts: 345\n")
                    .await
                    .is_err()
                {
                    break;
                }
                sleep(Duration::from_secs(10)).await;
            }
        };
        let before = tokio::time::Instant::now();
        let (result, _) = tokio::join!(drain(empty(), err, 0), unrelated);
        assert!(result.unwrap_err().message.contains("无进展"));
        assert!(before.elapsed() <= Duration::from_secs(31));
        assert!(drain(&b"oversize"[..], empty(), 2).await.is_err());
    }
}
