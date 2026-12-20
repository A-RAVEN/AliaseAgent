use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch};

use crate::{codex_execution, gateway::Gateway, pipe::HostFrame};

const QUEUED_BYTES: usize = 64 * 1024 * 1024;
const EVENT_LIMIT: usize = 48 * 1024 * 1024;
const STREAM_WINDOW: usize = 8;
type Outstanding = Arc<Mutex<VecDeque<(u64, Arc<OwnedSemaphorePermit>)>>>;

pub struct Context {
    generation: String,
    sidecar: PathBuf,
}

impl Context {
    pub fn accepts(&self, hello: &crate::pipe::WorkerExecutionReady, profile: &str) -> bool {
        hello.version == 1 && hello.generation == self.generation && hello.profile == profile
    }

    #[cfg(test)]
    pub(crate) fn for_test(generation: &str) -> Self {
        Self {
            generation: generation.to_owned(),
            sidecar: PathBuf::new(),
        }
    }

    pub fn from_environment() -> io::Result<Option<Self>> {
        let Some(root) = std::env::var_os("ALIASAGENT_PROGRAM_ROOT").map(PathBuf::from) else {
            return Ok(None);
        };
        let generation = std::env::var("ALIASAGENT_LAUNCH_ID").unwrap_or_default();
        if !root.is_absolute() || generation.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            generation,
            sidecar: crate::sidecar_path::resolve(&root)?,
        }))
    }
}

pub enum ExecCommand {
    Action { action: String, payload: Value },
    Cancel,
}

struct Queued {
    command: ExecCommand,
    _budget: OwnedSemaphorePermit,
}
struct Sender {
    requests: mpsc::Sender<Queued>,
    cancel: watch::Sender<bool>,
    credits: Arc<Semaphore>,
    sequence: Arc<AtomicU64>,
    acknowledged: u64,
    outstanding: Outstanding,
}

pub struct ExecInput {
    requests: mpsc::Receiver<Queued>,
    cancel: watch::Receiver<bool>,
}

impl ExecInput {
    pub async fn recv(&mut self) -> Option<ExecCommand> {
        if *self.cancel.borrow() {
            return Some(ExecCommand::Cancel);
        }
        tokio::select! {
            biased;
            _ = self.cancel.changed() => Some(ExecCommand::Cancel),
            item = self.requests.recv() => item.map(|queued| queued.command),
        }
    }
}

#[derive(Clone)]
pub struct ExecSink {
    frames: mpsc::Sender<HostFrame>,
    generation: String,
    run: String,
    sequence: Arc<AtomicU64>,
    credits: Arc<Semaphore>,
    cancelled: watch::Receiver<bool>,
    bytes: Arc<Semaphore>,
    outstanding: Outstanding,
}

impl ExecSink {
    pub async fn emit(&self, event: Value) -> Result<(), &'static str> {
        let size = encoded_size(&event);
        if size > EVENT_LIMIT {
            return Err("execution_event_too_large");
        }
        let terminal = matches!(
            event.get("kind").and_then(Value::as_str),
            Some("complete" | "error")
        );
        let mut cancelled = self.cancelled.clone();
        let mut budget = None;
        let mut credit = None;
        if !terminal {
            if *cancelled.borrow() {
                return Err("cancelled");
            }
            credit = Some(tokio::select! {
                biased;
                _ = self.frames.closed() => return Err("worker_disconnected"),
                _ = cancelled.changed() => return Err("cancelled"),
                credit = self.credits.acquire() => credit.map_err(|_| "worker_disconnected")?,
            });
            tokio::select! {
                biased;
                _ = self.frames.closed() => return Err("worker_disconnected"),
                _ = cancelled.changed() => return Err("cancelled"),
                memory = self.bytes.clone().acquire_many_owned(size as u32) => {
                    budget = Some(Arc::new(memory.map_err(|_| "worker_disconnected")?));
                }
            }
        }
        let reservation = if terminal {
            self.frames.reserve().await
        } else {
            tokio::select! {
                biased;
                _ = cancelled.changed() => return Err("cancelled"),
                permit = self.frames.reserve() => permit,
            }
        };
        let permit = match reservation {
            Ok(permit) => permit,
            Err(_) => {
                if terminal {
                    self.outstanding.lock().unwrap().clear();
                }
                return Err("worker_disconnected");
            }
        };
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        if let Some(ref memory) = budget {
            self.outstanding
                .lock()
                .unwrap()
                .push_back((sequence, memory.clone()));
        }
        if let Some(credit) = credit {
            credit.forget();
        }
        permit.send(HostFrame::ExecutionEvent {
            generation: self.generation.clone(),
            run: self.run.clone(),
            sequence,
            event,
            _budget: budget,
        });
        if terminal {
            // The worker stops acknowledging this run after terminal delivery.
            // Frames still in the pipe retain their own byte permits.
            self.outstanding.lock().unwrap().clear();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "execution_pressure_tests.rs"]
mod pressure_tests;

fn encoded_size(value: &Value) -> usize {
    struct Counter(usize);
    impl io::Write for Counter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0 = self.0.saturating_add(buf.len());
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Counter(0);
    serde_json::to_writer(&mut count, value).expect("JSON value serialization");
    count.0
}

pub struct Executions {
    context: Option<Context>,
    last_start: u64,
    warned_generation: bool,
    active: HashMap<String, Sender>,
    frames: mpsc::Sender<HostFrame>,
    bytes: Arc<Semaphore>,
    outbound_bytes: Arc<Semaphore>,
}

impl Executions {
    pub fn new(context: Option<Context>, frames: mpsc::Sender<HostFrame>) -> Self {
        Self {
            context,
            last_start: 0,
            warned_generation: false,
            active: HashMap::new(),
            frames,
            bytes: Arc::new(Semaphore::new(QUEUED_BYTES)),
            outbound_bytes: Arc::new(Semaphore::new(QUEUED_BYTES)),
        }
    }

