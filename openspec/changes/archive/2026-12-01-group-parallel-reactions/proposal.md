## Why

群聊反应链当前是**轮内串行**：同一时刻至多一个成员在跑，慢成员（如 30 分钟长任务）会挡住所有其他成员的下一轮反应——这是 2026-11-28 explore 定方向、用户拍板的痛点（「成员空闲即起跑、并行干活，想写文件的成员不用等轮到」）。方向早已记录在 `TODO.md` / `Docs/RoadMap.md`（群聊并行反应·事件驱动·无屏障），前置（上下文句柄、Agent 对象、逐成员投影、lastReactedSeq、吸收式执行器）均已归档，具备立项条件。

## What Changes

- **每组并行开关 `parallel_enabled`**（`sessions` 表新列，schema v12→v13）：开启 = 反应链按本 change 的并行语义运行；关闭 = 既有串行语义**逐字不变**。沿用 `reactionsEnabled` 迁移先例：**新建组默认开启，既有组迁移回填关闭**（升级不改变旧组体验）。`group.create` / `group.update` 支持该参数；链运行中改开关返回可归因 busy。
- **事件驱动执行器**（并行开启时）：从「中央轮调度」改为事件驱动——成员空闲即起跑（无屏障）、成员完成即重规划、quiescent（无成员运行 + 无未反应新消息）收尾；每成员轮机制（`assembleMemberView` / `send` / `group_react`）不变。
- **投递 queue + catch-up**：成员视图在轮初快照装配；同伴的公开回复在该成员**下一次装配**时可见，不做轮中重投影（慢成员不被打断，快成员不等齐）。
- **收敛与预算**：quiescent 收敛（`stopReason=all_passed`）；`maxRounds` 在并行下语义为**每条用户触发的「新反应启动预算」**——预算耗尽只停**新反应启动**，在途成员跑完（长任务绝不被自动取消），drain 完以 `round_cap` 收尾；react-to-latest（`lastReactedSeq` 对最新未反应公开 seq，无触发风暴）。
- **失败隔离**：并行模式下成员轮硬失败只标记该成员 failed（`turn.failed` 可归因），**不中止整链**；其 `Error: …` 公开行不触发新反应；全部参与者失败时链以 `failed` 收尾；**部分失败在 steps 与界面链结束提示中可辨**（点名失败成员，不与全员成功混淆）。串行模式的「硬失败中止链」不变。
- **共享工作区写排队**：同一工作区内跨成员的文件写工具（`write_file` / `edit_file`）经写锁排队（**锁键 = 工作区路径**——成员的子 Agent 继承父工作区同键覆盖、不逃逸；读并行）；`run_command` 不排队（如实记为已知限制）。
- **RPC / 视图形状**：`group.list` / `group.chain` 新增 `runningMemberIds`（数组）；`runningMemberId` 保留 = 首个在跑成员（兼容）；web 成员卡「正在反应…」徽标按 `runningMemberIds` 集合渲染；`group.chain` 的 `steps` 在并行下按完成顺序记录、带成员归属。
- **BREAKING（行为变更，仅并行开启的组）**：串行可见性（后跑成员同轮看到先跑回复）在并行组不再保证——同伴回复下次装配才可见；「链 SHALL NOT 并行运行成员」反转为按开关条件化。

## Capabilities

### New Capabilities

（无——并行是 `agent-group-chat` 既有能力的模式扩展。）

### Modified Capabilities

- `agent-group-chat`: 三条要求条件化（成员发言调度 / 公开消息触发反应轮 / 反应链的收敛与生命周期——串行语义改为 `parallel_enabled=false` 时逐字不变）；ADDED「群聊并行反应模式」（开关与迁移、事件驱动执行器、queue 投递、quiescent 与预算、失败隔离、写排队、RPC/视图形状）。主 spec 的 `## Purpose`（含「每组一个串行执行器」表述）归档时同步重写（落 tasks）。
- `session-persistence`: ADDED schema v12→v13（`sessions.parallel_enabled` 列，迁移回填 false）。
- `user-documentation`: ADDED 群聊并行模式的用户文档（开关在哪、行为差异、已知限制）。

## Impact

- **代码**：`lib/services/group_service.dart`（执行器改事件驱动 + 写锁）、`lib/models/`（组设置 + Session 序列化）、`lib/services/database_service.dart`（v13 迁移）、`lib/core/headless_core.dart`（`group.create/update/list/chain` 参数与字段）、`web/src/`（GroupView 多成员运行徽标、组设置并行开关）。
- **测试**：`test/unit`（开关解析/迁移/预算/quiescent 纯逻辑）、`test/integration`（并行执行器端到端：并行起跑、catch-up 可见性、预算闸新不闸旧、失败隔离、写排队、取消）、`integration_test` live（真模型并行反应）、web vitest + e2e。
- **文档**：`Docs/user-guide/group-chat.md`；归档时同步主 spec Purpose。
- **不动**：逐成员视图投影、压缩、结构化 PASS、`group.send` 永不 busy、单吸收式执行器（台账 #27/#28）、串行模式全部行为。
- **依赖**：无新增依赖；无 config.json 新键（开关是 `sessions` 列，与 `reactions_enabled` 同层）。