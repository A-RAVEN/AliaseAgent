## MODIFIED Requirements

### Requirement: 无头核心进程独立启动并回显访问地址

系统 SHALL 提供一个不依赖 Flutter 渲染的无头 Dart 核心入口，复用现有业务 services 与 dart:ffi 加载的 C++ sidecar。核心 SHALL 仅绑定回环地址。

监听端口 SHALL 按以下优先级决定：显式 `--port <n>` > 配置项 `core.port` > 环境的具名默认端口（日常出厂 16705、开发使用独立固定默认值，均登记在用户文档）。`--port 0` SHALL 保留「交回 OS 分配」的调试与测试形态。端口值 MUST NOT 以裸数字出现在代码里，SHALL 来自配置项默认值或具名常量。合法范围 SHALL 是 1–65535（TCP 端口域）。`<1024` 的低端口 MUST NOT 被描述成「需要管理员权限」——Windows 上没有 Unix 式特权端口（对抗审查实测非提权绑定 80 与 1023 均成功），它只是容易与系统服务相撞，文档 SHALL 写「不推荐」而不是「需要提权」。配置项 `core.port` 缺席、不是整数或越界时 SHALL 回落默认常量并留一行日志（回落可见，不静默），MUST NOT 因此拒绝启动；`--port` 是显式输入，非法时 SHALL 报错退出（不猜用户意图）。

启动输出 SHALL 回显实际可访问的 `http://127.0.0.1:<port>` 地址。端口被占用导致绑定失败时，核心 SHALL 抛可归因的启动失败（消息含端口号与「改 `core.port` 或用 `--port` 指定另一个端口」），MUST NOT 静默改用其它端口。**配置文件不存在时 SHALL 以空配置启动并 serve 首启向导**（web-management-ui 引入，修改原 notFound 拒启动门），使 web 端能独立完成首启；配置 malformed 仍 SHALL 可归因失败。

#### Scenario: 启动无头核心

- **WHEN** 以无头入口启动核心进程
- **THEN** 进程不依赖 Flutter 引擎即可运行，加载 sidecar 成功，并在输出中回显一个实际可访问的回环 URL（端口与进程实际监听端口一致）

#### Scenario: 固定端口取自配置

- **WHEN** 配置文件里写 `core.port` = 9000，且启动时没有传 `--port`
- **THEN** 核心监听 9000，回显的 URL 端口是 9000（不再是 OS 随机分配的端口）

#### Scenario: 显式参数覆盖配置

- **WHEN** 配置里写 `core.port` = 9000，启动时传 `--port 9100`
- **THEN** 核心监听 9100，配置里的值不生效且配置文件不被改写

#### Scenario: 显式 0 交回 OS 分配

- **WHEN** 启动时传 `--port 0`
- **THEN** 核心回到旧形态：由 OS 分配端口并回显实际端口（测试与调试依赖这条形态）

#### Scenario: 配置项非法时回落默认并留日志

- **WHEN** 配置里 `core.port` 是字符串、0、负数或大于 65535
- **THEN** 核心仍启动并绑定默认端口的同值端口，输出一行说明「取值非法已回落默认」；MUST NOT 静默无声

#### Scenario: 端口被占用可归因

- **WHEN** 目标端口已被另一个进程占用
- **THEN** 核心以可归因的启动失败退出，消息里点名端口并给出「改 `core.port` 或 `--port`」的出路；MUST NOT 换一个端口偷偷启动

#### Scenario: 低端口不被说成需要提权

- **WHEN** 用户文档与错误提示提到 `<1024` 的端口
- **THEN** 措辞是「容易与系统服务相撞、不推荐」，MUST NOT 出现「需要管理员权限」这类与 Windows 事实不符的说法

#### Scenario: 空配置启动供向导

- **WHEN** 配置文件不存在时启动无头核心
- **THEN** 核心以空配置启动并 serve 首启向导（而非拒启动退出），web 可打开完成首启配置

#### Scenario: 坏配置仍可归因失败

- **WHEN** 配置文件存在但 malformed
- **THEN** 核心可归因失败（指明配置损坏），不静默以空配置覆盖

#### Scenario: 发布布局启动核心
- **WHEN** 壳指定当前环境并使用清单中的核心入口从发布目录启动
- **THEN** 核心找到同一版本的 sidecar 和静态页面，使用指定环境的数据根、锁和监听端口

### Requirement: 与 Flutter 界面并行共存
无头核心 SHALL 与现有 Flutter 界面灰度共存，本能力 MUST NOT 删除或修改 Flutter UI 的行为。无头核心启动 SHALL 取单实例守卫（锁文件/命名互斥体），检测到该数据根已有核心运行时 MUST 显式失败退出并提示，MUST NOT 双开导致 sqlite 双写或 dispose_context 删除另一进程在用的 spill 目录。"同一数据根同一时刻只跑一个核心"约定 SHALL 写入用户文档。

#### Scenario: 不启动无头核心即回退
- **WHEN** 用户不启动无头核心进程
- **THEN** 现有 Flutter 应用照常可用，无数据迁移、无行为变化

#### Scenario: 双开被守卫拒绝
- **WHEN** 同一数据根已有核心运行时再启动一个无头核心
- **THEN** 第二个进程显式失败退出并提示"已有核心在运行"，不触碰 DB/spill 目录

#### Scenario: 文档写明单核心约定
- **WHEN** 用户查阅无头核心用户文档
- **THEN** 文档明确"同一数据根同一时刻只跑一个核心"的约定、单实例守卫行为与启动/回退方式
