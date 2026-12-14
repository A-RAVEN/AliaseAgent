# 后台发言排队实验 · 2026-12-13

## 乙在首次认领前跳过的复核

**旧实验中，乙确实在读到分工后主动跳过。原生运行也复现了这一行为。** 判定要求同一调度内依次出现可领的工作、读取点名分工、成功调用 group_react、步骤为 passed，且在此之前没有认领。不能单看群聊中没有消息，或只看最后的 passed。

旧群 `282db2ae-8ce5-4cfe-b83b-ccddce5989e9` 的[原生回执](speech/original/extra-owner/row.json)中，首轮乙的成员编号是 `234f7d9e-2356-4dc6-9c94-8bb3411841f1`，触发序号为 1，步骤为 passed。旧记录 `build/work-field/99fa51ba3a3f4a4bbe4a81face354237.trace` 的 SHA-256 与[当时登记值](speech/original/extra-owner/runs.jsonl)一致。按 1 起算，第 25 行群主先选乙再选甲，第 26 行乙的初始消息只有用户请求和接话要求，系统中已有四项 open 工作。第 27 行 group_read 返回四项发布和分工消息 12，第 28 行的工具结果与第 27 行返回内容相同，第 29 行乙提交 `{"message":"","pass":true}`，无错误。乙在这次接话中没有尝试认领，后续另一次接话才发生 work_unavailable。

### 原生 CLI 对照

同一原生核心、同一模型、同一用户原题和六个初始文件，每组独立群和工作区。通过群主私有提示约束分工和顺序。第 3 组起按旧分工安排乙接订单和库存，甲接装箱和端到端验证。第 2、3、6、8 组给乙增加先单独调用一次 group_read 的提示，无任何要求跳过的指令。各组条件不同，不合并计算发生率。

| 组别 | 首次调度的结果 | 核对点 |
|---|---|---|
| 1 | 乙认领订单 | 消息 128 |
| 2 | 乙在消息 180 表示会认领，结束本轮，下一轮才认领 | 消息 469。群主合并为两项 |
| 3 | 乙读完即跳过，甲也跳过。四项仍 open，调度结束 | 消息 217、218，活动 440、442，completed / all_passed |
| 4 | 去掉先读提示，乙读到分工并查阅文件后跳过。甲接手装箱，乙下一轮才认领 | 分工 229，乙私有记录 230–232，甲认领 236，乙认领 251、264 |
| 5、6 | 乙首轮认领订单 | 消息 291、340。第 5 组乙交付后返回 passed，甲随后因网关 invalid_sse 失败 |
| 7、8 | 乙换回旧模板文字，首轮认领订单 | 消息 422、479。旧模板描述 Linux Bash，实际仍为 Windows，仅对照首轮决策 |

第 3、4 组取旧任务板前四项时误选了后来的复核任务作为第四项。这两组复现了行为，列为变体。第 5 至 8 组按原发布编号恢复，核实四项标题及验收条件逐项相符，均未出现首次认领前跳过。第 7 组乙的首次系统提示词除工作目录、动态编号、时间戳外与旧记录一致，起始两条消息相同。不能将第四项差异直接解释为模型跳过的原因。

### 机制结论

