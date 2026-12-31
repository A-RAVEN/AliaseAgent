use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::listener::ConnectionInfo;
use axum::{
    extract::{
        ConnectInfo, Query, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch},
    time::timeout,
};

use crate::pipe::{HostFrame, MAX_TEXT, WorkerFrame, fits_text_frame};

const CLIENTS: u32 = 32;
const PIPE_QUEUE: usize = 64;
// Slot capacity is derived from the byte budget, including metadata for
// tiny frames. Tokio only allocates queue blocks as they are used.
const CLIENT_QUEUE: usize = CLIENT_BYTES / size_of::<ToClient>();
const PIPE_BYTES: usize = 2 * MAX_TEXT;
const CLIENT_BYTES: usize = MAX_TEXT;
const CLIENT_SMALL_REPLY_BYTES: usize = 64 * 1024;
const WRITE_IDLE: Duration = Duration::from_secs(3);
pub const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

pub struct ToWorker {
    pub frame: HostFrame,
    _bytes: Option<OwnedSemaphorePermit>,
}

struct ToClient {
    text: String,
    _client_bytes: OwnedSemaphorePermit,
    _queue_bytes: OwnedSemaphorePermit,
}

// Sending a terminal state and dropping the queue sender lets the writer drain
// older text before the close frame, without needing a free queue slot.
#[derive(Clone)]
enum Terminal {
    Drain(CloseFrame),
    Drop(CloseFrame),
}

struct Client {
    text: mpsc::Sender<ToClient>,
    terminal: watch::Sender<Option<Terminal>>,
    bytes: Arc<Semaphore>,
    small_reply_bytes: Arc<Semaphore>,
    epoch: Option<u64>,
}

struct Clients {
    accepting: bool,
    next_id: u64,
    mobile_epoch: Option<u64>,
    by_id: HashMap<u64, Client>,
}

pub struct Bridge {
    clients: Mutex<Clients>,
    slots: Arc<Semaphore>,
    mobile_slots: Arc<Semaphore>,
    to_worker: mpsc::Sender<ToWorker>,
    inbound_bytes: Arc<Semaphore>,
    outbound_bytes: Arc<Semaphore>,
    failed: watch::Sender<bool>,
}

impl Bridge {
    pub fn new() -> (Arc<Self>, mpsc::Receiver<ToWorker>, watch::Receiver<bool>) {
        let (to_worker, receiver) = mpsc::channel(PIPE_QUEUE);
        let (failed, failure) = watch::channel(false);
        let bridge = Self {
            clients: Mutex::new(Clients {
                accepting: true,
                next_id: 1,
                mobile_epoch: None,
                by_id: HashMap::new(),
            }),
            slots: Arc::new(Semaphore::new(CLIENTS as usize)),
            mobile_slots: Arc::new(Semaphore::new(CLIENTS as usize)),
            to_worker,
            inbound_bytes: Arc::new(Semaphore::new(PIPE_BYTES)),
            outbound_bytes: Arc::new(Semaphore::new(PIPE_BYTES)),
            failed,
        };
        (Arc::new(bridge), receiver, failure)
    }

