# 核心、网关、存储与协作实测手册

**禁止另采对话数据。** 直接查原群和成员的真实上下文、原调用、原返回、授权及送达。禁止额外监听、轮询抓取上下文、导出正文、复制数据库、另存快照或采集脚本。截图只验界面。本文为测试定义，尚无本轮成绩。

## 使用方法

基线为 `7d169ba`。下表每行一个稳定编号。同一行列出的每种模式、动作和反例分别记结果，在编号后追加动作名。可共用一次真实操作，但不能用一个成功分支抵扣另一分支或其他提供方。最终版本新增的 RPC、工具、配置或后台路径必须先在本手册补行。入口集合同时包括 [CLI 路由](../../rust/core-host/src/bin/aliasagent/methods.json)、[组合命令](../../rust/core-host/src/bin/aliasagent/route_contract.rs)、[受限连接及窗口专用通道](../../rust/core-host/src/native/rpc.rs) 和下列无独立 RPC 的自动行为。

- **本机**只使用 `E:/Projects/AliasAgent/shell/dist/AliasAgent.Desktop.exe`、同仓核心、CLI、Web 和 `%USERPROFILE%/.aliasagent-dev`。先核实路径、配置、端口归属、加载制品和唯一开发窗口。正式版不操作。依 [项目测试规范](../TESTING.md) 接收启动告警、保留用户实例。不得运行副本。只用产品 CLI，不能用界面自动化代替缺少的入口。
- **真实**要求获准的已有服务、相应模型和能力，无需登录或触发用户操作。先查目录及有效设置，只用本轮创建的群、场景、模板和测试资源。涉及全局配置写入、费用、外发、外部身份或重启时，必须具备相应授权和安全前提。缺少条件就记录该分支未验及具体影响，继续独立路径。不得把限制变成新登录、设备或破坏性操作任务，不计成功。故障注入、受控模拟和纯协议测试分栏记录。
- **输入**用同仓 `aliasagent.exe --profile dev --port <已核实的开发端口> methods <方法名>` 查看本版的完整字段。将 UTF-8 JSON 对象通过标准输入送入同前缀的 `call <方法名>`，无参用 `--empty`。预备只读样本为本仓 `README.md` 和 `AGENTS.md`，工作区选本仓。查询权限相关的试验应使用新建且对照成员完全同权的群，随后只改变被测条件。不得通过直接修改数据库或注入回复建立前置。
- **对象**在 CLI 输出中取得实际标识。`G` 为群，兼作 `sessionId`；`O/A/B` 为群主和两个成员，使用各自 `memberId`；`K` 为本次自定且唯一的 `clientSendId`，仅验证原请求幂等时复用；`W` 是核心返回的工作编号。所属群、子群和外部参与的身份不能互换。所有示例文字仅作测试材料，不作为生产条件。
- **一次发送**通过 `group.send {groupId:G,text:题面,clientSendId:K}`，点名另加 `speaker`。用 `task status --group G --send-id K` 或 `task wait --group G --send-id K` 核对终态。按 `group.view {groupId:G,memberId:A}` 查每位相关成员的对应请求，`message.query {sessionId:G,pageSize:50,privateMemberId:A}` 查原调用与结果，公开投递另用 `publicOnly:true`。用 `group.task.get {groupId:G,clientSendId:K}`、`group.work.get {groupId:G,id:W}`、`context.usage.list {sessionId:G,memberId:A}` 交叉核对，不能将当前目录倒推到历史请求。
- **评分**在实际模型发起目标动作后判断程序响应。模型没有选择目标动作时记该路径未触发，不能记通过或推断程序已拒绝。题面要求的实际交付缺失则判本次交付失败。模型实验先做题面与验收标准双人独立审查。每次只记编号、构建、原群/步骤/请求/调用定位、结果和限制，不复制原文。权限越界、缺失原件、重放副作用、跨群串联、结论无证均判失败。重测产生的群和原件须留在开发版。

### 可直接代入的参数

以下各行是一项独立操作的标准输入模板，按顺序替换尖括号。实际操作前仍须按上面的规则核实授权和题面，每次只执行所选操作。未指定 `speaker` 的示例用于自动路由。新建单人成员时省略 `members`。模型、服务商、模板和角色名从本次已获准的目录中选取。

| 方法 | 标准输入 |
|---|---|
| `template.derive` | `{"source":"<原模板>","name":"<本轮新名>","changes":{"compactionThresholdPercent":1,"compactionWaitThresholdPercent":75}}` |
| `group.create` | `{"clientRequestId":"<新建键>","title":"<本轮唯一群名>","workspace":"E:/Projects/AliasAgent","owner":{"name":"林","templateName":"<模板>"},"members":[{"name":"周","templateName":"<模板>"},{"name":"许","templateName":"<模板>"}],"reactionsEnabled":true,"parallelEnabled":true}` |
| `group.send` | `{"groupId":"<G>","clientSendId":"<K>","text":"<已审题面>"}` |
| `group.view` | `{"groupId":"<G>","memberId":"<A>"}` |
| `message.query` | `{"sessionId":"<G>","privateMemberId":"<A>","anchor":"tail","pageSize":50}` |
| `context.history` | `{"sessionId":"<G>","memberId":"<A>","clientSendId":"<K>"}` 在本机逐页查事件。指定 `eventSeq` 查原件，按 `nextOffset` 继续同一条，`ordinal` 为请求内顺序。不得另存、导出或轮询采集。单独用 `view=summaries` 或 `view=revisions` 查看摘要和修订。 |
| `context.detail` | `{"sessionId":"<G>","memberId":"<A>","capturedAt":"<原请求时间>"}`。可按当次时间回看，`group.view` 另支持 `attemptId`。旧版缺失历史按 C28 登记。 |
| `group.task.get` | `{"groupId":"<G>","clientSendId":"<K>"}` |
| `group.work.get` | `{"groupId":"<G>","id":"<W>"}` |
| `group.child.create` | `{"parentGroupId":"<G>","sourceMemberId":"<A>","clientRequestId":"<新建键>","title":"<本轮子群名>","ownerKind":"internal","members":[{"name":"复核","templateName":"<模板>"}]}` |
| `context.retention.set` | `{"sessionId":"<G>","memberId":"<A>","messageId":"<消息ID>","contentVersion":"<内容版本>","expectedVersion":0,"retained":true}`。版本号以本次 get 返回为准。 |
| `context.source.read` | `{"sessionId":"<G>","memberId":"<A>","sourceRef":"<该成员此次可见的引用>"}` |

百分比、页大小和成员名是示例值。压缩测试按目录中的真实窗口、获准素材和成本判断可达性。A/B/C1/C2 以[固定题面](../../openspec/changes/simplify-group-tools-from-chat-evidence/acceptance-prompts.md)中各自的引文为准。使用本仓现有的 `Docs/user-guide/group-chat.md`、`tools-file.md`、`tools-command.md`，同一工作区内使用题面指定相对路径。旧报告所列的个人临时目录不是重测依赖。

## C01–C16 本机、配置及模板

起点为 [核心启动](../../rust/core-host/src/native/mod.rs)、[网关](../../rust/core-host/src/gateway.rs)、[配置](../../rust/core-host/src/native/store/config.rs)、[模板可写字段](../../rust/core-host/src/native/store/template_fields.json)、[场景库](../../rust/core-host/src/native/store/prompts.rs)。下列配置写操作只对明确可写的测试对象进行。记录缺项，禁止覆盖已有凭据、删除被用户使用的配置或切换数据根。

| 编号 | 前提与操作 | 核对终点与反例 |
|---|---|---|
| C01 | 唯一开发版运行。核对启动身份和 `core.ping`，再用 CLI 查 `methods` 和单方法。 | 核心、壳、数据根、协议和监听 PID 对应。方法说明无需执行操作，不把接口存在当作调用成功。 |
| C02 | 本机 CLI 分别输入非法 JSON、空对象缺必填、已核实无人监听的本地端口、真实只读调用。 | 输入错误、核心方法错误、连接错误、成功分别返回 2、4、3、0。诊断走 stderr，正常结果是单个 JSON；禁止误连日常环境。 |
| C03 | 一组正常请求内并行读群列表、分页历史和 ping，切回原群。 | 按请求 ID 还原，无错绑、遗漏、卡住控制请求或乱序污染。无效 JSON-RPC、二进制错误帧、断线和队列故障另走传输协议回归。 |
| C04 | 经允许正常重启唯一开发版后读回群、配置、任务、摘要和附件，检查后台恢复。 | 同数据根重启无需补写或重发；历史与待处理副作用可辨。关机路径只在本轮允许的正常收尾检查，不强杀用户进程。 |
| C05 | `config.get`、`template.list` 对照提供方目录、工具组、默认目标和缺省值。 | 传输不暴露凭据，缺省、显式关闭和失效项可区分。旧模板具备产品约定的默认音视频和跨群能力。 |
| C06 | 仅对既有获准的网关执行 `provider.probe`，核对模型发现、文本/图像/音视频模态、上下文和输出限额。 | 目录和实际模板解析能追到同一目标。不可用时明确指出服务，禁止静默替换模型。未授权的新地址探测 `provider.probeFetch` 不代取密钥。 |
| C07 | 有获准独立供应商配置才用 `config.save` 核对新增、同名冲突、局部更新与刷新。 | `addOnly` 不覆盖同名项，失败不使原配置失效；重读不能丢未改字段或暴露密钥。手机和桌面写入范围分别判。 |
| C08 | 有专用全局设置范围时分别检查 `profile.save` 合法头像、空串清除、失效路径，`command.setGrace` 合法与非法 `graceMs`。 | 头像变化保留用户身份，不可用值被拒。命令停止宽限按生效配置执行；测试结束恢复本轮改前非敏感值。 |
| C09 | `template.save` 新建获准网关模板，配多行系统词、工具和模型。依次 `template.patch`、`template.derive`，查询 `template.list`。 | 未改字段原样保留，派生模板独立。重名、错类型、未知字段、无效目标拒绝且不写半份配置。 |
| C10 | 对派生模板逐项验证 `tools`、`toolOverrides`、`inputModalities`、思考强度、上下文窗口、两个百分比、头像及媒体默认目标。 | 逐字段对照省略、合法、空值/清除、非法的读回和该成员真实请求；组覆盖 true/false/null 区分开启、关闭、继承，不能只看勾选。 |
| C11 | 新建两份模板。一份供本轮新群使用，一份未引用。仅对后者 `template.delete`，核对引用保护规则。 | 删除对象正确，其他模板和旧群快照不变。禁止删除用户模板。 |
| C12 | `scene.create`、`scene.list` 后对同场景用 `prompt.save` 分别保存 role 和 fragment，`prompt.search`、`prompt.read` 指定修订。 | 同场景可查，错误场景或类型不能混入。以旧修订编辑应冲突，原修订不被覆盖。 |
| C13 | 对本轮素材 `prompt.publish` 同修订两次，另建新修订，再 `prompt.archive` 本轮素材。 | 同修订只产生一个共享来源，已用旧版可追溯；归档后不再供新组合选择。 |
| C14 | `prompt.preview` 组合场景、角色、多个有序片段、模板词和工具；用该模板建群再查 `prompt.snapshot`。 | 核对成员实际注入次序与版本。重复引用、错误类别、过期素材拒绝。换模板和后续素材改动不改写已发请求。 |
| C15 | `compactionStyle.save` 建风格，模板按名引用；经 `originalName` 改名、编辑，再删除本轮风格。 | `affectedTemplates` 和实际引用相符。删除后引用解除且要求转入使用者设置，其他风格不重置，历史摘要不改写。 |
| C16 | 模板分别选独立整理模型、继承、通用整理要求、L1/L2 专用要求，检查冲突与无效依赖。 | 正确请求带对应层配置、独立预算和计量。无效引用明确提示，不能无声改用别的付费服务。已完成段不重算。 |

