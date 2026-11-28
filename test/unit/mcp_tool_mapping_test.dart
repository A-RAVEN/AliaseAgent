// `tools/list` → 工具定义的纯函数翻译（change `add-mcp-client` 任务 3.1，先红后绿）。
//
// 覆盖哪几件事（每条都能在实现坏掉时变红）：
//   ① 合法短名直接拼成 `mcp__<server>__<raw>`；
//   ② 含点号的名字被归一化并加 12 位十六进制后缀，**原始名仍保存在映射里**；
//   ③ 120 字符 / 含中文与空格的名字 ⇒ 公开名总长 ≤128 且同一输入两次相同；
//   ④ 同一服务器内两个原始名归一化后撞名、或响应里重复原始名 ⇒ 整代拒绝并点名两项；
//   ⑤ 描述首行是 `MCP tool "<raw>" from server "<server>"`，随后是外部工具告知段
//      （external / no sandbox / no approval / cannot be undone），最后是服务端描述原文；
//   ⑥ `input_schema` 与服务端 `inputSchema` 逐字段相等（嵌套对象/数组/枚举/required 不改写）；
//   ⑦ `inputSchema` 不是对象 ⇒ 该工具被跳过并留下点名日志（不编造 schema）；
//   ⑧ HTTP 传输下带 `x-mcp-header` 的工具定义被拒绝并记日志；stdio 忽略该注解。
//
// SHA-256 用已知测试向量核对（`abc` 的摘要），否则"12 位哈希"是否真的可分辨无从证明。
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/services/mcp/mcp_tools.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 工具映射] $label: $value');
}

List<String> _captureLogs(void Function() body) {
  final captured = <String>[];
  final original = debugPrint;
  debugPrint = (String? message, {int? wrapWidth}) {
    if (message != null) captured.add(message);
  };
  try {
    body();
  } finally {
    debugPrint = original;
  }
  return captured;
}

Map<String, dynamic> _tool(String name, {Map<String, dynamic>? schema}) =>
    <String, dynamic>{
      'name': name,
      'description': 'server description for $name',
      'inputSchema': schema ??
          <String, dynamic>{
            'type': 'object',
            'properties': <String, dynamic>{},
            'required': <String>[],
          },
    };

