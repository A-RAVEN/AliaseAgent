# 请求预算回归

## 模型调用范围

全量核对生产 Dart 源码中的 `.sendMessage(` 调用点。内置原生网关的三个入口分别是 `Agent` 的主模型循环、`ModelSeamSelector` 的选段，以及 `ModelSummaryProvider` 的 L1/L2 共用摘要发送路径。群主路由由 `GroupService` 通过群主实例的 `Agent.send` 发起，路由轮及其工具续轮进入相同的主模型预算检查。`group_router.dart` 定义路由指令、控制工具、校验和归因记录。`external/group_route_bridge.dart` 与外部 Codex 的反应循环属于外部协议路径。

## 辅助请求边界

请求在完成系统提示、文本包装和空工具列表的装配后，逐次检查本地预算。表中 I 来自预算诊断，R 的来源均为 `estimatedDefault`。请求次数从 `FakeSidecar.sendRequests` 取证。L1 和 L2 的分批用例还对每个捕获候选重新计数，并断言原料与结果保持顺序。

| 用例 | C | 候选 I | R | 实际发送 | 覆盖和恢复 |
| --- | ---: | --- | ---: | ---: | --- |
| 选段超窗 | 200 | 307 | 10 | 0 | 同一输入调用两次，命中空结果缓存，保留算术分缝路径 |
| L1 有过大的可选参考 | 280 | 367 → 161 | 14 | 1 | 仅发送可容纳的参考与整段原料，发布依赖与实际参考一致 |
| L1 按安全边界分批 | 280 | 314 → 220、199 | 14 | 2 | 工具调用与结果的文本保留在同一批，两批按时间顺序合并 |
| L2 按子节点分批 | 280 | 293 → 199、199 | 14 | 2 | 每条 L1 子摘要整体入批，合并顺序与原覆盖区间一致 |
| L1 含不可拆的消息 | 280 | 447，单条候选 416 | 14 | 0 | 调用抛出容量错误，Agent 保留该覆盖区间的原文 |
| L2 含不可拆的子摘要 | 280 | 412，单条候选 408 | 14 | 0 | 调用抛出容量错误，Agent 保留已核验的 L1 子节点 |

L1 分批的模拟供应商用量为两次输入 150、160，输出 8、9。三个辅助入口沿用 `summary` 模式，真实原生 HTTP 序列化取证见下方网关回归。所有拒发候选都只在本地计算，辅助恢复对安全边界及已有子节点做有限搜索。

## 历史夹具与回归

旧夹具通过 200–2,000 token 窗口塑造折叠批次。迁移后由显式折叠百分比保留原批次门槛，测试窗口可容纳 disabled 模式的 4,096 token 输出预留。测试完整请求超限的夹具继续使用 T = 50，C 调到 5,000。该轮生成 12 条 L1、6 条 L2，发出 1 次主请求，其 I = 903、R = 4,096，最终发送预算余量为 1。最早出站 L2 起于 seq 9，起于 seq 1 的 L2 仍落库。出站断言按 L2 包装标记读取跨度，内嵌的 L1 子节点序号不会重复计入。后台抢占夹具保持 T = 250，W 调为 1,500 以使装配后的前台请求直接发出，仍校验被抢占的摘要响应无法发布。

以下命令从仓库根目录运行，PowerShell 使用反引号续行。

### 辅助请求和选段单测

通过 23 项，静态分析无问题。

~~~
flutter test test/unit/model_summary_provider_test.dart `
  test/unit/model_summary_provider_group_test.dart test/unit/seam_selector_test.dart --reporter expanded
dart analyze lib/services/compaction/model_summary_provider.dart lib/services/compaction/summary_provider.dart `
  lib/services/compaction/seam_selector.dart test/unit/model_summary_provider_test.dart test/unit/seam_selector_test.dart
~~~

### 已迁移的历史集成回归

通过 31 项，覆盖取小者、L2 最旧优先省略、群成员隐私与逐视图持久化、前后台抢占、Agent 运行和删除顺序。

~~~
flutter test test/integration/compaction_no_drop_test.dart test/integration/group_compaction_test.dart `
  test/integration/group_privacy_test.dart test/integration/summary_integrity_test.dart `
  test/integration/agent_runtime_test.dart test/integration/delete_session_round_test.dart --reporter expanded
~~~

