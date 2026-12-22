//! Offline PCM editor. Source IDs, files and authorization stay in the host.
use audio_contract::{Chunk, Format};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Clip {
    pub offset: usize,
    pub gain_db: f64,
    pub left_db: f64,
    pub right_db: f64,
    pub pan: f64,
    pub fade_in: usize,
    pub fade_out: usize,
    pub bass_db: f64,
    pub treble_db: f64,
    pub threshold_db: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Plan {
    pub rate: Option<u32>,
    pub channels: Option<u16>,
    pub clips: Vec<Clip>,
    pub crossfade: usize,
    pub target_rms_db: Option<f64>,
}
pub struct Mix {
    pub audio: Chunk,
    pub report: Value,
}

fn amp(db: f64) -> f64 {
    10f64.powf(db / 20.)
}
fn db(x: f64) -> Option<f64> {
    (x > 0.).then(|| 20. * x.log10())
}
fn ramp(i: usize, n: usize) -> f64 {
    if n < 2 || i >= n {
        1.
    } else {
        i as f64 / (n - 1) as f64
    }
}
fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("渲染已取消，已保存版本仍可用".into())
    } else {
        Ok(())
    }
}
fn sample(input: &Chunk, i: usize, ch: usize, rate: u32) -> f64 {
    let channels = input.format.channels as usize;
    let value = |frame: usize| input.samples[frame * channels + ch] as f64;
    if rate == input.format.rate {
        return value(i);
    }
    // Windowed sinc interpolation. The kernel never reads outside the cut.
    let x = i as f64 * input.format.rate as f64 / rate as f64;
    let scale = (rate as f64 / input.format.rate as f64).min(1.);
    let radius = 12. / scale;
    let mut total = 0.;
    let mut weight = 0.;
    for j in (x - radius).ceil().max(0.) as usize..=((x + radius) as usize).min(input.len() - 1) {
        let t = std::f64::consts::PI * (x - j as f64);
        let sinc = if t.abs() < 1e-10 {
            1.
        } else {
            (t * scale).sin() / (t * scale)
        };
        let w = sinc * (1. + (t / radius).cos());
        total += w * value(j);
        weight += w;
    }
    total / weight
}
fn validate(clip: &Clip, n: usize, channels: usize) -> Result<(), String> {
    if clip.fade_in > n || clip.fade_out > n || clip.fade_in == 1 || clip.fade_out == 1 {
        return Err("淡化长度应为零或至少两帧且不能超过片段".into());
    }
    if !(-1.0..=1.0).contains(&clip.pan)
        || [
            clip.left_db,
            clip.right_db,
            clip.gain_db,
            clip.bass_db,
            clip.treble_db,
        ]
        .iter()
        .any(|x| !(-160.0..=60.0).contains(x))
        || clip
            .threshold_db
            .is_some_and(|x| !(-160.0..=0.0).contains(&x))
    {
        return Err("电平或声像参数无效".into());
    }
    if channels == 1 && (clip.pan != 0. || clip.left_db != 0. || clip.right_db != 0.) {
        return Err("要调节左右声道，请选择立体声输出".into());
    }
    Ok(())
}
pub fn render(p: &Plan, inputs: &[Arc<Chunk>], stop: &AtomicBool) -> Result<Mix, String> {
    cancelled(stop)?;
    if inputs.is_empty()
        || inputs.len() != p.clips.len()
        || inputs.iter().any(|s| !s.valid() || s.format.channels > 2)
    {
        return Err("需要每个片段对应的单声道或立体声素材".into());
    }
    let rate = p.rate.unwrap_or(inputs[0].format.rate);
    let channels = p.channels.unwrap_or(inputs[0].format.channels);
    if !(1..=2).contains(&channels)
        || !(4000..=384000).contains(&rate)
        || p.target_rms_db
            .is_some_and(|t| !(-160.0..=0.0).contains(&t))
    {
        return Err("输出格式或目标电平无效".into());
    }
    if p.channels.is_none() && inputs.iter().any(|s| s.format.channels != channels) {
        return Err("声道数不同，请选择输出声道".into());
    }
    let nc = channels as usize;
    let mut len = 0;
    let mut lengths = vec![];
    for (clip, c) in p.clips.iter().zip(inputs) {
        let n = (c.len() as f64 * rate as f64 / c.format.rate as f64).round() as usize;
        if n == 0 {
            return Err("片段短于一个输出采样".into());
        }
        validate(clip, n, nc)?;
        len = len.max(clip.offset.checked_add(n).ok_or("偏移溢出")?);
        lengths.push(n);
    }
    let l = p.crossfade;
    if l > len / 2 || l == 1 {
        return Err("交叉淡化应为零或至少两帧，最长为全长一半".into());
    }
    // Bound peak memory before the first allocation, including silence inserted by offsets.
    if len > 256 * 1024 * 1024 / (4 * nc) {
        return Err("本次混音的浮点缓存超过 256 MiB，请缩短选段或拆段处理".into());
    }
    let mut samples = vec![0f32; len * nc];
    let mut tails = vec![];
    for (index, ((clip, c), &n)) in p.clips.iter().zip(inputs).zip(&lengths).enumerate() {
        let mut low = [0.; 2];
        let mut mid = [0.; 2];
        let bass = amp(clip.bass_db) - 1.;
        let high = amp(clip.treble_db) - 1.;
        let alpha = |hz: f64| 1. - (-std::f64::consts::TAU * hz / rate as f64).exp();
        let gains = [
            amp(clip.left_db) * (1. - clip.pan.max(0.)),
            amp(clip.right_db) * (1. + clip.pan.min(0.)),
        ];
        let gain = amp(clip.gain_db);
        for i in 0..n {
            if i % 2048 == 0 {
                cancelled(stop)?
            }
            let env = gain * ramp(i, clip.fade_in) * ramp(n - 1 - i, clip.fade_out);
            let a = sample(c, i, 0, rate);
            let b = if c.format.channels == 1 {
                a
            } else {
                sample(c, i, 1, rate)
            };
            for k in 0..nc {
                let x = if nc == 1 { (a + b) / 2. } else { [a, b][k] };
                low[k] += alpha(180.) * (x - low[k]);
                mid[k] += alpha(4000.) * (x - mid[k]);
                let mut y = (x + low[k] * bass + (x - mid[k]) * high) * env * gains[k];
                if let Some(t) = clip.threshold_db.map(amp) {
                    if y.abs() > t {
                        y = y.signum() * (t + (y.abs() - t) * 0.25)
                    }
                }
                if i == n - 1 && y.abs() > 0.01 && !tails.contains(&index) {
                    tails.push(index)
                }
                samples[(i + clip.offset) * nc + k] += y as f32;
            }
        }
    }
    let period = len - l;
    for i in 0..l {
        if i % 4096 == 0 {
            cancelled(stop)?
        }
        let f = ramp(i, l) as f32;
        for k in 0..nc {
            let end = (period + i) * nc + k;
            samples[end] = samples[end] * (1. - f) + samples[i * nc + k] * f;
        }
    }
    samples.drain(..l * nc);
    let rms =
        |s: &[f32]| (s.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
    let power = rms(&samples);
    let gain = p
        .target_rms_db
        .filter(|_| power > 0.)
        .map_or(1., |t| amp(t) / power);
    let mut peak = 0f64;
    let mut clipped = 0usize;
    for (i, x) in samples.iter_mut().enumerate() {
        if i % 8192 == 0 {
            cancelled(stop)?
        }
        let v = *x as f64 * gain;
        peak = peak.max(v.abs());
        if v > 32767. / 32768. || v < -1. {
            clipped += 1
        }
        *x = (v * 32768.).round().clamp(-32768., 32767.) as f32 / 32768.;
    }
    let jump = (0..nc)
        .map(|i| (samples[i] - samples[samples.len() - nc + i]).abs())
        .fold(0f32, f32::max);
    let report = json!({"rate":rate,"channels":channels,"frames":period,"durationMs":period as f64*1000./rate as f64,"inputFrames":lengths,"rotationFrames":l,"seamFrame":period,"crossfadeStart":period-l,"jump":jump,"tailRisk":tails,"preClipPeak":peak,"clippedSamples":clipped,"rmsDb":db(rms(&samples)),"appliedGainDb":db(gain),"silent":power==0.});
    Ok(Mix {
        audio: Chunk {
            first: 0,
            samples,
            format: Format {
                rate,
                track: 0,
                offset_us: 0,
                channels,
                layout: if nc == 1 { "mono" } else { "stereo" }.into(),
            },
        },
        report,
    })
}
#[cfg(test)]
mod tests;
