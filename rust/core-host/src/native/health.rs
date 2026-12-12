use serde_json::Value;
use std::time::Duration;
use tokio::time::Instant;

#[derive(Clone, Copy)]
pub(super) struct Health {
    pub heartbeat_ms: u64,
    stall: Duration,
}

impl Health {
    pub fn read(config: &Value) -> Self {
        let health = &config["core"]["health"];
        let interval = |key: &str, min: u64, max: u64, default| match health.get(key) {
            None => default,
            Some(v) => v
                .as_u64()
                .filter(|n| (min..=max).contains(n))
                .unwrap_or_else(|| {
                    eprintln!("[rust-worker] invalid core.health.{key}, using {default}ms");
                    default
                }),
        };
        Self {
            heartbeat_ms: interval("heartbeat_interval_ms", 1000, 60000, 5000),
            stall: Duration::from_millis(interval("model_stall_ms", 5000, 600000, 60000)),
        }
    }
    pub fn watch(&self) -> Watch {
        Watch {
            last: Instant::now(),
            bytes: 0,
            reported: false,
            stall: self.stall,
        }
    }
}

// A watch lives exactly as long as one request. No registry can retain
// completed/cancelled requests, and observations never cancel the gateway.
pub(super) struct Watch {
    last: Instant,
    bytes: u64,
    reported: bool,
    stall: Duration,
}
impl Watch {
    pub fn note(&mut self, count: usize) {
        if count != 0 {
            self.bytes += count as u64;
            self.reported = false;
            self.last = Instant::now();
        }
    }
    pub fn warning(&mut self, provider: &str, model: &str, purpose: &str) -> Option<String> {
        let elapsed = self.last.elapsed();
        if self.reported || elapsed < self.stall {
            return None;
        }
        self.reported = true;
        let label = |s: &str| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(128)
                .collect::<String>()
        };
        Some(format!(
            "[rust-worker][WARN] 模型流停滞：provider={} model={} 用途={purpose} 已等待={}ms 已收字节={}（仅记录，不中止）",
            label(provider),
            label(model),
            elapsed.as_millis(),
            self.bytes
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test(start_paused = true)]
    async fn one_warning_per_quiet_period_with_exact_utf8_byte_count() {
        let cfg = Health::read(
            &json!({"core":{"health":{"heartbeat_interval_ms":80,"model_stall_ms":5000}}}),
        );
        assert_eq!(cfg.heartbeat_ms, 5000);
        let mut watch = cfg.watch();
        let warn = |watch: &mut Watch| watch.warning("fake", "a\nb", "摘要");
        tokio::time::advance(Duration::from_millis(4999)).await;
        assert!(warn(&mut watch).is_none());
        tokio::time::advance(Duration::from_millis(1)).await;
        assert!(
            warn(&mut watch)
                .unwrap()
                .contains("provider=fake model=ab 用途=摘要 已等待=5000ms 已收字节=0")
        );
        watch.note(0);
        assert!(warn(&mut watch).is_none());
        watch.note("你".len());
        assert!(warn(&mut watch).is_none());
        tokio::time::advance(Duration::from_secs(6)).await;
        assert!(warn(&mut watch).unwrap().contains("已收字节=3"));
        assert!(warn(&mut watch).is_none());
    }
    #[test]
    fn default_and_boundaries() {
        for (beat, stall, expected_beat, expected_stall) in [
            (1, 1, 5000, 60000),
            (1000, 5000, 1000, 5000),
            (60000, 600000, 60000, 600000),
            (60001, 600001, 5000, 60000),
        ] {
            let health = Health::read(
                &json!({"core":{"health":{"heartbeat_interval_ms":beat,"model_stall_ms":stall}}}),
            );
            assert_eq!(health.heartbeat_ms, expected_beat);
            assert_eq!(health.stall, Duration::from_millis(expected_stall));
        }
    }
}
