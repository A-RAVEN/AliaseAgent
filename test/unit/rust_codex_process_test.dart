import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/host_execution.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/codex_locator.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'single-chat manager uses Rust process and retains the existing adapter',
    () async {
      final wire = _Wire();
      addTearDown(wire.host.disconnect);
      final manager = _manager();
      final pending = manager.ensureStarted(
        workspace: Directory.systemTemp.path,
        extraArguments: ['-c', 'fixture=true'],
        environment: {'CODEX_HOME': Directory.systemTemp.path},
      );
      final start = await wire.next();
      expect(start['action'], 'start');
      expect(start['payload'], containsPair('operation', 'codex.appServer'));
      final launch = (start['payload'] as Map)['arguments'] as Map;
      expect(launch['executable'], Platform.resolvedExecutable);
      expect(launch['workspace'], Directory.systemTemp.path);
      expect(
        launch['arguments'],
        containsAllInOrder(['app-server', '-c', 'fixture=true']),
      );
      expect(
        launch['environment'],
        containsPair('CODEX_HOME', Directory.systemTemp.path),
      );

      wire.reply({'kind': 'started', 'pid': 1234});
      final client = await pending;
      final adapter = CodexAdapter(client: client, label: 'fixture');
      final resumed = adapter.resumeThread(
        threadId: 'persisted-thread',
        model: 'fixture',
        cwd: Directory.systemTemp.path,
        developerInstructions: 'fixture only',
      );
      // The host already completed initialize/initialized before emitting started.
      final resume = await wire.rpc('thread/resume');
      wire.message({
        'id': resume['id'],
        'result': {
          'thread': {'id': 'persisted-thread'},
        },
      });
      expect(await resumed, 'persisted-thread');

      final observed = client.notifications.first;
      final turn = adapter.startTurn(
        threadId: 'persisted-thread',
        text: 'synthetic',
      );
      final turnStart = await wire.rpc('turn/start');
      final note = jsonEncode({
        'method': 'item/agentMessage/delta',
        'params': {'turnId': 'fixture-turn', 'delta': '原消息'},
      });
      final bytes = utf8.encode(note);
      final cut = bytes.indexOf(0xe5) + 1;
      wire.reply({
        'kind': 'messageChunk',
        'data': base64Encode(bytes.sublist(0, cut)),
        'last': false,
      });
      wire.reply({
        'kind': 'messageChunk',
        'data': base64Encode(bytes.sublist(cut)),
        'last': true,
      });
      wire.message({
        'id': turnStart['id'],
        'result': {
          'turn': {'id': 'fixture-turn'},
        },
      });
      expect(await turn, 'fixture-turn');
      expect((await observed)['params'], containsPair('delta', '原消息'));

      final interruption = adapter.interruptTurn(
        threadId: 'persisted-thread',
        turnId: 'fixture-turn',
      );
      final interrupt = await wire.rpc('turn/interrupt');
      wire.message({'id': interrupt['id'], 'result': <String, dynamic>{}});
      await interruption;
      final stopping = manager.dispose();
      expect((await wire.next())['action'], 'closeInput');
      wire.reply({'kind': 'exit', 'exitCode': 0});
      wire.reply({'kind': 'complete'});
      await stopping;
      expect(await client.exitCode, 0);
    },
  );

  test(
    'cancelling before Rust reports ready waits for the owned process',
    () async {
      final wire = _Wire();
      addTearDown(wire.host.disconnect);
      final manager = _manager();
      final startup = manager.ensureStarted(
        workspace: Directory.systemTemp.path,
      );
      final failed = expectLater(
        startup,
        throwsA(isA<ExternalStartupException>()),
      );
      expect((await wire.next())['action'], 'start');
      final cancellation = manager.forceKill();
      expect((await wire.next())['action'], 'cancel');
      wire.reply({'kind': 'exit', 'exitCode': 1});
      wire.reply({'kind': 'complete'});
      await cancellation;
      await failed;
      expect(manager.isRunning, isFalse);
      await manager.dispose();
    },
  );
}

AppServerProcessManager _manager() => AppServerProcessManager(
  label: 'fixture',
  providerName: 'fixture-codex',
  provider: const ProviderConfig(apiKey: '', baseUrl: '', kind: 'codex'),
  locatorFactory: _Locator.new,
)..preferRustForSingleChat();

class _Locator extends CodexLocator {
  _Locator() : super(providerName: 'fixture-codex');

  @override
  Future<CodexExecutable> locate({String? installedPath}) async =>
      CodexExecutable(
        path: Platform.resolvedExecutable,
        source: 'fixture',
        version: 'test',
      );
}

class _Wire {
  _Wire() {
    host = HostExecution('fixture', _requests.add);
    HostExecution.active = host;
  }

  final _requests = StreamController<Map<String, Object>>();
  late final _reader = StreamIterator(_requests.stream);
  late final HostExecution host;
  late String _run;
  int _sequence = 0;

  Future<Map<String, Object>> next() async {
    while (await _reader.moveNext().timeout(const Duration(seconds: 3))) {
      final request = _reader.current;
      if (request['action'] == 'ack') continue;
      _run = request['run'] as String;
      return request;
    }
    throw StateError('No more fixture commands');
  }

  Future<Map<String, dynamic>> rpc(String method) async {
    final request = await next();
    expect(request['action'], 'write');
    final message =
        (request['payload'] as Map)['message'] as Map<String, dynamic>;
    expect(message['method'], method);
    return message;
  }

  void message(Map<String, dynamic> message) =>
      reply({'kind': 'message', 'message': message});

  void reply(Map<String, dynamic> event) => host.receive({
    'generation': 'fixture',
    'run': _run,
    'sequence': ++_sequence,
    'event': event,
  });
}
