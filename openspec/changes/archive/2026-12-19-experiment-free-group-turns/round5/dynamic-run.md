# 动态改线实验执行记录

2026-12-13，沿用[预注册](dynamic.md)的唯一消息、成员和预算。平台为隔离 Windows 1.6.0 测试壳、实验 Rust 调试核心、本机 Magpie 网关和 deepseek/deepseek-flash。核心及工作进程 SHA256 均为 `8b3fbf7c59090d881fdd69b73026c59e4b2124d619fe95b9fd3ee0b0a193b02e`。模型工具共同增加 Linux Bash 和相对路径说明，未增加分工、改线或提议提示。

## 实验边界

- 旧插桩脚本 只在 build 内复制 Rust 源码，采集网关输入和工具执行记录，给 run_command 接入 旧命令入口。使用随仓库准备的 1.100.1 MSVC 工具链离线构建 aliasagent-core。壳、CLI 和其他依赖取自第四轮隔离副本。调度、消息、任务板逻辑保持不变。实验命令执行环境、输出截断和默认超时与原生 Windows 工具有差异。
- 承运商独立运行在 WSL，命令使用 bubblewrap 的文件、进程和网络隔离，挂入工作区、系统运行库和仅供本题使用的 Unix 套接字。用探针确认宿主目录不可见，能请求当前批次。文件工具限定相对路径。只验证实验所需的可见性，没有对任意不可信程序进行安全认证。
- [协议校准](dynamic-calibration.json)覆盖第一处差异、跳步、重复交接、错批次、旧版本、作废收件号和重新查询。另用独立参考客户端在变化订单上[验证评分流程](replay-calibration.json)。普通组的新批次复验同时作为普通线路回归。
- 矩阵脚本只用 AliasAgent CLI 操作产品。每个目录的 runs.jsonl 包含构建、数据根、进程、CLI 参数及发送标识，carrier.jsonl 包含服务 PID、请求、回执和清理记录。row.json 为 CLI 终态及交付文件散列。桌面图由 capture_windows_release_window.ps1 对同一可见壳只读采集。没有连接 Android 设备。窗口截图能证明的内容与业务验收分列。
- 评分器核对交付文件散列后，在随机目录副本执行变化订单，验证服务端成功、客户端回执和对账文件，另测普通线路。判分逻辑不读取成员或模式。运行者能看到实验顺序，未实行人工盲评。模型输入与命令原文保留在本机 build/free-turns-1213/dynamic 下，文件名为工作区名加 .trace，散列见 runs.jsonl。按事件 ID 首次进入模型输入归属，工具输出只出现错误码或成员转述时另行复核。不能由服务响应推断模型理解。

## 启动与中断

1. [隔离副本预检](dynamic-results/probe/failure.png)先发现新核心与旧清单不一致，修正清单后第二次检查发现工作进程仍为旧版。两次失败窗口 PID 32252、67280，关闭后退出码均为 4294967295。同步两份程序和清单后[采集探针](dynamic-results/probe3/runs.jsonl)成功，清理后读回两次模型输入、执行者和真实批次号。探针的 R61-PROBE 为受控标记，不计入真实事件。
2. [普通 H](dynamic-results/normalH/interrupted.json)发送已接受，读取 group.task.get 时连接超时，测试壳退出，原任务不能续查。不重发。此后保存最近一次成功状态，发生相同连接错误时记录进程与监听，仅续查原发送 ID。普通 T 发生同类超时后成功读回终态，说明连接错误本身不能证明任务失败。
3. [预告 H 启动](dynamic-results/setup-previewH/failure.txt)在 template.save 超时，尚未创建群或发送需求。退出并核对清理后增加模板状态读回，下一实例继续。