    pub fn command(
        &mut self,
        generation: String,
        run: String,
        action: String,
        payload: Value,
    ) -> io::Result<()> {
        let Some(context) = self.context.as_ref().filter(|c| c.generation == generation) else {
            if !self.warned_generation {
                eprintln!("[rust-core] execution command discarded: inactive generation");
                self.warned_generation = true;
            }
            return Ok(());
        };
        // Parked chains have released their run. Only the current worker can
        // retire a pause, independently of admission for new executions.
        if run == "0" && action == "discard_group_pause" {
            return crate::group_execution::discard_parked(&payload).map_err(io::Error::other);
        }
        let Ok(number) = run.parse::<u64>() else {
            return Ok(());
        };
        if number == 0 || run != number.to_string() || action.len() > 40 {
            return Ok(());
        }
        self.active.retain(|_, sender| !sender.requests.is_closed());
        if action != "start" {
            // A cancellation can cross a terminal reply already in flight.
            if let Some(sender) = self.active.get_mut(&run) {
                if action == "cancel" {
                    sender.cancel.send_replace(true);
                } else if action == "ack" {
                    if let Some(sequence) = payload["sequence"].as_u64()
                        && sequence > sender.acknowledged
                        && sequence < sender.sequence.load(Ordering::Relaxed)
                    {
                        sender
                            .credits
                            .add_permits((sequence - sender.acknowledged) as usize);
                        sender.acknowledged = sequence;
                        sender
                            .outstanding
                            .lock()
                            .unwrap()
                            .retain(|(seq, _)| *seq > sequence);
                    }
                } else {
                    let size = encoded_size(&payload);
                    let permit = self
                        .bytes
                        .clone()
                        .try_acquire_many_owned(size.min(u32::MAX as usize) as u32);
                    let sent = permit.ok().is_some_and(|p| {
                        sender
                            .requests
                            .try_send(Queued {
                                command: ExecCommand::Action { action, payload },
                                _budget: p,
                            })
                            .is_ok()
                    });
                    if !sent {
                        sender.cancel.send_replace(true);
                    }
                }
            }
            return Ok(());
        }
        if number <= self.last_start {
            return Ok(());
        }
        self.last_start = number;
        let size = encoded_size(&payload);
        let permit = self
            .bytes
            .clone()
            .try_acquire_many_owned(size.min(u32::MAX as usize) as u32);
        // A group chain may own many child runs. Admission follows queued bytes.
        if permit.is_err() {
            return self
                .frames
                .try_send(HostFrame::ExecutionEvent {
                    generation,
                    run,
                    sequence: 1,
                    event: json!({"kind":"error","code":"execution_busy"}),
                    _budget: None,
                })
                .map_err(|_| io::Error::other("execution response pipe saturated"));
        }
        let permit = permit.expect("execution was admitted");
        let (tx, rx) = mpsc::channel(16);
        let (cancel, observer) = watch::channel(false);
        let sequence = Arc::new(AtomicU64::new(1));
        let credits = Arc::new(Semaphore::new(STREAM_WINDOW));
        let outstanding = Arc::new(Mutex::new(VecDeque::new()));
        let sink = ExecSink {
            frames: self.frames.clone(),
            generation,
            run: run.clone(),
            sequence: sequence.clone(),
            credits: credits.clone(),
            cancelled: observer.clone(),
            bytes: self.outbound_bytes.clone(),
            outstanding: outstanding.clone(),
        };
        self.active.insert(
            run,
            Sender {
                requests: tx,
                cancel,
                sequence,
                credits,
                acknowledged: 0,
                outstanding,
            },
        );
        let commands = ExecInput {
            requests: rx,
            cancel: observer,
        };
        let sidecar = context.sidecar.clone();
        tokio::spawn(async move {
            let mut envelope = payload;
            let operation = envelope
                .get("operation")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let data = envelope
                .get_mut("arguments")
                .map(Value::take)
                .unwrap_or(Value::Null);
            drop(permit);
            let result = match operation.as_str() {
                "antigravity.acp" => crate::antigravity_execution::run(data, commands, sink.clone()).await,
                "codex.appServer" => codex_execution::run(data, commands, sink.clone()).await,
                "gateway.turn" => gateway_turn(sidecar, data, commands, &sink).await,
                "group.chain" => crate::group_execution::run(data, commands, sink.clone()).await,
                "compaction.decide" | "compaction.publish" => {
                    crate::compaction_execution::run(
                        operation == "compaction.publish",
                        data,
                        commands,
                        &sink,
                        &sink.run,
                    )
                    .await
                }
                _ => Err("unknown_execution_operation"),
            };
            let terminal = match result {
                Ok(()) => json!({"kind":"complete"}),
                Err(code) => json!({"kind":"error","code":code}),
            };
            let _ = sink.emit(terminal).await;
        });
        Ok(())
    }
}

pub(crate) fn truncated(reason: &str) -> bool {
    matches!(reason, "max_tokens" | "length" | "model_context_window_exceeded" | "max_output_tokens")
}

async fn gateway_turn(
    sidecar: PathBuf,
    mut projection: Value,
    mut commands: ExecInput,
    sink: &ExecSink,
) -> Result<(), &'static str> {
    let gateway = Gateway::open(&sidecar).map_err(|_| "gateway_load_failed")?;
    let parallel = projection["parallelMax"].as_u64().unwrap_or(0) as usize;
    let read_only: HashSet<String> = serde_json::from_value(projection["readOnlyTools"].clone())
        .map_err(|_| "invalid_tool_policy")?;
    let mut round = 0_u64;
    loop {
        let request: crate::gateway::GatewayRequest =
            serde_json::from_value(projection).map_err(|_| "invalid_model_request")?;
        let tools: Vec<Value> = serde_json::from_str(request.tools_json.as_deref().unwrap_or("[]"))
            .map_err(|_| "invalid_tool_catalog")?;
        let allowed: HashSet<String> = tools
            .iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect();
        let mut call = gateway.start(request).map_err(|_| "gateway_start_failed")?;
        eprintln!(
            "[rust-core] host_execution=v1 gateway_model_started run={}",
            sink.run
        );
        let mut names = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        loop {
            tokio::select! {
                biased;
                command = commands.recv() => {
                    call.cancel();
                    return match command { None | Some(ExecCommand::Cancel) => Err("cancelled"), _ => Err("unexpected_execution_command") };
                }
                event = call.next() => {
                    let mut value = serde_json::to_value(event.ok_or("gateway_missing_terminal")?).map_err(|_| "gateway_event_invalid")?;
                    let kind = value["kind"].as_str().ok_or("gateway_event_invalid")?;
                    let done = kind == "done";
                    if kind == "toolCall" {
                        let (id, name, json) = validate_tool_call(
                            value["json"].as_str().ok_or("invalid_tool_call")?, round, &seen, &allowed,
                        )?;
                        seen.insert(id.clone());
                        ids.push(id);
                        names.push(name);
                        value["json"] = Value::String(json);
                    }
                    if done && value["code"] == 0 && value["stopReason"].as_str().is_some_and(truncated) {
                        value["code"] = json!(-1);
                        value["error"] = json!("model_output_truncated");
                    }
                    let success = value["code"].as_i64() == Some(0);
                    sink.emit(value).await?;
                    if done {
                        if names.is_empty() || !success { return Ok(()); }
                        break;
                    }
                }
            }
        }
        let groups = plan_tool_groups(&names, &read_only, parallel);
        let Some(next) = dispatch_gateway_tools(round, &ids, &groups, &mut commands, sink).await?
        else {
            return Ok(());
        };
        projection = next;
        round += 1;
    }
}

