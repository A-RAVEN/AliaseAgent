use crate::execution::{ExecCommand, ExecInput, ExecSink};
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::FutureExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, LazyLock},
    time::Duration,
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc},
    time::{Instant, timeout},
};

const MAX_LINE: usize = 48 * 1024 * 1024;
const INLINE_MESSAGE: usize = 512 * 1024;
const CHUNK: usize = 256 * 1024;
static OUTPUT_MEMORY: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(96 * 1024 * 1024)));
const IO_TIMEOUT: Duration = Duration::from_secs(3);
const OUTPUT_DEADLINE: Duration = Duration::from_secs(30);
const REAP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Launch {
    executable: PathBuf,
    workspace: PathBuf,
    arguments: Vec<String>,
    environment: BTreeMap<String, String>,
    inherit_environment: bool,
    #[serde(default)]
    account_management: bool,
    archive_thread: Option<String>,
    startup_timeout_ms: u64,
    shutdown_timeout_ms: u64,
}

enum Output {
    Message(Vec<u8>, Vec<OwnedSemaphorePermit>),
    Diagnostic(&'static str),
    Failed(&'static str),
    Prefix(Vec<u8>, Vec<OwnedSemaphorePermit>),
}

async fn read_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    line:&mut Vec<u8>,
    permits:&mut Vec<OwnedSemaphorePermit>,
) -> Result<bool, &'static str> {
    loop {
        let buffer = reader.fill_buf().await.map_err(|_| "codex_stdout_failed")?;
        if buffer.is_empty() {
            return Ok(!line.is_empty());
        }
        let end = buffer.iter().position(|byte| *byte == b'\n');
        let count = end.map_or(buffer.len(), |index| index + 1);
        if line.len() + count > MAX_LINE {
            line.extend_from_slice(&buffer[..count]);
            return Err("codex_frame_limit");
        }
        let permit = OUTPUT_MEMORY
            .clone()
            .try_acquire_many_owned(count as u32)
            .map_err(|_| {line.extend_from_slice(&buffer[..count]); "codex_stdout_pressure"})?;
        permits.push(permit);
        line.extend_from_slice(&buffer[..count]);
        reader.consume(count);
        if end.is_some() {
            return Ok(true);
        }
    }
}

async fn read_output(reader: impl AsyncBufRead + Unpin, output: mpsc::Sender<Output>) {
    let mut reader = reader;
    let mut warned = false;
    loop {
        let (mut line,mut permits)=(Vec::new(),Vec::new());
        match read_line(&mut reader,&mut line,&mut permits).await {
            Ok(true) => (),
            Ok(false) => return,
            Err(code) => {
                if line.iter().copied().find(|c|!c.is_ascii_whitespace())==Some(b'{') {
                    let _=output.send(Output::Prefix(line,permits)).await;
                }
                let _ = output.send(Output::Failed(code)).await;
                return;
            }
        };
        if line.iter().all(|byte| byte.is_ascii_whitespace()) {
            continue;
        }
        if line
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            == Some(b'{')
        {
            if output.send(Output::Message(line, permits)).await.is_err() {
                return;
            }
        } else if !warned {
            warned = true;
            if output
                .send(Output::Diagnostic("codex_non_json_stdout"))
                .await
                .is_err()
            {
                return;
            }
        }
    }
}

fn build_command(launch: &Launch) -> Result<Command, &'static str> {
    if let Some(grant) = launch.environment.get("ALIASAGENT_MCP_TOKEN")
        && (grant.is_empty() || launch.arguments.iter().any(|arg| arg.contains(grant)))
    {
        return Err("codex_invalid_launch");
    }
    if !launch.executable.is_absolute()
        || !launch.workspace.is_absolute()
        || launch.arguments.first().map(String::as_str) != Some("app-server")
        || launch.arguments.len() > 128
        || launch.environment.len() > 1024
        || !(100..=600_000).contains(&launch.startup_timeout_ms)
        || !(100..=60_000).contains(&launch.shutdown_timeout_ms)
    {
        return Err("codex_invalid_launch");
    }
    let mut command = Command::new(&launch.executable);
    command
        .args(&launch.arguments)
        .current_dir(&launch.workspace)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if !launch.inherit_environment {
        command.env_clear();
    }
    command
        .envs(&launch.environment)
        .env_remove("ALIASAGENT_PIPE_WORKER")
        .env_remove("ALIASAGENT_PIPE_PORT")
        .env_remove("ALIASAGENT_EXECUTION_VERSION")
        .env_remove("ALIASAGENT_LAUNCH_ID")
        .env_remove("CODEX_THREAD_ID")
        .env_remove("CODEX_INTERNAL_ORIGINATOR_OVERRIDE");
    #[cfg(windows)]
    command.creation_flags(
        windows_sys::Win32::System::Threading::CREATE_SUSPENDED
            | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    #[cfg(unix)]
    command.process_group(0);
    Ok(command)
}

