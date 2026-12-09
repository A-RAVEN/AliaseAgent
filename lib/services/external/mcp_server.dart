// 作为 MCP server 的桥 —— 协议层与工具面（change `add-external-harness-agent`
// 任务 6.1 / 14.1 / design D5）。
//
// 复用无头核心既有的 loopback HTTP 监听器（**不新开第二个对外端口**），路径 `/mcp/<token>`。
// Streamable HTTP 的 legacy 形态（2025-06-18 一代）：
//   - 只接受 POST（GET 为 SSE 事件流；DELETE 回 405）；
//   - 请求是单个 JSON-RPC 对象；响应是 `application/json` 单个对象；
//   - `initialize` → `notifications/initialized` → `tools/list` / `tools/call`；
//   - 无状态：不发 `Mcp-Session-Id`。
//
// 工具分三类（design D5）：
//   ① `group_react`：群成员反应轮交卷（与内置同 schema）；
//   ② `group_route`：**仅群主成员**挂载，群主合并轮交卷（三字段与内置逐字一致）；
//   ③ 模板勾选的应用工具：经 `ExternalToolBridge` 转发到 `AppToolExecutor`（与内置
//      `Agent` 共用同一个执行入口，不复制实现）。单聊只挂第 ③ 类。
//
// 调用者身份由**每成员/每会话 UUID 令牌**决定（URL 路径里），工具参数里没有成员 id
// （模型无法伪造别人的身份）。未知令牌 ⇒ MCP 错误，不改群状态、不写行。
// 令牌 MUST NOT 进日志/错误文本/响应。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:uuid/uuid.dart';

import '../group_reaction.dart';
import '../image_request.dart';
import '../group_router.dart';
import '../logging.dart';
import '../sidecar_bridge.dart';
import '../tool_catalog.dart';
import '../app_tool_executor.dart';

/// 一次 `group_react` / `group_route` 调用（身份已由令牌解析出来）。
class ExternalGroupReactCall {
  const ExternalGroupReactCall({
    required this.groupId,
    required this.memberId,
    required this.arguments,
    this.requestId,
    this.protocolError,
  });

  final String groupId;
  final String memberId;

  final Object? requestId;
  final String? protocolError;

  /// 模型给的原始参数（校验与闩锁在 bridge 里做）。
  final Map<String, dynamic> arguments;
}

/// 一次工具调用的 MCP 结果（`content` + `isError`）。
class ExternalToolCallResult {
  const ExternalToolCallResult({required this.text, this.isError = false, this.image});

  final String text;
  final bool isError;
  final Map<String, dynamic>? image;

  Map<String, dynamic> toMcpResult() => {
        'content': [
          {'type': 'text', 'text': text},
          ?image,
        ],
        'isError': isError,
      };
}

/// 业务处理回调（GroupReactBridge / GroupRouteBridge 实现）；null = 当前没有可用桥。
typedef ExternalMcpToolHandler = FutureOr<ExternalToolCallResult> Function(
    ExternalGroupReactCall call);

/// 令牌解析出来的调用者身份。
///
/// 群成员：`groupId` / `memberId` 都非空，`sessionId` = 组会话 id。
/// 单聊：只有 `sessionId`，`memberId` = null，没有交卷语义。
class ExternalMcpIdentity {
  const ExternalMcpIdentity({
    required this.sessionId,
    this.groupId,
    this.memberId,
  });

  final String sessionId;
  final String? groupId;
  final String? memberId;

  bool get isGroupMember => memberId != null;

  /// 进程内唯一键（成员 / 会话两种 scope 不会互相覆盖）。
  String get key => isGroupMember ? 'member:$memberId' : 'session:$sessionId';
}

/// 每成员 / 每单聊会话 MCP 令牌：UUID v4，只存在内存里。
class ExternalMcpTokenRegistry {
  final Map<String, ExternalMcpIdentity> _byToken =
      <String, ExternalMcpIdentity>{};
  static const _uuid = Uuid();

  String _issue(ExternalMcpIdentity identity) {
    final token = _uuid.v4();
    _byToken[token] = identity;
    return token;
  }

  /// 给一个外部成员签发新令牌（同一成员重复签发会得到新令牌，旧令牌由调用方决定
  /// 是否 revoke）。
  String issue({required String groupId, required String memberId}) => _issue(
        ExternalMcpIdentity(
          sessionId: groupId,
          groupId: groupId,
          memberId: memberId,
        ),
      );

