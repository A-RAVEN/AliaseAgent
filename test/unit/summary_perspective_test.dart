import 'dart:convert';

import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('renders only typed references and restores UTF-16 positions', () {
    final summary = SummaryPerspective.fromParts(
      memberId: 'member',
      name: '小[林]🐈',
      parts: [
        '🐞 原话 你[小[林]🐈]。',
        {'self': '你'},
        '认领。',
        {'self': 'You'},
        ' edited it. ',
        {'self': 'あなた'},
      ],
    );
    expect(
      summary.text,
      '🐞 原话 你[小[林]🐈]。你[小[林]🐈]认领。You[小[林]🐈] edited it. あなた[小[林]🐈]',
    );
    final metadata = jsonDecode(jsonEncode(summary.toJson()));
    final restored = SummaryPerspective.restore(
      summary.text,
      'member',
      metadata,
    );
    expect(restored?.typedParts, summary.typedParts);
    expect(restored?.actionText, '🐞 原话 你[小[林]🐈]。你认领。You edited it. あなた');
    expect(SummaryPerspective.restore(summary.text, 'other', metadata), isNull);
    expect(
      SummaryPerspective.restore(
        summary.text.replaceFirst('原话', '转述'),
        'member',
        metadata,
      ),
      isNull,
    );
    final marks = (metadata as Map)['marks'] as List;
    // This points to the same marker text in a quotation.
    (marks.first as Map)['offset'] = summary.text.indexOf('你[');
    expect(
      SummaryPerspective.restore(summary.text, 'member', metadata),
      isNull,
    );
  });

  test('concatenates snapshots and leaves legacy and foreign text literal', () {
    final original = SummaryPerspective.fromParts(
      memberId: 'one',
      name: 'Old',
      parts: [
        {'self': 'You'},
      ],
    );
    final renamed = SummaryPerspective.fromParts(
      memberId: 'one',
      name: 'New',
      parts: [
        {'self': 'you'},
      ],
    );
    final combined = SummaryPerspective.concatenate('one', [
      (text: original.text, perspective: original),
      (text: 'legacy You[Old]', perspective: null),
      (text: renamed.text, perspective: renamed),
    ], separator: ' 🐾 ');
    final parent = SummaryPerspective.concatenate('one', [
      (text: 'prefix', perspective: null),
      (text: combined.text, perspective: combined),
      (text: 'changed ${original.text}', perspective: original),
    ]);
    expect(
      parent.text,
      'prefix\n\nYou[Old] 🐾 legacy You[Old] 🐾 you[New]\n\nchanged You[Old]',
    );
    expect(
      parent.actionText,
      'prefix\n\nYou 🐾 legacy You[Old] 🐾 you\n\nchanged You[Old]',
    );
    expect(
      SummaryPerspective.restore(
        parent.text,
        'one',
        parent.toJson(),
      )?.actionText,
      parent.actionText,
    );
    expect(
      SummaryPerspective.concatenate('two', [
        (text: original.text, perspective: original),
      ]).actionText,
      original.text,
    );
  });

  test('rejects malformed generated parts', () {
    for (final parts in [
      [],
      [' '],
      [
        {'self': '你们'},
      ],
      [
        {'self': 'sie'},
      ],
      [
        {'self': 'you[Name]'},
      ],
      [
        {'self': 'you\n'},
      ],
      [
        {'self': 'you', 'name': 'invented'},
      ],
      [
        {'literal': 'text'},
      ],
      [null],
    ]) {
      expect(
        () => SummaryPerspective.fromParts(
          memberId: 'one',
          name: 'name',
          parts: parts,
        ),
        throwsFormatException,
      );
    }
  });
}
