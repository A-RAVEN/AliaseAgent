//! Native business worker for the generation-bound, inherited Rust host pipe.
mod chat;
mod desktop;
#[cfg(test)]
mod fixture;
mod health;
mod isolation;
mod mcp;
mod mobile;
mod output;
mod resources;
mod rpc;
mod store;
mod tools;
mod workspace;
mod video;
mod audio;
mod editing;
mod audio_outputs;
mod transcription;
mod music;
mod video_jobs;

use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc};

#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}
pub type RpcResult = Result<Value, RpcError>;
impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::new(-32602, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(-32603, msg)
    }
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
    fn wire(&self) -> Value {
        let mut v = json!({"code":self.code,"message":self.message});
        if let Some(data) = &self.data {
            v["data"] = data.clone();
        }
        v
    }
}
impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}
impl std::error::Error for RpcError {}
impl From<io::Error> for RpcError {
    fn from(e: io::Error) -> Self {
        Self::internal(e.to_string())
    }
}
impl From<rusqlite::Error> for RpcError {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal(e.to_string())
    }
}
impl From<serde_json::Error> for RpcError {
    fn from(e: serde_json::Error) -> Self {
        Self::invalid(e.to_string())
    }
}
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

struct Peer {
    participant: Option<chat::independent::Channel>,
    workspace: Option<workspace::Window>,
    compact: bool,
    device: Option<String>,
    pending: Arc<tokio::sync::Semaphore>,
}
type Reply = (u64, Value);
#[derive(Default)]
struct Runs {
    serial: u64,
    by_id: HashMap<String, mpsc::Sender<Reply>>,
}