## C17–C33 群、会话与历史

依据 [会话](../../rust/core-host/src/native/store/sessions.rs)、[成员](../../rust/core-host/src/native/store/members.rs)、[迁移](../../rust/core-host/src/native/store/database.rs)、[消息查询](../../rust/core-host/src/native/store/messages.rs)、[阅读](../../rust/core-host/src/native/chat/brief.rs)。

| 编号 | 前提与操作 | 核对终点与反例 |
|---|---|---|
| C17 | 用 `group.create` 指定 `owner:{name,templateName}` 和不同名的 `members`，传唯一 `clientRequestId`。重复原键原参，`group.create.status` 读回，再以同键改成员。 | 只建一个群，原回执一致，冲突被拒。空群主、重复名、无效模板与普通创建夹带父群字段都不产生半成品。 |
| C18 | `session.create` 用 `agentType` 建单成员群，对照 `session.list` 与 `group.list`。以 `agent.send` 请求简短回复并查 `send.status`。 | 兼容入口与群身份一致，消息只落一次。多成员不允许兼容接口猜测唯一成员。 |
| C19 | `session.rename` 后用 `session.switchTemplate` 指定唯一成员的 `expectedMemberId`，再传陈旧身份。配合 `session.imageCapability` 核对模板。 | 标题和配置持久，原对话仍归原人。陈旧目标不改配置；多成员必须明确改具体成员。 |
| C20 | 用 `workspace.listDirs` 看默认、盘符和本仓目录。分别经 `session.setWorkspace`、`group.setWorkspace` 在两个可读目录间切换，取相对路径再取目录外的已授权绝对路径。 | 工作目录决定相对解析，不是通用文件读写边界。错误目录不覆盖当前值；相邻群的路径不变化。 |
| C21 | `group.update` 只改 `commonNotes`，在一次进行中和结束后分别读成员下一请求；再清空本轮公告。 | 已送请求不变，后续成员和新成员按生效时刻读到公告；清空只影响以后。与成员私有说明和模板快照分开。 |
| C22 | `group.member.add` 新成员，在加入前后各有一条独特公开消息和其他成员私有记录。 | 实际请求只含授权范围。加入前历史及他人私有信息不泄漏。失败邀请不创建成员历史。 |
| C23 | `group.member.update` 改显示名、模板、工具子集、追加提示、推理强度，分别测 `clearOverrides` 与陈旧 `expectedRevision`。 | 成员 ID 稳定，新权限与有效范围从下一请求核实。配置代次切换不继承旧执行许可，不清空历史摘要或冒用新名解释往事。 |
| C24 | `group.update` 转交群主、`group.member.remove` 移除普通成员并尝试移除唯一群主，另建同名成员。 | 只能留下合法群主。旧成员只读且历史不删；新 ID 不继承旧私有数据、线程、授权和外部参与。 |
| C25 | 用 `group.update` 分别切换反应、并行与轮数设置，空闲与繁忙时核对结果。 | 读回有效值与实际调度一致。禁止把已废弃限制恢复为隐藏上限。繁忙时拒绝的更新不得悄悄生效。 |
| C26 | `message.query` 分别从尾、前页、锚点、游标和紧凑视图读取同一有长消息和工具活动的群。 | 按序号/稳定 ID 前后衔接，无重漏。公开、指定成员、`omitActivity` 与 `presentationFor` 只改变授权展示，不损原件。 |
| C27 | 长文本含中文、表情、换行，按 `bytePaging`、`version`、`offset` 读页。用原记录的 `toolCallId`、`detailRef` 查询 `tool.detail`，再错配群。 | 字节边界正确，原件含尾部。陈旧引用、越权群均拒绝。预览和分页不是完整响应证明。 |
| C28 | 发送含多段文本、附件与引用的对话，查 `group.view`、`context.history`、`context.detail`、`context.usage.list`，切群、重启后再按原请求查。 | 逐请求还原全部实际输入与输出，不把最新一份、压缩后重建或别群快照冒充历史。空、加载、旧版缺失和失败可区分。 |
| C29 | 旧版本升级只在原地允许的正常升级中查历史单聊、群、旧附件、子运行、成员归属、摘要、已移除成员。 | 与升级前同一原群的标识和可访问性一致。未保存的字段显示历史缺口、不补造。无可用旧版本样本则如实记范围，禁止造库或回滚。 |
| C30 | 对自己新建的空测试结构核对删除保护。含子群、外部群主或在途工作时检查界面和只读关系。 | 不发可能删除真实聊天的探测请求。实际 `group.delete`、`session.delete` 及清空级联仅记录产品范围，用户本人专属操作不能由 Agent 执行。 |
| C31 | `group.reading` 用 `state/preview/mode` 检查阅读偏好，浏览同一次公开交付和折叠过程。 | 默认正文只出现一次，展开仍可追作者、引用与工作事件；偏好不改变模型输入或工作权限。 |
| C32 | 阅读摘要已有独立获准服务时检查 `enable/get/generate/disable`，按同次 `clientSendId` 和 `seq` 查结果。 | 核对服务、授权、公开范围、费用与缓存，不混入成员 L1/L2。未获授权仅查状态和阻断，不请求授权、不外发。 |
| C33 | 如确有系统未完成的阅读生成，按原交付检查 `retry`；权限、目标或版本变化再查原结果。 | 已完整生成的同一内容不重新付费生成。未完成、失败和原文可辨。旧结果不越权，不冒充当前版。 |

## C34–C54 发言、任务和后台执行

在 C17 新群使用现有网关，允许只读命令和文件读取。按[四组固定题面](../../openspec/changes/simplify-group-tools-from-chat-evidence/acceptance-prompts.md)、[判据](../../openspec/changes/simplify-group-tools-from-chat-evidence/acceptance.md)和[派工契约冲突说明](../../openspec/changes/simplify-group-tools-from-chat-evidence/overlap.md)执行指定场景，其余动作按下表。实际入口包括 [发言队列](../../rust/core-host/src/native/chat/speech.rs)、[角色工具](../../rust/core-host/src/native/chat/work/surface.rs)、[派工](../../rust/core-host/src/native/chat/work/dispatch.rs)、[工作操作](../../rust/core-host/src/native/chat/work.rs)、[作业通知](../../rust/core-host/src/native/chat/group/commands.rs)。历史的提交审核制不得替代本版负责人持续持有的路径。

| 编号 | 前提与操作 | 核对终点与反例 |
|---|---|---|
| C34 | 单成员群发“只回复仓库名”，再要求实际读 README 首行。对照多人群的同样请求。 | 普通回答不强制派工；符合条件的单人直接工具有实际执行凭据，不制造公开派工流程。多人、外部委托、非自动准入工具不能复用直接许可。 |
| C35 | 分别以 `speaker`、精确 @、不点名消息触发，另测已移除者、同名前缀和无效身份。 | `group.chain`、成员请求和公开作者对应。点名不越权；群主 `group_route` 选空、选单人、选多人均与实际接话一致。 |
| C36 | 一条只需个别成员回答的问题，核对其他人的 `group_react` 发言、明确沉默及程序无须响应分支。 | 分开核对实际工具参数、自然结束、程序状态和公开消息。正常空闲收敛；不把沉默判失败，不把失败掩成正常沉默。 |
| C37 | 在较长回复中再送一条新问题，分别用串行和并行设置。 | 每条用户消息有独立序号。核对哪些请求已起跑、哪些轮次读到新消息、重复投递与收尾；不得把同伴私有调用加入公开上下文。 |
| C38 | 让后台成员按需用 `group_read` 接收公开新信息，再读一次；有足量历史时检查跨页行为。 | 只读增量可见消息，顺序、游标与作者一致，批量限制不能吞掉下一页。查工作与读消息的合法组合不被误拒。 |
| C39 | 要求成员使用 `group_send` 先报实质进展再继续，后台排队场景检查 `send/update/withdraw` 和其他成员同时发言。 | 前台立即、后台按顺序发布。仅本人本轮待发稿可改/撤，原稿版本可查。撤回不发表，更新不重复，已发消息不回写。 |
| C40 | 同一 `K` 发送相同请求后查回执，另用不同正文复用该键。 | 同键不重复调用或重复插入；冲突有明确结果，原操作仍可追查。任务状态、调度步骤与工作记录不能互相代替。 |
| C41 | `task status` 及 `task wait` 对已完成、执行中、未知发送分别使用；已有长任务时给短等待参数。 | 已完成退出 0，等待到限退出 5 且不取消任务，失败、提前停止或证据不足退出 6。未知不冒充完成。 |
| C42 | 运行中用 `agent.cancel`。真实可恢复失败时以 `group.chain` 按 `canRetry/canEnd` 选择 `group.step.retry/end`，再用陈旧 `stepId/attemptId`。 | 停止后无迟到副作用；失败与取消不同。只对当前步骤生效，已有工具效果不重放，旧记录保留。未遇故障时只做协议分支。 |
| C43 | 以普通成员提议，两项分别由群主同意与拒绝。核对 `group_work` 的 `propose/approve/reject/list` 和 `history:true`。 | 同意项可认领，拒绝项无执行权限。非群主不能批准或发布，已结束历史可定位。 |
| C44 | 群主分别发布单项、批量和有指定接手人的工作，查看 `inviteMember` 及交接通知；检查混合发布与非法对象的错误回执。 | 同一轮可连续发布；拒绝无残项，纠正只补该次请求，不吞独立新项。同名、改名、失效邀请不误派，不把通知当认领。 |
| C45 | 同一项由两人争领，另测一人持有两项，群主本轮发布后自领及下一轮自领。 | 一项同一时刻只有一个负责人，每人只持有一项；群主同轮发布与认领互斥，不阻止其他成员认领。带附言的 `claim` 仅成功后发布并交出前台。 |
| C46 | 固定场景 A，分派两项互不依赖的只读实测。 | 分别验证发布、认领、本次执行许可、真实命令结果、起止时间重叠、独立交付、群主完成。聊天同时出现不证明后台并行。重复总结另判。 |
| C47 | 固定场景 B，第二轮继续第一次工作。另对照只选成员接话、明确指定 `continueWork`。 | 任务和认领连续，接话不直接授权；显式继续的当前版本有新执行记录，原始结果不能冒充本次实测，交付必须确已送达。 |
| C48 | 固定场景 C1，原负责人 `release` 后换人接手。 | 原任务回到可领，旧授权撤销。新成员使用本人许可完成剩余实测；知道命令、可以调用、实际调用、发出结果四件事分别查证。 |
| C49 | 固定场景 C2，群主在原作业运行时 `withdraw`；另核对空闲待领项撤回、群主 `complete`。 | 终态与撤权、在途作业实际停止、已发生效果和点名答复分别可查。未起跑不能算在途撤回；旧令牌不能恢复。 |
| C50 | `group.work.list` 对全群和单次 K 列工作与直接操作；`group.work.get` 读每个 W 的所有执行和版本。 | 原始发布描述、认领者、执行许可、调用结果、交付和关闭者能串联。群主标完成不能充当真实结果证据，未知效果不能判成功。 |
| C51 | 对本轮受控运行工作用 `group.work.cancel` 停许可，再用相同 `requestId` 查幂等。只对确认无待核事项的测试工作验证 `resolve` 拒绝。 | 停执行与撤任务分开，操作不重复。真实未知效果须先核清才允许操作者处理，禁止为通过测试把未知改成功。 |
| C52 | `group.work.policy` 查看、缩紧 `exemptions`、试新增不允许项、设 null 恢复继承；有获准的专用 MCP 绑定才核对 `group.work.trust`。 | 逐次核对有效目录和实际执行授权。无效绑定拒绝；信任为应用范围，不能擅改用户服务。服务换代不借用旧授权。 |
| C53 | 普通工具失败、权限拒绝、辅助尝试失败后取得主要结果，分别核对后续模型请求及最终答复。 | 按工具 ID 收到原返回，未执行不伪造成功，已恢复故障不污染最终状态。主要交付缺失时明确失败，收起过程仍能追查。 |
| C54 | 成员启动有结束条件的后台命令，另在获准视频服务运行时查后台通知；在同群交错两项。 | 释放前台后保留工作约束。私有通知只送对应人、仅送一次，已送达才确认。运行、取消、完成与后续唤醒记录独立，不重发命令或生成请求。 |

