//! Versioned local measurements, independent of playback, storage and the chat host.
use audio_contract::Chunk;
use realfft::RealFftPlanner;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
pub fn capability() -> audio_contract::Capability {
    audio_contract::Capability {
        name: "music".into(),
        version: VERSION.into(),
        major: 1,
        minor: 0,
        enabled: true,
        ready: true,
    }
}
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Hit {
    pub ms: f64,
    pub energy: f64,
}
#[derive(Clone)]
pub struct Window {
    pub ms: f64,
    pub pitch: [f64; 12],
    pub bands: [f64; 4],
    pub flux: f64,
    pub centroid: f64,
    pub power: f64,
}
#[derive(Clone)]
pub struct Analysis {
    pub windows: Vec<Window>,
    pub hits: Vec<Hit>,
    pub hop: f64,
}
fn db(v: f64) -> f64 {
    10. * v.max(1e-12).log10()
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.)
}
fn normalize<const N: usize>(mut v: [f64; N]) -> [f64; N] {
    let norm = v.iter().sum::<f64>().max(1e-16);
    for x in &mut v {
        *x /= norm
    }
    v
}
pub fn extract(c: &Chunk, cancel: &AtomicBool) -> Result<Analysis, String> {
    if !c.valid() {
        return Err("无采样数据".into());
    }
    let rate = c.format.rate as f64;
    let stride = (rate * 0.02).round().max(1.) as usize;
    let size = (stride * 4).next_power_of_two().clamp(256, 16384);
    let mut planner = RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(size);
    let mut output = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let mut input = fft.make_input_vec();
    let hann: Vec<_> = (0..size)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / size as f64).cos())
        .collect();
    let mut prev = vec![0.; output.len()];
    let mut windows = vec![];
    let mono=c.mono();
    for i in (0..mono.len()).step_by(stride) {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        for (j, s) in input.iter_mut().enumerate() {
            *s = mono
                .get((i + j).wrapping_sub(size / 2))
                .copied()
                .unwrap_or_default() as f64
                * hann[j];
        }
        fft.process_with_scratch(&mut input, &mut output, &mut scratch)
            .map_err(|e| e.to_string())?;
        let mut w = Window {
            ms: c.time(i),
            pitch: [0.; 12],
            bands: [0.; 4],
            flux: 0.,
            centroid: 0.,
            power: 0.,
        };
        for (k, bin) in output.iter().enumerate().skip(1) {
            let hz = rate * k as f64 / size as f64;
            let energy = bin.norm_sqr() / (size * size) as f64;
            let amp = energy.sqrt();
            w.flux += (amp - prev[k]).max(0.);
            prev[k] = amp;
            w.centroid += hz * energy;
            w.power += energy;
            w.bands[[160., 800., 4000.].partition_point(|b| hz >= *b)] += energy;
            if (55.0..=4800.).contains(&hz) {
                let note = (69. + 12. * (hz / 440.).log2()).round() as usize;
                w.pitch[note % 12] += energy;
            }
        }
        w.centroid /= w.power.max(1e-14);
        windows.push(w)
    }
    let mut hits: Vec<Hit> = vec![];
    let hop = c.format.ms(stride as u64);
    for (i, w) in windows.iter().enumerate() {
        // Falling edges broaden the spectrum too. Reject isolated release flux.
        if i > 0
            && windows[i - 1].power > w.power
            && windows.get(i + 1).is_none_or(|v| v.power < w.power * 0.9)
        {
            continue;
        }
        if i == 0 && c.first > 0 {
            continue;
        }
        let span = &windows[i.saturating_sub(10)..(i + 11).min(windows.len())];
        let floor = median(span.iter().map(|v| v.flux).collect());
        if w.flux < 0.001 + floor * 2.5
            || i > 0 && windows[i - 1].flux > w.flux
            || windows.get(i + 1).is_some_and(|v| v.flux >= w.flux)
        {
            continue;
        }
        let peak = windows[i..(i + 4).min(windows.len())]
            .iter()
            .map(|x| x.power)
            .fold(0., f64::max);
        if hits.last().is_some_and(|h| w.ms - h.ms < 55.) {
            continue;
        }
        hits.push(Hit {
            ms: w.ms,
            energy: db(peak),
        })
    }
    Ok(Analysis { windows, hits, hop })
}
pub fn pulse(hits: &[Hit]) -> Option<f64> {
    let gaps: Vec<f64> = hits
        .windows(2)
        .map(|h| h[1].ms - h[0].ms)
        .filter(|x| *x >= 100. && *x <= 2000.)
        .collect();
    let m = median(gaps.clone());
    (gaps.len() >= 3
        && gaps.iter().filter(|g| (**g - m).abs() <= m * 0.16).count() * 3 >= gaps.len() * 2)
        .then_some(m)
}
pub fn merge(target: &mut Vec<Hit>, page: &[Hit]) {
    for h in page {
        if target.last().is_none_or(|last| last.ms < h.ms) {
            target.push(h.clone())
        }
    }
}
pub fn channels(c: &Chunk) -> Value {
    let mut pow = vec![0.; c.format.channels as usize];
    let mut dot = 0.;
    let mut peak = 0f64;
    for frame in c.frames() {
        for (v, x) in pow.iter_mut().zip(frame) {
            *v += (*x as f64).powi(2);
            peak = peak.max(x.abs() as f64)
        }
        if frame.len() == 2 {
            dot += frame[0] as f64 * frame[1] as f64
        }
    }
    let n = c.len() as f64;
    let mut r = json!({"rmsDb":db(pow.iter().sum::<f64>()/c.samples.len() as f64),"peakDb":db(peak*peak),"rmsChannelsDb":pow.iter().map(|x|db(x/n)).collect::<Vec<_>>()});
    if pow.len() == 2 && pow[0] * pow[1] > 0. {
        r["stereo"] = json!({"rightMinusLeftDb":db(pow[1])-db(pow[0]),"correlation":dot/(pow[0]*pow[1]).sqrt(),"midDb":db((pow[0]+pow[1]+2.*dot)/(4.*n)),"sideDb":db((pow[0]+pow[1]-2.*dot)/(4.*n))})
    }
    r
}
fn sums(w: &[Window]) -> ([f64; 12], [f64; 4]) {
    let mut a = [0.; 12];
    let mut b = [0.; 4];
    for x in w {
        for (k, v) in x.pitch.iter().enumerate() {
            a[k] += v
        }
        for (k, v) in x.bands.iter().enumerate() {
            b[k] += v
        }
    }
    (normalize(a), normalize(b))
}
fn dist(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / 2.
}
pub fn repeat(w: &[Window], step: f64, end: f64) -> Vec<Value> {
    let mut v = vec![];
    let mut times = vec![];
    let mut t = w[0].ms;
    while t + step <= end + 0.01 {
        let i = w.partition_point(|x| x.ms < t);
        let j = w.partition_point(|x| x.ms < t + step);
        v.push(sums(&w[i..j]).0);
        times.push(t);
        t += step;
    }
    let mut found = vec![];
    // Coarse pitch buckets bound candidates on long recordings. Verify full ordered phrases.
    let mut index = std::collections::HashMap::<Vec<usize>, Vec<usize>>::new();
    for i in 0..v.len().saturating_sub(3) {
        let key: Vec<_> = v[i..i + 4]
            .iter()
            .map(|a| (0..12).max_by(|&x, &y| a[x].total_cmp(&a[y])).unwrap())
            .collect();
        if v[i].iter().sum::<f64>() < 0.1 {
            continue;
        }
        let bucket = index.entry(key).or_default();
        for &k in bucket.iter().rev().take(16) {
            if i - k < 4 || k > 0 && dist(&v[k - 1], &v[i - 1]) < 0.12 {
                continue;
            }
            let mut n = 0;
            let mut err = 0.;
            while n < i - k && i + n < v.len() {
                let e = dist(&v[k + n], &v[i + n]);
                if e > 0.18 {
                    break;
                }
                err += e;
                n += 1;
            }
            if n >= 4 {
                found.push((n, err / n as f64, k, i))
            }
        }
        bucket.push(i);
    }
    found.sort_by_key(|v| std::cmp::Reverse(v.0));
    found.into_iter().take(12).map(|(n,e,k,i)|json!({"aMs":times[k],"bMs":times[i],"lengthMs":step*n as f64,"pitchSimilarity":1.-e})).collect()
}
pub fn report(c: &Chunk, a: &Analysis, opts: &Value) -> Result<Value, String> {
    let mut hits = a.hits.clone();
    let from = c.time(0);
    let end = c.time(c.len());
    if let Some(markers) = opts["beatsMs"].as_array() {
        let mut corrected = vec![];
        for b in markers {
            let ms = b
                .as_f64()
                .filter(|v| *v >= 0. && c.format.frame(*v)>=c.first && c.format.frame(*v)<c.first+c.len() as u64)
                .ok_or("拍点超出选段")?;
            if corrected.last().is_some_and(|h: &Hit| ms <= h.ms) {
                return Err("拍点须递增".into());
            }
            corrected.push(Hit {
                ms,
                energy: db(a.windows[a
                    .windows
                    .partition_point(|w| w.ms < ms)
                    .min(a.windows.len() - 1)]
                .power),
            })
        }
        hits = corrected;
    }
    let interval = pulse(&hits);
    let step = interval.unwrap_or(500.);
    let mut t = from;
    let mut regions = vec![];
    while t < end - 0.001 {
        let next = (t + step * 8.).min(end);
        let part = &a.windows
            [a.windows.partition_point(|x| x.ms < t)..a.windows.partition_point(|x| x.ms < next)];
        let section =
            &hits[hits.partition_point(|x| x.ms < t)..hits.partition_point(|x| x.ms < next)];
        let (pitch, bands) = sums(part);
        let rate = pulse(section);
        regions.push(json!({"startMs":t,"endMs":next,"intervalMs":rate,"bpmCandidates":rate.map(|r|[60000./r,30000./r,120000./r]),"pitchClass":pitch,"bands":bands,"centroidHz":part.iter().map(|x|x.centroid).sum::<f64>()/part.len().max(1) as f64,"dynamicDb":[db(part.iter().map(|x|x.power).fold(f64::MAX,f64::min).min(1.)),db(part.iter().map(|x|x.power).fold(0.,f64::max))]}));
        t = next;
    }
    let change_candidates = regions
        .windows(2)
        .filter_map(|pair| {
            let p = |v: &Value| {
                v["pitchClass"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_f64)
                    .collect::<Vec<_>>()
            };
            let distance = dist(&p(&pair[0]), &p(&pair[1]));
            (distance > 0.18).then(|| json!({"atMs":pair[1]["startMs"],"pitchDistance":distance}))
        })
        .collect::<Vec<_>>();
    let repeats = repeat(&a.windows, step, end);
    let structure:Vec<_>=repeats.iter().map(|r|json!({"kind":"returnCandidate","firstMs":r["aMs"],"returnsAtMs":r["bMs"],"lengthMs":r["lengthMs"]})).collect();
    let jump = c
        .frames()
        .next()
        .unwrap()
        .iter()
        .zip(c.frames().last().unwrap())
        .map(|(x, y)| (x - y).abs())
        .fold(0f32, f32::max);
    let tail = c
        .frames()
        .rev()
        .take(c.format.rate as usize / 100)
        .flatten()
        .map(|s| s.abs())
        .fold(0f32, f32::max);
    let accents: Vec<_> = hits
        .iter()
        .filter(|h| h.energy > median(hits.iter().take(200).map(|x| x.energy).collect()) + 1.)
        .map(|h| h.ms)
        .collect();
    let cursor = opts["cursor"].as_u64().unwrap_or(0) as usize;
    let page = a
        .hits
        .iter()
        .skip(cursor)
        .take(128)
        .map(|h| h.ms)
        .collect::<Vec<_>>();
    let beats = (interval.is_some() || opts["beatsMs"].is_array()).then(|| {
        hits.iter()
            .skip(cursor)
            .take(128)
            .map(|h| h.ms)
            .collect::<Vec<_>>()
    });
    let (pitch, bands) = sums(&a.windows);
    Ok(
        json!({"version":VERSION,"method":"spectral flux / local interval candidates","resolutionMs":a.hop,"levels":channels(c),"intervalMs":interval,"onsetsMs":page,"onsetCount":a.hits.len(),"beatsMs":beats,"nextCursor":(a.hits.len().max(hits.len())>cursor.saturating_add(128)).then(||cursor+128),"accentsMs":accents,"pitchClass":pitch,"bands":bands,"regions":regions,"changeCandidates":change_candidates,"formCandidates":structure,"repeatedCandidates":repeats,"loop":{"waveJump":jump,"tailPeak":tail,"offPulse":interval.map(|s|{let q=(end-from)/s;(q-q.round()).abs()>0.12}),"candidateMs":[from,end]},"certainty":if interval.is_some(){"候选拍级，不能推断拍号"}else{"按秒定位，未确定稳定拍级"}}),
    )
}
/// Full event series for comparison only. Never truncate analysis to the
/// display page. Overall level remains an explicitly page-local measurement.
pub fn series(report:&Value,hits:&[Hit],windows:&[Window])->Value{
    let(pitch,bands)=sums(windows);
    json!({"onsetsMs":hits.iter().map(|h|h.ms).collect::<Vec<_>>(),"intervalMs":pulse(hits),
        "levels":report["levels"],"pitchClass":pitch,"bands":bands})
}