### 扩展历史回归

通过 181 项。群压缩投影继续验证原始 seq 锚点及成员隔离。工具过滤中两个 1,000 token 窗口的用例在 Agent 创建阶段验证未知工具，原夹具及断言保留。

~~~
flutter test test/integration/group_compaction_projection_test.dart test/integration/agent_tool_filter_test.dart `
  test/integration/compaction_fixture_test.dart test/integration/compaction_member_scope_test.dart `
  test/integration/summary_node_member_scope_test.dart test/integration/summary_node_repository_test.dart `
  test/integration/group_reaction_scheduling_test.dart test/integration/group_reaction_rpc_test.dart `
  test/unit/compaction_engine_test.dart test/unit/compaction_take_smaller_test.dart `
  test/unit/compaction_status_test.dart test/unit/group_router_test.dart test/unit/group_reaction_test.dart `
  test/unit/summary_reference_test.dart test/unit/summary_reference_scope_test.dart test/unit/summary_handle_test.dart `
  --reporter expanded
~~~

### 请求预算与原生网关回归

通过 72 项，含上文 23 项辅助测试。原生网关在本地捕获的 HTTP 请求中，disabled 的 `max_tokens` 为 4,096，adaptive 为 16,000，summary 省略该字段。主循环测试另用真实 FFI 与本地记录服务器核对实际模型、工具及请求隔离。图片回归发出的工具结果嵌套图片计数为 1、图像预算为 1,024。

本地边界复现的完整候选记录如下。三个用例均使用 disabled 模式与 R = 4,096，来源为 `explicitLimit`。最初事故中约 746 token 的历史与拼入系统提示后约 2,240 token 的原始记录保留在 [提案](proposal.md)。

| C | 固定系统提示估算 | 工具定义估算 | 消息估算 | I | 差额 | 主请求 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2,000 | 549 | 273 | 15 | 837 | 2,933 | 0 |
| 8,192 | 549 | 273 | 15 | 837 | 0 | 1 |
| 8,192 | 5,551 | 273 | 15 | 5,839 | 1,743 | 0 |

~~~
flutter test test/unit/model_summary_provider_test.dart test/unit/model_summary_provider_group_test.dart `
  test/unit/seam_selector_test.dart test/unit/request_budget_test.dart test/unit/resolved_agent_config_test.dart `
  test/integration/compaction_request_budget_test.dart test/integration/request_budget_http_test.dart `
  test/integration/agent_runtime_real_bridge_test.dart test/integration/image_request_test.dart --reporter expanded
~~~

### 后台折叠与界面抢占

后台折叠 7 项与请求预算单测 5 项通过。窗口调至 10,000，折叠比例调至 5%，保留原来的 500 token 批次门槛。两例并发和切换会话用例使用 22% 等待比例。抢占夹具的首轮完整输入为 2,176，低于 W = 2,200，直接发送。空闲时产生第 1 次摘要调用，随后用户轮超过 W 并抢占后台任务，产生第 2 次摘要调用。后台收尾后用户轮提示仍在，用户轮完成后提示消失，发送预算为 I = 652、R = 4,096。

~~~
flutter test test/integration/background_fold_test.dart test/unit/request_budget_test.dart --reporter expanded
~~~

### 折叠成本与上下文视图

通过 9 项。成本夹具与真实上下文视图使用 C = 5,000、T = 50，保留原有分批门槛。成本夹具实际发送折叠投影，I = 844、R = 4,096。折叠处理 696 token，摘要调用共输出 552 token，原用例的每次请求节省量估算为 144 token，在 8 次内收回折叠输入成本。真实上下文视图的折叠轮为 I = 755，快照与出站消息逐项一致。三层环沿用 C = 8,000，实际请求 I = 3,004，原文、L1 和 L2 占用均非零。模板改小用例以 C = 8,000 验证新实例和新快照使用新窗口，存活实例及其快照继续使用 C = 200,000。

