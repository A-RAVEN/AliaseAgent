use super::*;
use std::sync::OnceLock;
pub(super) mod contexts;
mod picture;
static DEFINITIONS: OnceLock<Value> = OnceLock::new();

pub fn definitions(names: &[String]) -> Value {
    let catalog = DEFINITIONS.get_or_init(|| {
        serde_json::from_str(include_str!("tool_definitions.json")).expect("checked tool catalog")
    });
    let mut seen = HashSet::new();
    Value::Array(
        names
            .iter()
            .filter(|s| seen.insert(*s))
            .filter_map(|s| catalog.get(s))
            .cloned()
            .collect(),
    )
}

fn failure(message: impl Into<String>) -> Value {
    json!({"ok":false,"error":message.into()})
}
fn settings(core: &Core) -> Value {
    fs::read(&core.config)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
type Gate = Arc<Mutex<()>>;
static WRITERS: OnceLock<Mutex<HashMap<PathBuf, std::sync::Weak<Mutex<()>>>>> = OnceLock::new();
fn write_gate(path: &Path) -> io::Result<Gate> {
    let key = fs::canonicalize(path)?;
    let key = PathBuf::from(key.to_string_lossy().to_lowercase());
    let mut map = WRITERS.get_or_init(Default::default).lock().unwrap();
    map.retain(|_, v| v.strong_count() > 0);
    if let Some(gate) = map.get(&key).and_then(|g| g.upgrade()) {
        return Ok(gate);
    }
    let gate = Arc::new(Mutex::new(()));
    map.insert(key, Arc::downgrade(&gate));
    Ok(gate)
}

pub async fn execute_scoped(
    core: &Core,
    workspace: &Path,
    session: &str,
    member: Option<&str>,
    template: &Value,
    call_id: &str,
    name: &str,
    input: &Value,
) -> RpcResult {
    if !input.is_object() {
        return Ok(failure("Expected named tool arguments"));
    }
    let cfg = settings(core);
    let mut request = input.clone();
    match name {
        "generate_image" => {
            return picture::generate(core, session, member, template, call_id, input).await;
        }
        "get_current_time" => {
            let now = chrono::Local::now();
            let date = now.format("%Y-%m-%d").to_string();
            let time = now.format("%H:%M:%S").to_string();
            let zone = now.format("%:z").to_string();
            return Ok(
                json!({"ok":true,"datetime":now.to_rfc3339(),"date":date,"time":time,"timezone":zone,
                "content":format!("Current time: {date} {time} {zone}")}),
            );
        }
        "prompt_lookup" | "prompt_draft" => {
            return prompt(core, session, member, name, input).await;
        }
        "run_command" => {
            request = json!({"command":input["command"],"workdir":input["workdir"].as_str().unwrap_or(""),
                "timeout_ms":input["timeout_ms"].as_u64().or_else(||template["command_timeout_ms"].as_u64()).unwrap_or(120000),
                "max_timeout_ms":template["command_max_timeout_ms"].as_u64().unwrap_or(600000)});
        }
        "load_skill" => {
            let slug = input["skill"].as_str().unwrap_or("");
            let skills = core.root.join("skills");
            let folder = skills.join(slug);
            if slug.is_empty()
                || slug.len() > 64
                || slug.starts_with('-')
                || slug.ends_with('-')
                || slug.contains("--")
                || !slug
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || !fs::canonicalize(folder.join("SKILL.md"))
                    .ok()
                    .zip(fs::canonicalize(&skills).ok())
                    .is_some_and(|(file, root)| file.starts_with(root.join(slug)))
            {
                return Ok(failure("技能未生效"));
            }
            request = json!({"skill":slug,"file":input["file"].as_str().unwrap_or("")});
        }
        "read_spill" | "web_fetch" | "web_search" | "write_file" | "edit_file" | "read_image"
        | "read_file" | "grep_file" | "glob_file" | "list_dir" | "browser_navigate"
        | "browser_click" | "browser_type" | "browser_snapshot" => {}
        _ if name.starts_with("mcp__") => return super::mcp::call(core, name, input).await,
        _ => return Ok(failure(format!("Unknown tool: {name}"))),
    }
    if matches!(
        name,
        "web_fetch" | "read_spill" | "run_command" | "load_skill"
    ) {
        request["preview_chars"] = json!(cfg["spill"]["preview_chars"].as_u64().unwrap_or(1000));
    }
    let lease = contexts::enter(core, session, member, false)?;
    invoke(core, workspace, lease, name, request, cfg).await
}

async fn prompt(
    core: &Core,
    session: &str,
    member: Option<&str>,
    name: &str,
    args: &Value,
) -> RpcResult {
    match store::prompt_tool(core, session, member, name, args) {
        Ok(result) => Ok(json!({"ok":true,"content":result.to_string()})),
        Err(err) => Ok(failure(err.message)),
    }
}
async fn invoke(
    core: &Core,
    workspace: &Path,
    lease: contexts::Lease,
    name: &str,
    request: Value,
    cfg: Value,
) -> RpcResult {
    let library = core
        .program
        .join("native")
        .join("sidecar.dll")
        .canonicalize()?;
    let workspace = workspace.to_owned();
    let name = name.to_owned();
    tokio::task::spawn_blocking(move || {
        let gate = matches!(name.as_str(), "write_file" | "edit_file")
            .then(|| write_gate(&workspace))
            .transpose()?;
        let _guard = gate.as_ref().map(|g| g.lock().unwrap());
        native_call(
            &library,
            &workspace,
            &lease.handle,
            &name,
            &request,
            &cfg,
            Some(&lease),
        )
    })
    .await
    .map_err(|_| RpcError::internal("Tool worker stopped"))?
}

fn native_dispose(library: &Path, handle: &str) -> RpcResult {
    native_call(
        library,
        Path::new(""),
        handle,
        "dispose_context",
        &Value::Null,
        &Value::Null,
        None,
    )
}

#[cfg(windows)]
fn native_call(
    library: &Path,
    workspace: &Path,
    handle: &str,
    name: &str,
    input: &Value,
    cfg: &Value,
    lease: Option<&contexts::Lease>,
) -> RpcResult {
    use std::ffi::{CStr, CString, c_char};
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::*;
    type One = unsafe extern "C" fn(*const c_char) -> *const c_char;
    type Two = unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char;
    // Load once per business process. Context and browser state must survive
    // individual calls; function pointers never outlive this module.
    static DLL: OnceLock<Result<usize, i32>> = OnceLock::new();
    static SEARCH: OnceLock<()> = OnceLock::new();
    let loaded = *DLL.get_or_init(|| {
        let filename: Vec<u16> = library.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            let module = LoadLibraryExW(
                filename.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
            );
            if module.is_null() {
                Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
            } else {
                Ok(module as usize)
            }
        }
    });
    let module = loaded.map_err(|errno| {
        eprintln!(
            "[rust-worker] sidecar load failed pid={} path={} win32={errno}",
            std::process::id(),
            library.display()
        );
        RpcError::internal(format!("加载 sidecar.dll 失败（Win32 {errno}）"))
    })?;
    let string =
        |s: &str| CString::new(s).map_err(|_| RpcError::invalid("Invalid NUL in tool argument"));
    let symbol = |s: &str| {
        let key = string(s)?;
        unsafe { GetProcAddress(module as _, key.as_ptr().cast()) }
            .ok_or_else(|| RpcError::internal(format!("Missing sidecar export: {s}")))
    };
    // sidecar_api.h defines two UTF-8 signatures. Result pointers refer to
    // operation-local scratch space and are parsed before the next native call.
    let read = |ptr: *const c_char| -> RpcResult {
        if ptr.is_null() {
            return Err(RpcError::internal("Empty native tool result"));
        }
        Ok(serde_json::from_slice(
            unsafe { CStr::from_ptr(ptr) }.to_bytes(),
        )?)
    };
    let ctx = string(handle)?;
    if name == "dispose_context" {
        let dispose: One = unsafe { std::mem::transmute(symbol("dispose_context")?) };
        return read(unsafe { dispose(ctx.as_ptr()) });
    }
    if name == "browser_screenshot" {
        let screenshot: Two = unsafe { std::mem::transmute(symbol("browser_screenshot")?) };
        let data = string(&input.to_string())?;
        return read(unsafe { screenshot(ctx.as_ptr(), data.as_ptr()) });
    }
    let create: One = unsafe { std::mem::transmute(symbol("create_context")?) };
    // A malformed FFI response can still leave a real context behind.
    lease
        .ok_or_else(|| RpcError::internal("缺少侧车上下文使用权"))?
        .register(library);
    let created = read(unsafe { create(ctx.as_ptr()) })?;
    if created["ok"] != true {
        return Ok(created);
    }
    // get_workspace returns JSON. set_workspace returns plain UTF-8 and
    // succeeds with an empty string. Rebinding resets native edit history.
    let get: One = unsafe { std::mem::transmute(symbol("get_workspace")?) };
    let current = read(unsafe { get(ctx.as_ptr()) })?;
    if current["ok"] != true {
        return Ok(current);
    }
    if current["workspace"].as_str().map(Path::new) != Some(workspace) {
        let set: Two = unsafe { std::mem::transmute(symbol("set_workspace")?) };
        let ws = string(&workspace.to_string_lossy())?;
        let result = unsafe { set(ctx.as_ptr(), ws.as_ptr()) };
        if result.is_null() {
            return Err(RpcError::internal("Workspace returned no result"));
        }
        let error = unsafe { CStr::from_ptr(result) }.to_string_lossy();
        if !error.is_empty() {
            return Ok(failure(error));
        }
    }
    if matches!(name, "web_fetch" | "web_search") {
        let init: One = unsafe { std::mem::transmute(symbol("ensure_search_infra")?) };
        let mut search = cfg["search"].clone();
        if !search.is_object() {
            search = json!({});
        }
        if let Some(provider) = cfg["agent_types"]["general"]["provider"].as_str() {
            let p = &cfg["providers"][provider];
            search["session_model"] = json!({"base_url":p["base_url"],"api_key":p["api_key"]});
        }
        let data = string(&search.to_string())?;
        SEARCH.get_or_init(|| unsafe {
            init(data.as_ptr());
        });
    }
    let operation: Two = unsafe { std::mem::transmute(symbol(name)?) };
    let request = if name == "list_dir" {
        string(input["path"].as_str().unwrap_or(""))?
    } else {
        string(&input.to_string())?
    };
    read(unsafe { operation(ctx.as_ptr(), request.as_ptr()) })
}
#[cfg(not(windows))]
fn native_call(
    _: &Path,
    _: &Path,
    _: &str,
    _: &str,
    _: &Value,
    _: &Value,
    _: Option<&contexts::Lease>,
) -> RpcResult {
    Err(RpcError::internal("Windows sidecar required"))
}

