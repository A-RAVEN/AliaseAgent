use std::{
    future::Future,
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use axum::{
    extract::connect_info::Connected,
    serve::{IncomingStream, Listener},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch},
};

use crate::pipe::HostFrame;

const TCP_CONNECTIONS: usize = 96;

// Leave TCP capacity for short HTTP requests and pending handshakes with
// 32 WebSockets, 32 SSE streams and 16 active resource requests.
pub struct LoopbackListener {
    listener: TcpListener,
    slots: Arc<Semaphore>,
    stop: Option<watch::Receiver<bool>>,
}

pub struct Connection {
    stream: TcpStream,
    _slot: OwnedSemaphorePermit,
    info: ConnectionInfo,
    stop: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
    stop_seen: bool,
}

#[derive(Clone, Default)]
pub struct ConnectionInfo(Arc<ConnectionState>);

#[derive(Default)]
struct ConnectionState {
    bytes: AtomicU64,
    upgraded: AtomicBool,
    write_failed: AtomicBool,
    delivery: Mutex<Option<Delivery>>,
}

struct Delivery {
    bytes_before: u64,
    rid: u64,
    epoch: u64,
    control: mpsc::OwnedPermit<HostFrame>,
}

impl ConnectionInfo {
    pub(crate) fn written(&self) -> u64 {
        self.0.bytes.load(Ordering::Relaxed)
    }


    pub fn upgraded(&self) {
        self.0.upgraded.store(true, Ordering::Relaxed);
    }

    pub fn track_delivery(&self, rid: u64, epoch: u64, control: mpsc::OwnedPermit<HostFrame>) {
        let delivery = Delivery {
            bytes_before: self.0.bytes.load(Ordering::Relaxed),
            rid,
            epoch,
            control,
        };
        *self.0.delivery.lock().unwrap() = Some(delivery);
        let info = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if let Some(state) = info.upgrade() {
                ConnectionInfo(state).finish(false);
            }
        });
    }

    fn finish(&self, shutdown_complete: bool) {
        if let Some(delivery) = self.0.delivery.lock().unwrap().take() {
            delivery.control.send(HostFrame::ResourceDelivered {
                rid: delivery.rid,
                epoch: delivery.epoch,
                delivered: shutdown_complete
                    && !self.0.write_failed.load(Ordering::Relaxed)
                    && self.0.bytes.load(Ordering::Relaxed) > delivery.bytes_before,
            });
        }
    }
}

impl Connected<IncomingStream<'_, LoopbackListener>> for ConnectionInfo {
    fn connect_info(stream: IncomingStream<'_, LoopbackListener>) -> Self {
        stream.io().info.clone()
    }
}

impl LoopbackListener {
    pub fn new(listener: TcpListener) -> Self {
        Self {
            listener,
            slots: Arc::new(Semaphore::new(TCP_CONNECTIONS)),
            stop: None,
        }
    }

    pub fn mobile(listener: TcpListener, stop: watch::Receiver<bool>) -> Self {
        Self {
            stop: Some(stop),
            ..Self::new(listener)
        }
    }
}

impl Listener for LoopbackListener {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        let slot = self
            .slots
            .clone()
            .acquire_owned()
            .await
            .expect("TCP semaphore stays open");
        let (stream, address) = Listener::accept(&mut self.listener).await;
        (
            Connection {
                stream,
                _slot: slot,
                info: ConnectionInfo::default(),
                stop_seen: false,
                stop: self.stop.clone().map(
                    |mut signal| -> Pin<Box<dyn Future<Output = ()> + Send>> {
                        Box::pin(async move {
                            let _ = signal.wait_for(|stopped| *stopped).await;
                        })
                    },
                ),
            },
            address,
        )
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

impl Connection {
    pub(crate) fn info(&self) -> ConnectionInfo {
        self.info.clone()
    }

    fn stopped(&mut self, cx: &mut Context<'_>) -> bool {
        if self.info.0.upgraded.load(Ordering::Relaxed) {
            return false;
        }
        self.stop_seen |= !self.stop_seen
            && self
                .stop
                .as_mut()
                .is_some_and(|stop| stop.as_mut().poll(cx).is_ready());
        self.stop_seen
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.info.finish(false);
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.stopped(cx) {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.stopped(cx) {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        let result = Pin::new(&mut self.stream).poll_write(cx, buf);
        if let Poll::Ready(Ok(n)) = result {
            self.info.0.bytes.fetch_add(n as u64, Ordering::Relaxed);
        } else if matches!(result, Poll::Ready(Err(_))) {
            self.info.0.write_failed.store(true, Ordering::Relaxed);
        }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.stream).poll_shutdown(cx);
        if let Poll::Ready(ref result) = result {
            self.info.finish(result.is_ok());
        }
        result
    }
}
