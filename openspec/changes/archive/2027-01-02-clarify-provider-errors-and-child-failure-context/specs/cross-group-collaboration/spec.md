## MODIFIED Requirements

### Requirement: 外部内容按需读取

系统 SHALL 只向有权的读取者返回授权起点之后、在指定目标群可见的公开正文及来源。请求回执默认只返回定位与状态；当委托终态为 `status == "failed"` 时，请求回执及显式指定 `requestId` 的跨群只读读取（`group_external_read` 与 `participant read`）SHALL 额外附带由封闭分类器从目标群最新未恢复失败（步骤重试时优先取 `group_task_evidence` 最新步骤尝试，否则取原发送回执）生成的四个脱敏失败字段：`reason`、`errorCode`、固定中文 `errorSummary` 与确定性 `retryable: bool`（其中 `401`/`402`/`403`/`context_length_exceeded`/`cancelled` 为 `false`，`429`/`5xx`/超时/传输中断为 `true`），MUST NOT 泄露目标群私有消息、私有工具输出、本地路径或任意原始 `step.error` 正文。读取结果作为请求者原实例的工具结果计入上下文预算。未经主动公开发言，目标群资料 MUST NOT 出现在来源群公开时间线或其他成员输入中。

#### Scenario: 原文、引用、摘要和文件的边界
- **WHEN** 目标群有授权前的公开消息、授权后的讨论、成员工具结果、思考、附件及摘要，A 分页读取并尝试按旧序号和私图引用取回
- **THEN** 仅返回授权后的公开资料，保留群、作者、序号和外部来源。不得隐式展开旧引用、附件、路径或私有内容。读取前后及压缩重放均能核对实际模型输入

#### Scenario: 追问和向来源群汇报
- **WHEN** A 引用已授权的原请求追问，读到 B 的新公开结论后向来源群发言
- **THEN** B 在原目标群实例中接续上下文。来源群仅新增 A 主动公开的汇报，引用不向其他成员授予源材料权限。A 在目标群的模型启动次数为零

#### Scenario: 委托失败时按需读取与回执返回脱敏失败分类与可重试标记
- **WHEN** 子群成员因上游返回 `HTTP 402`（或首次协议失败经步骤重试后改因 `HTTP 402` 失败）导致委托以 `status == "failed"` 结算，父群成员调用 `group_external_read(requestId)` 或独立调用者调用 `participant read(requestId)` / `participant receipt`
- **THEN** 返回结果包含最新未恢复失败对应的 `reason`、`errorCode: "provider_billing_exhausted"`、脱敏中文 `errorSummary`（含 `HTTP 402`）与 `retryable: false`，不含私有工具日志、本机路径或原始 `step.error`；若最新失败为 `HTTP 429` 或 `503`，则返回 `retryable: true`

### Requirement: 目标群按参与身份产生协作事件

系统 SHALL 在核实真实来源后，以目标群及其参与 ID 统一核对权限、可见起点、署名和收件人。授权操作提交后，事件的产生 MUST 与具体接收端的投递方式分离。持久化事件表只保存稳定事件 ID、接收参与身份、群、事件类型及关联引用（绝不存自由正文负载）；当独立调用者通过无 `groupId` 的跨群事件查询或指定 `groupId`/群名的单群事件查询读取 `kind == "result"` 且 `outcome == "failed"` 的事件时，读取层 SHALL 现算并附带上述四个脱敏失败字段（`reason`、`errorCode`、`errorSummary`、`retryable`），仍不携带正文、附件或私有上下文。普通群成员来源仍须满足既有来源群、在册成员和工作授权规则。

#### Scenario: 重试与不同收件人
- **WHEN** 同一请求终态、同一次实际成果汇报或同一条点名消息被重放
- **THEN** 每个收件人的同一事件保持同一 ID，其他参与者不能消费。新请求、新汇报和新的点名消息可分别通知
- **AND** 回滚的操作不产生事件，送达失败不回滚原操作，事件不携带正文、附件或私有上下文

#### Scenario: 归属群投递
- **WHEN** 接收者是另一群已授权的成员
- **THEN** 只向该成员实际归属的实例投递。来源失效时不按同名、空来源或用户身份替代

#### Scenario: 独立调用者跨群与单群事件查询均收到失败终态的脱敏元信息
- **WHEN** 委托以 `status == "failed"` 结束，独立调用者分别不传 `groupId` 与指定 `groupId` 调用 `participant events`
- **THEN** 两条查询路径返回的 `result` 事件均包含脱敏 `reason`、`errorCode`、`errorSummary` 与 `retryable`，且不含目标群正文、附件或私有工具输出

### Requirement: 私有提醒保持上下文与调度边界

对于来源群成员，系统 SHALL 仅向有权接收的来源成员送达来源、事件与关联引用（以及当 `kind == "result"` 且 `outcome == "failed"` 时于投递读取侧现算的四个脱敏失败字段 `reason`、`errorCode`、`errorSummary`、`retryable`），空闲且允许调度时定向唤醒，忙时在下一次安全边界处理。通知 MUST NOT 扩展目标历史可见范围、绕过已有工作授权、自动发布消息或重启已结束的任务。

#### Scenario: 忙时收到回调
- **WHEN** 发起人正在执行其他步骤，或正在等待读取该笔结果
- **THEN** 不并行启动该成员，不抢占公开发言，已有读取可接到对应结果，同一事件不重复唤醒
- **AND** 其他成员的上下文和归属群公开时间线都不包含该私有提醒或外群正文

#### Scenario: 权限变化与旧身份
- **WHEN** 通知排队期间发生撤权、移除、同名重加，或正文读取前权限已变化
- **THEN** 按稳定身份及当下权限复核，不投给无权者或同名新成员，已失效的工作不能经旧引用恢复

#### Scenario: 重放和投递故障
- **WHEN** 同一事件重复到达、重启后重放、通知可能引起往返唤醒或投递失败
- **THEN** 同一接收者对同一事件最多消费一次，阻止同一因果链循环，独立新请求仍可处理
- **AND** 提醒失败可按原权限查看原因与进度，不修改原工作结果，不自动重做或把通知失败当作交付失败

#### Scenario: 空闲来源收到点名
- **WHEN** 上一条用户提问已答复，来源空闲且没有新用户请求，收到一条有效跨群点名
- **THEN** 仅向指定成员发起一次私有处理，收尾不触发公开回复或新反应轮。成员仍可主动使用公开发言工具，原始输出按权限保留

#### Scenario: 子群委托失败唤醒父群时私有提醒附带脱敏失败分类与不可重试标记
- **WHEN** 子群委托因 `HTTP 402` 以 `status == "failed"` 结算并生成父群私有提醒
- **THEN** `[跨群私有提醒]` JSON 包含 `reason`、`errorCode: "provider_billing_exhausted"`、脱敏中文 `errorSummary` 与 `retryable: false`，且不包含子群正文或私有工具输出
