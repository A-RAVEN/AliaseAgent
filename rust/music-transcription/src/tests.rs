use super::*;
use parts::*;
fn sound(blocks: &[&[f64]]) -> Chunk {
    let mut samples = vec![];
    for notes in blocks {
        for i in 0..4000 {
            samples.push(if i >= 3360 {
                0.
            } else {
                notes
                    .iter()
                    .map(|m| {
                        0.2 * (std::f64::consts::TAU * 440. * 2f64.powf((m - 69.) / 12.) * i as f64
                            / 8000.)
                            .sin()
                    })
                    .sum::<f64>() as f32
            })
        }
    }
    Chunk {
        format: audio_contract::Format {
            rate: 8000,
            channels: 1,
            track: 0,
            offset_us: 0,
            layout: "mono".into(),
        },
        first: 8000,
        samples,
    }
}
#[test]
fn chord_change() {
    let s = &AtomicBool::new(false);
    for n in [1, 5] {
        let mut blocks = vec![&[60.22, 64.22, 67.22][..]; n];
        blocks.push(&[62.22, 65.22, 69.22]);
        let d = transcribe(&sound(&blocks), s).unwrap();
        assert!((d.tuning_cents - 22.).abs() < 3.);
        assert!(
            d.harmony
                .iter()
                .any(|v| v["chordCandidates"][0]["root"] == 0
                    && v["keyCandidates"][0]["mode"] == "major")
        );
        assert!(
            d.harmony
                .iter()
                .any(|v| v["chordCandidates"][0]["root"] == 2
                    && v["keyCandidates"][0]["mode"] == "minor")
        );
    }
    let d = transcribe(&sound(&[&[], &[60.]]), s).unwrap();
    assert!(d.harmony.iter().all(|x| x["chordCandidates"] == json!([])));
}
#[test]
fn score() {
    let s = &AtomicBool::new(false);
    let read = |x| transcribe(&sound(x), s).unwrap();
    let mut a = read(&[&[60.], &[64.], &[67.]]);
    let b = read(&[&[62.], &[66.], &[69.]]);
    assert_eq!(compare(&a, &b)["match"]["semitones"], 2);
    assert_eq!(a.notes[0].start_ms, 1000.);
    assert_eq!(a.notes[0].end_ms, 1420.);
    assert_eq!(a.notes[1].start_ms, 1500.);
    a.tempo.push(Tempo {
        ms: 1500.,
        micros: 250000,
    });
    let b = a.revise(&[Edit { index: 0, midi: 61 }]).unwrap();
    assert_eq!(b.notes[0].original, 60);
    assert_eq!(a.notes[0].midi, 60);
    let bytes = b.smf().unwrap();
    let m = midly::Smf::parse(&bytes).unwrap();
    let mut tick = 0;
    let mut events = vec![];
    for v in &m.tracks[0] {
        tick += v.delta.as_int();
        if let midly::TrackEventKind::Midi {
            message: midly::MidiMessage::NoteOn { key, .. },
            ..
        } = v.kind
        {
            events.push((key.as_int(), tick));
        }
    }
    assert_eq!(tick, 4800);
    assert_eq!(events, [(61, 0), (64, 960), (67, 2880)]);
}
struct E(Kind, bool, u16);
impl Engine for E {
    fn model(&self) -> Model {
        Model {
            kind: self.0,
            major: self.2,
            version: "v".into(),
            name: "test".into(),
            objective: "test".into(),
        }
    }
    fn ready(&self) -> bool {
        self.1
    }
    fn read(&self, c: &Chunk, _: &AtomicBool) -> Result<Vec<Finding>, String> {
        Ok(vec![Finding {
            label: "候选".into(),
            confidence: 0.5,
            from: c.time(0),
            until: c.time(c.len()),
            stem: (self.0 == Kind::Stems).then(|| c.clone()),
            vector: (self.0 == Kind::Style).then_some(vec![1.]),
            midi: (self.0 == Kind::Polyphony).then_some(60),
        }])
    }
}
#[test]
fn independent_engines() {
    let mut r = Registry::default();
    let c = sound(&[&[60.]]);
    for k in KINDS {
        assert!(r.status(k).is_err());
        for e in [E(k, false, 1), E(k, true, 2)] {
            r.register(Box::new(e));
            assert!(r.status(k).is_err())
        }
        r.register(Box::new(E(k, true, 1)));
        assert_eq!(r.read(k, &c, &AtomicBool::new(false)).unwrap().len(), 1);
    }
    r.disable(Kind::Instruments);
    assert!(r.status(Kind::Instruments).is_err());
    let a = r.status(Kind::Style).unwrap().model();
    let mut b = a.clone();
    b.version = "v2".into();
    assert_eq!(similarity(&a, &[1.], &a, &[1.]), Some(1.));
    assert_eq!(similarity(&a, &[1.], &b, &[1.]), None);
}

#[test]
fn supplied_beats() {
    let s = &AtomicBool::new(false);
    let c = sound(&[&[60., 64., 67.], &[62., 65., 69.]]);
    let d = with_beats(&c, s, Some(&[1000., 1300., 1700.])).unwrap();
    assert_eq!(d.harmony[1]["startMs"], 1300.);
    assert_eq!(d.tempo[1].micros, 400000);
    assert!(with_beats(&c, s, Some(&[1100., 1050.])).is_err())
}

#[test]
fn first_tempo_uses_sample_position() {
    let mut c = sound(&[&[69.], &[69.]]);
    c.first += 1;
    let d = with_beats(&c, &AtomicBool::new(false), Some(&[1000.01, 1400.01])).unwrap();
    assert_eq!(d.tempo[0].micros, 400000);
    assert_eq!(d.tempo[0].ms, c.time(0));
}
