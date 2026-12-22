//! Optional native adapters. Engines see the unmodified layout and never a file name.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Stems,
    Instruments,
    Polyphony,
    Style,
}
pub const KINDS: [Kind; 4] = [Kind::Stems, Kind::Instruments, Kind::Polyphony, Kind::Style];
#[derive(Clone, Serialize, PartialEq, Debug)]
pub struct Model {
    pub kind: Kind,
    pub name: String,
    pub version: String,
    pub objective: String,
    pub major: u16,
}
pub struct Finding {
    pub label: String,
    pub from: f64,
    pub until: f64,
    pub confidence: f32,
    pub stem: Option<Chunk>,
    pub vector: Option<Vec<f32>>,
    pub midi: Option<u8>,
}
pub trait Engine: Send + Sync {
    fn model(&self) -> Model;
    fn ready(&self) -> bool;
    fn read(&self, c: &Chunk, cancel: &AtomicBool) -> Result<Vec<Finding>, String>;
}
#[derive(Default)]
pub struct Registry(std::collections::HashMap<Kind, (Box<dyn Engine>, bool)>);
impl Registry {
    pub fn register(&mut self, e: Box<dyn Engine>) {
        self.0.insert(e.model().kind, (e, true));
    }
    pub fn disable(&mut self, k: Kind) {
        if let Some(v) = self.0.get_mut(&k) {
            v.1 = false;
        }
    }
    pub fn status(&self, k: Kind) -> Result<&dyn Engine, &'static str> {
        let (engine, on) = self.0.get(&k).ok_or("未安装对应引擎，仍可读单旋律")?;
        if !on {
            return Err("已停用");
        }
        let m = engine.model();
        if m.kind != k
            || m.major != 1
            || m.name.is_empty()
            || m.version.is_empty()
            || m.objective.is_empty()
        {
            return Err("引擎版本或说明不兼容");
        }
        if !engine.ready() {
            return Err("引擎资源不可用");
        }
        Ok(engine.as_ref())
    }
    pub fn read(&self, k: Kind, c: &Chunk, cancel: &AtomicBool) -> Result<Vec<Finding>, String> {
        let list = self.status(k)?.read(c, cancel)?;
        for f in &list {
            if !(f.from >= c.time(0)
                && f.until <= c.time(c.len())
                && f.until > f.from
                && (0.0..=1.0).contains(&f.confidence))
                || f.stem.is_some() != (k == Kind::Stems)
                || f.vector.is_some() != (k == Kind::Style)
                || f.midi.is_some() != (k == Kind::Polyphony)
                || f.midi.is_some_and(|x| x > 127)
                || f.stem.as_ref().is_some_and(|s| {
                    !s.valid()
                        || s.format != c.format
                        || s.time(0) != f.from
                        || s.time(s.len()) != f.until
                })
                || f.vector
                    .as_ref()
                    .is_some_and(|v| v.is_empty() || v.iter().any(|x| !x.is_finite()))
            {
                return Err("无效的声部或特征".into());
            }
        }
        Ok(list)
    }
}
pub fn similarity(a: &Model, x: &[f32], b: &Model, y: &[f32]) -> Option<f64> {
    if a.kind != Kind::Style || a != b || x.len() != y.len() {
        return None;
    }
    let dot = |u: &[f32], v: &[f32]| {
        u.iter()
            .zip(v)
            .map(|(&l, &r)| l as f64 * r as f64)
            .sum::<f64>()
    };
    let score = dot(x, y) / (dot(x, x) * dot(y, y)).sqrt();
    score.is_finite().then_some(score)
}
