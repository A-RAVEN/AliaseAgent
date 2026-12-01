## Context

群聊自发反应（`group-reactive-mode`，已归档）当前是**轮内串行**：每条公开消息触发一轮，轮内成员按序各跑一轮、后跑成员视图含先跑成员回复，下一轮触发取轮末最后一条公开 seq；每组一个吸收式执行器（`group.send` 永不 busy、用户触发在轮边界被吸收并重置预算）；收敛 = all_passed / 每条用户触发的 `maxRounds` 预算（round_cap）/ no_members；成员轮硬失败中止整链；`group.list` 暴露 `busy` / `runningMemberId`。

用户痛点（2026-11-28 explore 拍板）：串行下慢成员（30 分钟长任务）挡住所有人。方向已钉死：无屏障独立反应、queue 投递、quiescent 收敛、预算闸新不闸旧、react-to-latest、硬不变量（自动收敛只 drain 不取消；group.send 永不 busy；每组单吸收式执行器——台账 #27/#28 不推翻）。

关键既有事实（已核代码/规范）：成员 = 模板 + 会话级覆盖层，实例各自独立（`handle=<groupId>::<memberId>`）；每成员轮机制（`assembleMemberView` 按需装配、`lastReactedSeq` 逐成员记录、结构化 `group_react` PASS）与并行化正交，原样复用；`sessions` 表已承载组设置（`reactions_enabled` v9→v11、`max_reaction_rounds`、`workspace` v11→v12），当前 schema v12。

## Goals / Non-Goals

**Goals:**
- 并行开启的组：成员空闲即起跑、并行干活，慢成员只占用自己不挡别人。
- 串行模式（`parallel_enabled=false`）行为**逐字不变**——所有既有串行测试不改断言即绿。
- 收敛可判定（quiescent）、预算语义安全（只闸新、不取消在途）、失败隔离、写不交错（文件写排队）。
- 全程可观察：`runningMemberIds` 复数、steps 带成员归属、完成顺序可见。

**Non-Goals:**
- 不做轮中重投影（同伴回复轮中插入在途成员的视图）——queue/catch-up 语义已拍板。
- 不改每成员轮内部（装配、投影、压缩、PASS、提示词常量）。
- 不给 `run_command` 加组级锁（任意命令无法安全串行化，记为已知限制）。
- 不做跨组调度、不改子 agent、不改单聊。
- 不新增 `config.json` 键（开关是 `sessions` 列）；不发明并发上限魔数（上限 = 可反应成员数，见 D2）。

## Decisions

**D1 — 开关与迁移沿用 `reactionsEnabled` 先例。** `sessions.parallel_enabled`（INTEGER 0/1，schema v12→v13 `ADD COLUMN`）：新建组默认 1（开启）；**迁移把既有组行回填 0**（升级不改变旧组体验）；单聊行带列不影响行为。`group.create` MAY 带 `parallelEnabled`；`group.update` 可改；链运行中改 ⇒ 可归因 busy（不排队、不改到链中途）。它是组设置（DB 列），不是 `config.json` 键。（拍板记录把「每组 parallel 开关」列为**待敲定（倾向）沿用 reactionsEnabled 迁移**；本提案按该倾向裁定为定论。）**配套夹具口径（对抗验证 C1 补）**：产品默认开 ≠ 测试夹具默认开——`group-reactive-mode` 任务 0.3 的先例是「夹具缺省 false、注释写明夹具口径非产品默认」；本 change 同样落 tasks（两个群聊 harness 加 `parallelEnabled` 形参、夹具缺省 false），否则既有串行用例（建组不传开关）会被新建默认 1 带进并行模式、串行断言必红。

