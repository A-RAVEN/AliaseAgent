# core-health-monitoring Specification

## Purpose
Keep the core's health observable and recoverable from outside the process: a heartbeat file that stops when the event loop stalls, a two-signal liveness probe in the desktop shell (WS `core.ping` plus heartbeat freshness), an evidence ladder (VM service stacks → full MiniDump → shell-side snapshot) captured into an incident package before any recovery action, rate-limited automatic restart for a judged hang, per-request attribution for a stalled model stream, and a gated `debug.stall` fault-injection hook. Process death stays on the existing shell crash path (explicit restart); this capability covers the "process alive but not working" family and defines the one canonical location for incident evidence.
## Requirements
### Requirement: 核心心跳

核心 SHALL 在启动后按 `core.health.heartbeat_interval_ms`（默认 5000，合法范围 1000–60000）周期写心跳文件 `<数据根>/core.heartbeat`（内容含时间戳与递增序号），由 Dart `Timer` 驱动——事件循环停摆则心跳停更，使「进程活着但事件循环死了」在进程外可判。心跳写入失败 SHALL 只记日志、MUST NOT 影响核心其它功能。心跳是探测信号，MUST NOT 被当作业务状态载体。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 正常运行的核心心跳常新

- **WHEN** 核心正常运行
- **THEN** `core.heartbeat` 的修改时间与序号持续推进，间隔不超过配置的心跳周期

#### Scenario: 事件循环停摆则心跳停更

- **WHEN** 核心主 isolate 被同步阻塞（如 `debug.stall` 注入）
- **THEN** 心跳文件停止更新，外部读取者能据此判定事件循环失去响应

### Requirement: 假死双信号探测

壳 SHALL 在核心就绪后周期性探测：WS `core.ping`（间隔 `core.health.ping_interval_ms` 默认 5000、单次超时 `core.health.ping_timeout_ms` 默认 3000）与心跳文件新鲜度（停更阈值 = 3 × `heartbeat_interval_ms`，派生不另设数）。**仅当** ping 连续失败 ≥ `core.health.ping_failures`（默认 3，范围 1–10）**且** 心跳停更超阈值，才判定「假死」；单一信号 MUST NOT 触发判定（防瞬时 backlog / 文件 I/O 抖动误报）。判定结果与两个信号各自的读数 SHALL 写壳日志。探测 MUST NOT 干扰核心正常请求（ping 是既有轻量 RPC）。

#### Scenario: 双信号齐备判假死

- **WHEN** 核心被注入主 isolate 阻塞（`debug.stall`），ping 连续 3 次超时且心跳停更
- **THEN** 壳在有界时间（≤ 失败次数 ×（间隔+超时）+ 余量）内判定假死，日志含两个信号的读数

#### Scenario: 单信号异常不误判

- **WHEN** ping 连续失败但心跳仍新鲜（或心跳停更但 ping 正常）
- **THEN** 不判定假死、不触发恢复，日志记录该单信号异常供观察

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

### Requirement: 限频自动恢复

判定假死且证据采集完成后，壳 SHALL 自动恢复：`core.shutdown` 礼停 → 超时终止进程树 → 重新启动核心 → 就绪探测 → 窗口重载，并以托盘气泡告知「检测到核心无响应，已抓现场并重启」。`core.health.auto_restart`（默认 true）为 false 时 SHALL 只抓证据 + 气泡提示，转入既有显式重启路径。`core.health.auto_restart_cooldown_ms`（默认 600000，范围 60000–3600000）内第二次假死 SHALL 不再自动重启（只抓证据 + 提示），防止重启循环掩盖原因；该退化 SHALL 写日志。进程死亡的崩溃路径 MUST NOT 因本要求改变（仍显式重启）。

#### Scenario: 假死自动恢复并告知

- **WHEN** 假死判定且证据采集完成（cooldown 外）
- **THEN** 核心被重启、就绪后窗口重载、托盘气泡说明已抓现场；事件包在重启前已完整落盘

