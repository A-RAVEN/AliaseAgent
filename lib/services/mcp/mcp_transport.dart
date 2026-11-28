// MCP 传输抽象（change `add-mcp-client` 任务 5.2 / design D3、D7）。
//
// 传输只管"分帧与收发"，不理解时代、不注入 `_meta`、不配对请求 id —— 那些在
// `McpConnection`。两种实现：
//   - `stdio_transport.dart`：起子进程，换行分隔 JSON-RPC（规范 §3.1）；
//   - `http_transport.dart`：Streamable HTTP，单端点 POST，JSON 或 SSE 响应（§3.2）。
//
// 传输层自己的失败（HTTP 非 2xx / 进程退出 / 网络异常）不能"抛到流里"，所以用一条
// 合成消息表达：[kMcpTransportEvent] 为键，带可选的请求 id、HTTP 状态码与响应体。
import 'dart:async';

/// 合成事件标记：这条消息不是服务端的 JSON-RPC，而是传输层的失败/关闭说明。
const String kMcpTransportEvent = '__mcp_transport';

/// 合成事件里对应的请求 id（HTTP 一请求一 POST，能精确归因到在途请求）。
const String kMcpTransportRequestId = '__requestId';

/// 合成事件里的 HTTP 状态码（时代判定的 4xx 回退判据要用）。
const String kMcpTransportHttpStatus = '__httpStatus';

/// 合成事件里的 HTTP 响应体（判断"是不是可识别的 modern 错误"）。
const String kMcpTransportBody = '__httpBody';

/// 合成事件里的人类可读原因。
const String kMcpTransportError = '__error';

/// 一条 JSON-RPC 消息的传输。
abstract class McpTransport {
  /// 启动传输（起子进程 / 建 HttpClient）。失败抛可归因异常。
  Future<void> start();

  /// 发一条 JSON-RPC 消息（请求或通知）。写失败即视为连接断开。
  void send(Map<String, dynamic> message);

  /// 收到的消息流；传输关闭时流结束（`onDone`）。
  Stream<Map<String, dynamic>> get messages;

  /// 关闭并回收资源（stdio 杀进程树 / HTTP 关客户端）。幂等。
  Future<void> close();

  /// 协商结果回填（HTTP 需要据此加 `MCP-Protocol-Version` / `Mcp-Method` /
  /// `Mcp-Name` 头；legacy 另记 `Mcp-Session-Id`）。stdio 不需要，默认空实现。
  void applyNegotiation({
    required bool modern,
    required String? protocolVersion,
    String? sessionId,
  }) {}
}
