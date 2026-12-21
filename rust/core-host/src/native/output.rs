//! The pipe writer owns each reservation until write_all + flush complete.
//! The FIFO spans all budgets so control traffic never overtakes a result.
use super::*;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const LINE: usize = 256 * 1024 * 1024; // private pipe read_line limit
// A second envelope can double a valid JSON text. Synchronous events
// have room for one worst-case text even if pending history fills the FIFO.
const EVENTS: usize = 2 * crate::pipe::MAX_TEXT + crate::pipe::META;
const CONTROL: usize = 64 * crate::pipe::META; // one metadata block per peer
// Each queued line costs at least its channel entry. Production therefore
// cannot run out of slots before the byte budgets are exhausted.
pub(super) const SLOTS: usize = (LINE + EVENTS + CONTROL) / size_of::<Frame>() + 1;

pub(crate) struct Frame {
    bytes: Box<[u8]>,
    _budget: OwnedSemaphorePermit,
}

impl std::ops::Deref for Frame {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone)]
pub(super) struct Budget {
    data: Arc<Semaphore>,
    control: Arc<Semaphore>,
    events: Arc<Semaphore>,
    // Large read-only requests can otherwise each retain a full serialized
    // response while the pipe is backed up. Bound materialization separately.
    pub(super) history: Arc<Semaphore>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            data: Arc::new(Semaphore::new(LINE)),
            control: Arc::new(Semaphore::new(CONTROL)),
            events: Arc::new(Semaphore::new(EVENTS)),
            history: Arc::new(Semaphore::new(LINE / (2 * crate::pipe::MAX_TEXT))),
        }
    }
}

fn encode(frame: &Value) -> Result<Box<[u8]>, RpcError> {
    let mut bytes = serde_json::to_vec(frame)?;
    bytes.push(b'\n');
    if bytes.len() > LINE {
        return Err(RpcError::internal("Worker frame too large"));
    }
    Ok(bytes.into_boxed_slice())
}

fn cost(bytes: &[u8]) -> u32 {
    bytes.len().max(size_of::<Frame>()) as u32
}

impl Core {
    fn pipe_broken(&self) -> RpcError {
        self.failing.store(true, Ordering::Release);
        self.shutdown.notify_one();
        RpcError::internal("Worker output channel closed")
    }

    // Used from synchronous producers, including the pipe reader and event
    // callbacks under locks. Never park the thread or allocate a waiter here.
    pub(super) fn emit(&self, frame: Value) -> Result<(), RpcError> {
        let control = frame["kind"] != "text";
        self.try_output(frame, control)
    }

    pub(super) fn output_pressured(&self, len: usize) -> bool {
        self.output.data.available_permits() < 2 * len + crate::pipe::META
    }

    pub(super) fn try_output(&self, frame: Value, control: bool) -> Result<(), RpcError> {
        let bytes = encode(&frame)?;
        if self.tx.is_closed() {
            return Err(self.pipe_broken());
        }
        let size = cost(&bytes);
        let reservation = self
            .output
            .data
            .clone()
            .try_acquire_many_owned(size)
            .or_else(|e| {
                // Ordinary notifications never exhaust the terminal, cancel
                // and revocation reserve. Large terminal diagnostics may
                // spill into the event budget, not the reverse.
                if control
                    && size as usize <= crate::pipe::META
                    && let Ok(p) = self.output.control.clone().try_acquire_many_owned(size)
                {
                    return Ok(p);
                }
                if size as usize > EVENTS {
                    return Err(e);
                }
                self.output.events.clone().try_acquire_many_owned(size)
            })
            .map_err(|_| RpcError::internal("Worker output byte budget busy"))?;
        self.tx
            .try_send(Frame {
                bytes,
                _budget: reservation,
            })
            .map_err(|e| match e {
                mpsc::error::TrySendError::Closed(_) => self.pipe_broken(),
                mpsc::error::TrySendError::Full(_) => RpcError::internal("Worker output busy"),
            })
    }