#[derive(Clone, Copy)]
enum Opens {
    Thread,
    Turn,
}

#[derive(Default)]
struct CodexLifecycle {
    account_management: bool,
    archive_thread: Option<String>,
    thread: Option<String>,
    turn: Option<String>,
    pending: BTreeMap<u64, Opens>,
}

#[derive(Deserialize)]
struct NativeReply {
    id: Option<u64>,
    result: Option<NativeIds>,
}

#[derive(Deserialize)]
struct NativeIds {
    thread: Option<NativeId>,
    turn: Option<NativeId>,
}

#[derive(Deserialize)]
struct NativeId {
    id: String,
}

impl CodexLifecycle {
    fn command(&mut self, payload: Value) -> Result<Vec<u8>, &'static str> {
        let message = payload
            .get("message")
            .filter(|message| message.is_object())
            .ok_or("codex_invalid_message")?;
        let id = message
            .get("id")
            .and_then(Value::as_u64)
            .filter(|id| *id > 0)
            .ok_or("codex_invalid_message")?;
        let params = &message["params"];
        let matches_thread = self
            .thread
            .as_deref()
            .is_some_and(|thread| params["threadId"].as_str() == Some(thread));
        // An archive job may inspect and archive just the verified legacy ID.
        // It cannot start or resume threads, send turns or change account state.
        let opens = if self.account_management && self.archive_thread.is_none() {
            match message["method"].as_str() {
                Some("account/read") if params == &json!({"refreshToken":true}) => None,
                Some("account/login/start") if params == &json!({"type":"chatgpt"}) => None,
                Some("account/login/cancel") if params.as_object().is_some_and(|o|o.len()==1)
                    && params["loginId"].is_string() => None,
                Some("account/logout") if params == &json!({}) => None,
                _ => return Err("codex_invalid_account_command"),
            }
        } else if let Some(target) = &self.archive_thread {
            if !matches!(
                message["method"].as_str(),
                Some("thread/read" | "thread/archive")
            ) || params != &json!({"threadId":target})
            {
                return Err("codex_invalid_archive_command");
            }
            None
        } else {
            match message["method"].as_str() {
                Some("thread/start") => Some(Opens::Thread),
                Some("thread/resume") if params["threadId"].is_string() => Some(Opens::Thread),
                Some("turn/start") if matches_thread => Some(Opens::Turn),
                Some("turn/interrupt")
                    if matches_thread
                        && self
                            .turn
                            .as_deref()
                            .is_some_and(|turn| params["turnId"].as_str() == Some(turn)) =>
                {
                    None
                }
                Some("model/list" | "mcpServerStatus/list") => None,
                Some("account/read") if params == &json!({"refreshToken":false}) => None,
                _ => return Err("codex_invalid_lifecycle_command"),
            }
        };
        if self.pending.contains_key(&id) || (opens.is_some() && self.pending.len() >= 16) {
            return Err("codex_pending_lifecycle_limit");
        }
        let mut bytes = serde_json::to_vec(message).map_err(|_| "codex_invalid_message")?;
        if bytes.len() >= MAX_LINE {
            return Err("codex_frame_limit");
        }
        if let Some(operation) = opens {
            self.pending.insert(id, operation);
        }
        bytes.push(b'\n');
        Ok(bytes)
    }

    fn observe(&mut self, event: &Output) {
        if self.pending.is_empty() {
            return;
        }
        let Output::Message(line, _) = event else {
            return;
        };
        let Ok(NativeReply {
            id: Some(id),
            result,
        }) = serde_json::from_slice::<NativeReply>(line)
        else {
            return;
        };
        let Some(operation) = self.pending.remove(&id) else {
            return;
        };
        let Some(result) = result else {
            return;
        };
        match operation {
            Opens::Thread => {
                if let Some(thread) = result.thread {
                    self.thread = Some(thread.id);
                    self.turn = None;
                }
            }
            Opens::Turn => {
                if let Some(turn) = result.turn {
                    self.turn = Some(turn.id);
                }
            }
        }
    }
}