## C55–C68 父子群、独立参与和外部执行器

入口为 [群关系](../../rust/core-host/src/native/store/cross.rs)、[跨群工具](../../rust/core-host/src/native/chat/cross.rs)、[唤醒](../../rust/core-host/src/native/chat/participation.rs)、[独立调用者](../../rust/core-host/src/native/chat/independent.rs)、[外部运行时](../../rust/core-host/src/native/chat/external.rs)。独立调用者与群内外部执行器分开计。调用者需已有获准身份；只在本轮有明确委派权限的本地测试群开展跨群发言。

| 编号 | 前提与操作 | 核对终点与反例 |
|---|---|---|
| C55 | `group.child.create` 给普通来源成员建子群，分别指定 `ownerKind:internal/external`，测试重名、缺省名和原键重试。 | 内部由首位本地成员持有，外部由来源身份持有。至少一个本地成员且 ID 独立。自动命名避开创建者及同名，失败不留半群。 |
| C56 | 让普通成员实际调用 `group_create_child` 创建子群，再由该成员布置一项读取仓库说明的工作。 | 来源成员的创建许可、目标群主、任务授予和目标成员真实执行逐项可查。只用管理员 RPC 建群不能证明本路径。 |
| C57 | 对合法闲置子群用 `group.parent.set` 指定旧父和新父，再解除。试错误旧父、自环、后代环。 | 关系和树同步，拒绝项无写入。关系不自动授予历史、群主或对方工具。 |
| C58 | `group.participant.grant` 按来源群及成员分别给只读、可发言和可委托，之后 `revoke`。 | 逐项验证 `group_external_read/send` 的允许与拒绝，加入前与私有记录不可越权；撤权后旧游标失效，来源成员名和头像归属稳定。 |
| C59 | `group.owner.transfer` 带预期原群主在内部、外部之间转移，试陈旧原群主、未授权参与者和在途工作。 | 换任后工具按新角色分配。原群主不能凭旧身份继续决定，不能撤销仍任群主的关系。 |
| C60 | 在工作内请求子群回复、普通公开发言、定向追问，按来源 `group.delegation.get` 查回执，核对 `group_external_decide`。 | 只发言不启动模型。委托关联目标工作与回执，决定者限真实有效的授权身份。来源撤权不代替目标工作结案。 |
| C61 | 子群点名来源外部成员，或其请求结束，分别在来源成员空闲和忙碌时核对提醒。 | 提醒只到来源实例，普通消息不误唤醒；重复回执不再投递。查实际发送请求中的通知、后续公开动作和费用，不能由前端提示推断送达。 |
| C62 | 用已获准的专用调用者执行本机 `caller.list`、受限 `participant whoami`。新身份的 `caller.register/revoke` 仅限本轮明确获准的独立测试注册。 | 受限身份只列自己的群，不能调用管理员调度。登记与群授权独立，撤销只针对指定测试身份，不触及用户凭据。 |
| C63 | 以 `callerId` 授予根群权限，从独立 CLI `participant read/post` 使用群名、群 ID、同名歧义和错误绑定。 | 公开作者为该独立参与者，非用户。仅发言不派工、不计模型费用。同名须消歧，读权限不等于发言权。 |
| C64 | `participant delegate/receipt` 用原键原文、原键改文、`previousRequestId` 追问。按操作一次性查 `participant events`，禁止独立订阅。 | 原键只取原回执，改文拒绝，追问独立关联。事件游标按参与身份隔离，不包含私有正文；失效关系不能继续读。 |
| C65 | `template.list` 打开 `includeLocalCodex/includeLocalAntigravity`。Codex 只查 `codex.auth.status`。 | 区分目标发现、账号状态、目录可用和实际执行。不能借用日常登录。缺目标时记录具体不可验范围，不发起登录。 |
| C66 | 已授权 Codex 成员发两轮相关对话，跨获准的正常重启再接续，并在混合群转让角色。 | 原生线程和应用消息按成员及数据根隔离，不重复注入旧消息。核对工具桥、发言、计量、取消和换任后第一轮。旧线程迁移仅已有可验证归属时核对，不能替用户归档。 |
| C67 | 已授权 Antigravity 成员分别走单人、混合成员、群主接话和中止，查 ACP 恢复、图片及工具桥。 | 启动配置贯穿事件、输出和投递，连接失败与授权拒绝分开。服务未提供内容不得拼成模型原生上下文。其他外部提供方按实际登记分别核实，不将别名重复当作独立协议。 |
| C68 | 现有外部成员受阻后答复、原线程不可用或工具目录换代时查可核实的恢复路径。 | 不重放已开始的工具，不泄漏桥接地址或其他身份信息；线程不可见不能显示成从未发生。不得人为注销或破坏现有线程来触发。 |

## C69–C90 模型、记忆、完整性与容量

入口为 [模型请求](../../rust/core-host/src/native/chat/model.rs)、[历史投影](../../rust/core-host/src/native/chat/model/projection.rs)、[摘要生成](../../rust/core-host/src/native/chat/fold/summaries.rs)、[分层规划](../../rust/core-host/src/compaction_plan.rs)、[计量校准](../../rust/core-host/src/native/chat/usage/forecast.rs)、[原文追溯](../../rust/core-host/src/native/chat/recall.rs)。下表按新历史契约判定，旧规格允许重启空白、重生成、移除最老 L2 的条款不再作为正确结果。

**准备一次可复用的真实对话。** 用本轮专属派生模板保留真实目录模型窗口，按获准成本选合法的低压缩阈值和更高等待阈值。让 A 依次审阅本仓 README 的使用说明、AGENTS 的验证要求、Docs/TESTING 的取证限制，各次提出不同问题并要求引用实际文件内容。加入一次独立的修改要求以及一位不同身份的成员作为对照。按预算与现有用量预先确定有独立业务含义的后续素材和结束条件。禁止循环灌水、伪造窗口、修改历史、重复发送求命中。若可用材料和成本不足以形成真实 L2，明确该层未验，不能用合成记录抵扣。压缩边界和异常分支另以受控组件回归核定。

| 编号 | 前提与操作 | 核对终点与反例 |
|---|---|---|
| C69 | 同一目标分别检查普通请求、工具续轮、被拒后的纠正请求及另有视觉委托时的请求。 | 每次按实际尝试核对模型、系统词、工具顺序、权限、消息、参数、出站时间、输入/缓存/输出与结束理由。未出站、上传中断、服务拒绝和正常结束逐项区分。 |
| C70 | 使用支持思考的已有模型，比较模板自动档、生效强度、成员明确关闭。发含工具和最终答复的请求。 | 提供方实际返回的每一块、签名、文本、调用和停止事件按实际顺序可读。服务未返回的内部内容不伪造，最后一次发言的返回不因公开投递丢失。 |
| C71 | 输入含中文、空行、缩进、表情、转义和尾空格的有效问题。分别检查原输入、出站序列、流片段、结构化结果和当前展示。 | 从原群逐步核对原件保真，清晰区分格式化、换行转换和呈现版本；不靠解析后 JSON 相等代替字节一致。字节级输入与生产写回差异另由协议用例验证。 |
| C72 | 一轮请求两个可并行的只读操作，再真实执行一项有顺序依赖的只读操作。 | 每次调用 ID 匹配，实际启动与完成顺序可查；返给模型的结果按协议配对，不重复、不拆轮。仅据时间相近不能认定并行。 |
| C73 | 使用能产生长输出的获准只读原料，核对 `read_tool_result` 续取、工具详情和模型当次收到的页。 | 原件保留，页面边界及引用可追；续取不重跑。过期、跨成员和错误偏移不泄漏原文。缓存淘汰不能删除历史原件。 |
| C74 | 对读图、视频、音频、文件附件及模型选择的区间分别查原件与发送形式，重启后复查。 | 区分原附件、抽帧、转换后内容、实际发送及后续不重发的记录；不能用当前路径内容替代历史版本。 |
| C75 | 同一群从含一项工具至多轮的请求查 `context.usage.list`，分别按发送、运行、尝试及分页定位。 | 每次尝试独立，缓存没有重复加总。失败、取消、未报告计量、零计量可辨。比较实测与估算，窗口占用、费用、预留分开。 |
| C76 | 连续纯文本工具轮和目标、角色、目录、授权、媒体或摘要发生变化的轮次各查预算。 | 只在有可验证依据的相同范围复用。当前 `messages.prefix.shadow.v2` 为影子比较，不能声称已启用校准或影响准入。缺证时检查回退理由。 |
| C77 | 派生模板分别保存有效阈值、缺省、越界新值，读回后发真实有效请求。 | 批量和等待阈值独立，前者按原料 token，后者按实际投影；非法新输入拒绝，旧非法值的独立回退只用已有样本或协议回归。 |
| C78 | 对比未达批量、达到可折叠量后空闲、低于等待线继续发送及确需等待同一压缩的时刻。 | 背景工作和前台等待分开。阈值未超过不提前折叠；同一段最多一个在途生成，前台不重复请求。时间线须有各自决定和实际发送依据。 |
| C79 | 首次 L1 生成，核对主题边界选择、参考来源、成员专属视角和最新工具轮。 | 选段与摘要分开可查，参考不扩大覆盖；不拆工具轮、不混其他成员私有块。旧段、最新段各出现一次。 |
| C80 | 多个 L1 跨轮累计到阈值后查 L2 的输入和依赖；检查中间有未压缩原文的情况。 | 只合并同成员真正连续、未被合并的 L1。不能跨可见缺口，不能把 L2 再送去生成 L2。旧 L1、原文及生成过程全部可读。 |
| C81 | 同一完成段后追加新消息、改名、换模板/风格、重启、切换可见授权后回看。 | L1/L2 均未被重算、覆盖或删除。历史身份与现名可区分；授权收紧后不能继续向模型提供越权内容，禁止通过重切范围重做。 |
| C82 | 完整输出无压缩收益、等长、身份不可解析、用户取消、未确认完成等分支分别核对历史和后续生成。 | 按可用原文或可信下层表示回退。保留每个候选及未采纳原因，不能把完整结果或未知终态标成系统故障重试。 |
| C83 | 仅在存在系统故障且能证明该部分未完成时，核对恢复。对照已完成但未发布的回包。 | 只续未完成部分，已完成部分零重复出站。已完成但发布失败只恢复发布；核对原中断、续做关联及费用。不得人为断开用户服务。 |
| C84 | 在真实跨层投影查看近段、中段、远段与未覆盖段，比较重启前后同条件请求。 | 近段保留可投递原文和工具轮，中段 L1，完整进入远段才可用 L2；无有效摘要回退到下层。每段历史恰有一种表示，不重复、不跳过。 |
| C85 | 接近窗口时查系统、工具、原文、两层摘要、媒体、保留原话和输出预留；只在已有合法容量不足材料时查停止。 | 能容纳则送达，无法容纳则说明差额并停止，不移除最早 L2。不重复执行已完成工具；一般服务错误不能误判成容量不足。 |
| C86 | `context.retention.get` 取公开消息版本，`set` 指定成员、`expectedVersion`、`contentVersion` 和 `retained`；`list` 后重复同操作并解除。 | 本人可见正文保留一次，解除只影响后续，陈旧冲突不可覆盖。按实际发送核实保留原话，不用标签代替。 |
| C87 | 批量 `targets` 含两个合格成员，再试重复成员、错误版本和越权成员。 | 每个范围独立测预算，失败不得只更新一人。其他群和同名新成员不继承。 |
| C88 | 按真正投影给 A 的 `sourceRef` 分页 `context.source.read`。让 A 用 `read_context_source` 取回一处之前讨论的原句，错配成员/游标对照。 | 来源对应指定层和真实原文，权限和分页逐次核验。核对调用及返回，不能以答对问题代替工具路径。 |
| C89 | 查主请求、分段、摘要、委托、通知、收尾与重试。对未发、仅入队、已发未确认及已投递逐个定位。 | 真实上下文能从同一输入追到每个事件；时间先后、并发和触发关系可分辨。没有相应记录时判完整性失败，严禁用相邻请求或当前授权补齐。 |
| C90 | 有合法重启窗口时，核对本轮最后一次回复、后台完成、原摘要和第一条新消息。 | 仅有内存历史不合格。重启后可定位每次出站与原返回，旧工作效果不重放，新请求按新时刻装配；旧记录完整保留。 |

