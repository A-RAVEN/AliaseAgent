## Why

2026-12-30 在唯一开发版开启 `parallelEnabled: true, reactionsEnabled: true` 的混合多 Agent 并发群（`141ecfb7-6cba-43e1-a21b-854aca9ac27a`）实测中，连续暴露出两个直接破坏“多成员并发协作”核心体验的根因缺陷：

1. **并发群空闲群主被旧请求在途成员死锁阻塞**：`rust/core-host/src/group_execution.rs` 的 `Request::blocks_owner()` 同时承担了“同请求 wave 结算检查（L497）”与“跨请求群主屏障传播（L579）”两种职责；在 `parallelEnabled: true` 下，只要前一条请求的群主已经完成路由（`Routing::Ready(Some(targets))`）且被选成员进入后台异步执行，跨请求屏障仍持续传播 `owner_barrier = true`，导致用户在成员后台干活期间发来新消息（未手写 `@群主`）时，完全空闲的群主被拦死直到旧请求在途成员整步跑完，使并发群实际上退化为串行阻塞。
2. **外部执行器（Codex / ACP）认领工单当轮缺乏 `listChanged` SSE 推送、现行 Codex CLI 忽视轮中 `listChanged`，且新建模板默认漏掉编码工具并缺少纯 CLI 新建入口**：
   - 群聊下外部执行器沙箱被锁为只读、统一经 `/mcp/codex` 桥授权写盘和命令；原 Part 1 已在桥端补齐 `capabilities.tools.listChanged = true`、非敏感 `mcp-session-id` 与 `GET /mcp/codex` SSE 推送，但在唯一开发版真实 Codex（`codex-cli 0.180.0-alpha.5.1`）验收中证实：桥端确实向活跃 SSE 订阅者发出了 `notifications/tools/list_changed`，但该版本 Codex CLI 自身不会在轮中重拉 `tools/list`，导致认领后同轮调用 `run_command` 仍抛出客户端侧 `TypeError: tools.mcp__aliasagent__run_command is not a function`。
   - 经用户批准采用**方案 A**：外部 MCP 桥的 `tools/list` 在轮初按成员当前模板勾选 + `toolsSubset` + 活跃 MCP 绑定静态宣告全部配置允许的应用工具（未勾选工具、模板已撤销工具、失效 MCP 绑定与非群主 `group_route` 依然绝不暴露），对尚未获得正式工单授权的写盘/命令类工具在描述前缀明确标注 `【需先通过 group_work(claim) 认领工单授权】`；实际执行权 100% 由服务端 `Binding::dispatch_once()` / `invoke()` 按实时 `offered()` 硬鉴权守住（未 `claim` 前或 `release`/`complete`/`withdraw` 后调用一律硬拒绝 `execution_permission_required`，`claim` 成功后同轮即可零重连直接执行），同时完整保留 `listChanged` SSE 通知以服务支持实时刷新的客户端。
   - 同时 `templates.rs::execution_target()` 对外部执行目标的 `recommendedTools` 仍沿用单聊旧假设排除了文件读写与命令工具，`TemplateToolLibrary.tsx` 说明文案也未准确描述群聊只读沙箱下的桥接工具使用方式；且纯 CLI `workspace.show` 此前仅支持按 `id` 打开已有模板，缺少直接打开「新建外部模板」表单的入口，无法以纯 CLI 驱动唯一开发版实窗验证新建模板页默认勾选与文案。

## What Changes

- **拆分同请求 wave 屏障与跨请求群主屏障（`group_execution.rs`）**：
  - 将 `group_execution.rs` 的两个职责解耦：保留原 `wave_pending(&self, active)` 仅供 L497 同请求 `new_wave()` 判定（确保同波次未结束前绝不提前切波次，`handoff_parallel_claim_keeps_inflight_targets_in_the_owner_barrier` 逐字不变）；新增 `blocks_later_owner(&self, active)` 专供 L579 向后续请求传播 `owner_barrier`。
  - 在 `parallelEnabled: true` 并发群中，`blocks_later_owner()` 仅当更早请求自身的群主路由尚未完成（`Routing::Waiting`，或未停止、非 `serial_failed`、非 `private_notice`、群主仍在册且可计预算/点名放行的 `Routing::Unplanned`）时保留 FIFO 群主顺序屏障；一旦旧请求进入 `Routing::Ready(...)`，其被选成员在后台异步执行期间**不再**对后续用户请求的空闲群主施加 `owner_barrier`。
  - 用户发来新消息且群主空闲（`!busy.contains(owner)`）时，无需手写 `@群主` 即可立即由群主并发响应、答疑或派发给其他空闲成员；若新路由选中仍在忙的同一成员，既有 `busy.contains(member)` 非重入护栏与排队唤醒逻辑保持生效；串行群（`parallelEnabled: false`）语义逐字不变。
