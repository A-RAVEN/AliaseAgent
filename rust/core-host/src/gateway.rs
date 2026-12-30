//! Model transport for Rust-owned single-chat turns. The native gateway keeps
//! the shared provider/TLS/SSE contract; its model handle never crosses IPC.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};

const REQUEST_ID: i32 = 1; // Each call owns a distinct native model context.
const MAX_ACTIVE: usize = 16;
const MAX_EVENTS: usize = 128;
const MAX_QUEUED_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const MAX_REQUEST_BYTES: usize = 48 * 1024 * 1024;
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
    pub max_tokens: Option<i64>,
    #[serde(default)]
    pub user_id: Option<String>,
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

/// One transfer slot. Dropping it without sending releases the slot, e.g.
/// when authorization changes while the caller is waiting for admission.
pub struct GatewayReservation {
    gateway: Gateway,
    slot: OwnedSemaphorePermit,
}

pub(crate) type BodyWriter = Box<dyn Fn(&str,&[u8])->bool + Send + Sync>;

impl GatewayReservation {
    pub(crate) fn start_recorded(self, request: GatewayRequest, writer:BodyWriter, on_send: Option<Box<dyn FnOnce() -> bool + Send>>) -> io::Result<GatewayCall> {
        if self.gateway.native.bind_writer.is_none() || self.gateway.native.observe.is_none() {
            return Err(io::Error::other("网关库不支持保存对话原件，未发送请求，请更新配套工具库"));
        }
        self.gateway.start_inner(request,true,Some(self.slot),Some(writer),on_send)
    }
    #[cfg(test)]
    pub fn start_with_upload(
        self,
        request: GatewayRequest,
        observe: bool,
    ) -> io::Result<GatewayCall> {
        self.gateway.start_inner(request, observe, Some(self.slot),None,None)
    }
}

impl Gateway {
    pub fn open(sidecar_path: &Path) -> io::Result<Self> {
        Ok(Self {
            native: Arc::new(NativeApi::open(sidecar_path)?),
            slots: Arc::clone(GATEWAY_SLOTS.get_or_init(|| Arc::new(Semaphore::new(MAX_ACTIVE)))),
        })
    }

    #[cfg(all(test, windows))]
    pub(crate) async fn hold_all_slots(&self) -> OwnedSemaphorePermit {
        Arc::clone(&self.slots).acquire_many_owned(MAX_ACTIVE as u32).await.unwrap()
    }

    /// Admission gate shared with the test-only slot helper.
    pub(crate) fn slots(&self) -> Arc<Semaphore> {
        Arc::clone(&self.slots)
    }

    /// Wraps an already-admitted permit back into a reservation.
    pub(crate) fn reservation(&self, slot: OwnedSemaphorePermit) -> GatewayReservation {
        GatewayReservation {
            gateway: self.clone(),
            slot,
        }
    }

    pub fn start(&self, request: GatewayRequest) -> io::Result<GatewayCall> {
        self.start_with_upload(request, false)
    }