pub async fn status(core: &Core, method: &str, p: &Value) -> RpcResult {
    if method == "mcp.status" {
        return super::mcp::status(core);
    }
    let session = p["sessionId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| RpcError::invalid("缺少 sessionId"))?;
    for key in ["groupId", "memberId"] {
        if !p[key].is_null() && !p[key].is_string() {
            return Err(RpcError::invalid(format!("{key} 必须是字符串或省略")));
        }
    }
    let (sid, member) = match (p["groupId"].as_str(), p["memberId"].as_str()) {
        (Some(group), Some(member)) if !group.is_empty() && !member.is_empty() => {
            (group, Some(member))
        }
        _ => (session, None),
    };
    // A screenshot must never create a context or reset the workspace.
    let lease = contexts::enter(core, sid, member, true)?;
    let handle = lease.handle.clone();
    let cfg = settings(core);
    let screenshot = &cfg["browser"]["screenshot"];
    let number = |key: &str, field: &str, max: u64, default: u64| {
        [&p[key], &screenshot[field]]
            .into_iter()
            .filter_map(Value::as_u64)
            .find(|v| (1..=max).contains(v))
            .unwrap_or(default)
    };
    let request = json!({"quality":number("quality","quality",100,60),
        "maxWidth":number("maxWidth","max_width",u64::MAX,1280)});
    let result = invoke(
        core,
        Path::new(""),
        lease,
        "browser_screenshot",
        request,
        cfg,
    )
    .await?;
    if result["ok"] != true || result["image"].as_str().is_none_or(str::is_empty) {
        return Err(RpcError::internal(format!(
            "browser.screenshot {handle} 失败：{} {}",
            result["code"].as_str().unwrap_or("invalid_response"),
            result["error"].as_str().unwrap_or("没有图像")
        )));
    }
    Ok(json!({"ok":true,"image":result["image"],
        "mime":result["mime"].as_str().filter(|s|!s.is_empty()).unwrap_or("image/jpeg"),
        "width":result["width"].as_u64().unwrap_or_default(),
        "height":result["height"].as_u64().unwrap_or_default(),
        "byteLength":result["byteLength"].as_u64().unwrap_or_default(),
        "url":result["url"].as_str().unwrap_or_default(),
        "title":result["title"].as_str().unwrap_or_default()}))
}
