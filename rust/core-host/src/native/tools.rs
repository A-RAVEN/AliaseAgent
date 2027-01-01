use super::*;
use std::sync::OnceLock;
mod catalog;
pub(super) mod contexts;
mod picture;
mod symbols;
pub(super) mod video_generation;
pub(super) use catalog::{available, names, ready, start};

pub fn definitions(names: &[String]) -> Value {
    let catalog = catalog::current();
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

pub(in crate::native) fn normalize_search_args(name: &str, args: &mut Value) -> Result<(), String> {
    if !matches!(name, "grep_file" | "glob_file") {
        return Ok(());
    }
    let Some(obj) = args.as_object_mut() else {
        return Ok(());
    };
    let root_val = obj.get("root").cloned();
    let path_val = obj.get("path").cloned();
    let root_str = root_val
        .as_ref()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let path_str = path_val
        .as_ref()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let (Some(r), Some(p)) = (root_str, path_str) {
        let norm = |s: &str| {
            let s = s.replace('\\', "/");
            s.trim_end_matches('/').to_owned()
        };
        if norm(r) != norm(p) {
            return Err(format!(
                "{name}: 不能同时提供冲突的 root ({r}) 与 path ({p})，请仅使用 root"
            ));
        }
        obj.remove("path");
    } else if root_str.is_none() {
        if let Some(p) = path_str {
            obj.insert("root".into(), json!(p));
            obj.remove("path");
        } else if path_val.as_ref().is_some_and(|v| !v.is_null() && !v.is_string()) {
            return Err("path must be a directory path".into());
        }
    }
    Ok(())
}
fn settings(core: &Core) -> Value {
    fs::read(&core.config)
        .ok()
        .and_then(|b| {
            serde_json::from_slice(b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b)).ok()
        })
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
    if !name.starts_with("mcp__") && !available(name) {
        return Ok(failure(format!("Unknown tool: {name}")));
    }
    if name == "read_image"
        && let Some(path) = input["path"].as_str().filter(|s| !s.is_empty())
    {
        if !resources::local_name(path) {
            return Ok(failure("仅支持本地图片路径"));
        }
        let path = workspace.join(path);
        // Let the DLL keep its existing diagnostics for missing files/directories.
        if path.is_file() && let Err(e) = resources::ordinary_image(&core.root, &path) {
            return Ok(failure(e.message));
        }
    }
    let cfg = settings(core);
    let mut request = input.clone();
    if let Err(err) = normalize_search_args(name, &mut request) {
        return Ok(failure(err));
    }
    match name {
        "generate_image" => {
            return picture::generate(core, session, member, template, call_id, input).await;
        }
        "generate_video" => return Ok(failure("视频生成需要群内执行权限")),
        "video_status" | "video_cancel" => {
            return super::video_jobs::tool(core, session, member, template, call_id, name, input).await;
        }
        "find_symbol" => {
            let ws = workspace.to_owned();
            let args = input.clone();
            return tokio::task::spawn_blocking(move || symbols::run(&ws, &args))
                .await
                .map_err(|_| RpcError::internal("Symbol lookup worker stopped"));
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
                "grace_ms":store::grace(&cfg),"_job":template["_job"].as_str().unwrap_or(""),
                "_scope":template["_jobScope"].as_str().unwrap_or("")});
        }
        "job_output" | "job_list" | "job_kill" => {
            request["_scope"] = json!(template["_jobScope"].as_str().unwrap_or(""));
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
        _ if name.starts_with("mcp__") => {
            return super::mcp::call(
                core,
                name,
                input,
                None,
                &template["_mcpSources"][name],
                None,
            )
            .await;
        }
        _ => return Ok(failure(format!("Unknown tool: {name}"))),
    }
    if matches!(
        name,
        "web_fetch" | "read_spill" | "run_command" | "load_skill"
    ) {
        request["preview_chars"] = json!(cfg["spill"]["preview_chars"].as_u64().unwrap_or(1000));
    }
    if name == "read_spill"
        && let Some(max_bytes) = template["_maxSpillBytes"].as_u64().filter(|&n| n > 0)
    {
        request["max_limit_bytes"] = json!(max_bytes);
    }
    let lease = if name.starts_with("job_") {
        let Some(lease) = contexts::registered(core, session, member)? else {
            return Ok(if name == "job_list" {
                json!({"ok":true,"jobs":[]})
            } else {
                failure("找不到该上下文和执行授权下的作业")
            });
        };
        lease
    } else {
        contexts::enter(core, session, member, false)?
    };
    // For a group command the watcher is the sole DLL kill writer. The
    // member request has already been arbitrated and waits for its scoped result.
    if name == "job_kill" && member.is_some() {
        request["wait"] = json!(true);
        return invoke(core, workspace, lease, "job_status", request).await;
    }
    invoke(core, workspace, lease, name, request).await
}