pub fn compare(a: &Value, b: &Value) -> Value {
    let arr = |x: &Value, k: &str| {
        x[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect::<Vec<_>>()
    };
    let x = arr(a, "onsetsMs");
    let y = arr(b, "onsetsMs");
    let diff = |q: f64| {
        x.iter()
            .zip(&y)
            .map(|(i, j)| ((i - x[0]) - (j - y[0]) * q).abs())
            .collect::<Vec<_>>()
    };
    let ratio = a["intervalMs"]
        .as_f64()
        .zip(b["intervalMs"].as_f64())
        .map(|(x, y)| x / y);
    let db_a = a["levels"]["rmsDb"].as_f64().unwrap_or_default();
    let db_b = b["levels"]["rmsDb"].as_f64().unwrap_or_default();
    let count=x.len().min(y.len());
    let mut result=json!({"original":{"aRmsDb":db_a,"bRmsDb":db_b,"onsetDifferencesMs":diff(1.),"pitchDistance":dist(&arr(a,"pitchClass"),&arr(b,"pitchClass")),"bandDistance":dist(&arr(a,"bands"),&arr(b,"bands"))},"aligned":{"timeScale":ratio,"onsetDifferencesMs":ratio.map(diff),"gainForA_Db":(db_b-db_a).min(0.),"gainForB_Db":(db_a-db_b).min(0.),"matchGainDb":[(db_b-db_a).min(0.),(db_a-db_b).min(0.)]}});
    result["events"]=json!({"left":x.len(),"right":y.len(),"paired":count,"unpairedLeft":x.len()-count,
        "unpairedRight":y.len()-count,"alignment":"first_onset","scope":"cumulative"});
    for mode in ["original","aligned"]{
        let row=&mut result[mode];
        if let Some(values)=row["onsetDifferencesMs"].as_array_mut(){
            let max=values.iter().filter_map(Value::as_f64).reduce(f64::max);
            let mean=(count>0).then(||values.iter().filter_map(Value::as_f64).sum::<f64>()/count as f64);
            values.truncate(128);
            row["displayTruncated"]=json!(count>128);
            row["maxDifferenceMs"]=json!(max);
            row["meanDifferenceMs"]=json!(mean);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn note_releases_are_not_beats() {
        let c = Chunk {
            format: audio_contract::Format {
                rate: 44100,
                channels: 1,
                track: 0,
                layout: "mono".into(),
                offset_us: 0,
            },
            first: 0,
            samples: (0..176400)
                .map(|k| {
                    let t = (k % 22050) as f32 / 44100.;
                    (t * std::f32::consts::TAU * 440.).sin() * ((0.4 - t) * 50.).clamp(0., 1.)
                })
                .collect(),
        };
        let a = extract(&c, &AtomicBool::new(false)).unwrap();
        assert_eq!(pulse(&a.hits), Some(500.), "{:?}", a.hits);
    }
    #[test]
    fn rates_and_silence() {
        let hits = |m: f64| {
            (0..8)
                .map(|k| Hit {
                    ms: k as f64 * m,
                    energy: 0.,
                })
                .collect::<Vec<_>>()
        };
        let mut h = hits(500.);
        assert_eq!(pulse(&h), Some(500.));
        assert_eq!(pulse(&hits(250.)), Some(250.));
        merge(&mut h, &hits(500.));
        assert_eq!(h.len(), 8);
        let c = Chunk {
            format: audio_contract::Format {
                rate: 8000,
                channels: 1,
                track: 0,
                layout: "mono".into(),
                offset_us: 0,
            },
            first: 0,
            samples: vec![0.; 32000],
        };
        let a = extract(&c, &AtomicBool::new(false)).unwrap();
        let r = report(&c, &a, &Value::Null).unwrap();
        assert!(r["intervalMs"].is_null() && r["levels"]["stereo"].is_null());
        assert!(extract(&c, &AtomicBool::new(true)).is_err());
        let corrected = report(&c, &a, &json!({"beatsMs":[0,500,1000,1500,2000]})).unwrap();
        assert_eq!(corrected["intervalMs"], 500.);
        assert_eq!(corrected["onsetsMs"], json!([]));
    }
}

#[test]
fn differences_past_page_and_unpaired_hits(){
    let hits=(0..161).map(|i|Hit{ms:i as f64*500.,energy:1.}).collect::<Vec<_>>();
    let mut later=hits.clone();
    later[154].ms+=97.;
    later.pop();
    let a=series(&json!({}),&hits,&[]);
    let b=series(&json!({}),&later,&[]);
    let value=compare(&a,&b);
    assert_eq!(value["original"]["maxDifferenceMs"],97.);
    assert_eq!(value["events"]["unpairedLeft"],1);
    assert_eq!(value["events"]["paired"],160);
}
