use super::*;
fn source(rate: u32, x: &[f32]) -> Arc<Chunk> {
    Arc::new(Chunk {
        first: rate as u64,
        format: Format {
            rate,
            channels: 1,
            track: 0,
            layout: "mono".into(),
            offset_us: 0,
        },
        samples: x.to_vec(),
    })
}
#[test]
fn splice_and_gain() {
    let mut plan = Plan {
        channels: Some(2),
        clips: vec![
            Clip {
                fade_in: 3,
                fade_out: 3,
                ..Default::default()
            },
            Clip {
                offset: 6,
                pan: 1.,
                gain_db: -6.,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let inputs = [source(8000, &[0.5; 6]), source(16000, &[0.5; 8])];
    let stop = AtomicBool::new(false);
    let out = render(&plan, &inputs, &stop).unwrap();
    assert_eq!(out.audio.len(), 10);
    assert_eq!(
        out.audio.samples[..12],
        [0., 0., 0.25, 0.25, 0.5, 0.5, 0.5, 0.5, 0.25, 0.25, 0., 0.]
    );
    assert_eq!(out.audio.samples[12], 0.);
    assert!((out.audio.samples[13] - 0.2506).abs() < 0.0001);
    plan.crossfade = 3;
    let mixed = render(&plan, &inputs, &stop).unwrap();
    assert_eq!(mixed.audio.len(), 7);
    assert_eq!(mixed.audio.samples[0], 0.5);
    assert_eq!(mixed.audio.samples[12], 0.5);
    stop.store(true, Ordering::Release);
    assert!(render(&plan, &inputs, &stop).is_err());
}
#[test]
fn peaks_filters_and_rollback() {
    let inputs = [source(44100, &[0.8, -0.8, 0.8, 0., 0., 0.5])];
    let stop = AtomicBool::new(false);
    let mut p = Plan {
        clips: vec![Clip {
            gain_db: 6.,
            ..Default::default()
        }],
        ..Default::default()
    };
    let a = render(&p, &inputs, &stop).unwrap();
    assert_eq!(a.report["clippedSamples"], 3);
    assert_eq!(a.report["tailRisk"], json!([0]));
    p.clips[0].threshold_db = Some(-12.);
    let b = render(&p, &inputs, &stop).unwrap();
    assert_eq!(b.report["clippedSamples"], 0);
    p.clips[0].treble_db = 4.;
    p.clips[0].bass_db = -3.;
    let c = render(&p, &inputs, &stop).unwrap();
    assert_ne!(b.audio.samples, c.audio.samples);
    p.target_rms_db = Some(-20.);
    assert!(
        (render(&p, &inputs, &stop).unwrap().report["rmsDb"]
            .as_f64()
            .unwrap()
            + 20.)
            .abs()
            < 0.01
    );
    p.clips[0].offset = usize::MAX;
    assert!(render(&p, &inputs, &stop).is_err());
    assert_eq!(inputs[0].samples[0], 0.8);
}
