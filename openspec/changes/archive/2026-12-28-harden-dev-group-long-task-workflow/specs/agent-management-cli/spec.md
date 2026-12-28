## MODIFIED Requirements

### Requirement: CLI provides client-composed `dev-group` workflows and optional local stdio `mcp-server` mode
`aliasagent` SHALL provide client-composed `dev-group` subcommands (`open`, `list`, `delegate-wait`, `wait`, `status`, `summary`) combining capability-checked `group.create` (with `clientRequestId`), `group.participant.grant` (`read`/`send`/`delegate`), read-only workspace-filtered group listing (`list`, mapping `id` to `groupId`, counting active non-removed members, returning `{groups, totalMatched}` sorted by `updatedAt` descending within `limit`), external-author delegation/waiting (`delegate-wait`, supporting `--text`, `--text -` stdin, or `--text-file <path>`, defaulting to the existing `task wait` 60-second timeout), read-only delegation resumption (`wait` by `group` and either `clientRequestId` or server `requestId`, backfilling canonical `clientRequestId` and `requestId` from `participant receipt`, rejecting non-delegation `published` receipts, and never re-delegating), read-only progress and restart-block diagnostics (`status`), and work/reply summary retrieval (`summary`), and SHALL provide an optional local stdio `mcp-server` mode (`initialize`, `tools/list`, `tools/call`) exposing the canonical 12-tool catalog (`aliasagent_dev_group_{open,list,delegate_wait,wait,status,summary}` + `aliasagent_participant_{whoami,read,post,delegate,receipt,events}`), or strictly the 6 `aliasagent_participant_*` tools when `--participant-only` is passed. Internal event polling inside `dev-group delegate-wait`, `dev-group wait`, and all `mcp-server` tools (including `aliasagent_participant_events`) SHALL NOT repeatedly emit per-poll waiting notices to stderr (emitting at most one waiting notice on CLI wait and none in MCP stdio mode, while direct `aliasagent participant events` preserves its single interactive notice). `dev-group open` SHALL accept an optional third colon-separated role preset segment (`<name>:<template>[:<rolePreset>]`) on `--owner` and `--member`, and `aliasagent_dev_group_open` SHALL accept an optional `rolePreset` string on `owner` and each `members` entry. When any member specifies a role preset, the CLI SHALL fetch `template.list` before `group.create`, reject unknown presets or missing templates without creating a group, intersect `preset.tools` with the target template's effective `tools` (narrowing only, never expanding permissions), embed `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, and return structured `appliedPresets` (including `omittedTools`) in the response JSON; when no role preset is specified, `dev-group open` SHALL preserve existing behavior without extra `template.list` calls.

#### Scenario: External coding agent opens a dev group and delegates with real external author identity
- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON without repeating per-poll waiting notices to stderr

#### Scenario: Local stdio `mcp-server --participant-only` hides administrative tools
- **WHEN** an MCP client initializes `aliasagent mcp-server --participant-only` and calls `tools/list`
- **THEN** strictly the 6 restricted participant tools (`aliasagent_participant_{whoami,read,post,delegate,receipt,events}`) are listed and all 6 `aliasagent_dev_group_*` tools (including `aliasagent_dev_group_status`) are absent and rejected with `-32601`

#### Scenario: `dev-group open` applies role presets atomically and narrows tools to template bounds
- **WHEN** an external agent runs `aliasagent dev-group open` (or calls MCP `aliasagent_dev_group_open`) specifying `dev-owner`, `dev-coder`, and `dev-reviewer` presets for members based on existing templates
- **THEN** the CLI resolves each preset from `template.list`, intersects `preset.tools` with each template's `tools`, submits `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, persists the reviewer without `write_file` or `edit_file`, and returns `appliedPresets` listing `toolsSubset` and any `omittedTools`

#### Scenario: Unknown role preset is rejected before creating a group
- **WHEN** a caller passes an unrecognized role preset name to `aliasagent dev-group open` or `aliasagent_dev_group_open`
- **THEN** the CLI fails with an input error listing available presets before calling `group.create`, creating no group and leaving existing sessions untouched

#### Scenario: External agent lists workspace dev groups and resumes waiting read-only
- **WHEN** an external agent runs `aliasagent dev-group list --workspace <dir>` and later runs `aliasagent dev-group wait --group <id> --request-id <clientRequestId-or-requestId>` after a timeout
- **THEN** `dev-group list` returns `{groups, totalMatched}` containing only matching groups with active `memberCount` sorted by `updatedAt` descending within `limit`, and `dev-group wait` resolves the receipt by either `clientRequestId` or server `requestId`, backfills both canonical IDs from `participant receipt`, ignores unrelated historical `result` events, returns complete `delivery` and `messages` without triggering a duplicate delegation, and emits at most one waiting notice on CLI stderr (zero in MCP stdio mode)