## 专用通道与边界清单

下列项目同样计入范围。没有获准入口的项目只记录限制和能证明的范围，不能改成执行命令、放行门槛或成功结果。

| 编号 | 路径 | 操作边界与核对点 |
|---|---|---|
| C91 | [CLI 入口](../../rust/core-host/src/bin/aliasagent.rs) 与 [本机帮助](../../rust/core-host/src/bin/aliasagent/usage.txt) | `mobile status/probe/enable/apply/disable/pair/revoke`、`task status/wait`、`participant` 全族及 `methods/call` 分开记。核对实际身份与可见范围。不得擅自配对、撤销现有设备、开启外发或替他人确认。 |
| C92 | [窗口管理](../../rust/core-host/src/native/workspace.rs) 与 [RPC](../../rust/core-host/src/native/rpc.rs) | `workspace.show/inspect` 打开、读回各合法编辑目标；`workspace.attach/report` 由真实窗口自动触发，不伪装客户端。设备私有 `group.workspaceDirectories` 与本机 `workspace.listDirs` 独立。仅测试特性可用的 `workspace.paired` 不能当产品入口。 |
| C93 | [外部登录](../../rust/core-host/src/native/chat/external/auth.rs) | `codex.auth.start/cancel/logout` 属受限范围。不得为验收打开授权、清除或置换已有登录。状态查询不证明登录全流程成功。 |
| C94 | [核心](../../rust/core-host/src/native/mod.rs) 与 [数据库](../../rust/core-host/src/native/store/database.rs) | 启动锁、工作进程心跳、队列背压、断线清退、崩溃后恢复、缺页或损坏数据、写入失败，核对错误归因、只读可恢复原件和禁止继续不安全写入。无自然样本时走独立协议回归，禁止对真实开发版调用故障注入或破坏数据。 |
| C95 | [模型调度](../../rust/core-host/src/native/chat/model.rs) 与 [实验板](../../rust/core-host/src/native/chat/board.rs) | 核对常规群真实工具目录未外露旧实验路径。历史试验的 `claim_work`、实验确认字段不可当正式认领路径；生产认领按 C43–C49。 |
| C96 | [外部消息桥](../../rust/core-host/src/native/chat/independent.rs) | 独立受限连接由专用 CLI 完成 `participant.hello/invoke`，在 C62–C64 核对范围；协议负例检查身份错配和非法动作拒绝，禁止模拟身份充当真实调用。 |

## 复测时直接使用的原题与判据

以下链接用于逐项补充实际场景和历史反例，旧报告的结果、旧环境和旧采集方式一律不沿用。凡涉及模型实际行为的判定，只能读本轮原群真实上下文，禁止另采。

- C01–C16 参考 [管理 CLI](../../openspec/changes/archive/2026-12-19-ship-agent-management-cli/verification.md)、[提示词场景](../../openspec/changes/archive/2026-12-11-add-scenario-prompt-library/acceptance.md)、[模板与建群](../../openspec/changes/archive/2026-12-17-simplify-session-and-template-creation/verification.md)。
- C17–C42 参考 [统一群](../../openspec/changes/archive/2026-12-14-unify-owner-led-group-sessions/implementation.md)、[成员名单](../../openspec/changes/archive/2026-12-25-stabilize-group-member-list-refresh/execution.md)、[过程折叠](../../openspec/changes/archive/2026-12-22-fold-group-collaboration-messages/execution.md)、[群规](../../openspec/changes/archive/2026-12-22-simplify-group-prompts-and-orchestration/execution.md)。
- C43–C54 参考 [交接场景](../../openspec/changes/archive/2026-12-21-fix-group-work-handoffs/scenario.md)、[真实派工](../../openspec/changes/reliable-group-work-dispatch/live.md)、[工作验收](../../openspec/changes/verify-group-work-before-completion/live.md)、[MCP 注册](../../openspec/changes/fix-member-mcp-registration/live.md)、[主次结果](../../openspec/changes/archive/2026-12-25-distinguish-work-results-from-auxiliary-attempts/live.md)。
- C55–C68 参考 [父子群](../../openspec/changes/archive/2026-12-15-add-parent-child-group-collaboration/implementation.md)、[跨群通知](../../openspec/changes/archive/2026-12-20-improve-cross-group-participation/execution.md)、[独立调用者](../../openspec/changes/archive/2026-12-20-add-independent-agent-participants/execution.md)、[外部成员](../../openspec/changes/archive/2026-12-05-add-external-harness-agent/live-acceptance.md)、[独立存储](../../openspec/changes/archive/2026-12-17-isolate-codex-session-storage/verification.md)。
- C69–C90 参考 [请求预算](../../openspec/changes/archive/2026-12-11-fix-compaction-request-budget/live-quality-acceptance.md)、[身份与复用](../../openspec/changes/archive/2026-12-16-reuse-compaction-results/implementation.md)、[模板](../../openspec/changes/archive/2026-12-17-configure-compaction-templates/implementation.md)、[原文追溯](../../openspec/changes/archive/2026-12-17-add-context-source-recall/verification.md)、[长期记忆](../../openspec/changes/archive/2026-12-24-evaluate-long-term-group-memory/protocol.md)、[阈值与校准差异](../../openspec/changes/correct-context-calibration-and-threshold-fallback/tasks.md)。研究比较不能替代产品路径，也不得把偏好性答案当必验标准。

## 阶段 O1：五层提示词与群级共享片段

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-O1-01 | dev 版已启动，存在含 `AGENTS.md` 的工作区与一条 `kind=fragment` 素材 | `dev-group open ... --group-fragment <sceneId>:<itemId>:<revision>`；重复传 `--no-workspace-instructions` 校验报错 | 建群回执与 `group.list`/`group.view` 均回 `sharedFragments`（有序、带 `name`）与 `loadWorkspaceInstructions` | 传 `kind=role`、重复 `item_id`、归档条目或无效修订 ⇒ `-32602`；重复开关 ⇒ CLI 输入错误 | `prompt.layers.inspect` 的 L2 条目与 `group.view` 的 `promptLayers` 摘要 |
| CORE-O1-02 | 已存在群与成员 | `prompt.layers.inspect { groupId 或 sessionId, memberId? }` | 返回 L0–L4 有序 `layers`（`source/status/reason/path/sha256/tokens/chars`、本机含 `text`）与 `promptLayersHash` | 传草稿 `workspace` ⇒ `-32602`；配对移动端响应不含主机绝对路径 | `prompt.layers.inspect` 返回与 `group.view.promptLayers` 摘要逐项对照 |
| CORE-O1-03 | 已存在群；先完成一轮带工具调用的真实网关请求 | 读 `context.usage.list` 核对同轮多次请求的 `prefixChanged`；再 `group.update` 改 `sharedFragments` 后发第二轮 | 同轮第二、三次 `prefixChanged = false`；跨轮后为 `true` 且 `prefixChangeReason = prompt_layers_changed` 且 `cacheAnomaly = null` | 同轮 `prefixChanged = true` 或跨轮归因为 `unexpected_mutation`（假绿） | `context.usage.list` 的 `gateway_attempts` 记录与 `promptLayersHash` |

