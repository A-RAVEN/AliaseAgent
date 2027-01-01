# Design: `add-github-device-flow-auth`

## 1. 安全与凭据边界

1. **零明文落盘、零回显**：
   - Device Flow 返回的 `access_token`、`gh auth token` 的 stdout 输出与手动粘贴的 PAT 统一仅经 `write_token(&core.profile, &token)` 写入 Windows 系统凭据管理器（`AliasAgent/{profile}/feedback/github_pat`），绝不写入 `config.json`、SQLite、stderr 或任何 RPC 响应/错误文本。
   - 非敏感元数据（`authSource`: `"device_flow" | "gh_cli" | "pat"`，可选 `viewerLogin`）保存在同凭据条目的轻量独立目标或内存/本地非敏感状态文件（本设计优先用独立通用凭据条目 `AliasAgent/{profile}/feedback/github_meta` 或与 `delete_token` 同步清理，避免污染 `config.json`）。
2. **仅限本机桌面/CLI**：
   - `rpc.rs` 中全部 `feedback.github.*` 方法与既有 `feedback.*` 一样挂在 `if device.is_none()` 下；远程移动端与 `?chat=participant` 均被核心直接拒绝（单测覆盖 `check_mobile`）。
3. **无人工登录弹窗阻塞原则**：
   - `feedback.github.importGh` 仅检测并读取本机已经完成登录的 `gh` 凭据（`gh auth token` 带 5s 超时与 `GH_PROMPT_DISABLED=1`），**绝不**拉起 `gh auth login` 或浏览器弹窗。
   - Device Flow 仅在用户主动点击「浏览器短码授权」或运行 `aliasagent feedback auth login` 时发起；自动化回归测试一律通过 `ALIASAGENT_FEEDBACK_GITHUB_OAUTH_BASE` 指向本机环回 mock HTTP 服务验证完整状态机，不触网也不请求真人登录。

## 2. 核心 Device Flow 状态机（`rust/core-host/src/native/feedback.rs`）

内存中维护有界 `OnceLock<Mutex<HashMap<String, DeviceFlowState>>>`（上限 8 条，超限自动清理过期项）：

```rust
struct DeviceFlowState {
    profile: String,
    client_id: String,
    oauth_base: String,
    device_code: String, // 仅留核心内存，永不返回给客户端
    interval_secs: u64,
    expires_at_ms: i64,
    cancelled: bool,
}
```

- **`feedback.github.device.start`**：
  - 参数：`{ clientId?: string, scope?: string }`。`clientId` 优先取参数，缺省回退 `ALIASAGENT_GITHUB_CLIENT_ID`；若均为空返回 `-32602` 明确中文提示（说明需提供 GitHub OAuth/App 公开 Client ID 或改用本机 `gh` / PAT）。
  - 请求：`POST {oauth_base}/login/device/code`（`Accept: application/json`，form body `client_id=...&scope=public_repo` 或指定 `scope`，10s 超时）。
  - 返回：`{ flowId, userCode, verificationUri, expiresIn, interval }`。
- **`feedback.github.device.poll`**：
  - 参数：`{ flowId: string }`。
  - 若已取消返回 `{ status: "cancelled" }`；若已过期清理并返回 `{ status: "expired" }`。
  - 请求：`POST {oauth_base}/login/oauth/access_token`（`Accept: application/json`，`client_id`, `device_code`, `grant_type=urn:ietf:params:oauth:grant-type:device_code`）。
  - 响应映射：
    - `access_token` 非空：校验 token 格式 → `write_token` + 记录 `authSource = "device_flow"` → 移除 flow → 返回 `{ status: "authorized", configured: true, authSource: "device_flow", repo }`；
    - `error == "authorization_pending"` → `{ status: "pending", interval }`；
    - `error == "slow_down"` → 更新 `interval_secs += 5`，返回 `{ status: "slow_down", interval }`；
    - `error == "expired_token"` → 清理并返回 `{ status: "expired" }`；
    - `error == "access_denied"` → 清理并返回 `{ status: "denied" }`；
    - 其他错误 → 清理并返回脱敏中文错误（不回显 `device_code` 或任何凭据）。
- **`feedback.github.device.cancel`**：
  - 参数：`{ flowId: string }` → 标记/移除 flow，幂等返回 `{ cancelled: true }`。
- **`feedback.github.importGh`**：
  - 探测顺序：先定位 `gh`（支持 `ALIASAGENT_GH_EXE` 测试覆盖，避免测试误触宿主真实 `gh`），以 `GH_PROMPT_DISABLED=1` 执行 `gh auth token`（超时 5 秒）；
  - 成功且非空：校验合法 ASCII token → `write_token` + 记录 `authSource = "gh_cli"` → 返回 `{ imported: true, configured: true, authSource: "gh_cli", repo }`；
  - 未安装或未登录：返回明确中文输入/前置错误，绝不尝试自动登录。

## 3. CLI 与桌面 UI 设计

- **CLI（`feedback_cli.rs`）**：
  - `aliasagent [环境选项] feedback auth status`：调用 `feedback.token.status` 输出 JSON。
  - `aliasagent [环境选项] feedback auth import-gh`：调用 `feedback.github.importGh` 输出 JSON。
  - `aliasagent [环境选项] feedback auth logout`：调用 `feedback.token.clear` 输出 JSON。
  - `aliasagent [环境选项] feedback auth login [--client-id <ID>] [--timeout-sec <N>]`：调用 `feedback.github.device.start`，向 stderr 打印 `userCode` 与 `verificationUri`，按 `interval` 轮询 `feedback.github.device.poll` 直至终态（`authorized` 返回 0 并向 stdout 输出脱敏 JSON；`denied`/`expired`/`cancelled`/超时返回非 0 退出码）。
- **桌面 UI（`FeedbackPanel.tsx`）**：
  - 顶部保留「连接 GitHub」状态栏：未连接时优先提供「复用本机 `gh` 登录」（仅 `ghCliAvailable` 为真时显示）与「浏览器短码授权」，原有 PAT 输入收敛在可折叠「手动粘贴 PAT（高级）」区域；
  - 短码授权进行中展示大号 `userCode` + 一键复制按钮 + `verificationUri` 外链 + 定时轮询 `feedback.github.device.poll`（遵循 `interval` 并在 `slow_down` 时自动降频，面板关闭时自动调用 `feedback.github.device.cancel` 清理）；
  - 全程遵循 `tokens.test.ts` 语义样式约束，零硬编码色值。
