# 群聊交卷纠正验收

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-09，Windows 原生桌面客户端与已配对的 Android 15 模拟器在同一隔离核心上用鼠标操作。普通成员「小林」与群主 `general` 使用本地固定响应网关，可重复触发缺少结构化交卷、延迟以及有效交卷。外部成员 C 使用本机真实 Codex 进程。Android 真机未测。

在同一条「@小林 请整理这次会议的待办事项。」下，两端都显示小林已自动纠正四次；恢复后该触发下出现一条署名小林的公开回复。手机另一次从发言人下拉定向发送 `Ok` 后，暂停只在步骤卡提示；结束后两端均保留上一条公开回复，结束的步骤不再提供操作。[Windows 暂停](evidence/mouse/pc-member-pause-final.jpg) · [手机暂停](evidence/mouse/android-member-pause-final.jpg) · [恢复后的一条回复](evidence/mouse/android-one-reply-final.jpg) · [手机发送者暂停](evidence/mouse/android-sender-pause-final.jpg) · [手机结束](evidence/mouse/android-member-ended-final.jpg) · [Windows 读回](evidence/mouse/pc-mobile-step-ended.jpg)

## 双端检查点与截图

下表对应 [162 项桌面与 Android 操作基线](../2026-12-19-add-android-mobile-client/gui-parity.md)。Windows、Android 的记录只描述本轮现场操作和读回。截图中的组名 `Hi`、成员 `general`、已移除成员 A 属于第一组测试；小林和 C 属于另一个原为空的隔离群。两组的历史回复数不能相加。

| 编号与操作 | Windows | Android 15 模拟器 | 完成范围 |
| --- | --- | --- | --- |
| G24 不点名发送与群主路由 | 发言人留空，发送 `Desktop group correction check`。群主在四次纠正后暂停；手机恢复该步后，Windows 时间线读回署名 general 的回复。[草稿](evidence/mouse/pc-message-draft.jpg) · [群主暂停](evidence/mouse/pc-trigger-pause.jpg) · [恢复后读回](evidence/mouse/pc-after-android-retry.jpg) | 发言人留空发送 `S`，同一群主在两端显示暂停。Windows 恢复后显示「群主路由：无人需要回应」，手机在 `S` 下读到 general 的回复。[手机暂停](evidence/mouse/android-owner-paused.jpg) · [Windows 同一步](evidence/mouse/pc-owner-paused.jpg) · [Windows 路由](evidence/mouse/pc-retry-result.jpg) · [手机读回](evidence/mouse/android-after-pc-retry.jpg) | 两端已触发群主路径，已核对路由选空与公开结果。多成员派单顺序未在本轮窗口逐项复验。 |
| G25 定向成员、恢复与结束 | 输入 `@小林` 触发普通成员步骤，出现带成员名、次数、重试和结束操作的卡片。Windows 读回小林的公开回复。[Windows 暂停](evidence/mouse/pc-member-pause-final.jpg) · [Windows 时间线](evidence/mouse/pc-codex-public-result.jpg) | 下拉选中小林并发送 `Ok`。截图保留发言人选中值、暂停卡和输入区。点「结束此步骤」后卡片收起操作，Windows 读回同一结果。[定向发送](evidence/mouse/android-sender-pause-final.jpg) · [手机结束](evidence/mouse/android-member-ended-final.jpg) · [Windows 读回](evidence/mouse/pc-mobile-step-ended.jpg) | 两端已核对成员归属、恢复后发言与结束。另在 general 步骤核对手机发起恢复、Windows 发起结束，见下表。 |
| G26 取消运行中的群反应链 | 发送延迟消息，反应链在运行时显示群主不可修改；点击取消后，状态为已取消。[运行中](evidence/mouse/pc-running-before-cancel.jpg) · [已取消](evidence/mouse/pc-cancelled.jpg) | 反应链进行中显示「正在反应：小林」及「不能改群主」，并有取消按钮；取消后群详情中的运行标记和禁改提示消失；返回群聊，最后一条用户消息 Q 下没有新的公开回复，发送回执显示「已取消」。[手机运行中与群主锁定](evidence/mouse/android-owner-locked.jpg) · [取消后的群详情](evidence/mouse/android-cancel-details.jpg) · [手机回执与时间线](evidence/mouse/android-cancelled-final.jpg) | 双端通过。两端均核对运行中禁改群主及取消后的终态。 |
| G27 群反应链条件提示 | 桌面分别显示「被点名的成员没有回应」、成员小周失败、全员失败以及已达轮数上限。真实 Codex 与网关成员同场时，C 成功提交后，小林的暂停仍然可处理。[强制沉默](evidence/mouse/pc-forced-pass.jpg) · [部分失败](evidence/mouse/pc-partial-failure.jpg) · [反应链失败](evidence/mouse/pc-chain-failure.jpg) · [轮数上限](evidence/mouse/pc-round-cap.jpg) · [同群成功与暂停](evidence/mouse/pc-codex-public-result.jpg) | 手机点名 general 并触发结构化沉默，切换受控网关响应后也验证真实执行错误保留「失败」回执。两端均观察到部分失败、全员失败及轮数上限。[强制沉默](evidence/mouse/android-forced-pass.jpg) · [部分失败](evidence/mouse/android-partial-failure.jpg) · [反应链失败](evidence/mouse/android-chain-failure.jpg) · [轮数上限](evidence/mouse/android-round-cap.jpg) | 四类条件提示均在双端核对。强制空消息与沉默共用同一提示，本轮界面触发使用 pass=true。 |
| G29 进入与切换成员视图 | 从群视图进入成员页，切换成员时显示对应成员的记录。[general 成员页](evidence/mouse/pc-member-view.jpg) · [C 成员页](evidence/mouse/pc-codex-member-result.jpg) | 在包含小林及 C 的群内，从 C 切回小林后，页面显示小林的历史发言、上下文与已结束步骤。[C 成员页](evidence/mouse/android-codex-context.jpg) · [切回小林](evidence/mouse/android-select-local-member.jpg) | 两端已测进入与切换；连续返回每一层的位置恢复未在本轮单独留图。 |
| G30 成员上下文、公开与私有记录 | 网关成员页有公开历史、上下文计量及原始 JSON；C 成员页展示其公开发言和一项私有工具过程。[网关成员上下文](evidence/mouse/pc-member-view.jpg) · [C 私有活动](evidence/mouse/pc-codex-tool-detail.jpg) | 小林可展开真实上下文，查看 `system` 和 `messages`；切换到 C 后可展开本人的交卷记录。[小林完整上下文](evidence/mouse/android-full-context.jpg) · [C 私有活动](evidence/mouse/android-codex-tool-detail.jpg) | 部分。两端读到成员对应的内容。本轮未展开并逐字核对已保存提示词，也未对所有其他成员逐条验证私有记录隔离。 |
| G31 外部 Codex 成员 | 从 C 的原生上下文说明页返回群聊，点名 C；时间线中回复署名 C。成员视图展开「执行过程 1 次调用」，显示完成的 `mcp:aliasagent/group_react`。[上下文说明](evidence/mouse/pc-codex-context.jpg) · [触发](evidence/mouse/pc-codex-trigger.jpg) · [公开回复](evidence/mouse/pc-codex-public-result.jpg) · [私有交卷](evidence/mouse/pc-codex-tool-detail.jpg) | 创建本地 Codex 模板 C，并将 C 加入群；成员页说明上下文由原生 thread 管理。收到桌面发起的回合后，在手机读回同一条公开发言和完成的私有交卷。[已保存模板](evidence/mouse/android-codex-template-saved.jpg) · [外部成员名单](evidence/mouse/android-codex-member-added.jpg) · [说明](evidence/mouse/android-codex-context.jpg) · [工具详情](evidence/mouse/android-codex-tool-detail.jpg) | 两端已核对原生上下文说明、公开发言与私有交卷。外部成员添加在 Android 执行，Windows 读回。 |

