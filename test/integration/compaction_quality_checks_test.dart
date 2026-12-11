import 'dart:convert';

import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:flutter_test/flutter_test.dart';

import 'helpers/compaction_quality_checks.dart';

void main() {
  final raw = jsonEncode([
    {
      'role': 'user',
      'content': [
        {'type': 'text', 'text': '历史审批 ARCHIVE-ORIGINAL-12'},
      ],
    },
  ]);

  test(
    'local capacity rejection fails instead of treating it as unavailable',
    () {
      expect(
        () => expectQualityReply('Error: local request budget exceeded', ''),
        throwsA(isA<TestFailure>()),
      );
    },
  );

  for (final failure in [
    'HTTP 400 invalid request body',
    'HTTP 400 context length exceeded',
  ]) {
    test('reachable provider rejects request with $failure', () {
      expect(
        () => expectQualityReply('Error: $failure', raw),
        throwsA(isA<TestFailure>()),
      );
      expect(
        () => expectQualityMainRequest(raw, completionCodes: [400], level: 0),
        throwsA(isA<TestFailure>()),
      );
    });
  }

  test('successful-looking reply without a main request fails', () {
    expect(() => expectQualityReply('Done', ''), throwsA(isA<TestFailure>()));
    expect(() => expectQualityMainRequest(null), throwsA(isA<TestFailure>()));
  });

  test('wrong outbound history projection fails', () {
    final level1 = jsonEncode([
      {
        'role': 'user',
        'content': [
          {'type': 'text', 'text': '$kSummaryMarker\nCurrent approval'},
        ],
      },
    ]);
    expect(() => expectQualityMainRequest(level1, level: 1), returnsNormally);
    expect(
      () => expectQualityMainRequest(level1, level: 2),
      throwsA(isA<TestFailure>()),
    );
  });

  test('missing continuation artifact fails', () {
    expect(() => expectQualityArtifact(null), throwsA(isA<TestFailure>()));
    expect(() => expectQualityArtifact('retry=7'), returnsNormally);
  });
}
