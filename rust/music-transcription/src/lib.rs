//! Local dominant-voice drafts. All positions are in original media milliseconds.
use audio_contract::Chunk;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
pub mod compose;
pub mod parts;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub start_ms: f64,
    pub end_ms: f64,
    pub original: u8,
    pub midi: u8,
    pub prominence: f64,
}
#[derive(Serialize, Clone, Debug)]
pub struct Tempo {
    pub ms: f64,
    pub micros: u32,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub origin: f64,
    pub tempo: Vec<Tempo>,
    pub notes: Vec<Note>,
    pub harmony: Vec<Value>,
    pub tuning_cents: f64,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub index: usize,
    pub midi: u8,
}

fn interpret(mut pitch: [f64; 12], start: f64, end: f64) -> Value {
    let max = pitch.iter().copied().fold(0., f64::max);
    if max > 0. {
        for p in &mut pitch {
            *p /= max
        }
    }
    let mut chords = vec![];
    let mut keys = vec![];
    for i in 0..12 {
        for (kind, third, scale) in [
            ("major", 4, [0, 2, 4, 5, 7, 9, 11]),
            ("minor", 3, [0, 2, 3, 5, 7, 8, 10]),
        ] {
            let tones = [pitch[i], pitch[(i + third) % 12], pitch[(i + 7) % 12]];
            if tones.iter().all(|v| *v > 0.23) && pitch.iter().filter(|x| **x > 0.23).count() <= 6 {
                chords
                    .push(json!({"root":i,"quality":kind,"support":tones.iter().sum::<f64>()/3.}));
            }
            if pitch.iter().filter(|x| **x > 0.1).count() >= 3 {
                let energy = scale.iter().map(|n| pitch[(i + n) % 12]).sum::<f64>();
                let total = pitch.iter().sum::<f64>();
                if energy >= 0.86 * total && tones.iter().all(|v| *v > 0.1) {
                    keys.push(json!({"root":i,"mode":kind,"support":energy/total}));
                }
            }
        }
    }
    json!({"startMs":start,"endMs":end,"pitch":pitch,"chordCandidates":chords,"keyCandidates":keys})
}

