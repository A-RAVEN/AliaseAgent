//! Local desktop management RPCs for external-agent onboarding prompt and
//! sanitized GitHub Issue feedback + Windows Credential Manager PAT storage.
use super::*;
use crate::external_guide::{
    GITHUB_API_BASE_DEFAULT, REPO_SLUG, build_sanitized_feedback, external_guide_payload,
    post_github_issue,
};

const MAX_TOKEN_BYTES: usize = 512;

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

#[cfg(windows)]
fn cred_target(profile: &str) -> Vec<u16> {
    format!("AliasAgent/{profile}/feedback/github_pat\0")
        .encode_utf16()
        .collect()
}

#[cfg(windows)]
fn write_token(profile: &str, token: &str) -> Result<(), RpcError> {
    use windows_sys::Win32::Security::Credentials::*;
    let mut target = cred_target(profile);
    let mut bytes = token.as_bytes().to_vec();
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
        Err(RpcError::internal("写入 Windows 凭据管理器失败"))
    }
}

#[cfg(windows)]
fn read_token(profile: &str) -> Option<String> {
    use windows_sys::Win32::Security::Credentials::*;
    let target = cred_target(profile);
    let mut ptr = std::ptr::null_mut();
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 || ptr.is_null() {
            return None;
        }
        let len = (*ptr).CredentialBlobSize as usize;
        let value = if len > 0 && len <= MAX_TOKEN_BYTES && !(*ptr).CredentialBlob.is_null() {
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
fn delete_token(profile: &str) -> Result<(), RpcError> {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::*;
    let target = cred_target(profile);
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0;
    if ok || unsafe { GetLastError() } == ERROR_NOT_FOUND {
        Ok(())
    } else {
        Err(RpcError::internal("清除 Windows 凭据管理器中的 Token 失败"))
    }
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

pub(super) async fn rpc(core: &Core, method: &str, p: &Value) -> RpcResult {
    if !p.is_object() {
        return Err(RpcError::invalid("参数必须是 JSON 对象"));
    }
    match method {
        "external.guide" => Ok(external_guide_payload(&core.profile)),
        "feedback.token.status" => Ok(json!({
            "configured": read_token(&core.profile).is_some(),
            "repo": REPO_SLUG,
        })),
        "feedback.token.set" => {
            let raw = p["token"]
                .as_str()
                .ok_or_else(|| RpcError::invalid("缺少 token 字符串"))?;
            let token = validate_token(raw)?;
            write_token(&core.profile, &token)?;
            Ok(json!({
                "configured": true,
                "repo": REPO_SLUG,
            }))
        }
        "feedback.token.clear" => {
            delete_token(&core.profile)?;
            Ok(json!({
                "configured": false,
                "repo": REPO_SLUG,
            }))
        }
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
    use tokio::net::TcpListener;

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
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let base = format!("http://{addr}");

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
}
