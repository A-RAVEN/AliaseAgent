// `tools/call` 结果块 → 工具结果的纯函数映射（change `add-mcp-client` 任务 4.1，先红后绿）。
//
// 覆盖哪几件事（每条都能在实现坏掉时变红）：
//   ① 多个 text 块按顺序拼接；
//   ② image / audio 块 ⇒ 含类型、mimeType、base64 字节数与「本版不转发」字样的占位行；
//   ③ resource_link ⇒ 含 name 与 uri；
//   ④ resource 带 text ⇒ 原文 + 嵌入资源标识；只有 blob ⇒ 可见占位行；
//   ⑤ 未知 type ⇒ 占位行（不静默丢）；
//   ⑥ isError:true ⇒ {ok:false, error:<映射文本>}；
//   ⑦ structuredContent 在 content 为空时变成 JSON 文本；
//   ⑧ JSON-RPC 错误 ⇒ 文本含 code 与 message；
//   ⑨ 超时 ⇒ 文本含实际毫秒数与工具名；
//   ⑩ resultType: input_required ⇒ 明确失败（含 unsupported），不产出 inputResponses。
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/mcp/mcp_result.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[mcp 结果] $label: $value');
}

void main() {
  test('① 多个 text 块按顺序拼接', () {
    final out = mapMcpCallResult(server: 's', raw: 'echo', result: {
      'content': [
        {'type': 'text', 'text': 'first'},
        {'type': 'text', 'text': 'second'},
      ],
    });
    _obs('拼接结果', out);
    expect(out['ok'], isTrue);
    expect(out['content'], 'first\n\nsecond');
  });

  test('② image / audio ⇒ 可见占位（类型 + mimeType + base64 字节数 + 不转发）', () {
    final image = mapMcpCallResult(server: 's', raw: 'shot', result: {
      'content': [
        {'type': 'image', 'mimeType': 'image/png', 'data': 'AAAABBBBCCCC'},
        {'type': 'text', 'text': 'after'},
      ],
    });
    _obs('image 结果', image['content']);
    final imageText = image['content'] as String;
    expect(imageText, contains('image'));
    expect(imageText, contains('image/png'));
    expect(imageText, contains('12'), reason: '要写出 base64 字节数（12 个字符）');
    expect(imageText.toLowerCase(), contains('not forward'));
    expect(imageText, contains('after'));

    final audio = mapMcpCallResult(server: 's', raw: 'say', result: {
      'content': [
        {'type': 'audio', 'mimeType': 'audio/wav', 'data': 'AAAAAA'},
      ],
    });
    _obs('audio 结果', audio['content']);
    final audioText = audio['content'] as String;
    expect(audioText, contains('audio'));
    expect(audioText, contains('audio/wav'));
    expect(audioText, contains('6'));
    expect(audioText, isNotEmpty);
    expect(audioText, isNot(isEmpty));
  });

  test('③ resource_link ⇒ 含 name 与 uri', () {
    final out = mapMcpCallResult(server: 's', raw: 'link', result: {
      'content': [
        {
          'type': 'resource_link',
          'uri': 'file:///tmp/report.pdf',
          'name': 'report',
          'mimeType': 'application/pdf',
        },
      ],
    });
    _obs('resource_link 结果', out['content']);
    final text = out['content'] as String;
    expect(text, contains('report'));
    expect(text, contains('file:///tmp/report.pdf'));
  });

  test('④ resource 带 text ⇒ 原文 + 标识；只有 blob ⇒ 占位行', () {
    final withText = mapMcpCallResult(server: 's', raw: 'read', result: {
      'content': [
        {
          'type': 'resource',
          'resource': {
            'uri': 'file:///tmp/a.txt',
            'mimeType': 'text/plain',
            'text': 'RESOURCE-BODY',
          },
        },
      ],
    });
    _obs('resource(text) 结果', withText['content']);
    final text = withText['content'] as String;
    expect(text, contains('RESOURCE-BODY'));
    expect(text, contains('file:///tmp/a.txt'));

    final blob = mapMcpCallResult(server: 's', raw: 'read', result: {
      'content': [
        {
          'type': 'resource',
          'resource': {
            'uri': 'file:///tmp/b.png',
            'mimeType': 'image/png',
            'blob': 'QUJDREVG',
          },
        },
      ],
    });
    _obs('resource(blob) 结果', blob['content']);
    final blobText = blob['content'] as String;
    expect(blobText, contains('embedded resource'));
    expect(blobText, contains('image/png'));
    expect(blobText, contains('8'));
  });

  test('⑤ 未知 type ⇒ 占位行（不静默丢）', () {
    final out = mapMcpCallResult(server: 's', raw: 'x', result: {
      'content': [
        {'type': 'hologram', 'payload': 'zzz'},
      ],
    });
    _obs('未知块结果', out['content']);
    final text = out['content'] as String;
    expect(text, contains('unsupported content type'));
    expect(text, contains('hologram'));
  });

  test('⑥ isError:true ⇒ ok:false，错误文本是映射后的内容', () {
    final out = mapMcpCallResult(server: 's', raw: 'echo', result: {
      'content': [
        {'type': 'text', 'text': 'invalid date'},
      ],
      'isError': true,
    });
    _obs('isError 结果', out);
    expect(out['ok'], isFalse);
    expect(out['error'], contains('invalid date'));
    expect(out.containsKey('content'), isFalse);
  });

  test('⑦ structuredContent 在 content 为空时变成 JSON 文本', () {
    final out = mapMcpCallResult(server: 's', raw: 'calc', result: {
      'content': <Object>[],
      'structuredContent': {'sum': 42, 'items': ['a', 'b']},
    });
    _obs('structuredContent 结果', out);
    expect(out['ok'], isTrue);
    expect(out['content'], contains('"sum":42'));
    expect(out['content'], contains('"items"'));
  });

  test('⑧ JSON-RPC 错误 ⇒ 文本含 code 与 message', () {
    final text = mapMcpProtocolError(
        server: 's', code: -32602, message: 'Unknown tool: x');
    _obs('协议错误文本', text);
    expect(text, contains('-32602'));
    expect(text, contains('Unknown tool: x'));
    expect(text, contains('s'));
  });

  test('⑨ 超时 ⇒ 文本含实际毫秒数与工具名', () {
    final text = mcpCallTimeoutMessage(
        server: 's', raw: 'slow.tool', timeoutMs: 1234);
    _obs('超时文本', text);
    expect(text, contains('1234'));
    expect(text, contains('slow.tool'));
    expect(text, contains('timed out'));
  });

  test('⑩ input_required ⇒ 明确失败且不产出 inputResponses', () {
    final out = mapMcpCallResult(server: 's', raw: 'needs.input', result: {
      'resultType': 'input_required',
      'inputRequests': [
        {'id': 'r1', 'prompt': 'your name?'}
      ],
      'requestState': 'state-1',
    });
    _obs('input_required 结果', out);
    expect(out['ok'], isFalse);
    expect((out['error'] as String).toLowerCase(),
        contains('unsupported'));
    expect(out.containsKey('inputResponses'), isFalse);
    expect(out.containsKey('requestState'), isFalse);
  });
}
