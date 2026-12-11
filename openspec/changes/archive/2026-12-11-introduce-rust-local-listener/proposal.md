## Why

Windows 上 Dart 接收新连接曾停止工作，既有连接仍能传输。阶段 1 首先需要一个能替换本机 WebSocket 监听并运行完整业务基线的候选，让开发者独立验证接入和进程生命周期。

## What Changes

- 增加可独立构建的 Rust 核心入口，首个切片在隔离 profile 接受本机 WebSocket 客户端，通过子进程管道调用原 Dart 业务。
- 在现有 Dart 入口增加业务进程模式，复用原有 RPC、通知、数据锁、工具、压缩和群调度。
- 验证隔离实例上的并发连接、慢请求、重连和关停，再运行全部阶段 0 场景。后续切片负责 HTTP 资源和手机入口、壳与发布及长时验收。

## Capabilities

### New Capabilities

- `rust-core-transport`：本机 Rust 核心监听与 Dart 业务进程间的通信。

### Modified Capabilities

无。

## Impact

新增 Rust 构建入口、测试与开发说明，调整 Dart 核心内部连接适配。发布清单和日常应用仍使用上一个已验收的启动路径。
