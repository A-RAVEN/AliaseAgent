//! Offline-capable CLI subcommands:
//! - `aliasagent [环境选项] guide external-agent [--json]`
//! - `aliasagent [环境选项] feedback prepare|submit ...`
use super::{Error, Result, call, positive_integer, profile};
use crate::external_guide::{
    GITHUB_API_BASE_DEFAULT, build_sanitized_feedback, external_guide_payload, post_github_issue,
};
use serde_json::json;
use std::{env, fs, io::Read, time::Duration};

pub(super) fn execute_guide(options: &profile::Options, args: &[String]) -> Result<u8> {
    let topic = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| Error::Input("用法：aliasagent [环境选项] guide external-agent [--json]".into()))?;
    if topic != "external-agent" {
        return Err(Error::Input(format!("未知指南主题：{topic}（当前支持 external-agent）")));
    }
    let mut as_json = false;
    for flag in &args[1..] {
        match flag.as_str() {
            "--json" if !as_json => as_json = true,
            _ => return Err(Error::Input(format!("guide external-agent 参数无效：{flag}"))),
        }
    }
    let prof = options.offline_profile()?;
    let payload = external_guide_payload(&prof);
    if as_json {
        println!("{payload}");
    } else {
        println!("{}", payload["prompt"].as_str().unwrap_or_default());
    }
    Ok(0)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum AuthCommand {
    Status,
    Login {
        client_id: Option<String>,
        timeout_secs: u64,
    },
    ImportGh,
    Logout,
}

const AUTH_USAGE: &str = "用法：aliasagent [环境选项] feedback auth status | login [--client-id ID] [--timeout-sec 秒] | import-gh | logout";

pub(super) fn parse_auth(args: &[String]) -> Result<AuthCommand> {
    let sub = args.first().map(String::as_str).ok_or_else(|| Error::Input(AUTH_USAGE.into()))?;
    match sub {
        "status" | "import-gh" | "logout" => {
            if let Some(extra) = args.get(1) {
                return Err(Error::Input(format!("feedback auth {sub} 参数无效：{extra}")));
            }
            Ok(match sub {
                "status" => AuthCommand::Status,
                "import-gh" => AuthCommand::ImportGh,
                _ => AuthCommand::Logout,
            })
        }
        "login" => {
            let mut client_id: Option<String> = None;
            let mut timeout_secs: Option<u64> = None;
            let mut i = 1;
            while i < args.len() {
                let arg = args[i].as_str();
                let next = |idx: &mut usize, name: &str| -> Result<String> {
                    *idx += 1;
                    args.get(*idx)
                        .cloned()
                        .ok_or_else(|| Error::Input(format!("{name} 缺少参数值")))
                };
                match arg {
                    "--client-id" => {
                        if client_id.is_some() {
                            return Err(Error::Input("重复传入 --client-id".into()));
                        }
                        let value = next(&mut i, "--client-id")?;
                        let trimmed = value.trim();
                        if trimmed.is_empty() {
                            return Err(Error::Input("--client-id 不能为空".into()));
                        }
                        client_id = Some(trimmed.to_owned());
                    }
                    "--timeout-sec" => {
                        if timeout_secs.is_some() {
                            return Err(Error::Input("重复传入 --timeout-sec".into()));
                        }
                        let value = next(&mut i, "--timeout-sec")?;
                        let secs = positive_integer(&value)
                            .filter(|seconds| *seconds > 0 && *seconds <= 3600)
                            .ok_or_else(|| {
                                Error::Input("--timeout-sec 必须是 1–3600 的整数".into())
                            })?;
                        timeout_secs = Some(secs);
                    }
                    _ => return Err(Error::Input(format!("未知或不允许的参数：{arg}"))),
                }
                i += 1;
            }
            Ok(AuthCommand::Login {
                client_id,
                timeout_secs: timeout_secs.unwrap_or(900),
            })
        }
        _ => Err(Error::Input(format!(
            "未知 feedback auth 子命令：{sub}（支持 status / login / import-gh / logout）"
        ))),
    }
}

async fn execute_auth(options: profile::Options, args: &[String]) -> Result<u8> {
    let command = parse_auth(args)?;
    let endpoint = options.endpoint()?;
    match command {
        AuthCommand::Status => {
            let result = call(&endpoint, "feedback.token.status", &json!({}), false).await?;
            println!("{result}");
            Ok(0)
        }
        AuthCommand::ImportGh => {
            let result = call(&endpoint, "feedback.github.importGh", &json!({}), false).await?;
            println!("{result}");
            Ok(0)
        }
        AuthCommand::Logout => {
            let result = call(&endpoint, "feedback.token.clear", &json!({}), false).await?;
            println!("{result}");
            Ok(0)
        }
        AuthCommand::Login {
            client_id,
            timeout_secs,
        } => execute_auth_login(&endpoint, client_id, timeout_secs).await,
    }
}

