import 'dart:convert';

import 'package:crypto/crypto.dart';

typedef _Self = ({int offset, String pronoun, String name});

/// Member-scoped reading metadata for a canonical group summary.
final class SummaryPerspective {
  SummaryPerspective._(this.memberId, this.text, List<_Self> marks)
    : _marks = List.unmodifiable(marks);

  final String memberId;
  final String text;
  final List<_Self> _marks;

  // Pronouns used as the subject of the member's own actions.
  static const _secondPerson = {
    '你',
    '您',
    '妳',
    'you',
    'tu',
    'tú',
    'vous',
    'toi',
    'du',
    'usted',
    'vos',
    'você',
    'voi',
    'jij',
    'je',
    'u',
    'ni',
    'ty',
    'wy',
    'cię',
    'ciebie',
    'vy',
    'ты',
    'вы',
    'ти',
    'ви',
    'sen',
    'siz',
    'sinä',
    'te',
    'εσύ',
    'εσείς',
    'أنت',
    'أنتَ',
    'أنتِ',
    'אתה',
    'את',
    'तुम',
    'आप',
    'तू',
    'তুমি',
    'আপনি',
    'あなた',
    '君',
    'きみ',
    '貴方',
    '너',
    '당신',
    'bạn',
    'anda',
    'kamu',
    'awak',
    'คุณ',
    'เธอ',
    'ikaw',
    'kayo',
  };

  static bool _validPronoun(String value) =>
      value == 'Sie' ||
      value == 'Lei' ||
      _secondPerson.contains(value.toLowerCase());
  static String _marked(_Self mark) => '${mark.pronoun}[${mark.name}]';

  factory SummaryPerspective.fromParts({
    required String memberId,
    required String name,
    required List<dynamic> parts,
  }) {
    if (memberId.isEmpty || name.isEmpty || parts.isEmpty) {
      throw const FormatException('Missing summary member or parts');
    }
    final body = StringBuffer();
    final marks = <_Self>[];
    for (final part in parts) {
      if (part is String) {
        body.write(part);
        continue;
      }
      if (part is! Map || part.length != 1) {
        throw const FormatException('Invalid summary part');
      }
      final pronoun = part['self'];
      if (pronoun is! String || !_validPronoun(pronoun)) {
        throw const FormatException('Invalid summary self reference');
      }
      final mark = (offset: body.length, pronoun: pronoun, name: name);
      marks.add(mark);
      body.write(_marked(mark));
    }
    final text = body.toString();
    if (text.trim().isEmpty) {
      throw const FormatException('Empty summary text');
    }
    return SummaryPerspective._(memberId, text, marks);
  }

  String get actionText => typedParts.map((part) {
    return part is String ? part : (part as Map<String, String>)['self']!;
  }).join();

  /// String literals and structured self references in their original order.
  List<Object> get typedParts {
    final parts = <Object>[];
    var start = 0;
    for (final mark in _marks) {
      if (start < mark.offset) parts.add(text.substring(start, mark.offset));
      parts.add({'self': mark.pronoun});
      start = mark.offset + _marked(mark).length;
    }
    if (start < text.length || parts.isEmpty) parts.add(text.substring(start));
    return parts;
  }

  /// Offsets count UTF-16 code units, as do Dart String indexes.
  Map<String, Object> toJson() => {
    'version': 1,
    'memberId': memberId,
    'digest': _digest(),
    'marks': [
      for (final mark in _marks)
        {'offset': mark.offset, 'pronoun': mark.pronoun, 'name': mark.name},
    ],
  };

  String _digest() => sha256
      .convert(
        utf8.encode(
          jsonEncode([
            memberId,
            text,
            for (final mark in _marks) [mark.offset, mark.pronoun, mark.name],
          ]),
        ),
      )
      .toString();

  static SummaryPerspective? restore(
    String text,
    String memberId,
    Object? metadata,
  ) {
    if (metadata is! Map ||
        metadata['version'] != 1 ||
        memberId.isEmpty ||
        metadata['memberId'] != memberId) {
      return null;
    }
    final entries = metadata['marks'];
    if (entries is! List) return null;
    final marks = <_Self>[];
    var nextOffset = 0;
    for (final entry in entries) {
      if (entry is! Map) return null;
      final offset = entry['offset'];
      final pronoun = entry['pronoun'];
      final name = entry['name'];
      if (offset is! int ||
          offset < nextOffset ||
          offset >= text.length ||
          pronoun is! String ||
          !_validPronoun(pronoun) ||
          name is! String ||
          name.isEmpty) {
        return null;
      }
      final mark = (offset: offset, pronoun: pronoun, name: name);
      final expected = _marked(mark);
      if (!text.startsWith(expected, offset)) return null;
      nextOffset = offset + expected.length;
      marks.add(mark);
    }
    final candidate = SummaryPerspective._(memberId, text, marks);
    return metadata['digest'] == candidate._digest() ? candidate : null;
  }

  /// Keeps child wording and name snapshots, shifting only validated marks.
  static SummaryPerspective concatenate(
    String memberId,
    List<({String text, SummaryPerspective? perspective})> children, {
    String separator = '\n\n',
  }) {
    final body = StringBuffer();
    final marks = <_Self>[];
    for (var index = 0; index < children.length; index++) {
      if (index > 0) body.write(separator);
      final child = children[index];
      final perspective = child.perspective;
      if (perspective != null &&
          perspective.memberId == memberId &&
          perspective.text == child.text) {
        for (final mark in perspective._marks) {
          marks.add((
            offset: body.length + mark.offset,
            pronoun: mark.pronoun,
            name: mark.name,
          ));
        }
      }
      body.write(child.text);
    }
    return SummaryPerspective._(memberId, body.toString(), marks);
  }
}
