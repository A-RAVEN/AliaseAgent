//! Local desktop management RPCs for external-agent onboarding prompt and
//! sanitized GitHub Issue feedback + Windows Credential Manager PAT storage.
use super::*;
use crate::external_guide::{
    GITHUB_API_BASE_DEFAULT, REPO_SLUG, build_sanitized_feedback, external_guide_payload,
    post_github_issue,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

const MAX_TOKEN_BYTES: usize = 512;
const TOKEN_LEAF: &str = "github_pat";
const META_LEAF: &str = "github_meta";
const DEFAULT_OAUTH_BASE: &str = "https://github.com";
const DEFAULT_SCOPE: &str = "public_repo";
const DEVICE_CODE_PATH: &str = "/login/device/code";
const ACCESS_TOKEN_PATH: &str = "/login/oauth/access_token";
const DEVICE_FLOW_LIMIT: usize = 8;

fn validate_token(raw: &str) -> Result<String, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(RpcError::invalid("GitHub Token 不能为空"));
    }
    if trimmed.len() > MAX_TOKEN_BYTES {
        return Err(RpcError::invalid(format!(
            "GitHub Token 长度超出上限（{MAX_TOKEN_BYTES} 字节）"
        )));
    }
    if !trimmed.bytes().all(|b| (0x21..=0x7E).contains(&b)) {
        return Err(RpcError::invalid("GitHub Token 仅支持可见 ASCII 字符，不能含空白或换行"));
    }
    Ok(trimmed.to_owned())
}

fn credential_target(profile: &str, leaf: &str) -> String {
    format!("AliasAgent/{profile}/feedback/{leaf}")
}

#[cfg(windows)]
fn cred_target_named(profile: &str, leaf: &str) -> Vec<u16> {
    let mut target: Vec<u16> = credential_target(profile, leaf).encode_utf16().collect();
    target.push(0);
    target
}

#[cfg(windows)]
fn write_secret(profile: &str, leaf: &str, value: &str, failure: &str) -> Result<(), RpcError> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut target = cred_target_named(profile, leaf);
    let mut bytes = value.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    let ok = unsafe { CredWriteW(&cred, 0) } != 0;
    if ok {
        Ok(())
    } else {
        Err(RpcError::internal(failure))
    }
}

#[cfg(windows)]
fn read_secret(profile: &str, leaf: &str, limit: usize) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::*;
    let target = cred_target_named(profile, leaf);
    let mut ptr = std::ptr::null_mut();
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 || ptr.is_null() {
            return None;
        }
        let len = (*ptr).CredentialBlobSize as usize;
        let value = if len > 0 && len <= limit && !(*ptr).CredentialBlob.is_null() {
            let slice = std::slice::from_raw_parts((*ptr).CredentialBlob, len);
            std::str::from_utf8(slice).ok().map(str::to_owned)
        } else {
            None
        };
        CredFree(ptr.cast());
        value
    }
}

#[cfg(windows)]
fn delete_secret(profile: &str, leaf: &str, failure: &str) -> Result<(), RpcError> {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::*;
    let target = cred_target_named(profile, leaf);
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0;
    if ok || unsafe { GetLastError() } == ERROR_NOT_FOUND {
        Ok(())
    } else {
        Err(RpcError::internal(failure))
    }
}

#[cfg(windows)]
fn write_token(profile: &str, token: &str) -> Result<(), RpcError> {
    write_secret(profile, TOKEN_LEAF, token, "写入 Windows 凭据管理器失败")
}
#[cfg(windows)]
fn read_token(profile: &str) -> Option<String> {
    read_secret(profile, TOKEN_LEAF, MAX_TOKEN_BYTES)
}
#[cfg(windows)]
fn delete_token(profile: &str) -> Result<(), RpcError> {
    delete_secret(
        profile,
        TOKEN_LEAF,
        "清除 Windows 凭据管理器中的 Token 失败",
    )
}
#[cfg(windows)]
fn write_meta(profile: &str, meta: &str) -> Result<(), RpcError> {
    write_secret(
        profile,
        META_LEAF,
        meta,
        "写入 Windows 凭据管理器中的授权来源失败",
    )
}
#[cfg(windows)]
fn read_meta(profile: &str) -> Option<String> {
    read_secret(profile, META_LEAF, 4096)
}
#[cfg(windows)]
fn delete_meta(profile: &str) -> Result<(), RpcError> {
    delete_secret(
        profile,
        META_LEAF,
        "清除 Windows 凭据管理器中的授权来源失败",
    )
}

#[cfg(not(windows))]
fn write_token(_profile: &str, _token: &str) -> Result<(), RpcError> {
    Err(RpcError::internal("当前平台暂不支持凭据管理器存储 GitHub Token"))
}
#[cfg(not(windows))]
fn read_token(_profile: &str) -> Option<String> {
    None
}
#[cfg(not(windows))]
fn delete_token(_profile: &str) -> Result<(), RpcError> {
    Ok(())
}
#[cfg(not(windows))]
fn write_meta(_profile: &str, _meta: &str) -> Result<(), RpcError> {
    Err(RpcError::internal("当前平台暂不支持凭据管理器存储 GitHub Token"))
}
#[cfg(not(windows))]
fn read_meta(_profile: &str) -> Option<String> {
    None
}
#[cfg(not(windows))]
fn delete_meta(_profile: &str) -> Result<(), RpcError> {
    Ok(())
}

fn auth_source_from_meta(profile: &str) -> Option<String> {
    let raw = read_meta(profile)?;
    let value: Value = serde_json::from_str(&raw).ok()?;
    match value["authSource"].as_str() {
        Some("device_flow") => Some("device_flow".to_owned()),
        Some("gh_cli") => Some("gh_cli".to_owned()),
        Some("pat") => Some("pat".to_owned()),
        _ => None,
    }
}

fn write_auth_source(profile: &str, source: &str) -> Result<(), RpcError> {
    write_meta(profile, &json!({"authSource": source}).to_string())
}

