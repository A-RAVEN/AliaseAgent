use super::*;
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Command,
    time::{Instant, sleep, timeout},
};

fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn domain(host: &str) -> bool {
    let parts = host.split('.').collect::<Vec<_>>();
    parts.len() >= 3
        && parts[parts.len() - 2] == "cpolar"
        && matches!(parts.last(), Some(&"top" | &"cn" | &"io" | &"net" | &"com"))
        && parts.iter().all(|s| label(s))
}
pub(super) fn options(p: &Value) -> RpcResult {
    for field in ["fixedHost", "reservedSubdomain", "region", "executable"] {
        if !p[field].is_null() && !p[field].is_string() {
            return Err(RpcError::invalid("请检查移动访问设置"));
        }
    }
    let field = |k: &str| p[k].as_str().unwrap_or("").trim();
    let raw = if p.get("reservedSubdomain").is_some() {
        field("reservedSubdomain")
    } else {
        field("fixedHost")
    }
    .to_ascii_lowercase();
    let host = raw
        .strip_prefix("https://")
        .unwrap_or(&raw)
        .trim_end_matches('/');
    let short = p.get("reservedSubdomain").is_some() && label(&raw);
    let region = if raw.is_empty() { "" } else { field("region") };
    if (p["mode"] == "fixed" && host.is_empty())
        || !raw.is_empty() && ((!short && !domain(host)) || region.is_empty())
        || region.len() > 30
        || !region
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Err(RpcError::invalid(
            "请填写有效的 cpolar 预留名称及其对应地区",
        ));
    }
    let mut next = json!({"region":region,"fixedHost":if short{""}else{host},"executable":field("executable")});
    if short {
        next["reservedSubdomain"] = json!(raw);
    }
    Ok(next)
}
fn candidates(exe: &str) -> Vec<PathBuf> {
    if !exe.is_empty() {
        return vec![PathBuf::from(exe)];
    }
    let mut paths = vec![];
    for root in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(env::var_os)
    {
        let d = PathBuf::from(root);
        paths.push(d.join("Programs/cpolar/cpolar.exe"));
        paths.push(d.join("cpolar/cpolar.exe"));
    }
    paths.extend(
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .map(|p| p.join("cpolar.exe")),
    );
    paths
}
#[cfg(windows)]
fn local(file: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let text = file.to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'/' | b'\\')
        || text[2..].contains(':')
    {
        return false;
    }
    let drive = [bytes[0] as u16, 58, 92, 0];
    if !matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 5 | 6) {
        return false;
    }
    let mut prefix = PathBuf::from(&text[..3]);
    for part in text[3..].split(['\\', '/']) {
        if part.is_empty() || part.ends_with('.') || part.trim_end() != part {
            return false;
        }
        prefix.push(part);
        if !prefix
            .symlink_metadata()
            .is_ok_and(|m| m.file_attributes() & 0x400 == 0)
        {
            return false;
        }
    }
    true
}
#[cfg(not(windows))]
fn local(file: &Path) -> bool {
    file.is_absolute() && file.canonicalize().is_ok_and(|p| p == file)
}
fn bytes(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    if !local(path) || !path.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    if size == 0 || size > 128 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![];
    (&mut f).take(size + 1).read_to_end(&mut data).ok()?;
    if data.len() as u64 == size {
        Some(data)
    } else {
        None
    }
}
pub(super) fn verify_remote(current: &Value, next: &mut Value) -> Result<(), RpcError> {
    let path = next["executable"].as_str().unwrap_or("");
    if path.is_empty() {
        return Ok(());
    }
    let hash = digest(
        bytes(Path::new(path))
            .ok_or_else(|| RpcError::invalid("请选择本机磁盘上的 cpolar 可执行文件"))?,
    );
    let previous = current["executable"].as_str().unwrap_or("");
    let mut trusted = candidates("")
        .into_iter()
        .find(|p| local(p) && p.is_file())
        .into_iter()
        .collect::<Vec<_>>();
    if current["verifiedDigest"].is_null() && !previous.is_empty() {
        trusted.push(PathBuf::from(previous));
    }
    if current["verifiedDigest"] != hash
        && !trusted
            .iter()
            .any(|p| bytes(p).is_some_and(|v| digest(v) == hash))
    {
        return Err(RpcError::invalid(
            "所选文件与电脑上已信任的 cpolar 客户端内容不一致",
        ));
    }
    next["verifiedDigest"] = json!(hash);
    Ok(())
}