  /// 给一个单聊会话签发令牌（任务 14.3：单聊也注入桥，只挂应用工具）。
  String issueForSession({required String sessionId}) =>
      _issue(ExternalMcpIdentity(sessionId: sessionId));

  ExternalMcpIdentity? resolve(String token) => _byToken[token];

  void revoke(String token) => _byToken.remove(token);

  /// 撤销该成员的全部令牌（成员移除 / 进程重启时用）。
  void revokeMember(String memberId) {
    _byToken.removeWhere((_, value) => value.memberId == memberId);
  }

  /// 撤销该单聊会话的全部令牌（会话删除 / 重建时用）。
  void revokeSession(String sessionId) {
    _byToken.removeWhere(
        (_, value) => value.memberId == null && value.sessionId == sessionId);
  }

  int get activeTokens => _byToken.length;
}

/// 一轮的类型（按轮校验交卷工具：反应轮只收 group_react、群主轮只收 group_route）。
enum ExternalMcpRoundMode { idle, reaction, ownerRoute }

/// 当前这一轮是什么（runner 在起跑时设置、收尾时清空）。
class ExternalMcpRoundRegistry {
  final Map<String, ExternalMcpRoundMode> _byKey =
      <String, ExternalMcpRoundMode>{};

  final _rejections = <String, ExternalMcpToolHandler>{};

  void setMember(String memberId, ExternalMcpRoundMode mode,
      {ExternalMcpToolHandler? onWrongMode}) {
    final key = 'member:$memberId';
    _rejections.remove(key);
    if (onWrongMode != null) _rejections[key] = onWrongMode;
    if (mode == ExternalMcpRoundMode.idle) {
      _byKey.remove(key);
    } else {
      _byKey[key] = mode;
    }
  }

  ExternalMcpRoundMode modeFor(ExternalMcpIdentity identity) =>
      _byKey[identity.key] ?? ExternalMcpRoundMode.idle;
}

/// 一个外部成员 / 单聊会话的**应用工具面**（模板勾选 ∩ 覆盖层子集）。
///
/// `call` 只做转发与错误整形；真正的工具执行走 `AppToolExecutor`（与内置同一入口）。
/// 工作区上下文与 runner 的 `_workspace` 同源：runner 在 `ensureContext` / `setWorkspace`
/// 时调用这里的同名方法（任务 14.2）。
class ExternalToolBridge {
  ExternalToolBridge({
    required this.identity,
    required this.sidecar,
    required this.handle,
    required this.toolNames,
    required this.executor,
    this.onDispose,
  });

  final ExternalMcpIdentity identity;
  final ISidecar sidecar;

  /// 这个工具面使用的 sidecar 句柄（群成员 = 成员句柄；单聊 = 会话 id）。
  final String handle;

  /// 生效工具名（模板勾选 ∩ 成员/会话覆盖层子集，保持模板顺序）。
  final List<String> toolNames;

  final AppToolExecutor executor;

  /// 实例销毁时的额外清理（例如撤销 MCP 令牌）。
  final Future<void> Function()? onDispose;

  bool _contextReady = false;

  /// `tools/list` 的定义：只含工具目录里真实存在、且被勾选的工具。
  ///
  /// 旧配置里的未知名字不暴露（保存路径已拒绝；这里只做读取侧兜底并留一行日志，
  /// 不让一个坏模板把整轮拖死）。
  List<Map<String, dynamic>> get definitions {
    final catalog = ToolCatalog.instance;
    final out = <Map<String, dynamic>>[];
    final missing = <String>[];
    for (final name in toolNames) {
      final definition = catalog.definition(name);
      if (definition == null) {
        missing.add(name);
        continue;
      }
      out.add(definition);
    }
    if (missing.isNotEmpty) {
      debugPrint('[AliasAgent] 外部工具面：模板勾选的 ${missing.join("、")} '
          '不在工具目录里，未暴露（保存路径应已拒绝；读取侧不崩）');
    }
    return out;
  }

  /// 建立工具执行专用 sidecar 上下文（工作区 = 会话/群工作区）。
  Future<void> ensureContext(String workspace) async {
    await sidecar.ensureContext(handle, defaultWorkspace: workspace);
    _contextReady = true;
  }

