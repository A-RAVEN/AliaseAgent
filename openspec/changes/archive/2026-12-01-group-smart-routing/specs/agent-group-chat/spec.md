## ADDED Requirements

### Requirement: 群主与发言路由

每个组会话 SHALL 有一个可空的群主字段 `owner_member_id`（`sessions` 表列，JSON `ownerMemberId`；NULL = 无群主）。**群主是该组的一名普通未移除成员**，额外承担发言编排职责；**指定群主即开启发言路由**，无群主（含全部迁移组与默认新建组）= 无编排 = 既有「全员可反应」行为逐字不变。群主身份 SHALL 可指定给任意未移除成员；`group.update {ownerMemberId}`：值必须是该组未移除成员 id（否则 `-32602` 点名原因）；显式 `null` = 取消群主；字段缺席 = 不改；链运行中改 SHALL 返回可归因 busy。它是组设置（DB 列），MUST NOT 是 `config.json` 键；一个组 MUST NOT 有多个群主。

**发言路由（群主职责 v1）**：自发反应开启且组有群主时，每条公开消息触发反应前 SHALL 先执行一次**无状态路由调用**：以**群主的生效 provider/model + 生效提示词**（模板 + 覆盖层，复用既有生效配置解析）加路由指令段执行；输入 = 触发消息正文 + 成员名单（**只含显示名**——模板名/角色名 MUST NOT 进入该调用的 systemPrompt/messagesJson，与「成员自我身份锚」的 `agentTypeName` 禁入模型请求一致）+ 最近若干条公开行（实现起点 5 条，live 校准后回填依据，校准前不当定论）；输出 = 严格 JSON `{"react": ["显示名", ...]}`（有序 = 起跑优先级；空数组 = 无人需要反应）。该调用 MUST NOT 复用群主成员的会话视图/历史（路由脑与成员脑分离）、MUST NOT 写任何公开/私有消息行、无持久状态；调用经 sidecar 网关、token 计量可观察。

**群主是普通成员**：群主 SHALL 照常出现在成员名单、照常参与反应（它自己也是被路由对象，可被选中、可 PASS）、其成员起跑照常计预算；**只有路由调用本身不耗 `maxRounds`**（外部类比：AutoGen selector 不计入 max_round——本地文档未验证，仅作类比不作依据）。选中 ≠ 必说：被选中成员仍按结构化 `group_react` 自决。

**候选收窄与优先级**：有群主时，「公开消息触发反应轮」的成员选择规则收窄为 **群主路由选中子集 ∩ 既有规则**（在组、非作者、`lastReactedSeq` < 触发 seq）；「群聊并行反应模式」（`group-parallel-reactions` ADDED）① 规划的选人规则同样收窄——并行规划从本条已收窄的候选集取子集，MUST NOT 绕过路由直接按「在组、非作者、lastReactedSeq、当前空闲」全员起跑。本条显式限定上述两条要求的适用范围（前者正被 `group-parallel-reactions` 修改，归档顺序 parallel → 本 change，不做第二重 MODIFIED）。**首个反应轮的 `@mention` 点名成员**（本次发送用户文本里被 `@显示名` 点名，与主 spec 的作用域一致：mention 强制只作用首个反应轮、消费一次即清空）SHALL 无条件并入候选且排最前——必应是硬语义，群主无权否决；后续反应轮不再因该次点名强制。`speaker` 定向轮与安静态 `@mention` 定向轮 MUST NOT 经过路由。串行与并行模式都适用。路由返回空数组且无 mention ⇒ 无候选 ⇒ 链以 `all_passed` 收尾。

**纠正重试与可见降级**：路由输出解析失败或含不存在的成员名 ⇒ 按既有纠正重试先例（最多 2 次，出处 `kMaxGroupReactRetries`）回投纠正；仍非法 ⇒ **降级为全员可反应**并记 `fallback: true` + `reason`；群主模型调用失败 ⇒ 同样降级。降级 SHALL 在 `routingDecisions`（`reason` 字段）与核心日志可见，MUST NOT 静默。链 MUST NOT 因路由失败阻塞或进入 `failed`。

**群主生命周期**：移除群主成员时 SHALL 清空 `owner_member_id`——清空 SHALL 下沉到成员软删（`softRemove`）的同一事务内，覆盖全部软删路径（含加成员失败回滚），不留悬空引用；界面 SHALL 可见提示「群主已被移除，编排已关闭」，后续触发回退全员反应。指定/取消群主 SHALL 用**原子条件写入**（写时复核目标仍是未移除成员，如 `UPDATE ... WHERE EXISTS(...)`），防止与并发移除交错产生悬空。群主换模板/覆盖层 = 链中**编辑成员**，走既有「先停链再执行」级联（不是组设置的 busy 口径）；下一次链的路由按新生效配置执行。

**预算口径**：群主路由调用本身 MUST NOT 消耗 `maxRounds`（它不是成员起跑）。被选中成员的起跑按既有模式口径计数：**并行模式**每起跑一名自愿成员计 1 份；**串行模式**按既有「每反应轮计 1」口径（一轮跑完该批全部选中成员只计 1 轮）——本 change 不改变任何一种既有计数方式。选中 ≠ 必说：被选中成员仍按结构化 `group_react` 自决。

**可归因**：`group.chain` SHALL 新增 additive 字段 `routingDecisions`（数组；每项 `{triggerSeq, ownerMemberId, selectedMemberIds, fallback, reason, model, inputTokens, outputTokens}`，`reason` 为可空字符串——降级原因 / 选空说明等）；`group.chain` 既有字段与 `steps` 封闭枚举不变（路由记录 MUST NOT 进 steps）。web 链活动指示 SHALL 显示最近一次群主路由选择（「群主路由：乙、丙」/「群主路由：全员（降级）」/ 无群主不显示），断线重连经 `group.chain` 恢复；成员卡 SHALL 给群主显示「群主」徽标（可读文本，非仅颜色）。

