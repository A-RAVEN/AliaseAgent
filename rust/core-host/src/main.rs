mod bridge;
mod caller_key;
mod cli;
mod antigravity_execution;
mod codex_execution;
mod compaction_execution;
mod compaction_identity;
mod compaction_plan;
mod execution;
mod gateway;
mod group_execution;
mod listener;
mod mobile;
mod native;
mod pipe;
mod resources;
mod sidecar_path;
mod static_files;
mod wire_limits;

use std::{
    io::{self, Read, Write},
    net::Ipv4Addr,
    path::PathBuf,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    routing::{any, get},
};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::TcpListener,
    process::{Child, Command},
    sync::mpsc,
    time::timeout,
};

use bridge::{Bridge, ToWorker};
use cli::Options;
use pipe::{HostFrame, WorkerFrame, read_frame};
use resources::{Outgoing, Resources};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const PIPE_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const PRIORITY_BURST: usize = 8;

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    #[cfg(all(windows, debug_assertions, feature="legacy-maintenance"))]
    if args.peek().is_some_and(|arg|arg=="--dev-legacy-maintenance"){
        args.next();
        let action=args.next().unwrap_or_default();
        if args.next().is_some(){std::process::exit(2)}
        match native::maintain_legacy(action.to_str().unwrap_or("")) {
            Ok(v)=>println!("{v}"),
            Err(e)=>{eprintln!("开发版维护中止，{}",e.message);std::process::exit(1)}
        }
        return;
    }
    if args.peek().is_some_and(|arg| arg == "--native-worker") {
        args.next();
        let result = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .and_then(|rt| rt.block_on(native::serve(args.collect())));
        if let Err(error) = result {
            eprintln!("[rust-worker] fatal pid={}: {error}", std::process::id());
            std::process::exit(1);
        }
        return;
    }
    if args
        .peek()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{}", cli::USAGE);
        return;
    }
    let options = match cli::parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    if let Err(error) = cli::validate_context(
        &options,
        std::env::var_os("ALIASAGENT_PROGRAM_ROOT").as_deref(),
        std::env::var_os("ALIASAGENT_PROFILE").as_deref(),
        std::env::var_os("ALIASAGENT_DATA_ROOT").as_deref(),
        std::env::var_os("ALIASAGENT_LAUNCH_ID").as_deref(),
    ) {
        eprintln!("{error}");
        std::process::exit(2);
    }
    if options.wait_for_shell {
        if let Err(error) = wait_for_shell(io::stdin().lock()) {
            eprintln!("Desktop process handoff: {error}");
            std::process::exit(2);
        }
    }
    let result = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .and_then(|runtime| runtime.block_on(run(options)));
    match result {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("Rust listener: {error}");
            std::process::exit(1);
        }
    }
}

fn wait_for_shell(mut input: impl Read) -> io::Result<()> {
    let mut signal = [0];
    input.read_exact(&mut signal)?;
    if signal != [1] {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected desktop process handoff signal",
        ));
    }
    Ok(())
}

