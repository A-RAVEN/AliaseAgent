import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:flutter_test/flutter_test.dart';

/// Run with ALIASAGENT_CODEX_TEST_EXE set to an installed codex.exe. All model
/// requests go to the loopback Responses fixture using an isolated CODEX_HOME.
void main() {
  final executable = Platform.environment['ALIASAGENT_CODEX_TEST_EXE'];
  test(
    'installed Codex delivers live group notices as developer context',
    () async {
      final home = await Directory.systemTemp.createTemp('group_notice_codex_');
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final requests = <Map>[];
      server.listen((request) async {
        if (request.method != 'POST' ||
            !request.uri.path.endsWith('/responses')) {
          request.response.statusCode = 404;
          await request.response.close();
          return;
        }
        requests.add(
          jsonDecode(await utf8.decoder.bind(request).join()) as Map,
        );
        final id = requests.length.toString();
        final item = {
          'type': 'message',
          'id': 'msg-$id',
          'role': 'assistant',
          'content': [
            {'type': 'output_text', 'text': 'ok'},
          ],
        };
        final response = request.response;
        response.headers.contentType = ContentType('text', 'event-stream');
        for (final event in [
          {
            'type': 'response.created',
            'response': {'id': id},
          },
          {
            'type': 'response.output_item.done',
            'output_index': 0,
            'item': item,
          },
          {
            'type': 'response.completed',
            'response': {
              'id': id,
              'output': [item],
              'status': 'completed',
              'usage': {
                'input_tokens': 10,
                'output_tokens': 1,
                'total_tokens': 11,
              },
            },
          },
        ]) {
          response.write(
            'event: ${event['type']}\ndata: ${jsonEncode(event)}\n\n',
          );
        }
        await response.close();
      });
      await File('${home.path}/config.toml').writeAsString('''
model = "gpt-5.4"
model_provider = "local_capture"
[model_providers.local_capture]
name = "Loopback Responses fixture"
base_url = "http://127.0.0.1:${server.port}/v1"
env_key = "LOCAL_CAPTURE_TOKEN"
wire_api = "responses"
supports_websockets = false
''');
      final process = await Process.start(
        executable!,
        ['app-server'],
        workingDirectory: Directory.systemTemp.path,
        includeParentEnvironment: false,
        environment: {
          for (final key in [
            'SystemRoot',
            'Path',
            'TEMP',
            'TMP',
            'ComSpec',
            'USERPROFILE',
            'LOCALAPPDATA',
            'APPDATA',
          ])
            key: ?Platform.environment[key],
          'CODEX_HOME': home.path,
          'LOCAL_CAPTURE_TOKEN': 'local-fixture-only',
          'HTTP_PROXY': 'http://127.0.0.1:1',
          'HTTPS_PROXY': 'http://127.0.0.1:1',
          'NO_PROXY': '127.0.0.1,localhost',
        },
      );
      const timeout = Duration(seconds: 15);
      final client = AppServerClient.attach(
        process,
        label: 'loopback Codex',
        startupTimeout: timeout,
      );
      addTearDown(() async {
        await client.closeInput();
        try {
          await process.exitCode.timeout(timeout);
        } on TimeoutException {
          process.kill();
          await process.exitCode;
        }
        client.dispose();
        await server.close(force: true);
        // Windows can briefly retain handles after the process has exited.
        for (var attempt = 0; ; attempt++) {
          try {
            await home.delete(recursive: true);
            break;
          } on FileSystemException {
            if (attempt == 20) rethrow;
            await Future<void>.delayed(const Duration(milliseconds: 200));
          }
        }
      });
      await client.handshake();
      String? current;
      final adapter = CodexAdapter(
        client: client,
        label: 'local',
        groupAnnouncement: () async => current,
        memberName: 'Chair',
      );
      final thread = await adapter.startThread(
        model: 'gpt-5.4',
        cwd: Directory.systemTemp.path,
        developerInstructions: 'Static private persona.',
      );
      for (final notice in ['notice-A', 'notice-B', null]) {
        current = notice;
        final completed = client.notifications
            .firstWhere((n) => n['method'] == 'turn/completed')
            .timeout(timeout);
        await adapter.startTurn(
          threadId: thread,
          text: 'Report the current announcement.',
        );
        expect((await completed)['params']['turn']['status'], 'completed');
        final input = requests.last['input'] as List;
        final developerTexts = [
          for (final msg in input.whereType<Map>())
            if (msg['role'] == 'developer')
              for (final part in msg['content']) part['text'] as String,
        ];
        expect(developerTexts, contains('Static private persona.'));
        final latest = developerTexts.lastWhere(
          (text) => text.contains('<aliasagent_group_announcement>'),
        );
        expect(latest, contains(notice ?? '此前群公告的要求均已撤销'));
        if (notice != 'notice-A') expect(latest, isNot(contains('notice-A')));
        if (notice == null) expect(latest, isNot(contains('notice-B')));
        expect(input.last['role'], 'user');
      }
      expect(requests, hasLength(3));
    },
    skip: executable == null
        ? 'Set ALIASAGENT_CODEX_TEST_EXE to run the installed executable against loopback.'
        : false,
    timeout: const Timeout(Duration(seconds: 90)),
  );
}
