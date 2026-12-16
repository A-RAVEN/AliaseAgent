//! Policy for one cpolar child. Output is evidence, not process liveness.
use super::*;
use tokio::time::sleep_until;
const AUTH: &str = "cpolar 明确拒绝账号授权，请在本机客户端更新授权";
const QUOTA: &str = "cpolar 在线进程或隧道已达配额，请检查控制台中的在线列表";
const RESERVED: &str = "cpolar 拒绝预留域名，请检查名称和地区";
pub(super) const ADDRESS: &str = "实际域名与预留域名不符，请核对地区和名称";
const BAD_PROOF: &str = "公网验证内容不匹配，已停止信任此地址";
const UNREACHABLE: &str = "公网入口持续不可达，正在重建";
const EXITED: &str = "cpolar 进程已退出，正在重试";
pub(super) const LOST: &str = "网关监听已断开";
pub(super) const STOP: &str = "已关闭";
pub(super) fn blocked(reason: &str) -> bool {
    matches!(
        reason,
        AUTH | QUOTA
            | RESERVED
            | ADDRESS
            | "请先在 cpolar 客户端完成账号授权"
            | "找不到 cpolar，请安装客户端或指定可执行文件"
            | "cpolar 文件内容已变更，请重新选择客户端"
    )
}

fn warning(line: &str) -> Result<Option<&'static str>, &'static str> {
    let line = line.to_ascii_lowercase();
    if !(line.contains("level=error")
        || line.contains("level=fatal")
        || line.contains("level=warn"))
    {
        return Ok(None);
    }
    let has = |words: &[&str]| words.iter().any(|s| line.contains(s));
    if has(&[
        "invalid authtoken",
        "authtoken is invalid",
        "authentication failed: invalid",
        "账号授权失败",
    ]) {
        return Err(AUTH);
    }
    if has(&[
        "too many online cpolar processes",
        "tunnel quota exceeded",
        "online process limit exceeded",
        "too many simultaneous client sessions",
        "隧道数量已达上限",
        "在线进程数已达上限",
    ]) {
        return Err(QUOTA);
    }
    if has(&[
        "subdomain is not reserved",
        "subdomain is already in use",
        "invalid reserved subdomain",
        "未预留该域名",
    ]) {
        return Err(RESERVED);
    }
    Ok(Some(if has(&["heartbeat", "ping timeout"]) {
        "heartbeatWarning"
    } else if has(&["timeout", "timed out"]) {
        "timeoutWarning"
    } else if has(&["eof", "connection reset", "session closed", "broken pipe"]) {
        "connectionWarning"
    } else {
        "unknownWarning"
    }))
}

#[derive(Default)]
struct Recovery {
    since: Option<Instant>,
    failed: u32,
    stable: Option<Instant>,
}
impl Recovery {
    fn begin(&mut self, now: Instant) {
        self.since.get_or_insert(now);
        self.stable = None;
    }
    fn verified(&mut self, now: Instant) {
        self.failed = 0;
        self.since = None;
        self.stable.get_or_insert(now);
    }
    fn failure(&mut self, now: Instant) -> bool {
        self.begin(now);
        self.failed += 1;
        self.failed >= 3 && now.duration_since(self.since.unwrap()) >= Duration::from_secs(30)
    }
}
pub(super) fn backoff(attempts: u32, jitter: u16) -> Duration {
    Duration::from_millis(((2000u64 << attempts.min(5)) + u64::from(jitter % 501)).min(64000))
}

impl Gateway {
    fn observe(&mut self, core: &Core, kind: &'static str) {
        self.fault(core, kind);
        self.trace.phase = "recovering";
        self.status = "正在复核公网入口，已暂停生成邀请".into();
    }
}