  /// 与 runner 的工作区对齐同源：工具上下文跟着切（任务 14.2）。
  Future<void> setWorkspace(String path) async {
    if (!_contextReady) {
      await ensureContext(path);
      return;
    }
    final error = sidecar.setWorkspace(handle, path);
    if (error != null && error.isNotEmpty) {
      throw StateError('工具执行上下文拒绝工作区「$path」（set_workspace）：$error');
    }
  }

  Future<ExternalToolCallResult> call(
    String name,
    Map<String, dynamic> arguments, {
    String? callId,
  }) async {
    if (!toolNames.contains(name)) {
      return ExternalToolCallResult(
        text: '工具 "$name" 不在该成员的生效工具清单里：本次调用未被记录。',
        isError: true,
      );
    }
    try {
      final result = await executor.execute(name, arguments, onWorker: false,callId:callId);
      final ok = result['ok'] == true;
      if (ok && name == 'read_image') {
        var block = result['readImageBlock'];
        var note = result['content'] as String? ?? '';
        if (block == null && result['image'] is Map) {
          final path = result['image']['path'];
          if (path is String) {
            final parts = buildImageRequestParts(path);
            block = parts.block;
            note = parts.note;
          }
        }
        final source = block is Map ? block['source'] : null;
        if (source is! Map) {
          return ExternalToolCallResult(
            text: note.isEmpty ? '图片读取失败' : note,
            isError: true,
          );
        }
        return ExternalToolCallResult(
          text: note,
          image: {
            'type': 'image',
            'data': source['data'],
            'mimeType': source['media_type'],
          },
        );
      }
      final rawText = result['content'];
      final text = rawText is String && rawText.isNotEmpty
          ? rawText
          : jsonEncode(result);
      if (ok) return ExternalToolCallResult(text: text);
      if (name == 'generate_image') return ExternalToolCallResult(text: '${result['error'] ?? text}', isError:true);
      final reason = '${result['error'] ?? text}'.replaceAll('\n', ' ').trim();
      return ExternalToolCallResult(
        text: '${reason.isEmpty ? '工具执行失败' : reason}；修正后重新调用 $name。',
        isError: true,
      );
    } catch (e) {
      final reason = '$name 执行失败：$e'.replaceAll('\n', ' ').trim();
      return ExternalToolCallResult(
        text: '$reason；修正后重新调用 $name。',
        isError: true,
      );
    }
  }

  Future<void> dispose() async {
    if (_contextReady) {
      try {
        await sidecar.disposeContext(handle);
      } catch (e) {
        debugPrint('[AliasAgent] 外部工具上下文销毁失败（句柄 $handle）：$e');
      }
      _contextReady = false;
    }
    await onDispose?.call();
  }
}

/// 进程内「哪个成员/会话有哪些应用工具」的登记处（runner 创建时注册、销毁时移除）。
class ExternalMcpToolRegistry {
  final Map<String, ExternalToolBridge> _byKey =
      <String, ExternalToolBridge>{};

  void register(ExternalToolBridge bridge) {
    _byKey[bridge.identity.key] = bridge;
  }

  void remove(ExternalMcpIdentity identity) {
    _byKey.remove(identity.key);
  }

  ExternalToolBridge? lookup(ExternalMcpIdentity identity) =>
      _byKey[identity.key];
}

/// `group_react` 的工具定义（与内置要求完全一致：`pass` / `message` 都必填）。
Map<String, dynamic> get kGroupReactMcpToolDefinition => {
      'name': kGroupReactToolDefinition['name'],
      'description': kGroupReactToolDefinition['description'],
      'inputSchema': kGroupReactToolDefinition['input_schema'],
    };

/// Streamable HTTP MCP server（无状态、单端点；工具面按令牌身份生成）。
class ExternalMcpServer {
  ExternalMcpServer({
    required this.tokens,
    this.handler,
    this.serverName = 'aliasagent',
    this.appTools,
    this.rounds,
    this.routeHandler,
    this.isGroupOwner,
  });

  final ExternalMcpTokenRegistry tokens;

  /// `group_react` 的业务处理（组成员反应轮；null = 当前没有等待交卷者）。
  ExternalMcpToolHandler? handler;

