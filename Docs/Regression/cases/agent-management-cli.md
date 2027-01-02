# agent-management-cli

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-7aeb9db02bc7ee20.7916e25eec69505f 外部 agent 首次连接开发版

**CLI 可发现并调用指定实例的管理方法** · 主规格

- **WHEN** 调用方指定 dev，查看模板方法说明，并按说明传入含中文、引号与换行的角色定义
- **THEN** 方法名与核心注册表一致，参数和结果示例足以完成调用，标准输出能直接解析为一个 JSON 值，保存后可逐字读回提示词

### S-7faaf64d958852d6.2c107758fac61cc5 目标环境不可用或不匹配

**CLI 可发现并调用指定实例的管理方法** · 主规格

- **WHEN** 用户选定的实例未运行，或给出的端点属于另一个 profile
- **THEN** CLI 在执行写操作前报告目标和错误；其他实例的数据保持原状

### S-78fbd34f51cb0557.232687c72a2a46be 主编安排已建好的审稿员读稿

**外部 agent 可以复用已验收的模板组建并核对群聊** · 主规格

- **WHEN** 外部 agent 用主编模板直接建立有群主的群，再邀请审稿员，以不点名消息发出审稿任务
- **THEN** 可按此次触发记录核对群主实际选中的成员、该成员的读取工具摘要和公开结论，用户可以在 GUI 打开同一群继续对话

### S-658a777164501f50.c9b66c538d0fc8b9 派工已接收但成员失败

**外部 agent 可以复用已验收的模板组建并核对群聊** · 主规格

- **WHEN** 发送请求已返回，随后成员步骤失败或等待超时
- **THEN** 使用示例能报告失败步骤或仍待查询的触发标识，只有取得相应实际结果时才报告任务已完成

### S-8ca74c2413b1cf37.f68ff4cb227ed755 用户从终端回到正在使用的桌面应用

**外部 agent 可以复用已验收的模板组建并核对群聊** · 主规格

- **WHEN** 外部 agent 新建会话、群或模板，用户随后切回已打开的开发版窗口
- **THEN** 更新后的侧栏与模板列表可以选中新增项目，当前会话、未发送的输入及正在编辑的模板草稿保持原样

### S-3f93a1f557b537bd.8393dbb685061959 旧脚本请求创建空群

**外部 agent 可以复用已验收的模板组建并核对群聊** · 主规格

- **WHEN** 旧 CLI 调用 group.create 未提供 owner
- **THEN** 返回 owner_required 和有效示例，列表里没有新增会话，也不自动创建默认成员

### S-47b9ae1f41ccc207.2f52f4a935594864 旧客户端从单人过渡到多人

**外部 agent 可以复用已验收的模板组建并核对群聊** · 主规格

- **WHEN** 先按 session.create 和 agent.send 完成请求，再使用同一 ID 加入乙
- **THEN** 旧回执仍可以查询。新的 agent.send 被拒并提示 group.send，不写消息。沿用原发送标识的同请求重放仅返回原结果

### S-14a7f20e2d74c560.fcd72fd29b592092 管家使用工具组组装模板

**CLI 可以按职能发现当前环境的模板工具和执行方式建议** · 主规格

- **WHEN** CLI 调用方读取开发版目录，取文件读取组、去掉图片读取，将其余名字提交给 `template.save`
- **THEN** GUI 重开同一模板时显示相同的逐项选择，保存值可由现有 CLI 回读为名称数组；旧调用方仍可直接使用扁平 `tools` 和 `defaultTools`

### S-1535988be4767066.679f23476721d713 条件工具随实例可用性变化

**CLI 可以按职能发现当前环境的模板工具和执行方式建议** · 主规格

- **WHEN** 某个目标实例未注册浏览器或搜索工具，另一个实例注册了这些工具
- **THEN** 各自的目录和建议反映各自实际可选项，两个实例中的同一职能组使用相同 ID；外部 MCP 动态工具和群角色工具不会混入模板可写清单

### S-0901088c243b8e82.b1420c8572503b26 同一执行方式的 GUI 和 CLI 建议一致

**CLI 可以按职能发现当前环境的模板工具和执行方式建议** · 主规格

- **WHEN** CLI 查询一个同时提供网关与本地 Codex 的实例，GUI 分别为两个目标打开未手选的新建草稿
- **THEN** 两个草稿的初始勾选分别等于该目标在 CLI 返回的推荐；使用老式显式 `tools` 或显式 `[]` 创建的角色保留提交值

### S-51e5b96b055ef058.1e334c1a515c717c 外部 Agent 从缺少角色到创建可执行模板

**管理 CLI 可发现并操作场景素材及组合** · 主规格

- **WHEN** 外部管理 Agent 通过方法帮助发现接口，在开发场景检索不到合适的验收员，创建卡、派生模板、选择片段并预览后绑定群成员
- **THEN** 全过程可通过结构化调用完成，无需直接编辑本地配置；桌面打开相同目标显示相同版本与组装内容。

### S-1bfd6e50a74ced8c.c65218c017b4935d 成员辅助起草但尝试更换接收者

**应用内 Agent 使用受限的资料操作** · 主规格

- **WHEN** 获准编辑场景素材的成员起草“验收记录格式”，随后要求以另一成员身份读取或预览专属资料
- **THEN** 起草成功并返回修订，越界操作不返回对方资料，也不改变会话、模板或工具权限。

### S-f89914a9bf6af5b4.8e1c71d519253ace CLI 复核完整委托

**CLI 可配置和核对跨群协作** · 主规格

- **WHEN** 操作者通过 CLI 在来源群发起真实模型请求，A 用工具建立子群并委托，随后读取、追问和公开汇报
- **THEN** 按来源发送 ID 可找到每个跨群请求、目标群与目标发送 ID。按请求可分别查到路由、请求结束原因与目标群工作状态。能通过原成员视图和上下文核对 A 只有一个运行实例
- **AND** CLI 可定位两端同一群会话的可见结果。错误提供可操作的失败原因，不回退到其他数据根

### S-eb2044b9cfb87378.a4901dee826e0b61 无配置的本地发现

**管理 CLI 可发现并操作 Antigravity** · 主规格

- **WHEN** 通过 `template.list` 同时请求 `includeLocalCodex` 和 `includeLocalAntigravity`，主机上两个命令都可用
- **THEN** 分别返回 `localCodex`、`localAntigravity` 与对应的 `executionTargets`，两者允许空模型。已登记 Antigravity 有独立条目且要求模型，不新增隐式配置