    pub fn dispatch(&self, frame: WorkerFrame) -> io::Result<()> {
        let mut clients = self.clients.lock().unwrap();
        match frame {
            WorkerFrame::Ready { .. } => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate worker ready frame",
            )),
            WorkerFrame::Close { id, code, reason } => {
                if let Some(client) = clients.by_id.remove(&id) {
                    let frame = CloseFrame {
                        code,
                        reason: reason.into(),
                    };
                    client.terminal.send_replace(Some(
                        if client.epoch.is_some() && matches!(code, 4001 | 4003) {
                            Terminal::Drop(frame)
                        } else {
                            Terminal::Drain(frame)
                        },
                    ));
                }
                Ok(())
            }
            WorkerFrame::Text { id, text } => {
                let Some(client) = clients.by_id.get(&id) else {
                    return Ok(());
                };
                if !self.enqueue_text(client, text) {
                    let client = clients.by_id.remove(&id).unwrap();
                    client
                        .terminal
                        .send_replace(Some(Terminal::Drop(close(1013, "client queue limit"))));
                }
                Ok(())
            }
            _ => unreachable!("resource frame was routed as a WebSocket frame"),
        }
    }

    fn enqueue_text(&self, client: &Client, text: String) -> bool {
        let size = text.len().max(size_of::<ToClient>()) as u32;
        let Ok(client_bytes) = client.bytes.clone().try_acquire_many_owned(size) else {
            return false;
        };
        // Small replies can progress in an empty client queue even when other
        // clients have exhausted the shared pool with large responses.
        let bytes = client
            .small_reply_bytes
            .clone()
            .try_acquire_many_owned(size)
            .or_else(|_| self.outbound_bytes.clone().try_acquire_many_owned(size));
        let Ok(queue_bytes) = bytes else {
            return false;
        };
        client
            .text
            .try_send(ToClient {
                text,
                _client_bytes: client_bytes,
                _queue_bytes: queue_bytes,
            })
            .is_ok()
    }

    pub fn stop_accepting(&self, clean: bool) {
        let mut clients = self.clients.lock().unwrap();
        clients.accepting = false;
        let frame = if clean {
            close(1001, "worker stopped")
        } else {
            close(1011, "worker unavailable")
        };
        for (_, client) in clients.by_id.drain() {
            client
                .terminal
                .send_replace(Some(Terminal::Drain(frame.clone())));
        }
    }

    pub async fn drain(&self) -> bool {
        timeout(DRAIN_TIMEOUT, async {
            let _desktop = self.slots.acquire_many(CLIENTS).await;
            let _mobile = self.mobile_slots.acquire_many(CLIENTS).await;
        })
        .await
        .is_ok()
    }

    pub fn set_mobile_epoch(&self, epoch: u64) {
        self.clients.lock().unwrap().mobile_epoch = Some(epoch);
    }

    pub fn close_epoch(&self, epoch: u64) {
        let mut clients = self.clients.lock().unwrap();
        if clients.mobile_epoch == Some(epoch) {
            clients.mobile_epoch = None;
        }
        for (_, client) in clients
            .by_id
            .extract_if(|_, client| client.epoch == Some(epoch))
        {
            client
                .terminal
                .send_replace(Some(Terminal::Drop(close(4001, "renew"))));
        }
    }

    pub fn reserve(&self, mobile: bool) -> Result<(u64, OwnedSemaphorePermit), StatusCode> {
        let slots = if mobile {
            &self.mobile_slots
        } else {
            &self.slots
        };
        let slot = slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let mut clients = self.clients.lock().unwrap();
        let id = clients.next_id;
        clients.next_id += 1;
        Ok((id, slot))
    }

    async fn forward(&self, frame: HostFrame) -> io::Result<()> {
        // write_frames owns the stall clock and drops this receiver on
        // failure. A full queue while that writer is advancing is not EOF.
        {
            let bytes = if let HostFrame::Text { text, .. } = &frame {
                Some(
                    self.inbound_bytes
                        .clone()
                        .acquire_many_owned(text.len() as u32)
                        .await
                        .expect("byte semaphore stays open"),
                )
            } else {
                None
            };
            self.to_worker
                .send(ToWorker {
                    frame,
                    _bytes: bytes,
                })
                .await
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "worker input closed"))
        }
    }

    pub async fn serve_socket(
        &self,
        socket: WebSocket,
        connection: ConnectionInfo,
        compact: bool,
        participant: bool,
        pieces: bool,
        id: u64,
        mut mobile: Option<MobilePermit>,
    ) {
        let (tx, mut rx) = mpsc::channel(CLIENT_QUEUE);
        let (terminal, mut closed) = watch::channel(None);
        let epoch = mobile.as_ref().map(|permit| permit.epoch);
        {
            let mut clients = self.clients.lock().unwrap();
            if !clients.accepting || epoch.is_some() && epoch != clients.mobile_epoch {
                return;
            }
            clients.by_id.insert(
                id,
                Client {
                    text: tx,
                    terminal,
                    bytes: Arc::new(Semaphore::new(CLIENT_BYTES)),
                    small_reply_bytes: Arc::new(Semaphore::new(CLIENT_SMALL_REPLY_BYTES)),
                    epoch,
                },
            );
        }
        let mut worker_closed = false;
        let mobile_permit = mobile
            .as_mut()
            .map(|permit| std::mem::take(&mut permit.value));
        if self
            .forward(HostFrame::Open {
                id,
                compact,
                participant,
                mobile_permit,
            })
            .await
            .is_ok()
        {
            if let Some(permit) = mobile.as_mut() {
                permit.release = None;
            }
            let (mut writer, mut reader) = socket.split();
            let missed_pongs = Arc::new(std::sync::atomic::AtomicU8::new(0));
            let missed_for_write = missed_pongs.clone();
            let missed_for_read = missed_pongs.clone();
            let ping_every = participant_ping_interval();
            let write = async {
                let mut ping_tick = if participant {
                    let mut iv = tokio::time::interval(ping_every);
                    iv.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    Some(iv)
                } else {
                    None
                };
                if let Some(iv) = &mut ping_tick {
                    // Consume the immediate first tick so the first Ping fires after one full interval.
                    iv.tick().await;
                }
                loop {
                    let terminal = closed.borrow_and_update().clone();
                    if let Some(Terminal::Drop(frame)) = terminal {
                        let _ = progressing(
                            || connection.written(),
                            writer.send(Message::Close(Some(frame))),
                        )
                        .await;
                        break;
                    }
                    enum WriteEvent {
                        ClosedChanged,
                        Message(Option<ToClient>),
                        Ping,
                    }
                    let ev = if let Some(iv) = &mut ping_tick {
                        tokio::select! {
                            biased;
                            Ok(()) = closed.changed() => WriteEvent::ClosedChanged,
                            next = rx.recv() => WriteEvent::Message(next),
                            _ = iv.tick() => WriteEvent::Ping,
                        }
                    } else {
                        tokio::select! {
                            biased;
                            Ok(()) = closed.changed() => WriteEvent::ClosedChanged,
                            next = rx.recv() => WriteEvent::Message(next),
                        }
                    };
                    let next = match ev {
                        WriteEvent::ClosedChanged => continue,
                        WriteEvent::Ping => {
                            if missed_for_write.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 2 {
                                let _ = progressing(
                                    || connection.written(),
                                    writer.send(Message::Close(Some(close(1001, "ping timeout")))),
                                )
                                .await;
                                break;
                            }
                            if progressing(
                                || connection.written(),
                                writer.send(Message::Ping(Vec::new().into())),
                            )
                            .await
                            .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                        WriteEvent::Message(next) => next,
                    };
                    let Some(next) = next else {
                        if let Some(Terminal::Drain(frame)) = terminal {
                            worker_closed = true;
                            let _ = progressing(
                                || connection.written(),
                                writer.send(Message::Close(Some(frame))),
                            )
                            .await;
                        }
                        break;
                    };
                    // Keep the queue permits until the wire write finishes.
                    // A revocation must interrupt even a progressing send.
                    let sending = progressing(
                        || connection.written(),
                        async {
                            if pieces && next.text.len()>PIECE {
                                for part in text_parts(&next.text) {
                                    writer.send(Message::Text(part.into())).await?;
                                }
                                Ok(())
                            } else {
                                writer.send(Message::Text(next.text.into())).await
                            }
                        },
                    );
                    tokio::pin!(sending);
                    loop {
                        tokio::select! {
                            biased;
                            Ok(()) = closed.changed() => {
                                if matches!(&*closed.borrow(), Some(Terminal::Drop(_))) { return; }
                            }
                            result = &mut sending => {
                                if result.is_err() { return; }
                                break;
                            }
                        }
                    }
                }
            };
            // Keep reading cancellation and heartbeat traffic during a long
            // outbound write. Tungstenite answers ping on the next read.
            let read = async {
                while let Some(Ok(message)) = reader.next().await {
                    let frame = match message {
                        Message::Text(text) if fits_text_frame(&text) => HostFrame::Text {
                            id,
                            text: text.to_string(),
                        },
                        Message::Binary(_) => HostFrame::Binary { id },
                        Message::Pong(_) => {
                            missed_for_read.store(0, std::sync::atomic::Ordering::Relaxed);
                            continue;
                        }
                        Message::Ping(_) => continue,
                        _ => break,
                    };
                    if self.forward(frame).await.is_err() {
                        break;
                    }
                }
            };
            tokio::select! { _ = write => {}, _ = read => {} }
        }
        let accepting = {
            let mut clients = self.clients.lock().unwrap();
            clients.by_id.remove(&id);
            clients.accepting
        };
        if accepting
            && !worker_closed
            && let Err(error) = self.forward(HostFrame::Close { id }).await
        {
            eprintln!("{error}");
            self.failed.send_replace(true);
        }
    }
}

