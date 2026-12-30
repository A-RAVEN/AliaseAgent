## MODIFIED Requirements

### Requirement: 作为 MCP server 的通用工具桥

无头核心 SHALL 在既有 loopback HTTP 监听器上提供 Streamable HTTP MCP server（独立路径、每令牌一方）。桥是**通用工具面**（2026-12-05 用户裁定：外部成员与内置成员遵守相同的工具权限），工具分三类：① `group_react`（群成员反应轮交卷，`input_schema` 与内置逐字一致：`{pass: boolean, message: string, attachment_ids?: string[]}`，前两项必填）；② `group_route`（仅群主成员挂，群主合并轮交卷，多人群须给接话名单，单人群可省略成员列表，明确非空正文可省 pass，续做可用 continueWork，图片或视频附件可选 `{pass, message, members, attachment_ids?}` 与内置逐字一致）；③ **模板和覆盖允许的应用工具**（与内置同一 `ToolCatalog` 目录、同一份勾选语义，含 browser 四件套 / 文件 / 命令 / `spawn_subagent`）。MCP server MUST NOT 依赖 旧界面框架、MUST NOT 新开第二个对外端口（复用核心 HTTP 监听器）。

已启用的 `read_video_frames` SHALL 按绑定身份与群权限校验，支持多图的模型依次接收时间和图片块，不能接收时走声明的文字路径或报告限制。历史不得记录原始媒体编码。已启用的 `read_image` SHALL 支持工作区路径和公开附件引用。支持视觉输入的 Codex 模型显式调用后从 MCP 工具结果接收图片块。AliasAgent SHALL 仅记录此次读取的文本摘要，包括 App Server 将其结果封装为文本的情况。

每个外部进程（群成员与单聊会话）SHALL 被注入该 MCP server 的配置（`mcp_servers` 的 Streamable HTTP 端点）。调用者身份 SHALL 由**令牌**决定（令牌在 URL 路径里、只在内存中映射到 `(groupId, memberId)` 或单聊 `sessionId`），MUST NOT 由工具参数里的 id 决定。未知或失效令牌 SHALL 得到 MCP 错误，MUST NOT 改动任何状态、MUST NOT 写任何行；令牌 MUST NOT 出现在日志、错误文本、消息行或 RPC 返回里。单聊会话 SHALL 注入桥但**只挂第 ③ 类应用工具**（交卷工具没有单聊语义，MUST NOT 挂）。

第 ③ 类工具的 `tools/list` SHALL 按该成员（或单聊会话）实时模板的 `tools` 勾选、成员覆盖层的 `toolsSubset` 与实时活跃 MCP 绑定静态宣告配置允许的应用工具（含宿主按现有契约无条件注入到 `live.names` 的 `load_skill`；未勾选工具、模板已撤销工具、失效 MCP 绑定与非当前角色控制工具如非群主 `group_route` MUST NOT 出现在 `tools/list`）；仅在群成员非收尾（`closing`）、非派工挂起/终止且非未知结果（`outcome_unknown`，无论正式工作或自动直做）限制态下，对于当前实时配置允许但尚未获得正式工作授权的应用工具，`tools/list` SHALL 保留宣告并将描述前缀规范为单一 `【需先通过 group_work(claim) 认领工单授权】`（剥离既有免认领/任务授权前缀，避免双前缀叠加）。**实际执行权限 MUST 100% 由服务端 `tools/call` 按实时 `offered()` 硬校验**：在认领工作前、释放/完成/撤回工作后，或实时模板/MCP 绑定撤销后调用未获本次工作授权的工具，服务端 SHALL 拒绝执行并返回 `execution_permission_required`（外部替换执行句柄返回执行授权已变更错误）；在成员于当前轮内成功调用 `group_work(claim)` 后，服务端即时刷新有效授权快照，使外部客户端在同一轮内无需重拉 `tools/list` 或重连即可直接执行新解锁工具。`generate_image` SHALL 经绑定了调用身份的宿主 HTTP 执行器处理；其余由 sidecar 承载的 `tools/call` SHALL 转发 sidecar 既有工具执行路径（按成员/会话句柄的工具执行专用上下文，工作区与 runner 对齐路径同源）；结果文本与截断标记 SHALL 原样透传；执行错误 SHALL 回 `isError: true` 的极简一行（可纠正错误给出原因与重调提示；生图结果未知时返回不可自动重试的状态，说明可能已计费），MUST NOT 复述 schema、MUST NOT 静默吞错。

`group_react` 的语义 SHALL 与内置完全一致：`pass=true` ⇒ 本轮沉默、不写公开行、工具本身不写 tool 行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与指定图片或视频；`pass=false` 且两者均空 ⇒ `empty`（强制轮 `forced_empty`）；强制轮 `pass=true` ⇒ `forced_pass`。合法调用 SHALL 闩锁，后续调用仅回已交卷。非法调用回一行 isError 并消耗步骤纠正预算；仍负有显式答复或路由义务却未交卷的完成 turn 在剩余预算内用「请以 group_react 收尾。」私下提醒。宿主 SHALL 按群聊步骤预算停止继续发起请求，在当前 turn 内连续非法调用耗尽时阻止后续副作用并中断该 turn。MUST NOT 以文本标记判定 PASS。宿主确认已交付、确实只需等待或允许正常静默时，SHALL 沿用群聊自动等待和收尾规则，不再请求提醒轮。

