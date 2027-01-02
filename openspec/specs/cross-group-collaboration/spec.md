# cross-group-collaboration Specification

## Purpose
规定群成员如何以原有身份参与其他群，按授权读取消息、委托工作和接收结果。通过请求标识关联追问与回复，保持各群的上下文隔离。
## Requirements
### Requirement: 外部参与只绑定来源实例

目标群 SHALL 以本群参与 ID 绑定唯一、已验证的来源实例。来源为另一群的在册成员时绑定稳定的来源群及成员，来源为独立调用者时绑定其已登记的调用者身份。系统 SHALL 对读取、发言、委托和管理分别鉴权。既有群只有经目标有权主体明确授予才允许外部参与。外部身份 MUST NOT 拥有本群模型实例、私有线程、模板副本或独立摘要。

#### Scenario: 创建者选择内部主持
- **WHEN** A 创建子群，选择 B 作群主并让自己作为外部委托人
- **THEN** 仅 B 可以决定是否发布、完成和撤回工作。A 可以按许可发言和查阅，不能冒充 B、直接认领或管理目标工作

#### Scenario: 无亲缘关系的群邀请和撤销
- **WHEN** 另一群邀请 A 只读，随后撤销，来源群移除 A 再同名加入
- **THEN** 原 A 在只读期不能发言或委托。撤销后包括缓存、引用与重放在内的访问均拒绝。同名新实例无旧权限，重新授权取得新 ID 和可见起点

#### Scenario: 群主转让与失效
- **WHEN** 要移除担任外部群主的来源实例或撤销其参与关系
- **THEN** 须先在空闲时把唯一群主转给本群有效参与者。转让后旧群主立即失去管理权，原历史作者和双方上下文不变，已移除者不能使用旧凭证

#### Scenario: 两种来源共用目标群
- **WHEN** 另一群的成员和独立调用者同时参与根群
- **THEN** 两者共用目标群授权、可见起点、参与名单、署名和事件选择，按各自参与 ID 区分
- **AND** 前者仍须通过来源群成员与有效执行校验，后者必须通过独立绑定校验。不得伪造来源群、接受空来源或用一种来源冒充另一种

#### Scenario: 来源迁移与历史
- **WHEN** 含旧成员、外部群主、委托与历史署名的群升级并重开
- **THEN** 原来源、权限、请求与参与 ID 不变，不自动创建独立授权。独立调用者不能承接群主或目标群正式工作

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

### Requirement: 请求关联与幂等收发

每次委托 SHALL 记录来源群实例及执行或独立调用者登记身份、目标参与 ID、跨群请求 ID、目标发送 ID、触发序号与可选前序请求。消息、关联及回执原子提交。对有权主体的原请求重放只查回执，追问使用新 ID。跨群发言也 MUST 遵循目标群公开发言顺序。

#### Scenario: 两个子群交错返回
- **WHEN** A 同时委托甲群与乙群，乙先答，甲后答，两群回复内容相同
- **THEN** 逐请求查询各自的目标发送、公开回复与工作终态。交错写入的其他请求不串入结果，跨群错引被拒绝

#### Scenario: 响应丢失和重启
- **WHEN** 目标已提交但来源断线，重连或重启后重试相同请求
- **THEN** 有权者得到原回执或可归因的中断，消息和副作用不重复。同一键改正文或换目标会冲突。已删除的目标不可自动重建

#### Scenario: 循环委托
- **WHEN** A 委托 B，B 又试图沿同一委托链把工作交回已访问的群
- **THEN** 在派工前拒绝循环并记录原因，不增加新的执行或主动唤醒。独立的新追问不受误伤

#### Scenario: 独立调用者重放
- **WHEN** 同一登记身份重复使用同一个客户端键
- **THEN** 须匹配当前参与 ID、目标群、动作、正文、点名与前序，变更则拒绝。仅发言只记发送回执，不启动目标模型。独立委托无来源工作，仍受独立参与授权、取消和终态约束

#### Scenario: 外部群主明确安排原人继续
- **WHEN** 有效外部群主在目标群发送时用 continueWork 关联原任务
- **THEN** 仅相符的原负责人可在本次调度取得新权限，不额外认领，过期和越权引用拒绝

