use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
};
use futures_util::SinkExt;
use serde::Deserialize;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch},
    time::timeout,
};

use crate::pipe::{HostFrame, MAX_TEXT, WorkerFrame, fits_text_frame};

const CLIENTS: u32 = 32;
const PIPE_QUEUE: usize = 64;
const CLIENT_QUEUE: usize = 16;
const PIPE_BYTES: usize = 2 * MAX_TEXT;
const CLIENT_BYTES: usize = MAX_TEXT;
const CLIENT_SMALL_REPLY_BYTES: usize = 64 * 1024;
const CLIENT_TIMEOUT: Duration = Duration::from_secs(3);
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
        let size = text.len() as u32;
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
        timeout(CLIENT_TIMEOUT, async {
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
        })
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "worker input queue stalled"))?
    }

    pub async fn serve_socket(
        &self,
        mut socket: WebSocket,
        compact: bool,
        participant: bool,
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
            loop {
                let terminal = closed.borrow_and_update().clone();
                if let Some(Terminal::Drop(frame)) = terminal {
                    let _ = send(&mut socket, Message::Close(Some(frame))).await;
                    break;
                }
                tokio::select! {
                    biased;
                    // A cancelled client drops its backlog before the next send.
                    Ok(()) = closed.changed() => {}
                    next = rx.recv() => match next {
                        Some(next) => {
                            if send(&mut socket, Message::Text(next.text.into())).await.is_err() {
                                break;
                            }
                        }
                        None => {
                            if let Some(Terminal::Drain(frame)) = terminal {
                                worker_closed = true;
                                let _ = send(&mut socket, Message::Close(Some(frame))).await;
                            }
                            break;
                        }
                    },
                    incoming = socket.recv(), if terminal.is_none() => {
                        let frame = match incoming {
                            Some(Ok(Message::Text(text))) => {
                                if !fits_text_frame(text.as_str()) {
                                    let _ = send(&mut socket, Message::Close(Some(close(1009, "pipe text limit")))).await;
                                    break;
                                }
                                HostFrame::Text { id, text: text.to_string() }
                            }
                            Some(Ok(Message::Binary(_))) => HostFrame::Binary { id },
                            Some(Ok(Message::Close(_))) => {
                                let _ = timeout(CLIENT_TIMEOUT, socket.flush()).await;
                                break;
                            }
                            Some(Ok(Message::Ping(_))) => {
                                if !matches!(timeout(CLIENT_TIMEOUT, socket.flush()).await, Ok(Ok(()))) {
                                    break;
                                }
                                continue;
                            }
                            Some(Ok(Message::Pong(_))) => continue,
                            _ => break,
                        };
                        if self.forward(frame).await.is_err() {
                            break;
                        }
                    }
                }
            }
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

fn close(code: u16, reason: &'static str) -> CloseFrame {
    CloseFrame {
        code,
        reason: reason.into(),
    }
}

async fn send(socket: &mut WebSocket, message: Message) -> Result<(), ()> {
    timeout(CLIENT_TIMEOUT, socket.send(message))
        .await
        .map_err(|_| ())?
        .map_err(|_| ())
}

#[derive(Deserialize)]
pub struct ChatQuery {
    chat: Option<String>,
}

pub async fn websocket(
    State(bridge): State<Arc<Bridge>>,
    Query(query): Query<ChatQuery>,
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
                .serve_socket(socket, query.chat.as_deref() == Some("compact"),query.chat.as_deref()==Some("participant"), id, None)
                .await;
        })
}

#[cfg(test)]
mod tests {
    use super::*;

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
                        bytes: Arc::new(Semaphore::new(10)),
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
            bytes: Arc::new(Semaphore::new(5)),
            small_reply_bytes: Arc::new(Semaphore::new(1)),
            epoch: None,
        };
        assert!(!bridge.enqueue_text(&client, "too large".into()));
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
        Arc::get_mut(&mut bridge).unwrap().outbound_bytes = Arc::new(Semaphore::new(8));
        let mut receivers = Vec::new();
        for id in 1..=3 {
            let (text, incoming) = mpsc::channel(2);
            let (terminal, closed) = watch::channel(None);
            bridge.clients.lock().unwrap().by_id.insert(
                id,
                Client {
                    text,
                    terminal,
                    bytes: Arc::new(Semaphore::new(5)),
                    small_reply_bytes: Arc::new(Semaphore::new(2)),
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
}
