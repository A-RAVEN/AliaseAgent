# 双端回执故障实测

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-10。发送、选图或粘贴图片、输入新草稿、查询回执均通过实际客户端用鼠标操作。Android 15 模拟器的已配对网关及 Windows WebView2 的测试 WebSocket 各经过一个本机转发器。桌面验收构建通过项目现有的 VITE_CORE_WS 设置测试端点。转发器只延迟原始请求、丢弃实际回包或断开连接。核心、工具、数据库和所示回执均为实际实现；模型使用隔离网关夹具。

| 平台与现场 | 原载荷 | 在途及新草稿 | 恢复后 |
| --- | --- | --- | --- |
| Android 查询先到 | [发送前](mouse/r5-mobile-payload.jpg) | [双击后](mouse/r5-mobile-pending.jpg) · [新草稿 A](mouse/r5-mobile-query.jpg) | [只收到一条消息](mouse/r5-mobile-completed.jpg) |
| Android 丢最终回执 | [发送前](mouse/r6-mobile-payload.jpg) | [新草稿 B](mouse/r6-mobile-draft.jpg) | [回执与草稿](mouse/r6-mobile-completed.jpg) |
| Windows 查询先到 | [发送前](mouse/r7-pc-payload.jpg) | [双击后](mouse/r7-pc-pending.jpg) · [新草稿和查询](mouse/r7-pc-query.jpg) | [回执与草稿](mouse/r7-pc-completed.jpg) |
| Windows 丢最终回执 | [发送前](mouse/r8-pc-payload.jpg) | [等待执行与新草稿](mouse/r8-pc-draft.jpg) | [回执与草稿](mouse/r8-pc-completed.jpg) |

## 接收端核对

下表分别从转发器日志、隔离核心的 messages 与 send_receipts 表读取。工具按本次公开消息到下一条用户消息之间的唯一调用 ID 计数，避免把同一调用保存的不同快照重复计为执行。

| 场景 | 客户端发送数 | 查询返回 unknown 次数 | 公开用户消息序号 | 附件数 | 工具调用 | 最终回执 |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| R5-LATE | 1 | 20 | 92 | 1 | read_file × 1 | completed |
| R6-DROP | 1 | 0 | 95 | 1 | read_file × 1 | completed |
| R7-LATE | 1 | 23 | 98 | 1 | read_file × 1 | completed |
| R8-DROP | 1 | 0 | 101 | 1 | read_file × 1 | completed |

查询先到的两次均在转发器放行前至少读到一次 unknown，在此期间客户端没有重发。丢回执的两次均拦截到核心实际生成的 completed 回包，重连后客户端用同一标识查询到该终态。四份新草稿在恢复后继续显示。

## 转发器日志摘录

首列是测试机单调时钟的秒数，发送标识仅保留散列前缀。

```text
1386648.26 send R5-LATE 4909ac2483 first=True
1386649.83 query result R5-LATE: unknown
1386683.89 forward original R5-LATE once
1386684.14 query result R5-LATE: completed
1386752.17 send R6-DROP abc47230de first=True
1386767.30 drop actual response R6-DROP status=completed
1386769.05 query result R6-DROP: completed
1386956.17 send R7-LATE 219b315e43 first=True
1386957.19 query result R7-LATE: unknown
1386995.94 forward original R7-LATE once
1386997.89 query result R7-LATE: completed
1387073.41 send R8-DROP 68f2737338 first=True
1387088.50 drop actual response R8-DROP status=completed
1387089.50 query result R8-DROP: completed
```

## 双击与工具执行后失败

桌面第一次双击发送 R9 时，第一击受理后按钮变为「停止」，第二击取消了该轮。核心公开用户消息序号 104 的回执外层 completed，结果为 cancelled。修复让停止按钮忽略同一连击的后续 click，同时保留独立单击和键盘激活。回归单测覆盖第二击和随后单击停止，前端全量 38 文件、383 项通过。

在 Windows、Android 上重新用鼠标双击发送带图消息。两端都进入执行状态，各完成一次 read_file。模型夹具在收到真实工具结果后返回 HTTP 400，客户端显示工具后的失败，没有重发消息或误停。手机在运行中输入的 D 在失败后仍可见。两端用同一隔离核心；桌面使用 WebView2，手机使用 Android 15 模拟器上的原生 APK。

| 现场 | 发送前 | 操作及结果 |
| --- | --- | --- |
| Windows 修复前 | [原载荷](mouse/r9-pc-payload.jpg) | [误停](mouse/r9-pc-draft.jpg) |
| Windows 修复后 | [原载荷](mouse/r9-fixed-load.jpg) | [双击后](mouse/r9-fixed-click.jpg) · [工具调用、原消息、失败终态](mouse/r9-fixed-terminal.jpg) |
| Android 修复后 | [原载荷](mouse/r10-phone-payload.jpg) | [执行中](mouse/r10-phone-running.jpg) · [输入独立草稿](mouse/r10-phone-draft.jpg) · [工具调用、原消息、失败终态](mouse/r10-phone-terminal.jpg) |

受理前拒绝另有一次未通过的尝试。先暂扣 Windows 原请求，再由手机占用同一单聊；桌面连接在原请求放行前已经重连。记录只证明查询返回 unknown，不能据此判断桌面收到过 busy 或用户可以安全重试。该用例保留待验。[桌面原稿](mouse/r11-pc-payload.jpg) · [原请求在途](mouse/r11-pc-inflight.jpg) · [手机占用同一单聊](mouse/r11-phone-hold.jpg)