**D2 — 事件驱动执行器（并行开启时）。** 每组仍**只有一个执行器**（台账 #27/#28 不推翻），但内部从「中央轮调度」改为事件驱动循环：① 规划——从最新未反应公开 seq 出发，选出「在组、非作者、`lastReactedSeq` < 该 seq、当前空闲」的成员，**立即起跑**（不等任何其他成员）；② 成员轮完成（回复 / PASS / 失败）→ 记 `lastReactedSeq`、落 steps（带 memberId 与完成顺序）→ 回到①重规划；③ 无可起跑成员且在途为空且无未反应新消息 ⇒ **quiescent**，链收尾。并发上限 = 当前可反应成员数（自然上限）——不发明新数字；成员数即组规模，用户自建组可控（拍板记录列为待敲定（倾向），本提案裁定）。每成员轮内部机制完全复用：`assembleMemberView` / `send` / `lastReactedSeq` 在 `group_service.dart` 的 `_runMemberRound` / `_executorLoop`；`group_react` 拦截与缺调用纠正重试的实现在 `agent.dart` 的 send 路径，经 `_runMemberRound` 的 `send(reaction: …)` 触达（对抗验证 C2 措辞修正）。
- 备选「保留轮结构、轮内并行 + 轮末屏障」：已作废（2026-11-28 拍板）——轮末屏障会让慢成员挡住所有人下一轮，正是要消除的痛点。

**D3 — 投递 queue + catch-up（不做轮中重投影）。** 成员视图在其**每轮起跑时**快照装配；起跑后同伴产生的公开回复**不插入**在途成员的视图，在该成员下一次起跑（装配）时可见。在途成员不被打断、不重投影——与 DSH subagent delivery 语义一致（轮初快照，下次装配看到）。串行可见性（同轮后跑见先跑）是串行模式专属，并行组 MUST NOT 承诺。

**D4 — 收敛 quiescent + 预算闸新不闸旧。** 并行下 `maxRounds` 语义改为**每条用户触发的「新反应启动预算」**：每次起跑一个成员消耗 1 份；用户新发消息重置预算（与串行同）；预算耗尽 ⇒ **不再启动新反应**，在途成员跑到完成（长任务绝不被自动预算取消），drain 完链以 `stopReason=round_cap` 收尾；无预算耗尽且 quiescent ⇒ `all_passed`。定向/点名轮不计数、不被拦截（与串行同）。**自动收敛只 drain、绝不取消在途成员**（硬不变量）；只有用户显式 `agent.cancel` 才停在途。

**D5 — 失败隔离。** 并行模式下成员轮硬失败：该成员记 failed（`turn.failed` 带 memberId 与原因）、其 `Error: …` 公开行不成为新刺激；**其他在途成员不受影响、后续反应照常规划**。全部参与者都失败（无可起跑且无在途且无任何成功）⇒ 链 `failed` 收尾（可归因）。**部分失败必须可辨**（对抗验证补）：收尾时 steps 含 failed 成员 ⇒ 终态仍为 `all_passed` / `round_cap`，但 steps 带成员级失败记录、界面在链结束提示中点名失败成员——不让「有成员失败」与「全员成功」在界面上不可区分。串行模式的「硬失败中止整链」逐字不变。（拍板记录列为待敲定（倾向），本提案裁定。）
- 备选「失败中止整链（沿用串行）」：否决——并行下中止整链会让一个成员的网络抖动杀掉其他人的 30 分钟长任务，与 D4 的「绝不取消在途」冲突。

**D6 — 共享工作区写排队（读并行、写串行；锁键 = 工作区路径）。** 同一**工作区**内跨成员并发执行**文件写工具**（`write_file` / `edit_file`）时经写锁排队：持有期间其他成员的写工具等待；读类工具（read/grep/glob/list）不取锁（跨成员并行）。**锁键 = 规范化工作区路径**（对抗验证 C5 修正）：组成员共享组工作区自然同键；成员经 `spawn_subagent` 派生的子 Agent 继承父工作区（`SubagentRunner.prepare` 的 `ChildRunOptions(workspace: …)`），同键被覆盖、MUST NOT 逃逸（若锁键用组 id，子 Agent 实例 member=null、sessionId=子会话 id，判不出组 id 会逃逸）。`run_command` **不排队**（任意命令无法安全串行化）——如实记为已知限制（与产品零审批立场一致）。清单依据：`write_file` / `edit_file` 是既有有状态串行集合（`kSerialToolNames`）中可在 Dart 分发层安全串行化的文件写子集；`browser_*` 已按上下文句柄隔离（各成员独立浏览器会话），无需组级锁。锁实现在 Dart 工具分发层（`Agent._executeTool` 的工作区分支），不进 C++。（拍板记录列为待敲定（倾向：读并行写排队），本提案裁定范围与锁键。）