pub fn transcribe(c: &Chunk, stop: &AtomicBool) -> Result<Draft, String> {
    with_beats(c, stop, None)
}
pub fn with_beats(c: &Chunk, stop: &AtomicBool, markers: Option<&[f64]>) -> Result<Draft, String> {
    if !c.valid() || !(4000..=768000).contains(&c.format.rate) {
        return Err("采样格式无效".into());
    }
    let mut a = music_analysis::extract(c, stop)?;
    if let Some(ms) = markers {
        if ms.iter().any(|&t| {
            !t.is_finite()
                || t < 0.
                || c.format.frame(t) < c.first
                || c.format.frame(t) >= c.first + c.len() as u64
        }) || ms
            .windows(2)
            .any(|w| c.format.frame(w[1]) <= c.format.frame(w[0]))
        {
            return Err("拍点必须在选段内依次递增".into());
        }
        a.hits = ms
            .iter()
            .map(|&ms| music_analysis::Hit { ms, energy: 0. })
            .collect();
    }
    let beat = music_analysis::pulse(&a.hits);
    let start = c.time(0);
    let end = c.time(c.len());
    let mut tempo = vec![Tempo {
        ms: start,
        micros: (beat.unwrap_or(500.) * 1000.).round() as u32,
    }];
    for w in a.hits.windows(4) {
        if let Some(ms) = music_analysis::pulse(w) {
            let t = (ms * 1000.).round() as u32;
            if t.abs_diff(tempo.last().unwrap().micros) > t / 20 {
                tempo.push(Tempo {
                    ms: w[0].ms.max(start),
                    micros: t,
                });
            }
        }
    }
    if let Some(ms) = markers {
        for pair in ms.windows(2) {
            let micros = ((pair[1] - pair[0]) * 1e3).round() as u32;
            if !(1..=0xffffff).contains(&micros) {
                return Err("拍点间隔超过 MIDI 速度范围".into());
            }
            tempo.retain(|v| v.ms < pair[0] || v.ms == start);
            if c.format.frame(pair[0]) == c.first {
                tempo[0].micros = micros;
            } else if tempo.last().unwrap().micros != micros {
                tempo.push(Tempo {
                    ms: pair[0],
                    micros,
                })
            }
        }
    }
    let mono = c.mono();
    let rate = c.format.rate as usize;
    let hop = rate / 100;
    let width = hop * 8;
    let size = (width * 2).next_power_of_two();
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(size);
    let mut buf = fft.make_input_vec();
    let mut out = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();
    let taper: Vec<f32> = (0..width)
        .map(|i| {
            (std::f32::consts::PI * i as f32 / width as f32)
                .sin()
                .powi(2)
        })
        .collect();
    let mut frames = vec![];
    let mut tune = (0., 0.);
    for pos in (0..mono.len()).step_by(hop) {
        if stop.load(Ordering::Relaxed) {
            return Err("已停止读谱".into());
        }
        let block = &mono[pos..(pos + hop).min(mono.len())];
        let power = block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32;
        let mut peaks = vec![];
        if power > 1e-8 {
            buf.fill(0.);
            for i in 0..width {
                if let Some(j) = (pos + i + hop / 2).checked_sub(width / 2) {
                    buf[i] = mono.get(j).copied().unwrap_or_default() * taper[i];
                }
            }
            fft.process_with_scratch(&mut buf, &mut out, &mut scratch)
                .map_err(|e| e.to_string())?;
            let bin = rate as f64 / size as f64;
            for k in (60. / bin).ceil() as usize..((2200. / bin) as usize).min(out.len() - 1) {
                let [x, y, z] = [k - 1, k, k + 1].map(|n| (out[n].norm() as f64).max(1e-10));
                if y <= x || y < z {
                    continue;
                }
                let d = 0.5 * (x.ln() - z.ln()) / (x.ln() - 2. * y.ln() + z.ln());
                let midi = 69. + 12. * (((k as f64 + d) * bin) / 440.).log2();
                peaks.push((midi, y));
            }
            peaks.sort_by(|l, r| r.1.total_cmp(&l.1));
            if let Some(&(_, max)) = peaks.first() {
                peaks.retain(|p| p.1 > max * 0.2);
                for (m, w) in &peaks {
                    let ang = m * std::f64::consts::TAU;
                    tune.0 += ang.cos() * w;
                    tune.1 += ang.sin() * w;
                }
            }
        }
        frames.push((c.time(pos), c.time(pos + block.len()), power, peaks));
    }
    let correction = tune.1.atan2(tune.0) / std::f64::consts::TAU;
    let mut notes: Vec<Note> = vec![];
    let mut harmony = vec![];
    let mut edges: Vec<f64> = if markers.is_some() || beat.is_some() {
        a.hits
            .iter()
            .map(|h| h.ms)
            .filter(|ms| *ms > start && *ms < end)
            .collect()
    } else {
        (1..)
            .map(|i| start + i as f64 * 500.)
            .take_while(|ms| *ms < end)
            .collect()
    };
    edges.push(end);
    let mut from = start;
    let mut idx = 0;
    let mut prev = 0.;
    for until in edges {
        let mut chroma = [0.; 12];
        while idx < frames.len() && frames[idx].0 < until {
            let (s, e, p, peaks) = &frames[idx];
            idx += 1;
            let key = |m: f64| (m - correction).round().clamp(0., 127.) as u8;
            for &(m, w) in peaks {
                chroma[key(m) as usize % 12] += w;
            }
            if let Some(&(m, w)) = peaks.first() {
                let midi = key(m);
                let dominance = w / peaks.iter().map(|v| v.1).sum::<f64>();
                if let Some(last) = notes
                    .last_mut()
                    .filter(|n| n.midi == midi && s - n.end_ms < 1. && *p < prev * 8.)
                {
                    last.end_ms = *e;
                    last.prominence = last.prominence.min(dominance);
                } else {
                    notes.push(Note {
                        start_ms: *s,
                        end_ms: *e,
                        midi,
                        original: midi,
                        prominence: dominance,
                    })
                }
            }
            prev = *p;
        }
        harmony.push(interpret(chroma, from, until));
        from = until;
    }
    notes.retain(|n| n.end_ms - n.start_ms >= 50.);
    Ok(Draft {
        origin: start,
        notes,
        tempo,
        harmony,
        tuning_cents: correction * 100.,
    })
}
pub fn compare(a: &Draft, b: &Draft) -> Value {
    let contour = |d: &Draft| {
        d.notes
            .windows(2)
            .map(|w| w[1].midi as i16 - w[0].midi as i16)
            .collect::<Vec<_>>()
    };
    let aa = contour(a);
    let bb = contour(b);
    let mut best = (0, 0, 0);
    let mut row = vec![0; bb.len() + 1];
    for (i, delta) in aa.iter().enumerate() {
        for j in (0..bb.len()).rev() {
            let gap = |v: &[Note], n: usize| v[n + 1].start_ms - v[n].start_ms;
            let ratio = gap(&a.notes, i) / gap(&b.notes, j);
            row[j + 1] = if *delta == bb[j] && (0.8..=1.25).contains(&ratio) {
                row[j] + 1
            } else {
                0
            };
            if row[j + 1] > best.0 {
                best = (row[j + 1], i + 1 - row[j + 1], j + 1 - row[j + 1]);
            }
        }
    }
    json!({"intervals":aa,"otherIntervals":bb,"match":(best.0>0).then(||json!({"count":best.0+1,"index":best.1,"otherIndex":best.2,"semitones":b.notes[best.2].midi as i16-a.notes[best.1].midi as i16}))})
}
impl Draft {
    pub fn revise(&self, edits: &[Edit]) -> Result<Self, String> {
        let mut notes = self.notes.clone();
        let mut seen = std::collections::HashSet::new();
        for e in edits {
            if e.midi > 127 || !seen.insert(e.index) {
                return Err("音高校正无效或重复".into());
            }
            notes.get_mut(e.index).ok_or("找不到这个音符")?.midi = e.midi;
        }
        Ok(Self {
            notes,
            tempo: self.tempo.clone(),
            origin: self.origin,
            harmony: self.harmony.clone(),
            tuning_cents: self.tuning_cents,
        })
    }
    pub fn smf(&self) -> Result<Vec<u8>, String> {
        use midly::{
            Format, Header, MetaMessage::*, MidiMessage::*, Smf, Timing, TrackEvent,
            TrackEventKind::*,
        };
        if self.notes.is_empty() {
            return Err("这段没有清晰音符可导出".into());
        }
        let mut events = vec![];
        for t in &self.tempo {
            events.push((t.ms, Meta(Tempo(t.micros.into()))));
        }
        for n in &self.notes {
            events.push((
                n.start_ms,
                Midi {
                    channel: 0.into(),
                    message: NoteOn {
                        key: n.midi.into(),
                        vel: 85.into(),
                    },
                },
            ));
            events.push((
                n.end_ms,
                Midi {
                    channel: 0.into(),
                    message: NoteOff {
                        key: n.midi.into(),
                        vel: 0.into(),
                    },
                },
            ));
        }
        events.push((
            self.harmony
                .last()
                .and_then(|v| v["endMs"].as_f64())
                .unwrap_or(self.notes.last().unwrap().end_ms),
            Meta(EndOfTrack),
        ));
        events.sort_by(|l, r| l.0.total_cmp(&r.0));
        let mut track = vec![];
        let mut prev = self.origin;
        let mut beat = 500000.;
        let mut tick = 0f64;
        let mut last = 0;
        for (ms, kind) in events {
            tick += (ms - prev) * 960000. / beat;
            prev = ms;
            let now = tick.round() as u64;
            if now - last >= 1 << 28 {
                return Err("MIDI 间隔超出格式范围".into());
            }
            track.push(TrackEvent {
                delta: ((now - last) as u32).into(),
                kind,
            });
            last = now;
            if let Meta(Tempo(x)) = kind {
                beat = x.as_int() as f64
            }
        }
        let mut bytes = vec![];
        Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(960.into())),
            tracks: vec![track],
        }
        .write_std(&mut bytes)
        .map_err(|e| e.to_string())?;
        Ok(bytes)
    }
}
#[cfg(test)]
mod tests;
