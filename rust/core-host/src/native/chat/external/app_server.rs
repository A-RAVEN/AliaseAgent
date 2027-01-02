use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::{HashSet, VecDeque},
    env, fs,
    path::Path,
};
use tokio::time::{Duration, timeout};

// Look up the current user's registered package even when Windows prevents
// listing Program Files\WindowsApps. The package version is not hard coded.
#[cfg(windows)]
fn registered_codex_dirs() -> Vec<PathBuf> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let packages = wide(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages",
    );
    let mut h = null_mut();
    let mut dirs = vec![];
    // All registry keys are read-only and the single handle is closed below.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, packages.as_ptr(), 0, KEY_READ, &mut h) } != 0 {
        return dirs;
    }
    let mut name = [0u16; 256];
    let mut path = [0u16; 4096];
    for index in 0.. {
        let mut len = name.len() as u32;
        if unsafe {
            RegEnumKeyExW(
                h,
                index,
                name.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        } != 0
        {
            break;
        }
        if !String::from_utf16_lossy(&name[..len as usize]).starts_with("OpenAI.Codex_") {
            continue;
        }
        let mut bytes = std::mem::size_of_val(&path) as u32;
        if unsafe {
            RegGetValueW(
                h,
                name.as_ptr(),
                wide("PackageRootFolder").as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                path.as_mut_ptr().cast(),
                &mut bytes,
            )
        } == 0
            && let Some(end) = path.iter().position(|&c| c == 0)
            && let Ok(location) = String::from_utf16(&path[..end])
        {
            let installed = PathBuf::from(location);
            if installed.is_absolute() {
                dirs.push(installed.join("app/resources"))
            }
        }
    }
    unsafe {
        RegCloseKey(h);
    }
    dirs
}

fn candidates() -> Vec<PathBuf> {
    let mut dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect::<Vec<_>>();
    if cfg!(windows) {
        #[cfg(windows)]
        dirs.extend(registered_codex_dirs());
        if let Some(program) = env::var_os("ProgramFiles") {
            let root = PathBuf::from(program).join("WindowsApps");
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    if entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("OpenAI.Codex_")
                    {
                        dirs.push(entry.path().join("app/resources"));
                    }
                }
            }
        }
        for (name, suffix) in [
            ("APPDATA", "npm"),
            ("APPDATA", "npm/node_modules/@openai/codex/bin"),
            ("LOCALAPPDATA", "Volta/bin"),
            ("USERPROFILE", "scoop/shims"),
            ("USERPROFILE", ".volta/bin"),
            ("APPDATA", "fnm/aliases/default"),
        ] {
            if let Some(base) = env::var_os(name) {
                dirs.push(PathBuf::from(base).join(suffix));
            }
        }
    }
    let names: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd", "codex.bat"]
    } else {
        &["codex"]
    };
    let mut seen = HashSet::new();
    dirs.into_iter()
        .flat_map(|p| names.iter().map(move |n| p.join(n)))
        .filter(|p| p.is_absolute() && seen.insert(p.clone()) && p.is_file())
        .collect()
}

// Never probe a PATH shim or provider command with the managed account.
// Require the registered publisher AND its protected package directory.
fn official_codex() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let apps = PathBuf::from(env::var_os("ProgramFiles")?).join("WindowsApps");
        for dir in registered_codex_dirs() {
            let package = dir.parent()?.parent()?;
            let name = package.file_name()?.to_str()?;
            let exe = dir.join("codex.exe");
            if package.parent() == Some(apps.as_path())
                && name.starts_with("OpenAI.Codex_")
                && name.ends_with("__2p2nqsd0c76g0")
                && exe.is_file()
                && [package, dir.parent()?, &dir, &exe]
                    .iter()
                    .all(|p| matches!(storage::redirected(p), Ok(false)))
            {
                return Some(exe);
            }
        }
    }
    None
}

pub(crate) fn codex_path() -> Option<PathBuf> {
    official_codex()
}

pub(crate) fn known_codex(path: &Path) -> bool {
    // Compare only against already-discovered files. In particular do not
    // stat an arbitrary UNC target supplied by a paired mobile client.
    if !path.is_absolute() {
        return false;
    }
    official_codex().iter().any(|candidate| {
        candidate == path
            || (cfg!(windows)
                && candidate
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&path.to_string_lossy()))
    })
}

fn proxy_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let chosen = if raw.contains('=') {
        let protocols = raw
            .split(';')
            .filter_map(|part| part.split_once('='))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim()))
            .collect::<HashMap<_, _>>();
        protocols
            .get("https")
            .or_else(|| protocols.get("http"))
            .copied()?
    } else {
        raw
    };
    if chosen.is_empty() || chosen.chars().any(char::is_whitespace) {
        return None;
    }
    Some(if chosen.contains("://") {
        chosen.to_owned()
    } else {
        format!("http://{chosen}")
    })
}

#[cfg(windows)]
fn windows_proxy() -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled = 0u32;
    let mut len = std::mem::size_of_val(&enabled) as u32;
    // Read only the two current-user values used by the legacy Codex launcher.
    // The data buffers and byte counts stay valid through each synchronous call.
    if unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("ProxyEnable").as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            std::ptr::addr_of_mut!(enabled).cast(),
            &mut len,
        )
    } != 0
        || enabled != 1
    {
        return None;
    }
    let mut buffer = [0u16; 4096];
    len = std::mem::size_of_val(&buffer) as u32;
    if unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("ProxyServer").as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut len,
        )
    } != 0
    {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0)?;
    proxy_address(&String::from_utf16(&buffer[..end]).ok()?)
}

