## Why

Rust 候选已能承载本机 WebSocket 业务，但浏览器首屏、生成图和外部成员的工具桥仍依赖 Dart HTTP 监听器。迁移需要让这些请求通过同一个隔离候选入口，并与已发布的请求行为逐项对照。

## What Changes

- Rust 在既有 IPv4 环回监听器提供本机 Web 静态文件、SPA 回退、生成图读取和外部 MCP 的 POST、GET SSE。
- Rust 处理 HTTP 生命周期、文件服务和 SSE 心跳。Dart 继续决定生成图归属、MCP 令牌身份和工具执行业务。
- 在已验证的匿名父子进程管道中增加有界资源帧。资源请求标识和授权来自私有传输，WebSocket 继续使用原 JSON-RPC。
- 对 Dart 与 Rust 的隔离实例运行相同场景，并记录 HTTP 行为和 Windows 进程证据。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `rust-core-transport`：候选提供本机 Web、生成图和外部 MCP HTTP 资源并保留已有行为和授权。

## Impact

涉及 Rust 监听器、Dart HTTP 与管道适配、隔离测试和测试指南。本切片仅供 test profile 验收。配对移动控制、真实隧道、桌面壳发现与生产发布接入沿后续切片交付。