## 阶段 O2：成员重试可见性与运行中跳过

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-O2-01 | 存在运行中成员步的群（或并发群中两成员同时在跑） | 订阅 `agent.event` 的 `group.step.progress`；同时调 `group.chain` 与 `group.task.get`（按 `clientSendId`） | 控制通道广播无正文进度；`runningSteps` 含 `stepId`/`attemptId`/`memberId`/`memberName`/`startedAt`/`elapsedMs`/递增 `correctionsUsed`/`gatewayAttempts`/公有白名单脱敏 `lastCorrectionReason`；本机 `canSkip = true`，配对移动端 `canSkip = false` | 进度带正文或私有名单/提示词；`correctionsUsed` 不递增；无 `runningSteps` 或移动端仍为 `canSkip = true` | `group.step.progress` 事件原文 + `group.chain`/`group.task.get` 回包 |
| CORE-O2-02 | 并发群中成员 A、B 同时运行，成员 A 已认领一项尚无汇报结果的独占正式工作 | 本机 `call group.step.skip {groupId, stepId(A)}` | 立即返回 `{ok:true, skipped:true, stepId, attemptId, memberId}`；仅 A 终止且记 `status = "cancelled"`、`reasonCode = "user_skipped"`；A 尚无汇报且无在途或结果未知审计（`work_audit` 的 `started`/`unknown`）的独占工作退回 `state = 'open'`（带 `started`/`unknown` 审计的不退回）；已发布的公开过程发言与最终回复均保留；A 在本请求的后台作业监听被清理；B 不受影响完成真实回复；已提交的公开消息原件仍可查 | 持锁等待超时、连带取消 B、无审计的未汇报工作仍卡在 `active`、带在途/未知审计却被退回、删除或改写已发公开原件 | `group.task.get` + `context.history` + `group.view` 的原群记录与 `group.chain.steps` |
| CORE-O2-03 | 分别准备：含 `@成员` 的群主步、唯一活跃反应步、已暂停在 `pauses` 的步、已正常完成的步、已归档群、配对移动端连接 | 分别调 `group.step.skip`（含重复调用与矛盾入参） | 跳过群主步不丢同请求已点名 `@` 成员；唯一步以 `stopReason = "user_skipped"` 收敛而非 `all_passed`；已暂停步返回引导改用 `group.step.end` 的 `-32602`；已完成步不被篡改；重复跳过幂等返回 `alreadySkipped: true`；归档群与移动端被拒；不存在自动硬重试上限开关 | 误报 `all_passed`、静默丢 `@mention`、篡改已完成步、重复调用报错、移动端/归档群能跳或存在硬重试上限制 | `group.chain` / `group.task.get` 的步骤与 `stopReason`、RPC 错误文本 |
| CORE-O2-04 | 开发群内某成员运行中 | `aliasagent --profile dev dev-group status --group <gid>` 读顶层 `report.runningSteps`；再用返回的 `stepId` 调 `aliasagent call group.step.skip` | `status` 无需额外 `group.list` 即展示活跃步的 `stepId`/`memberName`/`correctionsUsed`/`elapsedMs`/脱敏原因；`call group.step.skip` 立即跳过该步且不取消整个委托；旧核心无该字段时输出空数组 | 需额外推导 `stepId`、跳过取消整条链、旧核心下报错而非空数组 | `dev-group status` JSON 顶层 `runningSteps` 与 `group.step.skip` 回包 |
| CORE-O2-10 | 成员步运行中用真实 `speech::call` 发 `group_send` 进度 | `work_call` 以 `action:"submit"` 附言被拒；`call group.step.skip` | `submit` 不是可达工作动作（返回错误）；`speech::submitted()` 始终为 None；公开消息数量与最大 `seq` 前后一致 | 出现 source=submit，或跳过改写/删除公开过程发言原件 | 证据：`native::chat::group::tests::skip_keeps_public_progress_originals_and_submit_action_is_unreachable`（rust/core-host/src/native/chat/group.rs） |
| CORE-O2-11 | 同一请求 A、B 各认领不同工作，分别用 `RAISE(ABORT)` 和 `RAISE(ROLLBACK)` 持续拒绝更新 `work_grants` | 跳过 A，让无后台作业的 B 正常回复，读取三处结果后再解除故障。验证两份旧授权，重复查询 `group.work.list`，重新认领后重放旧记录 | B 收到调度确认，公开原件唯一。`group.chain`、`group.task.get`、`send.status` 均失败且保留原始撤销错误。A 记 `user_skipped`，两份旧授权均不可用。恢复时仅 A 可退回一次，B 保留认领和汇报。重查汇报及 `started`、`unknown` 审计，不影响新授权 | B 未确认、任务或回执未结算、旧授权可用、错退或重复释放 | `group.rs` 的 `skip_cleanup_failure_isolates_concurrent_member_and_recovers`、`skip_cleanup_rollback_preserves_error_and_recovers_both_grants`、`skip_recovery_rechecks_reports_and_unresolved_audits` |
| CORE-O2-12 | 网关容量占满，成员正在等待 | 在 `model::reserve_slot` 等待期间跳过该成员 | 返回 `cancelled` 且 `gatewayAttempts=0` | 等待阶段就计数或不能取消 | `group.rs` 的 `capacity_wait_cancel_does_not_count_gateway_attempts` |
| CORE-O2-13 | 跳过步已认领工作带 `work_audit decision='unknown'` | `work::skip_release` | 工作保持 `state=active` 不退回 | 带未知结果审计仍退回 open | 证据：`native::chat::group::tests::unknown_result_audit_keeps_work_active_on_skip`（group.rs） |
| CORE-O2-14 | B 的最终回复已发布 | 再对同一次尝试调用 `group.step.skip` | 返回 -32602，步骤仍为 replied，唯一原件的正文、序号和 publicSeq 不变 | 误改终态或原件 | `group.rs` 的 `publish_then_skip` |
| CORE-O2-15 | B 的成员步正在运行 | 先跳过，再把最终回复交给 complete | cancelled、user_skipped，publicSeq 为空，未发发布命令且无最终回复落库 | 仍发布或未标记跳过 | `group.rs` 的 `skip_then_complete` |
| CORE-O2-16 | 最终回复已写入 | 对 ackPublication 注入错误，按失败路径结束链 | 错误可见，链 failed，原件唯一且序号与确认请求一致 | 丢失或重复原件，误报回复成功或用户跳过 | `group.rs` 的 `ack_failure_after_publish` |
| CORE-O2-17 | Windows 下将 ALIASAGENT_TEST_GATEWAY_DLL 指向 build/dev-native/current.txt 所指版本目录的 sidecar.dll | 在仓库根运行 `cargo test --locked --manifest-path rust/Cargo.toml -p aliasagent-core --bin aliasagent-core -- --ignored running_step_counts_two_loopback_dispatches` | 回环服务收到同一步两次 POST，gatewayAttempts 从 0 依次到 1、2 | 收包数与计数不符或未实际执行 | `group.rs` 的 `running_step_counts_two_loopback_dispatches` |
| CORE-O2-18 | Codex 测试宿主恢复线程 | 逐次核对 turn/start 写入和进度 | 每轮计数与写入次数相同，最终为 5，只有首次显示恢复阶段 | 提前计数、漏计或重复计数 | `external.rs` 的 `recovered_phase_replaces_only_the_first_sending` |
| CORE-O2-19 | 测试宿主的运行已取消 | 调 request_turn 尝试写入 | 返回 Execution ended，gatewayAttempts 为 0 | 失败写入被计为请求 | `external/app_server.rs` 的 `failed_turn_write_does_not_count` |
| CORE-O2-20 | ACP 测试宿主首次恢复失败后重连 | 核对两次启动与一次 session/prompt | 恢复后计数为 0，收到提示时和完成后均为 1 | 重连被计数或提示重复派发 | `external/acp_tests.rs` 的 `acp_reconnect_before_delivery_rotates_bridge_and_prompts_once` |
| CORE-O2-21 | 同 CORE-O2-17 的 Windows DLL 与本机回环监听 | 显式运行 `--ignored running_step_rejected_conversion_sends_nothing`，先拒绝来源预检，再传含 NUL 的参数 | 分别命中预检和转换错误，服务端未收到连接，两次计数均为 0 | 未实际执行、错误路径不符、收到连接或计数增加 | `group.rs` 的 `running_step_rejected_conversion_sends_nothing` |
| CORE-O2-22 | 成员耗尽自动纠正，随后重试 | 比较暂停和重试后的 `group.chain` 与普通、`publicOnly` 两种 `group.task.get` | 仅当前暂停步有 `protocol_corrections_exhausted` 且 `canEnd=true`。重试后旧步不可结束，三份运行态的尝试标识一致且已更新。历史保留旧尝试，无动态权限，公开历史过滤暂停原因 | 用旧尝试结束新步，或把历史当作暂停权限 | `group.rs` 的 `pause_retry_projections_and_exact_skip_replay_across_chains` |
| CORE-O2-23 | 旧步已跳过，同群同成员的新链正在运行 | 按原群、步骤、尝试精确重放，再换错误标识、其他群、归档群和移动端 | 仅精确重放返回 `alreadySkipped=true`，新步继续运行，其他输入被拒 | 旧步丢失、重放误停新步或越权 | `group.rs` 的 `pause_retry_projections_and_exact_skip_replay_across_chains` |
| CORE-O2-24 | 分别在用户跳过和正常结束时阻断授权撤销，无汇报 | 带故障重启，另测成员不匹配和旧版表结构。解除故障后重复查清单，再认领已退回工作 | 仅精确隔离的旧执行可延后撤销。成员不符时启动撤销失败须报错。旧版记录按跳过恢复，正常结束保留认领，旧授权不可用，新授权不受影响 | 启动放行未隔离授权、误退回正常认领、旧授权复活或新授权被撤销 | `group.rs` 的 `pending_skip_survives_restart_without_reauthorizing_old_execution`、`normal_cleanup_keeps_unreported_assignment_after_restart`、`restart_requires_matching_quarantine_and_migrates_old_skips` |
| CORE-O2-25 | 跳过留下待清理工作，无汇报和未决审计，重启前解除故障 | 重启后确认旧授权失效，首次查清单前归档。另在旧版已归档群重复查询，恢复群后查清单并再次归档 | 待清理时归档返回 `busy`。归档期间工作状态、消息序号和任务证据不变。恢复群后查询仅退回一次，随后允许归档 | 归档漏拦、只读查询写入或反复生成退回记录 | `group.rs` 的 `archive_blocks_pending_cleanup_and_archived_list_is_read_only` |
| CORE-O2-26 | 同一请求 A、B 各持工作授权，同群第二请求点名 C 且 B 排队，后台监听存活 | 验证 B 的授权可写，仅对 A 的撤销注入 ABORT 或 ROLLBACK，同时拒绝 A 的隔离登记。跳过 A，再测全表故障、无法提交终止状态、调度 complete 失败 | 安全终止仅影响 A 的工作，所属请求保留撤销及登记错误。B 正常确认，原件唯一且 publicSeq 对应，认领和汇报保留。C 独立完成，排队步和监听继续。全表故障逐项终止，无法提交安全终止时拒绝旧授权并停止整链。保留真实调度错误，重复恢复不伤新认领 | 连停健康成员或其他请求、误报隔离成功、旧授权可用或丢失错误 | `group.rs` 的 `skip_cleanup_registration_failure_stays_local`、`skip_cleanup_global_registration_failure_preserves_public_reply`、`skip_cleanup_uncommitted_termination_fails_closed`、`skip_cleanup_preserves_complete_failure` |
| CORE-O2-27 | 跳过 A 或正常结束 B 时存在 `unknown` 审计，撤销故障持续至重启 | 解除故障，分别先调用 `group.work.resolve` 和先调用 `group.work.list`，重复查询和核销。核销后归档再恢复群，完成原工作后认领新工作，另测成员不符与旧版已核销状态 | 过早核销提示先查清单，原审计和待清理记录保留。恢复后原授权失效，核销留下 `operator_reconciled`，重复调用不伤新授权，无孤立占用，成员不匹配时保留待撤销记录 | 待清理记录消失但授权仍占用、误撤新认领或核销记录丢失 | `group.rs` 的 `cleanup_resolve_before_list_retains_revocation_after_restart`、`cleanup_keeps_unmatched_live_grant_and_repairs_legacy_resolve` |
| CORE-O2-28 | A 已隔离，B 有工作授权和汇报，公开回复已落库 | 令 B 的 ackPublication 失败并持续拒绝撤销，分别用 ABORT 和 ROLLBACK，读取链、任务和回执后解除故障，重复查工作清单，另测自动工作 | 原件唯一且序号对应，三处均结算失败并包含确认和撤销错误，B 不记 replied 或 user_skipped。两份旧授权不可用，恢复后原授权失效，正式工作保留认领，自动工作取消并保留 step_failed | 重发原件、任务悬挂、丢失任一错误或旧执行恢复准入 | `group.rs` 的 `skip_cleanup_ack_failure_settles_and_recovers`、`skip_cleanup_failed_automatic_execution_is_cancelled_on_recovery` |
| CORE-O2-29 | A、B 同请求各有授权，全表撤销抛 ABORT 或 ROLLBACK，只有 A 不能登记隔离或写入 failed | 跳过 A，在 B 退出前取任务和回执，走 B 的中断收尾，读链并探测旧授权。解除故障，不重启，连续两次查清单后重新认领 | 链、任务、回执均失败且错误一致。B 退出前已无准入，收尾后两份旧授权仍不可用。恢复后均 live=0，B 正式认领保留，停用和待清理记录清空，重复恢复不影响新认领 | 回执悬挂、回滚恢复旧授权、漏撤并发成员或误撤新授权 | `group.rs` 的 `skip_cleanup_chain_stop_abort_tracks_both_grants`、`skip_cleanup_chain_stop_rollback_tracks_both_grants` |
| CORE-O2-30 | 单成员自动工作同时遭遇撤销、登记及终止写入故障，分别使用 ABORT 和 ROLLBACK | 确认停链后自动工作为 cancelled 且旧授权已停用。解除故障，不重启，两次查询清单，同成员再认领，正常结束后归档 | 精确撤销原授权，取消状态及原原因不变，停用及待清理记录清空，新授权保留至正常结束，归档成功 | 清单持续报 work_cleanup_grant_still_live、改写取消原因、认领或归档受阻 | `group.rs` 的 `skip_cleanup_cancelled_auto_abort_recovers_without_restart`、`skip_cleanup_cancelled_auto_rollback_recovers_without_restart` |

## 阶段 P1：并发群空闲群主与外部工具桥同轮刷新

