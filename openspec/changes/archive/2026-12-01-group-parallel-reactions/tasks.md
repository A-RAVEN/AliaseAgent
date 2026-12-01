## 1. DB 迁移与组设置（schema v12→v13）

- [x] 1.1 `lib/services/database_service.dart`：schema v12→v13 迁移——`sessions` `ADD COLUMN parallel_enabled INTEGER NOT NULL DEFAULT 0`（只加列、既有行回填 0、幂等）；`lib/models/`（Session/组设置）暴露 `parallelEnabled`；新建组代码路径显式写 1。红先：迁移测试（v12 库升级后列存在、旧组为 0、新建组为 1、二次打开不重复迁移）先写先看红。【test/unit】
- [x] 1.2 `lib/core/headless_core.dart`：`group.create` 接受可选 `parallelEnabled`（布尔，非法 -32602）、`group.update` 可改（链运行中改返回可归因 busy）、`group.list` 返回 `parallelEnabled` 与 `runningMemberIds`（数组；`runningMemberId` 保留=首元素或 null）。【test/unit】
- [x] 1.3 【夹具口径，对抗验证 C1 补】改 `test/integration/group_harness.dart` 的 `create`/`createGroup` 与 `test/integration/helpers/group_core_harness.dart` 的 `createGroup`：显式接受 `parallelEnabled`，**夹具缺省 `false`**（保持既有串行测试语义；注释写清「夹具口径，不是产品默认」，同 `group-reactive-mode` 任务 0.3 先例）；新增断言「夹具不传 `parallelEnabled` 时 `group.list` 读回 false」。跑 `flutter test test/integration/group_*_test.dart` 确认既有群聊用例全绿（不改断言）。失败判据：既有串行用例因新建组默认并行而多出并发/失败隔离行为时必红。【test/integration】

## 2. 执行器并行分支（核心）

- [x] 2.1 `lib/services/group_service.dart`：执行器加并行分支——`parallel_enabled=true` 时走事件驱动循环（规划：最新未反应 seq → 选空闲可反应成员立即起跑；完成即记 lastReactedSeq + 按完成顺序落 steps 带 memberId + 重规划；无可起跑且无在途且无未反应 ⇒ quiescent 收尾 all_passed）；`=false` 走既有串行路径**逐字不动**。每成员轮机制（assembleMemberView / send / group_react / 纠正重试）复用不改。红先：2.4 集成用例先看红。
- [x] 2.2 预算闸新不闸旧（并行分支）：`maxRounds` 作「新反应启动预算」——起跑一名成员耗 1 份、用户新消息重置；耗尽只停新启动，在途成员 MUST 跑完（自动预算绝不取消在途），drain 完 `round_cap` 收尾；定向/点名轮不计数不拦截。
- [x] 2.3 失败隔离（并行分支）：成员轮硬失败只记该成员 failed（`turn.failed` 带 memberId+原因）、Error 行不成为新刺激、不中止整链；全部参与者失败（无可起跑/无在途/无成功）才 `failed` 收尾。取消：组级 `agent.cancel` 取消全部在途成员 + 不再启动新成员（`reactionChainStopped: true`）；带 memberId 取消在途成员同时停整链。
- [x] 2.4 `test/integration`：并行执行器端到端（假模型/假 sidecar 隔离环境，夹具显式 `parallelEnabled: true`）——① 慢成员在途时快成员立即起跑（runningMemberIds 复数）；② catch-up：在途成员视图不被插入同伴回复、下次起跑装配可见；③ quiescent 收敛 all_passed；④ 预算耗尽只停新、在途跑完 round_cap；⑤ 失败隔离（甲失败乙丙照常）；⑥ 取消停在途；⑦ 开关关闭走串行路径（回归：1.3 夹具缺省 false 后，既有串行集成用例不改断言全绿）。【test/integration】

## 3. 共享工作区写排队

- [x] 3.1 Dart 工具分发层加工作区写锁：`write_file` / `edit_file` 在**同一工作区**（锁键 = 规范化工作区路径）跨成员串行（读类工具不取锁）；`run_command` 不取锁（已知限制）；锁键取工作区而非组 id——成员经 `spawn_subagent` 派生的子 Agent 继承父工作区（`ChildRunOptions.workspace`）同键被覆盖、不逃逸。红先：3.2 用例先看红。
- [x] 3.2 `test/integration`：两名成员并发 write_file/edit_file 经锁串行（不交错）、读类并行、run_command 并发（验证不排队）、**子 Agent 写不逃逸**（成员的子 Agent 写与成员直写经同一工作区锁串行）。【test/integration】

