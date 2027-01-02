//! Only the official app server sees login IDs. The CLI gets an unrelated ID.
use super::*;
use tokio::sync::{RwLock, oneshot};

#[derive(Default)]
pub(crate) struct Account {
    pub(super) usage: Arc<RwLock<()>>,
    operation: AsyncMutex<Option<Login>>,
    // Ephemeral confirmation identity. No provider account ID or email is
    // serialized into an API response, config, log or persistent store.
    reference: std::sync::Mutex<Option<(String, String)>>,
}
struct Login {
    id: String,
    result: Value,
    cancel: Option<oneshot::Sender<()>>,
}
fn browser_url(raw: &str) -> bool {
    raw.starts_with("https://auth.openai.com/oauth/authorize?")
        && raw
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'"' | b'\\'))
}
fn authorize(url: &str) -> Result<(), RpcError> {
    if !browser_url(url) {
        return Err(failed("Codex 授权地址未通过校验"));
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let target: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
        // SAFETY: a NUL-terminated HTTPS URI with a fixed origin and path.
        let opened = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                windows_sys::w!("open"),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if opened as isize > 32 {
            return Ok(());
        }
    }
    Err(failed("无法打开系统浏览器"))
}
impl Account {
    fn reference_for(&self, account: &Value) -> Option<String> {
        let mut active = self.reference.lock().unwrap();
        let id = account["id"].as_str().or_else(|| account["accountId"].as_str());
        let email = account["email"].as_str();
        if id.or(email).is_none_or(|s| s.is_empty()) {
            *active = None;
            return None;
        }
        let identity = digest(&json!([account["type"],id,email]));
        if let Some((key, reference)) = active.as_ref()
            && key == &identity
        {
            return Some(reference.clone());
        }
        let reference = new_id();
        *active = Some((identity, reference.clone()));
        Some(reference)
    }
}

async fn read(server: &mut Server, state: &Account) -> RpcResult {
    let a = match server
        .request("account/read", json!({"refreshToken":true}))
        .await
    {
        Err(error) if error.message == "Codex 授权已失效，请重新登录" => {
            state.reference_for(&Value::Null);
            return Ok(json!({"state":"expired"}));
        }
        result => result?,
    };
    let reference = state.reference_for(&a["account"]);
    if a["account"].is_null() {
        return Ok(json!({"state":"signedOut"}));
    }
    let hint = a["account"]["email"]
        .as_str()
        .and_then(|s| s.chars().next())
        .filter(char::is_ascii_alphanumeric)
        .map(|s| format!("{s}***"))
        .unwrap_or_else(|| "***".into());
    Ok(json!({"state":"signedIn","accountHint":hint,"accountRef":reference}))
}
async fn finish(server: &mut Server, id: &str, rx: oneshot::Receiver<()>, state: &Account) -> RpcResult {
    let completed = async {
        loop {
            let event = server.next().await?;
            if event["method"] == "account/login/completed" && event["params"]["loginId"] == id {
                return if event["params"]["success"] == true {
                    state.reference_for(&Value::Null);
                    read(server, state).await
                } else {
                    Err(failed("登录失败"))
                };
            }
        }
    };
    let state = tokio::select! {
        biased;
        _=rx=>"cancelled",
        _=tokio::time::sleep(std::time::Duration::from_secs(300))=>"expired",
        result=completed=>return result,
    };
    let cancel = server
        .request("account/login/cancel", json!({"loginId":id}))
        .await?;
    if cancel["status"] != "canceled" {
        // A previous signed-in account is not proof that this operation won.
        return Ok(json!({"state":"failed"}));
    }
    Ok(json!({"state":state}))
}

pub(crate) async fn rpc(core: &Core, method: &str, p: &Value) -> RpcResult {
    dispatch(core, method, p, Server::account(core), authorize).await
}