pub struct MobilePermit {
    pub epoch: u64,
    pub id: u64,
    pub value: String,
    pub release: Option<mpsc::OwnedPermit<HostFrame>>,
}

impl Drop for MobilePermit {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release.send(HostFrame::MobileReleasePermit {
                epoch: self.epoch,
                conn_id: self.id,
            });
        }
    }
}

const DEFAULT_PARTICIPANT_PING_MS: u64 = 15_000;
static PARTICIPANT_PING_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(DEFAULT_PARTICIPANT_PING_MS);

fn participant_ping_interval() -> Duration {
    Duration::from_millis(
        PARTICIPANT_PING_MS
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(10),
    )
}

#[cfg(test)]
pub(crate) fn set_participant_ping_ms_for_test(ms: u64) -> u64 {
    PARTICIPANT_PING_MS.swap(ms, std::sync::atomic::Ordering::Relaxed)
}

fn close(code: u16, reason: &'static str) -> CloseFrame {
    CloseFrame {
        code,
        reason: reason.into(),
    }
}

// A timeout sample is only evidence of a stall if the socket itself
// has not accepted another byte. Never restart a partially written frame.
// Browser WebSocket APIs cannot observe progress inside a single message.
// For opt-in peers only, deliver a long JSON document in ordered, TLS-record
// sized messages. No extra queue or second copy of the whole payload.
const PIECE:usize=16*1024;
fn text_parts(mut remaining:&str)->impl Iterator<Item=String>+'_ {
    std::iter::from_fn(move ||{
        if remaining.is_empty(){return None}
        let n=remaining.floor_char_boundary(PIECE.min(remaining.len()));
        let (head,tail)=remaining.split_at(n);
        remaining=tail;
        Some(format!("~{}{}",if remaining.is_empty(){'0'}else{'1'},head))
    })
}