async fn emit(sink: &ExecSink, event: Value) -> Result<(), &'static str> {
    timeout(OUTPUT_DEADLINE, sink.emit(event))
        .await
        .map_err(|_| "codex_event_backpressure")?
}

async fn emit_output(sink: &ExecSink, output: Output) -> Result<(), &'static str> {
    match output {
        Output::Message(line, _permits) => {
            if line.len() <= INLINE_MESSAGE {
                let message = serde_json::from_slice::<Value>(&line)
                    .ok()
                    .filter(is_rpc_object);
                if let Some(message) = message {
                    emit(sink, json!({"kind":"message","message":message,"frame":STANDARD.encode(&line)})).await
                } else {
                    emit(sink,json!({"kind":"diagnostic","code":"codex_invalid_frame","frame":STANDARD.encode(&line)})).await
                }
            } else {
                let count = line.len().div_ceil(CHUNK);
                for (index, chunk) in line.chunks(CHUNK).enumerate() {
                    emit(sink, json!({"kind":"messageChunk","data":STANDARD.encode(chunk),"last":index+1==count})).await?;
                }
                Ok(())
            }
        }
        Output::Diagnostic(code) => emit(sink, json!({"kind":"diagnostic","code":code})).await,
        Output::Prefix(line,_permits) => {
            for chunk in line.chunks(CHUNK){
                emit(sink,json!({"kind":"diagnostic","code":"codex_incomplete","frame":STANDARD.encode(chunk)})).await?;
            }
            Ok(())
        }
        Output::Failed(code) => Err(code),
    }
}

fn is_rpc_object(message: &Value) -> bool {
    message.get("method").is_some_and(Value::is_string)
        || (message.get("id").is_some()
            && (message.get("result").is_some() || message.get("error").is_some()))
}