#### Scenario: cooldown 内第二次假死退化显式

- **WHEN** cooldown 窗内发生第二次假死
- **THEN** 只采集证据并气泡提示用户显式重启，MUST NOT 再次自动重启；日志写明退化原因

#### Scenario: 进程死亡仍走显式重启

- **WHEN** 核心进程意外退出（非假死）
- **THEN** 行为与既有「核心崩溃可归因且可显式重启」一致，MUST NOT 自动重启

### Requirement: 模型流停滞归因

核心 SHALL 为每个在途模型请求记录最近一次收到字节的时间；周期检查（复用心跳周期）发现某请求超过 `core.health.model_stall_ms`（默认 60000，范围 5000–600000）无新字节 ⇒ 写 WARN 日志，点名 provider、model、已等待时长、已收字节数与请求用途（主轮/摘要/反应轮）。v1 SHALL 只归因、MUST NOT 中止或重试该请求。该 WARN 是「上游无声不断连」与「核心假死」的区分证据：它能打出来说明事件循环还活着。

#### Scenario: 上游停滞有请求级归因

- **WHEN** 假网关接受请求后既不回数据也不断连，超过停滞阈值
- **THEN** 日志出现点名 provider/model/已等待/已收字节的 WARN；同期 `core.ping` 仍正常响应（核心未假死）

#### Scenario: 正常流式不误报

- **WHEN** 模型正常流式输出（token 间隔远低于阈值）
- **THEN** 不出现停滞 WARN

### Requirement: 调试故障注入钩子

`core.debug_hooks=true`（默认 false）时，核心 SHALL 注册 `debug.stall {seconds}` RPC：主 isolate 同步阻塞指定秒数（模拟事件循环停摆）。默认关闭时调用 SHALL 返回可归因错误（说明需 `core.debug_hooks=true`）。该方法名 SHALL 进 `kCoreRpcMethodNames` 与 `_registerMethods`（门控在实现内，保持注册一致性守卫通过），并 SHALL 在用户文档「调试」小节说明用途与风险（生产勿开）。

#### Scenario: 钩子开启时可注入阻塞

- **WHEN** `core.debug_hooks=true` 且调用 `debug.stall {seconds: 300}`
- **THEN** 主 isolate 阻塞指定时长，心跳停更、ping 不应答——复现假死现场

#### Scenario: 默认关闭时调用可归因失败

- **WHEN** `core.debug_hooks` 未开启时调用 `debug.stall`
- **THEN** 返回可归因错误（点名需开启的键），核心行为不受影响

### Requirement: 故障注入验证矩阵（鲁棒性的可执行证明）

每一类已枚举失效 SHALL 有一个自动化诱导测试，断言三件事：**有界时间内被发现、证据正确归因、恢复动作发生**。矩阵至少覆盖：A 杀核心进程（既有崩溃路径归因）；B1 `debug.stall` 假死（双信号判定 + 事件包含栈或 dump + 自动重启）；B2 stdout 洪峰 + 人为慢消费（丢弃计数 >0 可见且核心心跳常新、不误判假死）；D 假网关停滞（停滞 WARN 归因正确且 ping 仍通）；F WebView2 `ProcessFailed`（handler 触发日志与重载逻辑）。矩阵中任何一类「只能靠人工观察」都 SHALL 在任务与文档中如实标注（如 F 的 renderer 真杀属人工核）。该矩阵是「绝大多数崩溃情况都能立刻定位异常」的验收载体：任一诱导测试失败 = 本能力不达标。

#### Scenario: 矩阵逐类通过

- **WHEN** 运行故障注入测试套件
- **THEN** A/B1/B2/D/F 每类诱导都产出「发现时间有界 + 归因正确 + 恢复发生」的通过证据；任何一类失败或缺席即整体失败

