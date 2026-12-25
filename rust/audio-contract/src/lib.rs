//! Host-neutral stream protocol. No paths, account identifiers or ambient I/O.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    pub track: u32,
    pub rate: u32,
    pub channels: u16,
    pub layout: String,
    pub offset_us: i64,
}
impl Format {
    pub fn frame(&self, ms: f64) -> u64 {
        let pos=ms*self.rate as f64/1000.;
        let snap=pos.round();
        if (pos-snap).abs()<=4.*f64::EPSILON*pos.abs(){snap as u64}else{pos.ceil() as u64}
    }
    pub fn ms(&self, sample: u64) -> f64 {
        sample as f64 * 1000. / self.rate as f64
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Chunk {
    pub format: Format,
    pub first: u64,
    pub samples: Vec<f32>,
}
impl Chunk {
    pub fn len(&self) -> usize {
        self.samples.len() / self.format.channels.max(1) as usize
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn frames(&self) -> std::slice::ChunksExact<'_, f32> {
        self.samples
            .chunks_exact(self.format.channels.max(1) as usize)
    }
    pub fn mono(&self) -> Vec<f32> {
        // Analysis only. Select a coherent channel per short window, not
        // an inter-channel average which can cancel a real melody.
        let width=self.format.channels as usize;
        let hop=(self.format.rate as usize/50).max(1);
        let mut out=Vec::with_capacity(self.len());
        let mut energy=vec![0f64;width];
        for block in self.samples.chunks(hop*width){
            energy.fill(0.);
            for row in block.chunks_exact(width){
                for (sum,&v) in energy.iter_mut().zip(row){*sum+=f64::from(v).powi(2)}
            }
            let mut best=0;
            for i in 1..width{if energy[i]>energy[best]{best=i}}
            out.extend(block.chunks_exact(width).map(|row|row[best]));
        }
        out
    }
    pub fn time(&self, i: usize) -> f64 {
        self.format.ms(self.first + i as u64)
    }
    pub fn valid(&self) -> bool {
        self.format.rate > 0
            && self.format.channels > 0
            && !self.is_empty()
            && self.frames().remainder().is_empty()
            && self.samples.iter().all(|v| v.is_finite())
            && self.first.checked_add(self.len() as u64).is_some()
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub major: u16,
    pub minor: u16,
    pub operation: String,
    pub options: Value,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Event {
    Progress { through: u64 },
    Data(Value),
    Stopped(String),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub name: String,
    pub major: u16,
    pub minor: u16,
    pub version: String,
    pub enabled: bool,
    pub ready: bool,
}
impl Capability {
    pub fn status(&self, allowed: bool) -> &'static str {
        if !allowed {
            "denied"
        } else if !self.enabled {
            "disabled"
        } else if self.major != 1 {
            "incompatible"
        } else if !self.ready {
            "missing"
        } else {
            "ready"
        }
    }
}
pub trait Processor: Send + Sync {
    fn describe(&self) -> Capability;
    fn process(&self, input: &Chunk, options: &Value) -> Result<Value, String>;
}
pub fn stream(
    engine: &dyn Processor,
    req: &Request,
    allowed: bool,
    source: impl IntoIterator<Item = Result<Chunk, String>>,
    stop: &AtomicBool,
    mut sink: impl FnMut(Event) -> Result<(), String>,
) -> Result<(), String> {
    let info = engine.describe();
    let status = info.status(allowed);
    if status != "ready" || info.name != req.operation || req.major != info.major {
        return Err(if status == "ready" {
            "incompatible"
        } else {
            status
        }
        .into());
    }
    let run = || -> Result<(), String> {
        for input in source {
            if stop.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            let input = input?;
            if !input.valid() {
                return Err("invalid audio".into());
            }
            let result = engine.process(&input, &req.options)?;
            if stop.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            sink(Event::Data(result))?;
            sink(Event::Progress {
                through: input.first + input.len() as u64,
            })?;
        }
        Ok(())
    };
    let result = (run)();
    if let Err(e) = &result {
        sink(Event::Stopped(e.clone()))?;
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Echo(u16, bool);
    impl Processor for Echo {
        fn describe(&self) -> Capability {
            Capability {
                name: "echo".into(),
                version: "1".into(),
                major: self.0,
                minor: 0,
                enabled: self.1,
                ready: true,
            }
        }
        fn process(&self, c: &Chunk, _: &Value) -> Result<Value, String> {
            Ok(serde_json::json!(c))
        }
    }
    #[test]
    fn exchange() {
        let r: Request = serde_json::from_str(
            r#"{"major":1,"minor":2,"extra":true,"operation":"echo","options":null}"#,
        )
        .unwrap();
        let c = Chunk {
            first: 5513,
            format: Format {
                channels: 2,
                rate: 44100,
                track: 1,
                layout: "stereo".into(),
                offset_us: 2000,
            },
            samples: vec![0.5, -0.25],
        };
        let mut events = vec![];
        stream(
            &Echo(1, true),
            &r,
            true,
            [Ok(c.clone())],
            &AtomicBool::new(false),
            |e| {
                events.push(e);
                Ok(())
            },
        )
        .unwrap();
        let got: Vec<Event> =
            serde_json::from_slice(&serde_json::to_vec(&events).unwrap()).unwrap();
        assert_eq!(
            got,
            vec![
                Event::Data(serde_json::json!(c)),
                Event::Progress { through: 5514 }
            ]
        );
        for cancel in [true, false] {
            let stop = AtomicBool::new(false);
            let mut partial = vec![];
            let error = stream(
                &Echo(1, true),
                &r,
                true,
                [Ok(c.clone()), Err("lost".into())],
                &stop,
                |e| {
                    if cancel && matches!(e, Event::Progress { .. }) {
                        stop.store(true, Ordering::Release);
                    }
                    partial.push(e);
                    Ok(())
                },
            )
            .unwrap_err();
            assert_eq!(error, if cancel { "cancelled" } else { "lost" });
            let got: Vec<Event> =
                serde_json::from_slice(&serde_json::to_vec(&partial).unwrap()).unwrap();
            assert_eq!(
                got[1..],
                [Event::Progress { through: 5514 }, Event::Stopped(error)]
            );
        }
        for (engine, stop, expected) in [
            (Echo(1, false), false, "disabled"),
            (Echo(2, true), false, "incompatible"),
            (Echo(1, true), true, "cancelled"),
            (Echo(1, true), false, "lost"),
        ] {
            assert_eq!(
                stream(
                    &engine,
                    &r,
                    true,
                    [Err("lost".to_owned())],
                    &AtomicBool::new(stop),
                    |_| Ok(())
                )
                .unwrap_err(),
                expected
            )
        }
    }
}

#[test]
fn analysis_preserves_local_phase_and_solo_channel() {
    let mut c=Chunk{format:Format{rate:44100,channels:3,track:1,offset_us:0,layout:"3.0".into()},first:0,samples:vec![]};
    for frame in [[0.25,0.25,0.25],[0.5,-0.5,0.],[0.,0.,0.75],[0.,0.,0.]] {
        for _ in 0..882{c.samples.extend(frame)}
    }
    let signal=c.mono();
    for (part,expected) in signal.chunks(882).zip([0.25,0.5,0.75,0.]) {
        assert!(part.iter().all(|s|s.abs()==expected))
    }
    for i in 0..220500 {assert_eq!(c.format.frame(c.format.ms(i)),i)}
}
