// Codex App Server 事件的纯逻辑翻译（change `add-external-harness-agent` 任务 5.1 /
// design D7）。
//
// 输入：一条 App Server 通知（`method` + `params`）。输出：动作序列。真正的落库在
// `external_history_writer.dart`，回调在 runner 里；本文件不碰数据库/进程。
//
// 未知 item / 通知类型 MUST NOT 被静默丢弃：第一次遇到时给一个 `UnknownAction`
// （带类型名）并打**一行**日志；同类型后续只丢弃动作（避免刷屏）。
import 'dart:convert';

import '../logging.dart';

/// 翻译动作的封闭集合。
sealed class CodexTranslationAction {
  const CodexTranslationAction();
}

/// 思考内容（群成员落 private-to-author 的 thinking 行）。
class ThinkingAction extends CodexTranslationAction {
  const ThinkingAction(this.text, {this.itemId = ''});

  final String text;
  final String itemId;
}

/// 工具调用开始。
class ToolStartAction extends CodexTranslationAction {
  const ToolStartAction({
    required this.id,
    required this.toolName,
    required this.input,
  });

  final String id;
  final String toolName;
  final Map<String, dynamic> input;
}

/// 工具调用结束。
class ToolEndAction extends CodexTranslationAction {
  const ToolEndAction({
    required this.id,
    required this.toolName,
    required this.result,
    required this.isError,
    this.input,
    this.nativeImage,
  });

  final String id;
  final String toolName;
  final String? result;
  final bool isError;
  final ({String? path, String? base64, String? threadId})? nativeImage;

  /// 结束通知里携带的开始参数（Codex 的 completed item 通常重带 arguments）。
  /// null = 该通知没有这个键（与"参数确实是空对象"区分开，任务 1.2）。
  final Map<String, dynamic>? input;
}

/// agent message 的流式文本增量。
class TextDeltaAction extends CodexTranslationAction {
  const TextDeltaAction(this.delta, {this.itemId = ''});

  final String delta;
  final String itemId;
}

/// 一条完整的 agent message（单聊助手消息 / 群成员公开回复的候选正文）。
class FinalMessageAction extends CodexTranslationAction {
  const FinalMessageAction(this.text, {this.itemId = '', this.phase});

  final String text;
  final String itemId;
  final String? phase;
}

/// token usage（`thread/tokenUsage/updated` 的 `last`）。
class UsageAction extends CodexTranslationAction {
  const UsageAction({
    required this.inputTokens,
    required this.outputTokens,
    required this.cachedInputTokens,
    required this.reasoningOutputTokens,
    required this.totalTokens,
    required this.modelContextWindow,
    required this.missingFields,
  });

  final int inputTokens;
  final int outputTokens;
  final int cachedInputTokens;
  final int reasoningOutputTokens;
  final int totalTokens;
  final int? modelContextWindow;

  /// 实际缺失（按 0 计）的字段名；空 = 字段齐全。
  final List<String> missingFields;
}

/// turn / error 失败。
class FailedAction extends CodexTranslationAction {
  const FailedAction({
    required this.message,
    this.turnId,
    this.willRetry = false,
  });

  final String message;
  final String? turnId;
  final bool willRetry;
}

/// 未知 item / 通知类型（可见保留）。
class UnknownAction extends CodexTranslationAction {
  const UnknownAction({required this.type, required this.detail});

  final String type;
  final String detail;
}

/// 有状态的翻译器（只记"已报告过的未知类型"，不保存会话状态）。
class CodexEventTranslator {
  final Set<String> _reportedUnknownItems = <String>{};
  final Set<String> _reportedUnknownNotifications = <String>{};
  final Set<String> _reportedInformationalNotifications = <String>{};

