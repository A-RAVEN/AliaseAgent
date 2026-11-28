// MCP 工具定义翻译（change `add-mcp-client` 任务 3.2 / design D5）。
//
// 纯函数层：服务端 `tools/list` 的一条 Tool → 本产品现有的工具定义形状
// `{name, description, input_schema}`。这里不碰进程 / 网络，全部可在 `test/unit` 直接测。
//
// 三条硬规矩：
//   1. **原始名只用于线上**：`tools/call` 永远发服务端原始名；映射表保存
//      `公开名 → (server, raw)`，绝不从公开名反解；
//   2. `inputSchema` 原样透传（只改键名 `inputSchema` → `input_schema`），不是对象就
//      跳过该工具并点名 —— 不编造 schema；
//   3. 整代或全无：同服务器内重复原始名 / 两个原始名映射到同一公开名 ⇒ 抛
//      [McpToolSetConflict]，由调用方保留上一代（不静默取一）。
import 'dart:convert';

import '../../models/mcp_config.dart';
import '../logging.dart';
import 'mcp_connection.dart';

/// 公开名固定前缀（`mcp` + 双下划线 + 服务器名 + 双下划线）。
const String kMcpToolNamePrefix = 'mcp__';

/// 端点工具名硬限：`^[a-zA-Z0-9_-]{1,128}$`（`Docs/AnthropicAPIDoc.md` 的 tools 字段表）。
const int kMcpMaxPublicToolNameLength = 128;

/// 归一化后的原始名段上限（64）：`mcp__` 5 + server 32 + `__` 2 + raw 64 +
/// `__h` 3 + hash 12 = 118 ≤ 128。
const int kMcpMaxRawSegmentLength = 64;

/// SHA-256 十六进制前缀的长度（12 位 = 48 bit，足够让损失性归一化可分辨）。
const int kMcpPublicNameHashLength = 12;

/// 外部工具的安全告知段（design D5 第 2 条 / spec「外部工具的安全告知」）。
///
/// 这段话是**给模型读的**：外部程序、越出工作区、无沙箱、无审批、不可撤销、描述不可信。
/// 它是本产品「零审批全权限」口径的书面落点，不是缺陷说明。
const String kMcpExternalToolNotice =
    'This tool is provided by an external MCP server program, not by AliasAgent. '
    'It runs outside the workspace boundary with this app\'s permissions; there '
    'is no sandbox and no approval prompt, and its effects cannot be undone. '
    'Its name, description and parameter schema are supplied by that server and '
    'are not verified.';

/// 一个已翻译好的 MCP 工具（公开名 + 原始名 + 交给模型的定义）。
class McpToolSpec {
  const McpToolSpec({
    required this.server,
    required this.rawName,
    required this.publicName,
    required this.definition,
  });

  final String server;

  /// 服务端原始名 —— **唯一**用于 `tools/call` 的名字。
  final String rawName;

  final String publicName;

  /// `{name, description, input_schema}`（与本地工具定义同形）。
  final Map<String, dynamic> definition;
}

/// 单条工具的翻译结果：要么给出 spec，要么给出「为什么跳过」。
class McpToolTranslation {
  const McpToolTranslation({this.spec, this.skipped});

  final McpToolSpec? spec;

  /// 跳过原因（点名工具与服务端）；`null` = 没有跳过。
  final String? skipped;
}

/// 工具集被判冲突（重复原始名 / 归一化撞名）。整代拒绝，调用方保留上一代。
class McpToolSetConflict implements Exception {
  const McpToolSetConflict(this.server, this.reason);

  final String server;
  final String reason;

  @override
  String toString() => reason;
}

/// 一个服务器的当前工具代。
class McpToolSet {
  McpToolSet._({
    required this.server,
    required this.tools,
    required this.skipped,
    required this.byPublicName,
  });

  final String server;