struct Files {
    config: PathBuf,
    verified: Option<PathBuf>,
}
impl Drop for Files {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.config) {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("[rust-worker] mobile temporary config cleanup: {e}");
            }
        }
        if let Some(path) = &self.verified {
            let _ = fs::remove_file(path);
            let _ = fs::remove_dir(path.parent().unwrap());
        }
    }
}
fn account() -> Option<String> {
    let file = PathBuf::from(env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))?)
        .join(".cpolar/cpolar.yml");
    let content = fs::read_to_string(file).ok()?;
    let token = content
        .trim_start_matches('\u{feff}')
        .lines()
        .find_map(|line| line.strip_prefix("authtoken:"))?
        .trim();
    let value = token.split(" #").next()?.trim().trim_matches(['\'', '"']);
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return None;
    }
    Some(value.to_owned())
}
fn prepare(root: &Path, options: &Value, port: u16) -> Result<(Files, PathBuf), &'static str> {
    let exe = options["executable"].as_str().unwrap_or("");
    let io = "无法准备 cpolar 工作目录";
    fs::create_dir_all(root).map_err(|_| io)?;
    let mut files = Files {
        config: root.join(format!("cpolar-{}.private.yml", new_id())),
        verified: None,
    };
    let path = if let Some(want) = options["verifiedDigest"].as_str() {
        let data = bytes(Path::new(exe))
            .filter(|d| digest(d) == want)
            .ok_or("cpolar 文件内容已变更，请重新选择客户端")?;
        let dir = root.join(format!("verified-cpolar-{}", new_id()));
        fs::create_dir(&dir).map_err(|_| io)?;
        let path = dir.join("cpolar.exe");
        files.verified = Some(path.clone());
        File::create_new(&path)
            .and_then(|mut f| f.write_all(&data))
            .map_err(|_| io)?;
        path
    } else {
        candidates(exe)
            .into_iter()
            .find(|f| f.is_absolute() && f.is_file())
            .ok_or("找不到 cpolar，请安装客户端或指定可执行文件")?
    };
    let token = account().ok_or("请先在 cpolar 客户端完成账号授权")?;
    let mut yaml = format!(
        "authtoken: {}\nconsole_ui: false\nweb_addr: 127.0.0.1:0\ntunnels:\n  aliasagent:\n    proto: http\n    addr: 127.0.0.1:{port}\n    bind_tls: true\n    inspect: false\n    redirect_https: true\n",
        json!(token)
    );
    if let Some(region) = options["region"].as_str().filter(|s| !s.is_empty()) {
        yaml.push_str(&format!(
            "    region: {region}\n    subdomain: {}\n",
            subdomain(options)
        ));
    }
    File::create_new(&files.config)
        .and_then(|mut f| f.write_all(yaml.as_bytes()))
        .map_err(|_| io)?;
    Ok((files, path))
}
fn subdomain(p: &Value) -> &str {
    p["reservedSubdomain"]
        .as_str()
        .or_else(|| p["fixedHost"].as_str()?.split('.').next())
        .unwrap_or("")
}
mod supervise;
fn address(line: &str, p: &Value) -> Result<Option<String>, &'static str> {
    if let Some((_, host)) = line.split_once("Tunnel established at https://") {
        let host = host
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let short = subdomain(p);
        if !domain(&host)
            || !short.is_empty() && host.split('.').next() != Some(short)
            || p["fixedHost"] != "" && p["fixedHost"] != host
        {
            return Err(supervise::ADDRESS);
        }
        return Ok(Some(format!("https://{host}")));
    }
    Ok(None)
}
async fn verify(origin: &str, code: &str) -> Option<bool> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut res = client
        .get(format!("{origin}/mobile-health"))
        .send()
        .await
        .ok()?;
    if res.status() != 200 {
        return None;
    }
    let mut body = vec![];
    while let Some(chunk) = res.chunk().await.ok()? {
        if body.len() + chunk.len() > code.len() {
            return Some(false);
        }
        body.extend_from_slice(&chunk);
    }
    Some(body == code.as_bytes())
}
pub(super) async fn probe(core: &Core) -> RpcResult {
    let _gate = core
        .mobile
        .probing
        .try_lock()
        .map_err(|_| RpcError::invalid("正在验证入口"))?;
    let (epoch, origin, code) = {
        let g = core.mobile.inner.lock().unwrap();
        (
            g.epoch,
            g.auth
                .origin
                .clone()
                .ok_or_else(|| RpcError::invalid("入口未就绪"))?,
            g.challenge.clone(),
        )
    };
    let outcome = verify(&origin, &code).await;
    let mut g = core.mobile.inner.lock().unwrap();
    if !g.enabled || g.epoch != epoch || g.auth.origin.as_ref() != Some(&origin) {
        return Err(RpcError::invalid("入口已变更"));
    }
    g.checked(core, "manual", outcome);
    if outcome == Some(false) {
        g.fault(core, "challengeMismatch");
        g.auth.bind(None);
        g.lost.notify_one();
    }
    Ok(g.trace.last_check.clone())
}
async fn pump(reader: impl AsyncRead + Unpin, tx: mpsc::Sender<String>) {
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if tx.send(line).await.is_err() {
            break;
        }
    }
}
#[cfg(feature = "mobile-fixture")]
mod fixture;
async fn connect(
    core: &Core,
    epoch: u64,
    rx: oneshot::Receiver<Option<u16>>,
    lost: Arc<Notify>,
    stable: &mut bool,
) -> Result<(), &'static str> {
    core.emit(json!({"kind":"mobile.listen","opId":2*epoch,"epoch":epoch}))
        .map_err(|_| "移动监听不可用")?;
    let port = timeout(Duration::from_secs(8), rx)
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .ok_or("无法建立移动监听")?;
    let (options, code) = {
        let mut g = core.mobile.inner.lock().unwrap();
        if !g.enabled || g.epoch != epoch {
            return Err(supervise::STOP);
        }
        g.status = "网关已就绪，正在连接 cpolar".into();
        (g.options.clone(), g.challenge.clone())
    };
    #[cfg(feature = "mobile-fixture")]
    if core.profile == "test" {
        return fixture::run(core, port, epoch, &code, lost).await;
    }
    if cfg!(feature = "mobile-fixture") {
        return Err("TLS fixture requires the isolated test profile");
    }
    if core.profile == "test" {
        return Err("测试环境不能启动 cpolar");
    }
    let root = folder(core);
    let (files, exe) = prepare(&root, &options, port)?;
    let mut cmd = Command::new(exe);
    cmd.kill_on_drop(true)
        .current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .arg("start")
        .arg(format!("-config={}", files.config.display()))
        .args(["-log=stdout", "-log-level=INFO", "aliasagent"]);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .spawn()
        .map_err(|_| "无法启动 cpolar，请检查客户端和账号配置")?;
    {
        let mut g = core.mobile.inner.lock().unwrap();
        g.trace.pid = child.id();
        g.emit_event(core, "spawn", Value::Null);
    }
    let (tx, lines) = mpsc::channel(16);
    tokio::spawn(pump(child.stdout.take().unwrap(), tx.clone()));
    tokio::spawn(pump(child.stderr.take().unwrap(), tx));
    let result = supervise::watch(
        core, epoch, &options, &code, lost, &mut child, lines, stable,
    )
    .await;
    {
        let mut g = core.mobile.inner.lock().unwrap();
        if g.enabled {
            if let Err(reason) = result {
                g.fault(core, reason);
            }
        }
        g.auth.bind(None);
        g.trace.phase = "stopping";
    }
    let natural = matches!(child.try_wait(), Ok(Some(_)));
    if !natural {
        let _ = child.start_kill();
    }
    let code = child.wait().await.ok().and_then(|s| s.code());
    let mut g = core.mobile.inner.lock().unwrap();
    let by = if natural {
        "process"
    } else if !g.enabled {
        "requested"
    } else {
        "supervisor"
    };
    g.emit_event(
        core,
        "exit",
        json!({"by":by,"exitCode":code,"unavailable":code.is_none()}),
    );
    result
}
async fn retire(core: &Core, epoch: u64) -> bool {
    let (tx, rx) = oneshot::channel();
    core.mobile.inner.lock().unwrap().release_ack = Some(tx);
    if core
        .emit(json!({"kind":"mobile.unlisten","opId":2*epoch+1,"epoch":epoch}))
        .is_err()
    {
        return false;
    }
    // During worker shutdown the control reader has already stopped. The host
    // drains its listener on exit, and no new generation can be launched.
    if core.mobile.stopping.load(Ordering::Acquire) {
        return true;
    }
    matches!(timeout(Duration::from_secs(3), rx).await, Ok(Ok(())))
}