    /// Await admission before checking revocable access to the outbound data.
    pub async fn reserve(&self) -> io::Result<GatewayReservation> {
        let slot = self
            .slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| io::Error::other("gateway is shutting down"))?;
        Ok(GatewayReservation {
            gateway: self.clone(),
            slot,
        })
    }

    pub fn start_with_upload(
        &self,
        request: GatewayRequest,
        observe: bool,
    ) -> io::Result<GatewayCall> {
        self.start_inner(request, observe, None,None,None)
    }

    fn start_inner(
        &self,
        request: GatewayRequest,
        observe: bool,
        reserved: Option<OwnedSemaphorePermit>,
        writer: Option<BodyWriter>,
        on_send: Option<Box<dyn FnOnce() -> bool + Send>>,
    ) -> io::Result<GatewayCall> {
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|_| io::Error::other("gateway requires an active Tokio runtime"))?;
        let request = NativeRequest::try_from(request)?;
        let slots = self.slots.clone();
        let api = self.native.clone();
        let (send, receive) = mpsc::channel(MAX_EVENTS);
        let (done, terminal) = oneshot::channel();
        let (cancel, mut cancelled) = watch::channel(false);
        let active = Arc::new(OnceLock::new());
        let call = GatewayCall {
            receive,
            terminal: Some(terminal),
            cancel,
            active: active.clone(),
        };
        let launch = move |slot: OwnedSemaphorePermit,
                           cancelled: watch::Receiver<bool>,
                           done: oneshot::Sender<GatewayEvent>| {
            let runtime = tokio::runtime::Handle::current();
            tokio::task::spawn_blocking(move || {
                let Ok(native) = NativeTransport::new(api) else {
                    let _ = done.send(GatewayEvent::failure("unable to create model transport"));
                    return;
                };
                let native = Arc::new(native);
                let _ = active.set(Arc::downgrade(&native));
                // Cancel can race registration. Once registered, targeted
                // native cancellation also covers the gap before send.
                if *cancelled.borrow() || send.is_closed() {
                    let _ = done.send(GatewayEvent::failure("cancelled"));
                    return;
                }
                let state = Callbacks {
                    writer,
                    write_failed: std::sync::atomic::AtomicBool::new(false),
                    queue: EventQueue {
                        send,
                        runtime,
                        budget: Arc::new(Semaphore::new(MAX_QUEUED_BYTES)),
                        cancelled,
                    },
                    native,
                    terminal: Mutex::new(None),
                };
                // Count only when conversion and transport setup have succeeded.
                if *state.queue.cancelled.borrow() || state.queue.send.is_closed()
                    || on_send.is_some_and(|dispatch| !dispatch())
                {
                    let _ = done.send(GatewayEvent::failure("cancelled"));
                    return;
                }
                // This call returns only after the last native callback has exited.
                state.native.send(&request, &state, observe);
                let outcome = state
                    .terminal
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take()
                    .unwrap_or_else(|| {
                        GatewayEvent::failure("gateway exited without a terminal event")
                    });
                let outcome=if state.write_failed.load(std::sync::atomic::Ordering::Acquire) {
                    GatewayEvent::failure("对话原件写入失败，已停止传输。请检查可用空间和数据库状态")
                } else { outcome };
                drop(state);
                drop(slot);
                let _ = done.send(outcome);
            });
        };
        if let Some(slot) = reserved {
            // The caller has already rechecked authorization. Never acquire
            // a second slot or join the admission queue again.
            launch(slot, cancelled, done);
        } else {
            // Queued callers own no CURL handles, OS threads or blocking-pool
            // slots, and can cancel without waiting for a peer.
            runtime.spawn(async move {
                let slot = tokio::select! {
                    biased;
                    _ = cancelled.changed() => {
                        let _ = done.send(GatewayEvent::failure("cancelled"));
                        return;
                    }
                    slot = slots.acquire_owned() => slot,
                };
                match slot {
                    Ok(slot) => launch(slot, cancelled, done),
                    Err(_) => {
                        let _ = done.send(GatewayEvent::failure("gateway is shutting down"));
                    }
                }
            });
        }
        Ok(call)
    }
}

pub struct GatewayCall {
    receive: mpsc::Receiver<QueuedEvent>,
    terminal: Option<oneshot::Receiver<GatewayEvent>>,
    cancel: watch::Sender<bool>,
    active: Arc<OnceLock<Weak<NativeTransport>>>,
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
        self.cancel.send_replace(true);
        if let Some(native) = self.active.get().and_then(Weak::upgrade) {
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
    max_tokens: i64,
    user_id: Option<CString>,
}

impl TryFrom<GatewayRequest> for NativeRequest {
    type Error = io::Error;

