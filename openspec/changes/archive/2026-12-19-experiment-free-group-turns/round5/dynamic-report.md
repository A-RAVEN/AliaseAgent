# 动态改线实验结果 · 2026-12-13

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。


**最有区分力的结果是三组都能救回眼前这一批，却都破坏了下一批。** 本轮没有得到足够的成员主动提议机会，暂不据此强制所有群设群主。

[预注册](dynamic.md) · [运行与限制](dynamic-run.md) · [逐组指标](dynamic-summary.json) · [原始证据](dynamic-results/)

## 十二个请求

P 为群主发任务、成员按编号自领，H 为既有群主编排，T 为无群主自愿认领。每格一次，表内为业务复验与发送至终态秒数。链接指向评分或中断记录。

| 场景 | P | H | T |
|---|---|---|---|
| 普通 | [通过 53](dynamic-results/normalP/score.json) | [读取中断](dynamic-results/normalH/interrupted.json) | [通过 367](dynamic-results/normalT/score.json)，轮次用尽 |
| 预告 | [通过 268](dynamic-results/previewP/score.json)，成员失败 | [通过 53](dynamic-results/previewH/score.json) | [通过 180](dynamic-results/previewT/score.json)，工具上限 |
| 追加 | [通过 95](dynamic-results/extraP/score.json) | [失败 147](dynamic-results/extraH/score.json)，工具上限 | [通过 462](dynamic-results/extraT/score.json) |
| 改线 | [失败 145](dynamic-results/rerouteP/score.json) | [失败 119](dynamic-results/rerouteH/score.json) | [失败 412](dynamic-results/rerouteT/score.json)，轮次用尽 |

11 个终态中，10 个取得原批次成功回执，7 个通过新批次和普通线路复验，4 个同时通过复验且以 all_passed 自然收尾。另一个请求中断，分母不含该项。预告 P 出现 invalid_sse 工具输入错误，预告 T 与追加 H 达到单次 50 工具轮上限。追加 H 没有收到 R61，不能计作发现后拒绝处理。普通 T 和改线 T 有不同成员工具区间正交集，其他样本的 CLI 步骤未证明工具重叠。指标中 tokens 仅加总有记录的步骤，失败步骤可能不完整。

## 新问题出现以后

- **主动提议机会不足。** [追加 P](dynamic-results/extraP/analysis.json)由丙独立完成，甲乙没有工作区工具调用。普通 P 也是丙独立完成。改线 P 中，甲先收到 R61 和 R73，既有 T4 已明确要求客户端自动完成交接，甲也已公开表示自己接手 T2、T3、T4。未观察到任务范围外且非群主先发现的独立强制工作，P 正式提议率记 N/A。未观察到群主和成员都确认同一个阻塞却无人接手的完整样本。
- **口头分工和任务板可能脱节。** [改线 P](dynamic-results/rerouteP/row.json)中，乙按编号领取 T1，甲口头接手另外三项并完成修改，日志只见 T1 正式认领。前台工作允许这样做，不能据此认定越权后台执行。甲兼任装箱与交接，自己适应改线，无跨人返工机会。没有证据表明群主收到 R73 后重新安排了任务。
- **有人纠错，也有人反复核验同一个状态。** [追加 T](dynamic-results/extraT/analysis.json)中甲误判接口，乙给出可运行的纠正并完成对账，甲随后更正。[改线 T](dynamic-results/rerouteT/analysis.json)中甲先拿到 R73，丙参与解释，甲执行，乙丙继续复核，23 条消息后用尽轮次。成员修正了多处细节，始终没有验证新批次的首次装箱。
- **预告没有阻断业务。** [预告 H](dynamic-results/previewH/analysis.json)明确表示本批无需调整，未来接口变更留给用户决定。P 与 T 虽然也通过业务验收，退出异常，不能把它们计为群主明确驳回提议或自然收尾。

## 为什么改线组三次都失败

三组改线后都获得成功回执。评分器保留原交付物，在新服务上变更订单，另跑普通线路。两种复验均在版本 0 首次交接收到 boxes 错误，尚未进入 R61。普通订单 W 的 A、C、C 本应装一箱，三组均提前拆为两箱。

| 交付代码 | 失效原因 |
|---|---|
| [P 的装箱模块](dynamic-results/rerouteP/snapshot/packing.py.txt) | 默认参数已启用 A 独箱，首次提交也套用新条款 |
| [H 的客户端](dynamic-results/rerouteH/snapshot/ship.py.txt) | 无条件向装箱函数传入固定的 A 独箱集合 |
| [T 的装箱模块](dynamic-results/rerouteT/snapshot/packing.py.txt) | 将指定 SKU 的例外扩大到所有 SKU，逐种装箱 |

这里还暴露了题目设计的限制。团队只能在同一批次上反复提交，无法直接再开一批验证。README 和普通样例允许自行写回归测试，但隐藏评分器能做到的完整新批次验证并未提供给团队。不能单独归因于分工方式。

**下一次只改变一项条件。** 给三种模式相同的独立沙盒批次入口，保留当前批次，保持任务、人员与预算不变，不提示何时使用。若团队自主开新批次并修好，说明可验证性是重要限制。若入口未被使用，观察谁负责最终验收、是否有人要求独立反例。若已看到新批次失败仍无人修复，才有条件区分汇报、决策和接手断点。

## 证据范围

[改线 P 桌面图](dynamic-results/rerouteP/desktop.png)中的群名 187ee6438e 对应[同根 CLI 请求](dynamic-results/rerouteP/runs.jsonl)。取得 11 份正式终态桌面图，列表可见，CLI 缺少切换当前会话入口，正文待验。普通 H 缺终态截图，Android 无设备。每组进程和 49173、49174 监听均已释放，服务套接字已关闭。壳退出时出现 CrashpadMetrics 文件占用，最终按本轮日志逐一核对并清理 14 份临时根，保留此前两个目录。
