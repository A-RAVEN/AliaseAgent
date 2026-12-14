## MODIFIED Requirements

### Requirement: 外部 harness 成员

组会话 SHALL 允许成员使用的模板引用 Codex 或 Antigravity 的已登记或内置执行目标（外部 harness 成员）。外部成员 SHALL 与 HTTP provider 成员走**同一套**调度：候选选择（在组、非作者、`lastReactedSeq`）、`@mention` 强制、群主路由收窄、串行/并行模式、反应轮数预算、`group.chain` 的步骤与封闭状态取值；成员选择逻辑 MUST NOT 因为成员的 provider 是外部类型而特判或跳过。外部成员的一轮 SHALL 由外部 runner 执行（见 `external-harness-agent`），MUST NOT 创建模型投影用途的 sidecar 上下文、MUST NOT 走本产品的工具循环。

#### Scenario: 外部成员首轮与后续触发
- **WHEN** 群成员使用外部执行目标参与多轮对话
- **THEN** 外部成员的上下文 SHALL 按「native-thread 增量上下文与 bootstrap」投递：通过对应协议在原生会话注入人格；首轮 turn 发 bootstrap 情境（群名册 + 触发消息），之后只投递该成员 `external_last_seq` 之后的新公开行，并 MUST 经逐成员投影过滤（他人私有行剔除、他人公开行加「Y 说：」、用户消息原样），且 MUST 去掉作者是本人的公开行。群成员名册 SHALL 每轮现读，成员增删/改名在下一轮外部输入里可见。外部成员 MUST NOT 参与本产品的层级压缩：`summary_nodes` MUST NOT 出现它的成员作用域行；它 MUST NOT 产出 `ContextBreakdown` 或占用环。

