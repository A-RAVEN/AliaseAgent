//! Decode only local, app-owned MP4 bytes. No paths, protocols or filters from tool input.
use super::*;
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tokio::{io::AsyncReadExt, process::Command, sync::Semaphore};

static SLOTS: Semaphore = Semaphore::const_new(2);
pub const MAX_FRAMES: usize = 18000;
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Index {
    #[serde(default,skip_serializing_if="Option::is_none")]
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

async fn run(
    core: &Core,
    bytes: &[u8],
    args: &[&str],
    max: usize,
) -> Result<(Vec<u8>, String), RpcError> {
    let _permit = tokio::time::timeout(Duration::from_secs(5), SLOTS.acquire())
        .await
        .map_err(|_| bad("视频解码繁忙"))?
        .map_err(|_| bad("视频解码不可用"))?;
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
    let mut child = cmd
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
            "-enable_drefs",
            "0",
            "-use_absolute_path",
            "0",
            "-f",
            "mov",
            "-max_pixels",
            "8294400",
            "-i",
        ])
        .arg(&temp.0)
        .args(["-map", "0:V:0", "-sn", "-dn", "-map_metadata", "-1"])
        .args(args)
        .spawn()
        .map_err(|_| bad("本机视频解码组件不可用"))?;
    let mut out = child.stdout.take().unwrap().take(max as u64 + 1);
    let mut err = child.stderr.take().unwrap().take(16 * 1024 * 1024 + 1);
    let (mut data, mut log) = (vec![], vec![]);
    let status = tokio::time::timeout(Duration::from_secs(25), async {
        let (n, m) = tokio::try_join!(out.read_to_end(&mut data), err.read_to_end(&mut log))?;
        if n > max || m > 16 * 1024 * 1024 {
            return Err(bad("视频解码结果过大"));
        }
        Ok::<_, RpcError>(child.wait().await?)
    })
    .await
    .map_err(|_| bad("视频解码超时"))??;
    if !status.success() {
        return Err(bad("无法解码 MP4 视频或选定片段"));
    }
    Ok((data, String::from_utf8_lossy(&log).into_owned()))
}

pub async fn probe(core: &Core, bytes: &[u8]) -> Result<Index, RpcError> {
    if bytes.get(4..8) != Some(b"ftyp") {
        return Err(bad("仅支持 MP4/H.264"));
    }
    let (_, log) = run(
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
            .checked_sub(*base.get_or_insert(raw))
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
        filename:None,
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
) -> Result<Vec<u8>, RpcError> {
    let select = ids
        .iter()
        .map(|n| format!("eq(n\\,{n})"))
        .collect::<Vec<_>>()
        .join("+");
    let filter = format!("select={select},format=rgb24");
    let max = (index.width * index.height * 3) as usize * ids.len();
    let (out, _) = run(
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
    Ok(out)
}

pub async fn clip(core: &Core, bytes: &[u8], start: i64, end: i64) -> Result<Vec<u8>, RpcError> {
    let (data, _) = run(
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
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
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