## ADDED Requirements

### Requirement: `dev-group delegate-wait` 支持从文件或标准输入读取委托正文

管理 CLI 的 `dev-group delegate-wait` SHALL 支持通过 `--text-file <路径>` 读取 UTF-8 文件正文或通过 `--text -` 从标准输入读取正文（先剥离可选 UTF-8 BOM 再校验非空），与内联 `--text <内容>` 严格互斥，拒绝空正文、仅 BOM/空白、缺失/非 UTF-8 文件或重复指定并返回输入错误（退出码 `2`），同时保持既有内联 `--text` 用法完全兼容。

#### Scenario: 从含多行与双引号的 UTF-8 文件派发委托

- **WHEN** 外部编程 Agent 在 Windows 终端运行 `aliasagent dev-group delegate-wait --group <G> --text-file <含多行与英文引号的 UTF-8 文件>`
- **THEN** CLI SHALL 原样读取文件内容（剥离可选 UTF-8 BOM）作为委托正文提交，不发生命令行参数拆分或引号丢失

#### Scenario: 互斥参数、空正文或缺失文件被拒绝

- **WHEN** 同时传入 `--text` 与 `--text-file`，或文件不存在、非 UTF-8 或剥离 BOM 后仅为空白
- **THEN** CLI SHALL 在连接核心前以输入错误（退出码 `2`）中止并给出明确中文提示

### Requirement: `dev-group wait` 与 MCP 工具同时兼容 `clientRequestId` 与服务端 `requestId`

管理 CLI 的 `dev-group wait --request-id <ID>` 以及本机 MCP 的 `aliasagent_dev_group_wait`、`aliasagent_participant_receipt` SHALL 同时兼容调用方传入客户端幂等键 `clientRequestId` 或服务端生成的 `requestId`（两者至少提供其一；同时提供两者时须透传校验一致性），按当前参与身份查回对应委托回执、回填规范的 `clientRequestId` 与 `requestId` 并持续等待至终态或超时，不得因传入超时回执中的服务端 `requestId` 而误报回执不存在。

#### Scenario: 使用超时返回的服务端 `requestId` 续等委托成功

- **WHEN** `dev-group delegate-wait` 因短超时返回退出码 `5` 与 JSON（含 `clientRequestId` 与 `requestId`），调用方随后以其中的服务端 `requestId` 调用 `dev-group wait --group <G> --request-id <requestId>`（或 MCP `aliasagent_dev_group_wait`）
- **THEN** CLI/MCP SHALL 命中该委托回执并等待至完成（退出码 `0`），输出中同时包含规范的 `clientRequestId` 与 `requestId`

### Requirement: 提供只读 `dev-group status` 与 MCP `aliasagent_dev_group_status`

管理 CLI SHALL 提供纯只读子命令 `dev-group status --group <G> [--request-id <K>] [--send-id <S>]`，并在本机 stdio `mcp-server` 完整模式中暴露对应只读工具 `aliasagent_dev_group_status`（参数 `groupId`、`requestId?`、`clientSendId?`；总工具数 12，`--participant-only` 保持 6 个受限工具不变）。该能力 SHALL 复用既有只读群链、工单、委托与分页任务接口，返回群链当前运行态、活跃工单与工具统计，以及在同一执行记录行内精确识别核心重启后仍处于阻塞态（`decision=="started" && live==false && endReason=="core_restarted"` 或 `decision=="unknown"`）工单的结构化诊断（含 `restartBlocked` 及标准 `group.work.resolve` 核销参数模板 `{"groupId", "id", "requestId"}`），且 MUST NOT 修改任何工单状态或放宽重启安全边界。

#### Scenario: 查询含重启残留工单的群返回精准阻塞诊断

- **WHEN** 某开发群存在因核心重启留存 `decision=="started" && live==false && endReason=="core_restarted"` 的工单，外部调用方运行 `aliasagent dev-group status --group <G>`
- **THEN** CLI SHALL 返回退出码 `0` 与结构化 JSON，清晰列出当前链状态、工单列表、标注 `restartBlocked=true` 并给出使用 `groupId`/`id`/`requestId` 的 `group.work.resolve` 核销模板，且不改动数据库中的工单记录；若历史重启已核销而当前存在新的 `live==true` 执行，SHALL NOT 误报 `restartBlocked=true`