#### Scenario: 长时委托与转交
- **WHEN** 已授权的外部委托或跨群工作超过四分钟，或在原先的截止点附近转交其他群
- **THEN** 系统 SHALL 按请求状态和实际授权继续执行，不设固定总时限，不逐级扣时。单次等待读取结束不终止工作。仍可收到真实汇报通知，并按当前工作版本作决定
- **AND** 来源执行结束、撤权、停止或重启本身只影响关联请求与授权，不解除认领。各群明确的完成、撤回和本人放弃按本群规则生效。外部群主可通过新的获准请求处理原目标工作，不复活旧授权。历史回执保留旧值，新回执的 deadline 为空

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

### Requirement: 现有跨群事件定向通知归属实例

对于来源群成员，系统 SHALL 复用现有请求与参与身份，在委托完成或失败时自动通知原委托人，在正式工作有实际交付时通知有决定权的外部群主，在子群成员明确点名时通知被选中的外部参与者。系统 MUST NOT 要求手工注册回调、新建任务状态、转发整段聊天或通过通知自动关闭工作。

#### Scenario: 委托结束和直接向子群提问
- **WHEN** 同一子群先后收到来源成员的两笔不同请求和一条用户直接提问，两笔请求分别成功和失败
- **THEN** 各请求只向对应发起人投递可区分的结果提醒，用户直接提问本身不会唤醒外部参与者

#### Scenario: 向外部群主通知交付
- **WHEN** 子群内部成员公开汇报正式工作成果
- **THEN** 对应群主可在归属群获知对应工作及成果引用，只有在有效来源执行中才可标完成或撤回，无须为验收另行发言
- **AND** 重复投递不重复触发处理，新的交付版本可独立提醒，转让、撤权、停止或超时不因提醒而失效

#### Scenario: 子群主动求助
- **WHEN** 没有在途委托，子群内部成员在公开消息中明确点名可接收的外部参与者
- **THEN** 只有对应归属实例获得私有提醒，子群不为该人启动模型，通知本身不使其获得读取正文或执行工作的特权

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

### Requirement: 子群创建支持基于父群仓库一键隔离工作区

`group.child.create` SHALL 支持可选参数 `workspaceIsolation`（一期 `{ mode: "git_worktree", baseRef?, branch? }`）。当调用方传入 `workspaceIsolation` 且未显式指定 `workspace` 时，核心 SHALL 自动继承父群的 `source_root`（若父群本身是隔离工作区）或父群的 `sessions.workspace` 作为源仓库并切出新的独立同级 Worktree（严禁嵌套在父群 Worktree 目录内部），保证子群与父群物理隔离且独立跟踪各自的 `group_workspaces` 生命周期。Web 端 `GroupLinks` 建子群表单在父群工作区可用时 SHALL 将共享勾选升级为清晰三选一（应用默认目录 / 共享父群目录 / 新建隔离工作区），不暴露底层 Git 参数输入框。

#### Scenario: 父群创建独立 Worktree 子群且嵌套子群仍平铺到同级目录

- **WHEN** 父群（自身绑定主仓或已绑定一个 Worktree）通过 `group.child.create` 传入 `workspaceIsolation: { mode: "git_worktree" }` 创建子群
- **THEN** 新子群自动基于源仓库根在同级 `<repo>-worktrees/<slug>` 获得独立分支与 Worktree，父群与子群的 `workspace` 互不重叠、互不为父子目录，且子群在 `group.list` 中带有独立的 `workspaceIsolation` 摘要；Web `GroupLinks` 选择“新建隔离工作区”提交时发送对应的 `workspaceIsolation` 参数。

### Requirement: `group_create_child` Agent 工具支持显式拉起隔离 Worktree 子群

