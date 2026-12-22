## MODIFIED Requirements

### Requirement: 作为 MCP server 的通用工具桥

无头核心 SHALL 在既有 loopback HTTP 监听器上提供 Streamable HTTP MCP server（独立路径、每令牌一方）。桥是**通用工具面**（2026-12-05 用户裁定：外部成员与内置成员遵守相同的工具权限），工具分三类：① `group_react`（群成员反应轮交卷，`input_schema` 与内置逐字一致：`{pass: boolean, message: string, attachment_ids?: string[]}`，前两项必填）；② `group_route`（仅群主成员挂，群主合并轮交卷，多人群三项必填，单人群可省略成员列表，图片或视频附件可选 `{pass, message, members, attachment_ids?}` 与内置逐字一致）；③ **模板和覆盖允许且本次可调用的应用工具**（与内置同一 `ToolCatalog` 目录、同一份勾选语义，含 browser 四件套 / 文件 / 命令 / `spawn_subagent`）。MCP server MUST NOT 依赖 旧界面框架、MUST NOT 新开第二个对外端口（复用核心 HTTP 监听器）。

已启用的 `read_video_frames` SHALL 按绑定身份与群权限校验，支持多图的模型依次接收时间和图片块，不能接收时走声明的文字路径或报告限制。历史不得记录原始媒体编码。已启用的 `read_image` SHALL 支持工作区路径和公开附件引用。支持视觉输入的 Codex 模型显式调用后从 MCP 工具结果接收图片块。AliasAgent SHALL 仅记录此次读取的文本摘要，包括 App Server 将其结果封装为文本的情况。

每个外部进程（群成员与单聊会话）SHALL 被注入该 MCP server 的配置（`mcp_servers` 的 Streamable HTTP 端点）。调用者身份 SHALL 由**令牌**决定（令牌在 URL 路径里、只在内存中映射到 `(groupId, memberId)` 或单聊 `sessionId`），MUST NOT 由工具参数里的 id 决定。未知或失效令牌 SHALL 得到 MCP 错误，MUST NOT 改动任何状态、MUST NOT 写任何行；令牌 MUST NOT 出现在日志、错误文本、消息行或 RPC 返回里。单聊会话 SHALL 注入桥但**只挂第 ③ 类应用工具**（交卷工具没有单聊语义，MUST NOT 挂）。

第 ③ 类工具的 `tools/list` SHALL 按该成员（或单聊会话）模板的 `tools` 勾选及当前角色、工作和权限过滤生成；成员覆盖层的 `tools` 子集与内置同语义（收窄暴露面）。`generate_image` SHALL 经绑定了调用身份的宿主 HTTP 执行器处理；其余由 sidecar 承载的 `tools/call` SHALL 转发 sidecar 既有工具执行路径（按成员/会话句柄的工具执行专用上下文，工作区与 runner 对齐路径同源）；结果文本与截断标记 SHALL 原样透传；执行错误 SHALL 回 `isError: true` 的极简一行（可纠正错误给出原因与重调提示；生图结果未知时返回不可自动重试的状态，说明可能已计费），MUST NOT 复述 schema、MUST NOT 静默吞错。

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

#### Scenario: 未勾选的工具不暴露

- **WHEN** 外部成员的模板只勾选了 `read_file`，它经桥请求 `tools/list`，现行策略允许该读取
- **THEN** 清单只含 `read_file`（群成员另含交卷工具）；调用未勾选的 `run_command` 得到 MCP 未知工具错误

#### Scenario: 工作授权变化时保持一致
- **WHEN** 同一外部成员的工具桥在认领后刷新，随后旧调用在撤权后到达
- **THEN** 按同一有效身份重算清单，旧调用不得执行。客户端不能刷新时在下一步重协商，无法实施等价限制则明确拒绝相关操作，不更换账号或放开权限

## ADDED Requirements

### Requirement: 外部成员的视频阅读结果

外部桥 SHALL 在模板和工作授权内按工具结果通道的实际图片能力交付概览与精读，保留时间映射和续读位置。MUST NOT 静默丢图或把能力未知的桥视作支持图片。

#### Scenario: 外部成员继承视频工具但没有本地文件读取权限

- **WHEN** 外部成员的模板继承了精读工具，成员子集允许该工具，但本地文件读取未获准
- **THEN** 列表与内部成员使用同一工具解析规则。有权读取的已发布视频可按引用精读，传入本机路径不能扩大访问范围，桥也不得把路径当成用户粘贴动作

#### Scenario: 外部桥只接收单图

- **WHEN** 外部成员经只允许单图结果的桥查看概览并精读多帧
- **THEN** 概览可用一张拼图，精读每页一帧并提供正确的下一位置。无图片通道时仅按授权提供视觉委托或明确限制

#### Scenario: 外部成员使用视频

- **WHEN** 外部成员在有效权限内读取视频片段并提交本人可公开的视频
- **THEN** 工具结果遵守同一帧顺序与预算，公开消息只包含显式提交的附件，重放不泄露私有帧或重复提交