### S-7988964358e99df6.0cb1af48814b11eb 创建和核对

**管理 CLI 可发现并操作 Antigravity** · 主规格

- **WHEN** CLI 从目标目录选择 Antigravity，保存并重读模板、创建单聊、添加为群成员、任命为群主并发起请求
- **THEN** 使用同一实例和资源 ID 可核对目标、工具、实际回复和调度状态。RPC 调用成功与模型任务终态可区分，命令帮助和示例与实际行为一致

### S-d1c8238a745eb26c.e423e96ea287315f 一次发送触发多次网关调用

**管理 CLI 可逐次核对网关用量** · 主规格

- **WHEN** 操作者按 sessionId、memberId 与 clientSendId 分页查询，再按 attemptId 复查一条
- **THEN** 同次发送的尝试稳定排序，不漏不重。复查与原页一致。后台折叠没有 clientSendId 时可按 runId 查询，重开后仍可定位。无记录时返回空结果和可区分的原因

### S-e5b19fa09445755b.5c91f0e3e722996d 不能扩大可见范围

**管理 CLI 可逐次核对网关用量** · 主规格

- **WHEN** 通过无权访问的成员、其他群的尝试标识或配对手机调用诊断方法
- **THEN** 不得泄露受限记录或成员是否存在。合法结果不含凭据、消息内容、工具入参和图片原文。配对端只沿用现有已授权的展示通道

### S-7f67c7748be2a953.7cbc18a5068670c7 建群与查询

**CLI 可发现并核对多人建群与配置** · 主规格

- **WHEN** 外部 Agent 通过 CLI 提交一个群主和两个同伴并按原请求核对结果
- **THEN** 得到同一组可解析的群和成员标识，可查到正确标题、成员、群主与权限。失败按现有非零退出约定说明字段、冲突或连接状态，不换数据根

### S-d4380d5b1c6de341.c65cdc3fbe8554db 核心版本较旧

**CLI 可发现并核对多人建群与配置** · 主规格

- **WHEN** UI 或 CLI 连接未声明支持扩展的核心并尝试提交批量或依赖去重的请求
- **THEN** 提交前明确提示升级，不静默丢弃同伴字段、不逐个补邀、不换目标。仅使用旧协议的群主调用照常执行

### S-21aef4e3b4d8b393.36f9f7d1619fa463 读回配置

**CLI 可发现并核对多人建群与配置** · 主规格

- **WHEN** 通过 CLI 更改模型、成员推理覆盖、轮数、工具或记忆风格
- **THEN** 可核对配置值及适用的生效值，示例明确省略、清除、关闭和显式空集合的区别，和同一资源的界面保持一致

### S-b152cc89de941a88.601414443a754c7c 定位并核对

**通过 CLI 定位编辑器与核对草稿状态** · 主规格

- **WHEN** 调用方指定已有模板或群以及允许的字段，再查询对应目标
- **THEN** 导航回执仅表示已请求。核对显示目标匹配情况、实际字段焦点和草稿摘要，不以已发送推断界面结果

### S-aedb9d5a4ed20169.e1d20e973946a219 通过纯 CLI 打开并核对新建外部模板表单

**通过 CLI 定位编辑器与核对草稿状态** · 主规格

- **WHEN** 本机调用方发送 `workspace.show { "target": "templateEditor", "action": "create", "provider": "@local/codex", "focus": "toolSearch" }`（本机已检测到可用 Codex 或存在引用模板、当前无未保存脏草稿），再发送 `workspace.inspect { "target": "templateEditor", "action": "create" }`
- **THEN** 核心按与 `template.list` 同源的 provider 可用性校验参数合法并向唯一桌面窗口派发导航，窗口打开新建模板表单（非派生表单、且不误判为脏草稿）、预选 `@local/codex` 并带齐其推荐工具勾选、展开并聚焦 `toolSearch`；`workspace.inspect` 返回 `matched: true` 且不保存任何草稿；若传入未知/不可用 `provider`、同时传 `id`/`modelId`、`inspect` 附带 `provider`，或由移动端调用，则核心拒绝请求且前端绝不静默回退到其他 provider

### S-09a6521f2cdd6f4d.ffd9d7f97dcfb112 保护未保存内容

**通过 CLI 定位编辑器与核对草稿状态** · 主规格

- **WHEN** 另一个编辑器（或已有模板表单）仍有未保存修改，或核对时窗口离线、存在歧义或响应过期
- **THEN** 不覆盖原草稿，不采用其他窗口或旧请求的状态，不自动执行保存或发送

### S-86472969ce48903a.f177427851a7c0f1 并发设置与撤销

**管理 CLI 核对原文保留与摘要来源** · 主规格

- **WHEN** CLI 与界面先后修改同一保留项，过期请求随后到达
- **THEN** 旧版本不得覆盖新状态，重放同一操作保持幂等。读回可确认成员、有效状态、来源及版本，未授权端无法借此查阅原文

### S-d4487094d3cb20ed.ae3abc245c332cff Agent 从无源码环境发现接口

**全部注册方法有可离线读取的结构化帮助** · 主规格

- **WHEN** 核心关闭，调用方从发布目录逐一查询方法，包括 `group.member.update`、`group.view`、`tool.detail` 和发送回执接口
- **THEN** 每项输出可解析 JSON，覆盖该注册方法的参数与返回语义；Agent 能仅凭随包说明在核心上线后构造合法的成员查询和任务查询

### S-87a261736da2d0d8.9a870aa37a8a72ad 超时后继续核对同一次派工

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** 带自选发送 ID 派工，短时等待超时，稍后以返回的同一对标识再次等待
- **THEN** 第一次退出 5，返回 `timedOut: true`、最后已知状态和两个标识；第二次取得该任务的状态与证据入口，两次等待合计只产生原来的一次发送

### S-140bfb15d42ba3e8.975b32989f37d1a8 发送回包丢失且查询先于回执落库

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** 重连后查询结果为 `unknown`，原发送随后受理并在等待期限内正常完成
- **THEN** status 当即输出 unknown 并退出 0；wait 以同一 ID 继续只读查询，最终退出 0。原消息和工具各执行一次。若始终查不到，wait 在总期限到达时退出 5，返回 unknown 和原标识

### S-dde5b7d63e37b08b.9b415d286879d357 正常结束但未产生业务交付

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** 群主及参与成员均正常 pass，执行自然结束
- **THEN** wait 退出 0 并显示停止原因、公开交付为空；调用方可据此判断本次没有业务交付