async fn dispatch_gateway_tools(
    round: u64,
    ids: &[String],
    groups: &[(usize, usize)],
    commands: &mut ExecInput,
    sink: &ExecSink,
) -> Result<Option<Value>, &'static str> {
    for &(start, end) in groups {
        let expected = json!({ "round": round, "ids": &ids[start..end] });
        sink.emit(json!({
            "kind": "dispatchTools", "round": round, "start": start, "ids": &ids[start..end],
        }))
        .await?;
        let actual = gateway_command(commands, "toolResults").await?;
        if actual != expected {
            return Err("unexpected_tool_results");
        }
    }

    sink.emit(json!({ "kind": "persistTools", "round": round }))
        .await?;
    let persisted = gateway_command(commands, "toolsPersisted").await?;
    if persisted["round"].as_u64() != Some(round) {
        return Err("unexpected_tool_commit");
    }
    match persisted["budgetRemaining"].as_bool() {
        Some(true) => {}
        Some(false) => {
            sink.emit(json!({ "kind": "toolBudgetReached", "round": round }))
                .await?;
            return Ok(None);
        }
        None => return Err("unexpected_tool_commit"),
    }
    sink.emit(json!({ "kind": "nextProjection", "round": round }))
        .await?;
    gateway_command(commands, "projection").await.map(Some)
}

