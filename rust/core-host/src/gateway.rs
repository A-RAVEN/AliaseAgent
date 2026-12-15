//! Model transport for Rust-owned single-chat turns. The native gateway keeps
//! the shared provider/TLS/SSE contract; its model handle never crosses IPC.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};

const REQUEST_ID: i32 = 1; // Each call owns a distinct native model context.
const MAX_ACTIVE: usize = 16;
const MAX_EVENTS: usize = 128;
const MAX_QUEUED_BYTES: usize = 4 * 1024 * 1024;
const MAX_REQUEST_BYTES: usize = 48 * 1024 * 1024;
static GATEWAY_SLOTS: OnceLock<Arc<Semaphore>> = OnceLock::new();

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayRequest {
    pub api_key: String,
    pub base_url: Option<String>,
    pub model: String,
    pub system_prompt: Option<String>,
    pub messages_json: String,
    pub tools_json: Option<String>,
    pub thinking_mode: Option<String>,
    pub thinking_effort: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GatewayEvent {
    Uploaded {
        sha256: String,
        bytes: usize,
    },
    Chunk {
        text: String,
    },
    Thinking {
        json: String,
    },
    ToolCall {
        json: String,
    },
    Done {
        code: i32,
        error: String,
        stop_reason: String,
        input_tokens: i32,
        output_tokens: i32,
        usage: Value,
    },
}

impl GatewayEvent {
    fn failure(error: &str) -> Self {
        Self::Done {
            code: -1,
            error: error.into(),
            stop_reason: String::new(),
            input_tokens: 0,
            output_tokens: 0,
            usage: serde_json::json!({}),
        }
    }
}

#[derive(Clone)]
pub struct Gateway {
    native: Arc<NativeApi>,
    slots: Arc<Semaphore>,
}

impl Gateway {
    pub fn open(sidecar_path: &Path) -> io::Result<Self> {
        Ok(Self {
            native: Arc::new(NativeApi::open(sidecar_path)?),
            slots: Arc::clone(GATEWAY_SLOTS.get_or_init(|| Arc::new(Semaphore::new(MAX_ACTIVE)))),
        })
    }

    pub fn start(&self, request: GatewayRequest) -> io::Result<GatewayCall> {
        self.start_with_upload(request, false)
    }

    pub fn start_with_upload(
        &self,
        request: GatewayRequest,
        observe: bool,
    ) -> io::Result<GatewayCall> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| io::Error::other("gateway requires an active Tokio runtime"))?;
        let request = NativeRequest::try_from(request)?;
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "gateway is at capacity"))?;
        let native = Arc::new(NativeTransport::new(self.native.clone())?);
        let (send, receive) = mpsc::channel(MAX_EVENTS);
        let (done, terminal) = oneshot::channel();
        let call = GatewayCall {
            receive,
            terminal: Some(terminal),
            native: Arc::downgrade(&native),
        };
        runtime.spawn_blocking(move || {
            let _slot = slot;
            let state = Callbacks {
                send,
                native,
                queue_budget: Arc::new(Semaphore::new(MAX_QUEUED_BYTES)),
                overflowed: AtomicBool::new(false),
                terminal: Mutex::new(None),
            };
            // This call returns only after the last native callback has exited.
            state.native.send(&request, &state, observe);
            let outcome = if state.overflowed.load(Ordering::Acquire) {
                GatewayEvent::failure("gateway stream exceeded its queue budget")
            } else {
                state
                    .terminal
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take()
                    .unwrap_or_else(|| {
                        GatewayEvent::failure("gateway exited without a terminal event")
                    })
            };
            drop(state);
            let _ = done.send(outcome);
        });
        Ok(call)
    }
}

pub struct GatewayCall {
    receive: mpsc::Receiver<QueuedEvent>,
    terminal: Option<oneshot::Receiver<GatewayEvent>>,
    native: Weak<NativeTransport>,
}

impl GatewayCall {
    pub async fn next(&mut self) -> Option<GatewayEvent> {
        if let Some(queued) = self.receive.recv().await {
            return Some(queued.event);
        }
        let terminal = self.terminal.as_mut()?;
        let result = terminal.await.ok();
        self.terminal = None;
        result
    }