### S-921cd05d9381fd02.40ff56610cb69425 部分失败或群主无法派工

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** 甲已公开交付而乙的最新尝试失败，或群主路由失败且零成员获派，即使整条链显示 completed
- **THEN** 两种情况下 wait 均退出 6，列出本次失败的成员、步骤和原因。前者同时返回甲的交付，后者显示零派发

### S-17d0cd74f26beeeb.eeda1aeb435646e6 原标识等待人工重试的最新结果

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** wait 已因成员失败退出 6，操作者显式重试该步骤，核心受理后调用方用原发送 ID 再次等待，重试成功且所有步骤均已恢复
- **THEN** 第二次等待观察最新尝试，收尾后退出 0；两次尝试的证据和原发送回执均可读回；其他成功成员的工具调用和公开交付各只出现一次

### S-f400247bf5935b88.ec5c41d0af8cfafd 任务被后续触发取代或提前停止

**外部 Agent 可查询并等待指定群任务** · 主规格

- **WHEN** 查询已受理但在起跑前被后续发送取代的派工、被取消的派工或重启中断的派工
- **THEN** wait 退出 6，JSON 分别标明 `superseded`、`cancelled` 或 `interrupted`；前者显示零步骤和零交付。当旧回执只能证明整链结束而本次结果无法判定时，wait 同样退出 6 并给出证据受限的原因

### S-50216c6b800f9da4.43252b861b451249 绑定后直接发送

**管理 CLI 与独立调用者入口分离** · 主规格

- **WHEN** 调用者选择已授权群，连续两次使用绑定的独立入口发送
- **THEN** 无需逐次填写作者或配置回调地址。两次均返回可核对的参与身份和发送回执。用户原有的 CLI 会话不受影响，普通发送不能通过自报作者改为外部发言

### S-dba0176bf4be0b5c.4343adeb462e67ae 可核对的授权

**管理 CLI 与独立调用者入口分离** · 主规格

- **WHEN** 有权管理者通过 CLI 查看授权后在群面板复核同一参与者
- **THEN** 两端显示相同来源、权限与授权状态。受限调用者不能自行提权，帮助、参数、列表与诊断不暴露绑定秘密

### S-99cd2a397aa365b0.7dd851413b8dc0dc 收取和补读同一通知

**管理 CLI 与独立调用者入口分离** · 主规格

- **WHEN** 调用者停止等待后使用原游标重新连接
- **THEN** 可以接续收取有权读取的事件，重复读取不产生新业务请求。无权使用的游标被拒，失效游标给出可操作说明。停止等待不撤销参与关系

### S-07721de85ffd8799.b1b9def20361caa2 原件与展示归属

**通过 CLI 核对与切换协作消息展示** · 主规格

- **WHEN** 按群、发送标识或原序号查询历史、任务和等待结果
- **THEN** 原公开发言与工作事件分别可查。按权限核对原序号、来源步骤、工作版本、展示位置、交付覆盖和回退依据。跨页和重连不按当前页猜测归属。旧参数继续有效

### S-399f5130f3910a15.b362f00851befc0f 受限过程查询

**通过 CLI 核对与切换协作消息展示** · 主规格

- **WHEN** 以 `publicOnly:true` 或没有原文权限的身份请求过程、结果及摘要来源
- **THEN** 原有受限公开消息仍只含原序号、作者和证据顺序。不得借新增字段或缓存取得正文、摘要、附件路径或私有工具信息

### S-f176c9bb1fb0c569.cb87d7ea2687a2c8 切换和定位原消息

**通过 CLI 核对与切换协作消息展示** · 主规格

- **WHEN** 通过 `workspace.show` 为 `groupComposer` 指定 `display=default|all|brief`，展开、收起或定位获准的原消息
- **THEN** 在同一窗口呈现目标状态。`workspace.inspect` 可只读核对当前群、模式、发送、展开和原序号。切换幂等，定位不更改长期偏好。不得打断草稿、发送消息、执行工作或自动生成摘要

### S-d3bb70398af94843.e22c63b6b0570f6c 目标过期、身份不符或能力缺失

**通过 CLI 核对与切换协作消息展示** · 主规格

- **WHEN** 群与发送或消息不匹配、缺权限、工作区不唯一、旧版不支持或目标未就绪
- **THEN** 明确返回未匹配或不可用，保留原状态，不跳到最近消息或其他群，不以旧版成功冒充新模式可用

### S-36762216ef622874.e70dc344892b3b4f 确认范围与授权失效

**通过 CLI 管理精简阅读和核对摘要** · 主规格

- **WHEN** 调用者读取当前群的可用模板和目标，预览后明确确认，或在目标改变后重用旧确认
- **THEN** 预览可核对服务、模型、范围和费用提示，不外发内容。身份取自受信的本机连接或已授权配对，操作工作区时还要绑定实际工作区身份，不能自行指定阅读者。确认绑定身份、群、目标版本和范围。过期确认无效，切换模式不代替授权，停用后停止新的自动生成

### S-5ff96f6bc8a32e00.6434370617ca371b 查询和重试

**通过 CLI 管理精简阅读和核对摘要** · 主规格

- **WHEN** 调用者按原发送和有效交付版本生成、重试或只读查看摘要
- **THEN** 仅有权操作的身份可针对获准原件触发一次生成，重复提交保持幂等。状态、可见来源和失败说明与界面一致，能回到原文。重试不重跑任务。查询和查看原文不调用模型

### S-5ed0739e16df03d7.09807e9e1d33948b 从群消息查看本次过程

**按原问题查过程并定位可操作结果** · 主规格

- **WHEN** 通过 CLI 对已知群和原始提问定位过程，并在唯一工作区核对
- **THEN** 可只读取得该次发送允许显示的任务、调用状态、回复及归属，界面定位到同一条。缺少关联时返回明确的缺失状态，不用最新一轮填补，不触发执行

### S-f1a9f6da59a8160c.6becd7807dd789e8 公开交付与工作事件分开

**按原问题查过程并定位可操作结果** · 主规格

- **WHEN** 查询新版有工作变更的发送，以及升级前同一群的历史发送
- **THEN** 新增的 `workEvents` 按证据游标分页，含原事件序号、任务、动作、状态及作者。新发送的 `publicMessages` 只包括实际公开发言和附件，只有状态变更时为空。旧记录原样可查，不把没有结构化标记的消息改分类。查询和等待保持同一语义

### S-2f62a708769c411b.6d36f3712941eea2 参数过期或越权

**按原问题查过程并定位可操作结果** · 主规格