  /// 按 `(server, raw)` 排序（同一集合的请求前缀稳定，避免 prompt cache 抖动）。
  final List<McpToolSpec> tools;

  /// 被跳过的工具及原因（可观察：日志里也会逐条写）。
  final List<String> skipped;

  /// 公开名 → spec（只读投影）。
  final Map<String, McpToolSpec> byPublicName;

  /// 翻译整代工具。冲突时抛 [McpToolSetConflict]；单条 schema 非法则跳过并记日志。
  static McpToolSet fromTools({
    required String server,
    required List<Object?> tools,
    required McpTransportKind transport,
  }) {
    final specs = <McpToolSpec>[];
    final skipped = <String>[];
    final byPublicName = <String, McpToolSpec>{};

    for (final tool in tools) {
      final translation =
          translateMcpTool(server: server, tool: tool, transport: transport);
      if (translation.spec == null) {
        final reason = translation.skipped!;
        skipped.add(reason);
        debugPrint('[MCP] $reason');
        continue;
      }
      final spec = translation.spec!;
      final existingRaw = byPublicName[spec.publicName];
      if (existingRaw != null) {
        final reason = '服务器 "$server" 的工具名冲突：原始名 "${existingRaw.rawName}" 与 '
            '"${spec.rawName}" 都映射到公开名 "${spec.publicName}"；'
            '这一代工具被拒绝，保留上一代';
        debugPrint('[MCP] $reason');
        throw McpToolSetConflict(server, reason);
      }
      // 重复原始名（同一个 raw 出现两次）也要被点名 —— 即使公开名相同已由上面拦住，
      // 这里显式给出"重复原始名"的原因，日志才说得清是哪种冲突。
      final duplicate = specs.any((s) => s.rawName == spec.rawName);
      if (duplicate) {
        final reason = '服务器 "$server" 的 tools 列表里出现重复原始名 "${spec.rawName}"'
            '（同一原始名只能出现一次）；这一代工具被拒绝，保留上一代';
        debugPrint('[MCP] $reason');
        throw McpToolSetConflict(server, reason);
      }
      specs.add(spec);
      byPublicName[spec.publicName] = spec;
    }

    specs.sort((a, b) {
      final byServer = a.server.compareTo(b.server);
      if (byServer != 0) return byServer;
      return a.rawName.compareTo(b.rawName);
    });

    return McpToolSet._(
      server: server,
      tools: List<McpToolSpec>.unmodifiable(specs),
      skipped: List<String>.unmodifiable(skipped),
      byPublicName: Map<String, McpToolSpec>.unmodifiable(byPublicName),
    );
  }
}

/// 发现失败（重复游标 / 分页无进展 / 工具集冲突）。整代拒绝，调用方保留上一代。
class McpDiscoveryError implements Exception {
  const McpDiscoveryError(this.message);

  final String message;

  @override
  String toString() => message;
}

/// 用 `tools/list` 发现整代工具（跟随 `nextCursor` 分页；重复游标即失败）。
///
/// `tools: []` 是合法结果（该服务器暴露 0 个工具，不是错误）。
Future<McpToolSet> discoverMcpTools({
  required McpConnection connection,
  required String server,
  required McpTransportKind transport,
}) async {
  final collected = <Object?>[];
  final seenCursors = <String>{};
  String? cursor;
  while (true) {
    final result = await connection.request(
      'tools/list',
      params: cursor == null
          ? null
          : <String, dynamic>{'cursor': cursor},
    );
    final page = result['tools'];
    if (page is List) {
      collected.addAll(page);
    } else if (page != null) {
      throw McpDiscoveryError(
          '服务器 "$server" 的 tools/list 返回的 tools 不是数组'
          '（实际 ${page.runtimeType}）—— 发现失败');
    }
    final next = result['nextCursor'];
    if (next == null) break;
    if (next is! String || next.isEmpty) {
      debugPrint('[MCP] $server 的 tools/list 返回了无法使用的 nextCursor'
          '（$next），按最后一页处理');
      break;
    }
    if (!seenCursors.add(next)) {
      throw McpDiscoveryError(
          '服务器 "$server" 的 tools/list 返回了重复的游标 "$next"'
          '（分页没有进展）—— 发现失败');
    }
    cursor = next;
  }
  return McpToolSet.fromTools(
    server: server,
    tools: collected,
    transport: transport,
  );
}

