import 'dart:convert';

import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:flutter_test/flutter_test.dart';

String expectQualityReply(String? reply, String messagesJson) {
  if (reply == null || reply.trim().isEmpty || reply.startsWith('Error:')) {
    fail(
      'Expected a successful model reply. Received: ${reply ?? "(missing)"}',
    );
  }
  expectQualityMainRequest(messagesJson);
  return reply;
}

void expectQualityMainRequest(
  String? messagesJson, {
  Iterable<int?> completionCodes = const [],
  int? level,
  String label = 'quality continuation',
}) {
  for (final code in completionCodes) {
    expect(code, 0, reason: '$label unsuccessful model request');
  }
  if (messagesJson == null || messagesJson.isEmpty) {
    fail('$label missing main request');
  }
  final messages = jsonDecode(messagesJson) as List;
  expect(messages, isNotEmpty, reason: '$label empty main request');
  if (level == null) return;
  final blocks = messages
      .expand((message) => message['content'] as List)
      .where((block) => block['type'] == 'text')
      .map((block) => block['text'] as String);
  expect(
    blocks.any((text) => text.startsWith(kSummaryMarker)),
    level == 1,
    reason: '$label expected projection level $level (L1 marker)',
  );
  expect(
    blocks.any((text) => text.startsWith(kLevel2SummaryMarker)),
    level == 2,
    reason: '$label expected projection level $level (L2 marker)',
  );
  expect(
    blocks.any((text) => text.startsWith('历史审批 ARCHIVE-ORIGINAL-12')),
    level == 0,
    reason: '$label expected projection level $level (raw history)',
  );
}

void expectQualityArtifact(String? content) {
  expect(
    content,
    'retry=7',
    reason: 'Missing or incorrect continuation artifact',
  );
}