async fn dispatch(
    core: &Core,
    method: &str,
    p: &Value,
    open: impl std::future::Future<Output = Result<Server, RpcError>>,
    open_browser: fn(&str) -> Result<(), RpcError>,
) -> RpcResult {
    let query = matches!(method, "codex.auth.status" | "codex.auth.cancel");
    let id = p.get("operationId").and_then(Value::as_str);
    let expected = p.get("accountRef").and_then(Value::as_str).filter(|s| !s.is_empty());
    let guarded_logout = method == "codex.auth.logout" && expected.is_some();
    if !p
        .as_object()
        .is_some_and(|o| o.len() == usize::from((query && id.is_some()) || guarded_logout))
        || (method == "codex.auth.cancel" && id.is_none())
    {
        return Err(invalid("账号操作参数无效"));
    }
    let mut current = core.codex_auth.operation.lock().await;
    if let Some(id) = id
        && current.as_ref().is_none_or(|op| op.id != id)
    {
        return Err(invalid("登录操作已失效，请刷新状态"));
    }
    if let Some(op) = current.as_mut() {
        let pending = matches!(op.result["state"].as_str(), Some("pending" | "cancelling"));
        if pending && method == "codex.auth.logout" {
            return Err(invalid("请先取消登录"));
        }
        if pending
            && method == "codex.auth.cancel"
            && let Some(tx) = op.cancel.take()
        {
            let _ = tx.send(());
            op.result["state"] = json!("cancelling");
        }
        if pending || id.is_some() {
            return Ok(op.result.clone());
        }
    }
    let lease = if method == "codex.auth.status" {
        None
    } else {
        Some(
            core.codex_auth
                .usage
                .clone()
                .try_write_owned()
                .map_err(|_| failed("Codex 正在使用中，请等待本轮结束"))?,
        )
    };
    let mut server = open.await?;
    if method != "codex.auth.start" {
        let answer = async {
            if method == "codex.auth.logout" {
                if let Some(reference) = expected {
                    let fresh = read(&mut server, &core.codex_auth).await?;
                    if fresh["state"] != "signedIn" || fresh["accountRef"] != reference {
                        return Err(invalid("账号已变化，已取消退出"));
                    }
                }
                server.request("account/logout", json!({})).await?;
                core.codex_auth.reference_for(&Value::Null);
                *current = None;
                core.notify("codex.auth.changed", json!({}));
            }
            read(&mut server, &core.codex_auth).await
        }
        .await;
        server.close(false).await;
        return answer;
    }
    let started = server
        .request("account/login/start", json!({"type":"chatgpt"}))
        .await
        .map_err(|_| failed("无法启动 Codex 登录，请确认官方程序支持账号授权"))?;
    let login = required(&started, "loginId")?.to_owned();
    if let Err(e) = open_browser(required(&started, "authUrl")?) {
        let _ = server
            .request("account/login/cancel", json!({"loginId":login}))
            .await;
        server.close(false).await;
        return Err(e);
    }
    let op_id = new_id();
    let pending = json!({"state":"pending","operationId":op_id});
    let (tx, rx) = oneshot::channel();
    *current = Some(Login {
        id: op_id.clone(),
        result: pending.clone(),
        cancel: Some(tx),
    });
    // Other desktop windows must follow the same operation. Subscribers
    // obtain its state through the local account API, never via broadcast.
    core.notify("codex.auth.changed", json!({}));
    let state = core.codex_auth.clone();
    tokio::spawn(async move {
        let mut result = finish(&mut server, &login, rx, &state)
            .await
            .unwrap_or_else(|_| json!({"state":"failed"}));
        server.close(false).await;
        let mut current = state.operation.lock().await;
        if let Some(op) = current.as_mut().filter(|o| o.id == op_id) {
            result["operationId"] = json!(op_id);
            op.result = result;
            op.cancel = None;
        }
        drop(lease);
    });
    Ok(pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masked_accounts_have_distinct_ephemeral_references() {
        let state = Account::default();
        let a = json!({"email":"a1@example.invalid"});
        let b = json!({"email":"a2@example.invalid"});
        let first = state.reference_for(&a).unwrap();
        assert_eq!(state.reference_for(&a).unwrap(), first);
        assert_ne!(state.reference_for(&b).unwrap(), first);
        assert!(state.reference_for(&Value::Null).is_none());
        assert_ne!(state.reference_for(&a).unwrap(), first);
    }

    #[test]
    fn codex_account_browser_origin() {
        assert!(browser_url(
            "https://auth.openai.com/oauth/authorize?state=example"
        ));
        for url in [
            "https://auth.openai.com.evil/",
            "http://auth.openai.com/oauth/authorize?",
            "https://auth.openai.com/oauth/authorize?\"",
            "file:///tmp/foo",
        ] {
            assert!(!browser_url(url));
        }
    }
    #[tokio::test]
    async fn codex_account_idle_concurrent_starts_ignore_other_callback() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let f = crate::native::chat::tests::SingleDisplay::new().await;
        let mut core = f.turn.core.clone();
        let (tx, mut rx) = tokio::sync::mpsc::channel(32);
        core.tx = tx;
        let core = &core;
        let opens = AtomicUsize::new(0);
        let params = json!({});
        let start = || dispatch(core, "codex.auth.start", &params, async {
            assert_eq!(opens.fetch_add(1, Ordering::SeqCst), 0);
            tokio::task::yield_now().await;
            Ok(Server::protocol_test(core))
        }, |url| {
            assert!(browser_url(url));
            Ok(())
        });
        let respond = async {
            let frame: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            let run = frame["run"].clone();
            let login: Value = serde_json::from_slice(&rx.recv().await.unwrap()).unwrap();
            assert_eq!(login["payload"]["message"]["method"], "account/login/start");
            core.event(json!({"generation":core.generation,"run":run,"sequence":1,
                "event":{"kind":"message","message":{"id":1,"result":{
                    "loginId":"issuer-id","authUrl":"https://auth.openai.com/oauth/authorize?state=test"}}}}));
            run
        };
        let (a, b, run) = tokio::join!(start(), start(), respond);
        let pending = a.unwrap();
        assert_eq!(pending, b.unwrap());
        assert_eq!(pending["state"], "pending");
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        assert!(!pending.to_string().contains("issuer-id"));
        assert!(!pending.to_string().contains("authorize"));
        for (sequence, message) in [
            json!({"method":"account/login/completed","params":{"loginId":"old","success":false}}),
            json!({"method":"account/login/completed","params":{"loginId":"issuer-id","success":true}}),
            json!({"id":2,"result":{"account":{"email":"x@example.invalid"}}}),
        ].into_iter().enumerate() {
            core.event(json!({"generation":core.generation,"run":run,"sequence":sequence+2,
                "event":{"kind":"message","message":message}}));
        }
        core.event(json!({"generation":core.generation,"run":run,"sequence":5,"event":{"kind":"complete"}}));
        let query = json!({"operationId":pending["operationId"]});
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                tokio::task::yield_now().await;
                let status = rpc(core, "codex.auth.status", &query).await.unwrap();
                if status["state"] != "pending" { break status; }
            }
        }).await.unwrap();
        assert_eq!(result["state"], "signedIn");
        assert_eq!(result["operationId"], pending["operationId"]);
        assert_eq!(result["accountHint"], "x***");
        assert_eq!(result["accountRef"], json!(core.codex_auth.reference_for(&json!({"email":"x@example.invalid"}))));
        assert!(!result.to_string().contains("@example.invalid"));
    }

    #[tokio::test]
    async fn codex_account_pending_and_stale_operations() {
        let f = crate::native::chat::tests::SingleDisplay::new().await;
        let core = &f.turn.core;
        let (tx, rx) = oneshot::channel();
        *core.codex_auth.operation.lock().await = Some(Login {
            id: "current".into(),
            result: json!({"state":"pending","operationId":"current"}),
            cancel: Some(tx),
        });
        assert_eq!(
            rpc(core, "codex.auth.start", &json!({})).await.unwrap()["operationId"],
            "current"
        );
        assert!(
            rpc(core, "codex.auth.cancel", &json!({"operationId":"old"}))
                .await
                .is_err()
        );
        assert!(rpc(core, "codex.auth.logout", &json!({})).await.is_err());
        assert_eq!(
            rpc(core, "codex.auth.cancel", &json!({"operationId":"current"}))
                .await
                .unwrap()["state"],
            "cancelling"
        );
        rx.await.unwrap();
        let params = json!({});
        let (one, two) = tokio::join!(
            rpc(core, "codex.auth.start", &params),
            rpc(core, "codex.auth.start", &params)
        );
        for response in [one, two] {
            assert_eq!(response.unwrap(), json!({"operationId":"current","state":"cancelling"}));
        }
        assert!(rpc(core, "codex.auth.status", &json!({"operationId":"old"})).await.is_err());
        assert!(rpc(core, "codex.auth.start", &json!({"loginId":"unexpected"})).await.is_err());
    }
}