    pub fn cancel(&self) {
        if let Some(native) = self.native.upgrade() {
            native.cancel();
        }
    }
}

impl Drop for GatewayCall {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct NativeRequest {
    args: [CString; 8],
}

impl TryFrom<GatewayRequest> for NativeRequest {
    type Error = io::Error;

    fn try_from(request: GatewayRequest) -> io::Result<Self> {
        let args = [
            request.api_key,
            request.base_url.unwrap_or_default(),
            request.model,
            request.system_prompt.unwrap_or_default(),
            request.messages_json,
            request.tools_json.unwrap_or_default(),
            request.thinking_mode.unwrap_or_default(),
            request.thinking_effort.unwrap_or_default(),
        ];
        if args.iter().map(String::len).sum::<usize>() > MAX_REQUEST_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "gateway request exceeded its byte budget",
            ));
        }
        let args = args
            .map(CString::new)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "gateway request contained a NUL",
                )
            })?;
        Ok(Self {
            args: args
                .try_into()
                .map_err(|_| io::Error::other("invalid gateway request shape"))?,
        })
    }
}

struct Callbacks {
    send: mpsc::Sender<QueuedEvent>,
    native: Arc<NativeTransport>,
    queue_budget: Arc<Semaphore>,
    overflowed: AtomicBool,
    terminal: Mutex<Option<GatewayEvent>>,
}

struct QueuedEvent {
    event: GatewayEvent,
    _budget: OwnedSemaphorePermit,
}

impl Callbacks {
    fn event(&self, event: GatewayEvent, bytes: usize) {
        if self.overflowed.load(Ordering::Acquire) {
            return;
        }
        let Ok(bytes) = u32::try_from(bytes) else {
            self.overflow();
            return;
        };
        let Ok(budget) = self.queue_budget.clone().try_acquire_many_owned(bytes) else {
            self.overflow();
            return;
        };
        let queued = QueuedEvent {
            event,
            _budget: budget,
        };
        match self.send.try_send(queued) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => self.overflow(),
            Err(mpsc::error::TrySendError::Closed(_)) => self.native.cancel(),
        }
    }

    fn overflow(&self) {
        self.overflowed.store(true, Ordering::Release);
        self.native.cancel();
    }
}

unsafe fn event_text(text: *const c_char) -> String {
    if text.is_null() {
        String::new()
    } else {
        // The callback contract keeps the NUL-terminated string valid here.
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    }
}

unsafe extern "C" fn on_upload(user: *mut c_void, body: *const c_char) {
    use sha2::{Digest, Sha256};
    let state = unsafe { &*user.cast::<Callbacks>() };
    let bytes = unsafe { CStr::from_ptr(body) }.to_bytes();
    state.event(
        GatewayEvent::Uploaded {
            sha256: format!("{:x}", Sha256::digest(bytes)),
            bytes: bytes.len(),
        },
        96,
    );
}

unsafe extern "C" fn on_chunk(user: *mut c_void, text: *const c_char) {
    let (state, text) = unsafe { (&*user.cast::<Callbacks>(), event_text(text)) };
    let bytes = text.len();
    state.event(GatewayEvent::Chunk { text }, bytes);
}

unsafe extern "C" fn on_tool_call(user: *mut c_void, json: *const c_char) {
    let (state, json) = unsafe { (&*user.cast::<Callbacks>(), event_text(json)) };
    let bytes = json.len();
    state.event(GatewayEvent::ToolCall { json }, bytes);
}

unsafe extern "C" fn on_thinking(user: *mut c_void, json: *const c_char) {
    let (state, json) = unsafe { (&*user.cast::<Callbacks>(), event_text(json)) };
    let bytes = json.len();
    state.event(GatewayEvent::Thinking { json }, bytes);
}

