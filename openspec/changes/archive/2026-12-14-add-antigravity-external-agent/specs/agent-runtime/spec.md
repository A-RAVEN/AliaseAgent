## MODIFIED Requirements

### Requirement: Codex provider 的执行分流

候选解析、校验、实例创建与恢复 SHALL 按模板的实际 Provider 类型选择执行路径。单聊与群聊 SHALL 都走这条分流：单聊 `agent.send` 与群成员轮都通过运行接口调用外部 runner；`agent.cancel` 对单聊外部实例 SHALL 走到取消路径。外部实例被模板切换或成员编辑重建时 SHALL 按「外部线程列（schema v14→v15）」清空旧 thread 状态，下一次起跑用新人格/新进程 bootstrap。

#### Scenario: 解析本地与已登记执行目标
- **WHEN** 用户选择模板并发起新会话或加入群组
- **THEN** `AgentFactory.resolveCandidate` / `validateCandidate` / `create` / `createMember` / `ensure` SHALL 按 **`template.provider` 的 provider kind** 分流：先解析 `template.provider`（优先解析已登记条目，再识别内置本地 Codex 和 Antigravity）；provider `kind` 缺席/空串（HTTP）⇒ 现有 provider / 窗口 / `ToolCatalog` / `ResolvedAgentConfig` / sidecar 上下文路径逐字不变；provider `kind = "codex"` 或 `kind = "antigravity"` 以及对应内置目标 ⇒ 各自的外部路径。外部路径 MUST NOT 要求 `api_key` / `base_url`、MUST NOT 校验上下文窗口；模板 `tools` SHALL 照常做 `ToolCatalog` 名校验（勾选的工具经 MCP 桥真实暴露——2026-12-05 用户裁定）；其余只校验 provider kind 合法、已登记目标的模型非空、本地目标可省略模型。执行时按需确认适配器可用，并返回一个外部候选。

#### Scenario: 外部执行的运行状态
- **WHEN** 单聊或群聊使用任一外部执行目标
- **THEN** 外部运行实例 SHALL 实现「统一创建、注册与销毁 Agent」的最小运行接口，但 MUST NOT：创建投影/压缩语义上的 sidecar 上下文（按句柄的**工具执行专用** sidecar 上下文除外——它只承载经 MCP 桥转发的应用工具调用，见 `external-harness-agent`）、走内置模型循环的 `ToolCatalog` 工具轮（应用工具经桥暴露与执行，2026-12-05 用户裁定）、创建 `summary_nodes`、产出 `ContextBreakdown`、参与层级压缩或占用环。它的 `contextSnapshot` SHALL 为 `null`（界面据此显示外部占位，不画环）；`compactionStatus` SHALL 恒为 `idle`；`acceptsImages` SHALL 为假（不转发附件）。它的 `send` SHALL 返回与内置相同的 `AgentRunResult` 四态（completed / failed / cancelled / busy），并沿用 `AgentCallbacks` 的流式、思考、工具、消息与计量回调，使界面无需第二套事件通道。

#### Scenario: HTTP provider 仍创建内置 Agent

- **WHEN** 一个会话的模板引用的 provider 没有 `kind`（HTTP provider）
- **THEN** 工厂创建 `Agent`（与变更前同一个类、同一套 provider/窗口/工具校验），MUST NOT 创建外部 runner

#### Scenario: Codex provider 模板创建外部 runner

- **WHEN** 一个会话或群成员的模板引用 `kind: "codex"` 的 provider
- **THEN** 工厂创建 `ExternalHarnessRunner`；创建过程中没有 HTTP api_key/base_url 解析、没有窗口校验；模板 `tools` 照常做 `ToolCatalog` 名校验并按勾选进入 MCP 桥；不建投影/压缩语义的 sidecar 上下文（只建工具执行专用上下文）

#### Scenario: 外部实例不参与压缩与占用环

- **WHEN** 一个外部成员完成多轮对话
- **THEN** `summary_nodes` 里没有它的行、没有 `ContextBreakdown`、占用环不渲染；`group.view` 不用历史拼一份假快照

#### Scenario: 单聊外部会话可发送

- **WHEN** 用户在一个 `agent_type` 指向的模板引用 Codex provider 的单聊会话里发消息
- **THEN** `agent.send` 通过外部 runner 发出一个 turn，流式文本与最终助手消息经既有回调回到界面，返回的 `AgentRunResult` 状态合法

#### Scenario: 取消外部轮返回 cancelled

- **WHEN** 用户在外部单聊轮在途时取消
- **THEN** `agent.cancel` 走中断/兜底路径，该轮返回 `cancelled`，不写公开成功行，界面流式状态收尾

#### Scenario: 提供方变更与切回
- **WHEN** 已发言的会话或成员从 Codex 切换到 Antigravity，或同名已登记提供方更换类型，再次发送消息
- **THEN** 保留可见历史，解除旧原生 ID 与投递进度的绑定，在目标运行器创建新会话。旧请求不得提交到新实例，切回时也不得跨运行器恢复

#### Scenario: 只影响所选执行目标
- **WHEN** Antigravity 不可用或认证失效，已有 HTTP 会话与 Codex 群成员仍可运行
- **THEN** 受影响的请求说明目标、失败阶段与可操作的恢复方法，不转发给其他模型。独立目标可继续运行，原有账号与配置不变