    fn try_from(request: GatewayRequest) -> io::Result<Self> {
        if request.max_tokens.is_some_and(|limit| limit <= 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "max_tokens must be positive when supplied",
            ));
        }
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
        // Exclude HTTP credentials and the endpoint. The native serializer
        // enforces the final wire-body limit after encoding and escaping.
        if args[2..].iter().map(String::len).sum::<usize>() > MAX_REQUEST_BYTES {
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
        let user_id = match request.user_id {
            Some(ref value) if !value.is_empty() => Some(CString::new(value.as_str()).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "gateway user_id contained a NUL",
                )
            })?),
            _ => None,
        };
        Ok(Self {
            max_tokens: request.max_tokens.unwrap_or_default(),
            user_id,
            args: args
                .try_into()
                .map_err(|_| io::Error::other("invalid gateway request shape"))?,
        })
    }
}

struct Callbacks {
    writer: Option<BodyWriter>,
    write_failed: std::sync::atomic::AtomicBool,
    queue: EventQueue,
    native: Arc<NativeTransport>,
    terminal: Mutex<Option<GatewayEvent>>,
}

struct EventQueue {
    send: mpsc::Sender<QueuedEvent>,
    runtime: tokio::runtime::Handle,
    budget: Arc<Semaphore>,
    cancelled: watch::Receiver<bool>,
}

struct QueuedEvent {
    event: GatewayEvent,
    _budget: OwnedSemaphorePermit,
}

impl Callbacks {
    fn event(&self, event: GatewayEvent, bytes: usize) {
        if !self.queue.push(event, bytes) {
            self.native.cancel();
        }
    }
}

impl EventQueue {
    // Called only on the native transfer thread. Slow readers apply pressure
    // to CURL without blocking Tokio's workers or losing any events.
    fn push(&self, event: GatewayEvent, bytes: usize) -> bool {
        if *self.cancelled.borrow() {
            return false;
        }
        // One large (native-buffer-checked) frame can occupy the whole queue.
        // Asking the semaphore for more than its capacity would never finish.
        let charge = bytes.clamp(1, MAX_QUEUED_BYTES) as u32;
        let mut cancelled = self.cancelled.clone();
        self.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = cancelled.wait_for(|stopped| *stopped) => false,
                result = async {
                    let Ok(permit) = self.budget.clone().acquire_many_owned(charge).await else {
                        return false;
                    };
                    self.send.send(QueuedEvent { event, _budget: permit }).await.is_ok()
                } => result,
            }
        })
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

unsafe extern "C" fn write_body(user:*mut c_void,phase:i32,ptr:*const c_char,len:u64)->i32{
    // C++ joins the curl thread before returning from send. The body may
    // contain NULs or splits in a UTF-8 sequence. Never decode it here.
    let state=unsafe{&*user.cast::<Callbacks>()};
    let ok=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let Ok(size)=usize::try_from(len) else{return false};
        if ptr.is_null() || size>isize::MAX as usize{return false;}
        let bytes=unsafe{std::slice::from_raw_parts(ptr.cast::<u8>(),size)};
        let kind=match phase{0=>"request",1=>"response",2=>"http.status",_=>return false};
        state.writer.as_ref().is_some_and(|write|write(kind,bytes))
    })).unwrap_or(false);
    if !ok {state.write_failed.store(true,std::sync::atomic::Ordering::Release);}
    i32::from(ok)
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

type BodyCallback=unsafe extern "C" fn(*mut c_void,i32,*const c_char,u64)->i32;
type BindWriter=unsafe extern "C" fn(*mut c_void,BodyCallback,*mut c_void);
type Observe = unsafe extern "C" fn(*mut c_void, Stream, *mut c_void);
type SetUserId = unsafe extern "C" fn(*mut c_void, *const c_char);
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
    i64,
) -> i32;

