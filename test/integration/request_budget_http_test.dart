import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('request reserves match native HTTP serialization', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    final bodies = <Map<String, dynamic>>[];
    server.listen((request) async {
      bodies.add(
        jsonDecode(await utf8.decoder.bind(request).join())
            as Map<String, dynamic>,
      );
      request.response.headers.contentType = ContentType(
        'text',
        'event-stream',
      );
      request.response.write(
        'data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}\n\n'
        'data: {"type":"message_stop"}\n\n',
      );
      await request.response.close();
    });

    final bridge = SidecarBridge.instance;
    const handle = 'request-budget-http';
    await bridge.ensureContext(handle, defaultWorkspace: '.');
    const system = '只执行最新的决定。';
    const tools = '[{"name":"read_image","input_schema":{"type":"object"}}]';
    const messages = [
      {'role': 'user', 'content': '执行'},
    ];
    final expected = <String, int?>{
      'disabled': 4096,
      'adaptive': 16000,
      'summary': null,
    };
    for (final mode in expected.keys) {
      int? status;
      await bridge.sendMessage(
        handle: handle,
        apiKey: 'local-test',
        baseUrl: 'http://127.0.0.1:${server.port}',
        model: 'local-test',
        systemPrompt: system,
        messagesJson: jsonEncode(messages),
        toolsJson: tools,
        thinkingMode: mode,
        thinkingEffort: mode == 'adaptive' ? 'high' : '',
        onChunk: (_) {},
        onToolCall: (_) {},
        onDone: (code, _, _, _, _) => status = code,
      );
      expect(status, 0);
      final body = bodies.last;
      expect(body['thinking']['type'], mode == 'adaptive' ? mode : 'disabled');
      final fromWire = RequestBudget.estimate(
        contextWindow: 65536,
        thinkingMode: mode,
        systemPrompt: body['system'] as String,
        toolsJson: jsonEncode(body['tools']),
        messages: (body['messages'] as List).cast<Map<String, dynamic>>(),
      );
      final candidate = RequestBudget.estimate(
        contextWindow: 65536,
        thinkingMode: mode,
        systemPrompt: system,
        toolsJson: tools,
        messages: messages,
      );
      expect(fromWire.diagnostic, candidate.diagnostic);
      if (mode == 'summary') {
        expect(body, isNot(contains('max_tokens')));
        expect(fromWire.reservedOutputTokens, 3277);
      } else {
        expect(body['max_tokens'], expected[mode]);
        expect(fromWire.reservedOutputTokens, body['max_tokens']);
      }
    }
    expect(bodies, hasLength(3));
  });
}