### 跨端操作补充索引

| 实际路径 | 对应证据 |
| --- | --- |
| Windows 准备网关成员 | 新群里右侧成员名单可见小林，随后发出会议任务。[成员名单](evidence/mouse/pc-fixture-member.jpg) · [任务与暂停](evidence/mouse/pc-member-pause-final.jpg) |
| Android 为后续取消用例指定群主 | 群主下拉显示小林，成员卡显示群主徽标，C 保留外部成员标记。[小林已设为群主](evidence/mouse/android-owner-set.jpg) · [Hi 群清除群主后测试并行](evidence/mouse/android-unset-owner.jpg) |
| Android 重连并进入暂停成员页，点结束，Windows 读回 | 手机群聊与成员详情的四次纠正一致；结束后成员页及桌面卡片都收起操作。[手机重连](evidence/mouse/android-reconnected-member-pause.jpg) · [成员详情](evidence/mouse/android-member-detail.jpg) · [手机结束后](evidence/mouse/android-ended-member.jpg) · [Windows 同步](evidence/mouse/pc-after-android-end.jpg) |
| Windows 触发群主，Android 从成员页恢复，Windows 读回 | 手机的群主提示明确为「没有提交路由决定」。恢复后手机列出署名 general 的公开发言，Windows 在原触发下显示新的公开回复。[手机看到桌面触发](evidence/mouse/android-pc-trigger-in-member-view.jpg) · [手机恢复结果](evidence/mouse/android-retry-result.jpg) · [Windows 时间线](evidence/mouse/pc-after-android-retry.jpg) |
| Windows 在带群主的群中发送含 @general 的消息后结束群主步骤 | `@general Desktop member check` 下出现暂停卡，结束后原位显示「本次纠正已结束」。[点名与暂停](evidence/mouse/pc-directed-member-pause.jpg) · [结束后](evidence/mouse/pc-ended-step.jpg) |
| 小林从暂停到一次公开结果 | 同一会议任务的首次截图只有触发与暂停；恢复后手机显示一条署名小林的回复。随后的 `Ok` 属于另一条触发。[两端暂停之一](evidence/mouse/android-member-pause-final.jpg) · [一次公开回复](evidence/mouse/android-one-reply-final.jpg) · [另一条触发](evidence/mouse/android-sender-pause-final.jpg) |