pub(super) async fn run(core: Core) {
    let mut attempts = 0;
    loop {
        let (epoch, rx, lost, cancel) = {
            let mut g = core.mobile.inner.lock().unwrap();
            if !g.enabled {
                return;
            }
            let (tx, rx) = oneshot::channel();
            g.listener = Some(tx);
            g.epoch += 1;
            g.trace.phase = "starting";
            g.trace.pid = None;

            g.emit_event(&core, "listen", Value::Null);
            g.challenge = secret();
            g.lost = Arc::new(Notify::new());
            g.cancel = Arc::new(Notify::new());
            (g.epoch, rx, g.lost.clone(), g.cancel.clone())
        };
        let mut stable = false;
        let reason = connect(&core, epoch, rx, lost.clone(), &mut stable)
            .await
            .err()
            .unwrap_or("无法连接 cpolar");
        if stable {
            attempts = 0;
        }
        {
            let mut g = core.mobile.inner.lock().unwrap();
            g.auth.bind(None);
            if g.enabled {
                g.fault(&core, reason);
            }
            g.trace.pid = None;
            g.trace.phase = "stopping";
        }
        expire(&core, 4001, "renew");
        let retired = retire(&core, epoch).await;
        let delay = supervise::backoff(attempts, rand::random());
        {
            let mut g = core.mobile.inner.lock().unwrap();
            if !g.enabled || g.epoch != epoch {
                return;
            }
            if !retired || supervise::blocked(reason) {
                g.trace.phase = "blocked";
                g.status = if retired {
                    reason
                } else {
                    "移动监听释放未确认，请关闭后重新开启"
                }
                .into();
                g.emit_event(
                    &core,
                    "blocked",
                    json!({"reason":reason,"listenerReleased":retired}),
                );
                return;
            }
            g.trace.phase = "retrying";
            g.status = reason.into();
            g.emit_event(
                &core,
                "retry",
                json!({"reason":reason,"delayMs":delay.as_millis()}),
            );
        }
        tokio::select! {
            _=sleep(delay)=>{},
            _=cancel.notified()=>return,
        }
        let mut g = core.mobile.inner.lock().unwrap();
        if !g.enabled {
            return;
        }
        g.trace.restarts += 1;
        attempts = (attempts + 1).min(5);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_and_dynamic_origins_are_validated_before_binding() {
        let p = options(&json!({"region":"cn_vip","reservedSubdomain":"demo"})).unwrap();
        assert!(
            address("Tunnel established at https://demo.cpolar.top", &p)
                .unwrap()
                .is_some()
        );
        assert!(address("Tunnel established at https://attacker.cpolar.top", &p).is_err());
        assert!(options(&json!({"region":"cn","fixedHost":"a.cpolar.top.example.org"})).is_err());
        let dynamic = options(&json!({})).unwrap();
        assert!(
            address("Tunnel established at https://sample.cpolar.cn", &dynamic)
                .unwrap()
                .is_some()
        );
    }
}