  /// 翻译一条通知。非通知（没有字符串 `method`）返回空。
  List<CodexTranslationAction> translate(Map<String, dynamic> notification) {
    final method = notification['method'];
    if (method is! String) return const [];
    final rawParams = notification['params'];
    final params =
        rawParams is Map ? Map<String, dynamic>.from(rawParams) : const <String, dynamic>{};

    switch (method) {
      case 'item/started':
        return _translateItem(params, started: true);
      case 'item/completed':
        return _translateItem(params, started: false);
      case 'item/commandExecution/outputDelta':
        // Command stdout belongs to the tool. Its completed item carries
        // aggregatedOutput for the existing tool card.
        return const [];
      case 'item/agentMessage/delta':
        final delta = params['delta'];
        return delta is String && delta.isNotEmpty
            ? [TextDeltaAction(delta, itemId: '${params['itemId'] ?? ''}')]
            : const [];
      case 'thread/tokenUsage/updated':
        return [_usageAction(params)];
      case 'turn/completed':
        return _translateTurnCompleted(params);
      case 'error':
        return [_errorAction(params)];
      case 'thread/started':
      case 'turn/started':
      case 'thread/compacted':
      case 'thread/goal/cleared':
      case 'thread/attachment/updated':
      case 'item/imageGeneration/partialImage':
        // 状态类通知：runner 自己订阅它们（流式状态等），翻译器不产出内容动作。
        return const [];
      case 'mcpServer/startupStatus/updated':
      case 'thread/status/changed':
      case 'account/updated':
      case 'account/rateLimits/updated':
        // live 实测确认的状态噪音（2026-12-05，codex-cli 0.171.0-alpha.13.2）：
        // 每个进程启动都会发，落可见行会刷屏（13.1）——每类型打一次日志，不产出动作。
        if (_reportedInformationalNotifications.add(method)) {
          debugPrint('[AliasAgent] Codex 状态通知 "$method"：已记录一次（原文：'
              '${jsonEncode(params)}）');
        }
        return const [];
      case 'warning':
        // 警告不落时间线，但每条都进日志（内容可能不同，逐条保留）。
        debugPrint('[AliasAgent] Codex 警告：${jsonEncode(params)}');
        return const [];
      default:
        // 未知通知：第一次可见保留，之后只丢弃动作（日志已在第一次打过）。
        if (!_reportedUnknownNotifications.add(method)) return const [];
        debugPrint('[AliasAgent] Codex 未知通知类型 "$method"：已记录一次（原文：'
            '${jsonEncode(params)}）');
        return [
          UnknownAction(
            type: method,
            detail: '未知通知类型 "$method"',
          ),
        ];
    }
  }

  // ---------------------------------------------------------------------------
  // item
  // ---------------------------------------------------------------------------