#[derive(Clone)]
pub struct Core {
    pub root: PathBuf,
    pub config: PathBuf,
    pub program: PathBuf,
    pub sidecar: PathBuf,
    health: health::Health,
    desktop: std::sync::Weak<desktop::Attachment>,
    pub profile: String,
    pub db: Arc<Mutex<rusqlite::Connection>>,
    pub config_guard: Arc<Mutex<Option<Value>>>,
    generation: String,
    port: u16,
    busy: Arc<Mutex<HashSet<String>>>,
    peers: Arc<Mutex<HashMap<u64, Peer>>>,
    tx: mpsc::Sender<output::Frame>,
    output: output::Budget,
    stalled: Arc<Mutex<Option<tokio::time::Instant>>>,
    shutdown: Arc<Notify>,
    failing: Arc<AtomicBool>,
    runs: Arc<Mutex<Runs>>,
    mobile: Arc<mobile::State>,
    resources: Arc<resources::State>,
    codex_auth: Arc<chat::external::auth::Account>,
    contexts: Arc<Mutex<tools::contexts::State>>,
}
impl Core {
    async fn wait_for_debug_stall(&self) {
        loop {
            let end = *self.stalled.lock().unwrap();
            let Some(deadline) = end.filter(|d| *d > tokio::time::Instant::now()) else {
                return;
            };
            tokio::time::sleep_until(deadline).await;
        }
    }
    fn send(&self, id: u64, text: &str) {
        if !self.try_text(id, text, crate::pipe::MAX_TEXT) {
            eprintln!(
                "[rust-worker] notification exceeds frame limit peer={id} bytes={}",
                text.len()
            );
        }
    }
    fn try_text(&self, id: u64, text: &str, limit: usize) -> bool {
        if text.len() > limit || !crate::pipe::fits_text_frame(text) {
            return false;
        }
        self.send_text(id, text, true);
        true
    }
    fn send_text(&self, id:u64, text:&str, control:bool) {
        if let Err(error) = self.try_output(json!({"kind":"text","id":id,"text":text}), control) {
            // Both byte budgets are exhausted. Do not present a stream with
            // silent gaps. Reconcile accepted sends on reconnect by receipt.
            eprintln!("[rust-worker] peer={id} output error: {error}");
            let _=self.emit(json!({"kind":"close","id":id,"code":1013,"reason":"refresh required"}));
        }
    }
    async fn reply(&self, id: u64, key: &Value, text: &str, control: bool) {
        if text.len() > crate::pipe::MAX_TEXT || !crate::pipe::fits_text_frame(text) {
            return self.reply_bounded(id, key, text, crate::pipe::MAX_TEXT);
        }
        let _ = self.emit_wait(json!({"kind":"text","id":id,"text":text}),control).await;
    }
    fn reply_bounded(&self, id: u64, key: &Value, text: &str, limit: usize) {
        if self.try_text(id, text, limit) {
            return;
        }
        eprintln!(
            "[rust-worker] response exceeds frame limit peer={id} bytes={} limit={limit}",
            text.len()
        );
        let error=json!({"jsonrpc":"2.0","id":key,"error":{"code":-32603,
            "message":"Response too large","data":{"reason":"response_too_large","maxBytes":limit}}}).to_string();
        if !self.try_text(id, &error, limit) {
            // The request ID alone may consume almost an entire frame.
            let small =
                json!({"jsonrpc":"2.0","id":key,"error":{"code":-32603,"message":"Too large"}})
                    .to_string();
            if !self.try_text(id, &small, limit) {
                self.send(id,r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Request ID too large"}}"#);
            }
        }
    }
    pub fn notify(&self, method: &str, params: Value) {
        let _=self.notify_checked(method,params);
    }
    fn notify_checked(&self,method:&str,params:Value)->Result<(),RpcError>{
        let full = json!({"jsonrpc":"2.0","method":method,"params":params}).to_string();
        let mut compact = None;
        let peers = self.peers.lock().unwrap();
        for (&id, peer) in peers.iter() {
            if peer.participant.is_some(){continue}
            if let Some(device) = &peer.device {
                // Only the isolated pairing fixture may mirror a local CLI
                // workspace selection. Mobile callers cannot issue workspace.show.
                let fixture_group = cfg!(feature = "mobile-fixture")
                    && self.profile == "test"
                    && method == "workspace.show"
                    && matches!(params["target"].as_str(), Some("group" | "compactionTemplate" | "mobileAccess"));
                if !(method == "agent.event" || fixture_group) || !self.mobile.valid(device) {
                    continue;
                }
            }
            let text = if peer.compact && method == "agent.event" {
                compact.get_or_insert_with(|| {
                    json!({"jsonrpc":"2.0","method":method,"params":rpc::compact(&params)})
                        .to_string()
                }).as_str()
            } else {
                full.as_str()
            };
            if method=="workspace.show" {
                self.workspace_output(id,text)?;
                continue;
            }
            let kind = params["type"].as_str().unwrap_or_default();
            let oversized = text.len() > crate::pipe::MAX_TEXT || !crate::pipe::fits_text_frame(text);
            if (oversized || self.output_pressured(text.len()))
                && method == "agent.event" && params["groupId"].is_string()
                && matches!(kind, "assistant.message" | "user.message")
                && params["data"]["id"].is_string() && params["data"]["seq"].is_i64()
            {
                // Only committed group rows can be replaced by an existing
                // reload event, carrying the stable row id and sequence.
                let reload=json!({"jsonrpc":"2.0","method":method,"params":{
                    "type":"group.step.changed","sessionId":params["sessionId"],
                    "groupId":params["groupId"],"memberId":params["memberId"],
                    "data":{"id":params["data"]["id"],"seq":params["data"]["seq"]}
                }}).to_string();
                self.send_text(id,&reload,false);
            } else if oversized {
                // Reuse the normal detail reference when available.
                let fallback=json!({"jsonrpc":"2.0","method":method,"params":rpc::compact(&params)}).to_string();
                self.send(id,&fallback);
            } else {
                let terminal=matches!(kind, "turn.completed" | "turn.failed" | "turn.cancelled"
                    | "group.chain.completed" | "command.settled");
                self.send_text(id,text,terminal);
            }
        }
        Ok(())
    }
    fn workspace_output(&self,id:u64,text:&str)->Result<(),RpcError>{
        if !crate::pipe::fits_text_frame(text){return Err(RpcError::invalid("工作区请求超过传输容量"))}
        self.try_output(json!({"kind":"text","id":id,"text":text}),true)
            .map_err(|_|RpcError::internal("工作区连接繁忙，请稍后重试"))
    }
    pub fn is_busy(&self, id: &str) -> bool {
        self.busy.lock().unwrap().contains(id)
    }
    pub fn set_busy(&self, id: &str, busy: bool) {
        let mut set = self.busy.lock().unwrap();
        if busy {
            set.insert(id.to_owned());
        } else {
            set.remove(id);
        }
    }
    fn command(&self, run: &str, action: &str, payload: Value) -> Result<(), RpcError> {
        self.emit(
            json!({"kind":"execution.command","generation":self.generation,
            "run":run,"action":action,"payload":payload}),
        )
    }
    pub fn start(&self, operation: &str, args: Value) -> Result<Run, RpcError> {
        let mut runs = self.runs.lock().unwrap();
        runs.serial += 1;
        let id = runs.serial.to_string();
        let (tx, rx) = mpsc::channel(10);
        self.command(
            &id,
            "start",
            json!({"operation":operation,"arguments":args}),
        )?;
        runs.by_id.insert(id.clone(), tx);
        Ok(Run {
            core: self.clone(),
            id,
            rx,
            sequence: 0,
            ended: AtomicBool::new(false),
        })
    }
    fn event(&self, mut frame: Value) {
        if frame["generation"] != self.generation {
            return;
        }
        let Some(id) = frame["run"].as_str().map(str::to_owned) else {
            return;
        };
        let seq = frame["sequence"].as_u64().unwrap_or(0);
        let mut runs = self.runs.lock().unwrap();
        let Some(tx) = runs.by_id.get(&id) else {
            return;
        };
        if tx.try_send((seq, frame["event"].take())).is_err() {
            runs.by_id.remove(&id);
            let _ = self.command(&id, "cancel", json!({}));
        }
    }
}

pub struct Run {
    core: Core,
    id: String,
    rx: mpsc::Receiver<Reply>,
    sequence: u64,
    ended: AtomicBool,
}
impl Run {
    pub async fn next(&mut self) -> Result<Option<Value>, RpcError> {
        if self.ended.load(Ordering::Acquire) {
            return Ok(None);
        }
        let (seq, event) = self
            .rx
            .recv()
            .await
            .ok_or_else(|| RpcError::internal("Host disconnected"))?;
        self.sequence += 1;
        if seq != self.sequence {
            self.cancel();
            return Err(RpcError::internal("Invalid host sequence"));
        }
        match event["kind"].as_str() {
            Some("complete" | "error") => {
                self.ended.store(true, Ordering::Release);
                self.core.runs.lock().unwrap().by_id.remove(&self.id);
                if event["kind"] == "error" {
                    Err(RpcError::internal(
                        event["code"].as_str().unwrap_or("execution_failed"),
                    ))
                } else {
                    Ok(None)
                }
            }
            Some(_) => {
                self.send("ack", json!({"sequence":seq}))?;
                Ok(Some(event))
            }
            None => Err(RpcError::internal("Malformed execution event")),
        }
    }
    pub fn send(&self, action: &str, payload: Value) -> Result<(), RpcError> {
        if self.ended.load(Ordering::Acquire) {
            return Err(RpcError::internal("Execution ended"));
        }
        self.core.command(&self.id, action, payload)
    }
    pub fn cancel(&self) {
        if !self.ended.swap(true, Ordering::AcqRel) {
            self.core.runs.lock().unwrap().by_id.remove(&self.id);
            let _ = self.core.command(&self.id, "cancel", json!({}));
        }
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn identity(args: Vec<OsString>) -> io::Result<(PathBuf, PathBuf, PathBuf, String, String, u16)> {
    let invalid = || io::Error::other("Missing or inconsistent native process identity");
    let setting = |key: &str| {
        env::var(key)
            .ok()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)
    };
    let root = PathBuf::from(setting("ALIASAGENT_DATA_ROOT")?);
    let program = PathBuf::from(setting("ALIASAGENT_PROGRAM_ROOT")?);
    let profile = setting("ALIASAGENT_PROFILE")?;
    let generation = setting("ALIASAGENT_LAUNCH_ID")?;
    let port: u16 = setting("ALIASAGENT_PIPE_PORT")?
        .parse()
        .map_err(|_| invalid())?;
    if setting("ALIASAGENT_PIPE_WORKER")? != "1"
        || setting("ALIASAGENT_EXECUTION_VERSION")? != "1"
        || !matches!(profile.as_str(), "daily" | "dev" | "test")
        || port == 0
        || !root.is_absolute()
        || !program.is_absolute()
        || args.len() % 2 != 0
    {
        return Err(invalid());
    }
    let mut expected = HashMap::from([
        ("--profile", PathBuf::from(&profile)),
        ("--lock", root.join("core.lock")),
        ("--web-root", program.join("web").join("dist")),
        ("--port", PathBuf::from(port.to_string())),
    ]);
    let mut config = None;
    for pair in args.chunks_exact(2) {
        let key = pair[0].to_str().ok_or_else(invalid)?;
        if key == "--data-root" && Path::new(&pair[1]) == root {
            continue;
        }
        if key == "--config" && config.is_none() {
            config = Some(PathBuf::from(&pair[1]));
            continue;
        }
        let want = expected.remove(key).ok_or_else(invalid)?;
        let got = Path::new(&pair[1]);
        if want != got && (!want.exists() || fs::canonicalize(&want)? != fs::canonicalize(got)?) {
            return Err(invalid());
        }
    }
    if !expected.is_empty() {
        return Err(invalid());
    }
    let config = config.ok_or_else(invalid)?;
    let home = env::home_dir().ok_or_else(|| io::Error::other("Cannot locate profile home"))?;
    isolation::prepare(&root, &program, &config, &profile, &home)?;
    Ok((root, program, config, profile, generation, port))
}
fn lock_root(root: &Path, profile: &str) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("core.lock"))?;
    file.try_lock()
        .map_err(|e| io::Error::other(format!("Data root already locked: {e}")))?;
    if profile != "daily" {
        isolation::single_link(&file, &root.join("core.lock"))?;
    }
    file.set_len(0)?;
    writeln!(file, "{}", std::process::id())?;
    file.sync_data()?;
    Ok(file)
}
fn heartbeat(core: &Core) {
    let core = core.clone();
    let ms = core.health.heartbeat_ms;
    tokio::spawn(async move {
        let mut seq = 0u64;
        let mut failed = false;
        loop {
            core.wait_for_debug_stall().await;
            seq += 1;
            let beat = json!({"seq":seq,"pid":std::process::id(),"at":chrono::Utc::now().to_rfc3339(),"interval_ms":ms});
            let result = fs::write(core.root.join("core.heartbeat"), beat.to_string());
            if result.is_err() && !failed {
                eprintln!(
                    "[rust-worker] heartbeat write failed: {:?}",
                    result.as_ref().err()
                );
            }
            failed = result.is_err();
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    });
}

fn build_core(root:PathBuf,program:PathBuf,config:PathBuf,profile:String,generation:String,port:u16,
    db:rusqlite::Connection,tx:mpsc::Sender<output::Frame>,desktop:std::sync::Weak<desktop::Attachment>)->io::Result<Core>{
    Ok(Core {
        desktop,
        health: health::Health::read(
            &fs::read(&config)
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default(),
        ),
        sidecar: crate::sidecar_path::resolve(&program)?,
        root,
        program,
        profile,
        config,
        generation,
        port,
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
    })
}

#[cfg(all(windows, debug_assertions, feature="legacy-maintenance"))]
pub fn maintain_legacy(action: &str) -> Result<Value,RpcError> {
    use rusqlite::{Connection,OpenFlags};
    let refuse=||RpcError::invalid("仅限本仓库开发版的已冻结数据，拒绝本次维护");
    let apply=match action {"preview"=>false, "clear-frozen"=>true,_=>return Err(refuse())};
    let expected=if apply{
        let mut line=String::new();
        io::stdin().read_line(&mut line)?;
        let id=line.trim();
        if id.len()!=64 || !id.bytes().all(|c|c.is_ascii_hexdigit()) {return Err(refuse())}
        Some(id.to_owned())
    }else{None};
    let program=Path::new(env!("CARGO_MANIFEST_DIR")).parent().and_then(Path::parent).ok_or_else(refuse)?.to_owned();
    let host=program.join("rust/core-host/target/debug/aliasagent-core.exe");
    if env::current_exe()?.canonicalize()?!=host.canonicalize()? || program.join("release-manifest.json").try_exists()? ||
       !program.join("shell/dist/AliasAgent.Desktop.exe").is_file() || env::var_os("ALIASAGENT_PROFILE").is_some_and(|p|p!="dev"){
        return Err(refuse())
    }
    let home=env::home_dir().ok_or_else(refuse)?;
    let root=home.join(".aliasagent-dev");
    let config=root.join("config.json");
    let path=root.join("aliasagent.db");
    if !path.is_file() || !config.is_file() || !root.join("core.lock").is_file() ||
       env::var_os("USERPROFILE").map(PathBuf::from)!=Some(home.clone()){return Err(refuse())}
    isolation::prepare(&root,&program,&config,"dev",&home)?;
    let lock=OpenOptions::new().read(true).write(true).open(root.join("core.lock"))?;
    isolation::single_link(&lock,&root.join("core.lock"))?;
    lock.try_lock().map_err(|_|RpcError::invalid("开发版仍在运行，未做任何更改"))?;
    let flags=if apply {OpenFlags::SQLITE_OPEN_READ_WRITE} else {OpenFlags::SQLITE_OPEN_READ_ONLY};
    let db=Connection::open_with_flags(path,flags|OpenFlags::SQLITE_OPEN_NO_MUTEX|OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.pragma_update(None,"foreign_keys",true)?;
    if db.query_row("PRAGMA user_version",[],|r|r.get::<_,i64>(0))?!=store::VERSION ||
       !db.query_row("PRAGMA foreign_keys",[],|r|r.get::<_,bool>(0))? ||
       db.query_row("PRAGMA quick_check",[],|r|r.get::<_,String>(0))?!="ok" {return Err(refuse())}
    let (tx,_sink)=mpsc::channel(1);
    let core=build_core(root,program,config,"dev".into(),new_id(),0,db,tx,Default::default())?;
    let result=chat::legacy::maintain(&core,expected.as_deref())?;
    drop(core);
    drop(lock);
    Ok(result)
}

pub async fn serve(args: Vec<OsString>) -> io::Result<()> {
    let (root, program, config, profile, generation, port) = identity(args)?;
    let _lock = lock_root(&root, &profile)?;

    eprintln!(
        "[rust-worker] pid={} profile={profile} port={port} lock acquired",
        std::process::id()
    );
    let db = store::open(&root, &config).map_err(io::Error::other)?;
    let (tx, out) = mpsc::channel::<output::Frame>(output::SLOTS);
    let (input, mut rx) = mpsc::channel(64);
    let (done, drained) = tokio::sync::oneshot::channel();
    let attachment = if profile == "dev"
        && env::var("ALIASAGENT_STANDALONE_DEV").as_deref() == Ok("1")
        && !program.join("release-manifest.json").try_exists()?
        && program.join("rust/core-host/Cargo.toml").is_file()
    {
        Some(Arc::new(desktop::Attachment::publish(
            &root, &config, &program, port,
        )?))
    } else {
        None
    };
    let core = build_core(root,program,config,profile,generation,port,db,tx,attachment.as_ref().map(Arc::downgrade).unwrap_or_default())?;
    chat::legacy::initialize(&core).map_err(io::Error::other)?;
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut stdin = stdin.lock();
        loop {
            let mut line = Vec::new();
            use std::io::Read;
            match (&mut stdin)
                .take(256 * 1024 * 1024 + 1)
                .read_until(b'\n', &mut line)
            {
                Ok(0) => break,
                Ok(n) if n <= 256 * 1024 * 1024 && line.last() == Some(&b'\n') => {
                    let Ok(frame) = serde_json::from_slice::<Value>(&line) else {
                        let _ = input.blocking_send(Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid frame",
                        )));
                        break;
                    };
                    if input.blocking_send(Ok(frame)).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = input.blocking_send(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "incomplete or oversized frame",
                    )));
                    break;
                }
            }
        }
    });
    let stop = core.shutdown.clone();
    let failed=core.failing.clone();
    std::thread::spawn(move || {
        output::drain(io::stdout().lock(),out,done,failed,stop);
    });
    heartbeat(&core);
    video_jobs::recover(&core).map_err(|e|io::Error::other(e.message))?;
    core.emit(json!({"kind":"ready","execution":{"version":1,"generation":core.generation,"profile":core.profile}})).map_err(io::Error::other)?;
    eprintln!("[rust-worker] database ready, native dispatcher started");
    tools::start(&core);

    mcp::start(&core);
    mobile::restore(&core);
    chat::participation::dispatch(&core);
    let serving = loop {
        tokio::select! {
            biased;
            _=core.shutdown.notified()=>break Ok(()),
            frame=rx.recv()=>{
                let frame=match frame {Some(Ok(frame))=>frame,Some(Err(e))=>break Err(e),None=>break Ok(())};
                match frame["kind"].as_str().unwrap_or("") {
                    "execution.event"=>core.event(frame),
                    "open"|"close"|"binary"|"text"=>rpc::incoming(&core,frame),
                    kind if kind.starts_with("mobile.")=>mobile::incoming(&core,frame),
                    kind if kind.starts_with("resource.")=>resources::incoming(&core,frame),
                    _=>break Err(io::Error::other("Unknown private frame")),
                }
            }
        }
    };
    mobile::stop(&core).await;
    mcp::stop(&core).await;
    let contexts = tools::contexts::stop(&core).await;
    let _ = fs::remove_file(core.root.join("core.heartbeat"));
    core.flush_output().await.map_err(io::Error::other)?;
    tokio::time::timeout(Duration::from_secs(3), drained)
        .await
        .map_err(|_| io::Error::other("Worker flush timeout"))?
        .map_err(io::Error::other)?;
    if core.failing.load(Ordering::Acquire) {
        return Err(io::Error::other("Worker pipe closed"));
    }
    eprintln!("[rust-worker] output drained");
    serving?;
    contexts.map_err(io::Error::other)
}
