# cross-group-collaboration

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-bb84c8c419a152f4.99bf5884f71cfa1d 创建者选择内部主持

**外部参与只绑定来源实例** · 主规格

- **WHEN** A 创建子群，选择 B 作群主并让自己作为外部委托人
- **THEN** 仅 B 可以决定是否发布、完成和撤回工作。A 可以按许可发言和查阅，不能冒充 B、直接认领或管理目标工作

### S-5a16d03ad78d81a7.dfe3da51f04494db 无亲缘关系的群邀请和撤销

**外部参与只绑定来源实例** · 主规格

- **WHEN** 另一群邀请 A 只读，随后撤销，来源群移除 A 再同名加入
- **THEN** 原 A 在只读期不能发言或委托。撤销后包括缓存、引用与重放在内的访问均拒绝。同名新实例无旧权限，重新授权取得新 ID 和可见起点

### S-b28fd99835ccf8fc.b1de67225ea9ee28 群主转让与失效

**外部参与只绑定来源实例** · 主规格

- **WHEN** 要移除担任外部群主的来源实例或撤销其参与关系
- **THEN** 须先在空闲时把唯一群主转给本群有效参与者。转让后旧群主立即失去管理权，原历史作者和双方上下文不变，已移除者不能使用旧凭证

### S-e635029783e769db.1e93767180cd50b7 两种来源共用目标群

**外部参与只绑定来源实例** · 主规格

- **WHEN** 另一群的成员和独立调用者同时参与根群
- **THEN** 两者共用目标群授权、可见起点、参与名单、署名和事件选择，按各自参与 ID 区分
- **AND** 前者仍须通过来源群成员与有效执行校验，后者必须通过独立绑定校验。不得伪造来源群、接受空来源或用一种来源冒充另一种

### S-db30f78571379f33.4915c9fb6855c145 来源迁移与历史

**外部参与只绑定来源实例** · 主规格

- **WHEN** 含旧成员、外部群主、委托与历史署名的群升级并重开
- **THEN** 原来源、权限、请求与参与 ID 不变，不自动创建独立授权。独立调用者不能承接群主或目标群正式工作

### S-1e570408d8e28a39.9a9e4f9e9d3e4ec9 原文、引用、摘要和文件的边界

**外部内容按需读取** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 目标群有授权前的公开消息、授权后的讨论、成员工具结果、思考、附件及摘要，A 分页读取并尝试按旧序号和私图引用取回
- **THEN** 仅返回授权后的公开资料，保留群、作者、序号和外部来源。不得隐式展开旧引用、附件、路径或私有内容。读取前后及压缩重放均能核对实际模型输入

### S-c0290026ca7d8b85.2478df606067fb94 追问和向来源群汇报

**外部内容按需读取** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** A 引用已授权的原请求追问，读到 B 的新公开结论后向来源群发言
- **THEN** B 在原目标群实例中接续上下文。来源群仅新增 A 主动公开的汇报，引用不向其他成员授予源材料权限。A 在目标群的模型启动次数为零

### S-6e40f4a34fc45688.facd8c01b3b81881 两个子群交错返回

**请求关联与幂等收发** · 主规格

- **WHEN** A 同时委托甲群与乙群，乙先答，甲后答，两群回复内容相同
- **THEN** 逐请求查询各自的目标发送、公开回复与工作终态。交错写入的其他请求不串入结果，跨群错引被拒绝

### S-b8e7c46fe5e1b50d.5d9d150b29b4d8ce 响应丢失和重启

**请求关联与幂等收发** · 主规格

- **WHEN** 目标已提交但来源断线，重连或重启后重试相同请求
- **THEN** 有权者得到原回执或可归因的中断，消息和副作用不重复。同一键改正文或换目标会冲突。已删除的目标不可自动重建

### S-71a82b2ce512450c.dbaed5cd430b3bb7 循环委托

**请求关联与幂等收发** · 主规格

- **WHEN** A 委托 B，B 又试图沿同一委托链把工作交回已访问的群
- **THEN** 在派工前拒绝循环并记录原因，不增加新的执行或主动唤醒。独立的新追问不受误伤

### S-a2d08d75013a05c1.598b76327a35f7f1 独立调用者重放

**请求关联与幂等收发** · 主规格

- **WHEN** 同一登记身份重复使用同一个客户端键
- **THEN** 须匹配当前参与 ID、目标群、动作、正文、点名与前序，变更则拒绝。仅发言只记发送回执，不启动目标模型。独立委托无来源工作，仍受独立参与授权、取消和终态约束

### S-386c5ae89757d7d3.7a019ff0be8a9f84 外部群主明确安排原人继续

**请求关联与幂等收发** · 主规格