入口为 [群调度](../../rust/core-host/src/group_execution.rs)、[调度回归](../../rust/core-host/src/group_execution_tests.rs)、[资源管道](../../rust/core-host/src/resources.rs)、[工作进程转发](../../rust/core-host/src/native/resources.rs)、[外部工具桥](../../rust/core-host/src/native/chat/external/bridge.rs)、[桥 SSE 回归](../../rust/core-host/src/native/chat/external/bridge/sse_tests.rs)、[模板存储](../../rust/core-host/src/native/store/templates.rs)。真实外部客户端的同轮刷新仅能按 5.x 逐项核对，协议与管道测试不能代替真实客户端结论。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-P1-01 | 唯一开发版 `parallelEnabled = true`、`reactionsEnabled = true` 的真实网关多人群；请求 A 已由群主路由给成员「乙」且「乙」持活跃租约在后台执行，群主空闲 | 发送不带 `@群主` 的第二条用户消息（请求 B） | 请求 B 的群主合并轮在「乙」完成前起跑；群主直接回复并 `members: []` 时请求 B 立即结算；「乙」继续在途并正常交付 | 群主等到「乙」结束才起跑；「乙」被打断或取消；同一成员出现第二条并发租约 | 原群 `group.view`、`group.chain`、`group.task.get` 与成员私有 `message.query(privateMemberId=…)`；协议回归 `group_execution_tests.rs::idle_owner_can_settle_a_new_message_while_reader_runs` |
| CORE-P1-02 | 同 CORE-P1-01，另有空闲成员「丙」 | 请求 B 的群主返回 `members: ["丙"]`；另发一条请求把 `members` 指向仍在途的「乙」 | 「丙」立即与「乙」并行起跑；指向「乙」的请求保持待派，待 A 的租约结束后才派发，不并发双发同一成员 | 「丙」等「乙」结束才起跑；同一成员被并发双发或待派请求丢失 | 同上并对照 `group.task.get` 的步骤起止与租约；协议回归 `group_execution_tests.rs::idle_owner_routes_another_member_in_parallel`、`repeated_reader_route_waits_for_the_exact_previous_lease` |
| CORE-P1-03 | 并发群里前序请求的群主合并轮仍在途（`Routing::Waiting`）或仍待规划（`Routing::Unplanned`）；另备 `parallelEnabled = false` 的串行群 | 在两种并发时序下各发一条不点名后续消息；串行群中在「乙」在途时发后续消息。逐条对照 `group.chain` 的 `routingDecisions` 顺序与各条的 `triggerSeq` | 并发群里前序群主未完成路由时后续请求按 FIFO 等待，路由完成后即放行；串行群仍等前序波次结束 | 群主路由顺序错乱（后发请求先产生 `routingDecisions`）；串行群被提前唤醒而改变既有语义 | 原群 `group.chain` 的 `routingDecisions`（每项含 `stepId`/`attemptId`/`ownerMemberId`/`triggerSeq`/`selectedMemberIds` 等，**无时间戳**），按 `triggerSeq` 与 `stepId` 关联 `group.task.get` 的步骤与 `group.view` 的消息序号核对先后；协议回归 `group_execution_tests.rs::waiting_and_unplanned_owner_requests_preserve_fifo`、`serial_owner_still_waits_for_the_previous_reader` |
| CORE-P1-04 | 已授权的外部成员（Codex / Antigravity）模板已勾选 `write_file`/`edit_file`/`run_command`；`GET /mcp/codex` 已建 SSE 连接（真客户端能力边界见 5.x） | 先核 `initialize` 的 `capabilities.tools.listChanged` 与非敏感 `mcp-session-id`（不得复用 Bearer 令牌）；随后按**各自前提分例**验证：① 同轮 `group_work(action="claim")` 后重新 `tools/list` 并调用写盘或命令；② 释放工作（`release`）；③ 群主 `complete`；④ 群主 `withdraw`；⑤ 自动认领（`automatic_work`）；⑥ 进入 `closing`。每例使用自己尚未结束的工单或独立群准备，**不在同一已结束工单上依次操作** | 每例都在对应变更后收到标准 `notifications/tools/list_changed`，且**仅在有效工具名集合变化时**推送；`tools/list` 反映最新工具名集合；同名工具换授权执行不推送；空闲超 15 秒只有心跳不断流；`Lagged` 合并补发一帧不断流；轮次结束或断连立即关闭并回收槽位；满载 SSE 时新的 `GET` 仅回 503 且核心不崩、常规请求不受阻 | 缺 `listChanged` 或 `mcp-session-id`，或该头复用了 Bearer 令牌；任一分例声明了却不推送、每次调用都推、同名变更误推；15 秒空闲断流；`Lagged` 断流；断连或 `Guard` 释放后槽位不回收，或满载后新 `GET` 持续 503、常规请求被误杀、核心崩溃 | 协议回归 `resources::tests::sse_end_reclaims_full_pool_slot_before_poll_and_preserves_buffered_frames`、`sse_error_reclaims_unpolled_response_without_cancellation`、`sse_end_before_promotion_preserves_head_and_drains_buffer`、`sse_error_before_promotion_keeps_worker_status_and_releases_slots`、`sse_heartbeats_do_not_consume_credit_or_time_out_and_end_drains_frames`、`full_sse_pool_rejects_only_excess_get_and_reclaims_every_slot`；`bridge/sse_tests.rs::mcp_http_claim_relist_call_release_and_disconnect_over_worker_pipe`、`ending_claim_refreshes_tools_and_rejects_late_writes`、`matching_tool_names_do_not_inherit_a_replaced_execution`、`automatic_work_exposes_job_output_and_refreshes_the_execution`、`lagged_events_coalesce_and_guard_closes_even_when_out_of_credit`；真实路径按原群 `group.view`、成员私有 `message.query(privateMemberId=…)` 与 `group.task.get` 核对同一轮调用 |
| CORE-P1-05 | 本机已有可用工具目录与至少一份已保存的外部模板（含自定义工具子集） | `template.list {"includeLocalCodex": true, "includeLocalAntigravity": true}`；再回读已保存模板的 `tools` | `codex`、`localCodex`、`antigravity`、`localAntigravity` 的 `recommendedTools` 都包含运行时可用的 `read_file`/`write_file`/`edit_file`/`list_dir`/`glob_file`/`grep_file`/`run_command` 与 `job_*`；已保存模板的工具配置原样保留 | 外部目标仍缺任一基础编码工具；运行时不可用的工具被推荐；已保存模板被静默改动 | `template.list` 回包；协议回归 `native/store/tests.rs::external_templates_recommend_available_coding_tools_without_changing_saved_choices` |
| CORE-P1-06 | 外部群成员模板已勾选 `read_file`/`write_file`/`run_command`（未勾选 `run_command` 类对照另备），当前执行无活跃工单；另备存在未决执行结果（`outcome_unknown`）的工作与自动直做（`automated`）工作、失效 MCP 绑定、已撤销模板工具、非群主成员 | 轮初 `tools/list` 后**不重拉**直接调用待认领工具（应硬拒 `execution_permission_required`）；再在同一轮调用 `group_work(claim)` 后直接执行写盘/命令；另从**各自独立的有效认领状态**分别验证 `release`、`complete`、`withdraw` 后重试（每例用独立环境与尚未结束的新工单）；另对**单聊**原绑定（无成员）在轮中撤销模板工具或断开 MCP 绑定后直接调用、再重拉 `tools/list`；另对**群聊**原绑定在注销后以同名、同配置、同定义 MCP 重连时，分别在未认领与已认领状态先直调旧桥、再重拉 `tools/list`；另核对未勾选、模板撤销、失效 MCP 绑定、非群主 `group_route` 与 `outcome_unknown`（含 `automated`）均不出现在 `tools/list` 且被拒 | 轮初 `tools/list` 已含带**单一** `【需先通过 group_work(claim) 认领工单授权】` 前缀的待认领工具（无旧前缀叠加），未勾选/已撤销/失效绑定/非群主控制工具与控制态受限工具绝不出现；认领前与释放/完成/撤回后调用均返回 `execution_permission_required`；`group_work(claim)` 成功后同一轮（无需重拉 `tools/list` 或重连）直接执行成功并仍收到 `notifications/tools/list_changed`；自动直做触发后重拉 `tools/list` 移除待认领前缀且可调用；单聊原绑定同样按实时模板与 MCP 绑定校验，撤权/断连后直接调用被拒、重拉立即移除且保留工具可用，不追加待认领标注或群控制工具；群聊原绑定在同名同配置重连后不沿用旧来源，未认领与已认领旧桥直接调用均由桥端返回 `execution_permission_required`，重拉不再列出旧工具，未受影响工具与新桥仍按认领状态可用 | 群聊同名重连后旧桥仍列出已替换的 MCP 工具，或已认领旧桥仅到下游才以 unavailable 拒绝；单聊原绑定在轮中撤销模板工具或 MCP 断开后仍列出已失效工具或仍允许调用；单聊被追加待认领标注或群控制工具；未勾选工具、已撤销工具、失效 MCP 绑定、非群主 `group_route` 或 `outcome_unknown`（含 `automated`）出现在 `tools/list`；描述出现双前缀或缺少待认领前缀；认领前或撤权后调用未被拒；必须重拉 `tools/list` 或重连才能同轮执行 | 原群 `group.view` + 成员私有 `message.query(privateMemberId=…)`（同一步 `group_work(claim)` 在写盘/命令之前）；协议回归 `external/bridge/sse_tests.rs::mcp_http_claim_relist_call_release_and_disconnect_over_worker_pipe`（认领后不重拉即调 `get_current_time`、`release` 后硬拒并恢复单前缀）、`claim_allows_write_and_command_without_relisting`（`#[ignore]`，需 `ALIASAGENT_TEST_COMMAND_DLL` 指向匹配 DLL；同轮写入后命令读回相同内容，中间无重拉）、`ending_claim_refreshes_tools_and_rejects_late_writes`（`withdraw` 与 `complete` 各自独立环境与新工单分别验证）、`unknown_outcome_hides_restricted_tools_for_formal_and_automatic_work`（正式工作与 `automated` 两类）、`automatic_work_exposes_job_output_and_refreshes_the_execution`、`matching_tool_names_do_not_inherit_a_replaced_execution`、`ordinary_directed_member_receives_claim_notification`、单聊原绑定 `standalone_template_revocation_rejects_cached_call_and_removes_tool`（轮中撤销模板工具：先直接调用被拒、后重拉移除、保留工具可用）与 `standalone_mcp_disconnect_rejects_cached_call_and_removes_tool`（MCP 断开/重连：同名服务不沿用旧授权）；群聊原绑定 `group_mcp_reconnect_removes_deferred_tool_from_idle_bridge`（未认领旧桥：直调被拒后重拉移除，未撤销工具仍可用、新桥只宣告）与 `group_mcp_reconnect_rejects_cached_call_on_claimed_bridge`（已认领旧桥：直调由桥端拒绝，重拉移除，新桥认领后可直接调用）；`external/bridge.rs::catalog_access_follows_policy_binding_and_bridge`、`video_generation_on_external_bridge_uses_lease_and_member_identity`；`external/acp_tests.rs::acp_role_catalog_and_submission_replay` |

注意事项：默认群策略下 `read_file`、`list_dir`、`glob_file`、`grep_file`、`get_current_time` 免认领（`visible_attachments` 只限本群可见附件），群策略可收紧；修改文件与执行命令需工作授权。有效工具名集合不变（如同名工具换了授权执行）时不得要求推送；旧串行群与同请求 wave 行为不得因本项放宽而改变。

## 阶段 P2：同伴协作备注与工作续做

