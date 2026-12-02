## ADDED Requirements

### Requirement: 外部 harness 成员

组会话 SHALL 允许成员使用的模板引用 **`kind: "codex"` 的 provider**（外部 harness 成员）。外部成员 SHALL 与 HTTP provider 成员走**同一套**调度：候选选择（在组、非作者、`lastReactedSeq`）、`@mention` 强制、群主路由收窄、串行/并行模式、反应轮数预算、`group.chain` 的步骤与封闭状态取值；成员选择逻辑 MUST NOT 因为成员的 provider 是 Codex 型而特判或跳过。外部成员的一轮 SHALL 由外部 runner 执行（见 `external-harness-agent`），MUST NOT 创建 sidecar 上下文、MUST NOT 走本产品的工具循环。

外部成员的上下文 SHALL 按「native-thread 增量上下文与 bootstrap」投递：`thread/start` 带人格；首轮 turn 发 bootstrap 情境（群名册 + 触发消息），之后只投递该成员 `external_last_seq` 之后的新公开行，并 MUST 经逐成员投影过滤（他人私有行剔除、他人公开行加「Y 说：」、用户消息原样），且 MUST 去掉作者是本人的公开行。群成员名册 SHALL 每轮现读，成员增删/改名在下一轮外部输入里可见。外部成员 MUST NOT 参与本产品的层级压缩：`summary_nodes` MUST NOT 出现它的成员作用域行；它 MUST NOT 产出 `ContextBreakdown` 或占用环。

外部成员的反应轮 SHALL 通过 MCP 工具 `group_react` 表达沉默/发言（见「作为 MCP server 的 group_react 桥」），语义与内置完全一致：`pass=true` ⇒ 不写公开行；`pass=false` + 非空 `message` ⇒ 公开 `message`；空 `message` ⇒ `empty` / `forced_empty`；强制轮 `pass=true` ⇒ `forced_pass`；缺调用按 `kMaxGroupReactRetries` 纠正后仍不合规记 `failed`。最终公开行 SHALL 只存正文、`author` 为该成员 id、`visibility=public`；思考与工具过程 SHALL 落 `private-to-author` 行。MUST NOT 回退到文本 `[PASS]` 匹配。

**界面（覆盖既有「成员卡必须有占用环」「成员视图按快照显示」的适用范围）**：外部成员的成员卡 MUST NOT 画占用环（紧凑环与完整环都不画），SHALL 显示可读的「外部」徽标（文本，非仅颜色）；工作状态徽标照旧。`group.view` 对外部成员 MUST NOT 返回用历史拼的假快照，也 MUST NOT 复用「本次运行内没发过言」的文案；它 SHALL 返回外部占位（`external: true` 与一段可读说明：上下文由外部 harness 原生 thread 管理、本视图不显示占用环、thread 丢失后更早的 native 历史不可恢复）。`group.list` 的成员 `effective` 对外部成员 SHALL 给 `{providerKind, model, thinkingEffort}` 一类可读字段，MUST NOT 声称它使用本产品的工具清单或窗口；成员编辑面板的「生效结果」对外部成员 MUST NOT 渲染本产品的工具清单/思考模式，SHALL 改为显示 provider 类型、模型、思考强度与一句「工具由外部 harness 自带」。

外部成员的覆盖层 SHALL 只应用「提示词追加」与「思考强度」；`tools` 子集对外部成员不适用：成员编辑面板 MUST NOT 提供该控件，手写覆盖层里若带 `tools` SHALL 被忽略并打一行日志（MUST NOT 静默改变行为，也 MUST NOT 因此拒绝保存）。移除外部成员、删除组、删除会话与应用停机 SHALL 按实例生命周期回收其外部进程（见 `external-harness-agent`），MUST NOT 留下孤儿。

**v1 群主限制（覆盖既有「群主可指定给任意未移除成员」的适用范围）**：外部成员 MUST NOT 担任群主。`group.update {ownerMemberId}` 的目标成员的模板 provider 是 Codex 型时 SHALL 返回可归因错误（点名「外部成员暂不能担任群主」）；群主选择入口 SHALL 对外部成员禁用并给出可读原因；若数据库里已有外部成员作为 owner（手改库 / 旧数据），路由 SHALL 以可归因错误拒绝该次触发并点名原因，MUST NOT 静默回退全员、MUST NOT 换成别的成员。用户文档 SHALL 写明这条限制。

#### Scenario: 混合组里外部成员照常反应

- **WHEN** 一个组里有一个内置成员与一个外部成员，自发反应开启，用户发一条公开消息
- **THEN** 两位成员都按既有候选规则起跑；外部成员的步骤出现在 `group.chain` 里，状态取值与内置成员一致

#### Scenario: @mention 对外部成员同样强制

- **WHEN** 用户消息 `@外部成员甲`
- **THEN** 首个反应轮「甲」无条件起跑且排最前；它的 `group_react` 结果按强制轮口径记 `replied` / `forced_pass` / `forced_empty`

#### Scenario: 并行组外部成员空闲即起跑

- **WHEN** 并行组里外部成员空闲，一条新的公开消息触发
- **THEN** 它按并行语义起跑，不阻塞其它成员；其公开回复仍只含正文、作者归属正确

#### Scenario: 只投递公开增量

- **WHEN** 外部成员上一轮之后，组里新增了一条用户消息、一条内置成员的公开回复与一条内置成员的私有工具行
- **THEN** 发给外部成员的输入含前两条（带归属）、不含私有工具行；也不含该外部成员自己此前的公开回复

#### Scenario: PASS 走结构化工具

- **WHEN** 外部成员调用 `group_react {pass:true, message:"这轮不补充"}`
- **THEN** 不写公开行、时间线看不到这句话，`group.chain` 该步为 `passed`（强制轮为 `forced_pass`）

#### Scenario: 缺 PASS 调用先纠正后失败

- **WHEN** 外部成员一轮结束时没有调用 `group_react`
- **THEN** 按 `kMaxGroupReactRetries` 追加纠正轮；仍不调用则记 `failed` 且 `error` 含 `missing_group_react`，不写公开行

#### Scenario: 成员卡不画环且有外部徽标

- **WHEN** 用户打开含外部成员的组视图
- **THEN** 该成员卡没有占用环（紧凑环与完整环都没有），显示可读「外部」徽标；内置成员卡行为不变

#### Scenario: 成员视图给外部占位而非假快照

- **WHEN** 用户在成员视图里选中一个外部成员
- **THEN** 显示「上下文由 Codex 原生 thread 管理 / 不显示占用环 / 更早的 native 历史在 thread 丢失后不可恢复」的说明；MUST NOT 显示「本次运行内没发过言」，MUST NOT 用历史拼一份 system/messages/tools

#### Scenario: 移除外部成员回收进程

- **WHEN** 用户移除一个外部成员
- **THEN** 组先停链、该成员实例被销毁、其 App Server 进程被关闭（不留孤儿）；历史公开行仍按成员 id 归属

#### Scenario: 覆盖层只应用两项

- **WHEN** 用户给外部成员设置提示词追加与思考强度并保存
- **THEN** 下一次外部输入含追加提示词、外部 harness 收到对应思考档；成员编辑面板没有工具子集控件，手写覆盖层里的 `tools` 被忽略并留一行日志

#### Scenario: 外部成员不能被设为群主

- **WHEN** 用户尝试把一个外部成员设为群主（`group.update {ownerMemberId: 外部成员}`）
- **THEN** 请求被可归因拒绝，错误文本说明外部成员暂不能担任群主；群主字段不变，反应链不启动