- **WHEN** 调用者持有过期步骤、其他群的任务编号或无权查看的内容
- **THEN** 不泄漏私有正文、不代替用户执行、不重放其他成功步骤。当前合法操作继续使用原始尝试标识与服务端重试保护

### S-faf063893b9a9e20.f0e4f84175e79378 设置和草稿一致性

**按原问题查过程并定位可操作结果** · 主规格

- **WHEN** CLI 选择已存在的模型、未填首位成员名字就创建子群草稿，或明确导入含本机视频路径的完整原句
- **THEN** 与界面共用模型选中、自动命名和路径解析逻辑，由产品确定名字和路径范围。操作者能核对草稿及最终对象。普通文字发送没有读盘副作用，查看账号或确认状态不触发登录或退出

### S-e923104096665bbf.b4e3f9178d98575e 合法新增公共方法

**公共目录兼容与扩展验证** · 主规格

- **WHEN** 当前目录增加已批准的公开方法且保留旧调用契约
- **THEN** 校验新增项与实际路由后继续端口、参数、模板保存和读回检查，不因总数增加而失败

### S-8bc4a76f7ffefbc7.ec3964697f3ef18a 数量没变也可能破坏兼容

**公共目录兼容与扩展验证** · 主规格

- **WHEN** 旧方法被替换、重复或改坏，或发现目录与公开实现不相符
- **THEN** 检查报告具体差异并失败，不能按数量、动态复制当前输出或跳过后续步骤宣称通过

### S-4f5f2661923914bc.bcee3cd9f0d7740a 调查一条未送达的回复

**本机查询逐次上下文** · 主规格

- **WHEN** 在重启后选择成员的一次历史发送
- **THEN** 可以从当时授权与实际请求追到响应、所有工具、程序处理和最终投递或明确断点，不触发模型、重跑、额外采集或改写

### S-2c3ab566ee2d9a59.9d382be8be2b37da 伪造跨成员游标

**本机查询逐次上下文** · 主规格

- **WHEN** 无权限调用者使用其他成员、群、旧授权或跨会话游标
- **THEN** 不得透出正文、凭据、记录存在性和可用引用

### S-dc2ea994c0eaa020.e0c06fc22bbdaf32 跨轮处理仍在群里的任务

**CLI 与群内工作操作一致** · 主规格

- **WHEN** 原发送已结束，操作者查群工作并尝试继续处理
- **THEN** 按可见范围显示未结束工作、负责人、最近汇报和实际执行状态。仅负责人可主动放弃，续做无需再次认领。仅当前群主可直接标完成或撤回。原发送回执保持不变，原身份、邀请、批次和重放约束仍有效

### S-4064fe0c9c559ca7.7e09f2db6b099e45 旧调用和历史

**CLI 与群内工作操作一致** · 主规格

- **WHEN** 新请求带旧验收字段或使用提交、确认、判失败、退回、重开或删除任务动作
- **THEN** 写入前明确拒绝，不提供新写入别名。原有操作者应急权限与按原身份查旧回执不变

### S-94aeee8481152b1f.09811996abf4e7b3 从含多行与双引号的 UTF-8 文件派发委托

**`dev-group delegate-wait` 支持从文件或标准输入读取委托正文** · 主规格

- **WHEN** 外部编程 Agent 在 Windows 终端运行 `aliasagent dev-group delegate-wait --group <G> --text-file <含多行与英文引号的 UTF-8 文件>`
- **THEN** CLI SHALL 原样读取文件内容（剥离可选 UTF-8 BOM）作为委托正文提交，不发生命令行参数拆分或引号丢失

### S-1dc5b3b96b439d4a.2f3344fbd2223e14 互斥参数、空正文或缺失文件被拒绝

**`dev-group delegate-wait` 支持从文件或标准输入读取委托正文** · 主规格

- **WHEN** 同时传入 `--text` 与 `--text-file`，或文件不存在、非 UTF-8 或剥离 BOM 后仅为空白
- **THEN** CLI SHALL 在连接核心前以输入错误（退出码 `2`）中止并给出明确中文提示

### S-2789e0c2132a5dc0.b261da46f3390e13 External coding agent opens a dev group and delegates with real external author identity

**CLI provides client-composed `dev-group` workflows** · 主规格

- **WHEN** an external agent invokes `aliasagent dev-group open` with `--caller-id` followed by `aliasagent dev-group delegate-wait`
- **THEN** the CLI checks `atomicGroupCreate`, creates the group with `clientRequestId`, grants the caller `read`/`send`/`delegate` access, posts the delegated requirement under the caller's real external author identity, and waits until completion (or exits `5` on timeout) returning structured JSON without repeating per-poll waiting notices to stderr

### S-77a89587bbcb02cf.fe163103d57dfe0c Removed `mcp-server` subcommand is absent from CLI help and rejected as invalid input

**CLI provides client-composed `dev-group` workflows** · 主规格

- **WHEN** a caller inspects `aliasagent --help` or invokes `aliasagent mcp-server`
- **THEN** `aliasagent --help` does not list `mcp-server`, and invoking `aliasagent mcp-server` exits with input error code `2` without starting any server or touching core state

### S-12827e8cda0f7cd9.e6b3d14fb0f91e38 `dev-group open` applies role presets atomically and narrows tools to template bounds

**CLI provides client-composed `dev-group` workflows** · 主规格

- **WHEN** an external agent runs `aliasagent dev-group open` specifying `dev-owner`, `dev-coder`, and `dev-reviewer` presets for members based on existing templates
- **THEN** the CLI resolves each preset from `template.list`, intersects `preset.tools` with each template's `tools`, submits `overrides.toolsSubset` and `overrides.systemPromptAppend` atomically inside `group.create`, persists the reviewer without `write_file` or `edit_file`, and returns `appliedPresets` listing `toolsSubset` and any `omittedTools`

### S-c664126268bfd31f.27d3b56b3244bd0c Unknown role preset is rejected before creating a group

**CLI provides client-composed `dev-group` workflows** · 主规格

- **WHEN** a caller passes an unrecognized role preset name to `aliasagent dev-group open`
- **THEN** the CLI fails with an input error listing available presets before calling `group.create`, creating no group and leaving existing sessions untouched

### S-5c98bbdc37900af2.a8c1bb2efc7cd456 External agent lists workspace dev groups and resumes waiting read-only

**CLI provides client-composed `dev-group` workflows** · 主规格

