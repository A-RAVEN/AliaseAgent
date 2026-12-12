## MODIFIED Requirements

### Requirement: 隔离核心使用 Rust 接受本机 WebSocket
Windows Rust 传输 SHALL 接受 IPv4 环回的本机 WebSocket，经私有进程管道转交 Dart 业务核心，并对并发客户端维持现有请求、回应和广播语义。独立源码 Rust 宿主 SHALL 继续限制在隔离 test profile。经发布壳启动时 SHALL 支持 daily、dev 和 test，使用同一运行身份和固定本机端口。

#### Scenario: 两个客户端使用同一请求 ID
- **WHEN** 两个客户端分别在自己的 WebSocket 上使用相同请求 ID
- **THEN** 每个客户端收到自己请求的回应，其他客户端和新的连接继续使用服务

#### Scenario: 业务就绪与失联
- **WHEN** 业务进程启动失败、尚未就绪或在运行中退出
- **THEN** 未就绪的宿主不能报告成功启动，已连接的客户端在业务进程消失后能观察到关闭，宿主进程释放监听端口

#### Scenario: 对照历史业务
- **WHEN** 在同一个测试数据根上通过候选执行聊天、重连和核心重启
- **THEN** 当前核心兼容基线的全部断言通过，业务进程通过管道处理请求

#### Scenario: 发布壳使用显式运行身份
- **WHEN** 发布壳使用 daily、dev 或 test 启动同包 Rust 宿主和业务 worker
- **THEN** 宿主和 worker 校验一致的启动参数与继承身份，合法运行使用原数据根和监听端口；不一致时拒绝启动

### Requirement: Rust 候选保留生成图和工具桥授权

Rust 传输 SHALL 对本机生成图与外部 MCP 请求经私有资源通道复用 Dart 业务。本需求的本机资源权限适用于隔离与发布链，配对移动入口遵守独立的移动权限要求。

#### Scenario: 读取生成图

- **WHEN** 本机客户端读取获准的生成图或其他成员无权读取的图片
- **THEN** 获准图片以原字节、准确媒体类型和长度返回，最大支持 32 MiB；越权、无效标识与缺失对外统一失败，非同源和非 GET 请求被拒绝

#### Scenario: 外部 MCP 调用和事件流

- **WHEN** 外部客户端用短期令牌发起 MCP POST，或开启、关闭和重连 GET SSE
- **THEN** POST 保留原协议状态、工具清单与实际工具执行，未知或失效令牌不能执行工具；获准 SSE 立即返回头并发送现有周期心跳，断连停止心跳，重连重新校验令牌

#### Scenario: 网络请求尝试调用私有帧

- **WHEN** 外部客户端经 HTTP 或 WebSocket 提交形似私有资源帧的输入
- **THEN** 请求不能注册资源、注入可信元数据、越权读取图片或执行令牌之外的工具

## ADDED Requirements

### Requirement: Rust 发布链保留现有工作区及配对传输
Rust 宿主 SHALL 在发布壳指定的本机端口启动唯一 Dart worker，通过私有进程管道保留既有 RPC、Web、资源、MCP 和授权移动入口。业务读写 SHALL 在取得原有数据根锁的 Dart worker 内进行。日志 MUST NOT 进入 worker 协议 stdout 或泄露帧内容及凭据。

#### Scenario: 启用或关闭 VM service
- **WHEN** 已安装配置分别设置 health.vm_service 为 true 或 false 后启动 Rust 发布链
- **THEN** 两种配置的 stdout 第一帧均为合法 ready 且随后 core.ping 验证同一运行身份。开启时带认证的环回 VM service 可用于原有诊断，关闭时不开放该服务

#### Scenario: 长驻连接与重连期间继续交付
- **WHEN** 发布壳长时运行，移动连接跨越现有 HTTP 空闲窗口，配对客户端在受控群任务运行时断开并重新续期连接
- **THEN** HTTP 空闲连接按现有窗口释放，持续连接的心跳及新连接可用，CLI 与恢复后的移动端能按原发送 ID 查得同一份任务交付