    // Only called from already bounded request tasks, after releasing all
    // database, peer, and group locks. Closed pipes wake every pending sender.
    pub(super) async fn emit_wait(&self, frame: Value, control: bool) -> Result<(), RpcError> {
        let bytes = encode(&frame)?;
        drop(frame);
        let size = cost(&bytes);
        let reserved = if control && size as usize <= crate::pipe::META {
            self.output
                .control
                .clone()
                .try_acquire_many_owned(size)
                .ok()
        } else {
            None
        };
        let reservation = match reserved {
            Some(p) => p,
            None => tokio::select! {
                biased;
                _=self.tx.closed()=>return Err(self.pipe_broken()),
                p=self.output.data.clone().acquire_many_owned(size)=> p.map_err(|_|self.pipe_broken())?,
            },
        };
        self.tx
            .send(Frame {
                bytes,
                _budget: reservation,
            })
            .await
            .map_err(|_| self.pipe_broken())
    }

    pub(super) async fn flush_output(&self) -> Result<(), RpcError> {
        let permit = tokio::select! {
            _=self.tx.closed()=>return Err(self.pipe_broken()),
            p=self.output.control.clone().acquire_owned()=>p.map_err(|_|self.pipe_broken())?
        };
        self.tx
            .send(Frame {
                bytes: Box::default(),
                _budget: permit,
            })
            .await
            .map_err(|_| self.pipe_broken())
    }
}

// Dedicated blocking writer. The failure flag is independent of shutdown
// requests so a physical pipe failure can never be reported as a clean exit.
pub(super) fn drain(
    mut writer: impl Write,
    mut rx: mpsc::Receiver<Frame>,
    done: tokio::sync::oneshot::Sender<()>,
    failed: Arc<AtomicBool>,
    stop: Arc<Notify>,
) {
    while let Some(line) = rx.blocking_recv() {
        if line.is_empty() {
            let _ = done.send(());
            return;
        }
        if let Err(error) = writer.write_all(&line).and_then(|_| writer.flush()) {
            eprintln!("[rust-worker] output pipe write failed: {error}");
            break;
        }
    }
    failed.store(true, Ordering::Release);
    stop.notify_one();
}