unsafe extern "C" fn on_done(
    user: *mut c_void,
    code: i32,
    error: *const c_char,
    stop_reason: *const c_char,
    input_tokens: i32,
    output_tokens: i32,
    usage: *const c_char,
) {
    let state = unsafe { &*user.cast::<Callbacks>() };
    let mut terminal = state
        .terminal
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if terminal.is_none() {
        *terminal = Some(GatewayEvent::Done {
            code,
            error: unsafe { event_text(error) },
            stop_reason: unsafe { event_text(stop_reason) },
            input_tokens,
            output_tokens,
            usage: serde_json::from_str(&unsafe { event_text(usage) })
                .unwrap_or_else(|_| serde_json::json!({})),
        });
    }
    // A complete SSE response can precede HTTP EOF. End the carrier as the
    // original gateway did, and deliver Done only after native callbacks join.
    state.native.cancel();
}

type Observe = unsafe extern "C" fn(*mut c_void, Stream, *mut c_void);
type Create = unsafe extern "C" fn() -> *mut c_void;
type Destroy = unsafe extern "C" fn(*mut c_void);
type Cancel = unsafe extern "C" fn(*mut c_void, i32);
type Stream = unsafe extern "C" fn(*mut c_void, *const c_char);
type Done =
    unsafe extern "C" fn(*mut c_void, i32, *const c_char, *const c_char, i32, i32, *const c_char);
type SendMessage = unsafe extern "C" fn(
    *mut c_void,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    *const c_char,
    Stream,
    Stream,
    Stream,
    Done,
    *mut c_void,
    i32,
) -> i32;

struct NativeApi {
    create: Create,
    destroy: Destroy,
    cancel: Cancel,
    send: SendMessage,
    observe: Option<Observe>,
    #[cfg(windows)]
    _library: windows::Library,
}

#[cfg(not(windows))]
impl NativeApi {
    fn open(_: &Path) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "native gateway requires Windows",
        ))
    }
}

struct NativeTransport {
    api: Arc<NativeApi>,
    handle: NonNull<c_void>,
}

// The native contract permits cancellation on any thread. A request calls
// send exactly once; the last Arc destroys the handle after all users return.
unsafe impl Send for NativeTransport {}
unsafe impl Sync for NativeTransport {}

impl NativeTransport {
    fn new(api: Arc<NativeApi>) -> io::Result<Self> {
        let handle = NonNull::new(unsafe { (api.create)() })
            .ok_or_else(|| io::Error::other("unable to create native model transport"))?;
        Ok(Self { api, handle })
    }

    fn send(&self, request: &NativeRequest, state: &Callbacks, observe: bool) {
        let [key, url, model, system, messages, tools, thinking, effort] =
            request.args.each_ref().map(|value| value.as_ptr());
        unsafe {
            if observe && let Some(register) = self.api.observe {
                register(
                    self.handle.as_ptr(),
                    on_upload,
                    std::ptr::from_ref(state).cast_mut().cast(),
                );
            }
            (self.api.send)(
                self.handle.as_ptr(),
                key,
                url,
                model,
                system,
                messages,
                tools,
                thinking,
                effort,
                on_chunk,
                on_tool_call,
                on_thinking,
                on_done,
                std::ptr::from_ref(state).cast_mut().cast(),
                REQUEST_ID,
            );
        }
    }

    fn cancel(&self) {
        unsafe { (self.api.cancel)(self.handle.as_ptr(), REQUEST_ID) };
    }
}

