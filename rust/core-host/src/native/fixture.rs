//! Component tests use a caller-owned scratch directory and the production
//! schema. No process, network service or native transport is started.
use super::*;

pub(crate) fn core(root: &Path) -> Core {
    with_pipe(root).0
}

pub(crate) fn with_pipe(root: &Path) -> (Core, mpsc::Receiver<crate::native::output::Frame>) {
    let config = root.join("config.json");
    let db = store::open(root, &config).unwrap();
    let (tx, rx) = mpsc::channel(output::SLOTS);
    let core = Core {
        root: root.into(),
        program: root.into(),
        health: super::health::Health::read(&Value::Null),
        desktop: Default::default(),
        sidecar: root.join("native/sidecar.dll"),
        profile: "test".into(),
        config,
        generation: new_id(),
        port: 0,
        tx,
        output: Default::default(),
        db: Arc::new(Mutex::new(db)),
        config_guard: Default::default(),
        peers: Default::default(),
        busy: Default::default(),
        stalled: Default::default(),
        shutdown: Default::default(),
        failing: Default::default(),
        runs: Default::default(),
        mobile: Default::default(),
        resources: Default::default(),
        codex_auth: Default::default(),
        contexts: Default::default(),
        presence: Default::default(),
    };
    (core, rx)
}