~~~
flutter test test/integration/cost_discipline_test.dart test/widget/context_view_test.dart `
  test/integration/ring_three_tiers_test.dart test/widget/context_ring_agent_config_test.dart --reporter expanded
~~~

### 容量恢复耗尽及 RPC 回执

通过 13 项，含下表三项组合回归。普通 WebSocket `agent.send` 硬拒发后，`send.status` 返回同一失败结果及原用户消息序号。用原 `clientSendId` 重发返回同一结果，数据库保留恰好一条用户消息，主模型发送仍为零。

| 用例 | C | 最终主候选 I | R | 差额 | 辅助发送 | 主请求 | 持久化核对 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 供应商拒绝 L1，原文超窗 | 5,000 | 1,907 | 4,096 | 1,003 | 8 | 0 | 8 次 L1 请求分别针对不同消息，原文与序号保持一致，摘要表无新增 |
| 已省略全部合格 L2，保护内容仍超窗 | 5,000 | 912 | 4,096 | 8 | 0 | 0 | 折叠夹具生成 12 条 L1、6 条 L2；所有节点与原始行保持，诊断仅余保护内容的预算 |
| 普通 RPC 硬拒发，返回原失败回执 | 100,000 | 101,141 | 4,096 | 5,237 | 0 | 0 | 原发送与重试对应同一回执和唯一用户消息 |

L2 夹具用内存摘要提供器生成两级节点。供应商拒绝用例使用实际 L1 请求构造与预算逻辑，经测试 Sidecar 模拟供应商失败。表中三组主候选 R 的来源均为 `explicitLimit`。

~~~
flutter test test/integration/request_budget_failure_test.dart test/integration/compaction_no_drop_test.dart `
  test/integration/send_receipt_rpc_test.dart --reporter expanded
~~~

### 候选选择边界

通过 15 项，含以下两条组合回归。两例均使用 C = 10,000、R = 4,096，R 来源为 `explicitLimit`，并逐项对照实际请求正文。受控探测请求用于确定完整装配后的提示词长度与消息包装。

| 用例 | 被舍弃候选 I | 实际出站 I | 请求与状态 |
| --- | --- | ---: | --- |
| 8,001 字符工具结果的预览变大 | 保留 L2 与原正文为 5,961，移出 L2 但使用预览为 5,937 | 5,904 | 两个不同的工具调用各执行一次。第一续轮保留逐字相同的工具正文并临时移出 L2；同一步的下一续轮腾出空间后恢复原 L2，I = 3,824 |
| 原候选过软门槛且满足硬预算，折叠后超窗 | 折叠候选为 5,913 | 5,904 | W = 5,000，已生成 L1 且无可省略 L2，最终发送原有合规候选一次 |

~~~
flutter test test/integration/request_budget_candidate_test.dart `
  test/integration/compaction_request_budget_test.dart --reporter expanded
~~~

## 最终核对

当前工作树中，按下方范围一次运行 34 个测试文件，260 项通过。原生 HTTP 客户端与 SSE 解析另跑 50 项，222 个断言通过。变更的 Dart 生产入口静态分析通过，OpenSpec 严格校验通过。真实模型与 Windows 窗口验收见 [续做质量对照](live-quality-acceptance.md)。

```powershell
$scope = @(rg --files test/unit test/integration test/widget | Where-Object {
  $_ -match '(?:compact|summary|request_budget|context_estimator|context_view_test|context_ring_agent_config|cost_discipline|background_fold|image_request|resolved_agent_config|agent_reaction_round|send_receipt_rpc|seam_selector)' -and $_ -match '_test\.dart$'
})
flutter test --no-pub --reporter expanded @scope
& sidecar/build/windows/Debug/sidecar_tests.exe '[http_client],[sse_parser]'
openspec validate fix-compaction-request-budget --strict
```

预算会计入应用追加的图片说明，以及将多个子摘要拼为 L2 时使用的分隔符。新摘要记录了是否已计入图片说明。旧记录缺少来源标记，旧成本与完整正文估算恰好相同时，回放沿用该估算。

开发过程中还执行了一轮全仓 Flutter 测试，1,891 项通过、10 项跳过、28 项失败。这轮运行跨越了夹具迁移，不能作为最终树的全仓通过记录。后台折叠、成本回收和摘要单测在最终专项中复跑通过。浏览器点击耗时及外部进程相关的筛选用例串行复跑 11 项通过。移动配对回执用例单独复跑通过，在并发套件中曾读到空的群步骤列表。思考流会话切换两例和子 Agent 空回复一例在当前树与独立 HEAD `889888925` 上得到相同的失败断言。全仓首轮还报告了数据库迁移版本、Provider 类型、其他活跃提案及用户文档等守卫失败。
