import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/core_pipe.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'helpers/fake_sidecar.dart';

void main() {
  late Directory root;
  late HeadlessCore core;
  late StreamController<List<int>> input;
  late File frames;
  late IOSink output;
  late Future<ShutdownReport> finished;

  setUp(() async {
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    root = await Directory.systemTemp.createTemp('core_pipe_test_');
    core = await buildHeadlessCore(
      config: AppConfig(version: 1),
      sidecar: FakeSidecar(),
      openDatabase: () => DatabaseService.openAt(root.path),
      configPath: '${root.path}/config.json',
      attachmentsDir: '${root.path}/attachments',
    );
    await core.start(pipeWorker: true, port: 12345);
    input = StreamController<List<int>>();
    frames = File('${root.path}/frames.jsonl');
  });

  tearDown(() async {
    await input.close();
    await output.close();
    await core.stop();
    await root.delete(recursive: true);
  });

  void startPipe({Completer<void>? gate, int? budget}) {
    final file = frames.openWrite();
    output = gate == null ? file : IOSink(_GatedConsumer(file, gate));
    finished = budget == null
        ? serveCorePipe(core, input.stream, output)
        : serveCorePipe(core, input.stream, output, maxQueuedTextBytes: budget);
  }

  void frame(Map<String, Object> message) {
    input.add(utf8.encode('${jsonEncode(message)}\n'));
  }

  void rpc(int connectionId, Object request) {
    frame({'kind': 'text', 'id': connectionId, 'text': jsonEncode(request)});
  }

  Map<String, Object> call(String method, {int id = 1}) => {
    'jsonrpc': '2.0',
    'id': id,
    'method': method,
  };

  test(
    'isolates concurrent request IDs and sends batch shutdown response first',
    () async {
      startPipe();
      frame({'kind': 'open', 'id': 1, 'compact': false});
      frame({'kind': 'open', 'id': 2, 'compact': true});
      rpc(1, call('core.ping'));
      rpc(2, call('core.ping'));
      rpc(2, [call('core.shutdown', id: 2), call('core.ping', id: 3)]);

      expect((await finished.timeout(const Duration(seconds: 10))).exitCode, 0);
      final results = frames
          .readAsLinesSync()
          .map(jsonDecode)
          .cast<Map>()
          .toList();
      expect(results.first, {'kind': 'ready'});
      final texts = results.where((item) => item['kind'] == 'text').toList();
      expect(texts.map((item) => item['id']), [1, 2, 2]);
      expect(jsonDecode(texts[0]['text'])['id'], 1);
      expect(jsonDecode(texts[1]['text'])['id'], 1);
      final batch = jsonDecode(texts.last['text']) as List;
      expect(batch.map((item) => item['id']), [2, 3]);
      expect(batch.first['result'], {'ok': true});
      expect(
        results.indexOf(texts.last),
        lessThan(
          results.indexWhere(
            (item) => item['kind'] == 'close' && item['id'] == 2,
          ),
        ),
      );
    },
  );

  test('rejects a truncated frame and shuts down on EOF', () async {
    startPipe();
    input.add(utf8.encode('{"kind":"open"'));
    unawaited(input.close());
    await expectLater(finished, throwsA(isA<StateError>()));
    expect(frames.readAsLinesSync().map(jsonDecode), [
      {'kind': 'ready'},
    ]);
  });

  test(
    'shared output pressure evicts the backlogged peer and preserves the fast peer',
    () async {
      final gate = Completer<void>();
      startPipe(gate: gate, budget: 1000);
      frame({'kind': 'open', 'id': 1, 'compact': false});
      frame({'kind': 'open', 'id': 2, 'compact': false});
      final request = {
        'jsonrpc': '2.0',
        'id': 'x' * 250,
        'method': 'test.unknown',
      };
      rpc(1, request);
      rpc(1, request);
      rpc(2, request);
      rpc(2, call('core.shutdown'));
      await Future<void>.delayed(Duration.zero);
      gate.complete();

      expect((await finished.timeout(const Duration(seconds: 10))).exitCode, 0);
      final results = frames
          .readAsLinesSync()
          .map(jsonDecode)
          .cast<Map>()
          .toList();
      expect(results.map((item) => [item['kind'], item['id'], item['code']]), [
        ['ready', null, null],
        ['close', 1, 1013],
        ['text', 2, null],
        ['text', 2, null],
        ['close', 2, 1000],
      ]);
    },
  );
}

class _GatedConsumer implements StreamConsumer<List<int>> {
  _GatedConsumer(this.file, this.gate);

  final IOSink file;
  final Completer<void> gate;

  @override
  Future<void> addStream(Stream<List<int>> stream) async {
    await gate.future;
    await file.addStream(stream);
    await file.flush();
  }

  @override
  Future<void> close() => file.close();
}
