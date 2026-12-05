## MODIFIED Requirements

### Requirement: 核心心跳

核心 SHALL 在启动后按 `core.health.heartbeat_interval_ms`（默认 5000，合法范围 1000–60000）周期写心跳文件 `<数据根>/core.heartbeat`（内容含时间戳与递增序号），由 Dart `Timer` 驱动——事件循环停摆则心跳停更，使「进程活着但事件循环死了」在进程外可判。心跳写入失败 SHALL 只记日志、MUST NOT 影响核心其它功能。心跳是探测信号，MUST NOT 被当作业务状态载体。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 正常运行的核心心跳常新

- **WHEN** 核心正常运行
- **THEN** `core.heartbeat` 的修改时间与序号持续推进，间隔不超过配置的心跳周期

#### Scenario: 事件循环停摆则心跳停更

- **WHEN** 核心主 isolate 被同步阻塞（如 `debug.stall` 注入）
- **THEN** 心跳文件停止更新，外部读取者能据此判定事件循环失去响应

### Requirement: VM service 带外诊断通道

核心 SHALL 以启用 VM service 的方式启动（localhost、自动端口），启动后把 service URI 写入 `<数据根>/core.vmuri`（文件落盘，MUST NOT 只经 stdout 传递——stdout 本身可能是故障点）。壳在判定假死后 SHALL 经 VM service（WS JSON-RPC）枚举 isolate 并抓取调用栈，写入事件包。`core.health.vm_service`（默认 true）可关闭该通道；关闭时证据阶梯从 MiniDump 级开始。VM service 只绑 127.0.0.1；其无鉴权 localhost 攻击面 SHALL 在用户文档写明。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: URI 落盘可发现

- **WHEN** 核心以 VM service 启用启动
- **THEN** `<数据根>/core.vmuri` 存在且含可连接的 ws URI；stdout 不可用时该文件仍可用

#### Scenario: 主 isolate 阻塞时尝试取栈

- **WHEN** 核心主 isolate 被 `debug.stall` 阻塞，壳经 VM service 请求 isolate 栈
- **THEN** 拿到栈（含阻塞点帧）或明确失败并落 MiniDump 级——两条路径都有断言，不允许静默无证据

### Requirement: 证据阶梯与事件包

判定假死后、恢复动作之前，壳 SHALL 按阶梯采集证据并落事件包 `<数据根>/logs/incidents/<yyyyMMdd-HHmmss>/`：① VM service 全 isolate 栈（`stacks.txt`，不可得时记录原因）；② `MiniDumpWriteDump` 全 dump（壳 P/Invoke dbghelp，无需外部工具； VM service 失败时它是主证据，原生栈等待目标可区分等锁/等管道写/等 socket）；③ 壳侧快照（netstat 中核心连接分布、线程状态、core 与 sidecar 日志尾部、心跳读数）；④ `incident.json`（判定类别、双信号读数、各阶梯成败、时间线）。事件包按 `core.health.incident_keep`（默认 20，范围 1–100）轮转删最旧。dump 含进程内存（可能有密钥），SHALL 只在事件包目录留存并在用户文档写明敏感性，MUST NOT 外传。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 事件包完整可归因

- **WHEN** 一次假死被判定
- **THEN** 事件包目录含 incident.json（类别=假死、双信号读数、阶梯各级成败）、stacks.txt 或 dump、壳侧快照；仅凭事件包能说出「主 isolate 卡在哪一类调用」

#### Scenario: 事件包轮转

- **WHEN** 事件包数量超过 `incident_keep`
- **THEN** 最旧的被删除，数量回落到上限内

### Requirement: 异常现场的唯一规范位置

一切异常证据 SHALL 只落在 `<数据根>/` 下的固定路径：事件包 `logs/incidents/<yyyyMMdd-HHmmss>/`、壳日志 `logs/desktop-shell.log`、C++ 日志 `logs/sidecar.log`、C++ dump `crashes/`。这些路径 SHALL 来自代码常量（壳 `ShellPaths` 与核心配置目录解析），MUST NOT 散落第二处、MUST NOT 使用时间戳以外的随机命名。`CLAUDE.md` 的「异常现场地图」条与 `Docs/user-guide/troubleshooting.md` SHALL 写明同一张有序查找图（事件包 → 壳日志 → sidecar 日志 → crashes → 进程/端口实况）与假死特征（0 CPU + 日志停更 + 端口接受不应答），使用户报告异常时助手无需反问即可直查。文档中的每个现场路径 SHALL 与代码常量双向一致（守卫测试：文档写了代码没有 → 红；代码定义了文档没写 → 红）。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 事件包路径是常量不是约定

- **WHEN** 核对事件包输出位置的来源
- **THEN** 它来自壳/核心的路径常量（与 `ShellPaths` 同源），不是散落在各调用点的字符串拼接；改常量则守卫测试红

#### Scenario: 现场地图三方一致

- **WHEN** 对照 `CLAUDE.md` 异常现场地图、`troubleshooting.md` 假死条目与代码路径常量
- **THEN** 三者的路径集合一致（双向），且文档写明有序查找顺序与「先查完再开口、禁止反问用户」的契约