pub(super) fn filtered_environment() -> HashMap<String, String> {
    env::vars_os()
        .filter_map(|(k, v)| {
            let key = k.into_string().ok()?;
            let lower = key.to_ascii_lowercase();
            if lower.starts_with("git_config_")
                || lower.starts_with("aliasagent_pipe_")
                || [
                    "key",
                    "token",
                    "secret",
                    "credential",
                    "password",
                    "codex_home",
                    "codex_sqlite_home",
                    "aliasagent_live",
                    "aliasagent_launch_id",
                    "aliasagent_execution_version",
                ]
                .iter()
                .any(|s| lower.contains(s))
            {
                return None;
            }
            Some((key, v.into_string().ok()?))
        })
        .collect()
}

fn settings(
    core: &Core,
    identity: Option<(&str, &str)>,
) -> Result<(Vec<String>, HashMap<String, String>), RpcError> {
    let mut args = vec!["app-server".to_string()];
    let mut environment = if core.profile == "daily" {
        HashMap::new()
    } else {
        filtered_environment()
    };
    let (account, state) = storage::layout(core, identity.map(|(key, _)| key))?;
    environment.insert(
        "CODEX_SQLITE_HOME".into(),
        state.to_string_lossy().into_owned(),
    );
    if core.profile != "test" {
        args.extend(["-c".into(), format!("sqlite_home={}", json!(state))]);
    }
    #[cfg(windows)]
    if !env::vars_os().any(|(key, _)| {
        matches!(
            key.to_string_lossy().to_ascii_lowercase().as_str(),
            "http_proxy" | "https_proxy"
        )
    }) && let Some(proxy) = windows_proxy()
    {
        // App Server's Responses WebSocket transport consults its environment.
        // Only this child inherits the values. Never print proxy credentials.
        environment.insert("HTTP_PROXY".into(), proxy.clone());
        environment.insert("HTTPS_PROXY".into(), proxy);
    }
    if let Some((_, token)) = identity {
        if core.profile == "test" {
            let endpoint = format!("http://127.0.0.1:{}/mcp/{token}", core.port);
            // Only the fixture's private home uses a file. Deployment never
            // writes MCP credentials to the user's Codex configuration.
            let path = account.join("config.toml");
            if path.symlink_metadata().is_ok() {
                if !path.is_file()
                    || path.is_symlink()
                    || !fs::read_to_string(&path)?.starts_with("[mcp_servers.aliasagent]\n")
                {
                    return Err(invalid("测试 Codex 配置已被占用"));
                }
                fs::remove_file(&path)?;
            }
            use std::io::Write;
            let mut file = fs::File::create_new(path)?;
            writeln!(file, "[mcp_servers.aliasagent]\nurl = \"{endpoint}\"")?;
        } else {
            // The bridge grants access to a live turn. Keep its short-lived
            // authorization out of command lines and HTTP request paths.
            environment.insert("ALIASAGENT_MCP_TOKEN".into(), token.into());
            args.extend([
                "-c".into(),
                format!(r#"mcp_servers.aliasagent.url="http://127.0.0.1:{}/mcp/codex""#, core.port),
                "-c".into(),
                r#"mcp_servers.aliasagent.bearer_token_env_var="ALIASAGENT_MCP_TOKEN""#.into(),
            ]);
        }
        let previous = env::var("NO_PROXY")
            .or_else(|_| env::var("no_proxy"))
            .unwrap_or_default();
        let mut hosts = previous
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>();
        for host in ["127.0.0.1", "localhost", "::1"] {
            if !hosts.contains(&host) {
                hosts.push(host)
            }
        }
        let bypass = hosts.join(",");
        environment.insert("NO_PROXY".into(), bypass.clone());
        environment.insert("no_proxy".into(), bypass);
    }
    environment.insert("CODEX_HOME".into(), account.to_string_lossy().into_owned());
    Ok((args, environment))
}

async fn locate(
    provider: &Value,
    environment: &HashMap<String, String>,
    inherit: bool,
) -> Result<PathBuf, RpcError> {
    let command = provider["command"].as_str().unwrap_or("").trim();
    let explicit = !matches!(command, "" | "codex");
    let paths = if explicit {
        vec![PathBuf::from(command)]
    } else {
        candidates()
    };
    for path in paths {
        if !path.is_absolute() || !path.is_file() {
            continue;
        }
        let mut probe = tokio::process::Command::new(&path);
        if !inherit {
            probe.env_clear();
        }
        probe
            .envs(environment)
            .env_remove("ALIASAGENT_PIPE_WORKER")
            .env_remove("ALIASAGENT_PIPE_PORT")
            .env_remove("ALIASAGENT_EXECUTION_VERSION")
            .env_remove("ALIASAGENT_LAUNCH_ID")
            .arg("--version")
            .kill_on_drop(true);
        #[cfg(windows)]
        probe.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        if let Ok(Ok(output)) = timeout(Duration::from_secs(5), probe.output()).await
            && output.status.success()
            && output
                .stdout
                .iter()
                .chain(&output.stderr)
                .any(|b| !b.is_ascii_whitespace())
        {
            return Ok(path);
        }
    }
    Err(failed(if explicit {
        "显式指定的 Codex command 未通过 --version 校验"
    } else {
        "在 PATH、MSIX、npm 和版本管理器中均未找到可用的 Codex CLI"
    }))
}

pub(super) struct Server {
    pub(super) trusted: bool,
    home: PathBuf,
    _lease: Option<tokio::sync::OwnedRwLockReadGuard<()>>,
    pub(super) migration: Option<migration::Migration>,
    run: Run,
    serial: u64,
    buffered: VecDeque<Value>,
    pub(super) history: Option<ExchangeHistory>,
    chunks: Vec<u8>,
    shutdown: Duration,
    pub startup: Duration,
}
// Older runners can silently ignore unknown turn fields. Require schema
// support before starting a group App Server or delivering any conversation.
async fn check_group_protocol(
    executable: &Path,
    core: &Core,
    environment: &HashMap<String, String>,
) -> Result<(), RpcError> {
    let dir = core.root.join(format!("runner-schema-{}", new_id()));
    fs::create_dir(&dir)?;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _scratch = Scratch(dir.clone());
    let mut cmd = tokio::process::Command::new(executable);
    if core.profile != "daily" {
        cmd.env_clear();
    }
    cmd.envs(environment)
        // Schema discovery does not participate in this member's tool turn.
        .env_remove("ALIASAGENT_MCP_TOKEN")
        .args([
            "app-server",
            "generate-json-schema",
            "--experimental",
            "--out",
        ])
        .arg(&dir)
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let status = cmd.output().await?;
    let schema = fs::read(dir.join("v2/TurnStartParams.json"))
        .ok()
        .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
        .unwrap_or_default();
    if !status.status.success() || !schema["properties"]["environments"].is_object() {
        return Err(invalid(
            "group_work_runner_incompatible: 外部运行器缺少环境禁用能力",
        ));
    }
    Ok(())
}

fn login_required(account: &Value) -> Result<(), RpcError> {
    if account["requiresOpenaiAuth"] == true && account["account"].is_null() {
        return Err(failed("AliasAgent 的独立 Codex 尚未登录。请在设置的 Provider 配置页登录 Codex，再重试。"));
    }
    Ok(())
}

fn missing_thread(error: &Value) -> bool {
    let text = error["message"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    text.starts_with("no rollout found for thread")
        || text.starts_with("thread not found")
        || text.starts_with("thread does not exist")
}

async fn startup_wait<T>(
    stop: &mut Option<watch::Receiver<bool>>,
    deadline: tokio::time::Instant,
    operation: impl std::future::Future<Output = Result<T, RpcError>>,
) -> Result<T, RpcError> {
    tokio::select! { biased;
        _ = async {
            if let Some(rx) = stop {
                if !*rx.borrow() { let _ = rx.changed().await; }
            } else {
                std::future::pending::<()>().await;
            }
        } => Err(failed("cancelled")),
        _ = tokio::time::sleep_until(deadline) => Err(failed("Codex 启动超时")),
        result = operation => result,
    }
}

impl Server {
    pub(super) fn verify_location(&self, thread: &Value, fresh: bool) -> Result<(), RpcError> {
        if self.trusted {
            migration::verify_location(&self.home, thread, fresh)?;
        }
        Ok(())
    }

    pub async fn open(
        core: &Core,
        provider: &Value,
        workspace: &Path,
        identity: Option<(&str, &str)>,
    ) -> Result<Self, RpcError> {
        Self::launch(core, provider, workspace, identity, None, false, None).await
    }

    pub(super) fn startup_budget(provider: &Value) -> Duration {
        Duration::from_millis(provider["startup_timeout_ms"].as_u64()
            .filter(|v| (1000..=600000).contains(v)).unwrap_or(60000))
    }

    pub(super) async fn open_for_turn(
        turn: &Turn, cfg: &model::Config, identity: (&str, &str), deadline: tokio::time::Instant,
    ) -> Result<Self, RpcError> {
        Self::launch(&turn.core, &cfg.provider, &cfg.workspace, Some(identity), None, false, Some((turn, deadline))).await
    }

    pub(super) async fn archive_reader(
        core: &Core,
        provider: &Value,
        source: &migration::Migration,
    ) -> Result<Self, RpcError> {
        Self::launch(core, provider, &core.root, None, Some(source), false, None).await
    }

    pub(super) async fn account(core: &Core) -> Result<Self, RpcError> {
        if core.profile == "test" {
            return Err(invalid("普通测试环境不支持真实登录"));
        }
        let official = official_codex();
        let exe =
            official.ok_or_else(|| failed("未发现可核验的官方 Codex 安装，请安装或更新桌面版"))?;
        Self::launch(core, &json!({"command":exe}), &core.root, None, None, true, None).await
    }

    async fn launch(
        core: &Core,
        provider: &Value,
        workspace: &Path,
        identity: Option<(&str, &str)>,
        archive: Option<&migration::Migration>,
        manage: bool,
        setup: Option<(&Turn, tokio::time::Instant)>,
    ) -> Result<Self, RpcError> {
        let startup = Self::startup_budget(provider);
        let start = startup.as_millis() as u64;
        let shutdown = provider["shutdown_timeout_ms"]
            .as_u64()
            .filter(|v| (100..=60000).contains(v))
            .unwrap_or(5000);
        let deadline = setup.map(|(_, deadline)| deadline)
            .unwrap_or_else(|| tokio::time::Instant::now() + startup);
        let mut stop = setup.map(|(turn, _)| turn.stop.clone());
        let prepare = async {
            let lease = if manage { None } else { Some(core.codex_auth.usage.clone().try_read_owned().map_err(|_|failed("Codex 正在变更登录，请稍后再试"))?) };
            let (mut arguments,mut environment)=settings(core,identity)?;
            if manage {
                arguments.extend(["-c".into(),"features.plugins=false".into(),"-c".into(),"features.apps=false".into()]);
            }
            let inherit=core.profile=="daily";
            let trusted=core.profile!="test";
            let executable=if trusted {
                let exe=official_codex().ok_or_else(||failed("缺少可核验的官方 Codex 桌面安装"))?;
                let command=provider["command"].as_str().unwrap_or("").trim();
                if !matches!(command,""|"codex") && !exe.to_string_lossy().eq_ignore_ascii_case(command) {
                    return Err(invalid("独立登录仅支持已核验的官方 Codex 程序，请改用本地 Codex"));
                }
                exe
            } else {
                locate(provider,&environment,inherit).await?
            };
            if let Some(old)=archive {
                if !trusted {return Err(invalid("旧线程归档只支持已发现的 Codex"))}
                environment.insert("CODEX_HOME".into(),old.desktop.to_string_lossy().into_owned());
                environment.insert("CODEX_SQLITE_HOME".into(),old.index.to_string_lossy().into_owned());
                arguments=vec!["app-server".into(),"-c".into(),format!("sqlite_home={}",json!(old.index)),
                    "-c".into(),"features.plugins=false".into(),"-c".into(),"features.apps=false".into()];
            }
            if identity.is_some_and(|(key,_)|!key.starts_with("session-")){
                check_group_protocol(&executable,core,&environment).await?;
                for setting in ["features.shell_tool=false","features.unified_exec=false","features.plugins=false","features.multi_agent=false","features.multi_agent_v2=false","features.apps=false","web_search=\"disabled\""]{
                    arguments.extend(["-c".to_owned(),setting.to_owned()]);
                }
            }
            // Discovery can finish on the same poll as cancellation or the deadline.
            if let Some((turn, _)) = setup { turn.check()?; }
            if tokio::time::Instant::now() >= deadline { return Err(failed("Codex 启动超时")); }
            let run=core.start("codex.appServer",json!({"executable":executable,"workspace":workspace,"arguments":arguments,
                "environment":environment,"inheritEnvironment":inherit,"accountManagement":manage,"archiveThread":archive.map(|m|&m.id),"startupTimeoutMs":start,"shutdownTimeoutMs":shutdown}))?;
            Ok::<_,RpcError>(Self{run,trusted,_lease:lease,home:PathBuf::from(&environment["CODEX_HOME"]),migration:None,serial:0,buffered:VecDeque::new(),history:None,chunks:vec![],shutdown:Duration::from_millis(shutdown),startup})
        };
        let mut server = startup_wait(&mut stop, deadline, prepare).await?;
        // Keep ownership outside the cancellable future, including during the handshake.
        let initialized = startup_wait(&mut stop, deadline, async {
            let event = server.run.next().await?.ok_or_else(||failed("Codex 启动前退出"))?;
            if event["kind"] != "started" { return Err(failed("Codex 握手失败")); }
            eprintln!("[native] codex initialized pid={}",event["pid"]);
            let check_account = server.trusted || (cfg!(test) && provider["testAccountRead"] == true);
            if check_account && archive.is_none() && identity.is_some() {
                let account = server.request("account/read",json!({"refreshToken":false})).await?;
                login_required(&account)?;
            }
            Ok(())
        }).await;
        if let Err(error) = initialized {
            return Err(server.close_after_setup_error(error).await);
        }
        Ok(server)
    }

    async fn finish(mut self, allow_close_timeout: bool) -> Result<(), String> {
        finish_output(
            &mut self.run,
            &mut self.history,
            self.shutdown,
            true,
            allow_close_timeout,
        )
        .await
    }

    pub async fn close(self, allow_close_timeout: bool) {
        let _ = self.finish(allow_close_timeout).await;
    }

    pub(super) async fn close_after_setup_error(self, mut error: RpcError) -> RpcError {
        let Err(code) = self.finish(false).await else { return error };
        // codex_execution returns these outcomes only after cleanup and wait
        // succeeded. A close during initialize is itself a pre-init command.
        let reason = match code.as_str() {
            "codex_close_timeout" | "codex_command_before_initialize" => return error,
            "codex_job_terminate_failed" | "codex_job_reap_timeout" | "codex_job_setup_failed"
            | "codex_job_process_handle_failed" | "codex_job_query_failed" | "codex_job_members_limit"
            | "codex_reap_timeout" | "codex_wait_failed" | "codex_stdout_drain_timeout"
            | "host_drain_timeout" | "host_drain_failed" | "host_terminal_missing" => code.as_str(),
            _ => "host_error",
        };
        // Retain RPC metadata and never include raw host output in diagnostics.
        let mut data = error.data.take().filter(Value::is_object).unwrap_or_else(|| json!({}));
        data["codexCleanupError"] = json!(reason);
        if error.message != "cancelled" && data["codexAuthFailed"] != true && error.message != code {
            error.message.push_str(&format!("（未确认 Codex 进程回收：{reason}）"));
        }
        error.with_data(data)
    }

    async fn read(&mut self) -> RpcResult {
        loop {
            let mut ev = self
                .run
                .next()
                .await?
                .ok_or_else(|| failed("Codex App Server 已退出"))?;
            if ev["kind"]=="diagnostic" && let Some(frame)=ev["frame"].as_str() && let Some(h)=&self.history{
                h.fragment(&STANDARD.decode(frame).map_err(|_|failed("外部异常片段编码无效"))?)?;
            }
            match ev["kind"].as_str() {
                Some("message") if self.chunks.is_empty() => {
                    if let Some(history)=&mut self.history {
                        let bytes=STANDARD.decode(required(&ev,"frame")?).map_err(|_|failed("外部原件无效"))?;
                        history.inbound(&ev["message"],&bytes)?;
                    }
                    return Ok(ev["message"].take());
                },
                Some("messageChunk") => {
                    let offset=self.chunks.len();
                    STANDARD
                        .decode_vec(required(&ev, "data")?, &mut self.chunks)
                        .map_err(|_| failed("无效 Codex 片段"))?;
                    if let Some(h)=&self.history {h.fragment(&self.chunks[offset..])?;}
                    if self.chunks.len() > 48 * 1024 * 1024 {
                        return Err(failed("Codex 消息超过上限"));
                    }
                    if ev["last"] == true {
                        let bytes = std::mem::take(&mut self.chunks);
                        if let Ok(message) = serde_json::from_slice(&bytes) {
                            if let Some(history)=&mut self.history { history.inbound(&message,&bytes)?; }
                            return Ok(message);
                        }
                    }
                }
                Some("diagnostic") => eprintln!("[native] codex diagnostic={}", ev["code"]),
                Some("exit") => {
                    return Err(failed(format!(
                        "Codex App Server 退出，退出码 {}",
                        ev["exitCode"]
                    )));
                }
                _ => return Err(failed("Codex 消息序列无效")),
            }
        }
    }

    pub async fn next(&mut self) -> RpcResult {
        if let Some(event) = self.buffered.pop_front() {
            return Ok(event);
        }
        self.read().await
    }
    pub(super) fn next_request_id(&self)->u64{self.serial+1}
    fn send(&mut self, method: &str, params: Value) -> Result<u64, RpcError> {
        self.serial += 1;
        let msg=json!({"id":self.serial,"method":method,"params":params});
        if let Some(history)=&mut self.history {
            if method=="turn/interrupt" {history.interrupt=Some(self.serial);}
            history.outgoing(&msg)?;
        }
        self.run.send("write",json!({"message":msg}))?;
        Ok(self.serial)
    }
    pub async fn interrupt(&mut self, thread: &str, turn: &str) {
        if self
            .send("turn/interrupt", json!({"threadId":thread,"turnId":turn}))
            .is_err()
        {
            return;
        }
        let _ = timeout(self.shutdown, async {
            while let Ok(message) = self.next().await {
                if message["method"] == "turn/completed" && message["params"]["turn"]["id"] == turn
                {
                    return;
                }
            }
        })
        .await;
    }
    pub async fn request(&mut self, method: &str, params: Value) -> RpcResult {
        let id = self.send(method, params)?;
        self.await_response(method, id).await
    }

    pub(super) async fn request_turn(&mut self, turn: &Turn, params: Value) -> RpcResult {
        let id = self.send("turn/start", params)?;
        turn.step_request();
        self.await_response("turn/start", id).await
    }

    async fn await_response(&mut self, method: &str, id: u64) -> RpcResult {
        timeout(self.startup, async {
            let mut bytes: usize = self.buffered.iter().map(|msg| msg.to_string().len()).sum();
            loop {
                let mut msg = self.read().await?;
                if msg["id"] == id {
                    if !msg["result"].is_object() {
                        let code = msg["error"]["code"].as_i64();
                        let info = &msg["error"]["data"]["codexErrorInfo"];
                        if matches!(code, Some(401 | 403)) || info == "unauthorized" || info == "login_required"
                            || msg["error"]["message"] == "login_required"
                        {
                            if matches!(method, "model/list" | "mcpServerStatus/list") {
                                return Err(failed("当前授权无法读取 Codex 目录，已停止刷新")
                                    .with_data(json!({"directoryIncomplete":true,"codexAuthFailed":true})));
                            }
                            let mut data = json!({"codexAuthFailed":true});
                            if method != "account/read" { data["codexMethod"] = json!(method); }
                            return Err(failed("Codex 授权已失效，请重新登录").with_data(data));
                        }
                        if method == "model/list" && msg["error"]["code"] == -32601 {
                            return Err(failed("当前 Codex 不支持 model/list")
                                .with_data(json!({"modelListUnsupported":true})));
                        }
                        if method == "thread/resume" && missing_thread(&msg["error"]) {
                            return Err(failed("Codex thread missing"));
                        }
                        return Err(failed(format!(
                            "Codex {method} rejected (code={})",
                            code.unwrap_or_default()
                        )).with_data(json!({"codexRpcCode":code,"codexMethod":method})));
                    }
                    return Ok(msg["result"].take());
                }
                // Item notifications can arrive before turn/start returns.
                if matches!(method, "turn/start" | "account/login/start")
                    && msg["method"].is_string()
                {
                    bytes += msg.to_string().len();
                    if bytes > 48 * 1024 * 1024 {
                        return Err(failed("Codex 提前通知超过上限"));
                    }
                    self.buffered.push_back(msg);
                }
            }
        })
        .await
        .map_err(|_| failed(format!("Codex {method} 超时")))?
    }

    pub(super) async fn catalog(&mut self, thread: &str, owner: bool) -> Result<(), RpcError> {
        let rows = self
            .pages(
                "mcpServerStatus/list",
                json!({"threadId":thread,"detail":"toolsAndAuthOnly"}),
            )
            .await?;
        check_catalog(&rows, owner)
    }
    pub async fn pages(&mut self, method: &str, mut params: Value) -> Result<Vec<Value>, RpcError> {
        let mut rows = vec![];
        let mut seen = HashSet::new();
        // Only an explicit method-not-found on the first model/list request
        // allows legacy cache fallback. Even a first-page stall is a failed refresh.
        let incomplete = |mut e: RpcError| {
            let mut data = e.data.take().filter(Value::is_object).unwrap_or_else(|| json!({}));
            data["directoryIncomplete"] = json!(true);
            e.with_data(data)
        };
        loop {
            let mut page = self.request(method, params.clone()).await.map_err(|e| {
                if seen.is_empty() && method == "model/list"
                    && e.data.as_ref().is_some_and(|d| d["modelListUnsupported"] == true)
                {
                    e
                } else {
                    incomplete(e)
                }
            })?;
            let values = page["data"]
                .as_array_mut()
                .ok_or_else(|| incomplete(failed(format!("Codex {method} 数据无效"))))?;
            rows.append(values);
            if page["nextCursor"].is_null() {
                return Ok(rows);
            }
            let cursor = required(&page, "nextCursor").map_err(incomplete)?;
            if cursor.trim().is_empty() || !seen.insert(cursor.to_owned()) {
                return Err(incomplete(failed(format!("Codex {method} 分页无效"))));
            }
            params["cursor"] = json!(cursor);
        }
    }
}

pub(crate) async fn models(core: &Core, provider: &Value) -> Result<Vec<Value>, RpcError> {
    let mut server = Server::open(core, provider, &core.root, None).await?;
    let result = server
        .pages("model/list", json!({"includeHidden":true}))
        .await;
    server.close(false).await;
    result
}

#[cfg(test)]
impl Server {
    pub(super) fn protocol_test(core: &Core) -> Self {
        Self {
            run: core.start("codex", json!({})).unwrap(), trusted: false,
            _lease: None, home: core.root.clone(), migration: None,
            serial: 0, buffered: VecDeque::new(), history:None,chunks: vec![],
            shutdown: Duration::from_secs(1), startup: Duration::from_secs(1),
        }
    }

    pub(super) fn protocol_migration(core: &Core, home: PathBuf, import: migration::Migration) -> Self {
        Self { trusted: true, home, migration: Some(import), ..Self::protocol_test(core) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn setup_close_requires_host_evidence_even_after_next_returns_none() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        for (event, expected) in [
            (json!({"kind":"complete"}), Value::Null),
            (json!({"kind":"error","code":"codex_job_reap_timeout"}), json!("codex_job_reap_timeout")),
            (Value::Null, json!("host_terminal_missing")),
        ] {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let started: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            if event.is_null() {
                server.run.cancel();
            } else {
                core.event(json!({"generation":core.generation,"run":started["run"],
                    "sequence":1,"event":event}));
            }
            let error = server.read().await.unwrap_err();
            assert!(server.run.next().await.unwrap().is_none());
            let error = server.close_after_setup_error(error).await;
            assert_eq!(is_transient_setup_error(&error), expected.is_null());
            assert_eq!(error.data.unwrap_or(Value::Null)["codexCleanupError"], expected);
        }
    }

    #[tokio::test]
    async fn forced_cleanup_still_fails_exchange_tail_audit() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        // 1. allow_close_timeout=false (non-turn or failed turn) still fails tail audit on codex_close_timeout.
        {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let history = ExchangeHistory::new(&fixture.turn, "thread", 1, false);
            let failed = history.tail_failed.clone();
            server.history = Some(history);
            let started: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            core.event(json!({"generation":core.generation,"run":started["run"],
                "sequence":1,"event":{"kind":"error","code":"codex_close_timeout"}}));
            server.close(false).await;
            assert!(failed.load(std::sync::atomic::Ordering::Acquire));
        }
        // 2. allow_close_timeout=true (completed turn) with clean codex_close_timeout drain does NOT fail tail audit.
        {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let history = ExchangeHistory::new(&fixture.turn, "thread", 2, false);
            let failed = history.tail_failed.clone();
            server.history = Some(history);
            let started: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            core.event(json!({"generation":core.generation,"run":started["run"],
                "sequence":1,"event":{"kind":"error","code":"codex_close_timeout"}}));
            server.close(true).await;
            assert!(!failed.load(std::sync::atomic::Ordering::Acquire));
        }
        // 3. Real reap failure (codex_job_reap_timeout), drain timeout (codex_stdout_drain_timeout),
        //    or missing host terminal (Run::cancel) STILL fails tail audit even when allow_close_timeout=true.
        for code in [
            Some("codex_job_reap_timeout"),
            Some("codex_stdout_drain_timeout"),
            None,
        ] {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let history = ExchangeHistory::new(&fixture.turn, "thread", 3, false);
            let failed = history.tail_failed.clone();
            server.history = Some(history);
            let started: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            if let Some(code) = code {
                core.event(json!({"generation":core.generation,"run":started["run"],
                    "sequence":1,"event":{"kind":"error","code":code}}));
            } else {
                server.run.cancel();
            }
            server.close(true).await;
            assert!(
                failed.load(std::sync::atomic::Ordering::Acquire),
                "expected tail_failed for {code:?}"
            );
        }
    }

    #[tokio::test]
    async fn failed_turn_write_does_not_count() {
        use crate::native::chat::tests::{Scratch, tracked_group, work_turn};
        let root = Scratch::new();
        let (core, _rx) = crate::native::fixture::with_pipe(&root.0);
        let sid = tracked_group(&core);
        let mut turn = work_turn(&core, &sid, "B");
        turn.lease["stepId"] = json!("o2-write");
        turn.lease["attemptId"] = json!("o2-attempt");
        let live = group::RunningStep::register(&core, &sid, &turn).unwrap().unwrap();
        turn.running = Some(live.clone());
        let mut server = Server::protocol_test(&core);
        server.run.cancel();
        let err = server.request_turn(&turn, json!({})).await.unwrap_err();
        assert!(err.message.contains("Execution ended"), "{}", err.message);
        assert_eq!(live.gateway_attempts(), 0);
        turn.finish();
        forget(&sid);
    }

    #[tokio::test(start_paused=true)]
    async fn codex_directory_first_page_only_falls_back_for_missing_method() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        for (event, compatible) in [
            (Value::Null, false), // No first page, even after the startup window.
            (json!({"kind":"complete"}), false),
            (json!({"kind":"message","message":{"id":1,"error":{"code":-32603}}}), false),
            (json!({"kind":"message","message":{"id":1,"error":{"code":-32601}}}), true),
        ] {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let started:Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            if !event.is_null() {
                core.event(json!({"generation":core.generation,"run":started["run"],
                    "sequence":1,"event":event}));
            }
            let reason = server.pages("model/list",json!({})).await.unwrap_err();
            let data = reason.data.unwrap();
            assert_eq!(data["directoryIncomplete"] == true, !compatible);
            assert_eq!(data["modelListUnsupported"] == true, compatible);
        }
    }

    #[tokio::test(start_paused=true)]
    async fn codex_directory_stops_after_revocation_or_a_stalled_page() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        for (method, response) in [
            ("model/list",json!({"error":{"code":401}})),
            ("mcpServerStatus/list",json!({"error":{"code":403}})),
            ("model/list",json!({"result":{"data":["first"],"nextCursor":"second"}})),
        ] {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let started:Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let mut msg = response;
            msg["id"] = json!(1);
            core.event(json!({"generation":core.generation,"run":started["run"],
                "sequence":1,"event":{"kind":"message","message":msg}}));
            let reason = server.pages(method,json!({})).await.unwrap_err();
            assert_eq!(reason.data.unwrap()["directoryIncomplete"],true);
            if msg["error"].is_object() {
                assert!(reason.message.contains("授权"));
            } else {
                assert!(reason.message.contains("超时"));
            }
        }
    }

    #[tokio::test(start_paused=true)]
    async fn codex_directory_waits_for_each_page_without_reusing_partial_data() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        for (last, success) in [
            (json!({"result":{"data":["b"]}}),true),
            (json!({"result":{"data":["b"],"nextCursor":"x"}}),false),
            (json!({"error":{"code":401}}),false),
        ] {
            let mut core = fixture.turn.core.clone();
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let started:Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let responses = async {
                for (i, mut msg) in [json!({"result":{"data":["a"],"nextCursor":"x"}}),last].into_iter().enumerate() {
                    let request = loop {
                        let frame:Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
                        if frame["action"] == "write" {break frame["payload"]["message"].clone()}
                    };
                    assert_eq!(request["method"],"model/list");
                    if i==1 { assert_eq!(request["params"]["cursor"],"x"); }
                    tokio::time::sleep(Duration::from_millis(750)).await;
                    msg["id"]=request["id"].clone();
                    core.event(json!({"generation":core.generation,"run":started["run"],
                        "sequence":i+1,"event":{"kind":"message","message":msg}}));
                }
            };
            let (result, ()) = tokio::join!(server.pages("model/list",json!({})), responses);
            if success {
                assert_eq!(result.unwrap(), vec![json!("a"),json!("b")]);
            } else {
                assert_eq!(result.unwrap_err().data.unwrap()["directoryIncomplete"],true);
            }
        }
    }

    // Protocol regression only. Feed controlled errors through the existing
    // worker pipe and count the requests made by the actual recovery path.
    #[tokio::test]
    async fn codex_storage_resume_only_bootstraps_confirmed_loss() {
        use crate::native::chat::tests::{SingleDisplay, tracked_group, work_turn};
        let fixture = SingleDisplay::new().await;
        let mut core = fixture.turn.core.clone();
        let sid = tracked_group(&core);
        let turn = work_turn(&core, &sid, "A");
        let mut cfg = model::Config::load(&core, &sid, Some("A")).unwrap();
        cfg.provider = json!({"kind":"codex"});
        let guard = Guard::register(&turn, &cfg, &json!([]));
        for (reply, preserve, fresh) in [
            (json!({"error":{"message":"no rollout found for thread old"}}), false, true),
            (json!({"error":{"message":"thread not found"}}), true, false),
            (json!({"error":{"message":"permission denied"}}), false, false),
            (json!({"result":{"thread":{"id":"different"}}}), false, false),
        ] {
            let (tx, mut rx) = tokio::sync::mpsc::channel(24);
            core.tx = tx;
            let mut server = Server::protocol_test(&core);
            let started:Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let replacement = json!({"result":{"thread":{"id":"new"},"sandbox":{"type":"readOnly"}}});
            for (i,mut msg) in [reply,replacement].into_iter().enumerate() {
                msg["id"] = json!(i+1);
                core.event(json!({"generation":core.generation,"run":started["run"],
                    "sequence":i+1,"event":{"kind":"message","message":msg}}));
            }
            let result = open_thread(&mut server, &cfg, "", Some("old"), preserve, true, &guard).await;
            if fresh {
                let opened = result.unwrap();
                assert_eq!(opened.id, "new");
                assert!(opened.fresh);
                assert!(opened.recovered);
            } else {
                assert!(result.is_err());
            }
            let mut methods = vec![];
            while let Ok(frame) = rx.try_recv() {
                let frame:Value=serde_json::from_slice(&frame).unwrap();
                if frame["action"] == "write" {
                    methods.push(frame["payload"]["message"]["method"].as_str().unwrap().to_owned());
                }
            }
            assert_eq!(methods, if fresh { vec!["thread/resume","thread/start"] } else { vec!["thread/resume"] });
        }
        turn.finish();
    }

    #[tokio::test]
    async fn codex_storage_separates_members_catalog_and_test_credentials() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        let mut core = fixture.turn.core.clone();
        for env in ["daily", "dev"] {
            core.profile = env.into();
            let root = &core.root;
            let (args, a) = settings(&core, Some(("member-a", "bridge-a"))).unwrap();
            let (_, b) = settings(&core, Some(("member-b", "bridge-b"))).unwrap();
            let (_, c) = settings(&core, None).unwrap();
            let (_, solo) = settings(&core, Some(("session-1", "bridge-single"))).unwrap();
            assert!(args.iter().all(|s| !s.contains("bridge-a")));
            assert!(args.iter().any(|s| s.contains("bearer_token_env_var")));
            assert_eq!(a["ALIASAGENT_MCP_TOKEN"], "bridge-a");
            assert_eq!(b["ALIASAGENT_MCP_TOKEN"], "bridge-b");
            assert!(!c.contains_key("ALIASAGENT_MCP_TOKEN"));
            let states: HashSet<_> = [&a, &b, &c, &solo]
                .into_iter()
                .map(|m| {
                    assert_eq!(Path::new(&m["CODEX_HOME"]), root.join("codex"));
                    assert!(Path::new(&m["CODEX_SQLITE_HOME"]).starts_with(root));
                    &m["CODEX_SQLITE_HOME"]
                })
                .collect();
            assert_eq!(states.len(), 4);
            assert!(settings(&core, Some(("../bad", "bridge"))).is_err());
            let image = store::native_image_candidates(&core, "thread", "art", Some("member-a"));
            assert_eq!(image[0], root.join("codex/generated_images/thread/art.png"));
            assert!(!root.join("codex/config.toml").exists());
        }
        core.profile = "test".into();
        let (_, t) = settings(&core, Some(("fixture", "test-only"))).unwrap();
        assert_eq!(
            Path::new(&t["CODEX_HOME"]),
            core.root.join("external/fixture")
        );
        assert_eq!(t["CODEX_SQLITE_HOME"], t["CODEX_HOME"]);
        assert!(!t.keys().any(|k| k.to_ascii_lowercase().contains("token")));
        let source = core.root.join("personal.json");
        fs::write(&source, "sentinel").unwrap();
        fs::hard_link(&source, core.root.join("codex/auth.json")).unwrap();
        assert!(settings(&core, None).is_err());
        assert_eq!(fs::read_to_string(source).unwrap(), "sentinel");
    }

    #[tokio::test]
    async fn codex_storage_sign_in_and_cache_follow_environment() {
        let fixture = crate::native::chat::tests::SingleDisplay::new().await;
        let core = &fixture.turn.core;
        let error = login_required(
            &json!({"requiresOpenaiAuth":true,"account":null}),
        )
        .unwrap_err();
        assert!(error.message.contains("Provider 配置页"));
        assert!(!error.message.contains("CODEX_HOME"));
        for account in [
            json!({"requiresOpenaiAuth":false}),
            json!({"requiresOpenaiAuth":true,"account":{"type":"chatgpt"}}),
        ] {
            assert!(login_required(&account).is_ok());
        }
        let cache = super::super::catalog_cache(core).unwrap();
        assert_eq!(cache, core.root.join("codex/models_cache.json"));
        let other = core.root.join("desktop-cache");
        fs::write(&other, "unrelated").unwrap();
        fs::hard_link(other, cache).unwrap();
        assert!(super::super::catalog_cache(core).is_err());
    }
    #[test]
    fn windows_proxy_prefers_https_and_preserves_explicit_scheme() {
        assert_eq!(
            proxy_address("http=a:7;https=b:8").as_deref(),
            Some("http://b:8")
        );
        assert_eq!(
            proxy_address(" https://proxy:8 ").as_deref(),
            Some("https://proxy:8")
        );
        assert_eq!(proxy_address("other=a:7"), None);
        assert_eq!(proxy_address(""), None);
    }
}