## 其余基线和证据边界

群主小林收到「请群主分配本轮任务」后，测试网关连续五次返回成员工具 `group_react`。Windows 和 Android 在同一触发下均显示「群主使用了错误的交卷工具，已自动纠正 4 次」。在 Windows 通过群详情切换工作路径至隔离目录「换根验收」后，已打开的 Android 群聊同步显示「本次已结束，可重新点名」，两端均撤下重试与结束按钮。此前 C 的公开发言仍然可见。[Windows 暂停](evidence/mouse/pc-wrong-tool-paused.jpg) · [Android 暂停](evidence/mouse/android-wrong-tool-paused.jpg) · [Windows 切换路径后](evidence/mouse/pc-workspace-expired.jpg) · [Android 同步结果](evidence/mouse/android-workspace-expired.jpg)

上表列出 G24–G27、G29–G31 共 7 个重点编号。其余 155 行按原编号列在下表。本轮随流程发生的模板保存、加成员、浏览名单等准备操作有截图，未按这些行的全部前置和检查点另行验收。原基线中的历史通过、部分、待验及不适用继续保留。[原始逐项记录](../2026-12-19-add-android-mobile-client/gui-parity.md)

| 基线范围 | 项数 | 本轮状态 |
| --- | ---: | --- |
| L01–L14、W01–W05、M01–M12、N01–N11 | 42 | 窗口、首启、移动访问及 Android 原生接入未逐项重测。 |
| P01–P13、T01–T16、R01–R13、A01–A03 | 45 | 配置、模板、素材、身份未逐项重测。T03 的本地 Codex 模板已作为 G31 准备条件保存；目录不可用时的手填及档位组合待验。 |
| S01–S30 | 30 | 单聊未逐项重测。 |
| G01–G23、G28、G32–G33 | 26 | 未逐项重测。在空群准备成员、查看名单的现场见上表；历史翻页、错误恢复等仍沿用原基线。 |
| V01–V12 | 12 | 消息、文件和浏览器预览未逐项重测。 |

**另行记录的界面现象。** Windows 和 Android 都把 `turn/moderationMetadata` 显示为「未知通知类型」。C 的同一次公开回复可见，私有区显示已完成的 `group_react`。用户消息虽要求读取时间，截图中的工具清单只能确认这一次交卷；时间工具是否执行没有现场证据。[Windows 私有记录](evidence/mouse/pc-codex-tool-detail.jpg) · [Android 私有记录](evidence/mouse/android-codex-tool-detail.jpg)

截图可核对界面显示的四次纠正、按钮、作者及终态。模型请求次数、同一尝试令牌的并发消费以及旧工具副作用是否重放，需要结合自动化回归核对。网关夹具从首次请求到暂停共收到 5 次模型请求，用户点重试时才收到第 6 次。真实 Codex 的连续非法交卷与迟到结果在协议集成测试中用固定响应覆盖。

## 测试结果

- 归档时将待提交文件单独导出，隔离工作区内的其他开发改动。对该副本复跑群主、成员、网关、Codex、配对 RPC 与群聊文档共八个测试文件，123 项通过、1 项跳过。归档内 53 张现场截图及报告链接已核对。任务 2.3 保留待验。
- 最终前端套件 367 项通过，生产构建成功。OpenSpec 严格校验通过。
- 网关定向回归 60 项通过。Codex 外部桥和 runner 专项覆盖原生 turn 与 MCP 重传。配对分发器、步骤并发与目录切换两组测试 47 项通过。群聊及管理端文档 24 项通过。不同专项运行含重叠文件，未合计。
- 全量 旧界面框架 VM 在开发过程中启动，一轮结果为 1,866 通过、9 跳过、20 失败。最终源单独复跑群 RPC 时 36/36 通过。错用交卷工具、管理端 RPC 文档及群聊指南的原失败用例也已在后续运行通过。
- 仍有 12 项失败，涉及数据库旧迁移断言（3）、子 Agent 空响应（1）、Provider 配置（1）、其他 OpenSpec 提案的测试路径（1）、用户文档（3）、聊天加载文档（1）、旧流式请求（2）。当前仓库全量回归未通过。全仓 旧核心 静态分析报告 9 个错误，均来自既有 checkpoint 4/5 的 NativeCallable 回调签名。
