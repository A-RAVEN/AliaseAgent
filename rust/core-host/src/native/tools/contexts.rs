//! Keep the lease on the blocking thread. Dropping an async tool waiter
//! (notably a cancelled read) does not stop a queued or running FFI call.
use super::*;
use tokio::sync::{OwnedRwLockReadGuard, RwLock};

#[cfg(test)]
mod tests;

type Key = (String, Option<String>);

#[derive(Default)]
struct Entry {
    gate: Arc<RwLock<()>>,
    library: Mutex<Option<PathBuf>>,
}

#[derive(Default)]
pub(crate) struct State {
    closed: bool,
    entries: HashMap<Key, Arc<Entry>>,
    #[cfg(test)]
    dispose: Option<fn(&Path, &str) -> RpcResult>,
}

fn handle(key: &Key) -> String {
    key.1
        .as_ref()
        .map_or_else(|| key.0.clone(), |member| format!("{}::{member}", key.0))
}

pub(super) struct Lease {
    pub(super) handle: String,
    entry: Arc<Entry>,
    _read: OwnedRwLockReadGuard<()>,
}
impl Lease {
    pub(super) fn register(&self, library: &Path) {
        self.entry
            .library
            .lock()
            .unwrap()
            .get_or_insert_with(|| library.to_owned());
    }
}

pub(super) fn enter(
    core: &Core,
    session: &str,
    member: Option<&str>,
    existing: bool,
) -> Result<Lease, RpcError> {
    acquire(core, session, member, existing)?.ok_or_else(|| {
        let key = (session.to_owned(), member.map(str::to_owned));
        RpcError::internal(format!("browser.screenshot: no_session ({})", handle(&key)))
    })
}

// Jobs and screenshots may borrow an existing registration but never recreate it.
pub(super) fn registered(
    core: &Core,
    session: &str,
    member: Option<&str>,
) -> Result<Option<Lease>, RpcError> {
    acquire(core, session, member, true)
}

fn acquire(
    core: &Core,
    session: &str,
    member: Option<&str>,
    existing: bool,
) -> Result<Option<Lease>, RpcError> {
    let key = (session.to_owned(), member.map(str::to_owned));
    let mut state = core.contexts.lock().unwrap();
    if state.closed {
        return Err(RpcError::internal("侧车已停止接收调用"));
    }
    let entry = if existing {
        let Some(entry) = state
            .entries
            .get(&key)
            .filter(|entry| entry.library.lock().unwrap().is_some())
        else {
            return Ok(None);
        };
        entry.clone()
    } else {
        state.entries.entry(key.clone()).or_default().clone()
    };
    let read = entry
        .gate
        .clone()
        .try_read_owned()
        .map_err(|_| RpcError::internal("侧车上下文正在排空"))?;
    Ok(Some(Lease {
        handle: handle(&key),
        entry,
        _read: read,
    }))
}

// chat::drain or chat::idle excludes new turns while a session or member is
// being changed. Screenshot requests may only borrow existing entries.
// Refuse an old-session sweep if a tool could still need its context.
// dispose() is destructive (including spill files) and must never be a preflight.
pub(crate) fn no_contexts(core:&Core,ids:&[String])->Result<(),RpcError>{
    let state=core.contexts.lock().unwrap();
    if state.closed || state.entries.iter().any(|((sid,_),entry)|ids.contains(sid) &&
        (entry.library.lock().unwrap().is_some() || entry.gate.try_write().is_err())) {
        return Err(RpcError::invalid("旧会话仍有工具上下文，未清理"));
    }
    Ok(())
}
pub(crate) async fn dispose(
    core: &Core,
    session: &str,
    member: Option<&str>,
) -> Result<(), RpcError> {
    drain(core, Some((session, member))).await
}
pub(crate) async fn stop(core: &Core) -> Result<(), RpcError> {
    drain(core, None).await
}
async fn drain(core: &Core, scope: Option<(&str, Option<&str>)>) -> Result<(), RpcError> {
    let entries = {
        let mut state = core.contexts.lock().unwrap();
        if scope.is_none() {
            state.closed = true;
        }
        state
            .entries
            .iter()
            .filter(|((sid, member), _)| {
                scope.is_none_or(|(session, target)| {
                    sid == session && target.is_none_or(|t| member.as_deref() == Some(t))
                })
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<Vec<_>>()
    };
    let mut failure = None;
    for (key, entry) in entries {
        let guard = entry.gate.clone().write_owned().await;
        let library = entry.library.lock().unwrap().clone();
        if let Some(library) = library {
            let name = handle(&key);
            let state = core.contexts.clone();
            let entry = entry.clone();
            let worker = tokio::task::spawn_blocking(move || {
                let _exclusive = guard;
                #[cfg(test)]
                let dispose = state
                    .lock()
                    .unwrap()
                    .dispose
                    .unwrap_or(super::native_dispose);
                #[cfg(not(test))]
                let dispose = super::native_dispose;
                let result = dispose(&library, &name)?;
                if result["ok"] != true
                    || !result["disposed"].is_boolean()
                    || result["handle"] != name
                {
                    return Err(RpcError::internal(format!(
                        "dispose_context {name} 未确认排空：{} {}",
                        result["code"].as_str().unwrap_or("invalid_result"),
                        result["error"].as_str().unwrap_or("")
                    )));
                }
                *entry.library.lock().unwrap() = None;
                remove(&mut state.lock().unwrap(), &key, &entry);
                Ok(())
            })
            .await
            .map_err(|err| RpcError::internal(format!("侧车清理线程异常：{err}")))
            .and_then(|v| v);
            if let Err(err) = worker {
                eprintln!(
                    "[rust-worker] pid={} context cleanup failed: {err}",
                    std::process::id()
                );
                failure.get_or_insert(err);
            }
        } else {
            remove(&mut core.contexts.lock().unwrap(), &key, &entry);
        }
    }
    failure.map_or(Ok(()), Err)
}
fn remove(state: &mut State, key: &Key, entry: &Arc<Entry>) {
    if state
        .entries
        .get(key)
        .is_some_and(|current| Arc::ptr_eq(current, entry))
    {
        state.entries.remove(key);
    }
}
