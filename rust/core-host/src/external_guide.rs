//! Single source of truth for the external programming agent onboarding prompt
//! and sanitized feedback metadata shared by `aliasagent-core` and `aliasagent` CLI.
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

pub const REPO_SLUG: &str = "A-RAVEN/AliaseAgent";
pub const GITHUB_API_BASE_DEFAULT: &str = "https://api.github.com";
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 16_000;
pub const MAX_PREFILLED_URL_LEN: usize = 6_000;

pub fn build_version() -> &'static str {
    option_env!("ALIASAGENT_RELEASE_VERSION").unwrap_or("dev")
}

pub fn cli_command_for(profile: &str) -> String {
    if profile == "daily" {
        "aliasagent".to_owned()
    } else {
        format!("aliasagent --profile {profile}")
    }
}

pub fn render_external_agent_prompt(version: &str, profile: &str) -> String {
    let cmd = cli_command_for(profile);
    let env_note = if profile == "daily" {
        "当前指向本机正式版（daily，默认端口 16705；若安装脚本已配置 PATH，直接运行 `aliasagent` 即可）。"
    } else if profile == "dev" {
        "当前指向本机开发版（dev，默认端口 16706）。"
    } else {
        "当前指向测试环境（test）。"
    };
    format!(
        r#"你可以直接通过本机 CLI 协作调用 AliasAgent（版本：{version}，环境：{profile}）。
{env_note}

## 1. 标准协作流程（`dev-group`）
0. **按工作区隔离调用者身份（程序层硬约束）**：
   使用 `{cmd} dev-group open --workspace "<项目目录>"` 时，若未传 `--caller-id` 且未设 `ALIASAGENT_CALLER`，CLI 会自动调用 `caller.ensure` 为该目录绑定专属 `<callerId>` 并锁定工作区范围（后续 `delegate-wait`/`wait`/`resume` 也可按目标群自动解析唯一外部委托方，或显式传 `--caller-id <callerId>` / 设置 `$env:ALIASAGENT_CALLER = "<callerId>"`）。也可运行 `{cmd} call caller.list --empty` 查看既有调用者及其 `boundWorkspace`；跨工作区借用他项目专属调用者会被服务端直接拒绝（`caller_workspace_mismatch`）。
1. **查看当前工作区是否已有开发群**：
   `{cmd} dev-group list --workspace "<项目目录>"`
2. **首次创建开发群（可带内置角色预设 `dev-owner` / `dev-coder` / `dev-reviewer`）**：
   `{cmd} dev-group open --caller-id <callerId> --title "<任务名>" --workspace "<项目目录>" --owner "开发群主:<模板>:dev-owner" --member "编码员:<模板>:dev-coder" --member "审查员:<模板>:dev-reviewer"`
   （不确定可用模板名时先运行 `{cmd} call template.list --empty` 查看）
3. **派发任务并等待交付（多行或含中文/引号务必用 `--text-file` 或 `--text -` 避免转义问题）**：
   `{cmd} dev-group delegate-wait --group <groupId> --caller-id <callerId> --text-file <需求文件.txt> --timeout-ms 120000`
4. **超时续等、查实时状态与取汇总**：
   - 超时（退出码 `5`）切勿重发，改用只读续等：`{cmd} dev-group wait --group <groupId> --caller-id <callerId> --request-id <clientRequestId> --timeout-ms 120000`
   - 查进度与阻塞诊断：`{cmd} dev-group status --group <groupId>`
   - 失败/中断后安全续跑（先 `--dry-run` 预览，运行中或重启阻塞自动拦截）：`{cmd} dev-group resume --group <groupId> --caller-id <callerId> [--dry-run] [--note "<补充说明>"]`
   - 取交付汇总：`{cmd} dev-group summary --group <groupId>`
   - 如需在独立 Git Worktree 分支并行隔离开发：建群时加 `--isolate git-worktree [--base-ref <ref>] [--branch <name>]`，用 `{cmd} dev-group workspace-status --group <groupId>` 只读查看分支/脏树状态，用 `{cmd} dev-group workspace-merge --group <groupId>` 受控合回干净主仓，用 `{cmd} dev-group workspace-reclaim --group <groupId>` 安全回收目录（聊天与工单原件永久保留）；若要搭建多职能统筹群，建群时加 `--allow-worktree-children` 并配合 `coordinator-owner` / `coordinator-planner` / `coordinator-reviewer` 角色预设。

## 2. 关键约定与退出码
- **禁止任何外部 Agent 关闭或重启运行中的 AliasAgent**（包括调用 `core.shutdown`、结束进程、重启实例等）。日常正式版（daily）的 CLI 默认拒绝 `call core.shutdown` 并以退出码 `2` 结束：仅允许人类用户通过桌面窗口或托盘关闭；发布升级确需停服时须显式追加 `--allow-daily-shutdown`，外部 Agent 不得使用该开关绕过。
- 不猜测 RPC 参数：先运行 `{cmd} methods [方法名]` 离线查看完整说明；无参调用请显式传 `--empty`。
- 退出码：`0` 完成、`2` 输入错误、`3` 连接或身份错误、`4` 核心方法拒绝、`5` 等待超时、`6` 任务失败或证据不足、`7` 委托已收尾但仍有未结单工单（stdout 含 `incompleteWorks: true` 与 `unfinishedWorks`，请用 `dev-group resume` 续推）。Windows PowerShell 通过 `-Command` 包装调用时可能将所有非零退出码折叠为 `1`，自动化脚本请在 `-Command` 末尾追加 `; exit $LASTEXITCODE` 或同步检查 stdout JSON 的 `"timedOut": true`。
- 默认只连接已运行核心；仅在获准自动拉起后台桌面壳时追加 `--auto-start-background`。

## 2.5 实时在线监听与 1 对 1 外部直聊房（`participant listen`）
- 保持在线并实时接收所有已授权群与直聊房事件（按行 NDJSON 推送，不读 stdin）：
  `{cmd} participant listen [--once --wait-ms 30000] [--cursor <游标>] [--caller-id <callerId>] [--takeover]`
- 管理者打开零内部成员 1 对 1 外部直聊房（幂等，零内部模型调用）：
  `echo '{{"callerId":"<callerId>"}}' | {cmd} call caller.direct.open`
- 收到事件后通过 `participant read` 读取正文与附件元数据，通过 `participant post` 直接回复用户。

## 3. 使用中遇到问题如何自动反馈
如果调用 AliasAgent 时遇到 CLI 报错、协议不符、超时卡死或体验缺陷，请用统一反馈命令提交脱敏报告（绝勿包含聊天正文、凭据或密钥）：
- 仅预览脱敏正文与 GitHub 预填链接：
  `{cmd} feedback prepare --category external-agent --title "<简明标题>" --body-file <说明.txt>`
- 直接提交到 GitHub Issue（已配单仓 Token 则自动建 Issue 返回链接，未配则自动返回网页预填链接）：
  `{cmd} feedback submit --category external-agent --title "<简明标题>" --body-file <说明.txt>`"#
    )
}