async fn execute_auth_login(
    endpoint: &profile::Endpoint,
    client_id: Option<String>,
    timeout_secs: u64,
) -> Result<u8> {
    let mut start_params = json!({});
    if let Some(id) = client_id {
        start_params["clientId"] = json!(id);
    }
    let started = call(endpoint, "feedback.github.device.start", &start_params, false).await?;
    let flow_id = started["flowId"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| Error::Connection("核心返回的 GitHub 授权流程缺少 flowId".into()))?
        .to_owned();
    let user_code = started["userCode"].as_str().unwrap_or_default();
    let verification_uri = started["verificationUri"].as_str().unwrap_or_default();
    if user_code.is_empty() || verification_uri.is_empty() {
        let _ = call(
            endpoint,
            "feedback.github.device.cancel",
            &json!({"flowId": flow_id}),
            false,
        )
        .await;
        return Err(Error::Connection(
            "核心返回的 GitHub 授权短码信息不完整".into(),
        ));
    }
    eprintln!("请在浏览器打开 {verification_uri} 并输入一次性短码：{user_code}");
    let expires_secs = started["expiresIn"]
        .as_u64()
        .filter(|value| *value > 0)
        .unwrap_or(timeout_secs);
    let mut interval = started["interval"].as_u64().unwrap_or(5).max(1);
    let budget = timeout_secs.min(expires_secs).max(1);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(budget);
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            let _ = call(
                endpoint,
                "feedback.github.device.cancel",
                &json!({"flowId": flow_id}),
                false,
            )
            .await;
            println!("{}", json!({"status": "timeout"}));
            return Ok(5);
        }
        let wait = Duration::from_secs(interval).min(deadline - now);
        tokio::time::sleep(wait).await;
        if tokio::time::Instant::now() >= deadline {
            continue;
        }
        interval = match call(
            endpoint,
            "feedback.github.device.poll",
            &json!({"flowId": flow_id}),
            false,
        )
        .await
        {
            Ok(result) => match result["status"].as_str().unwrap_or_default() {
                "authorized" => {
                    println!("{result}");
                    return Ok(0);
                }
                "pending" => result["interval"].as_u64().unwrap_or(interval).max(1),
                "slow_down" => result["interval"].as_u64().unwrap_or(interval + 5).max(1),
                "cancelled" => {
                    return Err(Error::Method(json!({"status": "cancelled", "flowId": flow_id})));
                }
                "expired" => {
                    return Err(Error::Method(json!({"status": "expired", "flowId": flow_id})));
                }
                "denied" => {
                    return Err(Error::Method(json!({"status": "denied", "flowId": flow_id})));
                }
                other => {
                    return Err(Error::Connection(format!(
                        "核心返回未知的 GitHub 授权状态：{other}"
                    )));
                }
            },
            Err(error) => {
                let _ = call(
                    endpoint,
                    "feedback.github.device.cancel",
                    &json!({"flowId": flow_id}),
                    false,
                )
                .await;
                return Err(error);
            }
        };
    }
}

#[derive(Debug)]
struct FeedbackArgs {
    submit: bool,
    title: String,
    body: String,
    category: String,
    include_diagnostics: bool,
    dry_run: bool,
}

fn read_body_source(inline: Option<String>, file: Option<String>, from_stdin: bool) -> Result<String> {
    let count = usize::from(inline.is_some()) + usize::from(file.is_some()) + usize::from(from_stdin);
    if count != 1 {
        return Err(Error::Input(
            "必须且只能指定 --body <正文>、--body-file <路径> 或 --body - 其中之一".into(),
        ));
    }
    let raw = if let Some(text) = inline {
        text
    } else if let Some(path) = file {
        fs::read_to_string(&path)
            .map_err(|e| Error::Input(format!("读取 --body-file 失败（{path}）：{e}")))?
    } else {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| Error::Input(format!("从标准输入读取反馈正文失败：{e}")))?;
        buf
    };
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    if clean.trim().is_empty() {
        return Err(Error::Input("反馈正文不能为空".into()));
    }
    Ok(clean.to_owned())
}

