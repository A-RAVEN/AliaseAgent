## Context

当前候选用 Rust 拥有本机环回监听器，Dart 从私有管道执行 WebSocket JSON-RPC。Dart 独立启动还会提供本机静态文件、生成图和 `/mcp/<token>`。移动网关的 HTTP 与 WS 另有成对认证和行为，本切片保留原路径，候选端点不接入移动网关。

## Goals / Non-Goals

本切片将三种本机 HTTP 资源接到已存在的 Rust 监听端口，保留 Dart 的业务判定，并用现有 Dart 路径作对照。当前实现仅在隔离 test profile 使用。生产壳、发布路径与配对移动接入在之后切换。

## Decisions

### Rust 拥有静态文件和 HTTP 生命周期

- `--web-root` 解析为配置根目录。GET 与 HEAD 支持 `/`、具体文件及无扩展名客户端路由的 `index.html` 回退。错误状态沿用 Dart 的 405、503、404 和根外拒绝。HEAD 状态及媒体类型与 GET 对齐，无正文。成功响应保留 `Cache-Control: no-store` 和已知文件类型，包括 JS/MJS、CSS、JSON/映射、SVG、PNG、JPEG、WebP、WOFF2。文件读取按块流式，缺失 JS 等带扩展资源不会收到 HTML。
- URL 按路径段解码一次，拒绝解码后能改变路径结构的分隔符、空字符以及 Windows 盘符、设备命名空间和 ADS。读文件与 SPA 回退均校验根目录包含关系和重解析点。禁止通过链接或目录联接读取根外文件；验收包含普通资源、拒绝与编码边界。HTTP 的 `/ws`、`/generated-image`、精确的 `/mcp/<token>` 优先于 SPA。`/mcp/` 前缀下格式不符的路径以泛化 404 回复，防止令牌被静态错误正文或日志反射。`/mobile-control/` 显式保留并拒绝请求。
- Rust 仅向 Dart 转发生成图和 MCP 的已识别 HTTP 请求。两种 Dart HTTP 适配层提取路由所需元数据，调用同一业务处理。Rust 对两个动态端点按实际 HTTP 方法分派，禁止 axum GET 的隐式 HEAD 回退改变 403/405 或打开 SSE。生成图沿用 Host 与 Fetch Metadata、会话与成员归属、群公开消息证明和生成图仓库。图片仅 GET；本地 Host 必须是 localhost 或合法环回地址且遵守现有 `Sec-Fetch-Site` 规则。拒绝为 403，缺失、越权或查询非法统一为 404。成功保留准确类型、长度和现有三项响应安全头。源图上限 `kMaxImageBytes` 为 32 MiB，IPC 分块对齐全部 32 MiB 原始字节，不把 32 MiB 误用为编码后上限。
- MCP 复用 `ExternalMcpServer` 的令牌注册、工具清单、成员与当前轮权限及实际工具处理。POST 沿用 JSON-RPC 的 id、结果和错误形状、HTTP 状态、通知 202 空响应和已有媒体类型。令牌先后计算的兼容语义以 Dart 为准，现有无 id 通知不会执行工具。GET 由 Dart 判断令牌，一次授权成功后 Rust 开 SSE，立即发送响应头，每 15 秒输出并刷出 `: ping\n\n`；失效令牌 GET 401。Rust 用 HTTP body 生命周期停止心跳。保留当前已打开流在令牌失效后不接收业务事件的语义，新建流必须重新授权。授权完成就归还 Dart worker 请求槽；Rust 独立限制 SSE 连接并为新 WS/短 HTTP 保留监听容量。其他 MCP 方法返回 405。处理与发送途中断连均取消数据传输；已由 Dart 受理的工具不自动回滚或重试，按原有业务取消语义收尾。

### 匿名管道上的资源帧

继承同一父子 stdin/stdout 管道。现有 WS 帧标识仍叫 `id`。以下私有帧使用 Rust 生成、在单个进程生命周期不复用的正整数 `rid`，独立分发表。外部 HTTP/WS 的请求体、JSON-RPC id 和客户端自定义 header 都不能被解释为私有帧。