impl Drop for NativeTransport {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(self.handle.as_ptr()) };
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{FARPROC, FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LoadLibraryExW,
    };

    pub(super) struct Library(HMODULE);

    // Windows module handles may be used from any thread. Symbols are held only
    // by the NativeApi that retains this module reference.
    unsafe impl Send for Library {}
    unsafe impl Sync for Library {}

    impl Drop for Library {
        fn drop(&mut self) {
            unsafe { FreeLibrary(self.0) };
        }
    }

    impl Library {
        fn symbol(&self, name: &CStr) -> io::Result<FARPROC> {
            let address = unsafe { GetProcAddress(self.0, name.as_ptr().cast()) };
            if address.is_none() {
                Err(io::Error::last_os_error())
            } else {
                Ok(address)
            }
        }
    }

    impl NativeApi {
        pub(super) fn open(path: &Path) -> io::Result<Self> {
            if !path.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "native gateway path is not absolute",
                ));
            }
            let resolved = path.canonicalize()?;
            let name: Vec<u16> = resolved.as_os_str().encode_wide().chain(Some(0)).collect();
            let handle = unsafe {
                LoadLibraryExW(
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                )
            };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let library = Library(handle);
            // These exact signatures are declared in sidecar/include/sidecar_api.h.
            Ok(Self {
                create: unsafe {
                    std::mem::transmute::<FARPROC, Create>(
                        library.symbol(c"create_gateway_transport")?,
                    )
                },
                destroy: unsafe {
                    std::mem::transmute::<FARPROC, Destroy>(
                        library.symbol(c"destroy_gateway_transport")?,
                    )
                },
                cancel: unsafe {
                    std::mem::transmute::<FARPROC, Cancel>(
                        library.symbol(c"cancel_gateway_transport")?,
                    )
                },
                send: unsafe {
                    std::mem::transmute::<FARPROC, SendMessage>(
                        library.symbol(c"send_message_with_userdata")?,
                    )
                },
                observe: library
                    .symbol(c"observe_gateway_upload")
                    .ok()
                    .map(|f| unsafe { std::mem::transmute::<FARPROC, Observe>(f) }),
                _library: library,
            })
        }
    }
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    async fn fixture(label: &'static str, stall: bool) -> (String, tokio::task::JoinHandle<()>) {
        sequence(label, stall, 1, None).await
    }

    pub(crate) async fn sequence(
        label: &'static str,
        stall: bool,
        count: usize,
        fail_on: Option<usize>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            for n in 1..=count {
                respond(&listener, label, stall, fail_on == Some(n)).await;
            }
        });
        (url, task)
    }

    async fn respond(listener: &TcpListener, label: &str, stall: bool, fail: bool) {
        let (mut connection, _) = listener.accept().await.unwrap();
        let mut wire = Vec::new();
        let header_end = loop {
            let mut bytes = [0; 4096];
            let read = connection.read(&mut bytes).await.unwrap();
            assert!(read > 0 && wire.len() < 64 * 1024);
            wire.extend_from_slice(&bytes[..read]);
            if let Some(index) = wire.windows(4).position(|part| part == b"\r\n\r\n") {
                break index + 4;
            }
        };
        let header = std::str::from_utf8(&wire[..header_end]).unwrap();
        assert!(header.starts_with("POST /v1/messages HTTP/1.1"));
        assert!(header.contains("x-api-key: synthetic-gateway-test"));
        let length: usize = header
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse().unwrap())
            })
            .unwrap();
        if wire.len() < header_end + length {
            let remaining = header_end + length - wire.len();
            let mut body = vec![0; remaining];
            connection.read_exact(&mut body).await.unwrap();
            wire.extend_from_slice(&body);
        }
        let request: Value =
            serde_json::from_slice(&wire[header_end..header_end + length]).unwrap();
        assert_eq!(request["model"], label);
        assert_eq!(request["stream"], true);

        if fail {
            connection.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 6\r\nConnection: close\r\n\r\nfailed").await.unwrap();
            return;
        }
        let initial = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":5,"cache_read_input_tokens":7}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":label}}),
        ];
        let mut payload = initial
            .iter()
            .map(|event| format!("data: {event}\r\n\r\n"))
            .collect::<String>();
        if stall {
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
            connection.write_all(payload.as_bytes()).await.unwrap();
            // Keep the SSE carrier open until the client cancels.
            let mut byte = [0];
            assert_eq!(
                timeout(Duration::from_secs(8), connection.read(&mut byte))
                    .await
                    .unwrap()
                    .unwrap(),
                0
            );
            return;
        }
        if matches!(label, "summary-carrier" | "split-carrier") {
            let body = request["messages"].to_string();
            let reason = if label == "split-carrier"
                && body.contains("cold-left")
                && body.contains("cold-right")
            {
                "max_tokens"
            } else {
                "end_turn"
            };
            let delta = json!({"type":"message_delta","delta":{"stop_reason":reason}});
            let stop = json!({"type":"message_stop"});
            payload.push_str(&format!("data: {delta}\n\ndata: {stop}\n\n"));
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
            connection.write_all(payload.as_bytes()).await.unwrap();
            let mut byte = [0];
            assert_eq!(
                timeout(Duration::from_secs(8), connection.read(&mut byte))
                    .await
                    .unwrap()
                    .unwrap(),
                0
            );
            return;
        }
        let rest = [
            json!({"type":"content_block_start","index":1,"content_block":{"type":"thinking"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":label}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"signature_delta","signature":"signed-thinking"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":label,"name":"read_file","input":{}}}),
            json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"qa.txt\"}"}}),
            json!({"type":"content_block_stop","index":2}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":3,"cache_creation_input_tokens":11}}),
            json!({"type":"message_stop"}),
        ];
        payload.extend(rest.iter().map(|event| format!("data: {event}\n\n")));
        payload.push_str("data: [DONE]\n\n");
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        connection.write_all(headers.as_bytes()).await.unwrap();
        connection.write_all(payload.as_bytes()).await.unwrap();
    }

    fn request(url: String, model: &str) -> GatewayRequest {
        GatewayRequest {
            api_key: "synthetic-gateway-test".into(),
            base_url: Some(url),
            model: model.into(),
            system_prompt: Some("fixture".into()),
            messages_json: r#"[{"role":"user","content":"fixture"}]"#.into(),
            tools_json: None,
            thinking_mode: None,
            thinking_effort: None,
        }
    }

    async fn collect(mut call: GatewayCall) -> Vec<GatewayEvent> {
        let mut events = Vec::new();
        while let Some(event) = timeout(Duration::from_secs(8), call.next()).await.unwrap() {
            events.push(event);
        }
        events
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn summary_carrier_closes_after_a_single_success() {
        let sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap();
        let gateway = Gateway::open(Path::new(&sidecar)).unwrap();
        let (url, server) = fixture("summary-carrier", false).await;
        let mut input = request(url, "summary-carrier");
        input.thinking_mode = Some("summary".into());
        let events = collect(gateway.start(input).unwrap()).await;
        server.await.unwrap();
        assert!(
            matches!(events.as_slice(), [GatewayEvent::Chunk { .. }, GatewayEvent::Done { code:0,stop_reason,.. }] if stop_reason == "end_turn")
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn native_gateway_streams_tools_thinking_and_usage_and_cancels_independently() {
        let sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").expect("set test DLL path");
        let gateway = Gateway::open(Path::new(&sidecar)).unwrap();
        let (normal, normal_server) = fixture("normal", false).await;
        let (slow, slow_server) = fixture("cancelled", true).await;
        let normal = gateway
            .start_with_upload(request(normal, "normal"), true)
            .unwrap();
        let mut slow = gateway.start(request(slow, "cancelled")).unwrap();
        let normal = tokio::spawn(collect(normal));
        let first = timeout(Duration::from_secs(8), slow.next()).await.unwrap();
        assert_eq!(
            first,
            Some(GatewayEvent::Chunk {
                text: "cancelled".into()
            })
        );
        slow.cancel();
        let cancelled = collect(slow).await;
        assert!(
            matches!(cancelled.as_slice(), [GatewayEvent::Done { code: -1, error, .. }] if error == "cancelled")
        );

        let events = normal.await.unwrap();
        assert!(matches!(events.as_slice(),
          [GatewayEvent::Uploaded{sha256,bytes},GatewayEvent::Chunk { text }, GatewayEvent::Thinking { json: delta },
           GatewayEvent::Thinking { json: final_thinking }, GatewayEvent::ToolCall { json: tool },
           GatewayEvent::Done { code: 0, stop_reason, input_tokens: 5, output_tokens: 3, usage, .. }]
          if sha256.len()==64 && *bytes>0 && text == "normal" && delta.contains("thinking_delta") && final_thinking.contains("signed-thinking") &&
             tool.contains("\"normal\"") && tool.contains("qa.txt") && stop_reason == "tool_use" &&
             usage["cache_read_input_tokens"] == 7 && usage["cache_creation_input_tokens"] == 11));
        normal_server.await.unwrap();
        slow_server.await.unwrap();
    }
}