  List<CodexTranslationAction> _translateItem(
    Map<String, dynamic> params, {
    required bool started,
  }) {
    final rawItem = params['item'];
    if (rawItem is! Map) return const [];
    final item = Map<String, dynamic>.from(rawItem);
    final type = item['type'];
    if (type is! String || type.isEmpty) return const [];
    final id = '${item['id'] ?? ''}';

    switch (type) {
      case 'imageGeneration':
        if (started) {
          return [ToolStartAction(id: id, toolName: 'imageGeneration', input: const {})];
        }
        final failed = item['failure'] != null ||
            const {'failed', 'cancelled', 'canceled', 'interrupted'}.contains(item['status']);
        return [ToolEndAction(id: id, toolName: 'imageGeneration',
          result: failed ? 'Codex 生图未完成' : null, isError: failed,
          nativeImage: failed ? null : (
            path: item['savedPath'] is String ? item['savedPath'] as String : null,
            base64: item['result'] is String ? item['result'] as String : null,
            threadId: params['threadId'] is String ? params['threadId'] as String : null,
          ),
        )];
      case 'reasoning':
        if (started) return const [];
        final text = _reasoningText(item);
        return text.isEmpty ? const [] : [ThinkingAction(text, itemId: id)];
      case 'commandExecution':
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: 'command',
                  input: {
                    'command': item['command'],
                    'cwd': item['cwd'],
                  },
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: 'command',
                  result: item['aggregatedOutput'] is String
                      ? item['aggregatedOutput'] as String
                      : null,
                  isError: _commandFailed(item),
                  input: {'command': item['command'], 'cwd': item['cwd']},
                )
              ];
      case 'fileChange':
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: 'fileChange',
                  input: {'changes': item['changes']},
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: 'fileChange',
                  result: item['changes'] is List
                      ? jsonEncode(item['changes'])
                      : null,
                  isError: item['status'] == 'failed',
                  input: {'changes': item['changes']},
                )
              ];
      case 'mcpToolCall':
        final server = '${item['server'] ?? ''}';
        final tool = '${item['tool'] ?? ''}';
        final name = server.isEmpty ? 'mcp:$tool' : 'mcp:$server/$tool';
        final result = server == 'aliasagent' && tool == 'read_image'
            ? _imageReadEnvelope(item['result'])
            : item['result'];
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: name,
                  input: {'arguments': item['arguments']},
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: name,
                  result: _mcpResult(item, result),
                  isError: item['status'] == 'failed' ||
                      item['error'] != null ||
                      (result is Map && result['isError'] == true),
                  // completed item 通常重带 arguments：开始通知缺失时仍能补回参数
                  // （形状与 ToolStartAction 的 `arguments` 包装保持一致）。
                  input: item['arguments'] is Map
                      ? {'arguments': item['arguments']}
                      : null,
                )
              ];
      case 'webSearch':
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: 'web_search',
                  input: {'query': item['query']},
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: 'web_search',
                  result: item['results'] is List
                      ? jsonEncode(item['results'])
                      : (item['query'] is String ? item['query'] as String : null),
                  isError: false,
                  input: {'query': item['query']},
                )
              ];
      case 'plan':
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: 'plan',
                  input: {'text': item['text']},
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: 'plan',
                  result: item['text'] is String ? item['text'] as String : null,
                  isError: false,
                  input: {'text': item['text']},
                )
              ];
      case 'dynamicToolCall':
        final tool = '${item['tool'] ?? 'dynamicTool'}';
        return started
            ? [
                ToolStartAction(
                  id: id,
                  toolName: tool,
                  input: {'arguments': item['arguments']},
                )
              ]
            : [
                ToolEndAction(
                  id: id,
                  toolName: tool,
                  result: item['contentItems'] is List
                      ? jsonEncode(item['contentItems'])
                      : null,
                  isError:
                      item['success'] == false || item['status'] == 'failed',
                  input: item['arguments'] is Map
                      ? {'arguments': item['arguments']}
                      : null,
                ),
              ];
      case 'functionCallOutput':
        return started
            ? const []
            : [
                ToolEndAction(
                  id: id,
                  toolName: '${item['name'] ?? 'functionCall'}',
                  result: item['output'] is String
                      ? item['output'] as String
                      : (item['output'] == null
                          ? null
                          : jsonEncode(item['output'])),
                  isError: false,
                )
              ];
      case 'agentMessage':
        if (started) return const [];
        final text = item['text'];
        return text is String && text.isNotEmpty
            ? [
                FinalMessageAction(
                  text,
                  itemId: id,
                  phase: item['phase'] is String ? item['phase'] as String : null,
                ),
              ]
            : const [];
      case 'userMessage':
      case 'hookPrompt':
      case 'contextCompaction':
        // 我们自己的输入 / 压缩标记：不需要在历史里再造一行。
        return const [];
      default:
        if (!_reportedUnknownItems.add(type)) return const [];
        debugPrint('[AliasAgent] Codex 未知 item 类型 "$type"：已记录一次（item id=$id）');
        return [
          UnknownAction(type: type, detail: '未知 item 类型 "$type"（id=$id）'),
        ];
    }
  }

  static String _reasoningText(Map<String, dynamic> item) {
    final parts = <String>[];
    for (final key in const ['summary', 'content']) {
      final raw = item[key];
      if (raw is List) {
        for (final entry in raw) {
          if (entry is String && entry.trim().isNotEmpty) parts.add(entry);
        }
      }
    }
    return parts.join('\n');
  }

  static bool _commandFailed(Map<String, dynamic> item) {
    final exitCode = item['exitCode'];
    if (exitCode is int && exitCode != 0) return true;
    return item['status'] == 'failed' || item['status'] == 'declined';
  }

  // Decode short wrapped errors to preserve their reason. Large image payloads
  // are never parsed for history; the tool arguments suffice for a receipt.
  static Object? _imageReadEnvelope(Object? result) {
    if (result is! Map || result['isError'] == true) return result;
    final parts = result['content'];
    if (parts is List && parts.length == 1 && parts.first is Map) {
      final text = parts.first['text'];
      if (text is String && text.length < 8192 && text.startsWith('{')) {
        try {
          final inner = jsonDecode(text);
          if (inner is Map && inner['isError'] is bool) return inner;
        } on FormatException {
          // App Server can truncate an encoded result.
        }
      }
    }
    return result;
  }

  static String? _mcpResult(Map<String, dynamic> item, Object? result) {
    final error = item['error'];
    if (error != null) return '$error';
    // App Server can wrap or truncate a large MCP response inside a text block.
    // Never persist that transport representation for our image reader.
    if (item['server'] == 'aliasagent' && item['tool'] == 'read_image') {
      final args = item['arguments'];
      final path = args is Map ? args['path'] : null;
      final label = path is String ? ' $path' : '';
      if (result != null && item['status'] != 'failed' &&
          !(result is Map && result['isError'] == true)) {
        return '已读取图片$label';
      }
      if (result is Map && result['content'] is List) {
        for (final part in result['content']) {
          if (part is Map && part['type'] == 'text') {
            final text = part['text'];
            if (text is String &&
                text.length < 1000 &&
                !text.trimLeft().startsWith('{')) {
              return text;
            }
          }
        }
      }
      return '图片读取失败$label';
    }
    if (result is String) return result;
    if (result != null) return jsonEncode(result);
    return null;
  }

  // ---------------------------------------------------------------------------
  // usage / failure
  // ---------------------------------------------------------------------------

  UsageAction _usageAction(Map<String, dynamic> params) {
    final rawUsage = params['tokenUsage'];
    final usage =
        rawUsage is Map ? Map<String, dynamic>.from(rawUsage) : const <String, dynamic>{};
    final rawLast = usage['last'];
    final last =
        rawLast is Map ? Map<String, dynamic>.from(rawLast) : const <String, dynamic>{};
    final missing = <String>[];
    int read(String key) {
      final value = last[key];
      if (value is int) return value;
      missing.add(key);
      return 0;
    }

    final action = UsageAction(
      inputTokens: read('inputTokens'),
      outputTokens: read('outputTokens'),
      cachedInputTokens: read('cachedInputTokens'),
      reasoningOutputTokens: read('reasoningOutputTokens'),
      totalTokens: read('totalTokens'),
      modelContextWindow:
          usage['modelContextWindow'] is int ? usage['modelContextWindow'] as int : null,
      missingFields: List<String>.unmodifiable(missing),
    );
    if (missing.isNotEmpty) {
      debugPrint('[AliasAgent] Codex usage 缺字段：${missing.join("、")}（按 0 计）');
    }
    return action;
  }

  List<CodexTranslationAction> _translateTurnCompleted(
      Map<String, dynamic> params) {
    final rawTurn = params['turn'];
    if (rawTurn is! Map) return const [];
    final turn = Map<String, dynamic>.from(rawTurn);
    if (turn['status'] != 'failed') return const [];
    final rawError = turn['error'];
    final message = rawError is Map && rawError['message'] is String
        ? rawError['message'] as String
        : 'turn 失败（无错误文本）';
    return [
      FailedAction(
        message: message,
        turnId: turn['id'] is String ? turn['id'] as String : null,
      )
    ];
  }

  FailedAction _errorAction(Map<String, dynamic> params) {
    final rawError = params['error'];
    final message = rawError is Map && rawError['message'] is String
        ? rawError['message'] as String
        : 'App Server 报告错误（无错误文本）';
    return FailedAction(
      message: message,
      turnId: params['turnId'] is String ? params['turnId'] as String : null,
      willRetry: params['willRetry'] == true,
    );
  }
}