- **补齐 `/mcp/codex` SSE 实时推送与 `notifications/tools/list_changed`（`resources.rs`、`native/resources.rs`、`external/bridge.rs`）**：
  - `bridge.rs` 的 `initialize` 声明 `capabilities.tools.listChanged: true` 并返回独立随机非敏感 `mcp-session-id` 响应头（绝不复用 Bearer 令牌，同时继续兼容不带该头的 `GET`/`POST` 请求）；`resources.rs::parse_head` 按 `ResourceRoute::Mcp`（含 `POST` 与 `GET`）放行 `mcp-session-id`。
  - 升级宿主/工作进程管道的 `ResourceMode::Sse` 通路：扩充 `CONTROL_QUEUE` 以同时覆盖 `ACTIVE + SSE_STREAMS`；在 `exchange()` 中申请 `resources.sse` 许可（满额仅回 `503`，绝不在 `dispatch()` 抛错崩核）后再释放常规 `ACTIVE` 槽；为 SSE 专用流实现无 15 秒 `IO_TIMEOUT` 误杀的 `Download::next_sse()` 与 `HEARTBEAT`（15s）并存，客户端断连或 `Guard::drop` 关闭通道时立刻回收任务与资源。
  - 在 `Binding::dispatch_once()` 执行工具及 `recovery.observe` 前后统一比对当前 `offered()` 的有序工具名集合（覆盖 `group_work` `claim`/`release`/`complete`/`withdraw`、自动认领、`closing` 等所有权限变化路径），一旦集合变化即刷新 `offered_turn` 并向活跃 SSE 订阅者立即推送 `notifications/tools/list_changed`（订阅者若发生 `Lagged` 则合并补发 1 帧而不报错断流）。
- **方案 A：外部 MCP 桥 `tools/list` 静态宣告 + 服务端硬鉴权（`work/surface.rs`、`external/bridge.rs`）**：
  - 将 `Binding::offered()` 保留为严格的**服务端执行鉴权口径**（仅含当前实时有权执行的工具），新增 `Binding::advertised()` 供 `dispatch("tools/list")` 使用：从 `offered()` 出发，在群成员非 `closing`、非 `dispatch` 挂起/终止且非 `outcome_unknown` 状态下，将 `catalog` 中其余**仍经成员实时模板、`toolsSubset` 与实时 MCP 绑定允许**的非控制类工具追加进 `tools/list`，并在描述前标注 `【需先通过 group_work(claim) 认领工单授权】`（去重原有 `【需当前任务授权】` 前缀）。
  - 未勾选工具、动态撤销的模板工具、失效 MCP 绑定与非当前角色控制工具（如非群主 `group_route`）依然 100% 不出现在 `tools/list` 中；`tools/call` 仍在 `dispatch_once()` / `invoke()` 按实时 `offered()` 硬拦截（未 `claim` 前与 `release`/`complete`/`withdraw` 后均返回 `execution_permission_required`，外部替换执行句柄返回 `执行授权已变更`）；`group_work(claim)` 成功后即时刷新 `offered_turn` 并保留 SSE `notifications/tools/list_changed` 推送，任何外部客户端（即使不消费轮中 `listChanged`）均可在同一轮 / 同 `stepId` 内零重连直接执行新解锁工具。
- **对齐外部模板新建推荐工具、说明与纯 CLI 新建入口（`templates.rs`、`template_fields.json`、`TemplateToolLibrary.tsx`、`workspace.rs`、`workspaceEditor.ts`、`TemplatesPage.tsx`、`methods.json`）**：
  - 更新 `templates.rs::execution_target()` 中外部执行目标（`codex`/`localCodex`/`antigravity`/`localAntigravity`）的 `recommendedTools`，不再默认剥离群聊只读沙箱下编码必需的读写与命令工具（`read_file`、`write_file`、`edit_file`、`list_dir`、`glob_file`、`grep_file`、`run_command`、`job_*`），并同步更新 `template_fields.json` 与 `web/src/components/TemplateToolLibrary.tsx` 说明文案，使用户新建外部模板加入开发群即可直接工作，仍可按需自由取消勾选。
  - 扩展桌面管理纯 CLI `workspace.show` / `workspace.inspect` 的 `templateEditor` 目标支持 `action: "create"`（无 `id`、`workspace.show` 可选 `provider` 与 `focus`，校验 `provider` 为已配置 provider 或 `@local/codex` / `@local/antigravity`，严禁对移动端暴露、绝不覆盖未保存脏草稿），使纯 CLI 可直接打开并核对新建外部模板表单及工具区（如 `focus: "toolSearch"` 自动展开并聚焦）。

### 用户可见结果与操作变化