async fn run(options: Options) -> io::Result<i32> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))
        .await
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot bind 127.0.0.1:{}: {error}", options.port),
            )
        })?;
    let address = listener.local_addr()?;
    eprintln!("[rust-core] loopback bound at {address}; starting worker");
    let mut execution_context = execution::Context::from_environment()?;
    let dev_standalone = options.profile == "dev" && !options.wait_for_shell;
    let mut child = Command::new(options.worker)
        .args(options.args)
        .env(
            "ALIASAGENT_STANDALONE_DEV",
            if dev_standalone { "1" } else { "0" },
        )
        .env("ALIASAGENT_PIPE_WORKER", "1")
        .env("ALIASAGENT_PIPE_PORT", address.port().to_string())
        .env(
            "ALIASAGENT_EXECUTION_VERSION",
            if execution_context.is_some() {
                "1"
            } else {
                "0"
            },
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            io::Error::new(error.kind(), format!("could not start worker: {error}"))
        })?;

    let output = child.stdout.take().expect("worker stdout is piped");
    let input = child.stdin.take().expect("worker stdin is piped");
    let mut output = BufReader::new(output);
    let ready = timeout(STARTUP_TIMEOUT, read_frame(&mut output)).await;
    match ready {
        Ok(Ok(Some(WorkerFrame::Ready { execution }))) => {
            let profile = std::env::var("ALIASAGENT_PROFILE").unwrap_or_default();
            match execution {
                None => execution_context = None,
                Some(hello)
                    if execution_context
                        .as_ref()
                        .is_some_and(|c| c.accepts(&hello, &profile)) => {}
                Some(_) => {
                    drop(input);
                    terminate(&mut child).await;
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "worker execution handshake mismatch",
                    ));
                }
            }
            eprintln!("[rust-core] worker ready; preparing HTTP at {address}");
        }
        Ok(Ok(None)) => {
            drop(input);
            let status = wait_for_child(&mut child).await?;
            eprintln!("worker exited before ready: {status}");
            return Ok(nonzero(status));
        }
        other => {
            drop(input);
            let error = match other {
                Ok(Err(error)) => error,
                Ok(Ok(Some(_))) => io::Error::new(
                    io::ErrorKind::InvalidData,
                    "first worker frame must be ready",
                ),
                Err(_) => io::Error::new(
                    io::ErrorKind::TimedOut,
                    "waiting for worker ready timed out",
                ),
                _ => unreachable!(),
            };
            terminate(&mut child).await;
            return Err(error);
        }
    }

    let (bridge, frames, mut bridge_error) = Bridge::new();
    let (resources, resource_frames) = Resources::new();
    let mut executions = execution::Executions::new(execution_context, resources.outbound_frames());
    let web_root = options.web_root.or_else(|| {
        let program_root = std::env::var_os("ALIASAGENT_PROGRAM_ROOT").map(PathBuf::from);
        Some(program_root.unwrap_or_default().join("web").join("dist"))
    });
    let mobile = mobile::MobileHost::new(resources.clone(), bridge.clone(), web_root.clone());
    let ws = Router::new()
        .route("/ws", get(bridge::websocket))
        .with_state(bridge.clone());
    let http = Router::new()
        .route("/generated-image", any(resources::generated_image))
        .route("/mcp", any(|| async { StatusCode::NOT_FOUND }))
        .route("/mcp/", any(|| async { StatusCode::NOT_FOUND }))
        .route("/mcp/{*path}", any(resources::mcp))
        .with_state(resources.clone())
        .fallback(move |request: Request| static_files::serve(web_root.clone(), request));
    let mobile_control = Router::new()
        .route("/mobile-control", any(|| async { StatusCode::NOT_FOUND }))
        .route("/mobile-control/", any(mobile::desktop))
        .route("/mobile-control/{*path}", any(mobile::desktop))
        .with_state(mobile::DesktopMobile {
            host: mobile.clone(),
            port: address.port(),
        });
    let router = ws.merge(http).merge(mobile_control);
    println!("  URL:       http://{address}");
    println!("  WebSocket: ws://{address}/ws");
    io::stdout().flush()?;

    let mut exited = None;
    let reason = {
        let serve = axum::serve(listener::LoopbackListener::new(listener), router.into_make_service_with_connect_info::<listener::ConnectionInfo>()).into_future();
        let read = async {
            while let Some(frame) = read_frame(&mut output).await? {
                if let WorkerFrame::ExecutionCommand {
                    generation,
                    run,
                    action,
                    payload,
                } = frame
                {
                    executions.command(generation, run, action, payload)?;
                } else if let Some(rid) = frame.resource_id() {
                    resources.dispatch(rid, frame)?;
                } else if matches!(
                    frame,
                    WorkerFrame::MobileListen { .. } | WorkerFrame::MobileUnlisten { .. }
                ) {
                    mobile.dispatch(frame).await?;
                } else {
                    bridge.dispatch(frame)?;
                }
            }
            Ok(Stop::WorkerEof)
        };
        let write = async {
            match write_frames(input, frames, resource_frames, &resources).await {
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    // The worker can close stdin while stdout still contains
                    // responses and close frames from a normal shutdown.
                    tokio::time::sleep(CHILD_EXIT_TIMEOUT).await;
                    Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "worker closed stdin without closing stdout",
                    ))
                }
                result => result.map(|()| Stop::Host),
            }
        };
        let observe = async {
            exited = Some(child.wait().await?);
            // Allow the stdout reader to dispatch every complete response before
            // dropping the listener, even if the OS reports the exit first.
            tokio::time::sleep(CHILD_EXIT_TIMEOUT).await;
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "worker exited without closing stdout",
            ))
        };
        tokio::select! {
            biased;
            reason = read => reason,
            result = serve => result.map(|()| Stop::Host),
            result = write => result,
            result = observe => result,
            signal = tokio::signal::ctrl_c() => signal.map(|()| Stop::Host),
            _ = bridge_error.changed() => Err(io::Error::other("could not forward connection closure to worker")),
        }
    };

    mobile.stop().await;
    bridge.stop_accepting(reason.is_ok());
    resources.stop();
    let (result, drained) = tokio::join!(
        async {
            match reason {
                Ok(_) => {
                    let status = match exited {
                        Some(status) => status,
                        None => wait_for_child(&mut child).await?,
                    };
                    if !status.success() {
                        eprintln!("worker exited: {status}");
                    }
                    Ok(status.code().unwrap_or(1))
                }
                Err(error) => {
                    terminate(&mut child).await;
                    Err(error)
                }
            }
        },
        bridge.drain(),
    );
    if !drained {
        eprintln!("timed out draining WebSocket connections");
    }
    result
}

enum Stop {
    Host,
    WorkerEof,
}

enum PipeWrite<T> {
    WebSocket(T),
    Resource(HostFrame),
}