## 4. Web 组视图

- [x] 4.1 成员卡「正在反应…」徽标按 `runningMemberIds` 集合渲染（并行组多成员同时绿点脉冲+可读文本）；组设置区加「并行反应」开关（与自发反应开关同排，走 `group.update`，链运行中禁用）。
- [x] 4.2 web vitest：多成员运行徽标、开关渲染与保存、串行组单 runningMemberId 兼容、**断线重连后按 runningMemberIds 恢复多成员运行态**（不只首元素）。【web vitest】
- [x] 4.3 web e2e：并行组两名成员同时运行中的真实渲染（两绿点）、开关切换持久化。【web e2e】
- [x] 4.4 【部分失败可辨】并行链收尾（all_passed/round_cap）且 steps 含 failed 成员时，界面在链结束提示中点名失败成员（计数或名字）；web vitest + e2e 各一条（有失败成员时提示可辨、无失败时不出现）。【web vitest + web e2e】

## 5. Live 验证（真模型）

- [x] 5.1 `integration_test` live：真模型并行组——给「甲」长任务（如让它写一个大文件/多步工具轮）、「乙」同时被触发，断言乙不等甲（乙的公开回复 seq 早于甲完成）、runningMemberIds 复数、quiescent 收敛；留截图供 read_image 视觉验收。【integration_test --tags live】
- [x] 5.2 串行回归 live：显式关闭并行的组（建组传 `parallelEnabled: false`——live 组是新建组，不是迁移旧组，措辞按对抗验证 C1 修正）行为与并行化前一致（沿用既有 group_reaction live 用例不改断言；该用例建组处补传 `parallelEnabled: false`）。【integration_test --tags live】

## 6. 文档同步（同 change，能失败验收）

- [x] 6.1 `Docs/user-guide/group-chat.md`：并行开关（位置/默认：新组开、旧组关）、并行 vs 串行行为差异（catch-up 说人话）、预算语义（只停新不打断在途）、失败隔离与**部分失败的辨认**（链结束提示点名失败成员）、已知限制（run_command 不排队、并发模型请求更多）。
- [x] 6.2 文档守卫：开关名/界面文案与代码 grep 一致（能失败）；`test/unit/group_docs_test.dart` 或相邻守卫加锚点。【test/unit】

## 7. 归档预备与全量验证

- [x] 7.1 归档报告任务写明：归档时须重写主 spec `agent-group-chat` 的 `## Purpose`（「每组一个串行执行器」→「每组一个执行器（串行或并行按组开关）」；delta 无 Purpose 块载体，同 browser-tool 先例）。
  - 归档时（不在本 change 的 20 个任务内、须在移动目录**之前**做）：`openspec/specs/agent-group-chat/spec.md` 的 `## Purpose` 现写「每组一个串行执行器」；归档时改为「每组一个执行器（串行或并行按组开关）」并把本 delta 的 MODIFIED / ADDED 要求同步进主 spec。
- [x] 7.2 `scripts/sync_sidecar_dll.ps1`（本 change 不改 C++，预期 already current）→ `flutter analyze`（改动文件无新增）→ `flutter test -j 1` 全量绿（含串行回归）。
  - 实测：`SYNC-OK: sidecar.dll already current (2026/11/29 21:01:27)`；`flutter analyze`（23 个改动文件）No issues；`flutter test -j 1` → `15:36 +1483 ~5: All tests passed!`（1483 通过 / 5 跳过 / 0 失败）。
- [x] 7.3 web vitest + e2e（layout/group + 新增）全量绿；`openspec validate group-parallel-reactions` 通过。
  - 实测：`vitest run` → `Test Files 20 passed / Tests 198 passed`；`node e2e/layout.mjs` exit 0（无 `[FAIL]`）；`node e2e/group.mjs` → `{"total":53,"failures":0}` exit 0（含新增 10.1 / 10.2 / 10.3）；`openspec validate group-parallel-reactions` → `Change 'group-parallel-reactions' is valid`。