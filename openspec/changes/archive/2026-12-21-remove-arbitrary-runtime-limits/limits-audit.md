# 2026-12-21 并行上限审计

基线 7d4b394。deadline_audit 核对群调度与媒体，limits_tools_second 核对模型、工具和 MCP，limits_clients_second 核对传输、客户端和预览。原开发群及其子群另做只读源码复核。以下按影响合并相同问题。数字是当前实现的触发条件，不代表对旧故障的实际归因。

已清理委托四分钟与逐层五秒、群队列 4096 条、阅读摘要 180 秒三类，结果见[执行记录](execution.md)。以下八类为未修正的源码风险。路径相对 rust/core-host/src，Web 路径相对项目根。

| 优先级 | 位置和当前行为 | 风险和建议 |
| --- | --- | --- |
| 高 | native/chat/speech.rs 的 read，native/chat/model/projection.rs 的 result_text、render_row | group_read 取出本页后先推进游标。原生模型接收的工具正文超过 8000 个 UTF-16 单元时只保留首尾，中段可能无法从这个工具再读。跨群和部分 MCP 返回也需核对。建议按上下文容纳量投递，超长时按授权续读原始结果，不能重放有副作用的工具。外部模型桥另行判断。 |
| 高 | native/mod.rs 的输出队列和 worker 退出 | 128 条队列瞬时满与通道关闭混用错误路径，可能退出整个工作进程。保留字节保护，改为有序背压或合并可重取通知，隔离慢端。 |
| 高 | bridge.rs 的 CLIENT_QUEUE、CLIENT_TIMEOUT | 客户端队列 16 条或单帧发送超过 3 秒可能断线，持续慢传输也受影响。改用分块和停滞判定，保留慢端隔离。不能据此断定旧隧道断线的原因。 |
| 高 | web/src/App.tsx、web/src/protocol.ts、native/mod.rs、native/store/messages.rs | 桌面历史页可含完整工具结果，响应超过约 48 MiB 时整页失败。保留传输边界，用摘要加详情、自动减页和按字节续读。 |
| 高 | native/tools/picture.rs 的请求及下载客户端 | 180 秒总超时可打断仍在进行的请求。上游可能已计费，不能重发。区分建立连接、等待受理、下载停滞和结果未知。 |
| 高 | native/mcp.rs 的 Deadlines、native/mcp/protocol.rs 及 native/chat/external/app_server.rs | MCP 工具默认 120 秒，超出 600 秒范围的配置在解析层回退。部分发现流程多页共用同一截止。应让明确配置可见且按进度等待，保留取消、断线、重复游标检测，同步 MCP 契约。 |
| 中 | native/chat/model/media.rs、media/private.rs、native/video/decoder.rs | 同轮 16 个私有引用、累计 96 帧和 24 MiB 预算可能重复扣减，同文件不同工具构造多个引用。另有解码排队 5 秒、运行 25 秒。改按真实占用和已交付内容结算，同时保留资源隔离、像素保护及取消。 |
| 中 | native/resources/files/preview.rs、web/src/components/ReferencePreview.tsx | 文件只预览开头 2 MiB，远处引用无法定位。以目标行展示上下文，支持向前和向后翻页。 |

单次等待读取最多 15 秒不结束工作，但大于该值的请求被悄悄收窄，应在工具说明和生效规则中保持一致。分页、用户设置的轮数、连接失联、权限变化和真实内存保护有各自依据，不能通过一次性删掉所有数字来解决。
