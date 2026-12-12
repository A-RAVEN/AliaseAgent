# Windows 原 Dart 组合配对的桌面 WebSocket 关闭时序

按[既有对照](final-transport-regression.json)复验原完整组合场景。使用 Windows x64 Dart 3.11.5 和 Node 22.20.0，在独立源码副本及三个临时 `test` 数据根中串行运行。一次前置启动因缺少 sidecar 选择文件没有进入场景，补齐后完整组合只运行三次。未改产品源码或套件超时。桌面 `core.wsUrl` 是 Node 到 Dart `HttpServer` 的端对端环回 `ws://127.0.0.1:<临时端口>/ws`。诊断查询参数只标记目标桌面连接，手机 TLS 转发器不在该路径上。

| 完整轮次 | 桌面 WS 建立到首个 CLOSE（ms） | 首个 CLOSE 所处阶段 | 首个 CLOSE 到测试清理（ms） | 后续结果 |
| --- | ---: | --- | ---: | --- |
| 1 | 8,778 | CLI `task wait` | 22,341 | 后续 `group.create` 超时 |
| 2 | 8,585 | CLI `task wait` | 22,471 | 后续 `group.create` 超时 |
| 3 | 14,363 | 原任务 CLI `task status` | 15,074 | 后续 `group.create` 超时 |

每轮 Node `ws` 都先解析收到的 CLOSE opcode 8，帧无状态码，Node 记为 1005。随后该库才调用 `close(undefined)` 并发出回复 CLOSE。第三轮也监测 Node 底层 TCP 的 `end()`、`destroy()` 和 error，首个 CLOSE 之前无这些事件。测试的 `finally` 和主动 `pc.close()` 都晚于首个对端 CLOSE。用于结束隔离核心的正常 `core.shutdown` 来自另一条连接，同样在首个 CLOSE 之后。

Dart 的目标桌面连接三次均进入 `onDone` 并报告 1006。Node 收包与 Dart `onDone` 出现在同一毫秒或相差 1 ms，跨进程的回调时钟无法可靠区分这两个回调的先后。线上的方向由同一个 Node 观测点提供。首个 CLOSE 前没有目标连接的 Dart 应用层主动关闭、停止核心或强制关闭本机 HTTP 监听入口。1006 是 Dart 本地观察值，1005 是 Node 对空 CLOSE 的解释，线上并未发送这两个保留状态值。

结果排除测试清理及桌面 Node 的主动关闭发起本次关闭，也未发现该连接先收到核心停机指令。该 SDK 在 WebSocket 输入异常结束时可自动输出无状态 CLOSE，与观测相符。剩余未知是 Dart 的底层输入流为何在组合场景中先结束。CLI 阶段是时序关联，尚未建立 CLI 或本次 Rust 迁移改动引起关闭的因果关系。诊断只保留时刻、阶段、方向及状态数字，未读取或输出帧内容、凭据或用户数据。