`group_create_child` Agent 工具 SHALL 扩展支持可选参数 `workspaceMode`（`"default"` | `"shared"` | `"git_worktree"`，向后兼容旧参数 `shareWorkspace: boolean`；若两者同时传入且语义冲突则拒绝）以及 `git_worktree` 模式下的可选 `baseRef` 与 `branch`。当传入 `workspaceMode: "git_worktree"` 时：
1. 核心 MUST 校验来源父群已显式开启 `workspaceIsolationEnabled == true`，并复用群级隔离工作区创建逻辑在源仓库同级 `<repo>-worktrees/<slug>` 创建独立分支与 Worktree（父群自身已是 Worktree 时仍平铺至源仓库同级目录）；
2. `members[]` 条目允许附带可选 `rolePreset`（仅限 `"dev-owner"` | `"dev-coder"` | `"dev-reviewer"`）与可选 `templateName`（须为已配置模板，省略时继承创建者模板），由核心按 `role_presets()` 与目标模板生效工具求交装配子群成员开发权限（不再被迫继承 `coordinator-owner` 的零写 `toolsSubset`），而普通非隔离 `group_create_child` 保持既有 `name_only` 与继承创建者 `toolsSubset` 语义不变；
3. 核心除授予创建者 `read+send+delegate` 参与权限外，SHALL 为同父群其余活跃成员自动登记只读 `external_participants`（`can_read: true, can_send: false, can_delegate: false`），使同群审查员可直接只读核查且支持独立撤权；
4. 返回新建子群 ID、工作区路径与分支名，并将放行或拒绝结果写入 `delegation_audit`。

#### Scenario: 统筹群成员调用 `group_create_child` 拉起具备开发权限的独立 Worktree 子群并留痕

- **WHEN** 已开启 `workspaceIsolationEnabled` 的统筹群中无写权限的 `coordinator-owner` 调用 `group_create_child`，传入 `workspaceMode: "git_worktree"` 及带 `rolePreset: "dev-coder"` 的子群成员配置
- **THEN** 核心在源仓库同级目录创建独立分支与 Git Worktree，新建子群编码员获得其模板与 `dev-coder` 求交后的正常读写与命令权限（不受统筹群主零写子集限制），同统筹群的审查员自动获得只读 `can_read` 参与权限，返回 `groupId`、`workspace` 与 `branch` 且 `delegation_audit` 记为 `allowed`；若传入与 `shareWorkspace: true` 冲突的 `workspaceMode: "git_worktree"`、普通非隔离建子群传入非 `name` 字段、或父群未开启开关，则调用被拒且不创建目录。

### Requirement: 父群单步失败在仍有活跃子群委托时保持委托休眠，并在子群结算时按原委托人定向恢复

当统筹父群存在至少一个活跃中的子群委托（`has_delegations_running == true`）且父任务未被显式取消/停止或达到最大轮次上限（`!stopped && !capped && rounds < max_rounds`）时，父群某一次步骤（含群主路由步或串行成员步）发生未恢复失败 MUST 保留原步骤失败记录并令父群继续维持 `delegation_sleep`（保持 `group_tasks.status = 'running'`），不得立即结算父任务为 `failed` 从而导致 250ms 监督器级联取消正在正常运行的兄弟子群；当在途子群（含最后一个子群，此时在途集合已变空但 `delegations_ready` 非空）结算产生合法待处理委托提醒时，`Group::next_with_work` 既有委托派发分支 SHALL 解除先前的 `Routing::Failed`/`serial_failed` 阻塞并严格按原委托成员 `wake.member` 定向恢复派发（群主委托用 `owner` 模式，普通成员委托用 `reaction` 模式）。用户显式取消/停止、达到轮次上限或全部子群已结束且无合法待处理委托提醒时，父任务仍按既有规则立即结算并终止关联委托。

#### Scenario: 父群单步异常后健康兄弟子群继续跑完，最后一个子群结算时按原委托人恢复派发

- **WHEN** 父统筹群并行派发子群 A 与子群 B，子群 A 先完成后父群主处理步（或串行成员步）发生单步失败，此时子群 B 仍在正常运行，随后子群 B 作为最后一个子群完成结算（`delegationsRunning` 为空、`delegationsReady` 非空）
- **THEN** 父群在子群 B 运行期间保持 `running` 委托休眠态，子群 B 不被 `cross::supervise` 级联取消；子群 B 结算后 `next_with_work` 解除失败阻塞并按原委托成员定向恢复派发完成收尾；若用户显式取消父群，则子群 B 仍被立即取消