入口为 [模板存储](../../rust/core-host/src/native/store/templates.rs)、[成员覆盖](../../rust/core-host/src/native/store/members.rs)、[存储回归](../../rust/core-host/src/native/store/tests.rs)、[路由契约](../../rust/core-host/src/bin/aliasagent/methods.json)、[群提示词装配](../../rust/core-host/src/native/chat/model/group_prompts.rs)、[工作续做](../../rust/core-host/src/native/chat/work.rs)、[步循环与早退守卫](../../rust/core-host/src/native/chat/model.rs) 与 [用户指南](../user-guide/agent-templates.md)。规格场景见 `Docs/Regression/cases/`：`agent-template-management.md` 的 `S-c705bf9e7e9db65f.59b5503dec9dd0f2`、`S-6df4e97df5d21a51.d5fb6bf14e0c6972`；`agent-group-chat.md` 的 `S-b8647fa26fee9c94.ef13e176df6a88cf`、`S-54b1079cd889f377.656e3cd6c15e3960`、`S-0164e22676a015ac.95dba2d2e82a2008`、`S-f24c0f69673107f6.08d3c29dda6d717e`、`S-c4cadcea3a874640.103678bf8aa6d64a`、`S-37c2a80eb871ac9b.60214d093b2c23fb`；`agent-management-cli.md` 的 `S-066f99f19213b126.9ad3b7dd25feaad2`。早退轻拉回由 Task 2.2 的确定性协议单测覆盖，**不**把诱导真实模型产生预算焦虑作为必验项。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-P2-01 | 已有 `general` 模板且可写入 `peer_notes` | 纯 CLI：`template.patch` 写入非空 `peerNotes` 后 `template.list` / `config.get` 读回；再新建模板省略 `peerNotes`、从带备注的模板 `template.derive` 省略 `peerNotes`；随后向既有模板传空串、>1000 字符、除 `\n`/`\t` 外的控制字符与非字符串类型 | 修改既有模板省略/`null` 保留原值；新建与派生均不带 `peer_notes`（不继承 `general` 或源模板）；空串移除键；超长、控制字符与非字符串被 `-32602` 拒绝并点名 `peerNotes` 且配置不变；`template.list` 透出 `fields.peerNotes` 与非空 `peer_notes`，`caller_summary`、`effective` 与 `systemPrompt` 绝不带备注 | 新建或派生继承了备注；非法值被接受或错误不点名 `peerNotes`；备注漏进 `effective` 或调用方摘要；合法值被静默丢弃 | 每次调用的回包与 `config.json`；协议回归 `store/tests.rs::peer_notes_follow_four_state_rules_never_inherit_and_never_leak`（四态、不继承、零泄漏与 `config.json` 归一化）、`rpc.rs`（`-32602` 点名）、`route_contract.rs::desktop_catalog_covers_routed_and_client_composed_operations` 与 `offline_discovery_matches_the_frozen_public_contract`（`methods.json` 与移动端白名单） |
| CORE-P2-02 | 某成员所属模板已配置 `peer_notes = 模板备注` 的群 `G` | `group.list` 读取该成员当前 `overrides`；`group.member.update` 提交 `overrides.peerNotes = 群内覆盖备注`（整层替换，其余覆盖项一并提交）后再以空串清空 | 覆盖期间该成员在本群的生效同伴备注为覆盖值；清空后 `overrides` 不残留空 `peerNotes` 键且回退为模板值；模板配置保持不变，其它覆盖项（工具子集、提示词追加、思考强度）不被写丢 | 覆盖不生效或不清除；残留空键；改到模板；整层替换时丢掉其它覆盖项 | `group.list` 回包与 `config.get`；协议回归 `store/tests.rs::peer_notes_follow_four_state_rules_never_inherit_and_never_leak`（`overrides.peerNotes` 非空写入、空串清除不留空键、回退与生效解析） |
| CORE-P2-03 | 一个有真实群协作历史的模板（对应成员在群里有已完成/失败/被跳过步与交卷纠正记录）与一个零历史的新模板 | 分别纯 CLI 调用 `template.peerNotes.draft`（可加 `groupId`/`memberId` 限定），调用前后比对 `config.json` 字节与数据库状态 | 有历史者返回 `sampleSteps > 0`、`stats`（平均每步工具数、纠偏步数、人工跳过步数、失败步数）与非空可编辑中文 `draft` 及 `note`；零历史者 `sampleSteps = 0`、`draft = ""` 与明确提示；两次调用前后 `config.json` 字节完全一致、数据库零写入、不广播 `config.changed` | 任何写盘或事件广播；统计与落库记录不符；零样本仍给出编造评价；统计跨模板或跨群串数据 | 两次调用回包与 `config.json` 前后字节；协议回归 `store/tests.rs::peer_notes_draft_reads_real_tables_and_never_writes_config_or_db`（有/零样本、步骤与 run 关联、范围过滤、零写盘与旧配置不迁移）、`rpc.rs::cross_access::mobile_allows_read_only_peer_notes_draft_and_still_rejects_unknown_methods`、`route_contract.rs` |
| CORE-P2-04 | 唯一开发版真实网关多人群，成员「甲」「乙」的模板各配置不同的非空 `peer_notes`；另备单人群与全空备注 | 纯 CLI `prompt.layers.inspect` 分别看甲、乙；再让持活跃工单的成员在同一请求内连续多次调用工具，然后从 `group.chain` / `group.task.get` 取该请求的 `clientSendId` 与该成员本次步骤的 `runId`，用 `context.usage.list`（`sessionId` + `memberId` + `clientSendId` + `runId`，按尝试顺序取 `attempts`）逐次核对 | 甲的 L4 成员名录含乙的备注且绝不含甲的备注，乙反之；单人群或同群其他成员均无备注时不出现「同伴协作备注」标题或占位行；`context.usage.list` 的逐次尝试中，除认领首次解锁允许的 `prefixChangeReason = "auth_state_transition"` 外，同一活跃工作内其后续尝试的 `prefixChanged` 保持 `false`（并对照 `cacheMetrics.cacheHitRatio`）；`group.task.get` 的 `metering.prefix_changes` 仅作汇总，不得单凭它判定首次切换还是后续抖动 | 任一成员在自身系统提示词、外部 `developerInstructions`、`group.view` 或 `prompt.layers.inspect` 里看到自己的备注；单人群/全空仍注入；已排除首次 `auth_state_transition` 后的后续尝试 `prefixChanged = true`（静态前缀抖动）；仅凭 `metering.prefix_changes` 汇总下结论而说不清是哪一次尝试 | `prompt.layers.inspect`、`group.view`（按成员）、`message.query(privateMemberId=…)`；逐次用量用 `context.usage.list`（`methods.json` 的 `context.usage.list` 参数：`sessionId`/`memberId`/`clientSendId`/`runId`/`attemptId`/`cursor`/`limit`，返回项含 `prefixChanged`、`prefixChangeReason`、`cacheMetrics`，见 `native/chat/usage.rs`）；`group.task.get` 只作汇总证据。协议回归 `model/group_prompts.rs::peer_notes_are_visible_to_others_only_and_absent_in_solo_groups`（双向自盲、覆盖优先于模板、单人群零注入）、`model.rs`（`Config::load_from` 释放数据库锁并读完配置后填充生效备注）、`external.rs` / `acp.rs`（外部成员沿用同一 L4 `developerInstructions` / `Role::create` 自盲） |
| CORE-P2-05 | 多人群中内置非群主编码成员（模板含 `write_file`/`edit_file`）持活跃认领工单；另备只读工具 + `run_command` 的 `dev-reviewer` 成员、本步已有工具报错的成员与本步已执行过写盘/命令的成员 | 实际调用 `group_work(claim)` 核对回执字段；早退守卫用协议单测覆盖正例（首次拦截→二次无条件放行）与三类负例，并核对 `tool_use`/`tool_result` 配对与 `history_events` | claim 回执同时含 `unlockedTools` 与固定静态 `executionGuidance`（跨不同认领逐字节一致、无动态计数或时间戳）；正例首次不公开、跳过 `control.accepted`、落 `history_events(kind='premature_stop_nudged')` 并返回配对的 `tool_result` 静态提醒、不消耗原有四次协议纠偏预算，二次 `group_react` 无条件放行；审查员、已报错与已动手成员直接公开 | 缺 `executionGuidance` 或内容随调用变化；`tool_use`/`tool_result` 失配；消耗纠偏预算或循环拉回；误拦审查员/受阻/已动手成员；半成品仍被公开 | `group.view` 与成员私有 `message.query(privateMemberId=…)`、`history_events`；协议回归 `model.rs::post_claim_unlocked_tools_match_live_surface_for_coder_reviewer_and_readonly`（`executionGuidance` 逐字节一致、无动态数字，重放相同）、`model.rs::premature_stop_guard_is_bounded_and_pairs_its_tool_result`（六重守卫正负例、子串判定、配对 `tool_use`/`tool_result`）与 `model.rs` 既有 `work_events` 兼容用例 |

注意事项：`peer_notes` 的生效值由 L4 静态层装配，不得为它改动 `group::Member.revision` 或在持数据库锁时取配置锁；`template.peerNotes.draft` 只能读既有持久化表（`group_members`、`group_task_evidence(kind='steps')`、`gateway_attempts`、`group_activities(control=0)`），不得新增采集或另建监控库，任何 Agent 不得静默写入正式备注。

## 阶段 Q2：外部瞬时重试、群主自领续轮与后台作业控制