void main() {
  test('SHA-256 已知向量（哈希后缀的前提）', () {
    // ignore: avoid_print
    print('[mcp 工具映射] sha256("abc") = ${mcpSha256Hex('abc')}');
    expect(mcpSha256Hex('abc'),
        'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(mcpSha256Hex(''), 'e3b0c44298fc1c149afbf4c8996fb924'
        '27ae41e4649b934ca495991b7852b855');
  });

  test('① 短名直接拼', () {
    final set = McpToolSet.fromTools(
      server: 'fixture',
      tools: [_tool('echo')],
      transport: McpTransportKind.stdio,
    );
    _obs('公开名', set.tools.single.publicName);
    expect(set.tools.single.publicName, 'mcp__fixture__echo');
    expect(set.tools.single.rawName, 'echo');
    expect(set.byPublicName['mcp__fixture__echo']!.rawName, 'echo');
  });

  test('② 含点号 ⇒ 归一化 + 12 位十六进制后缀，原始名仍可路由', () {
    final set = McpToolSet.fromTools(
      server: 'fixture',
      tools: [_tool('admin.tools.list')],
      transport: McpTransportKind.stdio,
    );
    final spec = set.tools.single;
    _obs('公开名', spec.publicName);
    expect(spec.publicName, startsWith('mcp__fixture__admin_tools_list__h'));
    final suffix = spec.publicName.split('__h').last;
    expect(RegExp(r'^[0-9a-f]{12}$').hasMatch(suffix), isTrue,
        reason: '后缀必须是 12 位十六进制（实际 "$suffix"）');
    expect(spec.rawName, 'admin.tools.list',
        reason: '映射里必须保存原始名（tools/call 只发原始名）');
  });

  test('③ 超长 / 中文 / 空格 ⇒ 总长 ≤128 且稳定', () {
    for (final raw in <String>[
      'x' * 120,
      '工具 名字.with space',
      'a',
    ]) {
      final first = mcpPublicToolName('fixture', raw);
      final second = mcpPublicToolName('fixture', raw);
      _obs('原长 ${raw.length} 的公开名（${first.length}）', first);
      expect(first.length, lessThanOrEqualTo(128),
          reason: '端点工具名硬限 128（Docs/AnthropicAPIDoc.md）');
      expect(second, first, reason: '同一输入两次必须相同（稳定）');
      expect(first, startsWith('mcp__fixture__'));
    }
  });

  test('④ 重复原始名 ⇒ 整代拒绝并点名两项', () {
    late Object? thrown;
    final logs = _captureLogs(() {
      try {
        McpToolSet.fromTools(
          server: 'fixture',
          tools: [_tool('dup'), _tool('dup')],
          transport: McpTransportKind.stdio,
        );
      } catch (e) {
        thrown = e;
      }
    });
    _obs('重复原始名的失败', thrown);
    expect(thrown, isA<McpToolSetConflict>());
    final reason = thrown.toString();
    expect(reason, contains('dup'));
    expect(reason, contains('fixture'));
    expect(logs.join('\n'), contains('dup'));
  });

  test('④ 归一化撞名 ⇒ 整代拒绝并点名两项', () {
    // 构造真实撞名：第二个原始名正好等于第一个的公开名去掉 mcp__server__ 前缀
    // （全是合法字符，走"直接拼"分支），于是两者得到同一个公开名。
    final first = mcpPublicToolName('fixture', 'admin.tools.list');
    final colliding = first.substring('mcp__fixture__'.length);
    _obs('撞名对', ['admin.tools.list', colliding]);
    late Object? thrown;
    try {
      McpToolSet.fromTools(
        server: 'fixture',
        tools: [_tool('admin.tools.list'), _tool(colliding)],
        transport: McpTransportKind.stdio,
      );
    } catch (e) {
      thrown = e;
    }
    _obs('撞名的失败', thrown);
    expect(thrown, isA<McpToolSetConflict>());
    expect(thrown.toString(), contains('admin.tools.list'));
    expect(thrown.toString(), contains(colliding));
  });

  test('⑤ 描述：首行固定 + 告知段 + 服务端描述原文', () {
    final set = McpToolSet.fromTools(
      server: 'fixture',
      tools: [_tool('echo')],
      transport: McpTransportKind.stdio,
    );
    final description = set.tools.single.definition['description'] as String;
    _obs('描述全文', description);
    expect(description.split('\n').first,
        'MCP tool "echo" from server "fixture"');
    for (final anchor in const [
      'external MCP server',
      'no sandbox',
      'no approval',
      'cannot be undone',
      'not verified',
    ]) {
      expect(description, contains(anchor), reason: '告知段缺少 "$anchor"');
    }
    expect(description, contains('server description for echo'));

    // 服务端没给 description ⇒ 不写该段（但首行与告知段仍在）
    final noDesc = McpToolSet.fromTools(
      server: 'fixture',
      tools: [
        <String, dynamic>{
          'name': 'bare',
          'inputSchema': <String, dynamic>{'type': 'object'},
        }
      ],
      transport: McpTransportKind.stdio,
    );
    final bare = noDesc.tools.single.definition['description'] as String;
    _obs('无服务端描述时的全文', bare);
    expect(bare.split('\n').first, 'MCP tool "bare" from server "fixture"');
    expect(bare, contains('external MCP server'));
    expect(bare, isNot(contains('server description for')));
  });

  test('⑥ input_schema 逐字段透传（嵌套对象/数组/枚举/required）', () {
    final schema = <String, dynamic>{
      'type': 'object',
      'properties': <String, dynamic>{
        'path': <String, dynamic>{
          'type': 'string',
          'enum': <String>['a', 'b'],
        },
        'options': <String, dynamic>{
          'type': 'object',
          'properties': <String, dynamic>{
            'flags': <String, dynamic>{
              'type': 'array',
              'items': <String, dynamic>{'type': 'boolean'},
            },
          },
          'required': <String>['flags'],
        },
      },
      'required': <String>['path'],
      'additionalProperties': false,
    };
    final set = McpToolSet.fromTools(
      server: 'fixture',
      tools: [_tool('complex', schema: schema)],
      transport: McpTransportKind.stdio,
    );
    final sent = set.tools.single.definition['input_schema'];
    _obs('透传后的 input_schema', sent);
    expect(sent, equals(schema),
        reason: '只允许 inputSchema → input_schema 的键名翻译，内容不改写');
  });

  test('⑦ inputSchema 不是对象 ⇒ 跳过并留点名日志', () {
    late McpToolSet set;
    final logs = _captureLogs(() {
      set = McpToolSet.fromTools(
        server: 'fixture',
        tools: [
          <String, dynamic>{'name': 'broken', 'inputSchema': 'nope'},
          _tool('ok'),
        ],
        transport: McpTransportKind.stdio,
      );
    });
    _obs('保留的工具', set.tools.map((t) => t.publicName).toList());
    _obs('跳过的原因', set.skipped);
    _obs('日志', logs);
    expect(set.tools.map((t) => t.rawName), ['ok']);
    expect(set.skipped.join('\n'), contains('broken'));
    expect(set.skipped.join('\n'), contains('inputSchema'));
    expect(logs.join('\n'), contains('broken'));
  });

  test('⑧ HTTP 下带 x-mcp-header 的工具被排除，stdio 忽略', () {
    final annotated = <String, dynamic>{
      'type': 'object',
      'properties': <String, dynamic>{
        'path': <String, dynamic>{
          'type': 'string',
          'x-mcp-header': 'Path',
        },
      },
    };
    late McpToolSet http;
    final logs = _captureLogs(() {
      http = McpToolSet.fromTools(
        server: 'remote',
        tools: [_tool('annotated', schema: annotated), _tool('plain')],
        transport: McpTransportKind.streamableHttp,
      );
    });
    _obs('HTTP 保留的工具', http.tools.map((t) => t.rawName).toList());
    _obs('HTTP 跳过的原因', http.skipped);
    _obs('日志', logs);
    expect(http.tools.map((t) => t.rawName), ['plain']);
    expect(http.skipped.join('\n'), contains('x-mcp-header'));
    expect(logs.join('\n'), contains('x-mcp-header'));

    final stdio = McpToolSet.fromTools(
      server: 'remote',
      tools: [_tool('annotated', schema: annotated)],
      transport: McpTransportKind.stdio,
    );
    _obs('stdio 保留的工具', stdio.tools.map((t) => t.rawName).toList());
    expect(stdio.tools.map((t) => t.rawName), ['annotated'],
        reason: 'stdio 传输允许忽略该注解');
  });

  test('集合按 (server, raw) 排序（请求前缀稳定）', () {
    final set = McpToolSet.fromTools(
      server: 'fixture',
      tools: [_tool('zeta'), _tool('alpha'), _tool('beta')],
      transport: McpTransportKind.stdio,
    );
    _obs('排序后', set.tools.map((t) => t.rawName).toList());
    expect(set.tools.map((t) => t.rawName), ['alpha', 'beta', 'zeta']);
  });
}