#### Scenario: 归因正确性可核

- **WHEN** 检查 B1 诱导的事件包
- **THEN** incident.json 的类别是假死、stacks.txt 含注入的阻塞帧（或 dump 存在且记录 getStack 失败原因），不允许「抓了什么算什么」

### Requirement: 异常现场的唯一规范位置

一切异常证据 SHALL 只落在 `<数据根>/` 下的固定路径：事件包 `logs/incidents/<yyyyMMdd-HHmmss>/`、壳日志 `logs/desktop-shell.log`、C++ 日志 `logs/sidecar.log`、C++ dump `crashes/`。这些路径 SHALL 来自代码常量（壳 `ShellPaths` 与核心配置目录解析），MUST NOT 散落第二处、MUST NOT 使用时间戳以外的随机命名。`CLAUDE.md` 的「异常现场地图」条与 `Docs/user-guide/troubleshooting.md` SHALL 写明同一张有序查找图（事件包 → 壳日志 → sidecar 日志 → crashes → 进程/端口实况）与假死特征（0 CPU + 日志停更 + 端口接受不应答），使用户报告异常时助手无需反问即可直查。文档中的每个现场路径 SHALL 与代码常量双向一致（守卫测试：文档写了代码没有 → 红；代码定义了文档没写 → 红）。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 事件包路径是常量不是约定

- **WHEN** 核对事件包输出位置的来源
- **THEN** 它来自壳/核心的路径常量（与 `ShellPaths` 同源），不是散落在各调用点的字符串拼接；改常量则守卫测试红

#### Scenario: 现场地图三方一致

- **WHEN** 对照 `CLAUDE.md` 异常现场地图、`troubleshooting.md` 假死条目与代码路径常量
- **THEN** 三者的路径集合一致（双向），且文档写明有序查找顺序与「先查完再开口、禁止反问用户」的契约

### Requirement: 健康监控配置键

以下键 SHALL 进配置解析路径并登记 `Docs/user-guide/configuration.md`（默认值/范围/出处）：`core.health.ping_interval_ms`（5000）、`core.health.ping_timeout_ms`（3000）、`core.health.ping_failures`（3，1–10）、`core.health.heartbeat_interval_ms`（5000，1000–60000）、`core.health.model_stall_ms`（60000，5000–600000）、`core.health.incident_keep`（20，1–100）、`core.health.auto_restart`（true）、`core.health.auto_restart_cooldown_ms`（600000，60000–3600000）、`core.health.vm_service`（true）、`core.debug_hooks`（false）。缺失/非法值回落缺省并留一次日志；MUST NOT 写死无出处魔数。

#### Scenario: 配置键双向一致

- **WHEN** 跑文档守卫测试
- **THEN** 上述每个键都在 configuration.md 键表与代码解析路径双向存在；非法值回落缺省且留日志

### Requirement: 心跳新鲜时的本地连接故障取证

桌面壳 SHALL 区分探测当次结果、连续失败次数和假死判定；在心跳持续更新而新连接持续失败时提供轻量现场和恢复指引，维持既有双信号自动恢复条件。

#### Scenario: 核心仍有心跳但本地新连接持续失败

- **WHEN** 桌面壳新建连接执行 core.ping 连续失败达到既有阈值，而核心心跳新鲜
- **THEN** 壳提示本地核心连接异常并说明现有的显式恢复操作，在当前环境记录首次故障时刻、实际端口、监听及进程观测、心跳读数与错误类别。连续同一故障只提示并取证一次，不自动重启核心。探测恢复后记录恢复时刻，后续独立故障可重新取证。

#### Scenario: 当次 ping 失败但未达到连续失败阈值

- **WHEN** 心跳异常且本次 ping 未响应，累计 ping 失败次数尚未达阈值
- **THEN** 记录本次未响应和实际累计次数，保留单信号判定，诊断文字不得声称本次 ping 成功。