| 方向 | kind | 字段与约束 |
|---|---|---|
| Rust → Dart | `resource.open` | `rid`、`route` 枚举 `generatedImage/mcp`、`method`，以及仅含所选路由参数的对象 `metadata`。图为 `host`、可空 `fetchSite`、原始 `query`；MCP 为解码一次的 `token`。 |
| Rust → Dart | `resource.requestChunk` | `rid`、`data` 为标准 Base64，只允许 MCP POST。 |
| Rust → Dart | `resource.requestEnd` | `rid`，非取消请求有且只有一个结束帧。 |
| Rust → Dart | `resource.cancel` | `rid`，断连、读取或写出超时等终止请求，重复或晚到取消可忽略。 |
| Dart → Rust | `resource.head` | `rid`、HTTP `status`、受限 `headers`、`mode` 枚举 `body/sse`。只发一次且必须早于响应块，`sse` 仅允许授权的 MCP GET 200。 |
| Dart → Rust | `resource.responseChunk` | `rid`、`data` 为标准 Base64，只允许 `body`。 |
| Dart → Rust | `resource.end` | `rid`，完成响应或交还 SSE 连接控制。 |
| Dart → Rust | `resource.error` | `rid`、固定类别 `badRequest/tooLarge/unavailable`；在未提交头时映射 HTTP 错误，已提交后终止响应。禁止包含令牌、路径或请求正文。 |
| 双向 | `resource.credit` | `rid`、`chunks`。上行由 Dart 向 Rust 授予，下载由 Rust 向 Dart 授予，可用信用每个方向最多 2。 |

每块原始数据上限 64 KiB，接收端验证 Base64 和解码长度。资源元数据帧限制为 16 KiB，头字段只携带内容类型、长度及已定义的缓存和安全响应头。连接管理、CORS、转发头与黏连连接行为由 Rust 管理。MCP POST 以 32 MiB 原始请求为上限，响应上限 64 MiB 以容纳单张 32 MiB MCP 图片的 Base64 和 JSON 包装。超限请求在业务执行前返回 413，不能假装成功或无界积攒。SSE 连接限额独立于正在读取/处理的资源请求。限额、信用和调度常量按同一架构表定义并通过测试覆盖，资源活动数初始上限 16，SSE 上限 32。每路最多两块待接收，资源控制帧留空间，双向写调度在帧之间优先处理取消、关停等控制帧和 WS，并给资源保留有界的公平份额。慢消费超时只计已就绪响应的写出或信用停滞，不能拿这个超时切断仍在 Dart 执行的合法长工具。存在 Content-Length 时，验证响应块的总原始字节数精确匹配，拒绝过长并在截断时结束连接，不能宣告正常完成。Rust 和 Dart 不在共享读写循环等待某一个 HTTP 客户端；资源超限/断连只影响有关请求。协议损坏与 worker 失联沿现有进程监督处理。取消释放信用和资源槽，关闭后的迟到帧不可重新注册请求。WS 停机和 ping 在满载、慢 HTTP 或活跃 SSE 期间都需可用。

## Risks / Trade-offs

附件 RPC 沿用产品现有的 32 MiB 单图限额和 48 MiB 请求预算。WebSocket 收发及私有管道还须容纳 Base64 与信封。HTTP 图片及 MCP 的限制独立计算。

- 单条匿名管道不能抢占已开始写出的帧。每个资源块限制到 64 KiB，并在帧之间优先走控制和 WS。验收用慢和断开的 HTTP 客户端检查，尺寸边界覆盖完整的大图，避免只用小夹具。
- 现 Dart 静态路径部分行为由平台规范化决定。Rust 对实际根外文件采用显式拒绝，比较正常路径及外部可见行为并记录这一安全收敛。
- 本地 MCP 令牌随 URL 传播，诊断只记路由类别、状态和请求号，测试检查日志、错误和报告从未携带完整令牌。
- 从固定启动器加载真实 Web 构建产物及原始隔离数据库。双端截图只用于适用的 GUI 行为，一般 HTTP、SSE 和进程边界用协议及系统测量。

## Verification

`test/integration/core_resource_pipe_test.dart` 验证 Dart 资源管道状态机、信用、取消与同源业务。`test/integration/external_mcp_server_test.dart`、`test/integration/external_mcp_injection_test.dart`、`test/integration/image_generation_execution_test.dart`、`test/integration/web_core_rpc_test.dart` 继续检查原传输和业务。新 `web/e2e/local_core_resource_compatibility.mjs` 在同一脚本内分别选 Dart 与真实 Rust 候选检查静态、图片、MCP 和隔离。候选仍执行阶段 0 与 listener 生命周期套件。GUI 适用时遵循 `Docs/TESTING.md` 真实鼠标验收，在可见桌面及手机窄屏交互检查本机网页和图片。这里的手机窄屏是本机 Web 界面尺寸验证，真正的远程配对控制在下一切片验收。不得以 RPC、脚本点击或假图取代适用的人工交互证据。