pub async fn run(
    payload: Value,
    mut commands: ExecInput,
    sink: ExecSink,
) -> Result<(), &'static str> {
    let launch: Launch = serde_json::from_value(payload).map_err(|_| "codex_invalid_launch")?;
    let mut pending = commands.recv().now_or_never();
    if matches!(pending, Some(None | Some(ExecCommand::Cancel))) {
        return Ok(());
    }
    let mut child = build_command(&launch)?
        .spawn()
        .map_err(|_| "codex_spawn_failed")?;
    let pid = child.id().ok_or("codex_spawn_failed")?;
    let job = OwnedJob::attach(&child, pid).map_err(|_| "codex_job_setup_failed")?;
    let mut input = child.stdin.take();
    let stdout = child.stdout.take().ok_or("codex_stdio_failed")?;
    let mut stderr = child.stderr.take().ok_or("codex_stdio_failed")?;
    let (output_tx, mut output) = mpsc::channel(2);
    let stdout_task = tokio::spawn(read_output(BufReader::new(stdout), output_tx));
    let stderr_task = tokio::spawn(async move {
        let mut buffer = [0; 8192];
        // Process diagnostics may contain application arguments or credentials.
        // Drain the stream, but never forward its raw lines.
        while matches!(stderr.read(&mut buffer).await, Ok(count) if count > 0) {}
    });

    let outcome = async {
        let stdin = input.as_mut().ok_or("codex_stdin_closed")?;
        let initialize = br#"{"id":0,"method":"initialize","params":{"capabilities":{"experimentalApi":true},"clientInfo":{"name":"aliasagent","title":"AliasAgent","version":"1.0.0"}}}"#;
        let initialization = tokio::select! {
            biased;
            command = commands.recv() => return match command {
                None | Some(ExecCommand::Cancel) => Ok(None),
                _ => Err("codex_command_before_initialize"),
            },
            result = timeout(Duration::from_millis(launch.startup_timeout_ms), async {
                stdin.write_all(initialize).await.map_err(|_| "codex_stdin_failed")?;
                stdin.write_all(b"\n").await.map_err(|_| "codex_stdin_failed")?;
                while let Some(event) = output.recv().await {
                    match event {
                        Output::Message(line, _) if line.len() <= INLINE_MESSAGE => {
                            let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue; };
                            if message.get("id").and_then(Value::as_u64) != Some(0) { continue; }
                            if !message.get("result").is_some_and(Value::is_object) {
                                return Err("codex_initialize_rejected");
                            }
                            return stdin.write_all(b"{\"method\":\"initialized\"}\n")
                                .await.map_err(|_| "codex_stdin_failed");
                        }
                        Output::Failed(code) => return Err(code),
                        _ => {}
                    }
                }
                Err("codex_exited_before_initialize")
            }) => result.map_err(|_| "codex_initialize_timeout")?,
        };
        initialization?;
        emit(&sink, json!({"kind":"started","pid":pid})).await?;
        let mut lifecycle = CodexLifecycle {account_management:launch.account_management,archive_thread:launch.archive_thread.clone(),..Default::default()};
        let mut close_deadline = None;
        let mut stdout_open = true;
        loop {
            tokio::select! {
                biased;
                command = async {
                    match pending.take() {
                        Some(command) => command,
                        None => commands.recv().await,
                    }
                } => {
                    match command {
                        None | Some(ExecCommand::Cancel) => return Ok(None),
                        Some(ExecCommand::Action { action, payload }) => match action.as_str() {
                            "write" => {
                                let bytes = lifecycle.command(payload)?;
                                let stdin = input.as_mut().ok_or("codex_stdin_closed")?;
                                timeout(IO_TIMEOUT, stdin.write_all(&bytes))
                                    .await.map_err(|_| "codex_stdin_timeout")?
                                    .map_err(|_| "codex_stdin_failed")?;
                            }
                            "closeInput" => {
                                input.take();
                                close_deadline.get_or_insert_with(|| Instant::now() +
                                    Duration::from_millis(launch.shutdown_timeout_ms));
                            }
                            _ => return Err("codex_unknown_action"),
                        }
                    }
                }
                status = child.wait() => return status.map(Some).map_err(|_| "codex_wait_failed"),
                event = output.recv(), if stdout_open => match event {
                    Some(event) => {
                        lifecycle.observe(&event);
                        timeout(OUTPUT_DEADLINE, emit_output(&sink, event))
                            .await.map_err(|_| "codex_event_backpressure")??;
                    }
                    None => stdout_open = false,
                },
                _ = wait_deadline(close_deadline), if close_deadline.is_some() => return Err("codex_close_timeout"),
            }
        }
    }.await;

    drop(input);
    let cleanup = job.terminate_and_wait().await;
    let status = match outcome {
        Ok(Some(status)) => Ok(status),
        _ => {
            let _ = child.start_kill();
            timeout(REAP_TIMEOUT, child.wait())
                .await
                .map_err(|_| "codex_reap_timeout")
                .and_then(|result| result.map_err(|_| "codex_wait_failed"))
        }
    };

    let result = async {
        {
            // Job termination also releases the pipe on cancellation and timeout.
            // Drain the queued frames and any final unterminated line in all cases.
            timeout(OUTPUT_DEADLINE, async {
                while let Some(event) = output.recv().await {
                    emit_output(&sink, event).await?;
                }
                Ok::<(), &'static str>(())
            })
            .await
            .map_err(|_| "codex_stdout_drain_timeout")??;
        }
        cleanup?;
        let code = status?.code().unwrap_or(-1);
        outcome?;
        emit(&sink, json!({"kind":"exit","exitCode":code})).await?;
        Ok(())
    }
    .await;
    stdout_task.abort();
    stderr_task.abort();
    result
}

#[cfg(all(test, windows))]
#[path = "codex_execution_tests.rs"]
mod tests;

async fn wait_deadline(deadline: Option<Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    }
}

