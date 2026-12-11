// Wire fixture for CLI-only states that a real core cannot deterministically
// expose (e.g. a read racing the receipt transaction or a pre-upgrade core).
import 'dart:convert';
import 'dart:io';

Future<void> main(List<String> args) async {
  final executable = args.single;
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final reads = <String, int>{};
  final writes = <String>[];
  server.listen((request) async {
    final socket = await WebSocketTransformer.upgrade(request);
    await for (final raw in socket) {
      final req = jsonDecode(raw as String) as Map;
      final reply = <String, Object?>{'jsonrpc': '2.0', 'id': req['id']};
      final method = req['method'];
      if (method == 'core.ping') {
        reply['result'] = {'ok': true, 'service': 'alias-agent-headless-core',
          'protocolVersion': 1, 'profile': 'test', 'dataRoot': Platform.environment['ALIASAGENT_DATA_ROOT']};
      } else if (method == 'group.task.get') {
        final key = req['params']['clientSendId'] as String;
        final n = reads.update(key, (i) => i + 1, ifAbsent: () => 1);
        if (key == 'old-core') {
          reply['error'] = {'code': -32601, 'message': 'Method not found'};
        } else {
          final state = key == 'late' ? (n < 3 ? 'unknown' : 'completed') : key;
          reply['result'] = {'groupId': 'G', 'clientSendId': key, 'status': state,
            'publicMessages': [if (key == 'failed') {'content': '甲已交付'}]};
        }
      } else {
        writes.add('$method');
        reply['error'] = {'code': -32601, 'message': 'Unexpected method'};
      }
      socket.add(jsonEncode(reply));
    }
  });
  Future<Map> invoke(String command, String id, int code, [int? timeout]) async {
    final result = await Process.run(executable, [
      '--profile','test','--port','${server.port}', 'task', command,
      '--group','G','--send-id',id, if(timeout != null) ...['--timeout','$timeout'],
    ], runInShell: executable.endsWith('.cmd'), stdoutEncoding: utf8, stderrEncoding: utf8);
    if (result.exitCode != code) throw StateError('$id: expected $code; got ${result.exitCode}: ${result.stderr}');
    final body = jsonDecode((code == 4 ? result.stderr : result.stdout) as String) as Map;
    stdout.writeln('[task $command] id=$id code=$code status=${body['status']} reads=${reads[id]}');
    return body;
  }
  try {
    if ((await invoke('status','late',0))['status'] != 'unknown') throw StateError('first read');
    if ((await invoke('wait','late',0,10))['status'] != 'completed' || reads['late'] != 3) throw StateError('receipt race');
    final expired = await invoke('wait','unknown',5,1);
    if(expired['timedOut'] != true || expired['clientSendId'] != 'unknown' || expired['groupId'] != 'G') throw StateError('resume key');
    for (final status in ['failed','superseded','cancelled','interrupted','indeterminate']) {
      final task = await invoke('wait',status,6);
      if(task['status'] != status || status == 'failed' && (task['publicMessages'] as List).isEmpty) throw StateError('lost evidence');
    }
    final missing = await invoke('wait','old-core',4);
    if(missing['error']['method'] != 'group.task.get') throw StateError('old core diagnostic');
    if(writes.isNotEmpty) throw StateError('unexpected writes: $writes');
  } finally {
    await server.close(force: true);
  }
}
