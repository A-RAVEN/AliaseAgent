mod bridge;
mod cli;
mod listener;
mod pipe;

use std::{
    io::{self, Write},
    net::Ipv4Addr,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use axum::{Router, routing::get};
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::TcpListener,
    process::{Child, Command},
    sync::mpsc,
    time::timeout,
};

use bridge::{Bridge, ToWorker};
use cli::Options;
use pipe::{WorkerFrame, read_frame};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const CHILD_EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const PIPE_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::main]
async fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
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
    match run(options).await {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("Rust listener: {error}");
            std::process::exit(1);
        }
    }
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
    let mut child = Command::new(options.worker)
        .args(options.args)
        .env("ALIASAGENT_PIPE_WORKER", "1")
        .env("ALIASAGENT_PIPE_PORT", address.port().to_string())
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
        Ok(Ok(Some(WorkerFrame::Ready {}))) => {}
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
    let router = Router::new()
        .route("/", get(|| async { "AliasAgent test worker ready\n" }))
        .route("/ws", get(bridge::websocket))
        .with_state(bridge.clone());
    println!("  URL:       http://{address}");
    println!("  WebSocket: ws://{address}/ws");
    io::stdout().flush()?;

    let mut exited = None;
    let reason = {
        let serve = axum::serve(listener::LoopbackListener::new(listener), router).into_future();
        let read = async {
            while let Some(frame) = read_frame(&mut output).await? {
                bridge.dispatch(frame)?;
            }
            Ok(Stop::WorkerEof)
        };
        let write = async {
            match write_frames(input, frames).await {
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

    bridge.stop_accepting(reason.is_ok());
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

async fn write_frames(
    mut input: tokio::process::ChildStdin,
    mut frames: mpsc::Receiver<ToWorker>,
) -> io::Result<()> {
    while let Some(frame) = frames.recv().await {
        let mut bytes = serde_json::to_vec(&frame.frame)?;
        bytes.push(b'\n');
        timeout(PIPE_WRITE_TIMEOUT, input.write_all(&bytes))
            .await
            .map_err(|_| {
                io::Error::new(io::ErrorKind::TimedOut, "writing worker pipe timed out")
            })??;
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
