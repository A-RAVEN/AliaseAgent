use crate::{
    execution::{Context, Executions},
    pipe::HostFrame,
};
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{sync::mpsc, time::timeout};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{OpenProcess, WaitForSingleObject},
};

const GENERATION: &str = "codex-fixture";

#[test]
fn codex_bridge_rejects_grant_in_process_arguments() {
    let directory = std::env::current_dir().unwrap();
    let mut launch: super::Launch = serde_json::from_value(json!({
        "executable":directory.join("runner.exe"),
        "workspace":directory,
        "arguments":["app-server","-c","mcp_servers.aliasagent.url=\"http://127.0.0.1:1234/mcp/codex\""],
        "environment":{"ALIASAGENT_MCP_TOKEN":"fixture-grant"},
        "inheritEnvironment":false,"startupTimeoutMs":5000,"shutdownTimeoutMs":5000
    })).unwrap();
    assert!(super::build_command(&launch).is_ok());
    launch.arguments[2].push_str("fixture-grant");
    assert!(matches!(super::build_command(&launch), Err("codex_invalid_launch")));
}

#[test]
fn codex_storage_restricts_archive_and_account_operations() {
    use super::CodexLifecycle;
    let msg = |name: &str, params: Value| json!({"message":{"method":name,"params":params,"id":1}});
    let mut manager = CodexLifecycle {
        account_management: true,
        ..Default::default()
    };
    for (method, params, ok) in [
        ("account/read", json!({"refreshToken":true}), true),
        ("account/login/start", json!({"type":"chatgpt"}), true),
        ("account/login/start", json!({"type":"apiKey"}), false),
        ("account/login/cancel", json!({"loginId":"one"}), true),
        (
            "account/login/cancel",
            json!({"loginId":"one","extra":true}),
            false,
        ),
        ("account/logout", json!({}), true),
        ("account/logout", json!({"force":true}), false),
        ("thread/start", json!({}), false),
    ] {
        assert_eq!(manager.command(msg(method, params)).is_ok(), ok, "{method}");
    }
    let mut regular = CodexLifecycle::default();
    let thread = json!({"threadId":"ours"});
    assert!(
        regular
            .command(msg("account/read", json!({"refreshToken":false})))
            .is_ok()
    );
    assert!(
        regular
            .command(msg("account/read", json!({"refreshToken":true})))
            .is_err()
    );
    assert!(
        regular
            .command(msg("thread/archive", thread.clone()))
            .is_err()
    );
    let mut archive = CodexLifecycle {
        archive_thread: Some("ours".into()),
        ..Default::default()
    };
    for method in ["thread/read", "thread/archive"] {
        assert!(archive.command(msg(method, thread.clone())).is_ok());
        assert!(
            archive
                .command(msg(method, json!({"threadId":"other"})))
                .is_err()
        );
    }
    for method in [
        "account/read",
        "turn/start",
        "thread/resume",
        "thread/start",
    ] {
        assert!(archive.command(msg(method, thread.clone())).is_err());
    }
}