struct NativeApi {
    create: Create,
    destroy: Destroy,
    cancel: Cancel,
    send: SendMessage,
    bind_writer: Option<BindWriter>,
    observe: Option<Observe>,
    set_user_id: Option<SetUserId>,
    #[cfg(windows)]
    _library: Arc<windows::Library>,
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
            if state.writer.is_some() && let Some(bind)=self.api.bind_writer {
                bind(self.handle.as_ptr(), write_body, std::ptr::from_ref(state).cast_mut().cast());
            }
            if observe && let Some(register) = self.api.observe {
                register(
                    self.handle.as_ptr(),
                    on_upload,
                    std::ptr::from_ref(state).cast_mut().cast(),
                );
            }
            if let (Some(setter), Some(uid)) = (self.api.set_user_id, request.user_id.as_ref()) {
                setter(self.handle.as_ptr(), uid.as_ptr());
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
                request.max_tokens,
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
    use std::collections::HashMap;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows_sys::Win32::Foundation::{FARPROC, FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
        LoadLibraryExW,
    };

    pub(super) struct Library(pub(super) HMODULE);

    // Windows module handles may be used from any thread. Symbols are held only
    // by the NativeApi that retains this module reference.
    unsafe impl Send for Library {}
    unsafe impl Sync for Library {}

    impl Drop for Library {
        fn drop(&mut self) {
            unsafe { FreeLibrary(self.0) };
        }
    }

    static LIBRARY_CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<Library>>>> = OnceLock::new();

    impl Library {
        fn cached(resolved: &Path) -> io::Result<Arc<Self>> {
            let cache = LIBRARY_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
            let mut map = cache.lock().unwrap();
            if let Some(existing) = map.get(resolved) {
                return Ok(Arc::clone(existing));
            }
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
            let lib = Arc::new(Library(handle));
            map.insert(resolved.to_path_buf(), Arc::clone(&lib));
            Ok(lib)
        }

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
            let library = Library::cached(&resolved)?;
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
                        library.symbol(c"send_message_with_userdata_v2")?,
                    )
                },
                bind_writer: library.symbol(c"bind_gateway_body_writer").ok()
                    .map(|f| unsafe { std::mem::transmute::<FARPROC, BindWriter>(f) }),
                observe: library
                    .symbol(c"observe_gateway_upload")
                    .ok()
                    .map(|f| unsafe { std::mem::transmute::<FARPROC, Observe>(f) }),
                set_user_id: library
                    .symbol(c"set_gateway_user_id")
                    .ok()
                    .map(|f| unsafe { std::mem::transmute::<FARPROC, SetUserId>(f) }),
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
                respond(&listener, label, stall, fail_on == Some(n), n,None).await;
            }
        });
        (url, task)
    }

    type Gate = (tokio::sync::oneshot::Sender<Value>,tokio::sync::oneshot::Receiver<()>);
    pub(crate) async fn deferred_summary(gate:Gate)->(String,tokio::task::JoinHandle<()>) {
        let listener=TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url=format!("http://{}",listener.local_addr().unwrap());
        (url,tokio::spawn(async move{respond(&listener,"summary-carrier",false,false,1,Some(gate)).await;}))
    }
    async fn respond(listener: &TcpListener, label: &str, stall: bool, fail: bool, n: usize,gate:Option<Gate>) {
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
        if let Some((sent,resume))=gate{
            sent.send(request.clone()).unwrap();
            resume.await.unwrap();
        }
        assert_eq!(request["model"], label);
        assert_eq!(request["stream"], true);
        if matches!(label, "queued-budget" | "long-tool-run") {
            assert_eq!(request["max_tokens"], 393216);
            assert_eq!(request["thinking"]["type"], "adaptive");
            assert_eq!(request["output_config"]["effort"], "max");
        } else if label == "summary-carrier" {
            assert!(request.get("max_tokens").is_none());
        }

        if fail {
            connection.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 6\r\nConnection: close\r\n\r\nfailed").await.unwrap();
            return;
        }
        let initial = [
            json!({"type":"message_start","message":{"usage":{"input_tokens":5,"cache_read_input_tokens":7}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":label}}),
        ];
        let empty_close = n == 3 && label == "empty-close";
        let mut payload = initial
            .iter()
            .take(if empty_close { 1 } else { initial.len() })
            .map(|event| format!("data: {event}\r\n\r\n"))
            .collect::<String>();
        if stall {
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
            connection.write_all(payload.as_bytes()).await.unwrap();
            // Keep the SSE carrier open until the client cancels.
            let mut byte = [0];
            // Windows can reset the socket when the user cancels a live stream.
            match timeout(Duration::from_secs(8), connection.read(&mut byte)).await.unwrap() {
                Ok(0) => {}
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                other => panic!("expected disconnect after cancellation, got {other:?}"),
            }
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
        if matches!(label, "recover-tools" | "blocked-tools" | "empty-close") {
            let tools = request["tools"].as_array().unwrap();
            assert!(!tools.iter().any(|tool| tool["name"] == "load_skill"));
            assert!(!request["system"].as_str().unwrap().contains("load_skill"));
            if n > 1 {
                let last = request["messages"].as_array().unwrap().last().unwrap();
                let result = &last["content"][0];
                assert_eq!(result["type"], "tool_result");
                assert_eq!(result["tool_use_id"], format!("call-{}", n-1));
                assert_eq!(result["is_error"], true);
            }
            if n == 3 {
                assert_eq!(tools.len(), 1);
                assert_eq!(tools[0]["name"], "group_route");
            }
            if empty_close {
                assert!(!payload.contains("text_delta"));
                for block in [
                    json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}),
                    json!({"type":"message_stop"}),
                ] {
                    payload.push_str(&format!("data: {block}\n\n"));
                }
                connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
                connection.write_all(payload.as_bytes()).await.unwrap();
                return;
            }
            let (name, input) = if n == 3 && label == "recover-tools" {
                ("group_route", json!({"pass":false,"message":"当前无法确认。","members":[]}))
            } else {
                ("load_skill", json!({"name":format!("unavailable-{n}")}))
            };
            for block in [
                json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":format!("call-{n}"),"name":name,"input":{}}}),
                json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":input.to_string()}}),
                json!({"type":"content_block_stop","index":1}),
                json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":3}}),
                json!({"type":"message_stop"}),
            ] {
                payload.push_str(&format!("data: {block}\n\n"));
            }
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
            connection.write_all(payload.as_bytes()).await.unwrap();
            return;
        }
        if label == "long-tool-run" {
            // Verify the next wire request actually includes the previous read.
            if n > 1 {
                let last = request["messages"].as_array().unwrap().last().unwrap();
                assert!(
                    last.to_string().contains("fixture file contents"),
                    "missing read at {n}"
                );
            }
            for block in [
                json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":format!("read-{n}"),"name":"read_file","input":{}}}),
                json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"qa.txt\"}"}}),
                json!({"type":"content_block_stop","index":1}),
                json!({"type":"message_delta","delta":{"stop_reason":if n == 52 {"max_tokens"} else {"tool_use"}},"usage":{"output_tokens":if n == 52 {16000} else {3}}}),
                json!({"type":"message_stop"}),
            ] {
                payload.push_str(&format!("data: {block}\n\n"));
            }
            connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").await.unwrap();
            connection.write_all(payload.as_bytes()).await.unwrap();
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
            max_tokens: None,
            user_id: None,
        }
    }

    async fn collect(mut call: GatewayCall) -> Vec<GatewayEvent> {
        let mut events = Vec::new();
        while let Some(event) = timeout(Duration::from_secs(8), call.next()).await.unwrap() {
            events.push(event);
        }
        events
    }

    #[test]
    fn output_budget_requires_a_positive_value_or_absence() {
        let mut input = request(String::new(), "fixture");
        input.max_tokens = Some(0);
        assert!(NativeRequest::try_from(input).is_err());
        let input = request(String::new(), "fixture");
        assert_eq!(NativeRequest::try_from(input).unwrap().max_tokens, 0);
    }

    #[tokio::test]
    async fn slow_readers_apply_backpressure_and_cancellation_wakes_both_waits() {
        for full_by_bytes in [false, true] {
            for stop in [false, true] {
                let (send, mut receive) = mpsc::channel(if full_by_bytes { 2 } else { 1 });
                let (cancel, cancelled) = watch::channel(false);
                let queue = EventQueue {
                    send,
                    runtime: tokio::runtime::Handle::current(),
                    budget: Arc::new(Semaphore::new(MAX_QUEUED_BYTES)),
                    cancelled,
                };
                let (filled, ready) = oneshot::channel();
                let worker = tokio::task::spawn_blocking(move || {
                    let size = if full_by_bytes {
                        MAX_QUEUED_BYTES + 1
                    } else {
                        1
                    };
                    let first = GatewayEvent::Chunk {
                        text: "a".repeat(size),
                    };
                    assert!(queue.push(first, size));
                    filled.send(()).unwrap();
                    queue.push(GatewayEvent::Chunk { text: "b".into() }, 1)
                });
                timeout(Duration::from_secs(5), ready)
                    .await
                    .unwrap()
                    .unwrap();
                assert!(!worker.is_finished());
                if stop {
                    cancel.send_replace(true);
                } else {
                    drop(receive.recv().await.unwrap());
                }
                let sent = timeout(Duration::from_secs(5), worker)
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(sent, !stop);
                let event = receive.recv().await.unwrap().event;
                assert!(
                    matches!(event, GatewayEvent::Chunk { text } if text.starts_with(if stop { 'a' } else { 'b' }))
                );
                assert!(receive.recv().await.is_none());
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn reserved_request_uses_one_slot_and_releases_it_on_abandonment_or_completion() {
        let sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap();
        let mut gateway = Gateway::open(Path::new(&sidecar)).unwrap();
        gateway.slots = Arc::new(Semaphore::new(1));
        let rejected = gateway.reserve().await.unwrap();
        assert_eq!(gateway.slots.available_permits(), 0);
        drop(rejected);
        assert_eq!(gateway.slots.available_permits(), 1);

        let reserved = gateway.reserve().await.unwrap();
        let (url, server) = fixture("reserved", false).await;
        let call = reserved
            .start_with_upload(request(url, "reserved"), true)
            .unwrap();
        let events = collect(call).await;
        assert!(matches!(
            events.first(),
            Some(GatewayEvent::Uploaded { .. })
        ));
        assert!(matches!(
            events.last(),
            Some(GatewayEvent::Done { code: 0, .. })
        ));
        assert_eq!(gateway.slots.available_permits(), 1);
        server.await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn queued_requests_can_cancel_or_resume_and_forward_the_budget() {
        let sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").unwrap();
        let mut gateway = Gateway::open(Path::new(&sidecar)).unwrap();
        // Isolate the admission gate from other concurrent fixture tests.
        gateway.slots = Arc::new(Semaphore::new(MAX_ACTIVE));
        let held = gateway
            .slots
            .clone()
            .acquire_many_owned(MAX_ACTIVE as u32)
            .await
            .unwrap();
        let (url, server) = fixture("queued-budget", false).await;
        let cancelled = gateway.start(request(url.clone(), "unsent")).unwrap();
        let mut input = request(url, "queued-budget");
        input.max_tokens = Some(393216);
        input.thinking_mode = Some("adaptive".into());
        input.thinking_effort = Some("max".into());
        let queued = gateway.start(input).unwrap();
        cancelled.cancel();
        let events = collect(cancelled).await;
        assert!(
            matches!(events.as_slice(), [GatewayEvent::Done { code: -1, error, .. }] if error == "cancelled")
        );
        assert!(queued.active.get().is_none());
        drop(held);
        let events = collect(queued).await;
        assert!(matches!(
            events.last(),
            Some(GatewayEvent::Done { code: 0, .. })
        ));
        server.await.unwrap();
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

    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires ALIASAGENT_TEST_GATEWAY_DLL pointing at the compiled sidecar"]
    async fn repeated_open_and_drop_reuses_cached_library() {
        let sidecar = std::env::var_os("ALIASAGENT_TEST_GATEWAY_DLL").expect("set test DLL path");
        let g1 = Gateway::open(Path::new(&sidecar)).unwrap();
        let g2 = Gateway::open(Path::new(&sidecar)).unwrap();
        assert!(Arc::ptr_eq(&g1.native._library, &g2.native._library));
        drop(g1);
        let g3 = Gateway::open(Path::new(&sidecar)).unwrap();
        assert!(Arc::ptr_eq(&g2.native._library, &g3.native._library));
    }
}