pub(super) async fn watch(
    core: &Core,
    epoch: u64,
    options: &Value,
    code: &str,
    lost: Arc<Notify>,
    child: &mut tokio::process::Child,
    mut lines: mpsc::Receiver<String>,
    stable: &mut bool,
) -> Result<(), &'static str> {
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut ready = false;
    let mut output_open = true;
    let mut candidate: Option<String> = None;
    let mut policy = Recovery::default();
    let mut due = None;
    type Probe<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Option<bool>> + Send + 'a>>;
    let mut check: Option<Probe<'_>> = None;
    let mut earliest = Instant::now();
    loop {
        let reset = policy.stable.map(|start| start + Duration::from_secs(120));
        tokio::select! {
            biased;
            _=sleep_until(reset.unwrap_or(deadline)),if !*stable && reset.is_some()=>*stable=true,
            _=lost.notified()=>return Err(LOST),
            _=child.wait()=>return Err(EXITED),
            _=sleep_until(deadline),if !ready=>return Err("cpolar 连接超时"),
            outcome=async {check.as_mut().unwrap().await},if check.is_some()=>{
                check=None;
                let now=Instant::now();
                let mut g=core.mobile.inner.lock().unwrap();
                if !g.enabled || g.epoch!=epoch{return Err(STOP);}
                g.checked(core,if ready{"recheck"}else{"startup"},outcome);
                earliest=now+Duration::from_secs(3);
                match outcome{
                    Some(true)=>{
                        policy.verified(now);
                        let changed=g.auth.origin.as_ref().is_some_and(|v|Some(v)!=candidate.as_ref());
                        g.ready(core,candidate.clone().unwrap());
                        drop(g);
                        if changed {expire(core,4001,"renew");}
                        ready=true;
                    }
                    Some(false)=>{g.auth.bind(None);return Err(BAD_PROOF);}
                    None=>{
                        g.observe(core,"verificationUnavailable");
                        if policy.failure(now){return Err(UNREACHABLE);}
                        due=Some(earliest);
                    }
                }
            }
            _=sleep_until(due.unwrap_or(deadline)),if due.is_some()&&check.is_none()=>{
                due=None;
                let origin=candidate.clone().unwrap();
                check=Some(Box::pin(async move {
                    let _gate=core.mobile.probing.lock().await;
                    verify(&origin,code).await
                }));
            }
            line=lines.recv(),if output_open=>{
                let now=Instant::now();
                let signal=if let Some(raw)=line{
                    if let Some(next)=address(&raw,options)?{
                        if candidate.as_ref()!=Some(&next){
                            // A newer address supersedes the pending challenge.
                            check=None;
                            candidate=Some(next);
                            due=Some(now.max(earliest));
                            let mut g=core.mobile.inner.lock().unwrap();
                            if ready {
                                policy.begin(now);
                                g.observe(core,"addressCandidate");
                            } else {g.status="正在验证公网入口".into();}
                        }
                        continue;
                    }
                    let Some(kind)=warning(&raw)? else { continue; };
                    kind
                }else{
                    output_open=false;
                    "outputClosed"
                };
                let mut g=core.mobile.inner.lock().unwrap();
                g.trace.warnings+=1;
                if policy.since.is_none(){
                    policy.begin(now);
                    g.observe(core,signal);
                }
                if candidate.is_some() && check.is_none() && due.is_none(){
                    due=Some(now.max(earliest));
                }
            }
        }
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[tokio::test]
    async fn listener_retirement_requires_own_confirmation() {
        let dir = env::temp_dir().join(new_id());
        fs::create_dir_all(&dir).unwrap();
        let (core, mut rx) = crate::native::fixture::with_pipe(&dir);
        core.mobile.inner.lock().unwrap().epoch = 7;
        let task = tokio::spawn({
            let core = core.clone();
            async move { retire(&core, 7).await }
        });
        let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
        assert_eq!(frame["opId"], 15);
        incoming(
            &core,
            json!({"kind":"mobile.listenerResult","epoch":6,"opId":13}),
        );
        assert!(core.mobile.inner.lock().unwrap().release_ack.is_some());
        incoming(
            &core,
            json!({"kind":"mobile.listenerResult","epoch":7,"opId":15}),
        );
        assert!(task.await.unwrap());
        drop(core);
        fs::remove_dir_all(dir).unwrap();
    }
    #[tokio::test]
    async fn proof_rejects_redirect_and_mismatched_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (response, expected) in [
            (
                "HTTP/1.1 302 Found\r\nLocation: /mobile-health\r\nContent-Length: 0\r\n\r\n",
                None,
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nnope",
                Some(false),
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ngood",
                Some(true),
            ),
        ] {
            let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let endpoint = server.local_addr().unwrap();
            let task = tokio::spawn(async move {
                let (mut stream, _) = server.accept().await.unwrap();
                let mut request = [0u8; 1024];
                assert!(stream.read(&mut request).await.unwrap() > 0);
                stream.write_all(response.as_bytes()).await.unwrap();
                assert!(
                    timeout(Duration::from_millis(60), server.accept())
                        .await
                        .is_err()
                );
            });
            assert_eq!(
                verify(&format!("http://{endpoint}"), "good").await,
                expected
            );
            task.await.unwrap();
        }
    }
    #[test]
    fn structured_rejections_not_broad_matches() {
        for (line, kind) in [
            ("level=error msg=invalid authtoken", AUTH),
            ("level=fatal msg=tunnel quota exceeded", QUOTA),
            ("level=error msg=subdomain is not reserved", RESERVED),
        ] {
            assert_eq!(warning(line), Err(kind));
            assert!(blocked(kind));
        }
        assert_eq!(
            warning("level=error timeout querying online process limit for region"),
            Ok(Some("timeoutWarning"))
        );
        assert_eq!(
            warning("level=error authentication service temporarily offline"),
            Ok(Some("unknownWarning"))
        );
        assert_eq!(warning("level=info quota"), Ok(None));
        assert!(!blocked(LOST));
        assert!(!blocked(UNREACHABLE));
    }
    #[tokio::test(start_paused = true)]
    async fn recovery_deadlines_and_backoff() {
        let mut p = Recovery::default();
        let base = Instant::now();
        p.begin(base);
        assert!(!p.failure(base));
        tokio::time::advance(Duration::from_secs(29)).await;
        p.begin(Instant::now());
        assert!(!p.failure(Instant::now()));
        assert!(!p.failure(Instant::now()));
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(p.failure(Instant::now()));
        p.verified(Instant::now());
        assert_eq!(p.failed, 0);
        p.begin(Instant::now());
        tokio::time::advance(Duration::from_secs(39)).await;
        assert!(!p.failure(Instant::now()));
        assert!(!p.failure(Instant::now()));
        assert!(p.failure(Instant::now()));
        for (i, sec) in [2, 4, 8, 16, 32, 64, 64].into_iter().enumerate() {
            assert_eq!(backoff(i as u32, 0), Duration::from_secs(sec));
            assert!(backoff(i as u32, 480) <= Duration::from_secs(64));
        }
    }
    #[tokio::test]
    async fn same_origin_retains_authorization_change_never_transfers_it() {
        let dir = env::temp_dir().join(new_id());
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("devices.json");
        let (core, _) = crate::native::fixture::with_pipe(&dir);
        let old = "https://one.cpolar.cn";
        let mut g = Gateway::default();
        g.auth.devices = json!({});
        g.ready(&core, old.into());
        let register = |g: &mut Gateway| {
            let invite = g.auth.open().unwrap();
            let token = invite["url"].as_str().unwrap().split_once('#').unwrap().1;
            let (session, device) = g.auth.exchange(&file, token, "Android").unwrap();
            (digest(session), device.unwrap())
        };
        let (first, device) = register(&mut g);
        let (second, other) = register(&mut g);
        let revoke = g.auth.authorize(&second).unwrap().to_owned();
        g.observe(&core, "warning");
        g.auth.revoke(&file, &revoke).unwrap();
        g.ready(&core, old.into());
        assert!(g.auth.authorize(&first).is_some());
        assert!(g.auth.renew(&file, &device).is_some());
        assert!(g.auth.renew(&file, &other).is_none());
        assert!(!g.trace.changed);
        let invite = g.auth.open().unwrap();
        g.ready(&core, "https://two.cpolar.cn".into());
        assert!(g.trace.changed);
        assert!(g.auth.authorize(&first).is_none());
        assert!(g.auth.renew(&file, &device).is_none());
        assert!(
            g.auth
                .exchange(
                    &file,
                    invite["url"].as_str().unwrap().split_once('#').unwrap().1,
                    "Android"
                )
                .is_none()
        );
        drop(core);
        fs::remove_dir_all(dir).unwrap();
    }
}