struct Fixture {
    directory: PathBuf,
    executable: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("aliasagent-codex-{name}-{nanos}"));
        fs::create_dir(&directory).unwrap();
        let executable = directory.join("真实夹具 codex.cmd");
        fs::write(&executable, "@echo off\r\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"%~dp0fake.ps1\"\r\n").unwrap();
        fs::write(directory.join("fake.ps1"), r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$childStart = [Diagnostics.ProcessStartInfo]::new()
$childStart.FileName = Join-Path ([Environment]::SystemDirectory) 'ping.exe'
$childStart.Arguments = '-n 45 127.0.0.1'
$childStart.UseShellExecute = $false
$childStart.CreateNoWindow = $true
$child = [Diagnostics.Process]::Start($childStart)
Set-Content -LiteralPath (Join-Path $PSScriptRoot ("pids-" + $env:FAKE_MODE + ".json")) -Encoding ascii -Value (@{parent=$PID; child=$child.Id} | ConvertTo-Json -Compress)
function Emit($event) { [Console]::WriteLine((ConvertTo-Json -Compress -Depth 12 -InputObject $event)) }
function Reply($id, $result) { Emit @{id=$id; result=$result} }
$ready = $false
$thread = Join-Path $PSScriptRoot 'fixture-thread'
while ($null -ne ($line = [Console]::ReadLine())) {
    $packet = ConvertFrom-Json $line
    switch ($packet.method) {
        'initialize' {
            if ($packet.id -ne 0 -or $null -ne $packet.jsonrpc) { exit 6 }
            if ($env:FAKE_MODE -cne 'pending') { Reply $packet.id @{userAgent='isolated-fixture'} }
        }
        'initialized' { $ready = $true }
        'thread/start' {
            if (!$ready) { exit 7 }
            Set-Content -LiteralPath $thread -Value 'fixture-thread' -Encoding ascii
            Reply $packet.id @{thread=@{id='fixture-thread'}}
        }
        'thread/resume' {
            if (!$ready -or !(Test-Path -LiteralPath $thread) -or $packet.params.threadId -cne 'fixture-thread') { exit 8 }
            Reply $packet.id @{thread=@{id='fixture-thread'}}
        }
        'turn/start' {
            if ($packet.params.threadId -cne 'fixture-thread') { exit 9 }
            Emit @{method='item/agentMessage/delta'; params=@{threadId='fixture-thread'; turnId='fixture-turn'; delta='early'}}
            Reply $packet.id @{turn=@{id='fixture-turn'}}
        }
        'turn/interrupt' {
            if ($packet.params.turnId -cne 'fixture-turn') { exit 10 }
            Reply $packet.id @{}
            Emit @{method='turn/completed'; params=@{threadId='fixture-thread'; turn=@{id='fixture-turn'; status='interrupted'}}}
        }
        'model/list' {
            if ($env:FAKE_MODE -ceq 'second') { exit 12 }
            if ($env:FAKE_MODE -ceq 'burst') {
                for ($i = 1; $i -le 12; $i++) {
                    Emit @{method='item/agentMessage/delta'; params=@{threadId='fixture-thread'; turnId='fixture-turn'; delta="d$i"}}
                }
                Reply $packet.id @{ok=$true}
            } else {
                Reply $packet.id @{fixture=('x' * 600000)}
            }
        }
        default { exit 11 }
    }
}
Emit @{method='turn/completed'; params=@{threadId='fixture-thread';turn=@{id='closing'}}}
if ($env:FAKE_MODE -ceq 'stalled') { Start-Sleep -Seconds 45 }
"#).unwrap();
        Self {
            directory,
            executable,
        }
    }

    fn launch(&self, mode: &str) -> Value {
        json!({"operation":"codex.appServer","arguments":{
            "executable": self.executable,
            "workspace": self.directory,
            "arguments":["app-server"],
            "environment":{"FAKE_MODE":mode},
            "inheritEnvironment":true,
            "startupTimeoutMs":10000,
            "shutdownTimeoutMs":2500
        }})
    }

    async fn processes(&self, mode: &str) -> Vec<(String, u32, OwnedHandle)> {
        let pids = self.directory.join(format!("pids-{mode}.json"));
        let ids: Value = timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(bytes) = fs::read(&pids)
                    && let Ok(parsed) = serde_json::from_slice(&bytes)
                {
                    return parsed;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
        ["parent", "child"]
            .into_iter()
            .map(|name| {
                let pid = ids[name].as_u64().unwrap() as u32;
                // Retain exact process handles across exit to avoid PID reuse in the assertion.
                let handle = unsafe { OpenProcess(0x0010_0000, 0, pid) };
                assert!(!handle.is_null(), "Missing fixture process");
                (name.to_owned(), pid, unsafe {
                    OwnedHandle::from_raw_handle(handle)
                })
            })
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

async fn event(executions: &mut Executions, frames: &mut mpsc::Receiver<HostFrame>) -> Value {
    match timeout(Duration::from_secs(12), frames.recv())
        .await
        .unwrap()
        .unwrap()
    {
        HostFrame::ExecutionEvent {
            event,
            run,
            sequence,
            ..
        } => {
            if !matches!(event["kind"].as_str(), Some("complete" | "error")) {
                command(executions, &run, "ack", json!({"sequence":sequence}));
            }
            event
        }
        _ => panic!("unexpected host frame"),
    }
}

fn command(executions: &mut Executions, run: &str, action: &str, payload: Value) {
    executions
        .command(
            GENERATION.to_owned(),
            run.to_owned(),
            action.to_owned(),
            payload,
        )
        .unwrap();
}

fn rpc(executions: &mut Executions, run: &str, id: u64, method: &str, params: Value) {
    command(
        executions,
        run,
        "write",
        json!({"message":{"id":id,"method":method,"params":params}}),
    );
}

fn assert_reaped(processes: &[(String, u32, OwnedHandle)]) {
    for (name, pid, process) in processes {
        assert_eq!(
            unsafe { WaitForSingleObject(process.as_raw_handle(), 3000) },
            WAIT_OBJECT_0,
            "fixture {name} {pid} remained after its Rust Job finalized"
        );
    }
}

#[tokio::test]
async fn codex_job_owns_wrapped_process_lifecycle_and_saved_thread_resume() {
    let fixture = Fixture::new("resume");
    let (tx, mut frames) = mpsc::channel(32);
    let mut executions = Executions::new(Some(Context::for_test(GENERATION)), tx);
    for (run, mode, method) in [
        ("1", "first", "thread/start"),
        ("2", "second", "thread/resume"),
    ] {
        command(&mut executions, run, "start", fixture.launch(mode));
        assert_eq!(event(&mut executions, &mut frames).await["kind"], "started");
        let processes = fixture.processes(mode).await;
        rpc(
            &mut executions,
            run,
            1,
            method,
            json!({"threadId":"fixture-thread"}),
        );
        assert_eq!(
            event(&mut executions, &mut frames).await["message"]["result"]["thread"]["id"],
            "fixture-thread"
        );
        rpc(
            &mut executions,
            run,
            2,
            "turn/start",
            json!({"threadId":"fixture-thread"}),
        );
        assert_eq!(
            event(&mut executions, &mut frames).await["message"]["params"]["delta"],
            "early"
        );
        assert_eq!(
            event(&mut executions, &mut frames).await["message"]["result"]["turn"]["id"],
            "fixture-turn"
        );
        rpc(
            &mut executions,
            run,
            3,
            "turn/interrupt",
            json!({"threadId":"fixture-thread","turnId":"fixture-turn"}),
        );
        assert_eq!(
            event(&mut executions, &mut frames).await["message"]["id"],
            3
        );
        assert_eq!(
            event(&mut executions, &mut frames).await["message"]["params"]["turn"]["status"],
            "interrupted"
        );
        if mode == "first" {
            rpc(&mut executions, run, 4, "model/list", json!({}));
            let mut bytes = Vec::new();
            loop {
                use base64::{Engine, engine::general_purpose::STANDARD};
                let frame = event(&mut executions, &mut frames).await;
                assert_eq!(frame["kind"], "messageChunk", "{:?}", frame.get("code"));
                bytes.extend(STANDARD.decode(frame["data"].as_str().unwrap()).unwrap());
                if frame["last"] == true {
                    break;
                }
            }
            let response: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                response["result"]["fixture"].as_str().unwrap().len(),
                600_000
            );
            command(&mut executions, run, "closeInput", json!({}));
            let last = event(&mut executions, &mut frames).await;
            assert_eq!(last["message"]["params"]["turn"]["id"], "closing");
        } else {
            rpc(&mut executions, run, 4, "model/list", json!({}));
        }
        let exited = event(&mut executions, &mut frames).await;
        assert_eq!(exited["kind"], "exit");
        assert_eq!(exited["exitCode"], if mode == "first" { 0 } else { 12 });
        assert_eq!(
            event(&mut executions, &mut frames).await["kind"],
            "complete"
        );
        assert_reaped(&processes);
    }
}

#[tokio::test]
async fn codex_job_cancel_before_initialize_response_reaps_wrapper_descendants() {
    let fixture = Fixture::new("pending");
    let (tx, mut frames) = mpsc::channel(8);
    let mut executions = Executions::new(Some(Context::for_test(GENERATION)), tx);
    command(&mut executions, "1", "start", fixture.launch("pending"));
    let processes = fixture.processes("pending").await;
    command(&mut executions, "1", "cancel", json!({}));
    let terminated = event(&mut executions, &mut frames).await;
    assert_eq!(terminated["kind"], "error");
    assert_eq!(terminated["code"], "cancelled");
    assert_reaped(&processes);
}

#[tokio::test]
async fn codex_job_shutdown_timeout_keeps_tail_and_reports_failure() {
    let fixture = Fixture::new("stalled");
    let (tx, mut frames) = mpsc::channel(8);
    let mut executions = Executions::new(Some(Context::for_test(GENERATION)), tx);
    command(&mut executions, "1", "start", fixture.launch("stalled"));
    let processes = fixture.processes("stalled").await;
    assert_eq!(event(&mut executions, &mut frames).await["kind"],"started");
    command(&mut executions, "1", "closeInput", json!({}));
    let last = event(&mut executions, &mut frames).await;
    assert_eq!(last["message"]["params"]["turn"]["id"],"closing");
    let terminated = event(&mut executions, &mut frames).await;
    assert_eq!(terminated["kind"], "error");
    assert_eq!(terminated["code"], "codex_close_timeout");
    assert_reaped(&processes);
}

#[tokio::test]
async fn codex_event_backpressure_survives_four_second_ack_stall() {
    let fixture = Fixture::new("burst");
    let (tx, mut frames) = mpsc::channel(32);
    let mut executions = Executions::new(Some(Context::for_test(GENERATION)), tx);
    command(&mut executions, "1", "start", fixture.launch("burst"));
    assert_eq!(event(&mut executions, &mut frames).await["kind"], "started");
    // Trigger 12 rapid deltas (> STREAM_WINDOW=8) and intentionally withhold ACKs for 4s
    // (exceeding old 3s IO_TIMEOUT, within 30s OUTPUT_DEADLINE).
    rpc(&mut executions, "1", 1, "model/list", json!({}));
    let mut buffered = Vec::new();
    for _ in 0..8 {
        match timeout(Duration::from_secs(10), frames.recv())
            .await
            .unwrap()
            .unwrap()
        {
            HostFrame::ExecutionEvent {
                run,
                sequence,
                event: ev,
                ..
            } => {
                assert_ne!(ev["kind"], "error", "must not fail during window fill: {ev}");
                buffered.push((run, sequence));
            }
            _ => panic!("unexpected host frame"),
        }
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    for (run, sequence) in buffered {
        command(&mut executions, &run, "ack", json!({"sequence": sequence}));
    }
    let mut saw_reply = false;
    while !saw_reply {
        let ev = event(&mut executions, &mut frames).await;
        assert_ne!(
            ev["kind"], "error",
            "4s backpressure stall must NOT trigger codex_event_backpressure: {ev}"
        );
        if ev["message"]["id"] == 1 {
            saw_reply = true;
        }
    }
    command(&mut executions, "1", "closeInput", json!({}));
    let closing = event(&mut executions, &mut frames).await;
    assert_eq!(closing["message"]["params"]["turn"]["id"], "closing");
    let exited = event(&mut executions, &mut frames).await;
    assert_eq!(exited["kind"], "exit");
    let finished = event(&mut executions, &mut frames).await;
    assert_eq!(finished["kind"], "complete");
}
