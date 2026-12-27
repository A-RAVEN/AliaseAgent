//! ACP subprocesses have a separate, bidirectional JSON-RPC lifecycle.
//! One process serves one session. Never forward stderr or command lines.
use crate::{
    codex_execution::OwnedJob,
    execution::{ExecCommand, ExecInput, ExecSink},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

const MAX: usize = 48 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Launch {
    executable: PathBuf,
    workspace: PathBuf,
    arguments: Vec<String>,
    environment: BTreeMap<String, String>,
    shutdown_timeout_ms: u64,
}

#[derive(Default)]
struct Wire {
    open: Option<(Value, Option<String>)>,
    session: Option<String>,
    requests: HashSet<String>,
}

impl Wire {
    fn observe(&mut self, m: &Value) {
        if m["method"].is_string() {
            if !m["id"].is_null() {
                self.requests.insert(m["id"].to_string());
            }
        } else if self.open.as_ref().is_some_and(|(id, _)| *id == m["id"]) {
            let (_, previous) = self.open.take().unwrap();
            if m.get("result").is_some() && !m["error"].is_object() {
                self.session = m["result"]["sessionId"]
                    .as_str()
                    .map(str::to_owned)
                    .or(previous);
            }
        }
    }

    fn encode(&mut self, m: &Value) -> Result<Vec<u8>, &'static str> {
        let id = &m["id"];
        let session = m["params"]["sessionId"].as_str();
        match m["method"].as_str() {
            Some("initialize") if self.session.is_none() => {}
            Some("session/new" | "session/load" | "session/resume") if self.session.is_none() => {
                self.open = Some((id.clone(), session.map(str::to_owned)));
            }
            Some(
                "session/set_config_option"
                | "session/set_model"
                | "session/prompt"
                | "session/cancel"
                | "session/close",
            ) if session.is_some() && session == self.session.as_deref() => {}
            None if (m.get("result").is_some() || m.get("error").is_some())
                && self.requests.remove(&id.to_string()) => {}
            _ => return Err("acp_unbound_message"),
        }
        let mut frame = serde_json::to_vec(m).map_err(|_| "acp_invalid_frame")?;
        if frame.len() >= MAX {
            return Err("acp_frame_limit");
        }
        frame.push(b'\n');
        Ok(frame)
    }
}

async fn forward(sink: &ExecSink, line: &[u8], wire: &mut Wire) -> Result<(), &'static str> {
    let Ok(message) = serde_json::from_slice::<Value>(line) else {
        if line.iter().copied().find(|b|!b.is_ascii_whitespace())==Some(b'{'){
            for part in line.chunks(256*1024){
                sink.emit(json!({"kind":"diagnostic","code":"acp_incomplete","frame":STANDARD.encode(part)})).await?;
            }
        }
        return sink
            .emit(json!({"kind":"diagnostic","code":"acp_non_json"}))
            .await;
    };
    wire.observe(&message);
    if line.len() <= 512 * 1024 {
        sink.emit(json!({"kind":"message","message":message,"frame":STANDARD.encode(&line)})).await
    } else {
        let mut chunks = line.chunks(256 * 1024).peekable();
        while let Some(chunk) = chunks.next() {
            sink.emit(json!({"kind":"messageChunk","data":STANDARD.encode(chunk),"last":chunks.peek().is_none()})).await?;
        }
        Ok(())
    }
}