#### Scenario: 指定群主即开启路由

- **WHEN** 用户把成员「甲」设为群主（`group.update {ownerMemberId: 甲}`），随后一条只与经济相关的消息触发反应
- **THEN** 先以甲的生效模型与人格执行路由；若选中「丙」，只有「丙」起跑，「乙」零调用零预算；`routingDecisions` 记 `{ownerMemberId: 甲, selectedMemberIds: [丙], fallback: false}`

#### Scenario: 群主是普通成员

- **WHEN** 群主「甲」被自己的路由选中，且本轮无 `@甲` 点名
- **THEN** 「甲」照常起跑反应、照常计预算、可照常 `group_react {pass: true}`（选中 ≠ 必说）；它不因是群主而必读每条消息

#### Scenario: 群主被 @ 点名时按 mention 强制口径

- **WHEN** 用户消息 `@甲` 点名身为群主的「甲」
- **THEN** 「甲」按既有 mention 强制语义起跑且排最前（首个反应轮必应；`forced_pass` / `forced_empty` 按既有口径记为失败、不是「已回应」）——mention 支不适用「可照常 PASS」

#### Scenario: mention 必应在群主路由之上（首个反应轮）

- **WHEN** 用户消息 `@乙`（本次发送用户文本点名）但群主路由只选了「丙」
- **THEN** 首个反应轮「乙」无条件起跑且排最前（mention 强制），「丙」按路由起跑；群主无权否决点名；后续反应轮不再因该次点名强制「乙」

#### Scenario: 定向轮不经过路由

- **WHEN** 客户端带 `speaker` 点名「甲」发送（或安静态 `@mention` 定向）
- **THEN** 不执行路由调用，「甲」直接起跑

#### Scenario: 路由选空即自然收敛

- **WHEN** 群主路由对一条消息返回 `{"react": []}` 且文本无 mention
- **THEN** 无成员起跑，链以 `stopReason = all_passed` 收尾；`routingDecisions` 记 `selectedMemberIds: []`

#### Scenario: 非法输出重试后降级全员

- **WHEN** 群主路由连续输出无法解析/含未知成员名（重试 2 次后仍非法）
- **THEN** 本触发降级为全员可反应，`routingDecisions` 记 `fallback: true` 与原因，核心日志写一行；链正常继续

#### Scenario: 群主模型调用失败不阻塞链

- **WHEN** 路由调用返回 provider 错误
- **THEN** 降级全员可反应（记 `fallback: true`），链不进入 `failed`、不阻塞

#### Scenario: 路由不耗预算、成员起跑按模式口径计（并行模式）

- **WHEN** 有群主的**并行**组 `maxRounds = 2`，一次触发经路由选中 2 名成员起跑
- **THEN** 预算消耗 = 2（每次成员起跑计 1），群主路由调用本身不计；`group.chain.rounds = 2`

#### Scenario: 串行组按既有每轮计 1 口径

- **WHEN** 有群主的**串行**组 `maxRounds = 2`，一次触发经路由选中 2 名成员
- **THEN** 这 2 名成员在同一反应轮内跑完，预算消耗 = 1 轮（`group.chain.rounds = 1`，与并行化前串行口径逐字一致）；群主路由调用本身不计

#### Scenario: 移除群主级联清空

- **WHEN** 用户移除身为群主的成员「甲」
- **THEN** 链先停（既有级联），`owner_member_id` 同事务清空，界面提示「群主已被移除，编排已关闭」；后续触发回退全员反应，`group.list` 的 `ownerMemberId` 为 null

#### Scenario: 换群主模板即换编排大脑

- **WHEN** 用户给群主「甲」换模板（或改覆盖层提示词）并保存
- **THEN** 该编辑按既有「链中编辑成员先停链再执行」级联处理（不是组设置的 busy 口径）；下一条链的路由调用按甲的新生效配置（新模型/新提示词）执行

#### Scenario: 无群主逐字现状

- **WHEN** 组 `owner_member_id` 为 NULL（含全部迁移组与默认新建组）
- **THEN** 每条触发的候选 = 既有全员规则，无路由调用、无 `routingDecisions` 记录，行为与本功能引入前逐字一致

### Requirement: 群主管理界面

web 组视图 SHALL 提供群主管理：成员名单/成员卡上可把任一未移除成员**设为群主**（走 `group.update {ownerMemberId}`）与**取消群主**（`ownerMemberId: null`），链运行中禁用；群主成员卡显示「群主」徽标（可读文本，非仅颜色）。组设置区 SHALL 显示当前群主（名字或「未设置」）及其含义（指定即开启发言路由 + 每次触发多一次群主模型调用）。链活动指示按「群主与发言路由」要求显示最近路由选择。

#### Scenario: 设为群主与取消

- **WHEN** 用户在成员「乙」的卡上点「设为群主」，随后又点「取消群主」
- **THEN** 两次都走 `group.update`（第一次 `ownerMemberId: 乙`、第二次 `null`）并持久化；乙的卡出现/消失「群主」徽标；组设置区显示当前群主随之变化

#### Scenario: 群主徽标可读

- **WHEN** 组有群主「乙」
- **THEN** 乙的成员卡显示可读「群主」徽标（读屏可达，非仅颜色区分）；其它成员卡无徽标

#### Scenario: 链运行中群主管理禁用

- **WHEN** 反应链运行中
- **THEN** 「设为群主」/「取消群主」入口禁用并给出可读原因（同既有组设置的链中 busy 口径）