#### Scenario: 工具调用按令牌归属成员

- **WHEN** 外部成员「甲」的进程调用 `group_react {pass:false, message:"我补充一点"}`
- **THEN** MCP server 用令牌解析出 `(groupId, 甲)`，在本轮记录该决定；`group.chain` 该步为 `replied`，公开行作者是「甲」

#### Scenario: 未知令牌被拒

- **WHEN** 一个带随机 token 的请求调用 `group_react`
- **THEN** 返回 MCP 错误；没有任何群状态变化、没有消息行；日志不包含该 token

#### Scenario: PASS 不写公开行

- **WHEN** 外部成员调用 `group_react {pass:true, message:"我这轮不发言"}`
- **THEN** 不写公开行、不发公开事件，该步为 `passed`；MUST NOT 出现任何「我 PASS」文本

#### Scenario: 非法 group_react 经 MCP 纠正

- **WHEN** 外部成员连续 3 次调用非法 `group_react`（如 `pass=false` 缺 `message`），第 4 次合法
- **THEN** 前三次各回一行 isError 并各用一次纠正机会，第四次合法调用正常闩锁收尾

#### Scenario: turn 结束未交卷收到提醒 turn

- **WHEN** 外部成员一个 turn 完成但没有任何合法 `group_react` 交卷，且答复义务仍未完成
- **THEN** 在预算内追加输入恰为「请以 group_react 收尾。」的私有提醒 turn；耗尽则停在可重试的步骤结果

#### Scenario: 合法交卷后再调被忽略

- **WHEN** 外部成员合法调用 `group_react {pass:false, message:"A"}` 后，同一 turn 又调用 `group_react {pass:false, message:"B"}`
- **THEN** 以首个合法调用为准（公开行为「A」）；第二次调用回 `isError`「本轮已交卷，后续调用被忽略。」

#### Scenario: 单聊注入应用工具、无交卷工具

- **WHEN** 一个 provider 为 Codex 的单聊会话起跑，其模板勾选了 browser 四件套，且当前执行已获授权
- **THEN** 它的进程配置里注入 MCP server，`tools/list` 含四个 browser 工具、不含 `group_react` / `group_route`；调用 `browser_navigate` 经桥在 sidecar 执行并原样返回页面文字

#### Scenario: 群主轮的 group_route 交卷

- **WHEN** 外部成员被设为群主并触发群主合并轮，它经桥调用 `group_route {pass:false, message:"先让甲说", members:["甲"]}`
- **THEN** 桥闩锁该路由决定，`group.chain` 记录与内置群主同形状的路由结果，「甲」按波次起跑；该轮若调用 `group_react` 则回 `isError` 一行点名本轮该用 `group_route`

#### Scenario: 未勾选工具与失效绑定不暴露，已勾选待认领工具按服务端硬鉴权

- **WHEN** 外部群成员模板勾选了 `read_file` 与 `write_file`、未勾选 `run_command`，且当前尚未认领工单，客户端请求 `tools/list` 后依次尝试在认领前调用 `write_file`、调用 `group_work(claim)`、不重拉 `tools/list` 直接调用 `write_file`、以及调用 `group_work(release)` 后再次调用 `write_file`
- **THEN** `tools/list` 包含 `read_file` 与带 `【需先通过 group_work(claim) 认领工单授权】` 描述前缀的 `write_file`，不含未勾选的 `run_command` 与非群主 `group_route`；认领前调用 `write_file` 返回 `execution_permission_required`；调用 `group_work(claim)` 后无需重拉 `tools/list` 即可在同一轮直接执行 `write_file`；`release` 后再次调用 `write_file` 返回 `execution_permission_required`；若模板随后撤销某工具或 MCP 绑定失效，该工具立即从 `tools/list` 消失且调用被拒

#### Scenario: 工作授权变化时保持一致

- **WHEN** 同一外部成员认领后结束本次执行，跨轮续做时工具桥刷新，旧调用在撤权或执行句柄被外部替换后到达
- **THEN** 无需重新认领，按本次执行身份与现行权限重算授权，撤权或替换句柄后的旧调用均不得执行；无法实施等价限制时明确拒绝相关操作，不更换账号或放开权限

## ADDED Requirements

### Requirement: 外部工具桥支持 `tools/list_changed` SSE 实时推送以配合同轮授权刷新