- **WHEN** 有效外部群主在目标群发送时用 continueWork 关联原任务
- **THEN** 仅相符的原负责人可在本次调度取得新权限，不额外认领，过期和越权引用拒绝

### S-8f5ca546172d5acd.4bf48b906cf4fb5b 长时委托与转交

**请求关联与幂等收发** · 主规格

- **WHEN** 已授权的外部委托或跨群工作超过四分钟，或在原先的截止点附近转交其他群
- **THEN** 系统 SHALL 按请求状态和实际授权继续执行，不设固定总时限，不逐级扣时。单次等待读取结束不终止工作。仍可收到真实汇报通知，并按当前工作版本作决定
- **AND** 来源执行结束、撤权、停止或重启本身只影响关联请求与授权，不解除认领。各群明确的完成、撤回和本人放弃按本群规则生效。外部群主可通过新的获准请求处理原目标工作，不复活旧授权。历史回执保留旧值，新回执的 deadline 为空

### S-8a74b85e09195eb5.ba16e182048f4523 重试与不同收件人

**目标群按参与身份产生协作事件** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 同一请求终态、同一次实际成果汇报或同一条点名消息被重放
- **THEN** 每个收件人的同一事件保持同一 ID，其他参与者不能消费。新请求、新汇报和新的点名消息可分别通知
- **AND** 回滚的操作不产生事件，送达失败不回滚原操作，事件不携带正文、附件或私有上下文

### S-598703299f54adf8.df95bd29b19e2bd9 归属群投递

**目标群按参与身份产生协作事件** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 接收者是另一群已授权的成员
- **THEN** 只向该成员实际归属的实例投递。来源失效时不按同名、空来源或用户身份替代

### S-9a97c4ae020dab16.8928163973c616a2 委托结束和直接向子群提问

**现有跨群事件定向通知归属实例** · 主规格

- **WHEN** 同一子群先后收到来源成员的两笔不同请求和一条用户直接提问，两笔请求分别成功和失败
- **THEN** 各请求只向对应发起人投递可区分的结果提醒，用户直接提问本身不会唤醒外部参与者

### S-b26ce1f52bdd5048.e6ea660434590b32 向外部群主通知交付

**现有跨群事件定向通知归属实例** · 主规格

- **WHEN** 子群内部成员公开汇报正式工作成果
- **THEN** 对应群主可在归属群获知对应工作及成果引用，只有在有效来源执行中才可标完成或撤回，无须为验收另行发言
- **AND** 重复投递不重复触发处理，新的交付版本可独立提醒，转让、撤权、停止或超时不因提醒而失效

### S-f4425b263e244810.66fe9f0cc170f174 子群主动求助

**现有跨群事件定向通知归属实例** · 主规格

- **WHEN** 没有在途委托，子群内部成员在公开消息中明确点名可接收的外部参与者
- **THEN** 只有对应归属实例获得私有提醒，子群不为该人启动模型，通知本身不使其获得读取正文或执行工作的特权

### S-7b06ed7a55d534a7.19e96e2ff253b254 忙时收到回调

**私有提醒保持上下文与调度边界** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 发起人正在执行其他步骤，或正在等待读取该笔结果
- **THEN** 不并行启动该成员，不抢占公开发言，已有读取可接到对应结果，同一事件不重复唤醒
- **AND** 其他成员的上下文和归属群公开时间线都不包含该私有提醒或外群正文

### S-448d963f0cdedf05.f9cc19fbe9cf0556 权限变化与旧身份

**私有提醒保持上下文与调度边界** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 通知排队期间发生撤权、移除、同名重加，或正文读取前权限已变化
- **THEN** 按稳定身份及当下权限复核，不投给无权者或同名新成员，已失效的工作不能经旧引用恢复

### S-d204bd3bc7c96d9b.6f61830396169265 重放和投递故障

**私有提醒保持上下文与调度边界** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 同一事件重复到达、重启后重放、通知可能引起往返唤醒或投递失败
- **THEN** 同一接收者对同一事件最多消费一次，阻止同一因果链循环，独立新请求仍可处理
- **AND** 提醒失败可按原权限查看原因与进度，不修改原工作结果，不自动重做或把通知失败当作交付失败

### S-66467da495525e79.357611acef948a37 空闲来源收到点名

**私有提醒保持上下文与调度边界** · 主规格 / clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 上一条用户提问已答复，来源空闲且没有新用户请求，收到一条有效跨群点名
- **THEN** 仅向指定成员发起一次私有处理，收尾不触发公开回复或新反应轮。成员仍可主动使用公开发言工具，原始输出按权限保留

### S-d19882562d56a817.d9bc19b0f69e0de7 父群创建独立 Worktree 子群且嵌套子群仍平铺到同级目录

