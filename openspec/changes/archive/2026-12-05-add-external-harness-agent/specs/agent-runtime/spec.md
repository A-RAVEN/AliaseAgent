## MODIFIED Requirements

### Requirement: 统一创建、注册与销毁 Agent

系统 SHALL 提供统一的 Agent 工厂与运行实例注册表。工厂 SHALL 在创建时确保对应上下文存在并初始化工作区，注册表 SHALL 按句柄管理运行实例。运行实例 SHALL 统一实现一个**最小运行接口**：句柄、会话 id、模板名、成员上下文（可空）、`send`、取消、销毁、退役、等待在途轮、流式状态、计量、上下文快照与模板选择器所需的只读字段；HTTP provider 的 `Agent` 与 Codex provider 的 `ExternalHarnessRunner` SHALL 都实现该接口，`GroupService` / `HeadlessCore` / `AgentSessionController` SHALL 只依赖接口而不是具体类。HTTP provider 实例的销毁 SHALL 先停止新调用，等待本 Agent 的整轮 Future（模型循环、工具、消息与工具记录写库、后台压缩写库）结束，再通过既有 `disposeContext` 排空桥内队列与 C++ 在途调用，最后释放实例；不得把 `disposeContext` 单独当成整轮写库已经排空。Codex provider 实例 MUST NOT 创建或销毁 sidecar 上下文；其销毁 SHALL 先停止新 turn、等待在途 turn 收尾，再关闭外部 harness 进程。模板注册表与运行实例注册表 SHALL 是不同对象。

#### Scenario: 创建并恢复实例

- **WHEN** 通过工厂新建或恢复一个会话的 Agent
- **THEN** 工厂确保对应上下文存在，实例按该会话句柄登记，且只有 `created:true` 时设置缺省工作区

#### Scenario: 销毁实例

- **WHEN** 销毁一个仍有模型、工具或后台摘要操作的 Agent
- **THEN** 整轮 Future 与后台压缩写库先结束，随后才调用 `disposeContext` 并释放实例；数据库删除或资源释放不得早于最后一次写库，其它实例的上下文、请求和消息历史不受影响

#### Scenario: 两种实现走同一套调度

- **WHEN** 一个组里同时有内置成员与外部成员
- **THEN** 组服务通过同一个运行接口取实例、发轮、取消与销毁，MUST NOT 在两处各写一套分支；内置成员的 sidecar 上下文与外部成员的进程互不替代

## ADDED Requirements

### Requirement: Codex provider 的执行分流

`AgentFactory.resolveCandidate` / `validateCandidate` / `create` / `createMember` / `ensure` SHALL 按 **`template.provider` 的 provider kind** 分流：先解析 `template.provider`（provider 必须存在/已定义，既有不变量保留）；provider `kind` 缺席/空串（HTTP）⇒ 现有 provider / 窗口 / `ToolCatalog` / `ResolvedAgentConfig` / sidecar 上下文路径逐字不变；provider `kind = "codex"` ⇒ 外部路径。外部路径 MUST NOT 要求 `api_key` / `base_url`、MUST NOT 校验上下文窗口；模板 `tools` SHALL 照常做 `ToolCatalog` 名校验（勾选的工具经 MCP 桥真实暴露——2026-12-05 用户裁定）；其余只校验 provider kind 合法、模型非空、适配器可用，并返回一个外部候选。

外部运行实例 SHALL 实现「统一创建、注册与销毁 Agent」的最小运行接口，但 MUST NOT：创建投影/压缩语义上的 sidecar 上下文（按句柄的**工具执行专用** sidecar 上下文除外——它只承载经 MCP 桥转发的应用工具调用，见 `external-harness-agent`）、走内置模型循环的 `ToolCatalog` 工具轮（应用工具经桥暴露与执行，2026-12-05 用户裁定）、创建 `summary_nodes`、产出 `ContextBreakdown`、参与层级压缩或占用环。它的 `contextSnapshot` SHALL 为 `null`（界面据此显示外部占位，不画环）；`compactionStatus` SHALL 恒为 `idle`；`acceptsImages` SHALL 为假（不转发附件）。它的 `send` SHALL 返回与内置相同的 `AgentRunResult` 四态（completed / failed / cancelled / busy），并沿用 `AgentCallbacks` 的流式、思考、工具、消息与计量回调，使界面无需第二套事件通道。

单聊与群聊 SHALL 都走这条分流：单聊 `agent.send` 与群成员轮都通过运行接口调用外部 runner；`agent.cancel` 对单聊外部实例 SHALL 走到取消路径。外部实例被模板切换或成员编辑重建时 SHALL 按「外部线程列（schema v14→v15）」清空旧 thread 状态，下一次起跑用新人格/新进程 bootstrap。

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
