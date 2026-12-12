# Flutter 压缩和子 Agent 红项对照

在同一台 Windows 机器上，用 1B `1323802446a825bfc09e16cd71be0c91277320f6` 和当前 1C 源码分别准备独立的 `AliasAgent` 副本。两边测试根等长，使用各自的新 `test` profile，并用 `flutter test --no-pub --reporter expanded --concurrency 1` 运行 `compaction_no_drop_test.dart` 与 `subagent_tool_test.dart` 两份完整文件。没有访问用户配置、现有测试核心或手机。

| 运行 | 1B | 1C |
| --- | --- | --- |
| 原样运行两份完整文件 | 11 通过，2 失败，39.524 s | 11 通过，2 失败，49.615 s |
| 两个单变量夹具对照 | 2 通过，24.381 s | 2 通过，24.229 s |
| 修正测试后重跑两份完整文件 | — | 13 通过，36.658 s |

## 压缩用尽可省略 L2 后仍超限

两个原样运行的预算完全一致。系统 523、工具 252、保护消息 145，输入 920，输出预留 4096，窗口 5000，所以实际超出 16。测试已经确认没有发送模型请求，24 条原文依序保留，12 个 L1 与 6 个 L2 节点保留，当前用户消息也只保存一次。最后一条断言把超出量固定为 8，因而报错。[测试](../../../../../test/integration/compaction_no_drop_test.dart#L567) · [工作区提示](../../../../../lib/services/agent.dart#L996) · [预算装配](../../../../../lib/services/agent.dart#L1625)

测试默认工作区由隔离根派生，并写入系统提示。将隔离路径只缩短 32 个字符后，两边的系统项恰好少 8 token，其它预算不变，实际超出 8，原断言通过。最终测试改从实际报错的输入、预留和窗口独立计算应有差额，再与报出的差额比较。另固定检查受保护消息仍是 145 token，避免实现错误地保留任一已被预算淘汰的 L2 后，也能因为算术自洽而通过。压缩、保留和超限行为未改。[估算规则](../../../../../lib/services/context_estimator.dart#L37)

## 子 Agent 空回复

原测试用无文本且无 `stop_reason` 的 FakeSidecar `done` 事件模拟子轮完成。两边 Agent 都在流结束校验时将其归为缺少可识别输出，运行器将失败向父轮映射为 `subagent_failed`。父轮均继续完成；只是收到通用无正文错误，未进入要求子轮已正常完成的 `empty_final_response` 分支。该校验在 1B 已存在，涉及的 Agent、子运行器和 FakeSidecar 在两版一致。[事件夹具](../../../../../test/integration/helpers/fake_sidecar.dart#L364) · [流结束校验](../../../../../lib/services/agent.dart#L1807) · [结果映射](../../../../../lib/services/subagent_runner.dart#L296)

只为子事件补 `stopReason: 'end_turn'` 后，两边均进入完成但空回复分支。最终测试运行真实子运行器并记录它交给父工具层的结果，断言 `ok == false`、`code == empty_final_response`、父模型实际收到错误说明并完成第二轮回复。产品源码无需修正。

日志保存在 `build/flutter-behavior-controls/logs/`。原样和单变量分别为 `a-original.log`、`b-original.log`、`a-controls.log`、`b-controls.log`，最后完整重跑为 `b-fixed-full-files.log`。最终复跑使用与原样相同的长路径，实际预算仍超出 16。两项均未发现 1C 实质功能回归。此记录不涉及 Windows 关停、网络传输或其它 Flutter 红项。
