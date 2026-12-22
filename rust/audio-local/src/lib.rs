//! Signal measurements on authorized interleaved PCM only.
use audio_contract::*;
use serde_json::{Value, json};
pub struct Meter;
fn db(x: f32) -> f32 {
    20. * x.max(1e-6).log10()
}
fn signature(samples: &[f32]) -> (f32, f32, f32) {
    let max = samples.iter().map(|v| v.abs()).fold(0., f32::max);
    let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
    let z = samples
        .windows(2)
        .filter(|w| w[0] <= 0. && w[1] > 0.)
        .count() as f32
        / samples.len() as f32;
    (db(max), db(rms), z)
}
impl Processor for Meter {
    fn describe(&self) -> Capability {
        Capability {
            name: "measure".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            major: 1,
            minor: 0,
            enabled: true,
            ready: true,
        }
    }
    fn process(&self, c: &Chunk, p: &Value) -> Result<Value, String> {
        let f = &c.format;
        let stride = (f.rate as usize / 100).max(1);
        let mut events = vec![];
        let (peak, rms, _) = signature(&c.samples);
        let mono = c.mono();
        let mut prev = -120.;
        let mut quiet = None;
        let start = p["matchStartMs"].as_f64();
        let end = p["matchEndMs"].as_f64();
        let mut hits = vec![];
        if let (Some(a), Some(b)) = (start, end) {
            let (i, j) = (f.frame(a), f.frame(b));
            if i < c.first || j <= i || j > c.first + c.len() as u64 {
                return Err("参照区间须在本页内".into());
            }
            let len = (j - i) as usize;
            let refsig = signature(&mono[(i - c.first) as usize..(j - c.first) as usize]);
            for k in (0..=c.len() - len).step_by((len / 4).max(stride)) {
                if (c.first + k as u64) < j && (c.first + k as u64 + len as u64) > i {
                    continue;
                }
                let item = signature(&mono[k..k + len]);
                let distance = (item.0 - refsig.0).abs()
                    + (item.1 - refsig.1).abs()
                    + 1000. * (item.2 - refsig.2).abs();
                hits.push((distance, k))
            }
            hits.sort_by(|a, b| a.0.total_cmp(&b.0))
        }
        for (i, x) in c.samples.chunks(stride * f.channels as usize).enumerate() {
            let (level, power, _) = signature(x);
            let t = c.time(i * stride);
            if power < -55. {
                quiet.get_or_insert(t);
            } else if let Some(a) = quiet.take() {
                events.push(json!({"kind":"quiet","startMs":a,"endMs":t}))
            }
            if (i>0 || c.first==0) && level > -45. && power - prev > 10. {
                let j = x
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                    .unwrap()
                    .0
                    / f.channels as usize;
                events.push(
                    json!({"kind":"onset","atMs":t,"peakMs":c.time(i*stride+j),"peakDb":level}),
                );
            }
            prev = power;
        }
        if let Some(a) = quiet {
            events.push(json!({"kind":"quiet","startMs":a,"endMs":c.time(c.len())}))
        }
        // Positive crossings at a consistent period are candidates, not source labels.
        for (i, x) in mono.chunks(stride * 10).enumerate() {
            let mut last = None;
            let gaps: Vec<_> = x
                .windows(2)
                .enumerate()
                .filter(|(_, v)| v[0] <= 0. && v[1] > 0.)
                .filter_map(|(k, _)| last.replace(k).map(|j| (k - j) as f32))
                .collect();
            if gaps.len() < 4 || signature(x).0 < -55. {
                continue;
            }
            let period = gaps.iter().sum::<f32>() / gaps.len() as f32;
            if gaps
                .iter()
                .all(|v| (v - period).abs() <= 1. + period * 0.03)
            {
                events.push(json!({"kind":"toneCandidate","atMs":c.time(i*stride*10),"hz":f.rate as f32/period}));
            }
        }
        events.sort_by_key(|v| {
            v["atMs"]
                .as_f64()
                .or_else(|| v["startMs"].as_f64())
                .unwrap_or(0.) as u64
        });
        let count = events.len();
        let cursor = p["cursor"].as_u64().unwrap_or_default() as usize;
        let page: Vec<_> = events.into_iter().skip(cursor).take(100).collect();
        let next = (cursor.saturating_add(page.len()) < count).then(|| cursor + page.len());
        Ok(
            json!({"implementation":self.describe().version,"track":c.format,"firstSample":c.first,"frames":c.len(),"startMs":c.time(0),"endMs":c.time(c.len()),"peakDbFS":peak,"rmsDbFS":rms,"silent":peak<= -120.,"events":page,"nextCursor":next,"eventCount":count,"resolutionMs":stride as f64*1000./f.rate as f64,"similarCandidates":hits.iter().take(10).map(|(d,k)|json!({"startMs":c.time(*k),"distance":d})).collect::<Vec<_>>() }),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silence_tone_and_peaks() {
        let mut c = Chunk {
            format: Format {
                rate: 44100,
                channels: 1,
                layout: "mono".into(),
                offset_us: 0,
                track: 0,
            },
            first: 0,
            samples: vec![0.; 44100],
        };
        assert_eq!(c.format.frame(125.), 5513);
        assert_eq!(Meter.process(&c, &Value::Null).unwrap()["silent"], true);
        for i in 0..4410 {
            c.samples[i] = (i as f32 * std::f32::consts::TAU * 440. / 44100.).sin();
        }
        c.samples[12000] = 1.;
        c.samples[15000] = 1.;
        let m = Meter
            .process(&c, &json!({"matchStartMs":0,"matchEndMs":100}))
            .unwrap();
        let e = m["events"].as_array().unwrap();
        assert_eq!(e.iter().filter(|v| v["kind"] == "onset").count(), 3);
        assert!(
            e.iter()
                .any(|v| v["hz"].as_f64().is_some_and(|h| (h - 440.).abs() < 1.))
        );
        c.first=5513;
        let trimmed=Meter.process(&c,&Value::Null).unwrap();
        assert!(!trimmed["events"].as_array().unwrap().iter().any(|e|e["kind"]=="onset" && e["atMs"]==trimmed["startMs"]));
        assert!(!m["similarCandidates"].as_array().unwrap().is_empty());
    }
}

/// Parse the stream table only, never interpret output streams as additional tracks.
pub fn formats(log: &str) -> Result<Vec<Format>, String> {
    let mut rows = vec![];
    for line in log.lines().take_while(|l| !l.contains("Stream mapping:")) {
        let Some((_, tail)) = line.split_once("Audio: ") else {
            continue;
        };
        if !line.trim_start().starts_with("Stream #0:") {
            continue;
        }
        let mut fields = tail.split(',').map(str::trim);
        let rate = fields
            .find_map(|x| x.strip_suffix(" Hz")?.parse::<u32>().ok())
            .filter(|x| *x > 0)
            .ok_or_else(|| String::from("音轨采样率未知"))?;
        let layout = fields.next().unwrap_or_default();
        let channels = match layout {
            "mono" => 1,
            "stereo" => 2,
            _ => {
                let mut it = layout.split(['.', ' ', '(']);
                let n = it.next().unwrap_or("").parse::<u16>().unwrap_or_default();
                n.saturating_add(it.next().unwrap_or("").parse().unwrap_or(0))
            }
        };
        if channels == 0 || channels > 64 {
            return Err(String::from("无法辨认声道布局"));
        }
        rows.push(Format {
            track: rows.len() as u32,
            rate,
            channels,
            layout: layout.into(),
            offset_us: 0,
        });
    }
    if rows.is_empty() {
        return Err(String::from("没有可读取的音轨"));
    }
    Ok(rows)
}
pub fn selection(first: u64, through: u64) -> String {
    format!("aresample=first_pts=0,atrim=start_sample={first}:end_sample={through}")
}