async fn gateway_command(commands: &mut ExecInput, expected: &str) -> Result<Value, &'static str> {
    match commands.recv().await {
        Some(ExecCommand::Action { action, payload }) if action == expected => Ok(payload),
        None | Some(ExecCommand::Cancel) => Err("cancelled"),
        _ => Err("unexpected_execution_command"),
    }
}

fn validate_tool_call(
    raw: &str,
    round: u64,
    prior_ids: &HashSet<String>,
    allowed: &HashSet<String>,
) -> Result<(String, String, String), &'static str> {
    let mut tool: Value = serde_json::from_str(raw).map_err(|_| "invalid_tool_call")?;
    let name = tool["name"].as_str().ok_or("invalid_tool_call")?.to_owned();
    if !allowed.contains(&name) {
        return Err("tool_not_authorized");
    }
    if !tool["input"].is_null() && !tool["input"].is_object() {
        return Err("invalid_tool_call");
    }
    let id = match &tool["id"] {
        Value::Null => format!("tool_{}_{}", round, prior_ids.len()),
        Value::String(id) if !id.trim().is_empty() => id.clone(),
        _ => return Err("invalid_tool_call"),
    };
    if prior_ids.contains(&id) {
        return Err("duplicate_tool_call");
    }
    tool["id"] = Value::String(id.clone());
    Ok((id, name, tool.to_string()))
}