- **WHEN** an external agent runs `aliasagent dev-group list --workspace <dir>` and later runs `aliasagent dev-group wait --group <id> --request-id <clientRequestId-or-requestId>` after a timeout
- **THEN** `dev-group list` returns `{groups, totalMatched}` containing only matching groups with active `memberCount` sorted by `updatedAt` descending within `limit`, and `dev-group wait` resolves the receipt by either `clientRequestId` or server `requestId`, backfills both canonical IDs from `participant receipt`, ignores unrelated historical `result` events, returns complete `delivery` and `messages` without triggering a duplicate delegation, and emits at most one waiting notice on CLI stderr

### S-95fef42ecbafac56.7be7cfffb3643f60 使用超时返回的服务端 `requestId` 续等委托成功

**`dev-group wait` 与 `participant receipt` 同时兼容 `clientRequestId` 与服务端 `requestId`** · 主规格

- **WHEN** `dev-group delegate-wait` 因短超时返回退出码 `5` 与 JSON（含 `clientRequestId` 与 `requestId`），调用方随后以其中的服务端 `requestId` 调用 `dev-group wait --group <G> --request-id <requestId>`
- **THEN** CLI SHALL 命中该委托回执并等待至完成（退出码 `0`），输出中同时包含规范的 `clientRequestId` 与 `requestId`

### S-19d590b4274db515.947314941c1d2b1f 查询含重启残留工单的群返回精准阻塞诊断

**提供只读 `dev-group status`** · 主规格

- **WHEN** 某开发群存在因核心重启留存 `decision=="started" && live==false && endReason=="core_restarted"` 的工单，外部调用方运行 `aliasagent dev-group status --group <G>`
- **THEN** CLI SHALL 返回退出码 `0` 与结构化 JSON，清晰列出当前链状态、工单列表、标注 `restartBlocked=true` 并给出使用 `groupId`/`id`/`requestId` 的 `group.work.resolve` 核销模板，且不改动数据库中的工单记录；若历史重启已核销而当前存在新的 `live==true` 执行，SHALL NOT 误报 `restartBlocked=true`

### S-a43678b6112fc616.87e5bf42e353df46 未运行开发版时通过 `--auto-start-background` 静默后台拉起并完成建群

**`dev-group` 支持显式 `--auto-start-background` 后台拉起** · 主规格

- **WHEN** 开发版端口 `16706` 未监听，外部编程 Agent 运行 `aliasagent --profile dev dev-group open --auto-start-background ...`
- **THEN** CLI 定位同仓 `shell/dist/AliasAgent.Desktop.exe` 并以 `--profile dev --background` 分离拉起，等待 `core.ping` 核验通过后完成建群与授权返回合法 JSON，且屏幕不弹出可见主窗口、CLI 退出后开发版继续在托盘常驻

### S-fb9123076d4723ae.5dd67c06f6d63ce5 未传 `--auto-start-background` 或端口身份冲突时不拉起进程

**`dev-group` 支持显式 `--auto-start-background` 后台拉起** · 主规格

- **WHEN** 目标端口未监听且未传 `--auto-start-background`，或目标端口已被不匹配的实例占用且传了 `--auto-start-background`
- **THEN** CLI 均直接返回连接/身份错误（退出码 `3`），不启动任何新进程也不干扰既有进程

### S-b61fc111d798777a.5c78fa49a869307f `--profile test` 拒绝后台拉起

**`dev-group` 支持显式 `--auto-start-background` 后台拉起** · 主规格

- **WHEN** 调用方对 `--profile test` 传入 `--auto-start-background`
- **THEN** CLI 以输入错误（退出码 `2`）拒绝，不启动任何新进程

### S-ebfb765a33b4bfa5.921de2887604dbd9 运行中与已结算的 `dev-group status` / `summary` 和 `group.task.get` 输出缓存命中与前缀变动指标

**纯 CLI 委托状态与汇总透出运行中与终态缓存命中率及前缀稳定性诊断** · 主规格

- **WHEN** 开发者或外部编程 Agent 在一次包含多步工具调用的委托执行中或完成后运行 `aliasagent --profile dev dev-group status` / `summary` 或 `call group.task.get`
- **THEN** 返回 JSON 的计量/诊断结构明确包含 `uncached_input_tokens`、`cache_read_input_tokens`、`cache_hit_ratio` 与 `prefix_changes`，并在存在缓存雪崩告警时包含 `cacheAnomaly` 详情

### S-0dab9916ee7764c4.1a793ba90971ab5a 纯 CLI `participant` 执行 `templates`、`create` 与 `archive`

**管理 CLI 与纯 CLI 受限参与者通道支持策略授权、软归档与独立建群** · 主规格

- **WHEN** 外部调用方设置 `ALIASAGENT_CALLER` 并依次调用 `aliasagent participant templates`、`aliasagent participant create` 与 `aliasagent participant archive`
- **THEN** CLI 经 `?chat=participant` 签名握手并输出合法 JSON 结果；传入未知动作或非法 JSON 在连接核心前返回退出码 `2`

### S-a8dcd98631625d95.ccee924aa2ae5e81 管理 CLI 离线目录、冻结契约与路由契约同步

**管理 CLI 与纯 CLI 受限参与者通道支持策略授权、软归档与独立建群** · 主规格

- **WHEN** 运行 `aliasagent methods`、查看 `aliasagent methods caller.policy.set` / `group.archive` / `group.restore` 及运行 `offline_discovery_matches_the_frozen_public_contract` 与 `route_contract` 单元测试
- **THEN** 新管理方法均在离线目录、冻结扩展清单、帮助与核心桌面路由表中双向一致，不破坏既有公共方法契约

### S-d45a7fed1777b381.dc40c4406c2e4389 通过纯 CLI 建群绑定共享片段并直达实窗核查

**纯 CLI 支持分层提示词诊断、群级片段绑定、工作区规则开关与素材库实窗直达** · 主规格

- **WHEN** 外部 Agent 运行 `aliasagent --profile dev dev-group open --group-fragment shared:<id>:1 ...`，并随后调用 `prompt.layers.inspect` 与 `workspace.show {"target":"promptLibrary"}`
- **THEN** 建群成功绑定该共享片段，`prompt.layers.inspect` 与 `group.view` 均返回对应的 L0–L4 分层元数据与 `promptLayersHash`，桌面实窗直接切换到场景素材库视图。

### S-41959951151aa86a.9946a081fb72637e 通过 `dev-group status` 发现卡顿成员步并经纯 CLI 跳过

**纯 CLI 暴露运行中成员重试进度与 `group.step.skip` 控制方法** · 主规格