`/mcp/codex` 本地工具桥（含 Codex 与 Antigravity 外部成员共享的 MCP HTTP 桥）SHALL 在 `initialize` 响应中声明 `capabilities.tools.listChanged = true` 并返回独立的随机非敏感 `mcp-session-id` 响应头（MUST NOT 复用 Bearer 令牌，同时继续兼容不携带该头的 `GET`/`POST` 请求），并在 `GET /mcp/codex` 暴露由当前成员绑定生命周期驱动的真实服务端推送 SSE 流（空闲时维持既有 15 秒心跳且绝不因短请求读超时断开，轮次结束 `Guard::drop` 或客户端断连时立即收尾并释放资源，且不占用常规请求槽位）。

每当一次 `tools/call` 及其后置恢复观察（包括 `group_work` 的 `claim`、`release`、`complete`、`withdraw`、自动认领 `automatic_work` 与 `closing` 状态转换）导致当前成员的实时有效执行授权集合 `offered()` 发生变化时，桥端 SHALL 立即刷新其内部授权快照并向该绑定的活跃 SSE 订阅者推送标准的 JSON-RPC 2.0 `notifications/tools/list_changed` 事件（若订阅者发生背压滞后 `Lagged`，MUST 合并补发一条 `notifications/tools/list_changed` 而非断开流），使支持该协议的外部客户端可及时同步更新工具描述与状态；同时配合「作为 MCP server 的通用工具桥」的静态全量配置宣告与服务端硬鉴权，即使外部客户端未消费轮中 `listChanged`（不重拉 `tools/list`），在 `group_work(claim)` 后同一轮内仍可直接执行新解锁工具，而在未认领或撤权后一律被服务端拒绝。

#### Scenario: 认领工单后同轮推送 `notifications/tools/list_changed` 并支持零重拉直接执行

- **WHEN** 外部成员模板已勾选 `write_file`/`edit_file`/`run_command`，外部客户端完成 `initialize`、建立 `GET /mcp/codex` SSE 连接并完成轮初 `tools/list`，成员先在未认领前调用 `write_file`，随后在同一轮调用 `group_work(action="claim")` 并直接调用已勾选工具
- **THEN** `initialize` 响应包含 `capabilities.tools.listChanged = true` 与非敏感 `mcp-session-id` 响应头；认领前调用 `write_file` 返回 `execution_permission_required`；`group_work(claim)` 成功后 `GET /mcp/codex` SSE 流立即收到 `{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}` 事件，且客户端无论是否重拉 `tools/list`，在同一轮内均可直接执行已解锁的写盘/命令工具（若重拉 `tools/list`，对应描述前缀同步切换为已授权）

#### Scenario: 释放、撤回或自动认领导致有效授权变化时推送通知并拒绝旧写调用

- **WHEN** 外部成员释放工单、工单被撤回或自动认领引起实时 `offered()` 授权集合变化
- **THEN** 桥端向活跃 `GET /mcp/codex` SSE 订阅者推送 `notifications/tools/list_changed`，任何滞后的已撤权工具调用均被桥端以 `execution_permission_required` 拒绝，且重新请求 `tools/list` 时对应工具描述恢复为待认领标注（或于 `closing` 态下不再宣告）

#### Scenario: 轮次结束或客户端断连时安全回收 SSE 流与槽位

- **WHEN** 外部成员当前轮结束（`Guard` 释放）或外部客户端主动断开 `GET /mcp/codex` 连接，或 SSE 流空闲超过 15 秒
- **THEN** 空闲超过 15 秒仅输出心跳不断流；轮次结束或断连时 SSE 流立即关闭、工作进程转发任务被回收且常规资源请求槽位不受长连接占用影响

### Requirement: 外部执行目标新建模板默认推荐群聊编码所需工具

由于群聊模式下外部执行器运行在只读无网络沙箱中、所有文件修改与受控命令均需通过 AliasAgent 工具桥授权执行，`template.list` 返回的 `executionTargets[].recommendedTools` 对外部执行目标（`codex`、`localCodex`、`antigravity`、`localAntigravity`）SHALL 包含当前运行时可用的基础文件读写与命令工具（与网关目标一致的默认推荐集合），不再默认剥离 `read_file`、`write_file`、`edit_file`、`list_dir`、`glob_file`、`grep_file`、`run_command`、`job_output`、`job_list`、`job_kill`。Web 模板工具区（`TemplateToolLibrary`）说明文案 SHALL 同步清晰说明群聊只读沙箱下的桥接授权关系。用户仍可在模板编辑器或 CLI 中自由增删任意工具，且已有已保存模板的工具配置 MUST NOT 被静默修改。

#### Scenario: 新建外部执行目标模板默认带齐编码工具

- **WHEN** 客户端调用 `template.list`（含 `includeLocalCodex: true` 或 `includeLocalAntigravity: true`）或在模板页新建选择 Codex/Antigravity 执行方式的模板
- **THEN** 对应 `executionTargets[].recommendedTools` 包含当前运行时可用的 `read_file`、`write_file`、`edit_file`、`run_command` 等基础编码工具，且模板工具说明准确提示群聊桥接关系；用户取消勾选某工具后保存仍以用户选择为准
