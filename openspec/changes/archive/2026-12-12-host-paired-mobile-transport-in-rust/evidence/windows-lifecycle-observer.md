# Windows 本机生命周期工件的进程观察

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

旧版生产 kernel 生命周期用例耗时 87.828 s、退出 1。已完成监听归属、32 MiB 附件、并发客户端、两轮闲置后连接及端口拒绝检查。最后记录为 `finally` 内 `processInfo()` 启动的 `powershell.exe Get-CimInstance Win32_Process` 达到 8 s 时限。这个调用是测试观察器，无法从覆盖原异常的清理异常还原套件主流程当时的首次失败。旧记录见 `build/process-tree-full/logs/rust_listener_lifecycle.log`。

新观察器为整个测试只启动一个 PowerShell 进程。Windows 原生 API 读出完整可执行路径、进程和父进程 ID、精确创建 FILETIME。活动 worker 通过实际 `core.ping` 与 Rust 父进程、预期 旧虚拟机 路径交叉核验，观察器持有该 worker 的原生进程句柄。进程退出时等原句柄发出信号，强退也只作用于该句柄。句柄和请求中的 PID、父 PID、创建时间及路径必须全部匹配。独立小进程的对照验证错误的路径、父 PID 或创建时间全部拒绝，真实匹配才强退并报告退出。主断言错误和清理错误分别保留，未确认释放的测试根不清除。

中间版本去掉了 CIM，但仍按 PID 为已退出中的进程重开句柄。一次临时复验显示 Windows 也会在这段短窗口拒绝重新打开。最终使用启动时已核实的保留句柄，无需把访问拒绝当成退出。产品代码、产品时限、附件与非法协议输入断言保持原样。[生命周期脚本](../../../../../web/e2e/rust_listener_lifecycle.mjs) · [Windows 观察器](../../../../../web/e2e/rust_listener_process_observer.ps1)

手机专用 kernel 的测试入口要求额外的 `mobile-fixture.json` 和匹配的测试公证书。直接交给本机生命周期入口会在准备前退出。按范围约定，本机套件仍只运行生产 kernel。手机专用 kernel 已由配对传输及持久化套件覆盖，分别耗时 54.844 s 和 12.359 s，退出 0。未把临时重复套件模式纳入工件。

| 生产 kernel 对照 | 耗时（s） | 退出码 |
| --- | ---: | ---: |
| 原 CIM 观察器 | 87.828 | 1 |
| 原生查询的中间版本 | 80.135 | 0 |
| 最终保留进程句柄的观察器 | 82.250 | 0 |

最终复跑的两轮闲置分别为 15,010 和 15,008 ms，每轮原连接及八条新连接均能调用。宿主强退后 worker 退出，worker 强退后宿主退出且断开的客户端收到 1001，同数据根再次启动和正常停机成功。非法 pipe 输入及非 test 启动分别按原断言拒绝。最终日志为 `build/process-tree-full/logs/lifecycle-retained-observer-production.log`。宿主 SHA-256 为 `407212873f93c7bf381afd9c6aa1baffff9b218dfb41e2d10f1fbdf9004d91ab`，生产 kernel 为 `f159337fccc53d641bd9f079ffe483dd87f232338b4b9c40956c9f866fb71fe4`。