  /// `group_route` 的业务处理（仅群主成员；null = 没有接线）。
  ExternalMcpToolHandler? routeHandler;

  /// 应用工具面登记处（任务 14.1）。
  ExternalMcpToolRegistry? appTools;

  /// 当前轮类型（反应轮 / 群主轮），用于交错调用的一行 isError。
  ExternalMcpRoundRegistry? rounds;

  /// 该成员当前是不是群主（决定 `tools/list` 是否挂 `group_route`）。
  Future<bool> Function(ExternalMcpIdentity identity)? isGroupOwner;

  final String serverName;

  /// 处理一个 HTTP 请求。返回 false = 不是 `/mcp/` 路径（交回核心的静态服务）。
  Future<bool> handle(HttpRequest request) async {
    final segments = request.uri.pathSegments;
    if (segments.length != 2 || segments.first != 'mcp') return false;
    final token = segments[1];

    if (request.method == 'GET') {
      // Streamable HTTP 的**服务端事件流**支路：真实 Codex 的 rmcp 客户端会先开一条
      // GET SSE 用于 tool-list 变更通知。只回心跳、不发业务事件；令牌无效仍拒绝，
      // 但这里不是 JSON-RPC（GET 没有 body），按 HTTP 401 处理。
      if (tokens.resolve(token) == null) {
        request.response.statusCode = HttpStatus.unauthorized;
        request.response.headers.contentType =
            ContentType('text', 'plain', charset: 'utf-8');
        request.response.write('未知或失效的 MCP 令牌');
        await request.response.close();
        return true;
      }
      request.response.statusCode = HttpStatus.ok;
      request.response.headers.contentType =
          ContentType('text', 'event-stream', charset: 'utf-8');
      request.response.headers.set('cache-control', 'no-cache');
      request.response.headers.set('connection', 'keep-alive');
      await request.response.flush();
      final heartbeat = Timer.periodic(const Duration(seconds: 15), (_) {
        try {
          request.response.write(': ping\n\n');
        } catch (_) {
          // 客户端已断开：done 会正常返回。
        }
      });
      try {
        await request.response.done;
      } catch (_) {
        // 断开是正常生命周期。
      } finally {
        heartbeat.cancel();
      }
      return true;
    }
    if (request.method != 'POST') {
      request.response.statusCode = HttpStatus.methodNotAllowed;
      request.response.headers.contentType =
          ContentType('text', 'plain', charset: 'utf-8');
      request.response.write('MCP 端点只接受 POST（GET 为 SSE 事件流）');
      await request.response.close();
      return true;
    }

    final body = await utf8.decoder.bind(request).join();
    Object? decoded;
    try {
      decoded = jsonDecode(body);
    } on FormatException {
      await _writeRpcError(request.response, null, -32700, 'JSON 解析失败');
      return true;
    }
    if (decoded is! Map) {
      await _writeRpcError(
          request.response, null, -32600, '请求必须是单个 JSON-RPC 对象');
      return true;
    }
    final message = Map<String, dynamic>.from(decoded);
    final id = message['id'];
    final method = message['method'];
    final rawParams = message['params'];
    final params =
        rawParams is Map ? Map<String, dynamic>.from(rawParams) : const <String, dynamic>{};

    // 通知（无 id）：接受即 202 无 body。
    if (id == null) {
      request.response.statusCode = HttpStatus.accepted;
      await request.response.close();
      return true;
    }
    if (method is! String) {
      await _writeRpcError(request.response, id, -32600, '缺少字符串 method');
      return true;
    }

    final identity = tokens.resolve(token);
    if (identity == null) {
      // 不点名令牌（它可能是别人猜的，也可能只是失效）。
      debugPrint('[AliasAgent] MCP：未知/失效令牌的请求被拒（不改任何群状态）');
      await _writeRpcError(request.response, id, -32001, '未知或失效的 MCP 令牌');
      return true;
    }

    switch (method) {
      case 'initialize':
        final requested = params['protocolVersion'];
        await _writeRpcResult(request.response, id, {
          'protocolVersion':
              requested is String && requested.isNotEmpty ? requested : '2025-06-18',
          'capabilities': {
            'tools': <String, dynamic>{},
          },
          'serverInfo': {'name': serverName, 'version': '1.0.0'},
        });
        return true;
      case 'ping':
        await _writeRpcResult(request.response, id, const <String, dynamic>{});
        return true;
      case 'tools/list':
        await _writeRpcResult(request.response, id, {
          'tools': await _toolsFor(identity),
        });
        return true;
      case 'tools/call':
        await _handleToolCall(
          request.response,
          id,
          identity,
          params,
        );
        return true;
      default:
        await _writeRpcError(
            request.response, id, -32601, 'Method not found: $method');
        return true;
    }
  }