#[cfg(windows)]
pub(crate) struct OwnedJob(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl OwnedJob {
    pub(crate) fn attach(child: &Child, pid: u32) -> io::Result<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            System::{
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                    Thread32Next,
                },
                JobObjects::{
                    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                    SetInformationJobObject,
                },
                Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
            },
        };
        let process = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("child handle unavailable"))?;
        // The suspended child cannot spawn wrapper descendants before assignment.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(job.as_raw_handle(), process) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let snapshot = OwnedHandle::from_raw_handle(snapshot);
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = std::mem::size_of_val(&entry) as u32;
            let mut has_entry = Thread32First(snapshot.as_raw_handle(), &mut entry);
            let mut primary = None;
            while has_entry != 0 {
                if entry.th32OwnerProcessID == pid && primary.replace(entry.th32ThreadID).is_some()
                {
                    return Err(io::Error::other("ambiguous suspended child thread"));
                }
                has_entry = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            let primary =
                primary.ok_or_else(|| io::Error::other("suspended child thread missing"))?;
            let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, primary);
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            let thread = OwnedHandle::from_raw_handle(thread);
            if ResumeThread(thread.as_raw_handle()) != 1 {
                return Err(io::Error::other("suspended child thread did not resume"));
            }
            Ok(Self(job))
        }
    }

    fn member_handles(&self) -> Result<Vec<std::os::windows::io::OwnedHandle>, &'static str> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{
            Foundation::{ERROR_INVALID_PARAMETER, ERROR_MORE_DATA, GetLastError},
            System::{
                JobObjects::{
                    IsProcessInJob, JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList,
                    QueryInformationJobObject,
                },
                Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE},
            },
        };
        const HEADER: usize = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList)
            / std::mem::size_of::<usize>();
        // Allocate aligned storage for the variable length native structure.
        for count in [16, 64, 256, 1024, 4096] {
            let mut data = vec![0usize; HEADER + count];
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    data.as_mut_ptr().cast(),
                    std::mem::size_of_val(data.as_slice()) as u32,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                if unsafe { GetLastError() } == ERROR_MORE_DATA {
                    continue;
                }
                return Err("codex_job_query_failed");
            }
            let count = unsafe {
                (*data.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>()).NumberOfProcessIdsInList
            } as usize;
            let members = data
                .get(HEADER..HEADER + count)
                .ok_or("codex_job_query_failed")?;
            let mut handles = Vec::new();
            for &id in members {
                let pid = u32::try_from(id).map_err(|_| "codex_job_query_failed")?;
                let process = unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        0,
                        pid,
                    )
                };
                if process.is_null() {
                    if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER {
                        continue;
                    }
                    return Err("codex_job_process_handle_failed");
                }
                let process = unsafe { OwnedHandle::from_raw_handle(process) };
                let mut belongs = 0;
                if unsafe {
                    IsProcessInJob(
                        process.as_raw_handle(),
                        self.0.as_raw_handle(),
                        &mut belongs,
                    )
                } == 0
                {
                    return Err("codex_job_query_failed");
                }
                if belongs != 0 {
                    handles.push(process);
                }
            }
            return Ok(handles);
        }
        Err("codex_job_members_limit")
    }

    pub(crate) async fn terminate_and_wait(self) -> Result<(), &'static str> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0,
            System::{
                JobObjects::{
                    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
                    QueryInformationJobObject, TerminateJobObject,
                },
                Threading::WaitForSingleObject,
            },
        };
        let handles = self.member_handles();
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err("codex_job_terminate_failed");
        }
        // The active count can reach zero just before the terminated handles become signaled.
        let handles = handles?;
        timeout(REAP_TIMEOUT, async {
            loop {
                let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION =
                    unsafe { std::mem::zeroed() };
                if unsafe {
                    QueryInformationJobObject(
                        self.0.as_raw_handle(),
                        JobObjectBasicAccountingInformation,
                        (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                        std::mem::size_of_val(&info) as u32,
                        std::ptr::null_mut(),
                    )
                } == 0
                {
                    return Err("codex_job_query_failed");
                }
                if info.ActiveProcesses == 0
                    && handles.iter().all(|handle| unsafe {
                        WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_OBJECT_0
                    })
                {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .map_err(|_| "codex_job_reap_timeout")?
    }
}

#[cfg(unix)]
pub(crate) struct OwnedJob(u32);

#[cfg(unix)]
impl OwnedJob {
    pub(crate) fn attach(_: &Child, pid: u32) -> io::Result<Self> {
        Ok(Self(pid))
    }

    pub(crate) async fn terminate_and_wait(self) -> Result<(), &'static str> {
        // The group is created for this child before exec. Do not signal the host group.
        let _ = Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{}", self.0)])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
        Ok(())
    }
}
