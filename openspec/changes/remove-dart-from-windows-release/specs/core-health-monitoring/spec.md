## MODIFIED Requirements

### Requirement: 核心心跳

核心 SHALL 在启动后按 `core.health.heartbeat_interval_ms`（默认 5000，合法范围 1000–60000）周期写心跳文件 `<数据根>/core.heartbeat`（内容含时间戳与递增序号），由 Rust 业务进程的处理循环驱动——事件循环停摆则心跳停更，使「进程活着但事件循环死了」在进程外可判。心跳写入失败 SHALL 只记日志、MUST NOT 影响核心其它功能。心跳是探测信号，MUST NOT 被当作业务状态载体。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 正常运行的核心心跳常新

- **WHEN** 核心正常运行
- **THEN** `core.heartbeat` 的修改时间与序号持续推进，间隔不超过配置的心跳周期

#### Scenario: 事件循环停摆则心跳停更

- **WHEN** 核心业务循环 被同步阻塞（如 `debug.stall` 注入）
- **THEN** 心跳文件停止更新，外部读取者能据此判定事件循环失去响应

### Requirement: 假死双信号探测

壳 SHALL 在核心就绪后周期性探测：WS `core.ping`（间隔 `core.health.ping_interval_ms` 默认 5000、单次超时 `core.health.ping_timeout_ms` 默认 3000）与心跳文件新鲜度（停更阈值 = 3 × `heartbeat_interval_ms`，派生不另设数）。**仅当** ping 连续失败 ≥ `core.health.ping_failures`（默认 3，范围 1–10）**且** 心跳停更超阈值，才判定「假死」；单一信号 MUST NOT 触发判定（防瞬时 backlog / 文件 I/O 抖动误报）。判定结果与两个信号各自的读数 SHALL 写壳日志。探测 MUST NOT 干扰核心正常请求（ping 是既有轻量 RPC）。

#### Scenario: 双信号齐备判假死

- **WHEN** 核心被注入业务循环 阻塞（`debug.stall`），ping 连续 3 次超时且心跳停更
- **THEN** 壳在有界时间（≤ 失败次数 ×（间隔+超时）+ 余量）内判定假死，日志含两个信号的读数

#### Scenario: 单信号异常不误判

- **WHEN** ping 连续失败但心跳仍新鲜（或心跳停更但 ping 正常）
- **THEN** 不判定假死、不触发恢复，日志记录该单信号异常供观察

### Requirement: 证据阶梯与事件包

判定假死后、恢复动作之前，壳 SHALL 按阶梯采集证据并落事件包 `<数据根>/logs/incidents/<yyyyMMdd-HHmmss>/`：① `MiniDumpWriteDump` 原生转储（壳调用 dbghelp，生产记录线程信息、故障 PID 与转储结果，保留栈和线程状态）；② 壳侧快照（netstat 中核心连接分布、线程状态、core 与 sidecar 日志尾部、心跳读数）；③ `incident.json`（判定类别、双信号读数、各阶梯成败、时间线）。事件包按 `core.health.incident_keep`（默认 20，范围 1–100）轮转删最旧。dump 含进程内存（可能有密钥），SHALL 只在事件包目录留存并在用户文档写明敏感性，MUST NOT 外传。

本要求的 `<数据根>` SHALL 取当前环境的有效目录；日常模式沿用 `~/.aliasagent`。

#### Scenario: 事件包完整可归因

- **WHEN** 一次假死被判定
- **THEN** 事件包目录含 incident.json（类别=假死、双信号读数、阶梯各级成败）、故障进程 dump、壳侧快照；仅凭事件包能说出「业务循环卡在哪一类调用」

#### Scenario: 事件包轮转

- **WHEN** 事件包数量超过 `incident_keep`
- **THEN** 最旧的被删除，数量回落到上限内

### Requirement: 调试故障注入钩子

`core.debug_hooks=true`（默认 false）时，核心 SHALL 注册 `debug.stall {seconds}` RPC：业务循环 同步阻塞指定秒数（模拟事件循环停摆）。默认关闭时调用 SHALL 返回可归因错误（说明需 `core.debug_hooks=true`）。该方法名 SHALL 进 Rust 方法目录与 RPC 实现（门控在实现内，保持注册一致性守卫通过），并 SHALL 在用户文档「调试」小节说明用途与风险（生产勿开）。

#### Scenario: 钩子开启时可注入阻塞

- **WHEN** `core.debug_hooks=true` 且调用 `debug.stall {seconds: 300}`
- **THEN** 业务循环 阻塞指定时长，心跳停更、ping 不应答——复现假死现场

#### Scenario: 默认关闭时调用可归因失败

- **WHEN** `core.debug_hooks` 未开启时调用 `debug.stall`
- **THEN** 返回可归因错误（点名需开启的键），核心行为不受影响

### Requirement: 故障注入验证矩阵（鲁棒性的可执行证明）

每一类已枚举失效 SHALL 有一个自动化诱导测试，断言三件事：**有界时间内被发现、证据正确归因、恢复动作发生**。矩阵至少覆盖：A 杀核心进程（既有崩溃路径归因）；B1 `debug.stall` 假死（双信号判定 + 事件包含 dump + 自动重启）；B2 stdout 洪峰 + 人为慢消费（丢弃计数 >0 可见且核心心跳常新、不误判假死）；D 假网关停滞（停滞 WARN 归因正确且 ping 仍通）；F WebView2 `ProcessFailed`（handler 触发日志与重载逻辑）。矩阵中任何一类「只能靠人工观察」都 SHALL 在任务与文档中如实标注（如 F 的 renderer 真杀属人工核）。该矩阵是「绝大多数崩溃情况都能立刻定位异常」的验收载体：任一诱导测试失败 = 本能力不达标。

#### Scenario: 矩阵逐类通过

- **WHEN** 运行故障注入测试套件
- **THEN** A/B1/B2/D/F 每类诱导都产出「发现时间有界 + 归因正确 + 恢复发生」的通过证据；任何一类失败或缺席即整体失败

#### Scenario: 归因正确性可核

- **WHEN** 检查 B1 诱导的事件包
- **THEN** incident.json 的类别是假死、原生 dump 可读且 PID 与故障进程一致，不允许「抓了什么算什么」

### Requirement: 健康监控配置键

以下键 SHALL 进配置解析路径并登记 `Docs/user-guide/configuration.md`（默认值/范围/出处）：`core.health.ping_interval_ms`（5000）、`core.health.ping_timeout_ms`（3000）、`core.health.ping_failures`（3，1–10）、`core.health.heartbeat_interval_ms`（5000，1000–60000）、`core.health.model_stall_ms`（60000，5000–600000）、`core.health.incident_keep`（20，1–100）、`core.health.auto_restart`（true）、`core.health.auto_restart_cooldown_ms`（600000，60000–3600000）、`core.debug_hooks`（false）。缺失/非法值回落缺省并留一次日志；MUST NOT 写死无出处魔数。

#### Scenario: 配置键双向一致

- **WHEN** 跑文档守卫测试
- **THEN** 上述每个键都在 configuration.md 键表与代码解析路径双向存在；非法值回落缺省且留日志

## REMOVED Requirements

### Requirement: VM service 带外诊断通道
**Reason**: 原生业务进程没有 Dart VM。
**Migration**: 既有 vm_service 键不再开启端口，按进程归属采集原生转储、心跳和壳侧证据。
