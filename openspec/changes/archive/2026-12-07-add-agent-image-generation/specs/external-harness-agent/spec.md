## MODIFIED Requirements

### Requirement: Codex 事件翻译与历史落库

适配器 SHALL 消费 App Server 的 thread / turn / item 通知，并翻译成现有的 `AgentCallbacks` 事件与历史行。翻译规则：

- `thread/started`（或 `thread/start` 结果）⇒ 记录并持久化 thread id；
- turn 开始 ⇒ 流式状态置真；
- reasoning 项 ⇒ 群成员写 `private-to-author` 的 thinking 行；单聊按内置中间 assistant 行形态；
- 工具项（command execution / file change / MCP tool call / web search / plan）⇒ `ToolCallActivity` 与 `onToolCall` / `onToolResult`；群成员写 `private-to-author` 行，单聊写 public 中间 assistant 行；**其中 `group_react` 自身的调用 MUST NOT 写 tool 行**（与内置结构化终态工具一致）；
- `item/agentMessage/delta` ⇒ 文本增量回调；
- final agent message ⇒ 单聊写助手消息；群成员写**公开回复**（`author` = 成员 id、`visibility=public`、保存正文及显式交卷获准的生成图引用，`tool_calls` / `thinking_json` 为 NULL）——**除非本轮 `group_react` 判定为沉默**，此时 MUST NOT 写公开行（语义见「作为 MCP server 的 group_react 桥」）；
- `turn/completed` 的 usage ⇒ 计量记录（本机 v2 schema 已核实 `ThreadTokenUsage` = `{last, total, modelContextWindow}`；`last`/`total` 到我们的 input/output 计的映射待 live 确认；字段缺失时按 0 并打一行日志，MUST NOT 编造数字）；
- `turn/failed` / `error` ⇒ `AgentRunResult.failed`，错误文本含 turn id 与原因，MUST NOT 写公开成功行。

未知 item 类型或未知通知类型 MUST NOT 被静默丢弃：SHALL 写一条可见的私有文本行注明类型名（每类型只打一次日志，避免刷屏）。整轮失败/取消时 MUST NOT 写「成功」的公开行；已产生的私有行保留。

#### Scenario: 思考与工具落私有行、最终回复公开

- **WHEN** 一个外部群成员一轮里产生 reasoning、一次命令执行与最终回复「结论是 A」
- **THEN** reasoning 与命令执行各落一条 `private-to-author` 行（author 为该成员），最终公开行只含「结论是 A」、`tool_calls` 与 `thinking_json` 为 NULL

#### Scenario: 事件增量回调可见

- **WHEN** App Server 流式发出 agent message 的多个 delta
- **THEN** 界面收到对应的流式文本回调（`onChunk`），最终消息只落库一次

#### Scenario: usage 映射计量

- **WHEN** `turn/completed` 带 `input_tokens` / `output_tokens`
- **THEN** 该轮计量记录累加这两个数并计一次请求；缺失字段时对应值为 0 且日志有一行点名缺失

#### Scenario: 未知 item 类型可见

- **WHEN** App Server 发来一个适配器不认识的 `item/completed` 类型
- **THEN** 库里出现一条私有文本行点名该类型，日志只打一次；该轮继续完成，MUST NOT 崩

#### Scenario: 失败不写成功行

- **WHEN** 一轮以 `turn/failed` 结束
- **THEN** 该轮结果为 failed、错误文本含 turn id 与原因；没有公开回复行，链步骤按既有失败口径记录

### Requirement: 作为 MCP server 的通用工具桥

无头核心 SHALL 在既有 loopback HTTP 监听器上提供 Streamable HTTP MCP server（独立路径、每令牌一方）。桥是**通用工具面**（2026-12-05 用户裁定：外部成员拥有全部工具调用权限），工具分三类：① `group_react`（群成员反应轮交卷，`input_schema` 与内置逐字一致：`{pass: boolean, message: string, attachment_ids?: string[]}`，前两项必填）；② `group_route`（仅群主成员挂，群主合并轮交卷，三项必填与可选图片列表 `{pass, message, members, attachment_ids?}` 与内置逐字一致）；③ **模板勾选的全部应用工具**（与内置同一 `ToolCatalog` 目录、同一份勾选语义，含 browser 四件套 / 文件 / 命令 / `spawn_subagent`）。MCP server MUST NOT 依赖 Flutter、MUST NOT 新开第二个对外端口（复用核心 HTTP 监听器）。

已启用的 `read_image` SHALL 支持工作区路径和公开附件引用。支持视觉输入的 Codex 模型显式调用后从 MCP 工具结果接收图片块。AliasAgent SHALL 仅记录此次读取的文本摘要，包括 App Server 将其结果封装为文本的情况。


每个外部进程（群成员与单聊会话）SHALL 被注入该 MCP server 的配置（`mcp_servers` 的 Streamable HTTP 端点）。调用者身份 SHALL 由**令牌**决定（令牌在 URL 路径里、只在内存中映射到 `(groupId, memberId)` 或单聊 `sessionId`），MUST NOT 由工具参数里的 id 决定。未知或失效令牌 SHALL 得到 MCP 错误，MUST NOT 改动任何状态、MUST NOT 写任何行；令牌 MUST NOT 出现在日志、错误文本、消息行或 RPC 返回里。单聊会话 SHALL 注入桥但**只挂第 ③ 类应用工具**（交卷工具没有单聊语义，MUST NOT 挂）。

