//! Deterministic structured multi-track MIDI composition on top of `midly`.
//!
//! Bars are 1-based. Beats use the time signature's beat unit (the
//! denominator note: a quarter note in 4/4, an eighth note in 6/8) and are
//! 1-based, so beat `1` is the start of the bar; fractional beats are allowed.
//! `durationBeats` uses the same beat unit. `bpm` is the standard MIDI tempo in
//! quarter notes per minute, independent of the time signature denominator.
//!
//! Track channels are 0-based as in MIDI (GM channel 10 is index 9). A track
//! marked `drums: true` always emits on channel 9. Controllers accept any
//! 0..=127 controller number, including CC64 (sustain), CC7 (volume),
//! CC10 (pan) and CC11 (expression).

use midly::{
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, VecDeque};

pub const DEFAULT_PPQ: u16 = 480;
const TITLE_PREFIX: &[u8] = b"@aliasagent-title:";
const MAX_DELTA: u64 = 0x0FFF_FFFF;
const MAX_TICK: f64 = u32::MAX as f64;

/// Time signature. `denominator` must be a power of two up to 32.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeSignature {
    pub numerator: u8,
    pub denominator: u8,
}

impl TimeSignature {
    pub fn parse(text: &str) -> Result<Self, String> {
        let (n, d) = text
            .trim()
            .split_once('/')
            .ok_or_else(|| format!("拍号无效：{text}"))?;
        let numerator: u8 = n
            .trim()
            .parse()
            .map_err(|_| format!("拍号无效：{text}"))?;
        let denominator: u8 = d
            .trim()
            .parse()
            .map_err(|_| format!("拍号无效：{text}"))?;
        Self::new(numerator, denominator)
    }

    pub fn new(numerator: u8, denominator: u8) -> Result<Self, String> {
        if !(1..=32).contains(&numerator) {
            return Err("拍号分子必须在 1–32".into());
        }
        if !matches!(denominator, 1 | 2 | 4 | 8 | 16 | 32) {
            return Err("拍号分母必须是 1、2、4、8、16 或 32".into());
        }
        Ok(Self {
            numerator,
            denominator,
        })
    }

    fn denominator_power(&self) -> u8 {
        self.denominator.trailing_zeros() as u8
    }

    fn ticks_per_beat(&self, ppq: u16) -> f64 {
        ppq as f64 * 4.0 / self.denominator as f64
    }

    fn ticks_per_bar(&self, ppq: u16) -> f64 {
        self.numerator as f64 * self.ticks_per_beat(ppq)
    }

    fn position(&self, ppq: u16, bar: u32, beat: f64) -> Result<u64, String> {
        if bar == 0 {
            return Err("bar 必须从 1 开始".into());
        }
        if !beat.is_finite() || beat < 1.0 || beat >= self.numerator as f64 + 1.0 {
            return Err(format!(
                "beat 必须位于小节内第 1–{} 拍",
                self.numerator
            ));
        }
        let beats = (bar as f64 - 1.0) * self.numerator as f64 + (beat - 1.0);
        let tick = (beats * self.ticks_per_beat(ppq)).round();
        if !tick.is_finite() || tick < 0.0 || tick > MAX_TICK {
            return Err("位置超出 MIDI 范围".into());
        }
        Ok(tick as u64)
    }

    fn duration_ticks(&self, ppq: u16, duration_beats: f64) -> Result<u64, String> {
        if !duration_beats.is_finite() || duration_beats <= 0.0 {
            return Err("durationBeats 必须大于 0".into());
        }
        let tick = (duration_beats * self.ticks_per_beat(ppq)).round();
        if !tick.is_finite() || tick < 1.0 {
            return Err("音符时长过短".into());
        }
        Ok(tick as u64)
    }

    /// Convert an absolute tick back to a 1-based bar and beat position.
    fn split_tick(&self, ppq: u16, tick: u64) -> (u32, f64) {
        let per_beat = self.ticks_per_beat(ppq);
        let per_bar = self.ticks_per_bar(ppq);
        let bars = (tick as f64 / per_bar).floor().max(0.0);
        let rem = tick as f64 - bars * per_bar;
        let beat = 1.0 + rem / per_beat;
        (bars as u32 + 1, beat.min(self.numerator as f64 + 0.999_999))
    }
}

/// Standard MIDI key signature: `sharps` is -7..=7 (negative = flats).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySignature {
    pub sharps: i8,
    pub minor: bool,
}