pub(crate) fn plan_tool_groups(
    names: &[String],
    read_only: &HashSet<String>,
    parallel: usize,
) -> Vec<(usize, usize)> {
    let mut groups = Vec::new();
    let mut start = 0;
    while start < names.len() {
        let mut end = start + 1;
        if read_only.contains(&names[start]) {
            while end < names.len()
                && (parallel == 0 || end - start < parallel)
                && read_only.contains(&names[end])
            {
                end += 1;
            }
        }
        groups.push((start, end));
        start = end;
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn generation_and_run_ids_isolate_stale_commands() {
        let (tx, mut rx) = mpsc::channel(8);
        let mut service = Executions::new(Some(Context::for_test("current")), tx);
        for (generation, run) in [
            ("expired", "2"),
            ("current", "01"),
            ("current", "0"),
            ("current", "2"),
            ("current", "2"),
            ("current", "1"),
            ("current", "3"),
        ] {
            service
                .command(generation.into(), run.into(), "start".into(), Value::Null)
                .unwrap();
        }
        let mut completed = Vec::new();
        for _ in 0..2 {
            let frame = rx.recv().await.unwrap();
            let HostFrame::ExecutionEvent {
                generation,
                run,
                sequence,
                event,
                ..
            } = frame
            else {
                panic!("expected an execution event");
            };
            assert_eq!(generation, "current");
            assert_eq!(sequence, 1);
            assert_eq!(event["code"], "unknown_execution_operation");
            completed.push(run);
        }
        completed.sort();
        assert_eq!(completed, ["2", "3"]);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn tool_dispatch_rejects_invalid_and_duplicate_calls() {
        let allowed = HashSet::from(["read_file".to_owned()]);
        let prior: HashSet<_> = (0..1024).map(|n| n.to_string()).collect();
        let raw = json!({"name":"read_file","id":"a".repeat(513),"input":{}}).to_string();
        assert!(validate_tool_call(&raw, 4, &prior, &allowed).is_ok());
        let ids = HashSet::from(["seen".to_owned()]);
        for (raw, error) in [
            (
                r#"{"name":"read_file","id":"new","input":[]}"#,
                "invalid_tool_call",
            ),
            (
                r#"{"name":"read_file","id":7,"input":{}}"#,
                "invalid_tool_call",
            ),
            (
                r#"{"name":"read_file","id":"seen","input":{}}"#,
                "duplicate_tool_call",
            ),
            (
                r#"{"name":"edit_file","id":"new","input":{}}"#,
                "tool_not_authorized",
            ),
        ] {
            assert_eq!(validate_tool_call(raw, 4, &ids, &allowed), Err(error));
        }
        let (id, name, raw) =
            validate_tool_call(r#"{"name":"read_file","input":{}}"#, 4, &ids, &allowed).unwrap();
        assert_eq!((id.as_str(), name.as_str()), ("tool_4_1", "read_file"));
        assert_eq!(serde_json::from_str::<Value>(&raw).unwrap()["id"], id);
    }

    #[tokio::test]
    async fn gateway_dispatch_requires_ordered_results_and_a_persistence_ack() {
        for repeat_result in [false, true] {
            let (frames, mut events) = mpsc::channel(8);
            let (requests, request_reader) = mpsc::channel(8);
            let (_cancel, cancelled) = watch::channel(false);
            let bytes = Arc::new(Semaphore::new(8192));
            let sink = ExecSink {
                frames,
                generation: "test".to_owned(),
                run: "1".to_owned(),
                sequence: Arc::new(AtomicU64::new(1)),
                credits: Arc::new(Semaphore::new(STREAM_WINDOW)),
                cancelled: cancelled.clone(),
                bytes: bytes.clone(),
                outstanding: Arc::default(),
            };
            let dispatch = tokio::spawn(async move {
                let mut input = ExecInput {
                    requests: request_reader,
                    cancel: cancelled,
                };
                let ids = ["first", "second", "write"].map(String::from);
                dispatch_gateway_tools(7, &ids, &[(0, 2), (2, 3)], &mut input, &sink).await
            });
            let next_event = |frame| match frame {
                Some(HostFrame::ExecutionEvent { event, .. }) => event,
                _ => panic!("expected a dispatch event"),
            };
            let send = |action: &str, payload| {
                requests
                    .try_send(Queued {
                        command: ExecCommand::Action {
                            action: action.to_owned(),
                            payload,
                        },
                        _budget: bytes.clone().try_acquire_owned().unwrap(),
                    })
                    .unwrap_or_else(|_| panic!("failed to queue command"));
            };
            assert_eq!(
                next_event(events.recv().await)["ids"],
                json!(["first", "second"])
            );
            assert!(events.try_recv().is_err());
            let first = json!({"round":7,"ids":["first","second"]});
            send("toolResults", first.clone());
            assert_eq!(next_event(events.recv().await)["ids"], json!(["write"]));
            if repeat_result {
                send("toolResults", first);
                assert_eq!(dispatch.await.unwrap(), Err("unexpected_tool_results"));
                assert!(events.try_recv().is_err());
                continue;
            }
            send("toolResults", json!({"round":7,"ids":["write"]}));
            assert_eq!(next_event(events.recv().await)["kind"], "persistTools");
            assert!(events.try_recv().is_err());
            send("toolsPersisted", json!({"round":7,"budgetRemaining":true}));
            assert_eq!(next_event(events.recv().await)["kind"], "nextProjection");
            let projection = json!({"model":"synthetic"});
            send("projection", projection.clone());
            assert_eq!(dispatch.await.unwrap(), Ok(Some(projection)));
        }
    }

    #[test]
    fn ordered_read_batches_never_cross_writes() {
        let names = ["read", "read", "read", "edit", "read", "edit", "edit"].map(String::from);
        let read = HashSet::from(["read".to_owned()]);
        assert_eq!(
            plan_tool_groups(&names, &read, 2),
            vec![(0, 2), (2, 3), (3, 4), (4, 5), (5, 6), (6, 7)]
        );
        assert_eq!(
            plan_tool_groups(&names, &read, 0),
            vec![(0, 3), (3, 4), (4, 5), (5, 6), (6, 7)]
        );
    }
}