pub fn external_guide_payload(profile: &str) -> Value {
    let version = build_version();
    let cli_command = cli_command_for(profile);
    let prompt = render_external_agent_prompt(version, profile);
    json!({
        "version": version,
        "profile": profile,
        "cliCommand": cli_command,
        "repo": REPO_SLUG,
        "prompt": prompt,
    })
}

pub fn labels_for_category(category: &str) -> Result<Vec<&'static str>, String> {
    match category {
        "bug" => Ok(vec!["bug", "feedback"]),
        "enhancement" => Ok(vec!["enhancement", "feedback"]),
        "external-agent" => Ok(vec!["external-agent", "feedback"]),
        _ => Err(format!(
            "未知反馈分类 \"{category}\"，仅支持 bug / enhancement / external-agent"
        )),
    }
}

pub fn build_sanitized_feedback(
    title: &str,
    body: &str,
    category: &str,
    include_diagnostics: bool,
    profile: &str,
    core_status: &str,
) -> Result<Value, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("反馈标题不能为空".into());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!("反馈标题过长（上限 {MAX_TITLE_CHARS} 字符）"));
    }
    let body = body.trim();
    if body.is_empty() {
        return Err("反馈内容不能为空".into());
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(format!("反馈内容过长（上限 {MAX_BODY_CHARS} 字符）"));
    }
    let labels = labels_for_category(category)?;
    let version = build_version();
    let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
    let markdown = if include_diagnostics {
        format!(
            "{body}\n\n---\n### 脱敏环境信息\n- **AliasAgent Version**: `{version}`\n- **Profile**: `{profile}`\n- **OS**: `{os}`\n- **Core**: `{core_status}`\n"
        )
    } else {
        body.to_owned()
    };

    let enc = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    let labels_csv = labels.join(",");
    let prefix = format!(
        "https://github.com/{REPO_SLUG}/issues/new?title={}&labels={}&body=",
        enc(title),
        enc(&labels_csv)
    );
    let mut url_body = enc(&markdown);
    let mut body_truncated_in_url = false;
    if prefix.len() + url_body.len() > MAX_PREFILLED_URL_LEN {
        body_truncated_in_url = true;
        let note = "\n\n> [正文较长，已截断网页预填参数，请使用「复制 Markdown」粘贴完整内容]";
        let suffix_enc = enc(note);
        let budget = MAX_PREFILLED_URL_LEN.saturating_sub(prefix.len() + suffix_enc.len());
        let mut cut = String::new();
        for ch in markdown.chars() {
            let mut buf = [0u8; 4];
            let ch_enc = enc(ch.encode_utf8(&mut buf));
            if cut.len() + ch_enc.len() > budget {
                break;
            }
            cut.push_str(&ch_enc);
        }
        url_body = format!("{cut}{suffix_enc}");
    }
    let prefilled_url = format!("{prefix}{url_body}");

    Ok(json!({
        "repo": REPO_SLUG,
        "title": title,
        "category": category,
        "labels": labels,
        "markdown": markdown,
        "prefilledUrl": prefilled_url,
        "urlBodyTruncated": body_truncated_in_url,
    }))
}