async fn progressing<E>(
    written: impl Fn() -> u64,
    send: impl Future<Output = Result<(), E>>,
) -> Result<(), ()> {
    tokio::pin!(send);
    let mut previous = written();
    loop {
        match timeout(WRITE_IDLE, &mut send).await {
            Ok(result) => return result.map_err(|_| ()),
            Err(_) => {
                let current = written();
                if current == previous {
                    return Err(());
                }
                previous = current;
            }
        }
    }
}

#[derive(Deserialize)]
pub struct ChatQuery {
    chat: Option<String>,
    wire: Option<String>,
}

pub async fn websocket(
    State(bridge): State<Arc<Bridge>>,
    Query(query): Query<ChatQuery>,
    ConnectInfo(connection): ConnectInfo<ConnectionInfo>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let Ok((id, slot)) = bridge.reserve(false) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "WebSocket connection limit",
        )
            .into_response();
    };
    upgrade
        .max_message_size(MAX_TEXT)
        .max_frame_size(MAX_TEXT)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            bridge
                .serve_socket(
                    socket,
                    connection,
                    query.chat.as_deref() == Some("compact"),
                    query.chat.as_deref() == Some("participant"),
                    query.wire.as_deref()==Some("pieces"),
                    id,
                    None,
                )
                .await;
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_transport_browser_parts_preserve_unicode(){
        let text=format!("{}{}","中".repeat(PIECE),"🌍".repeat(PIECE));
        let parts=text_parts(&text).collect::<Vec<_>>();
        assert!(parts.last().unwrap().starts_with("~0"));
        assert!(parts[..parts.len()-1].iter().all(|s|s.starts_with("~1") && s.len()<=PIECE+2));
        assert_eq!(parts.iter().map(|s|&s[2..]).collect::<String>(),text);
    }

    #[tokio::test]
    async fn a_full_client_queue_does_not_block_another_client() {
        let (bridge, _, _) = Bridge::new();
        let (slow, mut slow_rx) = mpsc::channel(1);
        let (fast, mut fast_rx) = mpsc::channel(1);
        let (slow_terminal, slow_closed) = watch::channel(None);
        let (fast_terminal, fast_closed) = watch::channel(None);
        {
            let mut clients = bridge.clients.lock().unwrap();
            for (id, text, terminal) in [(1, slow, slow_terminal), (2, fast, fast_terminal)] {
                clients.by_id.insert(
                    id,
                    Client {
                        text,
                        terminal,
                        bytes: Arc::new(Semaphore::new(2 * size_of::<ToClient>())),
                        small_reply_bytes: Arc::new(Semaphore::new(1)),
                        epoch: None,
                    },
                );
            }
        }
        for (id, text) in [(1, "first"), (1, "next"), (2, "other")] {
            bridge
                .dispatch(WorkerFrame::Text {
                    id,
                    text: text.into(),
                })
                .unwrap();
        }
        assert!(
            matches!(&*slow_closed.borrow(), Some(Terminal::Drop(frame)) if frame.code == 1013)
        );
        assert!(fast_closed.borrow().is_none());
        assert_eq!(fast_rx.recv().await.unwrap().text, "other");
        assert_eq!(slow_rx.recv().await.unwrap().text, "first");
        assert!(slow_rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn bytes_are_bounded_and_close_does_not_need_a_queue_slot() {
        let (bridge, _, _) = Bridge::new();
        let (text, mut incoming) = mpsc::channel(1);
        let (terminal, closed) = watch::channel(None);
        let client = Client {
            text,
            terminal,
            bytes: Arc::new(Semaphore::new(size_of::<ToClient>())),
            small_reply_bytes: Arc::new(Semaphore::new(1)),
            epoch: None,
        };
        assert!(!bridge.enqueue_text(&client, "too large".repeat(size_of::<ToClient>())));
        assert!(bridge.enqueue_text(&client, "reply".into()));
        bridge.clients.lock().unwrap().by_id.insert(1, client);
        bridge
            .dispatch(WorkerFrame::Close {
                id: 1,
                code: 1000,
                reason: "done".into(),
            })
            .unwrap();
        assert!(matches!(&*closed.borrow(), Some(Terminal::Drain(frame)) if frame.code == 1000));
        assert_eq!(incoming.recv().await.unwrap().text, "reply");
        assert!(incoming.recv().await.is_none());
    }

    #[tokio::test]
    async fn fast_client_keeps_small_reply_space_after_shared_pool_fills() {
        let (mut bridge, _, _) = Bridge::new();
        Arc::get_mut(&mut bridge).unwrap().outbound_bytes =
            Arc::new(Semaphore::new(2 * size_of::<ToClient>()));
        let mut receivers = Vec::new();
        for id in 1..=3 {
            let (text, incoming) = mpsc::channel(2);
            let (terminal, closed) = watch::channel(None);
            bridge.clients.lock().unwrap().by_id.insert(
                id,
                Client {
                    text,
                    terminal,
                    bytes: Arc::new(Semaphore::new(size_of::<ToClient>())),
                    small_reply_bytes: Arc::new(Semaphore::new(if id == 3 {
                        size_of::<ToClient>()
                    } else {
                        0
                    })),
                    epoch: None,
                },
            );
            receivers.push((incoming, closed));
        }

        for (id, text) in [(1, "slow"), (2, "slow"), (3, "ok")] {
            bridge
                .dispatch(WorkerFrame::Text {
                    id,
                    text: text.into(),
                })
                .unwrap();
        }
        assert_eq!(bridge.outbound_bytes.available_permits(), 0);
        let (mut fast, closed) = receivers.pop().unwrap();
        assert!(closed.borrow().is_none());
        assert_eq!(fast.recv().await.unwrap().text, "ok");
        assert_eq!(bridge.outbound_bytes.available_permits(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn runtime_transport_progress_extends_active_write_but_not_stalled_write() {
        let written = std::cell::Cell::new(0u64);
        let send = async {
            for _ in 0..6 {
                tokio::time::sleep(Duration::from_secs(1)).await;
                written.set(written.get() + 1);
            }
            Ok::<_, ()>(())
        };
        assert!(progressing(|| written.get(), send).await.is_ok());
        assert_eq!(written.get(), 6);
        let stalled = std::future::pending::<Result<(), ()>>();
        assert!(progressing(|| written.get(), stalled).await.is_err());
    }

    #[tokio::test]
    async fn runtime_transport_two_clients_keep_order_through_burst() {
        let (bridge, _, _) = Bridge::new();
        let mut links = Vec::new();
        for id in 1..=2 {
            let (text, rx) = mpsc::channel(CLIENT_QUEUE);
            let (terminal, closed) = watch::channel(None);
            bridge.clients.lock().unwrap().by_id.insert(
                id,
                Client {
                    text,
                    terminal,
                    bytes: Arc::new(Semaphore::new(CLIENT_BYTES)),
                    small_reply_bytes: Arc::new(Semaphore::new(CLIENT_SMALL_REPLY_BYTES)),
                    epoch: None,
                },
            );
            links.push((rx, closed));
        }
        for n in 0..200 {
            bridge
                .dispatch(WorkerFrame::Text {
                    id: 1,
                    text: n.to_string(),
                })
                .unwrap();
        }
        bridge
            .dispatch(WorkerFrame::Text {
                id: 2,
                text: "heartbeat".into(),
            })
            .unwrap();
        assert_eq!(links[1].0.try_recv().unwrap().text, "heartbeat");
        assert!(links[0].1.borrow().is_none());
        bridge
            .dispatch(WorkerFrame::Close {
                id: 1,
                code: 1000,
                reason: "done".into(),
            })
            .unwrap();
        for n in 0..200 {
            assert_eq!(links[0].0.try_recv().unwrap().text, n.to_string());
        }
        assert!(links[0].0.recv().await.is_none());
        assert!(matches!(&*links[0].1.borrow(),Some(Terminal::Drain(frame)) if frame.code==1000));
        assert_eq!(bridge.outbound_bytes.available_permits(), PIPE_BYTES);
    }

    #[tokio::test(start_paused = true)]
    async fn runtime_transport_slow_duplex_advances_and_abandoned_pipe_releases() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // One byte in flight at a time. Progress comes from actual writes,
        // not incoming pings or an unrelated client's traffic.
        let (mut writer, mut reader) = tokio::io::duplex(1);
        let count = std::cell::Cell::new(0);
        let send = progressing(|| count.get(), async {
            for byte in b"123456" {
                writer.write_all(&[*byte]).await?;
                count.set(count.get() + 1);
            }
            Ok::<_, io::Error>(())
        });
        let read = async {
            for byte in b"123456" {
                tokio::time::sleep(Duration::from_secs(1)).await;
                assert_eq!(reader.read_u8().await.unwrap(), *byte);
            }
        };
        let (result, _) = tokio::join!(send, read);
        assert!(result.is_ok());
        assert_eq!(count.get(), 6);
        writer.write_all(b"A").await.unwrap();
        assert!(
            progressing(|| count.get(), writer.write_all(b"B"))
                .await
                .is_err()
        );
        drop(reader);
        assert!(
            progressing(|| count.get(), writer.write_all(b"C"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn participant_ping_timeout_closes_unresponsive_socket() {
        use axum::{Router, extract::ws::WebSocketUpgrade, routing::get};
        use tokio::net::TcpListener;
        let prev = set_participant_ping_ms_for_test(25);
        struct ResetPing(u64);
        impl Drop for ResetPing {
            fn drop(&mut self) {
                set_participant_ping_ms_for_test(self.0);
            }
        }
        let _reset = ResetPing(prev);

        let (bridge, mut to_worker, _failed) = Bridge::new();
        let b = bridge.clone();
        let app = Router::new().route(
            "/ws",
            get(move |ws: WebSocketUpgrade| {
                let b = b.clone();
                async move {
                    ws.on_upgrade(move |socket| async move {
                        b.serve_socket(
                            socket,
                            ConnectionInfo::default(),
                            false,
                            true,
                            false,
                            99,
                            None,
                        )
                        .await;
                    })
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // Connect as a WebSocket client, then drop nothing and NEVER read frames so Ping is unanswered.
        let (ws_client, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws"))
            .await
            .unwrap();
        let _keep_unresponsive = ws_client;

        let open = tokio::time::timeout(Duration::from_secs(2), to_worker.recv())
            .await
            .expect("open frame")
            .unwrap();
        let conn_id = match open.frame {
            HostFrame::Open {
                id,
                participant: true,
                ..
            } => id,
            _ => panic!("expected participant open frame"),
        };

        let close_frame = tokio::time::timeout(Duration::from_secs(2), to_worker.recv())
            .await
            .expect("dead participant socket should close after missed pongs")
            .unwrap();
        assert!(matches!(close_frame.frame, HostFrame::Close { id } if id == conn_id));
        server.abort();
    }
}
