## RENAMED Requirements

- FROM: `### Requirement: CLI provides client-composed `dev-group` workflows and optional local stdio `mcp-server` mode`
  TO: `### Requirement: CLI provides client-composed `dev-group` workflows`
- FROM: `### Requirement: `dev-group wait` 与 MCP 工具同时兼容 `clientRequestId` 与服务端 `requestId``
  TO: `### Requirement: `dev-group wait` 与 `participant receipt` 同时兼容 `clientRequestId` 与服务端 `requestId``
- FROM: `### Requirement: 提供只读 `dev-group status` 与 MCP `aliasagent_dev_group_status``
  TO: `### Requirement: 提供只读 `dev-group status``
- FROM: `### Requirement: `dev-group` 与完整模式 MCP 支持显式 `--auto-start-background` 后台拉起`
  TO: `### Requirement: `dev-group` 支持显式 `--auto-start-background` 后台拉起`

## MODIFIED Requirements

### Requirement: CLI provides client-composed `dev-group` workflows
`aliasagent` SHALL provide client-composed `dev-group` subcommands (`open`, `list`, `delegate-wait`, `wait`, `status`, `summary`) combining capability-checked `group.create` (with `clientRequestId`), `group.participant.grant` (`read`/`send`/`delegate`), read-only workspace-filtered group listing (`list`, mapping `id` to `groupId`, counting active non-removed members, returning `{groups, totalMatched}` sorted by `updatedAt` descending within `limit`), external-author delegation/waiting (`delegate-wait`, supporting `--text`, `--text -` stdin, or `--text-file <path>`, defaulting to the existing `task wait` 60-second timeout), read-only delegation resumption (`wait` by `group` and either `clientRequestId` or server `requestId`, backfilling canonical `clientRequestId` and `requestId` from `participant receipt`, rejecting non-delegation `published` receipts, and never re-delegating), read-only progress and restart-block diagnostics (`status`), and work/reply summary retrieval (`summary`). `aliasagent` MUST NOT expose a local stdio `mcp-server` subcommand; external coding agents SHALL interact through the pure CLI `dev-group` and `participant` subcommands. Internal event polling inside `dev-group delegate-wait` and `dev-group wait` SHALL NOT repeatedly emit per-poll waiting notices to stderr (emitting at most one waiting notice on CLI wait, while direct `aliasagent participant events` preserves its single interactive notice). `dev-group open` SHALL accept an optional third colon-separated role preset segment (`<name>:<template>[:<rolePreset>]`) on `--owner` and `--member`. When any member specifies a role preset, the CLI SHALL fetch `template.list` before `group.create`, reject unknown presets or missing templates without creating a group, intersect `preset.tools` with the target template's effective `tools` (narrowing only, never expanding permissions), embed `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, and return structured `appliedPresets` (including `omittedTools`) in the response JSON; when no role preset is specified, `dev-group open` SHALL preserve existing behavior without extra `template.list` calls.

#### Scenario: External coding agent opens a dev group and delegates with real external author identity
- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON without repeating per-poll waiting notices to stderr

#### Scenario: Removed `mcp-server` subcommand is absent from CLI help and rejected as invalid input
- **WHEN** a caller inspects `aliasagent --help` or invokes `aliasagent mcp-server`
- **THEN** `aliasagent --help` does not list `mcp-server`, and invoking `aliasagent mcp-server` exits with input error code `2` without starting any server or touching core state

#### Scenario: `dev-group open` applies role presets atomically and narrows tools to template bounds
- **WHEN** an external agent runs `aliasagent dev-group open` specifying `dev-owner`, `dev-coder`, and `dev-reviewer` presets for members based on existing templates
- **THEN** the CLI resolves each preset from `template.list`, intersects `preset.tools` with each template's `tools`, submits `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, persists the reviewer without `write_file` or `edit_file`, and returns `appliedPresets` listing `toolsSubset` and any `omittedTools`

#### Scenario: Unknown role preset is rejected before creating a group
- **WHEN** a caller passes an unrecognized role preset name to `aliasagent dev-group open`
- **THEN** the CLI fails with an input error listing available presets before calling `group.create`, creating no group and leaving existing sessions untouched

#### Scenario: External agent lists workspace dev groups and resumes waiting read-only
- **WHEN** an external agent runs `aliasagent dev-group list --workspace <dir>` and later runs `aliasagent dev-group wait --group <id> --request-id <clientRequestId-or-requestId>` after a timeout
- **THEN** `dev-group list` returns `{groups, totalMatched}` containing only matching groups with active `memberCount` sorted by `updatedAt` descending within `limit`, and `dev-group wait` resolves the receipt by either `clientRequestId` or server `requestId`, backfills both canonical IDs from `participant receipt`, ignores unrelated historical `result` events, returns complete `delivery` and `messages` without triggering a duplicate delegation, and emits at most one waiting notice on CLI stderr

### Requirement: `dev-group wait` 与 `participant receipt` 同时兼容 `clientRequestId` 与服务端 `requestId`

