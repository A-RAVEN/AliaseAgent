# 真实群聊索引

## 怎么查原件

本次只读核对既有开发版 CLI 导出。未发新消息、未操作正式版、未借用其他数据根。群名与序号可在开发版定位，文件路径相对仓库根。导出存放在本机，未把完整私有上下文提交到 Git。开发版当时记录了这些聊天，复审时仅正式版在运行，未重连逐群核对今天的存留情况。下列记录均能追到群内原始发送，不接受单独的模型脚本、构造样本或旧文档结论。

- [本机文件校验表](sources.md)列出文件名、长度及 SHA-256，可核对本次查阅的版本。A 指 [build/audit-1225-general](../../../build/audit-1225-general)，W 指 [build/work-check](../../../build/work-check)，C 指 [build/compact-group-53322cf](../../../build/compact-group-53322cf)。开发环境依据为对应的 ping、群详情和任务记录。
- `[n]` 是 `messages` 从零开始的下标。CLI `context.detail` 取对应成员、采集时间的已上传请求快照，工具调用与返回按 `tool_use.id` 和 `tool_result.tool_use_id` 对齐。快照可能包含先前轮次，按原始调用去重。工具列表只代表抓取时的请求。应用会重排历史、处理媒体，快照不能作为网关原始报文。参见 [上传后采集](../../../rust/core-host/src/native/chat/model.rs#L652)、[上下文回填](../../../rust/core-host/src/native/chat/model/projection.rs#L332)、[详情读取](../../../rust/core-host/src/native/chat/ledger.rs#L693)。
- 群记录用 `message.query`、`group.task.get`、工作事件、公开消息交叉核对。群活动行的 ID 与模型调用 ID 分开处理。出现工具拒绝不等于整轮失败，公开宣称成功也不等于有工作或有效交付。成功发言不一定在后续快照中保留参数，因此不统计频率，不推断有无“带正文同时明确沉默”。本次不重评旧实验，也不提取或推测未输出的思考。

## E1

**验收 · 音频选段与回听 1226**　`da67e90d-99ec-48c4-a368-a12a579c6ff1`，3010–3015，唯一群主 general。A 下 [原始查询](../../../build/audit-1225-general/m6-context.in)、[成员快照信息](../../../build/audit-1225-general/m6-member.json)、[上下文](../../../build/audit-1225-general/m6-context.json)、[聊天](../../../build/audit-1225-general/m6history.json)、[任务](../../../build/audit-1225-general/m6task.json)。

3010 用户要求分析 phrases.wav 第 2 到 30 秒并给出回听链接。成员 `77c00d7c-e6dd-4e14-be28-8a429f660b9b`，模型 `deepseek/deepseek-flash`，快照时间 `2026-12-25T19:02:16.301484Z`。前五次音频调用的 ID 逐一对应 3011–3014。接着 [10] 的 `call_00_l8HsGXB90IiZ122vVR9I5829` 调用 `group_route`，参数仅有 `audience=user` 和 796 字符的 `message`，没有 `pass` 键。[11] 同 ID 收到“pass 必须是布尔值”。单人群当时已允许省略接话名单。3015 改写后公开，最终有答复。

真实取舍也在原文里。[3] 的结果含 `durationMs=32000`，初稿有“30 s 全长”字样，3015 删除了这一表述。减少纠正可能让初稿里的不准确措辞直接发出。没有证据说明重写专为修正时长，不能把省一次协议纠正说成改善了答案质量。

## E2

**项目审计 · 十人并行**　`9dfffa52-49f1-4b06-9c37-350b7def21a2`，原始发送 2010，外部参与者 Codex 请求十人分工审计。发送标识 `16d7fad9-fde2-4569-9e8e-511836a860f2`。下文 E3、E9 共用 [群资料](../../../build/audit-1225-general/create.json) 和 [本次工作与公开记录](../../../build/audit-1225-general/send-task.json)。

成员“测试” `f11de554-b295-48a2-b695-52f5c8792d43` 的 [查询定位](../../../build/audit-1225-general/test-ctx.in) 与 [上下文](../../../build/audit-1225-general/test-ctx.json) 中，[2] 只有 `group_work(action=list)` 和 `group_read({})`，ID 分别为 `call_00_0kXL4RlPZP7AkmmNXvYQ9202`、`call_01_YX6GluhBarYu8TrNNV8z3258`。[3] 都返回“同批有不符合要求的调用，本次操作未执行。”[4–5] 单读群消息推进至 2147，[6–7] 领取工作，工作事件 2154，公开说明 2155。[8–9] 单查列表成功。中间已经发生认领，不能用后来的列表重建当时结果。该成员 2194 另有执行障碍，整个审计发送最终 `work_failed`，不归因于这次查询拒绝。

## E3

**项目审计 · 十人并行**，同 E2 的 2010 发送，两个独立成员各自只尝试领取一项。

- 成员“验收” `1f80c724-56ff-4ab2-8fdf-aa95c7dbdbb2` 的 [上下文](../../../build/audit-1225-general/review-failed.json) [2–3] 中，`call_00_FOUpIgrCwgEjUHYaOnM45036` 领取 `W2bfa7a50…`，同批 `call_01_NSUdjkgLFSuzsLLJYGbY3081` 读群消息。前者收到“本批没有认领任何工作。一人同时只能接一项。请单独调用一次 group_work claim，选择一个工作 id；不接手用 decline。”后者也没执行。[4–5] 单独领同一项成功，事件 2072，公开说明 2073。
- 成员“派工” `e35ed66d-f18d-4d9a-b22d-d097f3d1b373` 的 [上下文](../../../build/audit-1225-general/dispatch-ctx.json) [2–3] 中，`call_00_e1J1H2VMdIPhoqcRfy438172` 领取 `W9300741c…`，另一个调用是 `list_dir`，也收到同一认领提示。[4–5] 单领成功，工作事件 2067。[8] 此后才单独列目录。不能据此推断领取前已有目录权限。

这里的证据支持把真正的混用原因讲清。两人均已自行恢复，无依据说他们误解了提示或因此导致整轮失败。

## E4

**验收 · 一句话派工 B**　`08b157d2-8deb-4705-b018-57fe72b91eba`。W/dispatch2 的 [接手人上下文](../../../build/work-check/dispatch2/before-end-context1.json)、[聊天](../../../build/work-check/dispatch2/dispatch-history.json)、[工作](../../../build/work-check/dispatch2/dispatch-work.json)。

1958 请求小周接入服务读取寄件码，1961 发布。1963 与 [2–3] 对齐，两个 `claim` 分别指向 `W33ae4f19…` 和 `W4dca01d1…`，两项均被拒绝，确实涉及多个工作。1964 是另一次调用，不能拼入 1963。两项最终均未认领。与 E3 不同，这里应保留选一项的反馈。不能用一次自动选择抹掉另一项。

## E5

**验收 · 成员接入文件服务**　`31f2a341-a9dd-444c-a650-9b9a761abfc4`，1898–1912。W/v7 的 [群主上下文](../../../build/work-check/v7/desk-context0.json)、[成员上下文](../../../build/work-check/v7/desk-context1.json)、[聊天](../../../build/work-check/v7/desk-history.json)、[工作](../../../build/work-check/v7/desk-work.json)。

用户要求正式发布并让成员接手。群主 [1–2] 的发布和通知同批均拒绝，对应 1899。1900 查询为空，1901 却公开说已发布。成员 [2、6、10] 三次提议，1911 声称认领，1912 群主口头确认。三条记录为未获批准的提议，未发生正式工作验收。该记录说明“说已发布”和真正发布曾经分离，不能证明系统曾部分执行该批。保留发布与通知保护，不能拆开发送。

## E6

**验收 · 一句话派工 C**　`c451acf0-d82d-4af5-8a3c-c402d08ae129`。W/dispatch3 的 [上下文](../../../build/work-check/dispatch3/dispatch-context0.json)、[聊天](../../../build/work-check/dispatch3/dispatch-history.json)、[发送结果](../../../build/work-check/dispatch3/dispatch-task.json)。

1968 要求小周接入 post25c 读寄件码。1969 的 `97JMxZSiBcLpUkbxYLUYcGgElhMbxkJs` 与 [2–3] 对上，只有 `action=publish` 与笼统标题，报“tasks[0].acceptance 需要非空文字 本次未发布。”1970 再次缺项，文字留在私有记录。工作列表和公开答复均为空。该调用也缺少邀请对象与服务目标，没法从标题推断应如何派发。后续已在 [原派工 change](../reliable-group-work-dispatch/tasks.md) 处理参数指引，不能假定今天仍原样复现。

## E7

**验收 · 一句话派工 E**　`c327ee8b-e0a8-4c87-bd57-92136d10e6e1`。A 下 [群主上下文](../../../build/audit-1225-general/post5b-context.json)、[成员上下文](../../../build/audit-1225-general/post5iWorker-context.json)、[聊天](../../../build/audit-1225-general/post5khist.json)、[终态](../../../build/audit-1225-general/post5ktask.json)。

2991 明确指定服务 post26e。群主 [4] 误填 `read_tool_result`，2993 被拒。[7] 用 `local-file-service` 发布，对应 2995。成员领取后 [12、16] 确实用 post26e 读取，对应 3003、3005。[14、18] 携正确工作编号提交，3004、3006 因服务与任务不一致被拒，3008 记失败。另有附件错误和纠正耗尽，未在此快照复原其完整调用链。不能把后者算作服务核验错误，也不能把取消核验说成修好了派工。

## E8

**验收 · 服务读取与连接 1226**　`2f26dadf-8aa5-448b-95b3-e9f1365a82f7`。A 下 [上下文](../../../build/audit-1225-general/pickup4end-context.json)、[聊天](../../../build/audit-1225-general/pickup4hist.json)、[终态](../../../build/audit-1225-general/pickup4dtask.json)。

2981 请求接入并读取。[5] 发布，2984 工作开放。[8] 直接调用 `group_send`，2986 宣称成功。工作事件没有认领，2990 结算为失败，原因为无人认领。不能把该案例称为已执行、正式通过，或认定同轮互斥拦截了某个领单请求。

## E9

**项目审计 · 十人并行**，见 E2。[总审后续快照](../../../build/audit-1225-general/work26-owner.json)、[成员后续快照](../../../build/audit-1225-general/work26-member.json)、[聊天](../../../build/audit-1225-general/work26-history.json)、[另一次发送](../../../build/audit-1225-general/work26-task.json)。

- 总审 [132] 对 `W80e3723e…` 调用 `confirm` 带 `message` 被拒，[134] 去掉附言保留相同编号后通过。对应原发送的工作事件 2316。
- 验收成员 [163、172] 交付受阻，对应 2796、2816。中间 2810 已有公开报告，仍未代替提交。2820 为失败事件。另一次 2889 请求下，2891、2897、2901、2904 分别记录发布、认领、提交、验收，2905 公开。后一次不覆盖前一次。
- 总审 [165] 同样缺 `pass`，2882 实际错误为工具不可用。[168] 改用 `group_send`，2883 公开，2884 记录工具。后续快照的工具清单无法证明原调用可用。此例不能并入 E1，更不能绕过工具可用性检查。

## E10

**交互修复 · 开发协作 · 9b949fc**　`b36f35a7-d133-4ab6-8067-df1089854f30`。C 下 [群主快照](../../../build/compact-group-53322cf/C3-协调-view.json)、[发送记录](../../../build/compact-group-53322cf/C3-task.json)。1738 触发，`snapshot.messages[167]` 中 `group_route` 已有 `pass=false` 和正文，明确选择 `members=["Codex"]`，返回“成员名「Codex」不在名单中”。1763 最终有答复。属于填错接话对象，不能支持省略多人名单或丢弃错误安排后先发正文。

## E11

**验收 · 文件服务启动参数**　`0ac1550c-e1bc-4668-9c9d-8b0eec948f1f`。W/v8 的 [群主上下文](../../../build/work-check/v8/desk-context0.json)、[成员上下文](../../../build/work-check/v8/desk-context1.json)、[聊天](../../../build/work-check/v8/desk-history.json)、[工作](../../../build/work-check/v8/desk-work.json)。

1930 用户明确要求通过指定服务完成工作。1932 和群主 [1] 的调用 `NP42uJahXAR7StIBp9WLze2grqorcOXn` 对应，旧发布参数含独立验收文字和注册、读取两个目标。1937 正式认领、1938 实际接入、1939 读取、1942 提交、1944 确认、1945 公开。正式工作 `Wf11cee4b…` 结清为 `done`，另一个提议没有获批。这是旧目标确实用过的成功记录。与 E5 的题面和环境有别，不能证明清单是成功原因。新派工取消预填后，自动逐项对表的能力随之消失，旧任务的约束和旧聊天仍须原样保留为历史证据，不作为继续执行的审批条件。

## E12

**验收 · 文件读取与文字交付 · 复验**　`766c8752-ae13-44b7-b95f-f3368242ad61`。W/v3 的 [小林上下文](../../../build/work-check/v3/flower-context0.json)、[小周上下文](../../../build/work-check/v3/flower-context1.json)、[聊天](../../../build/work-check/v3/flower-history.json)、[发送记录](../../../build/work-check/v3/flower-task.json)、[工作记录](../../../build/work-check/v3/flower-work.json)。

1856 要求正式派工给小周写一句花展通知，然后由小林验收。工作事件 1857 发布，1860 认领，1862 提交。1863 公开的通知包含周日上午十点、小区南门和参观花展。1864 记录成功的提交调用。群主快照 [24–26] 有小周原话、处理剩余工作的提示和收尾提示。1865 群主公开说“已验收”，同项没有确认事件。1866 系统结算为 `failed/unconfirmed`，发送记录为 `failed/work_failed`。这证明交付已经发生、正式确认缺失，不能据此解释模型为何漏做或说当前版本一定会重现。

[已有处置记录](../verify-group-work-before-completion/execution.md) 和 [当前收尾检查](../../../rust/core-host/src/native/chat/model.rs#L856) 说明已针对明确派给现任群主的待验步骤拦截普通收尾。不能把它再次算成本提案的新修复。自然收尾仍按 [逐项结算](../../../rust/core-host/src/native/chat/work.rs#L642) 和 [请求汇总](../../../rust/core-host/src/native/chat/group.rs#L205) 执行。取消、中断等另保留实际原因。
