## Context

阶段 0 的统一入口可以指定可执行文件。用它直接测试 Rust 的可执行文件，可以覆盖原有业务、事件、掉线重连与数据库重启。

## Goals / Non-Goals

本切片交付可执行的本机 WS 候选，公开根地址返回面向开发验收的状态，所有其他 HTTP 路由稍后迁入。当前既有 Dart 独立启动方式可供回退。

## Decisions

1. Rust 仅绑定 IPv4 环回，使用标准 HTTP/WebSocket 库。内部双向匿名进程管道走逐行 JSON，每行有消息种类、连接 ID 和载荷。绑定端口 0 后用 OS 返回的端口启动业务，核验 worker 就绪后才发布 URL。临时版本要求显式传入 worker 可执行文件、参数与测试 profile，子进程不绑定本机服务端口。
2. Rust 启动参数为 `--worker <exe>`、可重复的 `--worker-arg=<value>`，其他参数保序转交业务进程，`--port <n>` 也是 Rust 监听参数。由 Rust 覆盖子进程内部环境 `ALIASAGENT_PIPE_WORKER=1`、`ALIASAGENT_PIPE_PORT=<实际端口>`。保留原 test 数据根和 launchId。
3. Worker 标准输出仅承载协议。日志写标准错误。Worker 到 Rust 的帧为 `{"kind":"ready"}`、`{"kind":"text","id":1,"text":"…"}`、`{"kind":"close","id":1,"code":1000,"reason":"…"}`；Rust 到 worker 为 `{"kind":"open","id":1,"compact":false}`、`text`、`{"kind":"binary","id":1}`、`{"kind":"close","id":1}`。业务层按同一连接 ID 投递结果，保留请求间并发与事件广播。业务关停先传回响应，排空连接后再退出。
4. 失败关闭该通道并清理拥有的子进程。连接数量、帧大小与缓冲应有边界。普通本机请求沿用原 dispatcher。worker 模式仅允许 test profile；不恢复移动网关和真实隧道。下一切片扩展隔离与鉴权后再开放。

## 验收

独立审查核对了当前启动器、日志、移动恢复与停机路径，作如下修订。

- 在分配或激活运行目录前拒绝非 test worker。入口不恢复隧道，worker 中能启动移动入口的操作应返回清楚的错误。编译后的 kernel 由 Dart VM 直接运行。所有诊断（包括 sidecar 路径）写 stderr，Rust 持续排空或继承 stderr。首个非协议行应导致启动失败。
- 单条业务文本上限 32 MiB，管道 JSON 行（含转义）上限 256 MiB，收集分隔符前检查边界。单连接待发送队列按消息和字节限额，慢连接可被单独关闭；控制帧不挤占累积无界内存。Worker 的无效帧或 EOF 关闭入口。超时应有诊断。
- 处理 shutdown 时，只有实际调用它的请求或批次能触发响应后的关停。Rust 先将该响应排在关闭帧之前，再让正常连接完成发送；客户失联或进程失联亦应在有限时间内收尾。父进程强退后，worker 从管道 EOF 得知并释放数据锁；子进程强退后，Rust 释放端口。
- 首个切片的根 HTTP 状态应与 worker 就绪关联；`/ws` 以外不提供业务资源。后续生产集成须专门匹配监听 PID、业务进程 PID 与桌面壳的归属约定。

用真实 Windows 可执行文件运行阶段 0 套件；另测端口占用、错误 worker、多个客户端并发、慢连接关闭与 worker 意外退出。通过系统监听表核对 Rust 为端口所有者，独立 business worker 没有本机业务监听端口。
