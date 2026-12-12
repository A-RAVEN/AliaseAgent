# Android 5558 模拟器窗口退出

2026-12-12 09:33:51（香港时间），操作员在专用 Android 5558 的路径选择流程中看到窗口消失。Windows 上同一时刻的 Android Emulator Crashpad minidump 将异常定位到模拟器的 `qemu-system-x86_64.exe` 进程。

| 只读证据 | 观察结果 |
| --- | --- |
| Minidump 时间和进程 | 09:33:51，QEMU PID 58700，启动于 03:29:41。Dump 内进程参数同时包含 AVD `rustmobile` 和 `-port 5558`，操作者另确认原实例 PID。稍后 Windows 已无该 PID。 |
| 原生异常 | `0xC0000005`，异常参数标记执行写入时触发访问冲突。异常指令位于 `qemu-system-x86_64.exe` 的模块偏移 `0x2923dd7`。 |
| 隔离的恢复尝试 | 操作者另起的 QEMU PID 77580 于 09:36:11 启动。该次启动日志报告 `QEMU2 main loop` 15 秒未响应，选定序列号当时未出现在 ADB。该 PID 由操作者处理。这是后续启动事件。 |

主窗口消失对应旧 5558 的 QEMU 原生崩溃和退出。现有证据不足以判断宿主模拟器为何发生访问冲突，也不足以将其归因于当前路径选择动作或图形后端。后续启动挂起不能解释旧进程的崩溃。[更早的 W03 应用内输入超时另有系统 ANR 记录](android-wizard-input-timeout.md)。

本报告只保留时间、PID、异常分类、模块偏移及校验值。原始 Crashpad dump 保留在本机临时目录。SHA-256 为 `5a8e8bfbdb88f7dcd7b848f10c5b7e38dbd91f754e8f4553df98bc1a128ebe67`。诊断期间只读取 Windows 进程元数据、Crashpad 和专用 5558 的 ADB 状态，恢复由原操作者执行。