  Future<List<Map<String, dynamic>>> _toolsFor(
      ExternalMcpIdentity identity) async {
    final tools = <Map<String, dynamic>>[
      ...?appTools?.lookup(identity)?.definitions,
    ];
    if (identity.isGroupMember) {
      tools.add(kGroupReactMcpToolDefinition);
      if (await _ownerOf(identity)) {
        tools.add(kGroupRouteToolDefinition);
      }
    }
    // 出口统一转成 MCP Tool 形状（camelCase `inputSchema`）：应用工具来自
    // ToolCatalog / Anthropic 目录（`input_schema`），直接透传会让真 rmcp 反序列化
    // 整份 tools/list 失败、所有工具对模型不可见（2026-12-05 真机抓包）。
    return [for (final tool in tools) _asMcpTool(tool)];
  }

  /// 每个工具名+丢弃键只警告一次（tools/list 会被频繁轮询，不刷屏）。
  final Set<String> _warnedToolShape = <String>{};

  /// Anthropic / ToolCatalog 定义 → MCP Tool：只保留 MCP 允许的
  /// `name` / `description` / `inputSchema` 三个键；其它键丢弃并留一行日志。
  Map<String, dynamic> _asMcpTool(Map<String, dynamic> source) {
    final name = source['name'];
    final description = source['description'];
    final rawSchema = source['inputSchema'] ?? source['input_schema'];
    final extra = <String>[
      for (final key in source.keys)
        if (key != 'name' &&
            key != 'description' &&
            key != 'inputSchema' &&
            key != 'input_schema')
          key,
    ];
    final toolName = name is String ? name : '';
    if (extra.isNotEmpty) {
      final warningKey = '$toolName:${extra.join(',')}';
      if (_warnedToolShape.add(warningKey)) {
        debugPrint('[AliasAgent] MCP tools/list：工具 "$toolName" 的非 MCP 键已丢弃'
            '（${extra.join("、")}）；出口只保留 name/description/inputSchema');
      }
    }
    final inputSchema = rawSchema is Map
        ? Map<String, dynamic>.from(rawSchema)
        : <String, dynamic>{'type': 'object', 'properties': <String, dynamic>{}};
    return <String, dynamic>{
      'name': toolName,
      'description': description is String ? description : '',
      'inputSchema': inputSchema,
    };
  }

  Future<bool> _ownerOf(ExternalMcpIdentity identity) async {
    if (!identity.isGroupMember) return false;
    final callback = isGroupOwner;
    if (callback == null) return false;
    try {
      return await callback(identity);
    } catch (e) {
      debugPrint('[AliasAgent] MCP：查询群主失败（member=${identity.memberId}）：$e');
      return false;
    }
  }

