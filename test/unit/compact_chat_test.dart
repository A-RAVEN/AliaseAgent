import 'dart:convert';

import 'package:alias_agent/core/compact_chat.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('长命令的直播与历史共享版本，折叠时保留终态标记', () {
    final output = '滚动输出\n' * 2000;
    final call = {
      'id': 'x',
      'toolName': 'run_command',
      'result': '$output[exit code: 2]',
      'resultPreview': '开头',
    };
    final history = compactMessage({
      'id': 'm1',
      'toolCalls': [call],
    });
    final event = compactEvent({
      'sessionId': 's1',
      'type': 'tool.result',
      'data': call,
    });
    final wire = event['data'];
    expect(wire['resultPreview'], contains('[exit code: 2]'));
    expect(history['toolCalls'].single['detailRef'], wire['detailRef']);
    expect(history['toolCalls'].single['detailMessageId'], 'm1');
    expect(jsonEncode(event), isNot(contains(output)));
    expect(call['result'], endsWith('[exit code: 2]'));
  });

  test('紧凑快照保留时间与成员归属，大正文按需读取', () {
    final result = compactEvent({
      'type': 'context.snapshot',
      'sessionId': 'group',
      'memberId': 'owner',
      'data': <String, dynamic>{
        'capturedAt': 't',
        'messages': ['private'],
        'tools': 'raw',
        'system': 'instructions',
      },
    });
    expect(result['data'], {
      'capturedAt': 't',
      'detailSessionId': 'group',
      'detailMemberId': 'owner',
    });
  });
}