pub(in crate::native) async fn observe_command(
    core: &Core,
    sid: &str,
    member: Option<&str>,
    id: &str,
    scope: &str,
    kill: bool,
) -> RpcResult {
    let lease = contexts::registered(core, sid, member)?
        .ok_or_else(|| RpcError::internal("找不到该上下文和执行授权下的作业"))?;
    invoke(
        core,
        Path::new(""),
        lease,
        if kill { "job_kill" } else { "job_status" },
        json!({"job_id":id,"_scope":scope}),
    )
    .await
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
) -> RpcResult {
    let library = core.sidecar.canonicalize()?;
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
    lease: Option<&contexts::Lease>,
) -> RpcResult {
    use std::ffi::{CStr, CString, c_char};
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::*;
    type Zero = unsafe extern "C" fn() -> *const c_char;
    type One = unsafe extern "C" fn(*const c_char) -> *const c_char;
    type Two = unsafe extern "C" fn(*const c_char, *const c_char) -> *const c_char;
    // Load once per business process. Context and browser state must survive
    // individual calls; function pointers never outlive this module.
    static DLL: OnceLock<Result<usize, i32>> = OnceLock::new();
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
    // sidecar_api.h defines UTF-8 signatures. Result pointers refer to
    // operation-local scratch space and are parsed before the next native call.
    let read = |ptr: *const c_char| -> RpcResult {
        if ptr.is_null() {
            return Err(RpcError::internal("Empty native tool result"));
        }
        Ok(serde_json::from_slice(
            unsafe { CStr::from_ptr(ptr) }.to_bytes(),
        )?)
    };
    // Machine-wide discovery must not create contexts or touch a workspace.
    if matches!(name, "browser_available" | "get_search_providers") {
        let probe: Zero = unsafe { std::mem::transmute(symbol(name)?) };
        return read(unsafe { probe() });
    }
    if name == "ensure_search_infra" {
        let init: One = unsafe { std::mem::transmute(symbol(name)?) };
        let data = string(&input.to_string())?;
        return read(unsafe { init(data.as_ptr()) });
    }
    let ctx = string(handle)?;
    if name == "dispose_context" {
        let dispose: One = unsafe { std::mem::transmute(symbol("dispose_context")?) };
        return read(unsafe { dispose(ctx.as_ptr()) });
    }
    if name.starts_with("job_") {
        let operation: Two = unsafe { std::mem::transmute(symbol(name)?) };
        let data = string(&input.to_string())?;
        return read(unsafe { operation(ctx.as_ptr(), data.as_ptr()) });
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
    let result = invoke(core, Path::new(""), lease, "browser_screenshot", request).await?;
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

#[cfg(test)]
mod command_tests {
    use super::*;
    #[test]
    fn command_settings_and_schema() {
        for bad in [json!(null), json!(0), json!(600001), json!(-1), json!("2")] {
            assert_eq!(store::grace(&json!({"command":{"grace_ms":bad}})), 5000);
        }
        assert_eq!(store::grace(&json!({"command":{"grace_ms":27}})), 27);
        let defs =
            definitions(&["run_command", "job_output", "job_kill", "job_list"].map(str::to_owned));
        assert_eq!(defs.as_array().unwrap().len(), 4);
        assert!(
            defs[0]["input_schema"]["properties"]
                .get("timeout_ms")
                .is_none()
        );
    }

    #[tokio::test]
    async fn jobs_before_any_command_are_empty() {
        let root = std::env::temp_dir().join(format!("alias-jobs-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let scope = new_id();
        let template = json!({"_jobScope":scope});
        for name in ["job_output", "job_kill", "job_list"] {
            let result = execute_scoped(
                &core,
                &root,
                "s",
                Some("m"),
                &template,
                "call",
                name,
                &json!({"job_id":scope}),
            )
            .await
            .unwrap();
            if name == "job_list" {
                assert_eq!(result, json!({"ok":true, "jobs":[]}));
            } else {
                assert_eq!(result, failure("找不到该上下文和执行授权下的作业"));
            }
        }
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn files_real_sidecar() {
        let root = std::env::temp_dir().join(format!("alias-local-{}", new_id()));
        for sub in ["a", "b"] { fs::create_dir_all(root.join(sub)).unwrap(); }
        let mut core = crate::native::fixture::core(&root);
        core.sidecar = PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
        let file = root.join("共享.txt");
        let call = |who: &'static str, name: &'static str, input: Value| {
            let (core, ws) = (core.clone(), root.join(who));
            async move {
                execute_scoped(&core, &ws, who, Some("m"), &json!({}), "c", name, &input)
                    .await.unwrap()
            }
        };
        let written = call("a", "write_file", json!({"path":file,"content":"old"})).await;
        assert_eq!(written["ok"], true, "{written}");
        for who in ["a", "b"] {
            let read = call(who,"read_file",json!({"path":"../共享.txt"})).await;
            assert!(read["content"].as_str().unwrap().contains("old"), "{read}");
        }
        let edit = json!({"path":file,"edits":[{"old_text":"old","new_text":"updated"}]});
        let changed = call("a", "edit_file", edit.clone()).await;
        assert_eq!(changed["ok"], true, "{changed}");
        let stale = call("b","edit_file",edit).await;
        assert_eq!(stale["code"], "stale", "{stale}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "updated");
        fs::write(root.join("pic.png"), include_bytes!("../../../../sidecar/test/fixtures/images/tiny.png")).unwrap();
        let image = call("b","read_image",json!({"path":"../pic.png"})).await;
        assert_eq!(image["image"]["width"], 4, "{image}");
        for dir in ["attachments", "generated-images"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            let managed = root.join(dir).join("pic.png");
            fs::copy(root.join("pic.png"), &managed).unwrap();
            let denied = call("a","read_image",json!({"path":managed})).await;
            assert!(denied["error"].as_str().unwrap().contains("attachment:ID"));
        }
        contexts::stop(&core).await.unwrap();
        drop(core);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "requires the matching locally built DLL"]
    async fn command_real_sidecar() {
        let root = std::env::temp_dir().join(format!("alias-command-{}", new_id()));
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.sidecar = PathBuf::from(std::env::var_os("ALIASAGENT_TEST_COMMAND_DLL").unwrap());
        let sid = new_id();
        let t = json!({"command_timeout_ms":1,"_jobScope":"first","_job":new_id()});
        let call = |name: &'static str, input: Value| {
            let (core, root, sid, t) = (core.clone(), root.clone(), sid.clone(), t.clone());
            async move {
                execute_scoped(&core, &root, &sid, Some("m"), &t, "c", name, &input)
                    .await
                    .unwrap()
            }
        };
        let cmd = json!({"command":"[Console]::Write('始');[Console]::Error.Write('错误');Start-Sleep -Milliseconds 1800;[Console]::Write('终');exit 7","timeout_ms":1});
        for ms in [5000, 1100] {
            let set = store::handle(&core, "command.setGrace", &json!({"graceMs":ms}))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(set["graceMs"], ms);
            let future = call("run_command", cmd.clone());
            tokio::pin!(future);
            let mut observed = false;
            let r = loop {
                tokio::select! {
                    value=&mut future=>break value,
                    _=tokio::time::sleep(std::time::Duration::from_millis(80))=>{
                        if let Ok(v)=observe_command(&core,&sid,Some("m"),t["_job"].as_str().unwrap(),"first",false).await{
                            observed |= v["status"]=="running" && v["stdout"]=="始" && v["stderr"]=="错误";
                        }
                    }
                }
            };
            println!(
                "command={} grace={ms} before_return={observed} result={r}",
                cmd["command"]
            );
            assert!(observed);
            if ms == 5000 {
                assert_eq!(r["exit_code"], 7);
                assert_eq!(r["stdout"], "始终");
                assert_eq!(r["stderr"], "错误");
                assert!(r.get("job_id").is_none());
            } else {
                assert_eq!(r["status"], "running");
                let id = r["job_id"].clone();
                let list = call("job_list", json!({})).await;
                assert_eq!(list["jobs"][0]["job_id"], id);
                let other = observe_command(
                    &core,
                    &sid,
                    Some("m"),
                    id.as_str().unwrap(),
                    "second",
                    false,
                )
                .await
                .unwrap();
                assert_eq!(other["ok"], false);
                let done = call("job_output", json!({"job_id":id,"wait":true})).await;
                println!("result={done}");
                assert_eq!(done["status"], "failed");
                assert_eq!(done["exit_code"], 7);
                assert_eq!(done["stdout"], "始终");
                assert_eq!(done["stderr"], "错误");
            }
        }
        contexts::dispose(&core, &sid, None).await.unwrap();
        drop(core);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn normalize_search_args_maps_path_alias_and_rejects_conflict() {
        let mut a = json!({"pattern": "foo", "path": "src/backend"});
        normalize_search_args("grep_file", &mut a).unwrap();
        assert_eq!(a["root"], "src/backend");
        assert!(a.get("path").is_none());

        let mut b = json!({"pattern": "*.rs", "root": Value::Null, "path": "rust/core-host"});
        normalize_search_args("glob_file", &mut b).unwrap();
        assert_eq!(b["root"], "rust/core-host");
        assert!(b.get("path").is_none());

        let mut same = json!({"pattern": "x", "root": "src\\a/", "path": "src/a"});
        normalize_search_args("grep_file", &mut same).unwrap();
        assert_eq!(same["root"], "src\\a/");
        assert!(same.get("path").is_none());

        let mut conflict = json!({"pattern": "x", "root": "src/a", "path": "src/b"});
        let err = normalize_search_args("grep_file", &mut conflict).unwrap_err();
        assert!(err.contains("冲突"), "{err}");
    }
}