pub async fn run(payload: Value, mut input: ExecInput, sink: ExecSink) -> Result<(), &'static str> {
    let l: Launch = serde_json::from_value(payload).map_err(|_| "acp_invalid_launch")?;
    if !l.executable.is_absolute()
        || !l.workspace.is_absolute()
        || l.arguments.first().map(String::as_str) != Some("acp")
    {
        return Err("acp_invalid_launch");
    }
    let mut cmd = Command::new(&l.executable);
    #[cfg(test)]
    let fixture = l.arguments == ["acp", "fixture"];
    #[cfg(not(test))]
    let fixture = false;
    if fixture {
        #[cfg(test)]
        cmd.args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../test/integration/antigravity_acp_fixture.ps1"
            ));
    } else {
        cmd.args(l.arguments);
    }
    cmd.current_dir(&l.workspace)
        .env_clear()
        .envs(l.environment)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(
        windows_sys::Win32::System::Threading::CREATE_SUSPENDED
            | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|_| "acp_spawn_failed")?;
    let pid = child.id().ok_or("acp_no_pid")?;
    let job = match OwnedJob::attach(&child, pid) {
        Ok(job) => job,
        Err(err) => {
            // A suspended child can exit before the job owns its primary thread.
            // Only a confirmed exit can use the pre-delivery reconnect path.
            let status = child.try_wait().ok().flatten();
            eprintln!("[host] ACP attach pid={pid} status={status:?} error={err}");
            let Some(status) = status else {
                return Err("acp_job_failed");
            };
            return sink
                .emit(json!({"kind":"exit","pid":pid,"exitCode":status.code().unwrap_or(-1)}))
                .await;
        }
    };
    let mut stdin = child.stdin.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let drain = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
    });
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = Vec::new();
    let mut wire = Wire::default();
    let result = async {
        sink.emit(json!({"kind":"started","pid":pid})).await?;
        loop {
            // read_until can be resumed after select cancellation with the same buffer.
            let mut bounded = (&mut reader).take((MAX + 1 - line.len()) as u64);
            tokio::select! {
                biased;
                action=input.recv()=>match action {
                    None|Some(ExecCommand::Cancel)=>return Ok(false),
                    Some(ExecCommand::Action{action,payload}) if action=="write"=>{
                        let bytes=wire.encode(&payload["message"])?;
                        timeout(Duration::from_secs(3),stdin.write_all(&bytes)).await
                            .map_err(|_|"acp_stdin_timeout")?.map_err(|_|"acp_stdin_failed")?;
                    }
                    Some(ExecCommand::Action{action,..}) if action=="closeInput"=>return Ok(true),
                    _=>return Err("acp_unknown_action"),
                },
                bytes=bounded.read_until(b'\n', &mut line)=>{
                    if bytes.is_err() || line.len()>MAX{
                        return Err(if bytes.is_err(){"acp_stdout_failed"}else{"acp_frame_limit"})
                    }
                    if bytes.unwrap()==0{return Ok(true)}
                    timeout(Duration::from_secs(30),forward(&sink,&line,&mut wire)).await
                        .map_err(|_|"acp_event_backpressure")??;
                    line.clear();
                }
            }
        }
    }
    .await;
    drop(stdin);
    // A cancelled read_until leaves its bytes in line. Keep that buffer
    // and the existing BufReader across EOF, including a racing closeInput.
    let mut drained=Ok(());
    if result.is_ok() {
        if matches!(result,Ok(false)){let _=child.start_kill();}
        drained = timeout(
            Duration::from_millis(l.shutdown_timeout_ms.clamp(100, 60_000)),
            async {
                loop {
                    let count=(&mut reader).take((MAX+1-line.len()) as u64).read_until(b'\n',&mut line).await;
                    if count.is_err() || line.len()>MAX {return Err("acp_close_failed")}
                    if !line.is_empty(){forward(&sink,&line,&mut wire).await?; line.clear();}
                    if count.unwrap()==0 {break}
                }
                child.wait().await.map_err(|_|"acp_wait_failed")?;
                Ok::<(),&'static str>(())
            },
        ).await.unwrap_or(Err("acp_close_timeout"));
    }
    let cleanup = job.terminate_and_wait().await;
    if !line.is_empty() && line.iter().copied().find(|b|!b.is_ascii_whitespace())==Some(b'{'){
        for part in line.chunks(256*1024){
            if sink.emit(json!({"kind":"diagnostic","code":"acp_incomplete","frame":STANDARD.encode(part)})).await.is_err(){
                drained=Err("acp_tail_failed");
                break;
            }
        }
    }
    let status = timeout(Duration::from_secs(5), child.wait()).await;
    drain.abort();
    cleanup?;
    result?;
    drained?;
    let code = status
        .map_err(|_| "acp_reap_timeout")?
        .map_err(|_| "acp_wait_failed")?
        .code()
        .unwrap_or(-1);
    sink.emit(json!({"kind":"exit","exitCode":code})).await
}

#[cfg(test)]
#[path = "antigravity_execution_tests.rs"]
mod tests;