第 ③ 类工具的 `tools/list` SHALL 按该成员（或单聊会话）模板的 `tools` 勾选生成；成员覆盖层的 `tools` 子集与内置同语义（收窄暴露面）。`generate_image` SHALL 经绑定了调用身份的宿主 HTTP 执行器处理；其余由 sidecar 承载的 `tools/call` SHALL 转发 sidecar 既有工具执行路径（按成员/会话句柄的工具执行专用上下文，工作区与 runner 对齐路径同源）；结果文本与截断标记 SHALL 原样透传；执行错误 SHALL 回 `isError: true` 的极简一行（可纠正错误给出原因与重调提示；生图结果未知时返回不可自动重试的状态，说明可能已计费），MUST NOT 复述 schema、MUST NOT 静默吞错。

`group_react` 的语义 SHALL 与内置完全一致：`pass=true` ⇒ 本轮沉默、不写公开行、工具本身不写 tool 行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与指定图片；`pass=false` 且两者均空 ⇒ `empty`（强制轮 `forced_empty`）；强制轮 `pass=true` ⇒ `forced_pass`。交卷纪律 SHALL 与内置现行口径一致（错误走返回值、无上限；旧的 `kMaxGroupReactRetries` 纠正轮/超限 failed 机制已废除，MUST NOT 引用）：合法调用 SHALL 被闩锁（首个合法调用生效，同 turn 后续调用回 `isError`「本轮已交卷，后续调用被忽略。」）；非法调用 SHALL 回 `isError: true` 的 MCP 结果，文本为极简一行（原因 + 「修正后重新调用 group_react。」），MUST NOT 另加纠正提示词、MUST NOT 复述 schema、MUST NOT 计数；turn 结束仍无合法交卷 ⇒ SHALL 追加一个输入恰为「请以 group_react 收尾。」的新 turn，无次数上限，直到合法交卷或用户取消；轮 MUST NOT 因「未交卷」记 `failed`；MUST NOT 回退到文本 `[PASS]` 匹配。

#### Scenario: 工具调用按令牌归属成员

- **WHEN** 外部成员「甲」的进程调用 `group_react {pass:false, message:"我补充一点"}`
- **THEN** MCP server 用令牌解析出 `(groupId, 甲)`，在本轮记录该决定；`group.chain` 该步为 `replied`，公开行作者是「甲」

#### Scenario: 未知令牌被拒

- **WHEN** 一个带随机 token 的请求调用 `group_react`
- **THEN** 返回 MCP 错误；没有任何群状态变化、没有消息行；日志不包含该 token

#### Scenario: PASS 不写公开行

- **WHEN** 外部成员调用 `group_react {pass:true, message:"我这轮不发言"}`
- **THEN** 不写公开行、不发公开事件，该步为 `passed`；MUST NOT 出现任何「我 PASS」文本

#### Scenario: 非法 group_react 回 isError、无上限

- **WHEN** 外部成员连续 3 次调用非法 `group_react`（如 `pass=false` 缺 `message`），第 4 次合法
- **THEN** 前 3 次各回 `isError: true` 的 MCP 结果（一行：原因 + 「修正后重新调用 group_react。」）；不计数、不追加纠正提示词、不记 `failed`；第 4 次合法调用正常闩锁收尾

#### Scenario: turn 结束未交卷收到提醒 turn

- **WHEN** 外部成员一个 turn 完成但没有任何合法 `group_react` 交卷
- **THEN** runner 追加一个输入恰为「请以 group_react 收尾。」的新 turn（不落库、无上限）；仍不交卷就继续提醒，直到合法交卷或用户取消；该步 MUST NOT 因未交卷记 `failed`

#### Scenario: 合法交卷后再调被忽略

- **WHEN** 外部成员合法调用 `group_react {pass:false, message:"A"}` 后，同一 turn 又调用 `group_react {pass:false, message:"B"}`
- **THEN** 以首个合法调用为准（公开行为「A」）；第二次调用回 `isError`「本轮已交卷，后续调用被忽略。」

#### Scenario: 单聊注入应用工具、无交卷工具

- **WHEN** 一个 provider 为 Codex 的单聊会话起跑，其模板勾选了 browser 四件套
- **THEN** 它的进程配置里注入 MCP server，`tools/list` 含四个 browser 工具、不含 `group_react` / `group_route`；调用 `browser_navigate` 经桥在 sidecar 执行并原样返回页面文字

#### Scenario: 群主轮的 group_route 交卷

- **WHEN** 外部成员被设为群主并触发群主合并轮，它经桥调用 `group_route {pass:false, message:"先让甲说", members:["甲"]}`
- **THEN** 桥闩锁该路由决定，`group.chain` 记录与内置群主同形状的路由结果，「甲」按波次起跑；该轮若调用 `group_react` 则回 `isError` 一行点名本轮该用 `group_route`

#### Scenario: 未勾选的工具不暴露

- **WHEN** 外部成员的模板只勾选了 `read_file`，它经桥请求 `tools/list`
- **THEN** 清单只含 `read_file`（群成员另含交卷工具）；调用未勾选的 `run_command` 得到 MCP 未知工具错误