// The periodic expiry task holds weak handles, not a Core keeping the
// application alive. Revocations use the same control reserve and FIFO.
impl Budget {
    pub(super) fn expire(&self, tx: &mpsc::Sender<Frame>, id: u64) -> bool {
        let Ok(bytes) = encode(&json!({"kind":"close","id":id,"code":4001,"reason":"renew"}))
        else {
            return false;
        };
        let Ok(reservation) = self.control.clone().try_acquire_many_owned(cost(&bytes)) else {
            return false;
        };
        tx.try_send(Frame {
            bytes,
            _budget: reservation,
        })
        .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    #[tokio::test]
    async fn runtime_transport_fifo_control_release_and_disconnect() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, mut rx) = fixture::with_pipe(&root);
        for seq in 0..320 {
            core.emit(json!({"kind":"text","seq":seq})).unwrap();
        }
        assert!(!core.failing.load(Ordering::Acquire));
        for seq in 0..320 {
            let received: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            assert_eq!(received["seq"], seq);
        }
        assert_eq!(core.output.data.available_permits(), LINE);
        let parked = core
            .output
            .data
            .clone()
            .acquire_many_owned(LINE as u32)
            .await
            .unwrap();
        let mut reply = Box::pin(core.emit_wait(json!({"kind":"text","text":"waiting"}), false));
        assert!(reply.as_mut().now_or_never().is_none());
        core.emit(json!({"kind":"execution.command","action":"cancel"}))
            .unwrap();
        core.emit_wait(json!({"kind":"text","text":"control"}), true)
            .await
            .unwrap();
        for _ in 0..2 {
            rx.try_recv().unwrap();
        }
        assert_eq!(core.output.control.available_permits(), CONTROL);
        drop(parked);
        reply.await.unwrap();
        let frame = rx.try_recv().unwrap();
        assert!(core.output.data.available_permits() < LINE);
        assert_eq!(
            serde_json::from_slice::<Value>(&frame).unwrap()["text"],
            "waiting"
        );
        drop(frame);
        assert_eq!(core.output.data.available_permits(), LINE);
        let _parked = core
            .output
            .data
            .clone()
            .acquire_many_owned(LINE as u32)
            .await
            .unwrap();
        let mut pending = Box::pin(core.emit_wait(json!({"kind":"text"}), false));
        assert!(pending.as_mut().now_or_never().is_none());
        drop(rx);
        assert!(pending.await.is_err());
        assert!(core.failing.load(Ordering::Acquire));
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runtime_transport_real_writer_failure_sets_failure_and_wakes_shutdown() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, rx) = fixture::with_pipe(&root);
        core.emit(json!({"kind":"text","id":3,"text":"first"}))
            .unwrap();
        let (done, mut flushed) = tokio::sync::oneshot::channel();
        // A full fixed-size writer must terminate rather than silently
        // discard a partially written line and claim a successful flush.
        let mut storage = [0u8; 3];
        drain(
            &mut storage[..],
            rx,
            done,
            core.failing.clone(),
            core.shutdown.clone(),
        );
        assert!(core.failing.load(Ordering::Acquire));
        assert!(core.shutdown.notified().now_or_never().is_some());
        assert!(flushed.try_recv().is_err());
        assert_eq!(core.output.data.available_permits(), LINE);
        assert!(core.tx.is_closed());
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn runtime_transport_busy_sync_notifications_preserve_deltas_and_terminal_order() {
        let root = std::env::temp_dir().join(new_id());
        std::fs::create_dir_all(&root).unwrap();
        let (core, mut rx) = fixture::with_pipe(&root);
        rpc::incoming(&core, json!({"kind":"open","id":1}));
        let _parked = core
            .output
            .data
            .clone()
            .acquire_many_owned(LINE as u32)
            .await
            .unwrap();
        let text = "🪐".repeat(16384);
        core.notify(
            "agent.event",
            json!({"sessionId":"s","type":"assistant.chunk","data":{"text":text}}),
        );
        core.notify(
            "agent.event",
            json!({"sessionId":"g","groupId":"g","type":"assistant.message",
            "data":{"seq":321,"id":"msg","content":text}}),
        );
        assert_eq!(core.output.control.available_permits(), CONTROL);
        let _events = core
            .output
            .events
            .clone()
            .acquire_many_owned(core.output.events.available_permits() as u32)
            .await
            .unwrap();
        core.notify(
            "agent.event",
            json!({"sessionId":"g","groupId":"g","type":"group.chain.completed",
            "data":{"triggerSeq":321,"status":"completed"}}),
        );
        core.notify_checked("workspace.show",json!({"target":"group","id":"g"})).unwrap();
        let _control=core.output.control.clone().acquire_many_owned(core.output.control.available_permits() as u32).await.unwrap();
        assert!(core.notify_checked("workspace.show",json!({"target":"group","id":"g"})).is_err());
        let mut take = || {
            let envelope: Value = serde_json::from_slice(&rx.try_recv().unwrap()).unwrap();
            serde_json::from_str::<Value>(envelope["text"].as_str().unwrap()).unwrap()["params"]
                .clone()
        };
        assert_eq!(take()["data"]["text"], text);
        let refresh = take();
        assert_eq!(refresh["type"], "group.step.changed");
        assert_eq!(refresh["data"]["seq"], 321);
        assert_eq!(refresh["data"]["id"], "msg");
        assert!(refresh["data"]["content"].is_null());
        assert_eq!(take()["type"], "group.chain.completed");
        assert_eq!(take()["target"], "group");
        assert!(rx.try_recv().is_err());
        assert!(!core.failing.load(Ordering::Acquire));
        drop(core);
        std::fs::remove_dir_all(root).unwrap();
    }
}