- **用户要完成的事**：在并发群内成员后台执行长任务期间，随时继续向群主发问、补充要求或并行派发另一项任务；以及新建 Codex / Antigravity 外部模板加入开发群后开箱具备读写/命令工具，且外部成员在群里认领工单后同一轮即可直接写盘和执行命令（无需重连或空转下一轮）。
- **默认看到的结果**：
  - 发新消息时无需再刻意手写 `@群主`，空闲群主立即接话并可并行派给其他空闲成员，旧在途成员继续后台运行不被打断。
  - 新建外部模板默认带齐常用读写/命令工具，界面说明准确解释群聊只读沙箱与桥接工具关系；外部成员（包括不消费轮中 `listChanged` 的当前 Codex CLI 版本）在单轮内调用 `group_work(claim)` 后即可直接执行 `write_file`/`edit_file`/`run_command`，未认领前或释放后调用仍被服务端严格拦截。
- **省掉的操作**：省去在并发群里每次手动 `@群主` 破障、省去新建外部编码模板时手动勾选 10 个基础编码工具，并彻底消除外部成员认领工单后被迫空转一轮重连才能写盘/跑命令的等待。
- **真实依赖与验收入口**：
  - 并发群空闲群主异步响应：在唯一开发版（`%USERPROFILE%\.aliasagent-dev`，复用已配置真实网关 `deepseek/deepseek-flash` 与纯 CLI `aliasagent`）验证 `parallelEnabled: true` 群内成员运行中发普通消息无 `@群主` 立即拉起空闲群主，核对原群真实上下文与非交互实窗截图。
  - 外部模板默认工具与真实 Codex 同轮解锁：在唯一开发版通过纯 CLI `template.list` 与 `workspace.show { target: "templateEditor", action: "create", provider: "@local/codex", focus: "toolSearch" }` 核对新建外部模板页非交互实窗截图；复用已登录 Codex（`codex.auth.status = signedIn`，不发起任何登录弹窗；失效则标为受阻待验）实测空闲 Codex 成员在同一 `stepId` / 同一轮内完成 `group_work(claim)` 后直接执行 `run_command` 成功返回真实结果，并核对协议单测与原群真实上下文。

## Capabilities

### New Capabilities

（无新增顶层能力；均属既有能力的规格修订与强化。）

### Modified Capabilities

- `agent-group-chat`: 修订「群主与发言路由」Wave 屏障适用边界（明确其作用于同请求波次），并新增并发群（`parallelEnabled: true`）中旧请求已路由在途成员不再经 `owner_barrier` 阻塞后续新请求空闲群主的要求，同时守住同请求 wave、未完成路由 FIFO、单成员非重入与串行群语义不变。
- `external-harness-agent`: 修订「作为 MCP server 的通用工具桥」采用方案 A（`tools/list` 按成员实时模板 + `toolsSubset` + 活跃 MCP 绑定静态宣告配置允许的应用工具并对待认领工具标注前缀，服务端 `tools/call` 严格按实时 `offered()` 硬鉴权）；保留并补齐 `/mcp/codex` `capabilities.tools.listChanged = true`、非敏感 `mcp-session-id` 与 `GET /mcp/codex` SSE 推送；调整外部模板推荐工具集使新建外部编码模板在群聊只读沙箱下开箱可用。
- `rust-core-transport`: 修订「Rust 候选保留生成图和工具桥授权」的外部 MCP 事件流条款，覆盖 `GET /mcp/codex` SSE 服务端事件转发、无 15 秒空闲读超时误杀、独立 `SSE_STREAMS` 槽位与扩充后的控制队列上限。
- `agent-management-cli`: 修订「通过 CLI 定位编辑器与核对草稿状态」，为桌面管理端 `workspace.show` / `workspace.inspect` 的 `templateEditor` 增加 `action = "create"`（可选 `provider` 与 `focus`）纯 CLI 入口，且保持草稿保护与移动端禁用约束不变。

## Impact

- **核心调度（Rust）**：`rust/core-host/src/group_execution.rs`、`rust/core-host/src/group_execution_tests.rs`。
- **MCP 桥、方案 A 静态工具宣告与 SSE 管道（Rust）**：`rust/core-host/src/resources.rs`、`rust/core-host/src/native/resources.rs`、`rust/core-host/src/native/chat/work/surface.rs`、`rust/core-host/src/native/chat/external/bridge.rs`、`rust/core-host/src/native/chat/external/bridge/sse_tests.rs`、`rust/core-host/src/native/chat/external/acp_tests.rs`。
- **模板推荐工具、说明与纯 CLI 新建入口（Rust + Web）**：`rust/core-host/src/native/store/templates.rs`、`rust/core-host/src/native/store/template_fields.json`、`rust/core-host/src/native/store/tests.rs`、`rust/core-host/src/native/workspace.rs`、`rust/core-host/src/bin/aliasagent/methods.json`、`web/src/workspaceEditor.ts`、`web/src/components/TemplateToolLibrary.tsx`、`web/src/components/TemplatesPage.tsx`、`web/src/components/TemplatesPage.test.tsx`。
- **明确不改动的保护边界**：不动 `rust/core-host/src/compaction_plan.rs`、`sidecar/`、`shell/`、`android/`；不引入或恢复 `aliasagent mcp-server`；不改变 KV Cache 静态前缀、同请求定向 Wave 屏障与单成员串行写锁规则。
