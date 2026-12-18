//! Only fixed event names and counters may cross the diagnostics boundary.
use super::*;
const LIMIT: u64 = 1024 * 1024;

#[derive(Default)]
pub(super) struct Trace {
    pub phase: &'static str,
    pub pid: Option<u32>,
    pub started: Option<i64>,
    pub last_fault: Value,
    pub last_ready: Option<i64>,
    pub elapsed: Option<i64>,
    pub previous: Option<String>,
    pub changed: bool,
    pub restarts: u64,
    pub last_check: Value,
    pub pings: u64,
    pub ping_at: Option<i64>,
    pub renewal_attempt: Option<i64>,
    pub renewal: Option<i64>,
    pub warnings: u64,
    pub write_error: bool,
}

fn append(root: &Path, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let log = root.join("mobile-tunnel.jsonl");
    if log.try_exists()? && log.metadata()?.len() + data.len() as u64 > LIMIT {
        let old = root.join("mobile-tunnel.1.jsonl");
        if old.try_exists()? {
            fs::rename(&old, root.join("mobile-tunnel.2.jsonl"))?;
        }
        fs::rename(&log, old)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?
        .write_all(data)
}

impl Gateway {
    pub fn emit_event(&mut self, core: &Core, event: &'static str, extra: Value) {
        let line = json!({"at":now_ms(),"profile":core.profile,"launchId":core.generation,
            "epoch":self.epoch,"pid":self.trace.pid,"event":event,"detail":extra,
            "fixed":!self.options["region"].as_str().unwrap_or("").is_empty()});
        if let Err(e) = append(&core.root.join("logs"), format!("{line}\n").as_bytes()) {
            if !self.trace.write_error {
                eprintln!(
                    "[rust-worker] mobile diagnostics unavailable: {:?}",
                    e.kind()
                );
            }
            self.trace.write_error = true;
        }
    }
    pub fn fault(&mut self, core: &Core, kind: &'static str) {
        let t = &mut self.trace;
        if t.started.is_none() {
            let at = now_ms();
            t.started = Some(at);
            t.last_fault = json!({"at":at,"kind":kind,"epoch":self.epoch,"pid":t.pid});
            t.elapsed = None;
            self.emit_event(core, "fault", json!({"kind":kind}));
        }
    }
    pub fn checked(&mut self, core: &Core, source: &'static str, result: Option<bool>) {
        let info = json!({"at":now_ms(),"source":source,"result":match result{
            Some(true)=>"verified",Some(false)=>"mismatch",None=>"unavailable"}});
        self.trace.last_check = info.clone();
        self.emit_event(core, "check", info);
    }
    pub fn ready(&mut self, core: &Core, origin: String) {
        if self.auth.origin.as_ref() != Some(&origin) {
            self.auth.bind(Some(origin.clone()));
        }
        let t = &mut self.trace;
        if let Some(prev) = &t.previous {
            if prev != &origin {
                t.changed = true;
            }
        }
        t.previous = Some(origin);
        t.phase = "ready";
        let at = now_ms();
        t.last_ready = Some(at);
        if let Some(start) = t.started.take() {
            t.elapsed = Some((at - start).max(0));
        }
        self.status = "公网入口已就绪".into();
        self.emit_event(
            core,
            "ready",
            json!({"changed":self.trace.changed,"recoveryMs":self.trace.elapsed}),
        );
    }
    pub fn diagnostics(&self, core: &Core) -> Value {
        let t = &self.trace;
        json!({"launchId":core.generation,"epoch":self.epoch,"pid":t.pid,
            "lastFault":t.last_fault,"lastReadyAt":t.last_ready,"recoveryMs":t.elapsed,
            "restartCount":t.restarts,"lastCheck":t.last_check,"writeError":t.write_error,
            "warningCount":t.warnings,"mobilePingCount":t.pings,"lastMobilePingAt":t.ping_at,
            "lastRenewalAttemptAt":t.renewal_attempt,"lastRenewalAt":t.renewal,"clientTimeoutAt":null})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn diagnostics_stay_local() {
        let root = env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let (core, _) = crate::native::fixture::with_pipe(&root);
        {
            let mut g = core.mobile.inner.lock().unwrap();
            g.trace.pid = Some(42);
            g.trace.phase = "ready";
            g.enabled = true;
            g.fault(&core, "processExit");
            g.checked(&core, "startup", None);
            g.emit_event(&core, "exit", json!({"exitCode":1,"by":"process"}));
            assert!(g.status().get("diagnostics").is_none());
        }
        core.mobile.mobile_ping();
        let g = core.mobile.inner.lock().unwrap();
        assert_eq!(g.diagnostics(&core)["mobilePingCount"], 1);
        assert!(g.diagnostics(&core)["lastRenewalAt"].is_null());
        assert!(g.diagnostics(&core)["clientTimeoutAt"].is_null());
        assert_eq!(g.diagnostics(&core)["lastCheck"]["result"], "unavailable");
        drop(g);
        drop(core);
        let raw = fs::read_to_string(root.join("logs/mobile-tunnel.jsonl")).unwrap();
        assert_eq!(raw.lines().count(), 3);
        assert!(raw.contains("processExit") && raw.contains("exitCode"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn durable_and_bounded() {
        let root = env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let (core, _) = crate::native::fixture::with_pipe(&root);
        let mut g = Gateway::default();
        g.trace.pid = Some(71);
        g.options = json!({"fixedHost":"secret.invalid","executable":"PRIVATE"});
        g.challenge = "CHALLENGE".into();
        g.fault(&core, "warning");
        g.checked(&core, "startup", Some(false));
        g.ready(&core, "https://secret.invalid".into());
        let dir = root.join("logs");
        let file = dir.join("mobile-tunnel.jsonl");
        let raw = fs::read_to_string(&file).unwrap();
        assert_eq!(raw.lines().count(), 3);
        assert!(!raw.contains("secret") && !raw.contains("PRIVATE") && !raw.contains("CHALLENGE"));
        assert_eq!(g.diagnostics(&core)["lastFault"]["pid"], 71);
        for _ in 0..3 {
            OpenOptions::new()
                .write(true)
                .open(&file)
                .unwrap()
                .set_len(LIMIT)
                .unwrap();
            append(&dir, b"{}\n").unwrap();
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        fs::rename(&dir, root.join("saved")).unwrap();
        fs::write(&dir, b"occupied").unwrap();
        g.emit_event(&core, "fault", Value::Null);
        assert!(g.trace.write_error);
        assert_eq!(g.trace.phase, "ready");
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }
}