fn non_empty_env(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn oauth_base() -> String {
    non_empty_env("ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE")
        .unwrap_or_else(|| DEFAULT_OAUTH_BASE.to_owned())
        .trim_end_matches('/')
        .to_owned()
}

fn device_client_id_env() -> Option<String> {
    non_empty_env("ALIASAGENT_GITHUB_CLIENT_ID")
}

fn locate_gh() -> Option<PathBuf> {
    if let Some(explicit) = non_empty_env("ALIASAGENT_GH_EXE") {
        let path = PathBuf::from(explicit);
        return path.is_file().then_some(path);
    }
    let path_env = env::var_os("PATH")?;
    let candidates: &[&str] = if cfg!(windows) {
        &["gh.exe", "gh.cmd", "gh.bat", "gh"]
    } else {
        &["gh"]
    };
    env::split_paths(&path_env)
        .flat_map(|dir| candidates.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

fn form_encode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn oauth_client(oauth_base: &str) -> Result<reqwest::Client, RpcError> {
    let builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10));
    let loopback = oauth_base.starts_with("http://127.0.0.1")
        || oauth_base.starts_with("http://localhost")
        || oauth_base.starts_with("http://[::1]");
    let builder = if loopback { builder.no_proxy() } else { builder };
    builder
        .build()
        .map_err(|_| RpcError::internal("初始化 GitHub 授权 HTTP 客户端失败"))
}

fn oauth_user_agent() -> String {
    format!("AliasAgent/{}", crate::external_guide::build_version())
}

#[derive(Clone)]
struct DeviceFlowState {
    profile: String,
    client_id: String,
    oauth_base: String,
    device_code: String,
    interval_secs: u64,
    expires_at_ms: i64,
    cancelled: bool,
}

fn device_flows() -> &'static std::sync::Mutex<HashMap<String, DeviceFlowState>> {
    static FLOWS: std::sync::OnceLock<std::sync::Mutex<HashMap<String, DeviceFlowState>>> =
        std::sync::OnceLock::new();
    FLOWS.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

fn lock_flows() -> std::sync::MutexGuard<'static, HashMap<String, DeviceFlowState>> {
    device_flows()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn start_error_message(http_status: u16, data: Option<&Value>) -> String {
    match data.and_then(|value| value["error"].as_str()) {
        Some("unauthorized_client" | "incorrect_client_credentials") => {
            "GitHub OAuth 客户端标识无效或未启用 Device Flow，请检查公开 Client ID".to_owned()
        }
        Some("invalid_scope") => "GitHub OAuth 授权范围无效，请检查 scope".to_owned(),
        _ => format!(
            "申请 GitHub Device Flow 短码失败（HTTP {http_status}），请检查网络与公开 Client ID 后重试"
        ),
    }
}

fn poll_error_message(http_status: u16) -> String {
    format!("GitHub 授权失败（HTTP {http_status}），请重新发起授权")
}

async fn device_start(core: &Core, p: &Value) -> RpcResult {
    let param_client_id = match p.get("clientId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .ok_or_else(|| RpcError::invalid("clientId 必须是字符串"))?
                .trim()
                .to_owned(),
        )
        .filter(|value| !value.is_empty()),
    };
    let client_id = param_client_id
        .or_else(device_client_id_env)
        .ok_or_else(|| {
            RpcError::invalid(
                "未配置 GitHub OAuth Client ID：请传入公开 clientId 或设置环境变量 ALIASAGENT_GITHUB_CLIENT_ID，也可改用本机 gh 登录或手动 PAT。",
            )
        })?;
    if client_id.len() > 256 {
        return Err(RpcError::invalid("clientId 过长（上限 256 字节）"));
    }
    let scope = match p.get("scope") {
        None | Some(Value::Null) => DEFAULT_SCOPE.to_owned(),
        Some(value) => {
            let trimmed = value
                .as_str()
                .ok_or_else(|| RpcError::invalid("scope 必须是字符串"))?
                .trim();
            if trimmed.is_empty() {
                DEFAULT_SCOPE.to_owned()
            } else {
                if trimmed.len() > 256 {
                    return Err(RpcError::invalid("scope 过长（上限 256 字节）"));
                }
                trimmed.to_owned()
            }
        }
    };
    let oauth_base = oauth_base();
    let url = format!("{oauth_base}{DEVICE_CODE_PATH}");
    let body = form_body(&[("client_id", &client_id), ("scope", &scope)]);
    let response = oauth_client(&oauth_base)?
        .post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", oauth_user_agent())
        .body(body)
        .send()
        .await
        .map_err(|_| RpcError::internal("申请 GitHub Device Flow 短码失败：无法连接 GitHub 授权服务"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let parsed: Option<Value> = serde_json::from_str(&text).ok();
    if !status.is_success() || parsed.as_ref().is_some_and(|value| value["error"].is_string()) {
        return Err(RpcError::internal(start_error_message(
            status.as_u16(),
            parsed.as_ref(),
        )));
    }
    let Some(data) = parsed else {
        return Err(RpcError::internal(
            "申请 GitHub Device Flow 短码失败：GitHub 返回了无法解析的响应",
        ));
    };
    let device_code = data["device_code"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RpcError::internal("GitHub Device Flow 响应缺少 device_code"))?
        .to_owned();
    let user_code = data["user_code"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RpcError::internal("GitHub Device Flow 响应缺少 user_code"))?
        .to_owned();
    let verification_uri = data["verification_uri"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RpcError::internal("GitHub Device Flow 响应缺少 verification_uri"))?
        .to_owned();
    let expires_in = data["expires_in"].as_u64().unwrap_or(900).min(3600);
    let interval = data["interval"].as_u64().unwrap_or(5).max(1);
    let now = now_ms();
    let expires_at_ms = now.saturating_add(
        i64::try_from(expires_in.saturating_mul(1000)).unwrap_or(i64::MAX),
    );
    let flow_id = new_id();
    {
        let mut flows = lock_flows();
        flows.retain(|_, state| !state.cancelled && now < state.expires_at_ms);
        if flows.len() >= DEVICE_FLOW_LIMIT {
            return Err(RpcError::internal(
                "同时进行的 GitHub 授权流程过多，请取消旧流程后重试",
            ));
        }
        flows.insert(
            flow_id.clone(),
            DeviceFlowState {
                profile: core.profile.clone(),
                client_id,
                oauth_base,
                device_code,
                interval_secs: interval,
                expires_at_ms,
                cancelled: false,
            },
        );
    }
    Ok(json!({
        "flowId": flow_id,
        "userCode": user_code,
        "verificationUri": verification_uri,
        "expiresIn": expires_in,
        "interval": interval,
    }))
}

async fn device_poll(p: &Value) -> RpcResult {
    let flow_id = p["flowId"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RpcError::invalid("缺少 flowId 字符串"))?
        .to_owned();
    let snapshot = {
        let mut flows = lock_flows();
        let Some(state) = flows.get(&flow_id).cloned() else {
            return Err(RpcError::invalid(
                "未找到对应的 GitHub 授权流程，可能已取消或过期",
            ));
        };
        if state.cancelled {
            flows.remove(&flow_id);
            return Ok(json!({"status": "cancelled"}));
        }
        if now_ms() >= state.expires_at_ms {
            flows.remove(&flow_id);
            return Ok(json!({"status": "expired"}));
        }
        state
    };
    let url = format!("{}{ACCESS_TOKEN_PATH}", snapshot.oauth_base);
    let body = form_body(&[
        ("client_id", &snapshot.client_id),
        ("device_code", &snapshot.device_code),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
    ]);
    let response = oauth_client(&snapshot.oauth_base)?
        .post(&url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("User-Agent", oauth_user_agent())
        .body(body)
        .send()
        .await
        .map_err(|_| RpcError::internal("查询 GitHub 授权状态失败：无法连接 GitHub 授权服务"))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let parsed: Option<Value> = serde_json::from_str(&text).ok();
    if let Some(token) = parsed
        .as_ref()
        .and_then(|value| value["access_token"].as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let token = match validate_token(token) {
            Ok(token) => token,
            Err(_) => {
                lock_flows().remove(&flow_id);
                return Err(RpcError::internal("GitHub 返回的访问令牌格式无效"));
            }
        };
        {
            let mut flows = lock_flows();
            let active = matches!(flows.get(&flow_id), Some(state) if !state.cancelled);
            flows.remove(&flow_id);
            if !active {
                return Ok(json!({"status": "cancelled"}));
            }
        }
        write_token(&snapshot.profile, &token)?;
        if let Err(error) = write_auth_source(&snapshot.profile, "device_flow") {
            let _ = delete_token(&snapshot.profile);
            return Err(error);
        }
        return Ok(json!({
            "status": "authorized",
            "configured": true,
            "authSource": "device_flow",
            "repo": REPO_SLUG,
        }));
    }
    match parsed.as_ref().and_then(|value| value["error"].as_str()) {
        Some("authorization_pending") => {
            let interval = lock_flows()
                .get(&flow_id)
                .map(|state| state.interval_secs)
                .unwrap_or(snapshot.interval_secs);
            Ok(json!({"status": "pending", "interval": interval}))
        }
        Some("slow_down") => {
            let mut flows = lock_flows();
            let Some(state) = flows.get_mut(&flow_id) else {
                return Ok(json!({"status": "cancelled"}));
            };
            if state.cancelled {
                flows.remove(&flow_id);
                return Ok(json!({"status": "cancelled"}));
            }
            state.interval_secs = state.interval_secs.saturating_add(5);
            let interval = state.interval_secs;
            Ok(json!({"status": "slow_down", "interval": interval}))
        }
        Some("expired_token") => {
            lock_flows().remove(&flow_id);
            Ok(json!({"status": "expired"}))
        }
        Some("access_denied") => {
            lock_flows().remove(&flow_id);
            Ok(json!({"status": "denied"}))
        }
        Some(_) | None => {
            lock_flows().remove(&flow_id);
            if parsed.as_ref().is_some_and(|value| value["error"].is_string()) {
                Err(RpcError::internal(poll_error_message(status.as_u16())))
            } else if status.is_success() {
                Err(RpcError::internal(
                    "GitHub 授权响应格式无效，请重新发起授权",
                ))
            } else {
                Err(RpcError::internal(poll_error_message(status.as_u16())))
            }
        }
    }
}

fn device_cancel(p: &Value) -> RpcResult {
    let flow_id = p["flowId"]
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| RpcError::invalid("缺少 flowId 字符串"))?;
    let mut flows = lock_flows();
    if let Some(state) = flows.get_mut(flow_id) {
        state.cancelled = true;
    }
    Ok(json!({"cancelled": true}))
}

async fn import_gh(core: &Core) -> RpcResult {
    let Some(gh) = locate_gh() else {
        return Err(RpcError::invalid(
            "未检测到本机 gh CLI：请先安装 GitHub CLI 并完成 gh auth login，或改用浏览器短码授权/手动 PAT。",
        ));
    };
    let mut command = tokio::process::Command::new(&gh);
    command
        .args(["auth", "token"])
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let output = match tokio::time::timeout(
        std::time::Duration::from_secs(5),
        command.output(),
    )
    .await
    {
        Ok(Ok(output)) => output,
        Ok(Err(_)) => {
            return Err(RpcError::invalid(
                "无法启动本机 gh CLI，请确认已安装并可执行；不会自动打开登录窗口",
            ));
        }
        Err(_) => {
            return Err(RpcError::internal(
                "读取本机 gh 登录凭据超时（5 秒），请检查 gh 状态后重试",
            ));
        }
    };
    if !output.status.success() {
        return Err(RpcError::invalid(
            "本机 gh 尚未登录：请先在终端执行 gh auth login，或改用浏览器短码授权/手动 PAT。",
        ));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let token = match validate_token(&raw) {
        Ok(token) => token,
        Err(_) => {
            return Err(RpcError::invalid(
                "本机 gh 返回的令牌格式无效，请重新执行 gh auth login",
            ));
        }
    };
    write_token(&core.profile, &token)?;
    if let Err(error) = write_auth_source(&core.profile, "gh_cli") {
        let _ = delete_token(&core.profile);
        return Err(error);
    }
    Ok(json!({
        "imported": true,
        "configured": true,
        "authSource": "gh_cli",
        "repo": REPO_SLUG,
    }))
}

pub(super) async fn rpc(core: &Core, method: &str, p: &Value) -> RpcResult {
    if !p.is_object() {
        return Err(RpcError::invalid("参数必须是 JSON 对象"));
    }
    match method {
        "external.guide" => Ok(external_guide_payload(&core.profile)),
        "feedback.token.status" => {
            let configured = read_token(&core.profile).is_some();
            let auth_source = if configured {
                auth_source_from_meta(&core.profile)
            } else {
                None
            };
            Ok(json!({
                "configured": configured,
                "repo": REPO_SLUG,
                "authSource": auth_source,
                "ghCliAvailable": locate_gh().is_some(),
                "deviceClientIdConfigured": device_client_id_env().is_some(),
            }))
        }
        "feedback.token.set" => {
            let raw = p["token"]
                .as_str()
                .ok_or_else(|| RpcError::invalid("缺少 token 字符串"))?;
            let token = validate_token(raw)?;
            write_token(&core.profile, &token)?;
            if let Err(error) = write_auth_source(&core.profile, "pat") {
                let _ = delete_token(&core.profile);
                return Err(error);
            }
            Ok(json!({
                "configured": true,
                "repo": REPO_SLUG,
                "authSource": "pat",
            }))
        }
        "feedback.token.clear" => {
            delete_token(&core.profile)?;
            delete_meta(&core.profile)?;
            Ok(json!({
                "configured": false,
                "repo": REPO_SLUG,
                "authSource": null,
            }))
        }
        "feedback.github.device.start" => device_start(core, p).await,
        "feedback.github.device.poll" => device_poll(p).await,
        "feedback.github.device.cancel" => device_cancel(p),
        "feedback.github.importGh" => import_gh(core).await,
        "feedback.prepare" => {
            let mut prepared = prepare_from_params(core, p)?;
            prepared["tokenConfigured"] = json!(read_token(&core.profile).is_some());
            Ok(prepared)
        }
        "feedback.submit" => {
            let api_base = env::var("ALIASAGENT_FEEDBACK_GITHUB_API_BASE")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| GITHUB_API_BASE_DEFAULT.to_owned());
            submit_with(core, p, &api_base, read_token(&core.profile)).await
        }
        _ => Err(RpcError::new(-32601, "Method not found")),
    }
}

fn prepare_from_params(core: &Core, p: &Value) -> Result<Value, RpcError> {
    let title = p["title"]
        .as_str()
        .ok_or_else(|| RpcError::invalid("缺少 title 字符串"))?;
    let body = p["body"]
        .as_str()
        .ok_or_else(|| RpcError::invalid("缺少 body 字符串"))?;
    let category = match p.get("category") {
        None | Some(Value::Null) => "bug",
        Some(v) => v
            .as_str()
            .ok_or_else(|| RpcError::invalid("category 必须是字符串"))?,
    };
    let include_diagnostics = match p.get("includeDiagnostics") {
        None | Some(Value::Null) => true,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| RpcError::invalid("includeDiagnostics 必须是布尔值"))?,
    };
    build_sanitized_feedback(title, body, category, include_diagnostics, &core.profile, "running")
        .map_err(RpcError::invalid)
}

async fn submit_with(
    core: &Core,
    p: &Value,
    api_base: &str,
    token: Option<String>,
) -> RpcResult {
    let dry_run = match p.get("dryRun") {
        None | Some(Value::Null) => false,
        Some(v) => v
            .as_bool()
            .ok_or_else(|| RpcError::invalid("dryRun 必须是布尔值"))?,
    };
    let prepared = prepare_from_params(core, p)?;
    if dry_run {
        return Ok(json!({
            "submitted": false,
            "dryRun": true,
            "repo": prepared["repo"],
            "title": prepared["title"],
            "labels": prepared["labels"],
            "markdown": prepared["markdown"],
            "prefilledUrl": prepared["prefilledUrl"],
            "tokenConfigured": token.is_some(),
        }));
    }
    let Some(token) = token else {
        return Ok(json!({
            "submitted": false,
            "reason": "github_token_not_configured",
            "repo": prepared["repo"],
            "title": prepared["title"],
            "labels": prepared["labels"],
            "markdown": prepared["markdown"],
            "prefilledUrl": prepared["prefilledUrl"],
        }));
    };
    let labels: Vec<String> = prepared["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    post_github_issue(
        api_base,
        &token,
        prepared["title"].as_str().unwrap_or_default(),
        prepared["markdown"].as_str().unwrap_or_default(),
        &labels,
    )
    .await
    .map_err(RpcError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, extract::Request, http::StatusCode, routing::post};
    use percent_encoding::percent_decode_str;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::net::TcpListener;

    fn decode_body(text: &str) -> String {
        percent_decode_str(text).decode_utf8_lossy().into_owned()
    }

    struct EnvVarGuard {
        key: &'static str,
        previous: Option<std::ffi::OsString>,
    }
    impl EnvVarGuard {
        fn set(key: &'static str, value: impl AsRef<std::ffi::OsStr>) -> Self {
            let previous = env::var_os(key);
            // SAFETY: feedback tests run with --test-threads=1 and restore the value on drop.
            unsafe { env::set_var(key, value) };
            Self { key, previous }
        }
        fn remove(key: &'static str) -> Self {
            let previous = env::var_os(key);
            // SAFETY: feedback tests run with --test-threads=1 and restore the value on drop.
            unsafe { env::remove_var(key) };
            Self { key, previous }
        }
    }
    impl Drop for EnvVarGuard {
        fn drop(&mut self) {
            // SAFETY: restoring the exact pre-test value in a single-threaded test process.
            unsafe {
                match &self.previous {
                    Some(value) => env::set_var(self.key, value),
                    None => env::remove_var(self.key),
                }
            }
        }
    }

    #[cfg(windows)]
    struct CredCleanup(String);
    #[cfg(windows)]
    impl Drop for CredCleanup {
        fn drop(&mut self) {
            let _ = delete_token(&self.0);
            let _ = delete_meta(&self.0);
        }
    }

    async fn start_mock(app: Router) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), server)
    }

    #[tokio::test]
    async fn submit_handles_dry_run_missing_token_201_and_401_without_leaking_token() {
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let core = crate::native::fixture::core(&root);
        let params = json!({
            "title": "CLI 反馈测试",
            "body": "详细复现说明",
            "category": "external-agent",
            "includeDiagnostics": true
        });

        // 1) Missing token returns structured fallback with prefilledUrl
        let fallback = submit_with(&core, &params, "http://127.0.0.1:1", None)
            .await
            .unwrap();
        assert_eq!(fallback["submitted"], false);
        assert_eq!(fallback["reason"], "github_token_not_configured");
        assert!(fallback["prefilledUrl"].as_str().unwrap().starts_with("https://github.com/A-RAVEN/AliaseAgent/issues/new?"));

        // 2) Dry run never hits network even with token
        let mut dry = params.clone();
        dry["dryRun"] = json!(true);
        let dry_res = submit_with(&core, &dry, "http://127.0.0.1:1", Some("secret_pat_123".into()))
            .await
            .unwrap();
        assert_eq!(dry_res["submitted"], false);
        assert_eq!(dry_res["dryRun"], true);
        assert_eq!(dry_res["tokenConfigured"], true);
        assert!(!dry_res.to_string().contains("secret_pat_123"));

        // 3) Mock GitHub API 201 Created & 401 Unauthorized
        let app = Router::new().route(
            "/repos/A-RAVEN/AliaseAgent/issues",
            post(|req: Request| async move {
                let auth = req
                    .headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_owned();
                if auth == "Bearer good_pat_xyz" {
                    (
                        StatusCode::CREATED,
                        [(axum::http::header::CONTENT_TYPE, "application/json")],
                        json!({
                            "number": 42,
                            "html_url": "https://github.com/A-RAVEN/AliaseAgent/issues/42"
                        })
                        .to_string(),
                    )
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        [(axum::http::header::CONTENT_TYPE, "application/json")],
                        json!({"message": "Bad credentials"}).to_string(),
                    )
                }
            }),
        );
        let (base, server) = start_mock(app).await;

        let ok = submit_with(&core, &params, &base, Some("good_pat_xyz".into()))
            .await
            .unwrap();
        assert_eq!(ok["submitted"], true);
        assert_eq!(ok["issueNumber"], 42);
        assert_eq!(ok["issueUrl"], "https://github.com/A-RAVEN/AliaseAgent/issues/42");

        let err = submit_with(&core, &params, &base, Some("bad_secret_token_999".into()))
            .await
            .unwrap_err();
        assert!(err.message.contains("401"));
        assert!(!err.message.contains("bad_secret_token_999"));

        server.abort();
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_device_flow_pending_slow_down_authorized_and_status_without_leaks() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let config_before = fs::read(&core.config).ok();

        let device_bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let token_bodies = Arc::new(Mutex::new(Vec::<String>::new()));
        let token_calls = Arc::new(AtomicUsize::new(0));
        let device_log = Arc::clone(&device_bodies);
        let token_log = Arc::clone(&token_bodies);
        let token_count = Arc::clone(&token_calls);
        let app = Router::new()
            .route(
                "/login/device/code",
                post(move |req: Request| {
                    let log = Arc::clone(&device_log);
                    async move {
                        let content_type = req
                            .headers()
                            .get("content-type")
                            .and_then(|value| value.to_str().ok())
                            .unwrap_or("")
                            .to_owned();
                        let bytes = axum::body::to_bytes(req.into_body(), 65_536).await.unwrap();
                        let body = String::from_utf8_lossy(&bytes).into_owned();
                        log.lock().unwrap().push(format!("{content_type}\n{body}"));
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_TYPE, "application/json")],
                            json!({
                                "device_code": "device-secret-code-123",
                                "user_code": "ABCD-1234",
                                "verification_uri": "https://github.com/login/device",
                                "expires_in": 900,
                                "interval": 5
                            })
                            .to_string(),
                        )
                    }
                }),
            )
            .route(
                "/login/oauth/access_token",
                post(move |req: Request| {
                    let log = Arc::clone(&token_log);
                    let count = Arc::clone(&token_count);
                    async move {
                        let content_type = req
                            .headers()
                            .get("content-type")
                            .and_then(|value| value.to_str().ok())
                            .unwrap_or("")
                            .to_owned();
                        let bytes = axum::body::to_bytes(req.into_body(), 65_536).await.unwrap();
                        let body = String::from_utf8_lossy(&bytes).into_owned();
                        log.lock().unwrap().push(format!("{content_type}\n{body}"));
                        let call = count.fetch_add(1, Ordering::SeqCst);
                        let payload = match call {
                            0 => json!({"error": "authorization_pending"}),
                            1 => json!({"error": "slow_down"}),
                            _ => json!({
                                "access_token": "gho_device_secret_token_987",
                                "token_type": "bearer",
                                "scope": "public_repo"
                            }),
                        };
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_TYPE, "application/json")],
                            payload.to_string(),
                        )
                    }
                }),
            );
        let (base, server) = start_mock(app).await;
        let _oauth = EnvVarGuard::set("ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE", &base);
        let _client = EnvVarGuard::set("ALIASAGENT_GITHUB_CLIENT_ID", "env-client-id");

        let started = rpc(
            &core,
            "feedback.github.device.start",
            &json!({"clientId": "test-client-id", "scope": "public_repo"}),
        )
        .await
        .unwrap();
        let started_text = started.to_string();
        assert_eq!(started["userCode"], "ABCD-1234");
        assert_eq!(started["verificationUri"], "https://github.com/login/device");
        assert_eq!(started["expiresIn"], 900);
        assert_eq!(started["interval"], 5);
        assert!(started["flowId"].as_str().is_some_and(|value| !value.is_empty()));
        assert!(!started_text.contains("device-secret-code-123"));
        assert!(!started_text.contains("device_code"));
        assert!(!started_text.contains("gho_device_secret_token_987"));
        let flow_id = started["flowId"].as_str().unwrap().to_owned();

        {
            let bodies = device_bodies.lock().unwrap();
            assert_eq!(bodies.len(), 1);
            assert!(bodies[0].contains("application/x-www-form-urlencoded"));
            let form = decode_body(&bodies[0]);
            assert!(form.contains("client_id=test-client-id"), "{form}");
            assert!(form.contains("scope=public_repo"), "{form}");
        }

        let pending = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
        )
        .await
        .unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["interval"], 5);
        assert!(!pending.to_string().contains("device-secret-code-123"));
        assert!(!pending.to_string().contains("gho_device_secret_token_987"));

        let slow = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
        )
        .await
        .unwrap();
        assert_eq!(slow["status"], "slow_down");
        assert_eq!(slow["interval"], 10);

        let authorized = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
        )
        .await
        .unwrap();
        assert_eq!(authorized["status"], "authorized");
        assert_eq!(authorized["configured"], true);
        assert_eq!(authorized["authSource"], "device_flow");
        assert_eq!(authorized["repo"], REPO_SLUG);
        let authorized_text = authorized.to_string();
        assert!(!authorized_text.contains("gho_device_secret_token_987"));
        assert!(!authorized_text.contains("device-secret-code-123"));
        assert!(!authorized_text.contains("access_token"));

        {
            let bodies = token_bodies.lock().unwrap();
            assert_eq!(bodies.len(), 3);
            for (index, body) in bodies.iter().enumerate() {
                assert!(body.contains("application/x-www-form-urlencoded"), "call {index}");
                let form = decode_body(body);
                assert!(form.contains("client_id=test-client-id"), "{form}");
                assert!(form.contains("device_code=device-secret-code-123"), "{form}");
                assert!(
                    form.contains("grant_type=urn:ietf:params:oauth:grant-type:device_code"),
                    "{form}"
                );
            }
        }

        assert_eq!(
            read_token(&profile).as_deref(),
            Some("gho_device_secret_token_987")
        );
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], true);
        assert_eq!(status["authSource"], "device_flow");
        assert_eq!(status["deviceClientIdConfigured"], true);
        assert!(status["ghCliAvailable"].is_boolean());
        let status_text = status.to_string();
        assert!(!status_text.contains("gho_device_secret_token_987"));
        assert!(!status_text.contains("device-secret-code-123"));

        let after = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
        )
        .await;
        assert_eq!(after.unwrap_err().code, -32602);

        let config_after = fs::read(&core.config).ok();
        assert_eq!(config_before, config_after);
        if let Some(bytes) = &config_after {
            let config_text = String::from_utf8_lossy(bytes);
            assert!(!config_text.contains("gho_device_secret_token_987"));
            assert!(!config_text.contains("device-secret-code-123"));
        }
        server.abort();
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_device_flow_requires_client_id_and_reports_status_fields() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let _oauth = EnvVarGuard::remove("ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE");
        let _client = EnvVarGuard::remove("ALIASAGENT_GITHUB_CLIENT_ID");
        let missing_gh = root.join("missing-gh.exe");
        let _gh = EnvVarGuard::set("ALIASAGENT_GH_EXE", &missing_gh);

        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], false);
        assert_eq!(status["repo"], REPO_SLUG);
        assert_eq!(status["authSource"], Value::Null);
        assert_eq!(status["ghCliAvailable"], false);
        assert_eq!(status["deviceClientIdConfigured"], false);

        for params in [json!({}), json!({"clientId": "   "})] {
            let error = rpc(&core, "feedback.github.device.start", &params)
                .await
                .unwrap_err();
            assert_eq!(error.code, -32602);
            assert!(error.message.contains("Client ID"), "{}", error.message);
        }
        let bad_type = rpc(&core, "feedback.github.device.start", &json!({"clientId": 5}))
            .await
            .unwrap_err();
        assert_eq!(bad_type.code, -32602);
        assert!(bad_type.message.contains("clientId 必须是字符串"));

        let _client = EnvVarGuard::set("ALIASAGENT_GITHUB_CLIENT_ID", "env-client-id");
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["deviceClientIdConfigured"], true);

        let poll_missing = rpc(&core, "feedback.github.device.poll", &json!({}))
            .await
            .unwrap_err();
        assert_eq!(poll_missing.code, -32602);
        let cancel_missing = rpc(&core, "feedback.github.device.cancel", &json!({}))
            .await
            .unwrap_err();
        assert_eq!(cancel_missing.code, -32602);
        for _ in 0..2 {
            let cancelled = rpc(
                &core,
                "feedback.github.device.cancel",
                &json!({"flowId": "no-such-flow"}),
            )
            .await
            .unwrap();
            assert_eq!(cancelled["cancelled"], true);
        }

        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_device_flow_cancel_and_expired_denied_error_paths_clean_state() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let _client = EnvVarGuard::set("ALIASAGENT_GITHUB_CLIENT_ID", "env-client-id");

        let token_calls = Arc::new(AtomicUsize::new(0));
        let token_log = Arc::new(Mutex::new(Vec::<String>::new()));
        let count = Arc::clone(&token_calls);
        let log = Arc::clone(&token_log);
        let app = Router::new()
            .route(
                "/login/device/code",
                post(|_req: Request| async move {
                    (
                        StatusCode::OK,
                        [(axum::http::header::CONTENT_TYPE, "application/json")],
                        json!({
                            "device_code": "device-secret-code-err",
                            "user_code": "ERR1-0000",
                            "verification_uri": "https://github.com/login/device",
                            "expires_in": 900,
                            "interval": 5
                        })
                        .to_string(),
                    )
                }),
            )
            .route(
                "/login/oauth/access_token",
                post(move |req: Request| {
                    let log = Arc::clone(&log);
                    let count = Arc::clone(&count);
                    async move {
                        let bytes = axum::body::to_bytes(req.into_body(), 65_536).await.unwrap();
                        log.lock()
                            .unwrap()
                            .push(String::from_utf8_lossy(&bytes).into_owned());
                        let call = count.fetch_add(1, Ordering::SeqCst);
                        let (status, payload) = match call {
                            0 => (
                                StatusCode::OK,
                                json!({"error": "authorization_pending"}),
                            ),
                            1 => (StatusCode::OK, json!({"error": "expired_token"})),
                            2 => (StatusCode::BAD_REQUEST, json!({"error": "access_denied"})),
                            _ => (
                                StatusCode::BAD_REQUEST,
                                json!({"error": "incorrect_device_code"}),
                            ),
                        };
                        (
                            status,
                            [(axum::http::header::CONTENT_TYPE, "application/json")],
                            payload.to_string(),
                        )
                    }
                }),
            );
        let (base, server) = start_mock(app).await;
        let _oauth = EnvVarGuard::set("ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE", &base);

        // Cancel before poll: poll returns cancelled without hitting the token endpoint.
        let started = rpc(&core, "feedback.github.device.start", &json!({}))
            .await
            .unwrap();
        let cancel_flow = started["flowId"].as_str().unwrap().to_owned();
        let cancelled = rpc(
            &core,
            "feedback.github.device.cancel",
            &json!({"flowId": cancel_flow}),
        )
        .await
        .unwrap();
        assert_eq!(cancelled["cancelled"], true);
        let after_cancel = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": cancel_flow}),
        )
        .await
        .unwrap();
        assert_eq!(after_cancel["status"], "cancelled");
        assert_eq!(token_calls.load(Ordering::SeqCst), 0);
        assert!(read_token(&profile).is_none());

        // Pending then server-side expired_token.
        let flow_expired = rpc(&core, "feedback.github.device.start", &json!({}))
            .await
            .unwrap()["flowId"]
            .as_str()
            .unwrap()
            .to_owned();
        let pending = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_expired}),
        )
        .await
        .unwrap();
        assert_eq!(pending["status"], "pending");
        let expired = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_expired}),
        )
        .await
        .unwrap();
        assert_eq!(expired["status"], "expired");
        assert_eq!(
            rpc(&core, "feedback.github.device.poll", &json!({"flowId": flow_expired}))
                .await
                .unwrap_err()
                .code,
            -32602
        );
        assert!(read_token(&profile).is_none());

        // access_denied cleans state and writes nothing.
        let flow_denied = rpc(&core, "feedback.github.device.start", &json!({}))
            .await
            .unwrap()["flowId"]
            .as_str()
            .unwrap()
            .to_owned();
        let denied = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_denied}),
        )
        .await
        .unwrap();
        assert_eq!(denied["status"], "denied");
        assert!(read_token(&profile).is_none());

        // Other OAuth errors return a sanitized Chinese error without secrets.
        let flow_error = rpc(&core, "feedback.github.device.start", &json!({}))
            .await
            .unwrap()["flowId"]
            .as_str()
            .unwrap()
            .to_owned();
        let error = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_error}),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, -32603);
        assert!(error.message.contains("GitHub 授权失败"), "{}", error.message);
        assert!(!error.message.contains("device-secret-code-err"));
        assert!(!error.message.contains("incorrect_device_code"));
        assert!(!error.to_string().contains("gho_"));
        assert!(read_token(&profile).is_none());
        assert_eq!(token_calls.load(Ordering::SeqCst), 4);
        let bodies = token_log.lock().unwrap();
        for body in bodies.iter() {
            let form = decode_body(body);
            assert!(form.contains("device_code=device-secret-code-err"), "{form}");
        }
        drop(bodies);

        server.abort();
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_device_flow_local_expiry_cleans_flow_without_polling_network() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let _client = EnvVarGuard::set("ALIASAGENT_GITHUB_CLIENT_ID", "env-client-id");

        let token_calls = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&token_calls);
        let app = Router::new()
            .route(
                "/login/device/code",
                post(|_req: Request| async move {
                    (
                        StatusCode::OK,
                        [(axum::http::header::CONTENT_TYPE, "application/json")],
                        json!({
                            "device_code": "device-local-expire",
                            "user_code": "EXP0-0000",
                            "verification_uri": "https://github.com/login/device",
                            "expires_in": 0,
                            "interval": 1
                        })
                        .to_string(),
                    )
                }),
            )
            .route(
                "/login/oauth/access_token",
                post(move |_req: Request| {
                    let count = Arc::clone(&count);
                    async move {
                        count.fetch_add(1, Ordering::SeqCst);
                        (
                            StatusCode::OK,
                            [(axum::http::header::CONTENT_TYPE, "application/json")],
                            json!({"error": "authorization_pending"}).to_string(),
                        )
                    }
                }),
            );
        let (base, server) = start_mock(app).await;
        let _oauth = EnvVarGuard::set("ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE", &base);

        let started = rpc(&core, "feedback.github.device.start", &json!({}))
            .await
            .unwrap();
        assert_eq!(started["expiresIn"], 0);
        let flow_id = started["flowId"].as_str().unwrap().to_owned();
        let expired = rpc(
            &core,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
        )
        .await
        .unwrap();
        assert_eq!(expired["status"], "expired");
        assert_eq!(token_calls.load(Ordering::SeqCst), 0);
        assert!(read_token(&profile).is_none());
        assert_eq!(
            rpc(&core, "feedback.github.device.poll", &json!({"flowId": flow_id}))
                .await
                .unwrap_err()
                .code,
            -32602
        );
        server.abort();
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_import_gh_success_failure_and_never_echoes_token() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let config_before = fs::read(&core.config).ok();
        let _client = EnvVarGuard::remove("ALIASAGENT_GITHUB_CLIENT_ID");

        // 1) Missing gh executable is a clear Chinese precondition error.
        let missing = root.join("missing-gh.exe");
        let _gh_missing = EnvVarGuard::set("ALIASAGENT_GH_EXE", &missing);
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["ghCliAvailable"], false);
        let error = rpc(&core, "feedback.github.importGh", &json!({}))
            .await
            .unwrap_err();
        assert_eq!(error.code, -32602);
        assert!(error.message.contains("gh"), "{}", error.message);
        assert!(read_token(&profile).is_none());

        // 2) Fake logged-in gh: verifies GH_PROMPT_DISABLED=1 and exact args auth token.
        let script = root.join("fake-gh.cmd");
        fs::write(
            &script,
            "@echo off\r\n\
             if not \"%GH_PROMPT_DISABLED%\"==\"1\" exit /b 7\r\n\
             if not \"%1\"==\"auth\" exit /b 7\r\n\
             if not \"%2\"==\"token\" exit /b 7\r\n\
             echo gho_ghcli_secret_token_456\r\n",
        )
        .unwrap();
        let _gh_ok = EnvVarGuard::set("ALIASAGENT_GH_EXE", &script);
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["ghCliAvailable"], true);
        let imported = rpc(&core, "feedback.github.importGh", &json!({}))
            .await
            .unwrap();
        assert_eq!(imported["imported"], true);
        assert_eq!(imported["configured"], true);
        assert_eq!(imported["authSource"], "gh_cli");
        assert_eq!(imported["repo"], REPO_SLUG);
        let imported_text = imported.to_string();
        assert!(!imported_text.contains("gho_ghcli_secret_token_456"));
        assert_eq!(
            read_token(&profile).as_deref(),
            Some("gho_ghcli_secret_token_456")
        );
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], true);
        assert_eq!(status["authSource"], "gh_cli");
        assert!(!status.to_string().contains("gho_ghcli_secret_token_456"));

        // 3) gh not logged in returns a clear error without writing credentials.
        let cleared = rpc(&core, "feedback.token.clear", &json!({})).await.unwrap();
        assert_eq!(cleared["configured"], false);
        assert!(read_token(&profile).is_none());
        fs::write(
            &script,
            "@echo off\r\n\
             if not \"%GH_PROMPT_DISABLED%\"==\"1\" exit /b 7\r\n\
             if not \"%1\"==\"auth\" exit /b 7\r\n\
             if not \"%2\"==\"token\" exit /b 7\r\n\
             exit /b 1\r\n",
        )
        .unwrap();
        let error = rpc(&core, "feedback.github.importGh", &json!({}))
            .await
            .unwrap_err();
        assert_eq!(error.code, -32602);
        assert!(error.message.contains("尚未登录"), "{}", error.message);
        assert!(read_token(&profile).is_none());

        // 4) Malformed stdout is rejected without echoing the raw output.
        fs::write(&script, "@echo off\r\necho not a valid token\r\n").unwrap();
        let error = rpc(&core, "feedback.github.importGh", &json!({}))
            .await
            .unwrap_err();
        assert_eq!(error.code, -32602);
        assert!(error.message.contains("格式无效"), "{}", error.message);
        assert!(!error.message.contains("not a valid token"));
        assert!(read_token(&profile).is_none());

        let config_after = fs::read(&core.config).ok();
        assert_eq!(config_before, config_after);
        if let Some(bytes) = &config_after {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains("gho_ghcli_secret_token_456"));
        }
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn feedback_token_set_marks_pat_and_clear_removes_credentials_and_meta() {
        let profile = format!("test-{}", new_id());
        let _cleanup = CredCleanup(profile.clone());
        let root = std::env::temp_dir().join(new_id());
        fs::create_dir_all(&root).unwrap();
        let mut core = crate::native::fixture::core(&root);
        core.profile = profile.clone();
        let config_before = fs::read(&core.config).ok();

        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], false);
        assert_eq!(status["authSource"], Value::Null);

        let saved = rpc(
            &core,
            "feedback.token.set",
            &json!({"token": "ghp_pat_secret_789"}),
        )
        .await
        .unwrap();
        assert_eq!(saved["configured"], true);
        assert_eq!(saved["authSource"], "pat");
        assert!(!saved.to_string().contains("ghp_pat_secret_789"));
        assert_eq!(read_token(&profile).as_deref(), Some("ghp_pat_secret_789"));
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], true);
        assert_eq!(status["authSource"], "pat");
        assert!(!status.to_string().contains("ghp_pat_secret_789"));

        let cleared = rpc(&core, "feedback.token.clear", &json!({})).await.unwrap();
        assert_eq!(cleared["configured"], false);
        assert_eq!(cleared["authSource"], Value::Null);
        assert!(read_token(&profile).is_none());
        assert!(auth_source_from_meta(&profile).is_none());
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], false);
        assert_eq!(status["authSource"], Value::Null);

        // Legacy token without meta stays configured and reports a null source.
        write_token(&profile, "ghp_legacy_token").unwrap();
        let status = rpc(&core, "feedback.token.status", &json!({})).await.unwrap();
        assert_eq!(status["configured"], true);
        assert_eq!(status["authSource"], Value::Null);
        rpc(&core, "feedback.token.clear", &json!({})).await.unwrap();
        assert!(read_token(&profile).is_none());

        let config_after = fs::read(&core.config).ok();
        assert_eq!(config_before, config_after);
        if let Some(bytes) = &config_after {
            let text = String::from_utf8_lossy(bytes);
            assert!(!text.contains("ghp_pat_secret_789"));
            assert!(!text.contains("ghp_legacy_token"));
        }
        drop(core);
        let _ = fs::remove_dir_all(&root);
    }
}
