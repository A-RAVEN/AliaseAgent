// `tools/call` 结果与协议错误 → 本产品工具结果（change `add-mcp-client` 任务 4.2 / design D9）。
//
// 纯函数层，全部可在 `test/unit` 直接测。口径：
//   - `text` 原文；`image` / `audio` / 资源链接 / 嵌入资源 / 未知块 → **可见占位**
//     （含类型与字节数，绝不静默丢）；
//   - `isError: true` ⇒ 工具失败（错误文本就是映射后的内容，交给模型自我纠正）；
//   - 协议错误带 code/message；超时带实际毫秒数；MRTR（`input_required`）显式失败。
//
// 不在这里抛异常：`Agent` 会把异常包成无原因错误，所以一律返回
// `{ok, content}` / `{ok:false, error}` 同形结果。
import 'dart:convert';

/// 一条内容块 → 给模型的文本（永远非空：未知块也有占位行）。
String mapMcpContentBlock(Object? block) {
  if (block is! Map) {
    return '[unsupported content block: not an object '
        '(${block.runtimeType}) ignored]';
  }
  final type = '${block['type']}';
  switch (type) {
    case 'text':
      final text = block['text'];
      return text is String ? text : '';
    case 'image':
      final mime = _mimeOf(block);
      final bytes = _base64Bytes(block['data']);
      return '[image omitted: $mime, $bytes base64 bytes — this build does not '
          'forward MCP images to the model]';
    case 'audio':
      final mime = _mimeOf(block);
      final bytes = _base64Bytes(block['data']);
      return '[audio omitted: $mime, $bytes base64 bytes]';
    case 'resource_link':
      final uri = '${block['uri'] ?? ''}';
      final name = block['name'];
      final label = (name is String && name.isNotEmpty) ? name : uri;
      final mime = block['mimeType'];
      final mimeSuffix =
          (mime is String && mime.isNotEmpty) ? ' ($mime)' : '';
      return '[resource link: $label $uri$mimeSuffix]';
    case 'resource':
      final resource = block['resource'];
      if (resource is! Map) {
        return '[embedded resource: malformed (resource is not an object)]';
      }
      final uri = '${resource['uri'] ?? ''}';
      final mime = _mimeOf(resource);
      final text = resource['text'];
      if (text is String) {
        return '[embedded resource $uri]\n$text';
      }
      final blob = resource['blob'];
      if (blob != null) {
        return '[embedded resource omitted: $mime, ${_base64Bytes(blob)} '
            'base64 bytes]';
      }
      return '[embedded resource $uri]';
    default:
      return '[unsupported content type "$type" ignored]';
  }
}

/// `content` 数组 → 一段文本（多块用空行拼接）。
String mapMcpContentBlocks(List<Object?> blocks) {
  final parts = <String>[];
  for (final block in blocks) {
    final text = mapMcpContentBlock(block);
    if (text.isNotEmpty) parts.add(text);
  }
  return parts.join('\n\n');
}

/// `tools/call` 的 result → 本产品的工具结果（`{ok, content}` / `{ok:false, error}`）。
Map<String, dynamic> mapMcpCallResult({
  required String server,
  required String raw,
  required Map<String, dynamic> result,
}) {
  final resultType = result['resultType'];
  if (resultType == 'input_required') {
    return <String, dynamic>{
      'ok': false,
      'error': mcpUnsupportedInputRequiredMessage(server: server, raw: raw),
    };
  }
  if (resultType != null && resultType != 'complete') {
    return <String, dynamic>{
      'ok': false,
      'error': 'MCP $server: tool "$raw" returned unsupported resultType '
          '"$resultType" (this build only understands "complete")',
    };
  }

  final content = result['content'];
  var text = content is List ? mapMcpContentBlocks(content) : '';
  // 规范要求服务端把结构化结果同时写进 text 块；`content` 为空时才拿它兜底。
  if (text.isEmpty) {
    final structured = result['structuredContent'];
    if (structured != null) text = jsonEncode(structured);
  }

  if (result['isError'] == true) {
    return <String, dynamic>{
      'ok': false,
      'error': text.isEmpty
          ? 'MCP $server: tool "$raw" failed (isError=true) with no content'
          : text,
    };
  }
  return <String, dynamic>{'ok': true, 'content': text};
}

/// JSON-RPC 协议错误 → 可归因文本（含服务器名、code 与 message）。
String mapMcpProtocolError({
  required String server,
  required int code,
  required String message,
}) =>
    'MCP $server: $code $message';

/// 超时 → 可归因文本（毫秒数来自 `tool_call_timeout_ms`，不是写死的常量）。
String mcpCallTimeoutMessage({
  required String server,
  required String raw,
  required int timeoutMs,
}) =>
    'MCP $server: tools/call "$raw" timed out after $timeoutMs ms';

/// MRTR 显式不支持：不假装成功、不自动重试、不产出 inputResponses。
String mcpUnsupportedInputRequiredMessage({
  required String server,
  required String raw,
}) =>
    'MCP $server: tool "$raw" requires client input (MRTR), unsupported';

/// 工具不可用（未连上 / 已移除 / 不认识的名字）→ 可归因文本。
String mcpToolUnavailableMessage({
  required String server,
  required String publicName,
  required String reason,
}) =>
    'MCP $server: tool "$publicName" is not available: $reason';

String _mimeOf(Map<dynamic, dynamic> block) {
  final mime = block['mimeType'];
  return (mime is String && mime.isNotEmpty) ? mime : 'unknown type';
}

/// base64 载荷的字节数（按 base64 字符数计，结果里明确写 "base64 bytes"）。
int _base64Bytes(Object? data) => data is String ? data.length : 0;