impl KeySignature {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (root, minor) = match text.strip_suffix('m') {
            Some(root) => (root, true),
            None => (text, false),
        };
        let sharps = if minor {
            match root {
                "A" => 0,
                "E" => 1,
                "B" => 2,
                "F#" => 3,
                "C#" => 4,
                "G#" => 5,
                "D#" => 6,
                "A#" => 7,
                "D" => -1,
                "G" => -2,
                "C" => -3,
                "F" => -4,
                "Bb" => -5,
                "Eb" => -6,
                "Ab" => -7,
                _ => return Err(format!("无效调号：{text}")),
            }
        } else {
            match root {
                "C" => 0,
                "G" => 1,
                "D" => 2,
                "A" => 3,
                "E" => 4,
                "B" => 5,
                "F#" => 6,
                "C#" => 7,
                "F" => -1,
                "Bb" => -2,
                "Eb" => -3,
                "Ab" => -4,
                "Db" => -5,
                "Gb" => -6,
                "Cb" => -7,
                _ => return Err(format!("无效调号：{text}")),
            }
        };
        Ok(Self { sharps, minor })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TempoChange {
    pub bar: u32,
    pub beat: f64,
    pub bpm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EventSpec {
    Notes {
        bar: u32,
        beat: f64,
        duration_beats: f64,
        pitches: Vec<u8>,
        velocity: u8,
    },
    Control {
        bar: u32,
        beat: f64,
        cc: u8,
        value: u8,
    },
}

impl EventSpec {
    pub fn bar(&self) -> u32 {
        match self {
            Self::Notes { bar, .. } | Self::Control { bar, .. } => *bar,
        }
    }

    pub fn beat(&self) -> f64 {
        match self {
            Self::Notes { beat, .. } | Self::Control { beat, .. } => *beat,
        }
    }

    fn validate_position(&self, time_signature: &TimeSignature) -> Result<(), String> {
        let beat = self.beat();
        if !beat.is_finite() || beat < 1.0 || beat >= time_signature.numerator as f64 + 1.0 {
            return Err(format!(
                "beat 必须位于小节内第 1–{} 拍",
                time_signature.numerator
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackSpec {
    pub name: String,
    pub channel: Option<u8>,
    pub drums: bool,
    pub program: Option<u8>,
    pub events: Vec<EventSpec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidiScoreSpec {
    pub title: Option<String>,
    pub bpm: f64,
    pub tempo_changes: Vec<TempoChange>,
    pub time_signature: TimeSignature,
    pub key_signature: Option<KeySignature>,
    pub ppq: u16,
    pub tracks: Vec<TrackSpec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatchTrack {
    pub name: String,
    pub from_bar: u32,
    pub to_bar: u32,
    pub events: Vec<EventSpec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComposeOutput {
    pub midi: Vec<u8>,
    pub track_count: u32,
    pub bar_count: u32,
    pub note_count: u32,
    pub duration_ms: f64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidiNote {
    pub start_tick: u64,
    pub end_tick: u64,
    pub pitch: u8,
    pub velocity: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidiControl {
    pub tick: u64,
    pub cc: u8,
    pub value: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidiTrack {
    pub name: String,
    pub channel: u8,
    pub drums: bool,
    pub program: Option<u8>,
    pub notes: Vec<MidiNote>,
    pub controls: Vec<MidiControl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidiDocument {
    pub format: u8,
    pub ppq: u16,
    pub title: Option<String>,
    pub bpm: f64,
    pub tempo_changes: Vec<TempoChange>,
    pub time_signature: TimeSignature,
    pub key_signature: Option<KeySignature>,
    pub tracks: Vec<MidiTrack>,
    pub warnings: Vec<String>,
}

/// Convert a scientific pitch name (`C4`, `F#3`, `Bb4`, ...) to MIDI 0..=127.
pub fn note_name_to_midi(name: &str) -> Result<u8, String> {
    let text = name.trim();
    let mut chars = text.chars();
    let letter = chars.next().ok_or_else(|| "音名为空".to_string())?;
    let base: i32 = match letter.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return Err(format!("无效音名：{name}")),
    };
    let mut semitone = base;
    let rest = chars.as_str();
    let rest = match rest.chars().next() {
        Some('#') => {
            semitone += 1;
            &rest[1..]
        }
        Some('b') => {
            semitone -= 1;
            &rest[1..]
        }
        _ => rest,
    };
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(format!("无效音名：{name}"));
    }
    let octave: i32 = rest.parse().map_err(|_| format!("无效音名：{name}"))?;
    let midi = (octave + 1) * 12 + semitone;
    if !(0..=127).contains(&midi) {
        return Err(format!("音高超出 MIDI 范围：{name}"));
    }
    Ok(midi as u8)
}

fn map<'a>(value: &'a Value, what: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{what} 必须是对象"))
}

fn as_number(value: &Value, what: &str) -> Result<f64, String> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{what} 必须是有限数字"))
}

fn as_integer(value: &Value, what: &str) -> Result<i64, String> {
    if let Some(v) = value.as_i64() {
        return Ok(v);
    }
    if let Some(v) = value.as_f64()
        && v.is_finite()
        && v.fract() == 0.0
        && v >= i64::MIN as f64
        && v <= i64::MAX as f64
    {
        return Ok(v as i64);
    }
    Err(format!("{what} 必须是整数"))
}

fn present<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|value| !value.is_null())
}

fn parse_pitch(value: &Value) -> Result<u8, String> {
    match value {
        Value::Number(_) => {
            let n = as_integer(value, "pitch")?;
            if !(0..=127).contains(&n) {
                return Err("pitch 必须在 0–127".into());
            }
            Ok(n as u8)
        }
        Value::String(s) => note_name_to_midi(s),
        _ => Err("pitch 必须是 0–127 整数或音名（如 C4、F#3）".into()),
    }
}

fn parse_u7(value: &Value, what: &str, allow_zero: bool) -> Result<u8, String> {
    let n = as_integer(value, what)?;
    let low = if allow_zero { 0 } else { 1 };
    if !(low..=127).contains(&n) {
        return Err(format!("{what} 必须在 {low}–127"));
    }
    Ok(n as u8)
}

fn parse_event(value: &Value) -> Result<EventSpec, String> {
    let object = map(value, "event")?;
    let bar = as_integer(
        present(object, "bar").ok_or_else(|| "事件缺少 bar".to_string())?,
        "bar",
    )?;
    if !(1..=u32::MAX as i64).contains(&bar) {
        return Err("bar 必须是从 1 开始的整数".into());
    }
    let bar = bar as u32;
    let beat = match present(object, "beat") {
        Some(v) => as_number(v, "beat")?,
        None => 1.0,
    };
    if !beat.is_finite() || beat < 1.0 {
        return Err("beat 必须 >= 1".into());
    }
    if let Some(cc_value) = present(object, "cc") {
        if present(object, "pitch").is_some()
            || present(object, "notes").is_some()
            || present(object, "durationBeats").is_some()
            || present(object, "velocity").is_some()
        {
            return Err("控制器事件不能包含音高、时长或力度".into());
        }
        let cc = parse_u7(cc_value, "cc", true)?;
        let value = parse_u7(
            present(object, "value").ok_or_else(|| "控制器事件缺少 value".to_string())?,
            "value",
            true,
        )?;
        return Ok(EventSpec::Control {
            bar,
            beat,
            cc,
            value,
        });
    }
    if present(object, "value").is_some() {
        return Err("音符事件不能包含 value".into());
    }
    let duration_beats = as_number(
        present(object, "durationBeats").ok_or_else(|| "音符事件缺少 durationBeats".to_string())?,
        "durationBeats",
    )?;
    if duration_beats <= 0.0 {
        return Err("durationBeats 必须大于 0".into());
    }
    let velocity = match present(object, "velocity") {
        Some(v) => parse_u7(v, "velocity", false)?,
        None => 90,
    };
    let pitches = if let Some(pitch) = present(object, "pitch") {
        if present(object, "notes").is_some() {
            return Err("pitch 与 notes 只能提供一个".into());
        }
        vec![parse_pitch(pitch)?]
    } else if let Some(notes) = present(object, "notes") {
        let items = notes
            .as_array()
            .ok_or_else(|| "notes 必须是音高数组".to_string())?;
        if items.is_empty() {
            return Err("和弦 notes 不能为空".into());
        }
        let mut pitches = Vec::with_capacity(items.len());
        for item in items {
            pitches.push(parse_pitch(item)?);
        }
        pitches.sort_unstable();
        if pitches.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("和弦包含重复音高".into());
        }
        pitches
    } else {
        return Err("音符事件缺少 pitch 或 notes".into());
    };
    Ok(EventSpec::Notes {
        bar,
        beat,
        duration_beats,
        pitches,
        velocity,
    })
}

fn parse_track_list(value: &Value) -> Result<Vec<TrackSpec>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "tracks 必须是数组".to_string())?;
    if items.is_empty() {
        return Err("tracks 不能为空".into());
    }
    let mut names = std::collections::BTreeSet::new();
    let mut tracks = Vec::with_capacity(items.len());
    for item in items {
        let object = map(item, "track")?;
        let name = present(object, "name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "轨道缺少 name".to_string())?
            .to_string();
        if name.chars().count() > 200 {
            return Err("轨道名过长".into());
        }
        if !names.insert(name.clone()) {
            return Err(format!("轨道名重复：{name}"));
        }
        let channel = match present(object, "channel") {
            Some(v) => {
                let n = as_integer(v, "channel")?;
                if !(0..=15).contains(&n) {
                    return Err(format!("轨道 {name} 的 channel 必须在 0–15"));
                }
                Some(n as u8)
            }
            None => None,
        };
        let drums = match present(object, "drums") {
            Some(v) => v
                .as_bool()
                .ok_or_else(|| format!("轨道 {name} 的 drums 必须是布尔值"))?,
            None => false,
        };
        let program = match present(object, "program") {
            Some(v) => {
                let n = as_integer(v, "program")?;
                if !(0..=127).contains(&n) {
                    return Err(format!("轨道 {name} 的 program 必须在 0–127"));
                }
                Some(n as u8)
            }
            None => None,
        };
        let events = present(object, "events")
            .ok_or_else(|| format!("轨道 {name} 缺少 events"))?
            .as_array()
            .ok_or_else(|| format!("轨道 {name} 的 events 必须是数组"))?;
        if events.is_empty() {
            return Err(format!("轨道 {name} 没有事件"));
        }
        let mut parsed = Vec::with_capacity(events.len());
        for event in events {
            parsed.push(parse_event(event)?);
        }
        tracks.push(TrackSpec {
            name,
            channel,
            drums,
            program,
            events: parsed,
        });
    }
    Ok(tracks)
}

fn parse_tempo_changes(value: Option<&Value>) -> Result<Vec<TempoChange>, String> {
    let Some(value) = value else {
        return Ok(vec![]);
    };
    let items = value
        .as_array()
        .ok_or_else(|| "tempoChanges 必须是数组".to_string())?;
    let mut changes = Vec::with_capacity(items.len());
    for item in items {
        let object = map(item, "tempoChanges 项")?;
        let bar = as_integer(
            present(object, "bar").ok_or_else(|| "tempoChanges 缺少 bar".to_string())?,
            "bar",
        )?;
        if !(1..=u32::MAX as i64).contains(&bar) {
            return Err("tempoChanges 的 bar 必须是从 1 开始的整数".into());
        }
        let beat = match present(object, "beat") {
            Some(v) => as_number(v, "beat")?,
            None => 1.0,
        };
        let bpm = as_number(
            present(object, "bpm").ok_or_else(|| "tempoChanges 缺少 bpm".to_string())?,
            "bpm",
        )?;
        bpm_micros(bpm)?;
        changes.push(TempoChange {
            bar: bar as u32,
            beat,
            bpm,
        });
    }
    Ok(changes)
}

/// Parse a full `MidiScoreSpec` JSON object.
pub fn parse_spec(value: &Value) -> Result<MidiScoreSpec, String> {
    let object = map(value, "乐谱")?;
    let title = match present(object, "title") {
        Some(v) => {
            let text = v
                .as_str()
                .ok_or_else(|| "title 必须是字符串".to_string())?
                .trim();
            if text.is_empty() {
                None
            } else {
                if text.chars().count() > 200 {
                    return Err("title 过长".into());
                }
                Some(text.to_string())
            }
        }
        None => None,
    };
    let bpm = as_number(
        present(object, "bpm").ok_or_else(|| "缺少 bpm".to_string())?,
        "bpm",
    )?;
    bpm_micros(bpm)?;
    let time_signature = match present(object, "timeSignature") {
        Some(v) => {
            let text = v
                .as_str()
                .ok_or_else(|| "timeSignature 必须是字符串（如 4/4）".to_string())?;
            TimeSignature::parse(text)?
        }
        None => TimeSignature {
            numerator: 4,
            denominator: 4,
        },
    };
    let key_signature = match present(object, "keySignature") {
        Some(v) => Some(KeySignature::parse(
            v.as_str()
                .ok_or_else(|| "keySignature 必须是字符串".to_string())?,
        )?),
        None => None,
    };
    let ppq = match present(object, "ppq") {
        Some(v) => {
            let n = as_integer(v, "ppq")?;
            if !(1..=0x7FFF).contains(&n) {
                return Err("ppq 必须在 1–32767".into());
            }
            n as u16
        }
        None => DEFAULT_PPQ,
    };
    let tempo_changes = parse_tempo_changes(present(object, "tempoChanges"))?;
    let tracks = parse_track_list(
        present(object, "tracks").ok_or_else(|| "缺少 tracks".to_string())?,
    )?;
    validate_positions(&time_signature, ppq, &tracks, &tempo_changes)?;
    Ok(MidiScoreSpec {
        title,
        bpm,
        tempo_changes,
        time_signature,
        key_signature,
        ppq,
        tracks,
    })
}

/// Parse `patchTracks` for local bar-range revision.
pub fn parse_patch_tracks(value: &Value) -> Result<Vec<PatchTrack>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "patchTracks 必须是数组".to_string())?;
    if items.is_empty() {
        return Err("patchTracks 不能为空".into());
    }
    let mut patches = Vec::with_capacity(items.len());
    for item in items {
        let object = map(item, "patchTrack")?;
        let name = present(object, "name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "patchTrack 缺少 name".to_string())?
            .to_string();
        let from_bar = as_integer(
            present(object, "fromBar").ok_or_else(|| "patchTrack 缺少 fromBar".to_string())?,
            "fromBar",
        )?;
        let to_bar = as_integer(
            present(object, "toBar").ok_or_else(|| "patchTrack 缺少 toBar".to_string())?,
            "toBar",
        )?;
        if from_bar < 1 || to_bar < 1 || to_bar < from_bar {
            return Err(format!("patchTrack {name} 的小节区间无效"));
        }
        if to_bar > u32::MAX as i64 {
            return Err(format!("patchTrack {name} 的小节区间无效"));
        }
        let events = present(object, "events")
            .ok_or_else(|| format!("patchTrack {name} 缺少 events"))?
            .as_array()
            .ok_or_else(|| format!("patchTrack {name} 的 events 必须是数组"))?;
        let mut parsed = Vec::with_capacity(events.len());
        for event in events {
            let event = parse_event(event)?;
            if event.bar() < from_bar as u32 || event.bar() > to_bar as u32 {
                return Err(format!(
                    "patchTrack {name} 的事件小节 {} 超出 [{from_bar}, {to_bar}]",
                    event.bar()
                ));
            }
            parsed.push(event);
        }
        patches.push(PatchTrack {
            name,
            from_bar: from_bar as u32,
            to_bar: to_bar as u32,
            events: parsed,
        });
    }
    Ok(patches)
}

fn bpm_micros(bpm: f64) -> Result<u32, String> {
    if !bpm.is_finite() || !(20.0..=300.0).contains(&bpm) {
        return Err("bpm 必须在 20–300".into());
    }
    let micros = (60_000_000.0 / bpm).round();
    if !(1.0..=16_777_215.0).contains(&micros) {
        return Err("bpm 超出 MIDI 速度范围".into());
    }
    Ok(micros as u32)
}

fn validate_positions(
    time_signature: &TimeSignature,
    ppq: u16,
    tracks: &[TrackSpec],
    tempo_changes: &[TempoChange],
) -> Result<(), String> {
    for track in tracks {
        for event in &track.events {
            event.validate_position(time_signature)?;
            time_signature.position(ppq, event.bar(), event.beat())?;
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for change in tempo_changes {
        let tick = time_signature.position(ppq, change.bar, change.beat)?;
        if !seen.insert(tick) {
            return Err("tempoChanges 存在重复时间点".into());
        }
    }
    Ok(())
}

fn validate_score(spec: &MidiScoreSpec) -> Result<(), String> {
    bpm_micros(spec.bpm)?;
    if !(1..=0x7FFF).contains(&spec.ppq) {
        return Err("ppq 必须在 1–32767".into());
    }
    TimeSignature::new(spec.time_signature.numerator, spec.time_signature.denominator)?;
    if spec.title.as_ref().is_some_and(|t| t.chars().count() > 200) {
        return Err("title 过长".into());
    }
    if spec.tracks.is_empty() {
        return Err("tracks 不能为空".into());
    }
    let mut names = std::collections::BTreeSet::new();
    for track in &spec.tracks {
        let name = track.name.trim();
        if name.is_empty() {
            return Err("轨道缺少 name".into());
        }
        if name.chars().count() > 200 {
            return Err("轨道名过长".into());
        }
        if !names.insert(name.to_string()) {
            return Err(format!("轨道名重复：{name}"));
        }
        if track.channel.is_some_and(|c| c > 15) {
            return Err(format!("轨道 {name} 的 channel 必须在 0–15"));
        }
        if track.program.is_some_and(|p| p > 127) {
            return Err(format!("轨道 {name} 的 program 必须在 0–127"));
        }
        if track.events.is_empty() {
            return Err(format!("轨道 {name} 没有事件"));
        }
        for event in &track.events {
            event.validate_position(&spec.time_signature)?;
            match event {
                EventSpec::Notes {
                    duration_beats,
                    pitches,
                    velocity,
                    ..
                } => {
                    spec.time_signature
                        .duration_ticks(spec.ppq, *duration_beats)?;
                    if pitches.is_empty() {
                        return Err("和弦 notes 不能为空".into());
                    }
                    if pitches.iter().any(|p| *p > 127) {
                        return Err("pitch 必须在 0–127".into());
                    }
                    if pitches.windows(2).any(|pair| pair[0] >= pair[1]) {
                        return Err("和弦音高必须递增且不重复".into());
                    }
                    if !(1..=127).contains(velocity) {
                        return Err("velocity 必须在 1–127".into());
                    }
                }
                EventSpec::Control { cc, value, .. } => {
                    if *cc > 127 || *value > 127 {
                        return Err("cc 与 value 必须在 0–127".into());
                    }
                }
            }
        }
    }
    validate_positions(
        &spec.time_signature,
        spec.ppq,
        &spec.tracks,
        &spec.tempo_changes,
    )
}

fn duration_ms(ppq: u16, max_tick: u64, tempos: &BTreeMap<u64, u32>) -> f64 {
    let mut total = 0.0;
    let mut last_tick = 0u64;
    let mut micros = 500_000u32;
    for (&tick, &value) in tempos {
        if tick > max_tick {
            break;
        }
        if tick > last_tick {
            total += (tick - last_tick) as f64 / ppq as f64 * micros as f64 / 1000.0;
            last_tick = tick;
        }
        micros = value;
    }
    if max_tick > last_tick {
        total += (max_tick - last_tick) as f64 / ppq as f64 * micros as f64 / 1000.0;
    }
    (total * 1000.0).round() / 1000.0
}

/// Compile a validated score to standard Format 1 SMF bytes and statistics.
pub fn compile(spec: &MidiScoreSpec) -> Result<ComposeOutput, String> {
    validate_score(spec)?;
    let ppq = spec.ppq;
    let ts = spec.time_signature;
    let mut warnings = Vec::new();
    let mut tempos = BTreeMap::new();
    tempos.insert(0u64, bpm_micros(spec.bpm)?);
    for change in &spec.tempo_changes {
        let tick = ts.position(ppq, change.bar, change.beat)?;
        let micros = bpm_micros(change.bpm)?;
        if tick == 0 {
            if (change.bpm - spec.bpm).abs() > 1e-9 {
                warnings.push("tempoChanges 覆盖了初始 bpm".into());
            }
            tempos.insert(0u64, micros);
            continue;
        }
        if tempos.insert(tick, micros).is_some() {
            return Err("tempoChanges 存在重复时间点".into());
        }
    }

    let names: Vec<Vec<u8>> = spec
        .tracks
        .iter()
        .map(|track| track.name.trim().as_bytes().to_vec())
        .collect();
    let title_meta: Option<Vec<u8>> = spec.title.as_ref().filter(|t| !t.is_empty()).map(|text| {
        let mut bytes = TITLE_PREFIX.to_vec();
        bytes.extend_from_slice(text.as_bytes());
        bytes
    });

    let mut note_count: u64 = 0;
    let mut max_tick = 0u64;
    let mut pending_tracks: Vec<Vec<(u64, u8, u64, TrackEventKind<'_>)>> = Vec::new();
    for (index, track) in spec.tracks.iter().enumerate() {
        let channel = if track.drums {
            if track.channel.is_some_and(|c| c != 9) {
                warnings.push(format!("轨道 {} 为鼓轨，已固定使用通道 10", track.name));
            }
            9u8
        } else {
            let channel = track.channel.unwrap_or(0);
            if channel == 9 && !track.drums {
                warnings.push(format!(
                    "轨道 {} 使用通道 10（GM 打击乐通道）",
                    track.name
                ));
            }
            channel
        };
        let mut events: Vec<(u64, u8, u64, TrackEventKind<'_>)> = Vec::new();
        let mut seq = 0u64;
        macro_rules! push {
            ($tick:expr, $order:expr, $kind:expr) => {{
                seq += 1;
                events.push(($tick, $order, seq, $kind));
            }};
        }
        if index == 0 {
            push!(0, 0, TrackEventKind::Meta(MetaMessage::TrackName(&names[0])));
            if let Some(title) = &title_meta {
                push!(0, 0, TrackEventKind::Meta(MetaMessage::Text(title)));
            }
            push!(
                0,
                0,
                TrackEventKind::Meta(MetaMessage::TimeSignature(
                    ts.numerator,
                    ts.denominator_power(),
                    24,
                    8,
                ))
            );
            if let Some(key) = spec.key_signature {
                push!(
                    0,
                    0,
                    TrackEventKind::Meta(MetaMessage::KeySignature(key.sharps, key.minor))
                );
            }
            for (&tick, &micros) in &tempos {
                push!(
                    tick,
                    0,
                    TrackEventKind::Meta(MetaMessage::Tempo(micros.into()))
                );
            }
        } else {
            push!(0, 0, TrackEventKind::Meta(MetaMessage::TrackName(&names[index])));
        }
        if let Some(program) = track.program {
            push!(
                0,
                1,
                TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::ProgramChange {
                        program: program.into(),
                    },
                }
            );
        }
        let mut local_max = 0u64;
        for event in &track.events {
            let start = ts.position(ppq, event.bar(), event.beat())?;
            match event {
                EventSpec::Notes {
                    duration_beats,
                    pitches,
                    velocity,
                    ..
                } => {
                    let length = ts.duration_ticks(ppq, *duration_beats)?;
                    let end = start
                        .checked_add(length)
                        .filter(|tick| *tick <= MAX_TICK as u64)
                        .ok_or_else(|| "位置超出 MIDI 范围".to_string())?;
                    note_count = note_count
                        .checked_add(pitches.len() as u64)
                        .ok_or_else(|| "音符数量超出范围".to_string())?;
                    for &pitch in pitches {
                        push!(
                            end,
                            2,
                            TrackEventKind::Midi {
                                channel: channel.into(),
                                message: MidiMessage::NoteOff {
                                    key: pitch.into(),
                                    vel: 0.into(),
                                },
                            }
                        );
                        push!(
                            start,
                            4,
                            TrackEventKind::Midi {
                                channel: channel.into(),
                                message: MidiMessage::NoteOn {
                                    key: pitch.into(),
                                    vel: (*velocity).into(),
                                },
                            }
                        );
                    }
                    local_max = local_max.max(end);
                    max_tick = max_tick.max(end);
                }
                EventSpec::Control { cc, value, .. } => {
                    push!(
                        start,
                        3,
                        TrackEventKind::Midi {
                            channel: channel.into(),
                            message: MidiMessage::Controller {
                                controller: (*cc).into(),
                                value: (*value).into(),
                            },
                        }
                    );
                    local_max = local_max.max(start);
                    max_tick = max_tick.max(start);
                }
            }
        }
        if index == 0 && !tempos.is_empty() {
            local_max = local_max.max(*tempos.keys().next_back().unwrap_or(&0));
        }
        events.push((
            local_max,
            9,
            u64::MAX,
            TrackEventKind::Meta(MetaMessage::EndOfTrack),
        ));
        events.sort_by_key(|(tick, order, seq, _)| (*tick, *order, *seq));
        pending_tracks.push(events);
    }

    let mut tracks = Vec::with_capacity(pending_tracks.len());
    for events in pending_tracks {
        let mut out = Vec::with_capacity(events.len());
        let mut last = 0u64;
        for (tick, _, _, kind) in events {
            let delta = tick.saturating_sub(last);
            if delta > MAX_DELTA {
                return Err("MIDI 事件间隔超出格式范围".into());
            }
            out.push(TrackEvent {
                delta: (delta as u32).into(),
                kind,
            });
            last = tick;
        }
        tracks.push(out);
    }
    let mut bytes = Vec::new();
    Smf {
        header: Header::new(Format::Parallel, Timing::Metrical(ppq.into())),
        tracks,
    }
    .write_std(&mut bytes)
    .map_err(|e| format!("MIDI 写入失败：{e}"))?;

    let bars = ts.ticks_per_bar(ppq);
    let bar_count = if max_tick == 0 {
        1
    } else {
        (max_tick as f64 / bars).ceil().max(1.0) as u32
    };
    let note_count = u32::try_from(note_count).map_err(|_| "音符数量超出范围".to_string())?;
    Ok(ComposeOutput {
        midi: bytes,
        track_count: spec.tracks.len() as u32,
        bar_count,
        note_count,
        duration_ms: duration_ms(ppq, max_tick, &tempos),
        warnings,
    })
}

/// Parse standard Format 0/1 SMF bytes into a document with absolute ticks.
pub fn parse_midi(bytes: &[u8]) -> Result<MidiDocument, String> {
    let smf = Smf::parse(bytes).map_err(|e| format!("MIDI 解析失败：{e}"))?;
    let format = match smf.header.format {
        Format::SingleTrack => 0u8,
        Format::Parallel => 1u8,
        Format::Sequential => return Err("不支持 Format 2 MIDI".into()),
    };
    let ppq = match smf.header.timing {
        Timing::Metrical(t) => {
            let value = t.as_int();
            if value == 0 {
                return Err("MIDI PPQ 无效".into());
            }
            value
        }
        Timing::Timecode(_, _) => return Err("不支持 SMPTE 时间格式 MIDI".into()),
    };
    let mut warnings = Vec::new();
    let mut title: Option<String> = None;
    let mut tempos: Vec<(u64, u32)> = Vec::new();
    let mut meters: Vec<(u64, TimeSignature)> = Vec::new();
    let mut keys: Vec<(u64, KeySignature)> = Vec::new();
    let mut tracks: Vec<MidiTrack> = Vec::new();

    for (track_index, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut track_name: Option<String> = None;
        let mut open: BTreeMap<(u8, u8), VecDeque<(u64, u8)>> = BTreeMap::new();
        let mut notes: BTreeMap<u8, Vec<MidiNote>> = BTreeMap::new();
        let mut controls: BTreeMap<u8, Vec<MidiControl>> = BTreeMap::new();
        let mut programs: BTreeMap<u8, Vec<(u64, u8)>> = BTreeMap::new();
        for event in track {
            tick += event.delta.as_int() as u64;
            match event.kind {
                TrackEventKind::Meta(message) => match message {
                    MetaMessage::TrackName(raw) => {
                        if track_name.is_none() {
                            let name = String::from_utf8_lossy(raw).trim().to_string();
                            if !name.is_empty() {
                                track_name = Some(name);
                            }
                        }
                    }
                    MetaMessage::Text(raw) => {
                        if title.is_none()
                            && let Some(rest) = raw.strip_prefix(TITLE_PREFIX)
                        {
                            let text = String::from_utf8_lossy(rest).trim().to_string();
                            if !text.is_empty() {
                                title = Some(text);
                            }
                        }
                    }
                    MetaMessage::Tempo(raw) => {
                        let micros = raw.as_int();
                        if micros == 0 {
                            return Err("MIDI 速度无效".into());
                        }
                        tempos.push((tick, micros));
                    }
                    MetaMessage::TimeSignature(numerator, denominator_pow, _, _) => {
                        if numerator == 0 || denominator_pow > 5 {
                            return Err("MIDI 拍号无效".into());
                        }
                        meters.push((
                            tick,
                            TimeSignature {
                                numerator,
                                denominator: 1u8 << denominator_pow,
                            },
                        ));
                    }
                    MetaMessage::KeySignature(sharps, minor) => {
                        if !(-7..=7).contains(&sharps) {
                            return Err("MIDI 调号无效".into());
                        }
                        keys.push((
                            tick,
                            KeySignature {
                                sharps,
                                minor,
                            },
                        ));
                    }
                    _ => {}
                },
                TrackEventKind::Midi { channel, message } => {
                    let ch = channel.as_int();
                    match message {
                        MidiMessage::NoteOn { key, vel } => {
                            let k = key.as_int();
                            let v = vel.as_int();
                            if v == 0 {
                                close_note(
                                    &mut open,
                                    &mut notes,
                                    &mut warnings,
                                    ch,
                                    k,
                                    tick,
                                );
                            } else {
                                open.entry((ch, k)).or_default().push_back((tick, v));
                            }
                        }
                        MidiMessage::NoteOff { key, .. } => {
                            close_note(
                                &mut open,
                                &mut notes,
                                &mut warnings,
                                ch,
                                key.as_int(),
                                tick,
                            );
                        }
                        MidiMessage::Controller { controller, value } => {
                            controls.entry(ch).or_default().push(MidiControl {
                                tick,
                                cc: controller.as_int(),
                                value: value.as_int(),
                            });
                        }
                        MidiMessage::ProgramChange { program } => {
                            programs
                                .entry(ch)
                                .or_default()
                                .push((tick, program.as_int()));
                        }
                        _ => {}
                    }
                }
                TrackEventKind::SysEx(_) | TrackEventKind::Escape(_) => {}
            }
        }
        if let Some(((ch, key), _)) = open.iter().find(|(_, queue)| !queue.is_empty()) {
            return Err(format!(
                "MIDI 第 {} 轨存在未结束的音符（通道 {}，音高 {}）",
                track_index + 1,
                ch + 1,
                key
            ));
        }
        let mut channels: std::collections::BTreeSet<u8> = std::collections::BTreeSet::new();
        channels.extend(notes.keys().copied());
        channels.extend(controls.keys().copied());
        if channels.is_empty() {
            continue;
        }
        let multi_channel = channels.len() > 1;
        let base_name = track_name.unwrap_or_else(|| format!("Track {}", track_index + 1));
        for channel in channels {
            let name = if multi_channel {
                format!("{base_name} Ch {}", channel + 1)
            } else {
                base_name.clone()
            };
            let mut channel_notes = notes.remove(&channel).unwrap_or_default();
            channel_notes.sort_by_key(|n| (n.start_tick, n.pitch, n.end_tick));
            let mut channel_controls = controls.remove(&channel).unwrap_or_default();
            channel_controls.sort_by_key(|c| (c.tick, c.cc, c.value));
            let changes = programs.remove(&channel).unwrap_or_default();
            let program = changes.iter().min_by_key(|(tick, _)| *tick).map(|(_, p)| *p);
            let distinct: std::collections::BTreeSet<u8> =
                changes.iter().map(|(_, p)| *p).collect();
            if distinct.len() > 1 {
                warnings.push(format!("轨道 {name} 存在中途换音色，仅保留首个音色"));
            }
            tracks.push(MidiTrack {
                name,
                channel,
                drums: channel == 9,
                program,
                notes: channel_notes,
                controls: channel_controls,
            });
        }
    }
    if tracks.is_empty() {
        return Err("MIDI 没有可解析的音符或控制器事件".into());
    }
    let time_signature = meters
        .iter()
        .min_by_key(|(tick, _)| *tick)
        .map(|(_, ts)| *ts)
        .unwrap_or(TimeSignature {
            numerator: 4,
            denominator: 4,
        });
    let key_signature = keys.iter().min_by_key(|(tick, _)| *tick).map(|(_, k)| *k);
    let mut tempo_map: BTreeMap<u64, u32> = BTreeMap::new();
    for (tick, micros) in tempos {
        tempo_map.insert(tick, micros);
    }
    let initial_micros = *tempo_map.get(&0).unwrap_or(&500_000);
    let bpm = 60_000_000.0 / initial_micros as f64;
    let mut tempo_changes = Vec::new();
    for (&tick, &micros) in &tempo_map {
        if tick == 0 {
            continue;
        }
        let (bar, beat) = time_signature.split_tick(ppq, tick);
        tempo_changes.push(TempoChange {
            bar,
            beat,
            bpm: 60_000_000.0 / micros as f64,
        });
    }
    Ok(MidiDocument {
        format,
        ppq,
        title,
        bpm,
        tempo_changes,
        time_signature,
        key_signature,
        tracks,
        warnings,
    })
}

fn close_note(
    open: &mut BTreeMap<(u8, u8), VecDeque<(u64, u8)>>,
    notes: &mut BTreeMap<u8, Vec<MidiNote>>,
    warnings: &mut Vec<String>,
    channel: u8,
    key: u8,
    tick: u64,
) {
    let Some(queue) = open.get_mut(&(channel, key)) else {
        warnings.push(format!("忽略未配对的 NoteOff（通道 {}，音高 {}）", channel + 1, key));
        return;
    };
    let Some((start, velocity)) = queue.pop_front() else {
        warnings.push(format!("忽略未配对的 NoteOff（通道 {}，音高 {}）", channel + 1, key));
        return;
    };
    if tick <= start {
        return;
    }
    notes.entry(channel).or_default().push(MidiNote {
        start_tick: start,
        end_tick: tick,
        pitch: key,
        velocity,
    });
}

fn events_from_document(doc: &MidiDocument) -> Vec<TrackSpec> {
    let ts = doc.time_signature;
    let ppq = doc.ppq;
    doc.tracks
        .iter()
        .map(|track| {
            let mut events = Vec::new();
            let mut groups: BTreeMap<(u64, u64, u8), Vec<u8>> = BTreeMap::new();
            for note in &track.notes {
                groups
                    .entry((note.start_tick, note.end_tick, note.velocity))
                    .or_default()
                    .push(note.pitch);
            }
            for ((start, end, velocity), mut pitches) in groups {
                pitches.sort_unstable();
                pitches.dedup();
                let (bar, beat) = ts.split_tick(ppq, start);
                let duration_beats =
                    (end.saturating_sub(start)) as f64 / ts.ticks_per_beat(ppq);
                events.push(EventSpec::Notes {
                    bar,
                    beat,
                    duration_beats,
                    pitches,
                    velocity,
                });
            }
            for control in &track.controls {
                let (bar, beat) = ts.split_tick(ppq, control.tick);
                events.push(EventSpec::Control {
                    bar,
                    beat,
                    cc: control.cc,
                    value: control.value,
                });
            }
            TrackSpec {
                name: track.name.clone(),
                channel: Some(track.channel),
                drums: track.drums,
                program: track.program,
                events,
            }
        })
        .collect()
}

/// Revise a standard Format 0/1 SMF by replacing events of named tracks inside
/// inclusive 1-based bar ranges. Unmodified tracks and bars are preserved.
pub fn revise(
    base: &[u8],
    patches: &[PatchTrack],
    title_override: Option<&str>,
) -> Result<ComposeOutput, String> {
    let doc = parse_midi(base)?;
    let mut seen = std::collections::BTreeSet::new();
    for track in &doc.tracks {
        if !seen.insert(track.name.clone()) {
            return Err(format!("基础 MIDI 轨道名重复：{}", track.name));
        }
    }
    let ts = doc.time_signature;
    let ppq = doc.ppq;
    let mut tracks = events_from_document(&doc);
    for patch in patches {
        for event in &patch.events {
            event.validate_position(&ts)?;
            if event.bar() < patch.from_bar || event.bar() > patch.to_bar {
                return Err(format!(
                    "patchTrack {} 的事件小节 {} 超出 [{}, {}]",
                    patch.name,
                    event.bar(),
                    patch.from_bar,
                    patch.to_bar
                ));
            }
        }
        let track = tracks
            .iter_mut()
            .find(|track| track.name == patch.name)
            .ok_or_else(|| format!("找不到要修订的轨道：{}", patch.name))?;
        track.events.retain(|event| {
            event.bar() < patch.from_bar || event.bar() > patch.to_bar
        });
        track.events.extend(patch.events.iter().cloned());
        if track.events.is_empty() {
            return Err(format!("轨道 {} 修订后没有事件", patch.name));
        }
    }
    let title = match title_override {
        Some(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        _ => doc.title.clone(),
    };
    let spec = MidiScoreSpec {
        title,
        bpm: doc.bpm,
        tempo_changes: doc.tempo_changes.clone(),
        time_signature: ts,
        key_signature: doc.key_signature,
        ppq,
        tracks,
    };
    let mut output = compile(&spec)?;
    let mut warnings = doc.warnings.clone();
    warnings.extend(output.warnings);
    output.warnings = warnings;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "title": "小样",
            "bpm": 120,
            "timeSignature": "4/4",
            "keySignature": "C",
            "ppq": 480,
            "tracks": [
                {"name": "旋律", "channel": 0, "program": 0, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C4", "velocity": 96},
                    {"bar": 1, "beat": 2, "durationBeats": 1, "pitch": "E4"},
                    {"bar": 1, "beat": 3, "durationBeats": 2, "pitch": 67, "velocity": 80},
                    {"bar": 1, "beat": 1, "cc": 64, "value": 127},
                    {"bar": 1, "beat": 4, "cc": 64, "value": 0}
                ]},
                {"name": "和弦", "channel": 1, "program": 48, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 4, "notes": ["C4", "E4", "G4"], "velocity": 70}
                ]},
                {"name": "鼓", "channel": 2, "drums": true, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C2", "velocity": 110},
                    {"bar": 2, "beat": 1, "durationBeats": 1, "pitch": 36, "velocity": 110}
                ]}
            ]
        })
    }

    #[test]
    fn multi_track_compile_and_parse_roundtrip() {
        let spec = parse_spec(&sample()).unwrap();
        assert_eq!(spec.time_signature, TimeSignature { numerator: 4, denominator: 4 });
        assert_eq!(spec.key_signature, Some(KeySignature::parse("C").unwrap()));
        let out = compile(&spec).unwrap();
        assert_eq!(out.track_count, 3);
        assert_eq!(out.note_count, 8);
        assert_eq!(out.bar_count, 2);
        assert_eq!(out.duration_ms, 2500.0);
        assert!(out.warnings.iter().any(|w| w.contains("通道 10")));

        let smf = Smf::parse(&out.midi).unwrap();
        assert_eq!(smf.header.format, Format::Parallel);
        assert_eq!(smf.header.timing, Timing::Metrical(480.into()));
        assert_eq!(smf.tracks.len(), 3);
        let mut channels = std::collections::BTreeSet::new();
        let mut tempo = false;
        for event in &smf.tracks[0] {
            if let TrackEventKind::Meta(MetaMessage::Tempo(value)) = event.kind {
                assert_eq!(value.as_int(), 500_000);
                tempo = true;
            }
        }
        assert!(tempo);
        for event in &smf.tracks[2] {
            if let TrackEventKind::Midi { channel, .. } = event.kind {
                channels.insert(channel.as_int());
            }
        }
        assert_eq!(channels, [9u8].into_iter().collect());

        let doc = parse_midi(&out.midi).unwrap();
        assert_eq!(doc.format, 1);
        assert_eq!(doc.ppq, 480);
        assert_eq!(doc.title.as_deref(), Some("小样"));
        assert_eq!(doc.bpm, 120.0);
        assert_eq!(doc.time_signature, TimeSignature { numerator: 4, denominator: 4 });
        assert_eq!(doc.key_signature, Some(KeySignature::parse("C").unwrap()));
        assert_eq!(doc.tracks.len(), 3);
        let names: Vec<_> = doc.tracks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["旋律", "和弦", "鼓"]);
        assert_eq!(
            doc.tracks.iter().map(|t| t.channel).collect::<Vec<_>>(),
            [0, 1, 9]
        );
        assert_eq!(
            doc.tracks.iter().map(|t| t.drums).collect::<Vec<_>>(),
            [false, false, true]
        );
        assert_eq!(
            doc.tracks.iter().map(|t| t.program).collect::<Vec<_>>(),
            [Some(0), Some(48), None]
        );
        assert_eq!(
            doc.tracks.iter().map(|t| t.notes.len()).collect::<Vec<_>>(),
            [3, 3, 2]
        );
        let melody: Vec<_> = doc.tracks[0].notes.iter().map(|n| n.pitch).collect();
        assert_eq!(melody, [60, 64, 67]);
        assert_eq!(doc.tracks[0].notes[0].velocity, 96);
        assert_eq!(doc.tracks[0].notes[1].velocity, 90);
        assert_eq!(
            doc.tracks[0].controls,
            [
                MidiControl { tick: 0, cc: 64, value: 127 },
                MidiControl { tick: 1440, cc: 64, value: 0 }
            ]
        );

        let again = revise(&out.midi, &[], None).unwrap();
        let doc2 = parse_midi(&again.midi).unwrap();
        assert_eq!(doc2.tracks, doc.tracks);
        assert_eq!(doc2.time_signature, doc.time_signature);
        assert_eq!(doc2.key_signature, doc.key_signature);
        assert_eq!(doc2.title, doc.title);
        assert_eq!(again.note_count, out.note_count);
        assert_eq!(again.duration_ms, out.duration_ms);
    }

    #[test]
    fn pitch_names_and_bounds() {
        for (name, midi) in [
            ("C4", 60),
            ("A4", 69),
            ("F#3", 54),
            ("Bb4", 70),
            ("C-1", 0),
            ("G9", 127),
            ("B#3", 60),
            ("Cb4", 59),
        ] {
            assert_eq!(note_name_to_midi(name).unwrap(), midi, "{name}");
        }
        for bad in ["", "H4", "C", "C#", "C##4", "C10", "C-2", "C4.5", "60", "X4", "Cb"] {
            assert!(note_name_to_midi(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn chord_drums_and_controls_expand() {
        let spec = parse_spec(&json!({
            "bpm": 100,
            "timeSignature": "6/8",
            "tracks": [
                {"name": "drums", "channel": 3, "drums": true, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": 36}
                ]},
                {"name": "chord", "channel": 2, "program": 0, "events": [
                    {"bar": 1, "beat": 2, "durationBeats": 3, "notes": ["C4", "E4", "G4"]},
                    {"bar": 1, "beat": 1, "cc": 7, "value": 100},
                    {"bar": 1, "beat": 1, "cc": 10, "value": 64},
                    {"bar": 1, "beat": 1, "cc": 11, "value": 80}
                ]}
            ]
        }))
        .unwrap();
        let out = compile(&spec).unwrap();
        assert_eq!(out.note_count, 4);
        let doc = parse_midi(&out.midi).unwrap();
        assert_eq!(doc.tracks[0].channel, 9);
        assert!(doc.tracks[0].drums);
        let chord = &doc.tracks[1];
        assert_eq!(chord.notes.len(), 3);
        let beat_ticks = 480.0 * 4.0 / 8.0;
        for note in &chord.notes {
            assert_eq!(note.start_tick, beat_ticks as u64);
            assert_eq!(note.end_tick, (beat_ticks * 4.0) as u64);
            assert_eq!(note.velocity, 90);
        }
        assert_eq!(chord.controls.len(), 3);
        assert_eq!(out.duration_ms, 1200.0);
        assert_eq!(out.bar_count, 1);
    }

    #[test]
    fn local_bar_revision_preserves_untouched_bars_and_tracks() {
        let value = json!({
            "title": "四小节",
            "bpm": 120,
            "timeSignature": "4/4",
            "tracks": [
                {"name": "旋律", "channel": 0, "program": 0, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 1, "pitch": 60},
                    {"bar": 2, "beat": 1, "durationBeats": 1, "pitch": 62},
                    {"bar": 3, "beat": 1, "durationBeats": 1, "pitch": 64},
                    {"bar": 4, "beat": 1, "durationBeats": 1, "pitch": 65},
                    {"bar": 1, "beat": 4, "cc": 64, "value": 127}
                ]},
                {"name": "和弦", "channel": 1, "program": 48, "events": [
                    {"bar": 1, "beat": 1, "durationBeats": 4, "notes": ["C4", "E4", "G4"]},
                    {"bar": 3, "beat": 1, "durationBeats": 4, "notes": ["F4", "A4", "C5"]}
                ]}
            ]
        });
        let base = compile(&parse_spec(&value).unwrap()).unwrap();
        let patches = parse_patch_tracks(&json!([{
            "name": "旋律",
            "fromBar": 3,
            "toBar": 4,
            "events": [
                {"bar": 3, "beat": 1, "durationBeats": 1, "pitch": "C5"},
                {"bar": 4, "beat": 1, "durationBeats": 2, "pitch": 74, "velocity": 100}
            ]
        }]))
        .unwrap();
        let out = revise(&base.midi, &patches, None).unwrap();
        assert_ne!(out.midi, base.midi);
        let before = parse_midi(&base.midi).unwrap();
        let after = parse_midi(&out.midi).unwrap();
        assert_eq!(after.title, before.title);
        assert_eq!(after.bpm, before.bpm);
        assert_eq!(after.tracks.len(), 2);
        assert_eq!(after.tracks[1], before.tracks[1]);
        let early = |track: &MidiTrack| -> Vec<MidiNote> {
            track
                .notes
                .iter()
                .filter(|note| note.start_tick < 2 * 1920)
                .cloned()
                .collect()
        };
        assert_eq!(early(&after.tracks[0]), early(&before.tracks[0]));
        assert_ne!(after.tracks[0].notes, before.tracks[0].notes);
        let changed: Vec<_> = after.tracks[0]
            .notes
            .iter()
            .filter(|note| note.start_tick >= 2 * 1920)
            .map(|note| {
                (
                    note.pitch,
                    note.start_tick,
                    note.end_tick,
                    note.velocity,
                )
            })
            .collect();
        assert_eq!(
            changed,
            vec![(72, 3840, 4320, 90), (74, 5760, 6720, 100)]
        );
        assert_eq!(after.tracks[0].controls, before.tracks[0].controls);
        assert_eq!(
            base.midi,
            compile(&parse_spec(&value).unwrap()).unwrap().midi
        );

        let unknown = parse_patch_tracks(&json!([{
            "name": "不存在", "fromBar": 1, "toBar": 1, "events": []
        }]))
        .unwrap();
        assert!(revise(&base.midi, &unknown, None).is_err());
        assert!(
            parse_patch_tracks(&json!([{
                "name": "旋律", "fromBar": 3, "toBar": 4,
                "events": [{"bar": 1, "beat": 1, "durationBeats": 1, "pitch": 60}]
            }]))
            .is_err()
        );
        let clear = parse_patch_tracks(&json!([{
            "name": "和弦", "fromBar": 1, "toBar": 4, "events": []
        }]))
        .unwrap();
        assert!(revise(&base.midi, &clear, None).is_err());
        assert!(revise(b"not a midi", &[], None).is_err());
    }

    #[test]
    fn tempo_changes_and_meter_roundtrip() {
        let spec = parse_spec(&json!({
            "bpm": 120,
            "timeSignature": "3/4",
            "keySignature": "Am",
            "tempoChanges": [{"bar": 2, "beat": 1, "bpm": 60}],
            "tracks": [{"name": "p", "program": 0, "events": [
                {"bar": 1, "beat": 1, "durationBeats": 3, "pitch": "C4"},
                {"bar": 2, "beat": 1, "durationBeats": 3, "pitch": "D4"}
            ]}]
        }))
        .unwrap();
        let out = compile(&spec).unwrap();
        assert_eq!(out.duration_ms, 4500.0);
        assert_eq!(out.bar_count, 2);
        let doc = parse_midi(&out.midi).unwrap();
        assert_eq!(doc.time_signature, TimeSignature { numerator: 3, denominator: 4 });
        assert_eq!(doc.key_signature, Some(KeySignature::parse("Am").unwrap()));
        assert_eq!(doc.tempo_changes.len(), 1);
        assert_eq!(doc.tempo_changes[0].bar, 2);
        assert!((doc.tempo_changes[0].bpm - 60.0).abs() < 1e-6);
        let again = revise(&out.midi, &[], None).unwrap();
        assert_eq!(again.duration_ms, 4500.0);
        assert_eq!(again.bar_count, 2);
    }

    #[test]
    fn format_zero_multi_channel_parses_and_revises() {
        let mut events: Vec<(u64, TrackEventKind<'_>)> = vec![];
        events.push((0, TrackEventKind::Meta(MetaMessage::TrackName(b"Band"))));
        events.push((
            0,
            TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
        ));
        events.push((0, TrackEventKind::Meta(MetaMessage::Tempo(500_000.into()))));
        events.push((
            0,
            TrackEventKind::Midi {
                channel: 0.into(),
                message: MidiMessage::ProgramChange { program: 5.into() },
            },
        ));
        events.push((
            0,
            TrackEventKind::Midi {
                channel: 1.into(),
                message: MidiMessage::ProgramChange { program: 40.into() },
            },
        ));
        events.push((
            0,
            TrackEventKind::Midi {
                channel: 0.into(),
                message: MidiMessage::Controller {
                    controller: 64.into(),
                    value: 127.into(),
                },
            },
        ));
        for (channel, start, pitch, velocity) in [
            (0u8, 0u64, 60u8, 90u8),
            (0, 1920, 62, 90),
            (1, 0, 64, 80),
            (1, 1920, 65, 80),
        ] {
            events.push((
                start,
                TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::NoteOn {
                        key: pitch.into(),
                        vel: velocity.into(),
                    },
                },
            ));
            events.push((
                start + 480,
                TrackEventKind::Midi {
                    channel: channel.into(),
                    message: MidiMessage::NoteOff {
                        key: pitch.into(),
                        vel: 0.into(),
                    },
                },
            ));
        }
        events.sort_by_key(|(tick, _)| *tick);
        let mut track = vec![];
        let mut last = 0u64;
        for (tick, kind) in events {
            track.push(TrackEvent {
                delta: ((tick - last) as u32).into(),
                kind,
            });
            last = tick;
        }
        track.push(TrackEvent {
            delta: 0u32.into(),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let mut bytes = vec![];
        Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(480.into())),
            tracks: vec![track],
        }
        .write_std(&mut bytes)
        .unwrap();

        let doc = parse_midi(&bytes).unwrap();
        assert_eq!(doc.format, 0);
        assert_eq!(doc.tracks.len(), 2);
        assert_eq!(doc.tracks[0].name, "Band Ch 1");
        assert_eq!(doc.tracks[0].channel, 0);
        assert_eq!(doc.tracks[0].program, Some(5));
        assert_eq!(doc.tracks[0].controls.len(), 1);
        assert_eq!(doc.tracks[1].name, "Band Ch 2");
        assert_eq!(doc.tracks[1].channel, 1);
        assert_eq!(doc.tracks[1].program, Some(40));
        assert_eq!(doc.tracks[1].notes.len(), 2);

        let patches = parse_patch_tracks(&json!([{
            "name": "Band Ch 2",
            "fromBar": 2,
            "toBar": 2,
            "events": [{
                "bar": 2, "beat": 1, "durationBeats": 2,
                "notes": ["G4", "B4"], "velocity": 100
            }]
        }]))
        .unwrap();
        let out = revise(&bytes, &patches, Some("改谱")).unwrap();
        let revised = parse_midi(&out.midi).unwrap();
        assert_eq!(revised.format, 1);
        assert_eq!(revised.title.as_deref(), Some("改谱"));
        assert_eq!(revised.tracks.len(), 2);
        let channel0 = revised.tracks.iter().find(|t| t.name.starts_with("Band Ch 1")).unwrap();
        let channel1 = revised.tracks.iter().find(|t| t.name == "Band Ch 2").unwrap();
        assert_eq!(channel0.notes, doc.tracks[0].notes);
        let bar1: Vec<_> = channel1
            .notes
            .iter()
            .filter(|n| n.start_tick < 1920)
            .map(|n| (n.pitch, n.start_tick, n.end_tick))
            .collect();
        assert_eq!(bar1, vec![(64, 0, 480)]);
        let bar2: Vec<_> = channel1
            .notes
            .iter()
            .filter(|n| n.start_tick >= 1920)
            .map(|n| (n.pitch, n.start_tick, n.end_tick, n.velocity))
            .collect();
        assert_eq!(bar2, vec![(67, 1920, 2880, 100), (71, 1920, 2880, 100)]);
    }

    #[test]
    fn rejects_invalid_specs_and_bases() {
        let err = |value: Value| {
            assert!(parse_spec(&value).is_err(), "expected error: {value}");
        };
        let track = |events: Value| {
            json!({"name": "a", "events": events})
        };
        let note = json!({"bar": 1, "beat": 1, "durationBeats": 1, "pitch": "C4"});
        err(json!({"tracks": [track(json!([note]))]}));
        for bpm in [json!(19), json!(301), json!("120"), json!(null)] {
            err(json!({"bpm": bpm, "tracks": [track(json!([note]))]}));
        }
        for meter in ["4/5", "0/4", "4", "x/4", ""] {
            err(json!({"bpm": 120, "timeSignature": meter, "tracks": [track(json!([note]))]}));
        }
        for key in ["H", "Cmaj", "", "C##", "Bbmin"] {
            err(json!({"bpm": 120, "keySignature": key, "tracks": [track(json!([note]))]}));
        }
        for key in ["C", "Am", "Db", "C#m", "Bbm", "F#m"] {
            assert!(KeySignature::parse(key).is_ok(), "{key}");
        }
        for channel in [json!(16), json!(-1), json!("0")] {
            err(json!({"bpm": 120, "tracks": [json!({"name": "a", "channel": channel, "events": [note]})]}));
        }
        for program in [json!(128), json!(-1)] {
            err(json!({"bpm": 120, "tracks": [json!({"name": "a", "program": program, "events": [note]})]}));
        }
        for velocity in [json!(0), json!(128), json!(-5)] {
            err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "durationBeats": 1, "pitch": 60, "velocity": velocity}]))]}));
        }
        for pitch in [json!(128), json!(-1), json!(60.5), json!(true), json!("H4"), json!("C10")] {
            err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "durationBeats": 1, "pitch": pitch}]))]}));
        }
        for duration in [json!(0), json!(-1), json!("1")] {
            err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "durationBeats": duration, "pitch": 60}]))]}));
        }
        err(json!({"bpm": 120, "tracks": []}));
        err(json!({"bpm": 120, "tracks": [track(json!([]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "durationBeats": 1, "notes": []}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "durationBeats": 1, "notes": ["C4", "C4"]}]))]}));
        err(json!({"bpm": 120, "tracks": [
            {"name": "a", "events": [note]},
            {"name": "a", "events": [note]}
        ]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 5, "durationBeats": 1, "pitch": 60}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 0, "durationBeats": 1, "pitch": 60}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 0, "beat": 1, "durationBeats": 1, "pitch": 60}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 1, "cc": 200, "value": 1}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 1, "cc": 64, "value": 128}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 1, "cc": 64}]))]}));
        err(json!({"bpm": 120, "tracks": [track(json!([{"bar": 1, "beat": 1, "cc": 64, "value": 1, "pitch": 60}]))]}));
        for ppq in [json!(0), json!(40000), json!(480.5)] {
            err(json!({"bpm": 120, "ppq": ppq, "tracks": [track(json!([note]))]}));
        }
        err(json!({
            "bpm": 120,
            "tempoChanges": [{"bar": 1, "beat": 1, "bpm": 120}, {"bar": 1, "beat": 1, "bpm": 90}],
            "tracks": [track(json!([note]))]
        }));

        let mut bytes = vec![];
        let eot = || vec![TrackEvent {
            delta: 0u32.into(),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        }];
        Smf {
            header: Header::new(Format::Sequential, Timing::Metrical(480.into())),
            tracks: vec![eot(), eot()],
        }
        .write_std(&mut bytes)
        .unwrap();
        assert!(parse_midi(&bytes).is_err());
    }

    #[test]
    fn tempo_change_at_bar_1_beat_1_overrides_initial_bpm() {
        let spec = parse_spec(&json!({
            "bpm": 120,
            "timeSignature": "4/4",
            "tempoChanges": [{"bar": 1, "beat": 1, "bpm": 96}],
            "tracks": [{
                "name": "Lead",
                "events": [{"bar": 1, "beat": 1, "durationBeats": 2, "pitch": "C4"}]
            }]
        }))
        .unwrap();
        let out = compile(&spec).unwrap();
        assert!(out.warnings.iter().any(|w| w.contains("覆盖了初始 bpm")));
        let parsed = parse_midi(&out.midi).unwrap();
        assert!((parsed.bpm - 96.0).abs() < 0.05, "expected 96 BPM, got {}", parsed.bpm);
    }
}