/// 翻译单条工具。
McpToolTranslation translateMcpTool({
  required String server,
  required Object? tool,
  required McpTransportKind transport,
}) {
  if (tool is! Map) {
    return McpToolTranslation(
        skipped: '服务器 "$server"：tools 列表里的条目不是对象'
            '（实际 ${tool.runtimeType}），已跳过');
  }
  final rawName = tool['name'];
  if (rawName is! String || rawName.isEmpty) {
    return McpToolTranslation(
        skipped: '服务器 "$server"：有一个工具缺少非空的 name，已跳过');
  }

  final inputSchema = tool['inputSchema'];
  if (inputSchema is! Map) {
    return McpToolTranslation(
        skipped: '服务器 "$server" 的工具 "$rawName"：inputSchema 不是对象'
            '（实际 ${inputSchema.runtimeType}），已跳过（不编造 schema）');
  }

  if (transport == McpTransportKind.streamableHttp &&
      _containsHeaderAnnotation(inputSchema)) {
    return McpToolTranslation(
        skipped: '服务器 "$server" 的工具 "$rawName"：inputSchema 里带 '
            'x-mcp-header 注解，而本版不实现 Mcp-Param-* 头镜像，'
            '按规范拒绝该工具定义（transport=streamable-http）');
  }

  final serverDescription = tool['description'];
  final description = composeMcpToolDescription(
    server: server,
    raw: rawName,
    serverDescription: serverDescription is String ? serverDescription : null,
  );

  final definition = <String, dynamic>{
    'name': mcpPublicToolName(server, rawName),
    'description': description,
    // 原样透传（浅拷贝只换键名）。
    'input_schema': Map<String, dynamic>.from(inputSchema),
  };

  return McpToolTranslation(
    spec: McpToolSpec(
      server: server,
      rawName: rawName,
      publicName: definition['name'] as String,
      definition: definition,
    ),
  );
}

/// 描述结构（顺序固定）：首行原始名 + 服务器名 ⇒ 外部工具告知段 ⇒ 服务端描述原文。
String composeMcpToolDescription({
  required String server,
  required String raw,
  String? serverDescription,
}) {
  final buffer = StringBuffer()
    ..write('MCP tool "$raw" from server "$server"')
    ..write('\n\n')
    ..write(kMcpExternalToolNotice);
  final trimmed = serverDescription?.trim();
  if (trimmed != null && trimmed.isNotEmpty) {
    buffer
      ..write('\n\n')
      ..write(trimmed);
  }
  return buffer.toString();
}

/// 公开名：`mcp__<server>__<raw>`；不能无损放进去时归一化 + 12 位哈希后缀。
///
/// 结果稳定（同一 server+raw 永远同一字符串）且总长 ≤128。
String mcpPublicToolName(String server, String raw) {
  final prefix = '$kMcpToolNamePrefix${server}__';
  final safeRaw = RegExp(r'^[A-Za-z0-9_-]+$').hasMatch(raw);
  if (safeRaw && prefix.length + raw.length <= kMcpMaxPublicToolNameLength) {
    return '$prefix$raw';
  }
  var normalized = raw.replaceAll(RegExp(r'[^A-Za-z0-9_-]'), '_');
  if (normalized.length > kMcpMaxRawSegmentLength) {
    normalized = normalized.substring(0, kMcpMaxRawSegmentLength);
  }
  final hash = mcpSha256Hex('$server\u0000$raw').substring(0, kMcpPublicNameHashLength);
  return '$prefix${normalized}__h$hash';
}

