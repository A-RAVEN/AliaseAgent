## 1. Rust 静态 HTTP 与路由

- [x] 1.1 用 `--web-root` 实现实际文件的 GET/HEAD、媒体类型、缓存约定、SPA 回退和对应错误状态，保留生成图、MCP、WS 与移动控制路径的处理优先级。
- [x] 1.2 验证路径段解码、根目录包含关系及 Windows 链接和联接约束。加入有内容的根外哨兵及无内容泄露断言。

## 2. 资源管道与业务处理

- [x] 2.1 在 Rust 与 Dart 匿名管道实现独立资源帧、逐块编码与信用、并发和字节限制、取消和超时。消息与待写资源控制优先于后续大块，测试它们不会造成 WS 饥饿。
- [x] 2.2 提取公共 Dart 生成图访问处理，复用原授权和仓库。对照拒绝状态、相同安全头、字节完整性和最大合法图片。
- [x] 2.3 提取共用 Dart MCP 请求与授权，Rust 使用实际令牌校验执行工具并处理 SSE 连接、15 秒心跳和客户端中止。断开不重放工具调用。端到端验证真实外部 App Server 夹具从候选注入的 URL 初始化、列工具、调用只读工具、按既有权限交卷，并从真实签发的短期 URL 验证 GET SSE。保留数据面观测，证据不得打印令牌。
- [x] 2.4 添加 `test/integration/core_resource_pipe_test.dart`。覆盖大小和信用边界、资源 ID 与 WS ID 隔离、帧顺序、满载时控制响应、断连及迟到帧。运行 `external_mcp_server_test.dart`、`external_mcp_injection_test.dart`、`image_generation_execution_test.dart`、`web_core_rpc_test.dart` 保留原 HTTP/WS 路径证据。
- [x] 2.5 按产品现有 32 MiB 原始单图与 48 MiB 请求体预算核对 WS 附件上传、读回和管道容量，给合法 Base64 及 JSON 信封留足空间。通过真实 RPC 验证最大单图与超限拒绝并检查其他连接仍可使用。

## 3. 双路径验收

- [x] 3.1 添加 `web/e2e/local_core_resource_compatibility.mjs`。用同一输入在真实 Dart 与 Rust 测试核心对照 HTTP 状态、内容、媒体、安全头及可恢复错误。涵盖静态 GET/HEAD、MCP HEAD 405、生成图 HEAD 403、缺失/越界静态、图作用域、已授权及失效 MCP 令牌、POST 通知与工具、SSE 心跳及中止重连。记录实际候选和 Dart 身份，报告和日志须脱敏。
- [x] 3.2 在 Windows 运行双路径资源套件、阶段 0 兼容套件及 listener 生命周期套件。验证慢资源和长 SSE 不阻挡新 WS/HTTP 或 WS ping 与有序关停，且合法长工具不会被慢消费超时取消，且仅 Rust 持有候选监听端口。
- [x] 3.3 对适用的静态界面与图片交互按 `Docs/TESTING.md` 使用真实鼠标完成桌面和手机窄屏测试，归集对应截图和实际观察。记录远程配对及生产壳接入由后续切片验收。
- [x] 3.4 更新本地测试指南复跑命令、验证规格与证据，并在交付条件满足后归档。
