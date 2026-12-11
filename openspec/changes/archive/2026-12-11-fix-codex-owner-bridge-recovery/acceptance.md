# Codex 群主本地工具连接验收

## 已复现的故障

12 月 7 日开发版现场，05:22 开始出现持续的桌面壳新连接失败，核心心跳继续推进。10:18 群窗口仍可发送，GPT 的 Codex 已建线程，向 127.0.0.1:16706 发起 MCP initialize 连续三次失败。旧版将无法发现服务报告成了缺少 `group_route`。现场没有留下首次异常时的端口占用或监听器结束记录，无法确定当天是哪一环导致连接中断。

隔离复现使用临时数据库、真实回环监听和已连接的群聊 WebSocket。在测试进程中主动关闭底层监听套接字，暂时延后同端口重新绑定。原有连接仍可 ping 和发群消息，心跳文件继续更新，但新建 WS 与 MCP initialize 均失败。修复前，此条件复现了同一句群主错误，随后原端口一直不再接受新连接。[回归测试](../../../../test/integration/core_listener_recovery_test.dart)

## 修复后的同一试验

Windows 上使用开发版桌面壳的 `CorePingClient`、本机 Codex 0.173.0-alpha.4.1 以及隔离群聊核心，采样的端口为 62407，核心测试进程 PID 为 70272。

| 观测 | 监听中断时 | 恢复原端口后 |
|---|---|---|
| 桌面壳新建 WS 并执行 ping | NotResponding | Ok |
| 真实 Codex 的线程工具目录 | 初始化失败，可关联到当前成员的本地地址 | 读到 `group_route` |
| 原群的确定性集成轮 | 显示无法连接本地工具服务。没有模型 turn 和派工决定 | 新消息触发一次模型 turn 和一次路由决定 |

真实 Codex 目录探针运行于临时目录，无模型调用。最后一行使用真实核心、SQLite 和 MCP 通信，模型响应由测试进程提供。代码在监听流意外结束时尝试恢复原端口；系统持续拒绝连接、端口占用等情况由桌面健康诊断提示显式恢复。恢复原进程监听只在上述可重复故障中得到验证。

复跑默认隔离用例可使用 `flutter test test/integration/core_listener_recovery_test.dart`。在 Windows 开发机将环境变量 `ALIASAGENT_PROBE_CODEX` 指向本机 codex.exe 后运行同一用例，还会核对桌面壳的实际探测结果与真实 Codex 目录。需要已构建的开发版桌面壳及 PowerShell 7。

## 桌面与前端回归

- Windows 桌面壳 Release 测试 154/154 通过。覆盖首次异常、单次取证、恢复、独立故障再发生以及双信号假死原有行为。轻量连接记录只含结构化探测信息，可区分底层套接字拒绝连接和超时。[健康监控测试](../../../../shell/test/AliasAgent.Desktop.Tests/CoreHealthWatchdogTests.cs)
- Web 前端 28 个测试文件、304 项全部通过。默认并发首轮有 5 个测试进程启动超时，改用 `--maxWorkers=2` 后完整复跑通过。
- 核心正常停机及 Codex stdio 测试合跑 11/11 通过。真实子进程用虚构成员令牌同时填入错误路径和嵌套 URL，测试核对诊断归因、应用日志和退出异常的脱敏。[stdio 测试](../../../../test/integration/external_app_server_client_test.dart)
- Codex 适配器、群主集成、运行器契约和本地监听恢复四个文件合跑 27/27 通过。覆盖换任撤权、同一成员失败后恢复、身份变化、握手重试、投递水位以及目录延迟时取消。串行群主轮现会登记正在执行的成员，取消能够传到等待目录的执行器。[群主集成测试](../../../../test/integration/external_group_owner_test.dart)
- 群路由、并行反应和调度回归合跑 75/75 通过。OpenSpec 严格校验通过。

## 开发版群聊

通过桌面开发版的群成员和群主界面完成任命与换任，使用已有 Codex 和普通网关模板。群主派工、两名成员的实际工具记录及公开交付见[开发版 GUI 记录与截图](evidence/gui.md)。