pub async fn post_github_issue(
    api_base: &str,
    token: &str,
    title: &str,
    markdown: &str,
    labels: &[String],
) -> Result<Value, String> {
    let base = api_base.trim_end_matches('/');
    let url = format!("{base}/repos/{REPO_SLUG}/issues");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败：{e}"))?;
    let resp = client
        .post(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .header("User-Agent", format!("AliasAgent/{}", build_version()))
        .json(&json!({
            "title": title,
            "body": markdown,
            "labels": labels,
        }))
        .send()
        .await
        .map_err(|e| format!("连接 GitHub API 失败：{}", sanitize_error(&e.to_string(), token)))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::CREATED || status == reqwest::StatusCode::OK {
        let parsed: Value = serde_json::from_str(&text)
            .map_err(|_| "GitHub API 返回了无法解析的响应".to_owned())?;
        let number = parsed["number"]
            .as_u64()
            .ok_or_else(|| "GitHub API 响应缺少 Issue 编号".to_owned())?;
        let issue_url = parsed["html_url"]
            .as_str()
            .ok_or_else(|| "GitHub API 响应缺少 Issue 链接".to_owned())?;
        return Ok(json!({
            "submitted": true,
            "repo": REPO_SLUG,
            "issueNumber": number,
            "issueUrl": issue_url,
            "title": title,
            "labels": labels,
        }));
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(format!(
            "GitHub Token 无效或缺少 {REPO_SLUG} 仓库的 Issues: Read and write 权限（HTTP {}）",
            status.as_u16()
        ));
    }
    let detail = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
    Err(format!(
        "提交 GitHub Issue 失败（HTTP {}）：{}",
        status.as_u16(),
        sanitize_error(&detail, token)
    ))
}

fn sanitize_error(msg: &str, token: &str) -> String {
    if token.is_empty() {
        msg.to_owned()
    } else {
        msg.replace(token, "[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_and_feedback_builder_are_deterministic_and_bounded() {
        let daily = external_guide_payload("daily");
        assert_eq!(daily["cliCommand"], "aliasagent");
        assert!(daily["prompt"].as_str().unwrap().contains("dev-group delegate-wait"));
        assert!(daily["prompt"].as_str().unwrap().contains("feedback submit"));

        let dev = external_guide_payload("dev");
        assert_eq!(dev["cliCommand"], "aliasagent --profile dev");
        assert!(dev["prompt"].as_str().unwrap().contains("aliasagent --profile dev dev-group"));

        for profile in ["daily", "dev", "test"] {
            let cmd = cli_command_for(profile);
            let prompt = render_external_agent_prompt("1.0.0", profile);
            assert!(prompt.contains("禁止任何外部 Agent 关闭或重启运行中的 AliasAgent"));
            assert!(prompt.contains("桌面窗口或托盘"));
            assert!(prompt.contains("--allow-daily-shutdown"));
            assert!(prompt.contains(&format!("{cmd} call caller.list --empty")), "{profile}");
            assert!(prompt.contains("caller.ensure"), "{profile}");
            assert!(prompt.contains("ALIASAGENT_CALLER"), "{profile}");
            assert!(prompt.contains("--takeover"), "{profile}");
            assert!(prompt.contains(&format!("{cmd} dev-group open --caller-id <callerId>")), "{profile}");
            assert!(
                prompt.contains(&format!("{cmd} dev-group delegate-wait --group <groupId> --caller-id <callerId>")),
                "{profile}"
            );
            assert!(
                prompt.contains(&format!("{cmd} dev-group wait --group <groupId> --caller-id <callerId>")),
                "{profile}"
            );
            assert!(
                prompt.contains(&format!("{cmd} dev-group resume --group <groupId> --caller-id <callerId>")),
                "{profile}"
            );
        }

        let prepared = build_sanitized_feedback("测试标题", "复现步骤", "external-agent", true, "daily", "running").unwrap();
        assert_eq!(prepared["labels"], json!(["external-agent", "feedback"]));
        assert!(prepared["markdown"].as_str().unwrap().contains("AliasAgent Version"));
        assert!(prepared["prefilledUrl"].as_str().unwrap().starts_with("https://github.com/A-RAVEN/AliaseAgent/issues/new?"));
        assert_eq!(prepared["urlBodyTruncated"], false);

        // Long body truncates safely under MAX_PREFILLED_URL_LEN
        let long_body = "中".repeat(2500);
        let prepared_long = build_sanitized_feedback("长正文", &long_body, "bug", false, "daily", "offline").unwrap();
        assert!(prepared_long["prefilledUrl"].as_str().unwrap().len() <= MAX_PREFILLED_URL_LEN);
        assert_eq!(prepared_long["urlBodyTruncated"], true);

        // Reject invalid category / blank fields
        assert!(build_sanitized_feedback("", "x", "bug", false, "daily", "offline").is_err());
        assert!(build_sanitized_feedback("t", "   ", "bug", false, "daily", "offline").is_err());
        assert!(build_sanitized_feedback("t", "x", "invalid", false, "daily", "offline").is_err());
    }
}
