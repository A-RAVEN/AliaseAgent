import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/core_protocol.dart';
import 'package:alias_agent/core/management_method_help.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('每个注册方法随 CLI 离线提供可解析的参数、返回值与错误', () {
    expect(managementMethodHelp.keys.toSet(), kCoreRpcMethodNames.toSet());
    for (final method in kCoreRpcMethodNames) {
      final help = jsonDecode(jsonEncode(managementMethodHelp[method])) as Map;
      final params = help['parameters'] as Map;
      expect(params.keys, containsAll(help['required'] as List), reason: method);
      expect(params.keys, containsAll((help['paramsExample'] as Map).keys), reason: method);
      expect(help['resultExample'], isA<Map>(), reason: method);
      expect(help['errors'], isNotEmpty, reason: method);
    }
    expect(managementMethodHelp['group.view']!['required'], contains('memberId'));
    expect(managementMethodHelp['tool.detail']!['conditions'].toString(), contains('memberId'));
    expect(managementMethodHelp['core.shutdown']!['parameters'], isEmpty);
    stdout.writeln('已检查 ${managementMethodHelp.length} 个 RPC 的离线帮助及群成员条件参数。');
  });
}