入口为 [Codex 投递前重试](../../rust/core-host/src/native/chat/external.rs)、[App Server RPC](../../rust/core-host/src/native/chat/external/app_server.rs)、[群主自领续轮](../../rust/core-host/src/group_execution.rs)、[动态尾部提示](../../rust/core-host/src/native/chat/work/surface.rs)、[后台作业表与终止状态机](../../rust/core-host/src/native/chat/group.rs)、[作业监听与通知投递](../../rust/core-host/src/native/chat/group/commands.rs)、[外部成员取信](../../rust/core-host/src/native/chat/external/delivery.rs)、[移动端隔离](../../rust/core-host/src/native/rpc.rs)、[纯 CLI 路由](../../rust/core-host/src/bin/aliasagent/methods.json) 与 [CLI 指南](../user-guide/agent-management-cli.md)。规格场景见 `Docs/Regression/cases/`：`agent-group-chat.md` 的 `S-7e57991dd4d73d47.0aa356c66d93bd6a`、`S-ebde9c90ca084409.db78d780eb66d372`、`S-89cd4886f520a2f2.ba6649c7579577b7`；`agent-management-cli.md` 的 `S-6825a10cf2f76092.ee06234d3edce7bb`。同步由 `scripts/sync_regression_cases.py` 完成，不另存对话数据。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-Q2-01 | 唯一开发版已开真实网关多人群（成员数 ≥ 2，`reactionsEnabled = true`，剩余 `maxRounds` ≥ 2） | `group.send` 下发需受限命令工具且不派发他人的任务；逐层用 `group.view`（群主与另一成员）、`group.task.get`、`message.query`（指定 `privateMemberId`）、`group.work.list` 与 `group.chain` 核对 | 模型实际无邀 `publish` 且 `route_work` 后 `selected` 为空后，调度器推进新波次并为群主安排全新 `stepId` 的自领步；该步可合法 `claim` 并执行受限命令，零孤儿 `open` 工单；同一步 `publish` + `claim` 仍返回精确 `work_turn_conflict`；第二步未再发布新工作时立即收敛不循环；超 `maxRounds` 被截停；多人群动态尾部提示只在本步存在仍开放的无邀发布且无其他成员有效邀请时出现 | 无邀发布后链直接 `all_passed` 遗留孤儿 `open` 工单；自领步反复续轮死循环；放宽 `work_turn_conflict` 同轮互斥或改返回码；带有效邀请（`selected` 非空）或仅指向不可用成员的邀请也误触发自领；外部群主看不到同口径提示 | `group.view`（按成员）、`message.query(privateMemberId=…)`、`group.task.get`、`group.chain` 的 `steps`/`routingDecisions`；协议回归 `group_execution_tests.rs`、`chat/tests.rs` 与 `work/surface.rs` 的多人群自领、次轮不循环、混合发布、仅无效邀请、`maxRounds` 截停、`reactions_enabled = false` 与 `work_turn_conflict` 不变用例 |
| CORE-Q2-02 | 唯一开发版并发双成员群（成员 A、B，均走已获准网关模型）；先核实本机 `run_command` 宽限期 `grace_ms`，选定明显大于它的安全休眠秒数 | A 启动长静默命令转入后台、B 并行另一真实任务；活跃期间调用 `dev-group status`、`group.chain` 与按 `clientSendId` 的 `group.task.get`；随后本机 `call group.job.kill {groupId, jobId, memberId}`（在收尾前再提交一次） | `backgroundJobs` 实时返回该 `jobId`、`kind`、`memberId`/`memberName`、`startedAt`、`elapsedMs`、`lastOutputAt`、`silentMs`、`stdoutBytes`/`stderrBytes`、`progressSeq`、`canKill` 且零命令文本/参数/路径/输出正文；首次返回 `{ok: true, killing: true, jobId, memberId}`，收尾前重复提交幂等返回 `alreadyKilling: true`（已终态则 `-32602`）；仅终止 A 的该后台命令，B 与整链不受连坐取消；A 的 `job-settled-<jobId>` 私有通知与 `command.settled` 记 `reason = "operator_killed"`，仍记取消/失败审计；终态发 `terminal: true` 清除事件后该 `jobId` 从 `backgroundJobs` 消失；`desktop.alert = 0` | 泄露命令文本、参数、路径或输出正文；误杀 B 或取消整链；自然 `done`/`failed` 被改写为 `killed`/`operator_killed`；重复提交报错或非幂等；终态残留于 `backgroundJobs` 或迟到事件使其复活；成员未收到本人通知 | `dev-group status`、`group.chain`、`group.task.get`、`group.view`、`message.query(privateMemberId=A/B)`、`command.settled` 与 `context.history`；定向运行 `chat/group/commands.rs` 的 `#[ignore]` 真实 `sidecar.dll` 集成测试（不得把默认跳过计作已覆盖） |
| CORE-Q2-03 | 唯一开发版内存在 `kind = "video"` 的后台视频作业、已取消（整链 `Cancel`）与已 `settling` 的作业，以及已归档群；另备配对移动端连接与外部 Codex 成员（且另一成员存在） | 分别对视频作业、已取消/已终态/未知 `jobId`、`memberId` 不匹配与已归档群调 `group.job.kill`；在配对移动端连接上调 `group.job.kill` 并读回完整/紧凑通知与 RPC 的 `backgroundJobs`；核对另一成员读不到外部成员本人的 `job-settled` | 非法目标一律 `-32602`；已归档群按归档规则拒绝；配对移动端 `-32601` 且完整通知、紧凑通知与 RPC 读回均 `canKill = false`；外部成员只收到本人 `job-settled`（`visibility = 'private-to-author'` 且作者为本人），按 `id` 去重，仅在本轮成功完成后消费，失败/取消保留可重送；老核心缺 `backgroundJobs` 时 `dev-group status` 回退 `[]`、Web 不清空本地在途作业；未引入 `mcp-server` | 非法目标被受理或误杀他员；配对移动端可调 `group.job.kill` 或读到 `canKill = true`；跨成员私有通知泄露；`operator_killed` 被误贴给整链取消或成员自杀；老核心缺字段被当成无作业而丢可见性；引入 `mcp-server` | RPC 错误回包与读回字段；`message.query`（按 `privateMemberId`）、`group.chain`、`group.task.get`、`dev-group status`；协议回归 `rpc.rs::cross_group_desktop_only` 与 `chat/group.rs` 的取消/视频/归档/移动端通知分支 |
| CORE-Q2-04 | 真实路径前置：经 `codex.auth.status` 核对已有获准 Codex 登录且状态为 `signedIn`（不满足时本行记受阻/待验，禁止发起登录或代为确认）；工程路径无需该登录 | 真实路径：向外部 Codex 成员发一次消息核对正常投递与 `turn/start` 只发一次；工程路径：运行 `external.rs`/`app_server.rs` 的 fake app-server 生产调用链单测，覆盖 `account/read`、`thread/resume`、`thread/start`、`mcpServerStatus/list` 四类投递前 RPC 的 `-32603` 恢复与 `-32603 + unauthorized` 零重试、2 次耗尽上抛、退出码与 `turn/start` 后零重试、握手/`account/read`/退避期取消与超时子进程已退出、`Server::open` 重试后缺失 thread 重建恢复 | 明确瞬时错误最多 2 次有界退避（300ms/900ms）后恢复或耗尽上抛可归因错误；`codexAuthFailed = true` 或 `modelListUnsupported = true` 一律优先拦截且零重试，绝不以 `codexRpcCode: -32603` 瞬时分支掩盖；`Server::open` 失败前先 `close()`；`pages()` 的 `incomplete` 向已有 `data` 合并（保留 `codexRpcCode`/`codexMethod`/`codexAuthFailed`）且 `model/list` 首页 `-32601` 兼容回退仍成立；`turn/start` 后零重试；取消/超时各阶段子进程已退出 | 鉴权失败被重试或掩盖成瞬时错误；`turn/start` 发出后重试（重复执行/重复计费）；取消或超时后子进程残留；`directoryIncomplete` 覆写既有 `data`；`model/list` 首次 `-32601` 回退被破坏；在未确认登录态时自行假定可用 | 真实路径：`codex.auth.status`、`message.query`、`group.chain` 与 `context.history`（`gatewayAttempts` 仅在真实 `turn/start` 递增）；工程路径：`cargo test --manifest-path rust/core-host/Cargo.toml` 的 `external` 模块用例（Rust 工具链按仓库既有路径，`RUSTFLAGS=-D warnings`） |

注意事项：`backgroundJobs` 与 `group.job.progress` 绝不得包含命令文本、参数、路径或输出正文；`OperatorKill` 绝不能覆盖整链 `Cancel`；自然 `done`/`failed` 绝不改写为 `killed`/`operator_killed`；取消/失败审计语义保留（不伪记成功）；`turn/start` 之后绝不重试；真实路径依赖既有获准登录，未获确认时只记受阻与影响，不新增登录或设备任务。

### 轻量代码符号定位与 `dev-group resume` 一键续跑（阶段 S）

入口为 [symbols.rs](../../rust/core-host/src/native/tools/symbols.rs)、[dev_group.rs](../../rust/core-host/src/bin/aliasagent/dev_group.rs)、[usage.txt](../../rust/core-host/src/bin/aliasagent/usage.txt) 与 [external_guide.rs](../../rust/core-host/src/external_guide.rs)。

| 编号 | 前提 | 入口与动作 | 成功终态 | 失败判据 | 原件定位 |
| --- | --- | --- | --- | --- | --- |
| CORE-S-01 | 唯一开发版已启动，存在已结单空闲群与需续跑开发群（已授权 `callerId`）；离线另运行 `aliasagent` 单测 | 对空闲群跑 `dev-group resume`；对需续跑群先跑 `--dry-run` 再正式跑 `dev-group resume`；离线单测覆盖运行中/`backgroundJobs`、全量 `works[]` 重启阻塞/`pendingDirectOperations` 与 5 终态过滤 | 空闲群退出 `0` 且 `resumed=false, reason=nothing_to_resume` 零写入；`--dry-run` 退出 `0` 且 `dryRun=true` 零写入；正式续跑发送结构化提示并等待终态；运行中或重启阻塞向 stderr 退 `4` 拒绝且不绕过 `group.work.resolve`；`usage.txt` 与 `external_guide` 同步且无 `mcp-server` | 空闲群或 `--dry-run` 误发消息；运行中/`backgroundJobs` 叠发委托；重启阻塞/`pendingDirectOperations` 被绕过；历史 `withdrawn`/`rejected`/`failed` 工单被误拼为待续工单 | `dev-group resume` stdout/stderr、`group.view`、`context.history` 与 CLI 单测 `dev_group_resume_*` |
| CORE-S-02 | Windows 11 环境；开发版 `dev-group` 与真实 Windows Job Object（含 `KILL_ON_JOB_CLOSE | BREAKAWAY_OK` 与无 `BREAKAWAY_OK`） | 运行 `dev-group delegate-wait`/`wait`/`resume` 未结单工单检查、`dev-group open` 对缺项 Codex 模板套 `:dev-owner`、以及带 Job Object 的 `--auto-start-background` 脱管与回退 | 委托 `completed` 但仍有非终态工单（含 `resume` 跨轮 `group.work.list` 复核）返回退出码 `7` + `incompleteWorks: true` + `unfinishedWorks`；无未结单工单退 `0`；缺项 Codex 模板保留真实 `omittedTools` 与只收紧 `toolsSubset` 并附 `providerKind` 与沙箱桥接 `hint`；允许 breakaway 时关闭父测试 Job 后后台核心与端口 `16706` 仍存活，禁止 breakaway 时回退启动并向 stderr 提示 | 仅开 `open` 工单却静默退 `0`；跨轮 `resume` 漏报原 `open` 工单；伪造空 `omittedTools` 或跳过 `toolsSubset`；关闭允许 breakaway 的测试 Job 后后台核心被连带杀掉 | CLI 单测 `dev_group_incomplete_works_*`、`dev_group_open_external_preset_*`、`windows_spawn_breakaway_*` 与开发版 `desktop-shell.log` |
| CORE-S-03 | 唯一开发版已登记外部调用者（含未撤销与已撤销）；另备普通多人群（分别关闭自发反应与外部群主）与桌面/移动端双连接 | 调 `caller.direct.open` 建/复用零内部成员直聊房并测固定边界（拒 `group.member.*`/`group.update`/`group.parent.set`/`group.child.create`/`group.participant.*`/`group.owner.transfer`/`participant delegate`，许 `session.rename`）与归档后重开；启动 `aliasagent participant listen`（流式与 `--once --wait-ms`），测多连接引用计数、断连下线、Ping/Pong 超时断连、`caller.revoke` 踢线及移动端剥离 `callerId`；在直聊房经 `attachment.upload(allowAnyFile=true)` + `group.send` 发文本/图片/通用文件并重放同 `clientSendId`；对照 `participant read`（含纯附件与 `missing: true`）与 `group_external_read`（零附件路径）；外部调用者 `participant post` 核对 `completionNotice(external_message)`；在普通多人群发仅 `@外部` 与混合 `@外部 @内部` | `caller.direct.open` 幂等复用、归档后可新建；直聊房 `directExternal=true`、`ownerKind="none"`、`ownerRequired=false`、固定边界全拒而 `session.rename` 允许；直聊房与普通群仅 `@外部`（含 `reactions_enabled=false` 与 `external_owner=true`）均零模型调用直接落库并立即唤醒 `participant listen` 推 `participant.events`（`status="delivered"`）；混合 `@` 双边触发；`participant read` 返回图片与通用文件元数据且 `group_external_read` 严格不泄露附件路径；`participant post` 广播 `completionNotice.kind="external_message"`；`caller.presence`、移动端 `group.list`/`session.rename` 递归零 `callerId`；无响应 participant WS 超时自动断连下线；CLI `participant listen` 绝不读 stdin | 直聊房触发模型调用或允许增删成员/改反应开关；普通群仅 `@外部` 仍唤醒内部模型或被 `reactions_enabled=false`/`external_owner` 拦截；`group_external_read` 泄露附件路径；移动端出现 `callerId`；多连接关一条就误判离线或 `caller.revoke` 后监听不退；`participant listen` 阻塞读 stdin | Core 单测 `direct_room_*`、`normal_group_external_only_mention_*`、`participant_listen_*`、`bridge.rs::participant_ping_timeout_*`、CLI 单测 `participant_listen_args_help_and_external_guide` 与唯一开发版原群 `message.query`/`participant read`/`core.ping(activityCounts=true)` |