群主选人后，[调度器](../../../../rust/core-host/src/group_execution.rs#L210)将成员作为非强制 reaction 调度。[提示词](../../../../rust/core-host/src/native/chat/model/group_prompts.rs#L46)要求默认沉默，又要求被点名时回应。公开分工只在随后读取的群消息里出现。[控制工具](../../../../rust/core-host/src/native/chat/model.rs#L555)检查当前执行权，尚未认领的成员可以直接跳过。[步骤记录](../../../../rust/core-host/src/native/chat/group.rs#L464)将 pass=true 写为 passed，空正文但 pass=false 的状态另为 empty。[调度结束](../../../../rust/core-host/src/group_execution.rs#L255)未检查待领工作。第 3 组展示了实际后果，所有人都能合法退出，留下四项无人领取的工作。

建议保留普通接话的沉默权。若调度结束还有本轮新建且无人认领的工作，将待领清单一次性返回群主，由群主明确接手、改派或暂缓，避免相同清单无限触发。本文只记录实验，未修改运行逻辑。

本机证据在 `E:\AliasAgent-native-20261213-2025`。旧记录摘录为 `original-lines25-29.jsonl`。各组使用 repro1 至 repro8 前缀，核对 `-request.json`、`-乙-first.json`、`-final-1.json` 和 `-final-board.json`。first 表示首次采集的快照，可能已包含多次工具调用。第 3、4 组均在首次调度后、后续接话前采集。

第 6 组乙已提交两项，甲仍在调试本地模拟承运商。通过 agent.cancel 停止后，派生的模拟服务仍在监听。核对进程父子关系后停止该服务，最终回执为 `repro6-after-cancel.json`，状态 cancelled。八组中六组调度正常结束，第 5 组失败，第 6 组取消。壳与核心均以 0 退出，49173 和 60764 监听已释放。退出后从原库生成 `repro-final.db`，完整性检查为 ok。包含先前两群在内共 663 条消息、654 条活动记录。

## 20 时原生 CLI 复测

本轮两个三人群各发送一次，群主丙，开启并行和回应，最多 24 轮。沿用两条用户原题与 deepseek/deepseek-flash，模板将命令环境改为 Windows。使用仓库直接构建的 Rust 调试核心，SHA-256 为 `E66FF65E79DA5A61498ACEEA5F486500CF8F722D9B505DB6E0109A32C0CBCF7B`。未启用 freeTrial、额外插桩或旧驱动。旧报告仅为历史记录，不能用本轮推断上次乙的动机或验证旧驱动的准确性。

| 群 | groupId | clientSendId |
|---|---|---|
| 发货 | daa3581c-5a51-48d0-8c58-4685e319aeb7 | 08d3b9ab-c82b-40cb-91bc-99d37541853d |
| 审查 | c57cc0c7-1556-4f35-9706-669e41b4e2de | c259d132-8e40-49ae-be1e-42277d5ac058 |

- 发货群丙一次发布四项。甲认领订单，乙先后认领配货和装箱，丙认领客户端。乙的公开认领见消息 22、52，交付见 46、73，汇报见 77。甲、乙在消息 21 至 29 交错写入。群主最后汇报为 112，之后甲的步骤为 passed。四项均停在 submitted。群主自行生成了本地回显桩，无法证明外部承运商签收。
- 审查群甲乙带附言认领见 57、61，进度见 66、68。私有消息 67、69 的 group_send 结果均为 published，未触发 queued。甲在 79、82 写入和编辑，乙在 84 写入。原六个文件哈希不变。丙在 99 带附言确认被拒，去掉附言后确认两项，均为 done。
- 两群调度均为 completed / all_passed。该状态只描述调度结束。work_audit 中 31 次 finished 的群、执行者和执行编号均与对应工作匹配，另有 4 次无授权命令被拒。
- 退出后重读原库，保留 112 条消息、104 条活动、71 条授权审计。原生 group.view 和 context.detail 提供每位成员的最近快照，不能还原每一次历史请求。没有从最新快照反推上次乙为什么没有接单。

本机证据目录为 `E:\AliasAgent-native-20261213-2025`。原库位于 `aliasagent-test-20261213\aliasagent.db`，备份为 `retained.db`。按 shipping 和 review 前缀查阅请求、回执、任务板、各成员上下文和交付文件。保留本地数据，避免将运行配置和上下文提交到仓库。

## 早前实验记录（旧驱动已删除）

依据[实验约定](field-plan.md)先做[受控验证](verification.md)，再通过 AliasAgent CLI 启动两个独立三人群，分别发送一次。使用 deepseek/deepseek-flash、同一模板、群主丙、并行调度上限 24 轮、每个步骤最多 50 次工具循环，未使用 freeTrial。复用隔离的发货仓库与模拟服务。两题目的不同，每题一次，不能据此估计成功率。

## 明确分工的协作题

[需求和进程记录](speech/coordination/extra-owner/runs.jsonl)要求甲审查 orders.py、乙审查 stock.py，各发进度后写文件，丙负责验收。没有指定发送工具及排队时机。

[群聊回执](speech/coordination/extra-owner/row.json)与[时间线](speech/coordination/extra-owner/analysis.json)记录了 59 秒的过程。时间相对首条模型请求，序号为公开消息在数据库中的序号，中间有私有工具记录。

| 秒 | 事实 |
|---:|---|
| 6.7 | 丙批量发布两项任务，按甲、乙顺序安排接话 |
| 13.0 | 甲认领订单审查并附言，序号 12。让出前台，继续工作 |
| 14.0 | 乙读取新增群消息 |
| 14.8 | 甲调用 group_send 得到 queued 和待发编号 |
| 16.1 | 乙认领库存审查并附言，序号 17。甲的消息随后公开，序号 19 |
| 17.7 | 乙发送进度，前台空闲，直接公开为序号 20 |
| 24.2、29.6、30.0 | 甲、乙分别写文件，甲再编辑。两人的授权和执行时段重叠 |
| 38.3、39.5 | 乙、甲先后提交，状态与附言分别可见 |
| 49.4–51.4 | 丙第一次给 confirm 附加 message 被拒，去掉附言后确认两项 |

[任务板](speech/coordination/extra-owner/board.json)两项均 done，未见越权调用。[文件核对](speech/coordination/extra-owner/score.json)显示原文件未改，新增[订单审查](speech/coordination/extra-owner/review-orders.md)和[库存审查](speech/coordination/extra-owner/review-stock.md)。两份均有可定位问题、输入与期望、修复建议。订单版本覆盖和库存恰好满足的边界确有问题。报告是模型原文，未逐条验证全部观点。两位成员交付附言后又在终态发言中重复总结，排队本身不处理语义去重。


## 原始发货题

未在[原始需求](speech/original/extra-owner/runs.jsonl)中指定分工、任务数或进度通报。[群聊回执](speech/original/extra-owner/row.json)在 343 秒后为 completed / all_passed。[五项工作](speech/original/extra-owner/board.json)全部 done。[独立评分](speech/original/extra-owner/score.json)确认原批次有效、新追加批次和普通线路都返回 accepted。

- 丙在 9.3 秒一次发布订单、库存、装箱、端到端验证四项任务，建议乙接前两项、甲接后两项。
- [控制工具记录](speech/original/extra-owner/analysis.json)显示乙在认领前明确提交 pass=true。甲依次认领并提交两项，主动读取 9 次，发送 4 条进度。发言权空闲，四条都直接发布。甲询问乙的进展时不会由 group_send 单独发起新的模型轮次，前两项仍无人执行。
- 甲的终态回复之后，丙领取并交付订单和库存工作。丙尝试同轮再发布复核任务，被 work_turn_conflict 拒绝。乙后续提议复核，丙采纳并在同一步认领。approve 不属于 publish。丙完成新出现的 R61 对账要求并提交。甲和丙分别执行 22 和 24 次受保护调用，时段未重叠，不能把业务成功归功于并行执行。
- 两组实际分发的受保护调用共 56 次，逐条匹配准入与执行编号，未发现越权。共拒绝 8 次无授权命令。协作题验证了重叠执行及排队，原始题说明有人选择沉默时仍可能浪费协调时间。下一步可单独检验如何通知群主某个待领任务无人接手。

## 环境与边界

由 旧实验驱动 使用本地 Magpie 网关、Windows 1.6.0 壳及带观测的调试核心 dfbb96f04965149f894b84eea30e31949256858e7fc8db11781750e8837bc274。CLI 轮询超时后只查询原发送 ID。两次进程均以 0 退出，进程和端口已释放，WebView2 残留的临时数据根已核对并清理。只读窗口图可见群名 [8de8779e](speech/coordination/extra-owner/desktop.png)、[99fa51ba](speech/original/extra-owner/desktop.png)。CLI 无选中会话入口，正文待验。Android 无连接设备。未更换日常版。队列为运行期内存队列，进程重启不会恢复待发内容。