- **WHEN** 开发群内某成员运行中持续执行或反复纠正，调用 `aliasagent --profile dev dev-group status` 后使用 `report.runningSteps` 返回的 `stepId` 调用 `aliasagent --profile dev call group.step.skip`
- **THEN** `dev-group status` 无需额外查 `group.list` 即可直接展示该成员的活跃 `stepId`、`memberName`、`correctionsUsed` 与 `elapsedMs`，`call group.step.skip` 立即跳过该步且不取消整个委托。

### S-066f99f19213b126.9ad3b7dd25feaad2 通过纯 CLI 读取草稿并写入模板与成员同伴备注

**纯 CLI 支持模板与成员同伴协作备注及只读草稿查询** · 主规格

- **WHEN** 开发者执行 `aliasagent call template.peerNotes.draft` 获取草稿后，人工审定并通过 `aliasagent call template.patch` 写入模板 `peerNotes`，或通过 `aliasagent call group.member.update` 设置成员 `overrides.peerNotes`
- **THEN** 草稿查询返回只读统计与建议文本且不落盘；保存后 `template.list` 与 `group.list` 返回对应生效值，传入空串可清除

### S-6825a10cf2f76092.ee06234d3edce7bb `dev-group status` 透传 `backgroundJobs` 并配合 `call group.job.kill` 止损

**纯 CLI 暴露运行中后台作业元数据与 `group.job.kill` 控制方法** · 主规格

- **WHEN** 群内存在在途后台命令时调用 `aliasagent --profile dev dev-group status`，随后使用其返回的 `jobId` 调用 `aliasagent --profile dev call group.job.kill`
- **THEN** `dev-group status` 顶层直接返回含 `jobId`、`kind`、`memberId`、`memberName`、`startedAt`、`elapsedMs`、`lastOutputAt`、`silentMs`、`stdoutBytes`、`stderrBytes`、`progressSeq`、`canKill` 的 `backgroundJobs`（零命令正文与输出正文），老核心缺省该字段时返回 `[]`；`call group.job.kill` 仅受理该后台命令终止而不取消整个委托或并发成员

### S-e854d90d0987afad.8c59f81705306700 离线导出当前环境的外部 Agent 提示词

**CLI 提供同源的外部 Agent 使用提示词导出** · 主规格

- **WHEN** 在核心未启动时运行 `aliasagent guide external-agent` 或 `aliasagent --profile dev guide external-agent --json`
- **THEN** 命令返回退出码 `0`，前者向 stdout 输出包含对应版本、目标环境调用命令、`dev-group` 工作流与 `feedback` 指引的纯文本提示词，后者输出含 `version`、`profile`、`cliCommand`、`repo`、`prompt` 的合法 JSON 对象

### S-d68edd04e65cdcf7.3a603b6e5bae56b8 管理 RPC 与 CLI 输出保持同源一致

**CLI 提供同源的外部 Agent 使用提示词导出** · 主规格

- **WHEN** 桌面端或管理 CLI 调用 `external.guide`
- **THEN** 返回的 `prompt` 与同环境 `aliasagent guide external-agent` 一致；该 RPC 仅限本机桌面/管理入口，受限 `?chat=participant` 与远程移动端不可调用

### S-e3821e4010c168f5.d268daf3ac45a5cf 未配置 GitHub Token 时生成脱敏预览与预填链接

**CLI 与核心提供统一的脱敏反馈及 GitHub Issue 提交能力** · 主规格

- **WHEN** 未配置 GitHub Token 时运行 `aliasagent feedback prepare` 或 `aliasagent feedback submit`
- **THEN** 输出结构化 JSON，包含脱敏 `markdown` 与指向 `https://github.com/A-RAVEN/AliaseAgent/issues/new?...` 的 `prefilledUrl`（超长正文自动截断 URL `body` 防止超限）；`submit` 返回 `submitted: false` 与 `reason: "github_token_not_configured"`，不发出无效网络请求

### S-771a4e4e7285d597.a441778a0161a96b 配置单仓 GitHub Token 后直接提交 Issue 并隔离凭据

**CLI 与核心提供统一的脱敏反馈及 GitHub Issue 提交能力** · 主规格

- **WHEN** 通过 `feedback.token.set` 或环境变量提供有效 GitHub Token 后调用 `feedback.submit` / `aliasagent feedback submit`
- **THEN** 向 GitHub REST API（`/repos/A-RAVEN/AliaseAgent/issues`）提交脱敏标题、正文与分类标签，返回 `{submitted: true, issueNumber, issueUrl, title, labels}`；`feedback.token.status` 仅返回 `configured: true` 而不回显 Token；`--dry-run` 仅返回预览而不发网络请求；Token 无效或权限不足时返回明确中文错误且不泄漏 Token

### S-76d7636d1f5a5ecc.674d0e52ac0cca6d 反馈正文来源参数非法或越权通道访问被拒绝

**CLI 与核心提供统一的脱敏反馈及 GitHub Issue 提交能力** · 主规格

- **WHEN** `feedback prepare|submit` 同时传入 `--body` 与 `--body-file`、传入空标题/空正文，或通过远程移动端 / `?chat=participant` 调用 `feedback.*` RPC
- **THEN** CLI 在联网前以退出码 `2` 拒绝；越权通道被核心拒绝且不触碰凭据或外部网络

### S-33aff923a0db6edd.baa6d97779c2f3ab 群链失败且存在未结单工单时通过 `--dry-run` 预览并一键续跑

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** 某开发群处于空闲/失败态且存在未结单工作，调用方先运行 `aliasagent dev-group resume --group <G> --dry-run`，再运行 `aliasagent dev-group resume --group <G> --caller-id <C>`
- **THEN** `--dry-run` 返回退出码 `0`、`dryRun: true`、`resumed: false` 及包含未结单工单 ID/标题/状态与上次链错误的 `prompt`，且不向群写入任何消息；正式运行发送该结构化续跑委托并等待终态，输出包含 `resumed: true`、`pendingWorkCount`、`requestId` 与标准委托回执

### S-97b6b3fbe174271c.caddec6951b34b3c 续跑后原前轮 open 工单仍未被认领结单时返回退出码 7

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** `dev-group resume` 针对原 `pendingWorks` 中的 `open` 工单 `W1` 发出新委托，新委托以 `completed` 收尾且新轮 `delivery.works` 为空，只读复核 `group.work.list` 显示 `W1` 仍为 `open`
- **THEN** CLI 写入 `incompleteWorks: true`、`unfinishedWorks`（含 `W1`）与 `hint`，向 stderr 输出提示并以退出码 `7` 退出

