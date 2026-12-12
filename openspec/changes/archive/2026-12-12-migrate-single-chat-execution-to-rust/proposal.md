## Why

阶段 1 的 Rust 宿主已经承载 Windows 连接和资源，但单聊编排仍由 Dart 执行。真实大编辑期间 Rust 可建立新连接，业务响应仍要等 Dart 完成同步工具调用。

## What Changes

- 让 Rust 执行普通网关单聊的模型流、工具往返、取消与终态交接，保留原有公开 RPC、事件顺序和归因。
- 让 Rust 管理 Codex App Server 单聊的进程、轮次、取消与持久 thread 续接，复用现有官方协议和选定工具授权。
- 保留 Dart 为既有会话、消息、工具结果、图片索引、发送回执及外部 thread 元数据的唯一写入方。恢复、查询和旧数据继续使用同一存储。
- 复用 C++ 文件能力和上下文，移出阻塞公共业务的同步调用。验证相同工作区的写入仲裁、文件版本冲突及 6,000 处替换时的其他会话响应。
- 保留当前群聊路径。按照现有工具、附件、取消、重连和持久化基线验收单聊，不将单元、夹具或既有 Dart 覆盖混记为新 Rust 执行证据。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `rust-core-transport`：在现有私有进程管道上移交单聊执行、取消及回执，对流量、版本和重连设立可验证边界。
- `agent-runtime`：明确普通网关和 Codex 的完整单聊行为、同根持久化及大编辑期间的隔离性。

## Impact

涉及 `rust/core-host`、Dart 核心和 Agent 运行时、C++ 侧车适配、Codex App Server 连接管理以及现有 CLI 与真实核心测试。Windows 发布继续带 Dart 和现有侧车。群聊调度和压缩所有权分别在后续阶段迁移。