/// 递归检查 schema 里是否出现 `x-mcp-header` 注解（属性级注解按规范镜像成请求头）。
bool _containsHeaderAnnotation(Object? node) {
  if (node is Map) {
    if (node.containsKey('x-mcp-header')) return true;
    for (final value in node.values) {
      if (_containsHeaderAnnotation(value)) return true;
    }
  } else if (node is List) {
    for (final value in node) {
      if (_containsHeaderAnnotation(value)) return true;
    }
  }
  return false;
}

// -----------------------------------------------------------------------------
// SHA-256（纯 Dart 实现）
//
// 不新增 pub 依赖（本 change 的硬边界）：`crypto` 不是 pubspec 的直接依赖，
// 引入它等于新增依赖，因此这里自带一份最小实现。已知向量在
// `test/unit/mcp_tool_mapping_test.dart` 里核对。
// -----------------------------------------------------------------------------

const List<int> _kSha256 = <int>[
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1,
  0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
  0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
  0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
  0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
  0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
  0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
  0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
  0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

int _rotr(int x, int n) => ((x >> n) | (x << (32 - n))) & 0xffffffff;

/// `sha256Hex(input)`：输入按 UTF-8 编码，输出 64 位小写十六进制。
String mcpSha256Hex(String input) {
  final bytes = utf8.encode(input);
  final bitLength = bytes.length * 8;
  final padded = <int>[...bytes, 0x80];
  while (padded.length % 64 != 56) {
    padded.add(0);
  }
  for (var i = 7; i >= 0; i--) {
    padded.add((bitLength >> (i * 8)) & 0xff);
  }

  final h = <int>[
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
    0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
  ];

  final w = List<int>.filled(64, 0);
  for (var chunk = 0; chunk < padded.length; chunk += 64) {
    for (var i = 0; i < 16; i++) {
      final base = chunk + i * 4;
      w[i] = (padded[base] << 24) |
          (padded[base + 1] << 16) |
          (padded[base + 2] << 8) |
          padded[base + 3];
    }
    for (var i = 16; i < 64; i++) {
      final s0 = _rotr(w[i - 15], 7) ^ _rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
      final s1 = _rotr(w[i - 2], 17) ^ _rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) & 0xffffffff;
    }

    var a = h[0], b = h[1], c = h[2], d = h[3];
    var e = h[4], f = h[5], g = h[6], hh = h[7];
    for (var i = 0; i < 64; i++) {
      final s1 = _rotr(e, 6) ^ _rotr(e, 11) ^ _rotr(e, 25);
      final ch = (e & f) ^ ((~e & 0xffffffff) & g);
      final temp1 = (hh + s1 + ch + _kSha256[i] + w[i]) & 0xffffffff;
      final s0 = _rotr(a, 2) ^ _rotr(a, 13) ^ _rotr(a, 22);
      final maj = (a & b) ^ (a & c) ^ (b & c);
      final temp2 = (s0 + maj) & 0xffffffff;
      hh = g;
      g = f;
      f = e;
      e = (d + temp1) & 0xffffffff;
      d = c;
      c = b;
      b = a;
      a = (temp1 + temp2) & 0xffffffff;
    }
    h[0] = (h[0] + a) & 0xffffffff;
    h[1] = (h[1] + b) & 0xffffffff;
    h[2] = (h[2] + c) & 0xffffffff;
    h[3] = (h[3] + d) & 0xffffffff;
    h[4] = (h[4] + e) & 0xffffffff;
    h[5] = (h[5] + f) & 0xffffffff;
    h[6] = (h[6] + g) & 0xffffffff;
    h[7] = (h[7] + hh) & 0xffffffff;
  }

  final out = StringBuffer();
  for (final value in h) {
    out.write(value.toRadixString(16).padLeft(8, '0'));
  }
  return out.toString();
}