### S-82e5c4a1edc993c6.0e8156f52a411879 群链仍在运行中或存在在途后台作业时拒绝叠发续跑

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** 目标群 `chain.status == "running"`、存在活跃 `runningSteps` 或存在在途 `backgroundJobs`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出结构化拒绝诊断并提示改用 `dev-group wait` / `dev-group status`（或在途作业用 `group.job.kill`），绝不发送新的委托

### S-f2167916533704d9.e061a87f9ef51a1e 存在重启阻塞工单或待决直做操作时拒绝自动续跑并返回核销指引

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** 目标群全量 `works[]` 中存在 `restartBlocked == true` 或 `hasUnknownOperation == true` 的工单，或 `pendingDirectOperations` 非空，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 以退出码 `4` 向 stderr 输出阻塞清单与 `group.work.resolve` 核销提示，且不修改数据库或发送委托

### S-db6a289c62901c54.1676b0460679195d 仅存历史终态工单且无链错误时幂等返回

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** 目标群仅包含 `done` / `cancelled` / `withdrawn` / `rejected` / `failed` 终态工单、无 `chain.error` 且未传 `--note`，调用方运行 `aliasagent dev-group resume --group <G>`
- **THEN** CLI 返回退出码 `0`、`resumed: false`、`reason: "nothing_to_resume"`，不把历史终态工单误拼为续跑委托

### S-59da59122c57a266.27f01a08402f1586 离线帮助与外部 Agent 提示词同步包含 `dev-group resume`

**提供纯 CLI 一键续跑命令 `dev-group resume`** · 主规格

- **WHEN** 调用方运行 `aliasagent --help` 或 `aliasagent guide external-agent`
- **THEN** 输出中包含 `dev-group resume` 子命令与退出码 `7` 说明，且不包含任何 `mcp-server` 入口

### S-51a5cbe96e364403.dcad4f0eb81c025e 群主仅创建 open 工单未派活时返回退出码 7 与 unfinishedWorks

**`dev-group delegate-wait` 与 `dev-group wait` 检出未结单工单并返回独立退出码 `7`** · 主规格

- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 包含 `{"id":"W1","state":"open","title":"..."}`
- **THEN** CLI 以退出码 `7` 退出，stdout JSON 包含 `"status":"completed"`、`"incompleteWorks":true`、`"unfinishedWorks":[{"id":"W1","state":"open",...}]` 及 `"hint"`，stderr 输出一行未结单提示

### S-0eb729664e42e4b0.bf204ca5e3e776eb 全部工单已结单或纯问答无工单时保持退出码 0

**`dev-group delegate-wait` 与 `dev-group wait` 检出未结单工单并返回独立退出码 `7`** · 主规格

- **WHEN** `dev-group delegate-wait` 或 `dev-group wait` 收到的回执为 `status: "completed"` 且 `delivery.works` 为空或所有工单均为 `done`/`cancelled`/`withdrawn`/`rejected`/`failed`
- **THEN** CLI 以退出码 `0` 退出，stdout JSON 不包含 `incompleteWorks: true`

### S-a6f40232d8123b02.d1a8646a88c9cc73 缺项 Codex 模板套用 `:dev-owner` 保留真实 omittedTools 并输出修复指引

**`dev-group open` 对外部执行器模板缺工具套用 `rolePreset` 时提供如实沙箱桥接提示** · 主规格

- **WHEN** `dev-group open` 对 `providerKind: "codex"` 且未勾选部分预设工具的模板指定 `:dev-owner`
- **THEN** `overrides.toolsSubset` 仍严格等于模板与预设工具的交集，`appliedPresets` 保留真实 `omittedTools` 并附带 `providerKind: "codex"` 与沙箱桥接补勾 `hint`，同时 stderr 输出对应提示

### S-b1772dd06bb1cf84.59f62210646b856c 父 Job Object 允许 breakaway 时后台进程在作业关闭后继续存活

**Windows 下 `--auto-start-background` 优先脱离父 Job Object 并在受限时回退提示** · 主规格

- **WHEN** 在配置了 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK` 的 Windows Job Object 内经隔离测试子进程触发后台拉起逻辑，随后关闭该父 Job Object
- **THEN** 被拉起的后台进程脱离该测试作业并保持存活，不被连带终结

### S-879d745ed4a58353.2841f1bd469202bb 父 Job Object 禁止 breakaway 时回退启动并向 stderr 发出警告

**Windows 下 `--auto-start-background` 优先脱离父 Job Object 并在受限时回退提示** · 主规格

- **WHEN** 父 Windows Job Object 未授予 breakaway 权限导致带 `CREATE_BREAKAWAY_FROM_JOB` 的 `CreateProcessW` 返回 `ERROR_ACCESS_DENIED`
- **THEN** CLI 自动回退以常规后台标志成功拉起进程，并在 stderr 输出明确提示告知父环境限制

### S-da0f9211a02b49c3.aa905564a0451877 纯 CLI 持续监听与单次等待均按约定输出结构化 JSON

**纯 CLI 提供 `participant listen` 实时监听与 `caller.direct.open` 直聊房管理能力** · 主规格

- **WHEN** 外部 Agent 运行 `aliasagent participant listen` 或 `aliasagent participant listen --once --wait-ms 5000`
- **THEN** 持续模式在连接建立后保持在线并将到达的事件批次以单行 JSON（NDJSON）即时输出至 stdout；单次等待模式在收到首个事件批次或超时后输出单个 JSON 对象并以退出码 `0` 结束

### S-0d86d6316f99216f.40b73bd351a5451f 离线帮助与外部 Agent 提示词包含直聊与监听入口

**纯 CLI 提供 `participant listen` 实时监听与 `caller.direct.open` 直聊房管理能力** · 主规格

- **WHEN** 离线执行 `aliasagent --help`、`aliasagent guide external-agent` 或查询 `caller.direct.open` 帮助
- **THEN** 输出均包含 `participant listen` 与 `caller.direct.open` 的纯 CLI 用法，且不提及已移除的 `mcp-server`

### S-2744dfc82e85c864.d53f760aeed401be 纯 CLI 端到端创建、查看并安全回收隔离开发群

**`dev-group` 群级隔离工作区纯 CLI 创建、状态查询与回收** · 主规格

- **WHEN** 外部 Agent 运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --isolate git-worktree ...`，随后运行 `dev-group workspace-status --group <id>` 与 `dev-group workspace-reclaim --group <id>`
- **THEN** `dev-group open` 返回新群 ID、同级 Worktree 目录路径与新建分支名；`workspace-status` 返回准确的分支、领先提交与脏文件摘要；`workspace-reclaim` 在干净态成功移除 Worktree 并返回 `state: "reclaimed"`；缺失 `--workspace` 调用 `--isolate git-worktree` 时直接以退出码 `2` 报错。