#### Scenario: 正常或强制反应轮完成
- **WHEN** 外部成员提交反应结果或遗漏交卷
- **THEN** 外部成员的反应轮 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` 且正文或合法附件非空 ⇒ 公开交卷正文与所选图片；两者均空 ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；交卷 SHALL 遵守同一有界预算，非法调用回一行 isError 结果，缺交卷时的私有提醒为「请以 group_react 收尾。」。最终公开行 SHALL 存交卷正文与已核准的公开图片引用、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

#### Scenario: 外部成员详情与生效值
- **WHEN** 用户查询群列表、查看成员或编辑覆盖
- **THEN** **界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

#### Scenario: 覆盖层与成员释放
- **WHEN** 用户调整成员覆盖或销毁成员实例
- **THEN** 外部成员的覆盖层 SHALL 应用「提示词追加」「思考强度」与「`tools` 子集」三项，与内置成员同语义（2026-12-05 用户裁定；`tools` 子集收窄该成员经 MCP 桥暴露的应用工具面）；成员编辑面板 SHALL 对外部成员提供该控件。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

#### Scenario: 任命与主持
- **WHEN** 群主变更或进入群主合并轮
- **THEN** 外部成员可担任群主。`group.update {ownerMemberId}` 对外部成员与内置成员**同语义**接受。外部群主的合并轮 SHALL 由其 runner 执行：turn 输入带路由纪律与群名册，`group_route` 经 MCP 桥交卷（三项必填与可选附件字段的 schema 与内置逐字一致；交卷纪律与 `group_react` 同款——闩锁 / `isError` 一行 / 有界纠正，提醒句为「请以 group_route 收尾。」）；自我提名过滤、空白不敏感名单匹配、波次屏障、预算计次全部复用 `group_service` 既有逻辑，MUST NOT 因群主是外部成员而特判或跳过。群主选择入口 SHALL 对外部成员照常可选。

#### Scenario: 混合组里外部成员照常反应

- **WHEN** 一个组里有一个内置成员与一个外部成员，自发反应开启，用户发一条公开消息
- **THEN** 两位成员都按既有候选规则起跑；外部成员的步骤出现在 `group.chain` 里，状态取值与内置成员一致

#### Scenario: @mention 对外部成员同样强制

- **WHEN** 用户消息 `@外部成员甲`
- **THEN** 首个反应轮「甲」无条件起跑且排最前；它的 `group_react` 结果按强制轮口径记 `replied` / `forced_pass` / `forced_empty`

#### Scenario: 并行组外部成员空闲即起跑

- **WHEN** 并行组里外部成员空闲，一条新的公开消息触发
- **THEN** 它按并行语义起跑，不阻塞其它成员；未提交附件时其公开回复只含正文、作者归属正确

#### Scenario: 只投递公开增量

- **WHEN** 外部成员上一轮之后，组里新增了一条用户消息、一条内置成员的公开回复与一条内置成员的私有工具行
- **THEN** 发给外部成员的输入含前两条（带归属）、不含私有工具行；也不含该外部成员自己此前的公开回复

#### Scenario: PASS 走结构化工具

- **WHEN** 外部成员调用 `group_react {pass:true, message:"这轮不补充"}`
- **THEN** 不写公开行、时间线看不到这句话，`group.chain` 该步为 `passed`（强制轮为 `forced_pass`）

#### Scenario: 提醒 turn 中交卷成功

- **WHEN** 外部成员一个 turn 结束时没有合法 `group_react` 交卷，随后在提醒 turn 里交卷
- **THEN** 在预算内发送单句私有提醒 turn；合法交卷后正常收尾，pass=true 时不写公开行

#### Scenario: 成员卡不画环且有外部徽标

- **WHEN** 用户打开含外部成员的组视图
- **THEN** 该成员卡没有占用环（紧凑环与完整环都没有），显示可读「外部」徽标；内置成员卡行为不变

#### Scenario: 成员视图给外部占位而非假快照

- **WHEN** 用户在成员视图里选中一个外部成员
- **THEN** 显示「上下文由实际外部执行器的原生会话管理 / 不显示占用环 / 更早的 native 历史在 thread 丢失后不可恢复」的说明；MUST NOT 显示「本次运行内没发过言」，MUST NOT 用历史拼一份 system/messages/tools

#### Scenario: 移除外部成员回收进程

- **WHEN** 用户移除一个外部成员
- **THEN** 组先停链、该成员实例被销毁、其 App Server 进程被关闭（不留孤儿）；历史公开行仍按成员 id 归属

#### Scenario: 覆盖层三项同内置语义

- **WHEN** 用户给外部成员设置提示词追加、思考强度与 `tools` 子集并保存
- **THEN** 下一次外部输入含追加提示词、外部 harness 收到对应思考档，且该成员经桥 `tools/list` 只见到子集内的应用工具；成员编辑面板对外部成员提供工具子集控件

#### Scenario: 外部成员可被设为群主并主持路由

- **WHEN** 用户把一个外部成员设为群主（`group.update {ownerMemberId: 外部成员}`）并发送一条公开消息
- **THEN** 群主合并轮在外部 runner 上执行，`group_route` 经桥交卷；选中成员的收窄起跑、波次屏障与预算计次与内置群主逐字一致

#### Scenario: 混合群轮换群主
- **WHEN** 网关、Codex、两个 Antigravity 成员先按点名、自由反应、串行及并行发言，再依次升任和撤换 Antigravity 群主
- **THEN** 首个非定向触发即可按当前群主路由一次，旧群主恢复普通权限，保持各自原生历史和水位。公开回复、沉默、私有过程、公告和成员覆盖与 Codex 同义

## ADDED Requirements

### Requirement: Antigravity 在正式群聊遵守现有工作授权
Antigravity SHALL 共享现行群角色、任务、豁免、认领、撤权、交卷和纠正预算。原生命令、文件、网络、插件、子代理及其他连接均不得绕开应用授权。已获授权工作可通过所选工具实际执行。不得按运行器名称取消成员或群主资格。

#### Scenario: 工作完整周期
- **WHEN** 同一成员在未认领、正式认领、交付撤权三个阶段尝试写文件
- **THEN** 仅授权有效且工具可用时产生写入，其他阶段保留既有拒绝语义，合法调查豁免、提议、群内沟通和交卷保持可用，另一成员不能借用授权

#### Scenario: 懒加载、漏交卷和连接故障
- **WHEN** 工具延迟加载、模型未交卷或本轮工具桥断线
- **THEN** 通过实际连接与调用证据区分三者，不因首屏没列出工具而提前失败。目录可用但漏交卷走原有纠正预算，连接故障先在未投递边界恢复，确实不可用时报告受影响的步骤，不重复派工或撤销群主