async fn next_pipe_frame<T>(
    ws: &mut mpsc::Receiver<T>,
    resources: &mut Outgoing,
    priority: &mut usize,
) -> Option<PipeWrite<T>> {
    if *priority >= PRIORITY_BURST
        && let Ok(frame) = resources.frames.try_recv()
    {
        *priority = 0;
        return Some(PipeWrite::Resource(frame));
    }
    let frame = tokio::select! {
        biased;
        Some(frame) = resources.controls.recv() => PipeWrite::Resource(frame),
        Some(frame) = ws.recv() => PipeWrite::WebSocket(frame),
        Some(frame) = resources.frames.recv() => {
            *priority = 0;
            return Some(PipeWrite::Resource(frame));
        }
        else => return None,
    };
    *priority = (*priority + 1).min(PRIORITY_BURST);
    Some(frame)
}

async fn write_frames(
    mut input: tokio::process::ChildStdin,
    mut frames: mpsc::Receiver<ToWorker>,
    mut resources: Outgoing,
    active: &Resources,
) -> io::Result<()> {
    let mut priority = 0;
    while let Some(next) = next_pipe_frame(&mut frames, &mut resources, &mut priority).await {
        let frame = match &next {
            PipeWrite::WebSocket(frame) => &frame.frame,
            PipeWrite::Resource(frame) => frame,
        };
        let rid = match frame {
            HostFrame::ResourceOpen { rid, .. }
            | HostFrame::ResourceChunk { rid, .. }
            | HostFrame::ResourceEnd { rid }
            | HostFrame::ResourceCredit { rid, .. } => Some(*rid),
            _ => None,
        };
        if rid.is_some_and(|rid| !active.active(rid)) {
            continue;
        }
        let mut bytes = serde_json::to_vec(frame)?;
        bytes.push(b'\n');
        // Renew the stall timer on each actual write, not once per message.
        let mut remaining = bytes.as_slice();
        while !remaining.is_empty() {
            let sent = timeout(PIPE_WRITE_TIMEOUT, input.write(remaining))
                .await
                .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "worker pipe stopped reading"))??;
            if sent == 0 { return Err(io::ErrorKind::WriteZero.into()); }
            remaining = &remaining[sent..];
        }
    }
    Ok(())
}

async fn wait_for_child(child: &mut Child) -> io::Result<ExitStatus> {
    match timeout(CHILD_EXIT_TIMEOUT, child.wait()).await {
        Ok(result) => result,
        Err(_) => {
            terminate(child).await;
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "waiting for worker exit timed out",
            ))
        }
    }
}

async fn terminate(child: &mut Child) {
    match timeout(CHILD_EXIT_TIMEOUT, child.kill()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("could not terminate owned worker: {error}"),
        Err(_) => eprintln!("timed out terminating owned worker"),
    }
}

fn nonzero(status: ExitStatus) -> i32 {
    status.code().filter(|&code| code != 0).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_handoff_requires_the_release_byte() {
        assert!(wait_for_shell(&[1][..]).is_ok());
        assert_eq!(
            wait_for_shell(&[][..]).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(
            wait_for_shell(&[0][..]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[tokio::test]
    async fn pipe_prioritizes_controls_and_websocket_then_gives_resources_a_turn() {
        let (ws_tx, mut ws) = mpsc::channel(PRIORITY_BURST + 1);
        let (data_tx, frames) = mpsc::channel(2);
        let (control_tx, controls) = mpsc::channel(2);
        let mut outgoing = Outgoing { frames, controls };
        let mut priority = 0;
        data_tx.try_send(HostFrame::ResourceEnd { rid: 1 }).unwrap();
        data_tx.try_send(HostFrame::ResourceEnd { rid: 2 }).unwrap();
        control_tx
            .try_send(HostFrame::ResourceCancel { rid: 3 })
            .unwrap();
        for n in 0..PRIORITY_BURST {
            ws_tx.try_send(n).unwrap();
        }
        assert!(matches!(
            next_pipe_frame(&mut ws, &mut outgoing, &mut priority).await,
            Some(PipeWrite::Resource(HostFrame::ResourceCancel { rid: 3 }))
        ));
        for n in 0..PRIORITY_BURST - 1 {
            assert!(
                matches!(next_pipe_frame(&mut ws, &mut outgoing, &mut priority).await,
                Some(PipeWrite::WebSocket(value)) if value == n)
            );
        }
        assert!(matches!(
            next_pipe_frame(&mut ws, &mut outgoing, &mut priority).await,
            Some(PipeWrite::Resource(HostFrame::ResourceEnd { rid: 1 }))
        ));
        assert!(
            matches!(next_pipe_frame(&mut ws, &mut outgoing, &mut priority).await,
            Some(PipeWrite::WebSocket(value)) if value == PRIORITY_BURST - 1)
        );
        assert!(matches!(
            next_pipe_frame(&mut ws, &mut outgoing, &mut priority).await,
            Some(PipeWrite::Resource(HostFrame::ResourceEnd { rid: 2 }))
        ));
    }
}