### S-ebc266395bed8090.4aec156391f13ba0 纯 CLI 创建多职能统筹群并执行受控合并

**统筹群工作流与受控合并纯 CLI 支持** · 主规格

- **WHEN** 外部调用方运行 `aliasagent dev-group open --title "<t>" --workspace "<repo>" --allow-worktree-children --owner "统筹群主:<模板>:coordinator-owner" --member "规划员:<模板>:coordinator-planner" --member "审查员:<模板>:coordinator-reviewer" --member-writable-paths "规划员:rfc/**,docs/**"`，并在隔离子群提交改动后运行 `aliasagent dev-group workspace-merge --group <childId>`
- **THEN** 统筹群正确启用 `workspaceIsolationEnabled: true`，三名成员各自应用无 `run_command` 权限且「规划员」应用指定的 `writablePaths`（未传该选项时采用默认白名单）；`workspace-merge` 干净合入分支并返回 `merged: true` 与 `mergeCommit`，遇冲突时自动回滚主仓并返回冲突文件清单。

### S-7700effd373df111.5dbc59413ba106f8 外部 Agent 默认调用日常版 `core.shutdown` 被离线拦截，带显式开关与 dev 环境放行

**日常正式版 CLI 关停保护** · 主规格

- **WHEN** 分别执行 `aliasagent --profile daily call core.shutdown --empty`、`aliasagent call core.shutdown --empty`、`aliasagent --profile daily --allow-daily-shutdown call core.shutdown --empty` 与 `aliasagent --profile dev call core.shutdown --empty`
- **THEN** 前两者在连接核心前直接返回退出码 `2` 与清晰中文拒绝提示，不触碰运行中的日常正式版；后两者通过 CLI 入口校验并按既有核心礼停逻辑执行；`guide external-agent` 输出包含禁止外部 Agent 关闭/重启运行中实例的说明。

### S-8e4445136d5c49e6.ab0a47396eca8e88 经 Device Flow 短码完成授权且全程不暴露 `device_code` 或 `access_token`

**免 PAT 的 GitHub Device Flow 短码授权与本机 `gh` 凭据复用** · 主规格

- **WHEN** 客户端调用 `feedback.github.device.start` 后依次调用 `feedback.github.device.poll` 经历 `pending`、`slow_down` 最终收到 `authorized`（或中途调用 `feedback.github.device.cancel`）
- **THEN** `start` 仅返回 `flowId`、`userCode`、`verificationUri`、`expiresIn`、`interval`（不含 `device_code`）；`poll` 在授权成功后将令牌写入系统凭据管理器并返回 `{status: "authorized", configured: true, authSource: "device_flow"}`（不含 `access_token`）；随后 `feedback.token.status` 返回 `configured: true` 且 `authSource: "device_flow"`；取消/过期/拒绝态均清理内存状态且不写入凭据。

### S-1e8eb53870296412.c36a5c7012dfd4f7 本机 `gh` 一键导入与远程移动端权限隔离

**免 PAT 的 GitHub Device Flow 短码授权与本机 `gh` 凭据复用** · 主规格

- **WHEN** 本机用户调用 `feedback.github.importGh` 或 `aliasagent feedback auth import-gh`（含 `gh` 可用与不可用两类场景），另经远程配对移动端调用全部 `feedback.github.*` 方法
- **THEN** 本机 `gh` 已登录时静默导入令牌入系统凭据管理器并返回 `{imported: true, configured: true, authSource: "gh_cli"}`（不回显令牌、不拉起登录弹窗）；`gh` 未安装或未登录时返回清晰中文错误；远程移动端调用全部 `feedback.github.*` 方法一律被核心拒绝。

### S-817fe5293614c8b6.d32b065d5b07eddf 外部 Agent 按指南顺序执行建群与委托

**外部 Agent 协作指南标准示例包含调用者身份参数** · 主规格

- **WHEN** 外部 Agent 调用 `aliasagent guide external-agent`（无论 `--profile daily` 或 `--profile dev`）并照第 1 节命令示例执行建群、委托与续等
- **THEN** 指南以对应 `{cmd}` 展示 `caller.list`/`ALIASAGENT_CALLER` 说明以及 `open`/`delegate-wait`/`wait`/`resume` 的 `--caller-id` 参数，避免建出 `callerId: null` 的群或在首次 `delegate-wait` 触发退出码 `2`

### S-fe50709f76031e0c.e26edae151ff0d22 `dev-group open --workspace` 与后续 `delegate-wait` 不传 `--caller-id` 自动绑定专属身份

**`dev-group` 按工作区与目标群确定性自动解析专属调用者，`participant listen` 支持 `--takeover`** · 主规格

- **WHEN** 外部 Agent 在未设置 `ALIASAGENT_CALLER` 且未传 `--caller-id` 时，先后对 `RepoA` 执行 `dev-group open --workspace <RepoA>` 与 `dev-group delegate-wait --group <gid>`
- **THEN** `open` 自动调用 `caller.ensure` 为 `RepoA` 绑定专属 `callerId` 并授权入群（不再建出 `callerId: null` 的群），随后 `delegate-wait` 自动解析同一 `callerId` 成功委托；若另一项目传入 `RepoA` 的 `callerId` 去开 `RepoB` 的群，服务端在授权阶段即返回 `caller_workspace_mismatch`

### S-cf4043b5949f5bf1.3bff140a9d9a612c 非 TTY 子进程调用 `dev-group delegate-wait`/`wait`/`resume` 超时时精确返回退出码 `5` 且不输出等待进度提示

**`dev-group` 等待命令全链路遵守硬超时上限、非 TTY 静默等待进度提示并锁定超时退出码 `5`** · harden-child-preset-tools-and-delegate-timeout-exit (ADDED)

- **WHEN** 外部自动化程序以非 TTY 子进程方式运行 `aliasagent dev-group delegate-wait`、`dev-group wait` 与 `dev-group resume`（基于可续跑前置状态使新委托保持 `running`），且委托在 `--timeout-ms` 内保持 `running` 或回执慢响应超时
- **THEN** 三个命令均在 `--timeout-ms` 截止期附近结束，操作系统退出码均为 `5`，stdout 为合法 JSON 且含 `"timedOut": true`，且 stderr 不输出等待进度提示