**子群创建支持基于父群仓库一键隔离工作区** · 主规格

- **WHEN** 父群（自身绑定主仓或已绑定一个 Worktree）通过 `group.child.create` 传入 `workspaceIsolation: { mode: "git_worktree" }` 创建子群
- **THEN** 新子群自动基于源仓库根在同级 `<repo>-worktrees/<slug>` 获得独立分支与 Worktree，父群与子群的 `workspace` 互不重叠、互不为父子目录，且子群在 `group.list` 中带有独立的 `workspaceIsolation` 摘要；Web `GroupLinks` 选择“新建隔离工作区”提交时发送对应的 `workspaceIsolation` 参数。

### S-a52f557560d15f16.a578c8e41d72d4df 统筹群成员调用 `group_create_child` 拉起具备开发权限的独立 Worktree 子群并留痕

**`group_create_child` Agent 工具支持显式拉起隔离 Worktree 子群** · 主规格

- **WHEN** 已开启 `workspaceIsolationEnabled` 的统筹群中无写权限的 `coordinator-owner` 调用 `group_create_child`，传入 `workspaceMode: "git_worktree"` 及带 `rolePreset: "dev-coder"` 的子群成员配置
- **THEN** 核心在源仓库同级目录创建独立分支与 Git Worktree，新建子群编码员获得其模板与 `dev-coder` 求交后的正常读写与命令权限（不受统筹群主零写子集限制），同统筹群的审查员自动获得只读 `can_read` 参与权限，返回 `groupId`、`workspace` 与 `branch` 且 `delegation_audit` 记为 `allowed`；若传入与 `shareWorkspace: true` 冲突的 `workspaceMode: "git_worktree"`、普通非隔离建子群传入非 `name` 字段、或父群未开启开关，则调用被拒且不创建目录。

### S-d48313e6b0d1eab6.40ee07b3f7e3d07a 委托失败时按需读取与回执返回脱敏失败分类与可重试标记

**外部内容按需读取** · clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 子群成员因上游返回 `HTTP 402`（或首次协议失败经步骤重试后改因 `HTTP 402` 失败）导致委托以 `status == "failed"` 结算，父群成员调用 `group_external_read(requestId)` 或独立调用者调用 `participant read(requestId)` / `participant receipt`
- **THEN** 返回结果包含最新未恢复失败对应的 `reason`、`errorCode: "provider_billing_exhausted"`、脱敏中文 `errorSummary`（含 `HTTP 402`）与 `retryable: false`，不含私有工具日志、本机路径或原始 `step.error`；若最新失败为 `HTTP 429` 或 `503`，则返回 `retryable: true`

### S-f38fd05029ec4006.be4763f26e85113b 独立调用者跨群与单群事件查询均收到失败终态的脱敏元信息

**目标群按参与身份产生协作事件** · clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 委托以 `status == "failed"` 结束，独立调用者分别不传 `groupId` 与指定 `groupId` 调用 `participant events`
- **THEN** 两条查询路径返回的 `result` 事件均包含脱敏 `reason`、`errorCode`、`errorSummary` 与 `retryable`，且不含目标群正文、附件或私有工具输出

### S-70d0a12c1c4d29a4.7c00b9a45d48c03e 子群委托失败唤醒父群时私有提醒附带脱敏失败分类与不可重试标记

**私有提醒保持上下文与调度边界** · clarify-provider-errors-and-child-failure-context (MODIFIED)

- **WHEN** 子群委托因 `HTTP 402` 以 `status == "failed"` 结算并生成父群私有提醒
- **THEN** `[跨群私有提醒]` JSON 包含 `reason`、`errorCode: "provider_billing_exhausted"`、脱敏中文 `errorSummary` 与 `retryable: false`，且不包含子群正文或私有工具输出

### S-c9e33edea2401546.c8f48c13aaed5cd1 父群单步异常后健康兄弟子群继续跑完，最后一个子群结算时按原委托人恢复派发

**父群单步失败在仍有活跃子群委托时保持委托休眠，并在子群结算时按原委托人定向恢复** · fix-codex-shutdown-incomplete-and-child-isolation (ADDED)

- **WHEN** 父统筹群并行派发子群 A 与子群 B，子群 A 先完成后父群主处理步（或串行成员步）发生单步失败，此时子群 B 仍在正常运行，随后子群 B 作为最后一个子群完成结算（`delegationsRunning` 为空、`delegationsReady` 非空）
- **THEN** 父群在子群 B 运行期间保持 `running` 委托休眠态，子群 B 不被 `cross::supervise` 级联取消；子群 B 结算后 `next_with_work` 解除失败阻塞并按原委托成员定向恢复派发完成收尾；若用户显式取消父群，则子群 B 仍被立即取消
