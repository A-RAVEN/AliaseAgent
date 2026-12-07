import 'dart:convert';

import 'package:crypto/crypto.dart';

import '../models/app_config.dart';
import '../services/database_service.dart';
import 'json_rpc.dart';

// Use the existing default preview size for the chat transport budget.
const _previewLimit = AppConfig.kDefaultSpillPreviewChars;
const _detailFields = [
  'input',
  'result',
  'resultPreview',
  'hunks',
  'resultSections',
];

// The command adapter writes terminal markers after stdout/stderr. Preserve
// them in the collapsed card even when the full output is several pages long.
final _timeoutMarker = RegExp(
  r'\[timed out after \d+ms\]',
  caseSensitive: false,
);
final _exitMarker = RegExp(r'\[exit code: -?\d+\]', caseSensitive: false);

Map<String, dynamic> compactTool(
  Map<String, dynamic> call, {
  String? messageId,
}) {
  if (call['id'] is! String) return call;
  final detail = {
    for (final key in _detailFields)
      if (call[key] != null) key: call[key],
  };
  final encoded = jsonEncode(detail);
  if (encoded.length <= _previewLimit) return call;
  final preview = call['resultPreview'] ?? call['result'];
  final result = call['result'];
  final name = call['toolName'] ?? call['name'];
  var summary = preview is String
      ? String.fromCharCodes(preview.runes.take(160))
      : '';
  if (result is String &&
      const {
        'command',
        'run_command',
        'mcp:aliasagent/run_command',
      }.contains(name)) {
    final marker =
        (_timeoutMarker.firstMatch(result) ??
        _exitMarker.firstMatch(result))?[0];
    if (marker != null && !summary.contains(marker)) summary += '\n$marker';
  }
  return {
    ...Map.fromEntries(
      call.entries.where((entry) => !_detailFields.contains(entry.key)),
    ),
    'detailRef': sha256.convert(utf8.encode(encoded)).toString(),
    'detailMessageId': ?messageId,
    if (summary.isNotEmpty) 'resultPreview': summary,
    // Short results can carry a generated attachment ID even if the input is large.
    if (result is String && result.length <= 300) 'result': result,
  };
}

Map<String, dynamic> compactMessage(Map<String, dynamic> message) {
  final calls = message['toolCalls'];
  if (calls is! List) return message;
  return {
    ...message,
    'toolCalls': [
      for (final call in calls)
        if (call is Map<String, dynamic>)
          compactTool(call, messageId: message['id'] as String?)
        else
          call,
    ],
  };
}

Map<String, dynamic> compactSnapshot(
  Map<String, dynamic> data,
  String sessionId,
  String? memberId,
) => {
  ...Map.fromEntries(
    data.entries.where(
      (e) => !const {'system', 'messages', 'tools'}.contains(e.key),
    ),
  ),
  'detailSessionId': sessionId,
  'detailMemberId': ?memberId,
};

Map<String, dynamic> compactEvent(Map<String, dynamic> event) {
  final data = event['data'];
  if (data is! Map<String, dynamic>) return event;
  final body = switch (event['type']) {
    'tool.call' || 'tool.result' => compactTool(data),
    'assistant.message' => compactMessage(data),
    'context.snapshot' => compactSnapshot(
      data,
      event['sessionId'] as String,
      event['memberId'] as String?,
    ),
    _ => data,
  };
  return identical(body, data) ? event : {...event, 'data': body};
}

/// Resolve only saved assistant tool calls within the requested view. Match the
/// content version as well as the call id, which external agents can reuse.
Future<Map<String, dynamic>> readToolDetail({
  required String sessionId,
  required String callId,
  required String ref,
  required String? memberId,
  required String? messageId,
}) async {
  final db = await DatabaseService.database;
  final rows = await db.rawQuery(
    '''
    SELECT c.value AS activity FROM messages m,
      json_each(CASE WHEN json_valid(m.tool_calls) THEN m.tool_calls ELSE '[]' END) c
    WHERE m.session_id = ? AND m.role = 'assistant'
      AND ${memberId == null ? "m.visibility = 'public'" : "m.visibility = 'private-to-author' AND m.author = ?"}
      ${messageId == null ? '' : 'AND m.id = ?'}
      AND c.type = 'object' AND json_extract(c.value, '\$.id') = ?
    ORDER BY m.seq DESC
  ''',
    [sessionId, ?memberId, ?messageId, callId],
  );
  for (final row in rows) {
    final call = jsonDecode(row['activity'] as String) as Map<String, dynamic>;
    if (compactTool(call)['detailRef'] == ref) return call;
  }
  throw const JsonRpcException(
    JsonRpcErrorCode.invalidParams,
    '此视图中尚无该版本的工具详情，请稍后重试',
  );
}