fn parse_feedback(args: &[String]) -> Result<FeedbackArgs> {
    let sub = args
        .first()
        .map(String::as_str)
        .ok_or_else(|| Error::Input("用法：aliasagent [环境选项] feedback prepare|submit|auth ...".into()))?;
    let submit = match sub {
        "prepare" => false,
        "submit" => true,
        _ => return Err(Error::Input(format!("未知 feedback 子命令：{sub}（支持 prepare / submit / auth）"))),
    };
    let mut title: Option<String> = None;
    let mut body_inline: Option<String> = None;
    let mut body_file: Option<String> = None;
    let mut body_stdin = false;
    let mut category: Option<String> = None;
    let mut include_diagnostics = true;
    let mut no_diag_seen = false;
    let mut dry_run = false;

    let mut i = 1;
    while i < args.len() {
        let arg = args[i].as_str();
        let next = |idx: &mut usize, name: &str| -> Result<String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| Error::Input(format!("{name} 缺少参数值")))
        };
        match arg {
            "--title" => {
                if title.is_some() {
                    return Err(Error::Input("重复传入 --title".into()));
                }
                title = Some(next(&mut i, "--title")?);
            }
            "--body" => {
                if body_inline.is_some() || body_stdin {
                    return Err(Error::Input("重复传入 --body".into()));
                }
                let val = next(&mut i, "--body")?;
                if val == "-" {
                    body_stdin = true;
                } else {
                    body_inline = Some(val);
                }
            }
            "--body-file" => {
                if body_file.is_some() {
                    return Err(Error::Input("重复传入 --body-file".into()));
                }
                body_file = Some(next(&mut i, "--body-file")?);
            }
            "--category" => {
                if category.is_some() {
                    return Err(Error::Input("重复传入 --category".into()));
                }
                category = Some(next(&mut i, "--category")?);
            }
            "--no-diagnostics" => {
                if no_diag_seen {
                    return Err(Error::Input("重复传入 --no-diagnostics".into()));
                }
                no_diag_seen = true;
                include_diagnostics = false;
            }
            "--dry-run" if submit => {
                if dry_run {
                    return Err(Error::Input("重复传入 --dry-run".into()));
                }
                dry_run = true;
            }
            _ => return Err(Error::Input(format!("未知或不允许的参数：{arg}"))),
        }
        i += 1;
    }

    let title = title
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Input("缺少必填参数 --title".into()))?;
    let body = read_body_source(body_inline, body_file, body_stdin)?;
    let category = category.unwrap_or_else(|| "bug".to_owned());
    Ok(FeedbackArgs {
        submit,
        title,
        body,
        category,
        include_diagnostics,
        dry_run,
    })
}

pub(super) async fn execute_feedback(options: profile::Options, args: &[String]) -> Result<u8> {
    if args.first().map(String::as_str) == Some("auth") {
        return execute_auth(options, &args[1..]).await;
    }
    let parsed = parse_feedback(args)?;
    let prof = options.offline_profile()?;

    // Validate & build offline first so bad inputs fail before touching network/core.
    let prepared = build_sanitized_feedback(
        &parsed.title,
        &parsed.body,
        &parsed.category,
        parsed.include_diagnostics,
        &prof,
        "offline",
    )
    .map_err(Error::Input)?;

    if !parsed.submit {
        println!("{prepared}");
        return Ok(0);
    }

    let env_token = env::var("ALIASAGENT_FEEDBACK_GITHUB_TOKEN")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    if parsed.dry_run {
        let out = json!({
            "submitted": false,
            "dryRun": true,
            "repo": prepared["repo"],
            "title": prepared["title"],
            "labels": prepared["labels"],
            "markdown": prepared["markdown"],
            "prefilledUrl": prepared["prefilledUrl"],
            "tokenConfigured": env_token.is_some(),
        });
        println!("{out}");
        return Ok(0);
    }

    if let Some(token) = env_token {
        let api_base = env::var("ALIASAGENT_FEEDBACK_GITHUB_API_BASE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| GITHUB_API_BASE_DEFAULT.to_owned());
        let labels: Vec<String> = prepared["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let res = post_github_issue(
            &api_base,
            &token,
            prepared["title"].as_str().unwrap_or_default(),
            prepared["markdown"].as_str().unwrap_or_default(),
            &labels,
        )
        .await
        .map_err(Error::Connection)?;
        println!("{res}");
        return Ok(0);
    }

    // No env token: try running local core (Credential Manager token); if core
    // is offline or unreachable, gracefully return the prefilled GitHub URL.
    if let Ok(ep) = options.endpoint() {
        let rpc_params = json!({
            "title": parsed.title,
            "body": parsed.body,
            "category": parsed.category,
            "includeDiagnostics": parsed.include_diagnostics,
            "dryRun": false,
        });
        match call(&ep, "feedback.submit", &rpc_params, false).await {
            Ok(res) => {
                println!("{res}");
                return Ok(0);
            }
            Err(Error::Method(err)) => return Err(Error::Method(err)),
            Err(Error::Input(err)) => return Err(Error::Input(err)),
            Err(Error::Connection(_)) => {}
        }
    }

    let fallback = json!({
        "submitted": false,
        "reason": "github_token_not_configured",
        "repo": prepared["repo"],
        "title": prepared["title"],
        "labels": prepared["labels"],
        "markdown": prepared["markdown"],
        "prefilledUrl": prepared["prefilledUrl"],
    });
    println!("{fallback}");
    Ok(0)
}