  Future<void> _handleToolCall(
    HttpResponse response,
    Object? id,
    ExternalMcpIdentity identity,
    Map<String, dynamic> params,
  ) async {
    final name = params['name'];
    if (name is! String) {
      await _writeRpcError(response, id, -32602, 'tools/call 缺少字符串 name');
      return;
    }
    final rawArguments = params['arguments'];
    final arguments = rawArguments is Map
        ? Map<String, dynamic>.from(rawArguments)
        : <String, dynamic>{};

    if (identity.isGroupMember) {
      if (name == kGroupReactToolName) {
        await _callSubmission(
          response: response,
          id: id,
          identity: identity,
          name: name,
          arguments: arguments,
          expected: ExternalMcpRoundMode.reaction,
          wrongModeText:
              '本轮是群主合并轮：请用 group_route 交卷（group_react 不适用）。',
        );
        return;
      }
      if (name == kGroupRouteToolName) {
        final activeAttempt = rounds?._rejections[identity.key];
        final owner = await _ownerOf(identity);
        if (!identical(activeAttempt, rounds?._rejections[identity.key])) {
          await _writeRpcResult(response, id, const ExternalToolCallResult(
            text: '原交卷步骤已结束。', isError: true,
          ).toMcpResult());
          return;
        }
        if (!owner && rounds?.modeFor(identity) != ExternalMcpRoundMode.reaction) {
          await _writeRpcResult(
            response,
            id,
            ExternalToolCallResult(
              text: '只有群主可以调用 group_route：本次调用未被记录。',
              isError: true,
            ).toMcpResult(),
          );
          return;
        }
        await _callSubmission(
          response: response,
          id: id,
          identity: identity,
          name: name,
          arguments: arguments,
          expected: ExternalMcpRoundMode.ownerRoute,
          wrongModeText: !owner ? '只有群主可以调用 group_route：请用 group_react 交卷。' :
              '本轮是反应轮：请用 group_react 交卷（group_route 只用于群主合并轮）。',
        );
        return;
      }
    } else if (name == kGroupReactToolName || name == kGroupRouteToolName) {
      // 单聊没有交卷语义：与未暴露的工具同样处理。
      await _writeRpcError(
          response, id, -32602, '未知工具："$name"（单聊只暴露应用工具）');
      return;
    }

    final bridge = appTools?.lookup(identity);
    if (bridge == null || !bridge.toolNames.contains(name)) {
      await _writeRpcError(
          response,
          id,
          -32602,
          '未知工具："$name"（未在该成员/会话的模板勾选中暴露）');
      return;
    }
    // 日志只点名成员/会话 id（不是令牌）。
    debugPrint('[AliasAgent] MCP 应用工具：${bridge.identity.key} tool=$name');
    final result = await bridge.call(name, arguments, callId: id == null ? null : jsonEncode(id));
    await _writeRpcResult(response, id, result.toMcpResult());
  }

  Future<void> _callSubmission({
    required HttpResponse response,
    required Object? id,
    required ExternalMcpIdentity identity,
    required String name,
    required Map<String, dynamic> arguments,
    required ExternalMcpRoundMode expected,
    required String wrongModeText,
  }) async {
    final mode = rounds?.modeFor(identity) ?? ExternalMcpRoundMode.idle;
    final wrongMode = mode != expected && mode != ExternalMcpRoundMode.idle;
    final call = ExternalGroupReactCall(
      groupId: identity.groupId ?? identity.sessionId,
      memberId: identity.memberId!,
      arguments: arguments,
      requestId: id,
      protocolError: wrongMode ? wrongModeText : null,
    );
    final activeHandler = wrongMode
        ? rounds?._rejections[identity.key]
        : (name == kGroupRouteToolName ? routeHandler : handler);
    if (activeHandler == null) {
      await _writeRpcResult(
        response,
        id,
        ExternalToolCallResult(
          text: wrongMode ? wrongModeText : '当前没有等待该成员交卷的轮次：本次调用未被记录。',
          isError: true,
        ).toMcpResult(),
      );
      return;
    }
    try {
      debugPrint('[AliasAgent] MCP $name：group=${call.groupId} '
          'member=${call.memberId}');
      final result = await activeHandler(call);
      await _writeRpcResult(response, id, result.toMcpResult());
    } catch (e) {
      debugPrint('[AliasAgent] MCP $name 处理失败（member=${call.memberId}）：$e');
      await _writeRpcResult(
        response,
        id,
        ExternalToolCallResult(
          text: '$name 处理失败：$e',
          isError: true,
        ).toMcpResult(),
      );
    }
  }

  Future<void> _writeRpcResult(
      HttpResponse response, Object? id, Map<String, dynamic> result) async {
    response.statusCode = HttpStatus.ok;
    response.headers.contentType =
        ContentType('application', 'json', charset: 'utf-8');
    response.write(jsonEncode({
      'jsonrpc': '2.0',
      'id': id,
      'result': result,
    }));
    await response.close();
  }

  Future<void> _writeRpcError(
      HttpResponse response, Object? id, int code, String message) async {
    response.statusCode = HttpStatus.ok;
    response.headers.contentType =
        ContentType('application', 'json', charset: 'utf-8');
    response.write(jsonEncode({
      'jsonrpc': '2.0',
      'id': id,
      'error': {'code': code, 'message': message},
    }));
    await response.close();
  }
}
