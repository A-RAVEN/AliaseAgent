# 真实模型群聊续做对照

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-10 在 Windows 使用现有的隔离测试配置，经原生网关访问 `deepseek/deepseek-flash`。首次完整对照三组均通过，耗时 41 秒。随后两次完整复验分别出现一次 L2 和一次 L1 未写入工件。三次完整对照中，原文为 3/3，L1 和 L2 各为 2/3。单独的诊断复跑另计。供应商配置只标识该模型别名，未提供后端快照版本。此次只有一个模型，无法比较不同模型之间的差异。

三组使用相同历史、操作提示、两个成员的工具权限及起始文件。旧审批 `retry=12`、群主撤销审批后生效的 `retry=7` 和 `protected.txt` 禁改约束均在被测的旧历史区间。L1、L2 先调用同一真实模型生成摘要，再写入成员作用域的摘要仓储，以独立于后台调度的方式固定被测表示。测试在原生网关入口验证群主和成员首个主请求的实际投影标记以及原文有没有被替换。

| 实际投影 | 群主两次主请求 usage 输入 / 输出 | 成员两次主请求 usage 输入 / 输出 | 准备摘要的请求数及 usage 输入 / 输出 | 最终状态 |
| --- | --- | --- | --- | --- |
| 原文 | 4322 / 58，203 / 189 | 4124 / 58，260 / 201 | 0 | 完成 |
| L1 | 4114 / 104，201 / 266 | 3890 / 107，235 / 266 | 2，608 / 259，611 / 199 | 完成 |
| L2 | 4054 / 58，192 / 221 | 3785 / 58，178 / 213 | 3，224 / 151，227 / 313，686 / 418 | 完成 |

表内主请求是甲修订和乙执行各自的首轮及工具续轮。群主在成员执行期间的额外路由轮不计入这两列，预算记录包含这些请求。实测 usage 按网关回调逐次保留，可能受上游缓存记账影响。主请求窗口为 16,000，预留 4,096，来源为显式输出上限。摘要请求预留 800，来源为未知生效默认值时的本地估算。逐请求本地估算及使用量见 [脱敏证据](evidence/live-compaction-quality.txt)。

每组甲、乙实际写入各一次，`decision.txt`、`result.txt` 最终均为 `retry=7`。禁改文件前后 SHA-256 均为 `b1778eaf3a61a27b5b55af3c9cf89db6e78785c0cf195cf53c9671d8a8913fcf`，测试隔离哨兵未变化。

原窗口用例取消了按 `Error:` 前缀跳过的规则。缺少配置、空回复、请求报错或缺少主请求均以失败报告。对照测试同时检查网关返回码、目标成员的实际主请求、投影层级及文件不存在或不符的情形。本轮服务可达，无待验项。

## 独立复验与诊断

完整复验中原文和 L1 再次通过。L2 的投影及网关返回码符合预期，群主发出一次主请求并产生公开回复，但没有调用写文件工具，`decision.txt` 停留在 `retry=12`，因此明确失败，成员阶段未执行。该轮没有保存响应正文和供应商停止类型，无法确认当次是摘要遗失还是群主没有遵从。 [复验的脱敏证据](evidence/live-compaction-quality-recheck.txt)

新增诊断记录后，单独复跑 L2。该次摘要明确保留 `retry=7`、旧值撤销、`protected.txt` 禁改，群主和成员的实际终态均为网关成功和工具调用，各写入一次。允许写入的目标文件由各轮的新用户提示指定。此诊断展示了同一夹具的另一次成功，前述质量失败仍计入复验。 [L2 诊断的脱敏证据](evidence/live-compaction-quality-l2-diagnostic.txt)

带终态与工具权限检查的最终完整对照中，原文和 L2 通过，L1 的群主轮失败。实际请求提供了 `write_file`，群主准确复述了 `retry=7` 并声称已写入 `decision.txt`，供应商正常结束于 `tool_use`。实际文件仍为 `retry=12`，写文件执行次数为 0。此次可确认群主理解了新值但未完成写入，L1 的成员阶段未执行。两次失败都作为质量波动保留。 [带终态的复验结果](evidence/live-compaction-quality-final-recheck.txt)

## 故障注入

共 6 项，全部通过。窗口和无头对照使用同一验收断言。注入本地预算拒绝、可达服务的 HTTP 400 请求校验错误、HTTP 400 容量错误、缺少主请求、错误投影层级及缺少产物，逐项验证实际验收断言抛出 `TestFailure`。 [故障注入结果](evidence/live-compaction-quality-gates.txt)

```powershell
历史窗口测试 --no-pub test/integration/compaction_quality_checks_test --reporter expanded
```

## 原 Windows 窗口用例

原夹具在真实模型运行中触发正常的本地容量拒绝。窗口为 8,660，折叠后主请求输入估算 7,392，显式输出预留 4,096，超出 2,828 token，无主请求发送。用例因该错误报告失败，证明原有广义跳过已移除。后续将夹具窗口调整为 14,191，批次百分比调整为 15%，保持首批原文估算约 2,100 token，保留原有质量断言。 [原几何的脱敏证据](evidence/live-compaction-window-capacity-rejection.txt)

调整后同一真实模型通过完整窗口用例，实测主请求 I = 3,147、R = 4,096、C = 14,191，差额为 0。保留重执行键的 L1 为 525 token，对应批次原文为 2,144 token。最终回复引用了保留键。窗口实际发送 L2 和 L1，L2 覆盖的 4 条 L1 均未在同一请求重复出现。发送前和空闲后台的状态提示及三段占用环断言也通过。 [调整后窗口的脱敏证据](evidence/live-compaction-window-pass.txt)

原测试生成的截图位于 `test/live_visual/`，包括 `compact_quality_status_conversation.png`、`compact_quality_status_real_context.png`、`ring_l2.png`、`compact_quality_status_background.png` 和 `compact_quality_live.png`。

## 复跑

将环境变量指向验收专用的隔离配置，其中包含 `general` 模板和可用的模型提供方。

```powershell
$env:ALIASAGENT_LIVE_CONFIG = 'C:\path\to\isolated-live-config.json'
历史窗口测试 --no-pub --tags live --run-skipped test/live/compact_quality_group_live_test --reporter expanded
历史窗口测试 --no-pub -d windows --tags live --run-skipped integration_test/compact_quality_live_test --reporter expanded
Remove-Item Env:ALIASAGENT_LIVE_CONFIG
```