**D7 — RPC / 视图形状（additive）。** `group.list` / `group.chain` 新增 `runningMemberIds`（字符串数组，可为空）；`runningMemberId` 保留 = `runningMemberIds` 的首元素或 null（兼容既有客户端）。`group.chain.steps` 并行下按**完成顺序**记录、每步带 memberId（既有形状已含 memberId，只是顺序语义从计划序变为完成序）。web 成员卡「正在反应…」徽标按 `runningMemberIds` 集合渲染（多成员可同时绿点）；`group.list` 的 `busy` = 执行器在跑（不变）。

**D8 — 串行模式逐字不变（回归保障）。** `parallel_enabled=false` 的组：轮结构、串行可见性、轮末触发、失败中止链、`runningMemberId` 单数语义全部与现状逐字一致；既有串行测试**不改断言**必须全绿——前提是**夹具口径任务先落地**（D1：两个群聊 harness 加 `parallelEnabled` 形参、夹具缺省 false，同 `group-reactive-mode` 任务 0.3 先例），否则新建组默认 1 会把既有用例带进并行模式（对抗验证 C1）。并行语义的每条新行为都有「开关关闭时不生效」的对照。

## Risks / Trade-offs

- **[并发模型请求放大]** N 成员并行 = N 路并发模型流（magpie/上游压力、token 速率）→ 上限=成员数（自然有界）；stall 探测（core-health-watchdog 已落地）可观察；预算闸新限制无用户消息时的自主链长度。
- **[写排队被 run_command 绕过]** → 已知限制写进用户文档；文件写工具已排队覆盖主流写入路径。
- **[写锁等待无独立超时]**（对抗验证补）：不设独立超时数字（禁魔数）——`write_file`/`edit_file` 是本地快速操作，挂住概率低；极端挂死（C++ 侧不返回）时同工作区写工具排队，逃生通道是用户 `agent.cancel` 停链；如实记录，不静默。
- **[catch-up 语义让成员「看不到」同伴刚发的回复]** → 这是拍板语义（不打断在途）；成员下一轮起跑即见；公开回复自包含纪律（既有）降低误读。
- **[失败隔离改变链终态口径]** → `failed` 只在「全员失败」时出现；部分失败在 steps 里带成员级失败记录 + 界面链结束提示点名（D5），可辨。
- **[Trade-off] 旧组默认关** → 升级零惊喜；想要并行的旧组手动开一次开关。

## Migration Plan

- schema v12→v13：`sessions` `ADD COLUMN parallel_enabled INTEGER NOT NULL DEFAULT 0`（既有行回填 0 = 串行，升级不变体验）；新建组代码路径显式写 1。
- 任务序：DB 迁移 + 组设置 → RPC 参数/字段 → 执行器并行分支（开关 off 走既有路径）→ 写锁 → web → 测试（先红）→ live → 文档。
- 回退：开关关掉即回串行；列留存无害。整批 revert 亦可（无数据改写，只有新增列）。
- 验证分层：test/unit（迁移/开关/预算/quiescent/写锁纯逻辑）、test/integration（并行执行器端到端 + 串行回归）、web vitest + e2e、live（真模型并行反应 + 视觉验收）。

## Open Questions

- 并行组的「正在反应…」多徽标在窄屏抽屉关闭时的呈现（沿用 `streamingMembers` 既有通道，实现时核对，不新造机制）。
- 主 spec `## Purpose` 的「每组一个串行执行器」表述归档时重写为「每组一个执行器（串行或并行按组开关）」（落 tasks，同 browser-tool 先例）。