管理 CLI 的 `dev-group wait --request-id <ID>` 与 `participant receipt` SHALL 同时兼容调用方传入客户端幂等键 `clientRequestId` 或服务端生成的 `requestId`（两者至少提供其一；同时提供两者时须透传校验一致性），按当前参与身份查回对应委托回执、回填规范的 `clientRequestId` 与 `requestId` 并持续等待至终态或超时，不得因传入超时回执中的服务端 `requestId` 而误报回执不存在。

#### Scenario: 使用超时返回的服务端 `requestId` 续等委托成功

- **WHEN** `dev-group delegate-wait` 因短超时返回退出码 `5` 与 JSON（含 `clientRequestId` 与 `requestId`），调用方随后以其中的服务端 `requestId` 调用 `dev-group wait --group <G> --request-id <requestId>`
- **THEN** CLI SHALL 命中该委托回执并等待至完成（退出码 `0`），输出中同时包含规范的 `clientRequestId` 与 `requestId`

### Requirement: 提供只读 `dev-group status`

管理 CLI SHALL 提供纯只读子命令 `dev-group status --group <G> [--request-id <K>] [--send-id <S>]`。该能力 SHALL 复用既有只读群链、工单、委托与分页任务接口，返回群链当前运行态、活跃工单与工具统计，以及在同一执行记录行内精确识别核心重启后仍处于阻塞态（`decision=="started" && live==false && endReason=="core_restarted"` 或 `decision=="unknown"`）工单的结构化诊断（含 `restartBlocked` 及标准 `group.work.resolve` 核销参数模板 `{"groupId", "id", "requestId"}`），且 MUST NOT 修改任何工单状态或放宽重启安全边界。

#### Scenario: 查询含重启残留工单的群返回精准阻塞诊断

- **WHEN** 某开发群存在因核心重启留存 `decision=="started" && live==false && endReason=="core_restarted"` 的工单，外部调用方运行 `aliasagent dev-group status --group <G>`
- **THEN** CLI SHALL 返回退出码 `0` 与结构化 JSON，清晰列出当前链状态、工单列表、标注 `restartBlocked=true` 并给出使用 `groupId`/`id`/`requestId` 的 `group.work.resolve` 核销模板，且不改动数据库中的工单记录；若历史重启已核销而当前存在新的 `live==true` 执行，SHALL NOT 误报 `restartBlocked=true`

### Requirement: `dev-group` 支持显式 `--auto-start-background` 后台拉起

管理 CLI 的 `dev-group` 子命令（`open` / `list` / `delegate-wait` / `wait` / `status` / `summary`）SHALL 支持显式可选标志 `--auto-start-background`（默认关闭）：

1. **默认静默不变**：未显式指定 `--auto-start-background` 时，CLI MUST NOT 启动任何桌面壳或核心进程。
2. **仅在端点不可达时同源后台拉起**：显式开启后，仅当首次连接目标端点不可达时，CLI SHALL 按当前 `profile`（仅允许 `daily` 与 `dev`，`test` 返回输入错误退出码 `2`）定位严格同源的 `AliasAgent.Desktop.exe`（发布布局为同目录且存在 `release-manifest.json`，开发布局为同仓 `shell/dist/AliasAgent.Desktop.exe`），以独立分离进程启动 `--profile <profile> --background`（若 CLI 显式指定 `--port`/`--config` 则透传），等待 `core.ping` 就绪并通过 `profile`/数据根/协议身份核验后继续原操作；CLI 结束后后台桌面壳继续常驻托盘。
3. **冲突即止不误拉**：若目标端口已有进程响应但身份或数据根不匹配，CLI MUST 立即返回连接/身份错误（退出码 `3`），MUST NOT 拉起第二个实例或终止已有进程。

#### Scenario: 未运行开发版时通过 `--auto-start-background` 静默后台拉起并完成建群

- **WHEN** 开发版端口 `16706` 未监听，外部编程 Agent 运行 `aliasagent --profile dev dev-group open --auto-start-background ...`
- **THEN** CLI 定位同仓 `shell/dist/AliasAgent.Desktop.exe` 并以 `--profile dev --background` 分离拉起，等待 `core.ping` 核验通过后完成建群与授权返回合法 JSON，且屏幕不弹出可见主窗口、CLI 退出后开发版继续在托盘常驻

#### Scenario: 未传 `--auto-start-background` 或端口身份冲突时不拉起进程

- **WHEN** 目标端口未监听且未传 `--auto-start-background`，或目标端口已被不匹配的实例占用且传了 `--auto-start-background`
- **THEN** CLI 均直接返回连接/身份错误（退出码 `3`），不启动任何新进程也不干扰既有进程

#### Scenario: `--profile test` 拒绝后台拉起

- **WHEN** 调用方对 `--profile test` 传入 `--auto-start-background`
- **THEN** CLI 以输入错误（退出码 `2`）拒绝，不启动任何新进程
