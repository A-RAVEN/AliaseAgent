import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/core_pipe.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'helpers/fake_sidecar.dart';

void main() {
  late Directory root;
  late HeadlessCore core;
  late ExternalMcpTokenRegistry tokens;
  late _Pipe pipe;

  setUp(() async {
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    root = await Directory.systemTemp.createTemp('resource_pipe_test_');
    tokens = ExternalMcpTokenRegistry();
    core = await buildHeadlessCore(
      config: AppConfig(version: 1),
      sidecar: FakeSidecar(),
      openDatabase: () => DatabaseService.openAt(root.path),
      configPath: '${root.path}/config.json',
      attachmentsDir: '${root.path}/attachments',
      externalMcpServer: ExternalMcpServer(tokens: tokens),
    );
    await core.start(port: 12345, pipeWorker: true);
    pipe = _Pipe(core);
    expect(await pipe.next('ready'), {'kind': 'ready'});
  });

  tearDown(() async {
    await pipe.dispose();
    await root.delete(recursive: true);
  });

  test(
    'authorized SSE returns the worker slot and revoked token fails',
    () async {
      const id = 1;
      final token = tokens.issueForSession(sessionId: 'session');
      pipe.open(id, 'mcp', 'GET', {'token': token});
      pipe.end(id);
      final head = await pipe.next('resource.head');
      expect(head['status'], 200);
      expect(head['mode'], 'sse');
      expect(head['headers']['content-type'], startsWith('text/event-stream'));
      expect((await pipe.next('resource.end'))['rid'], id);

      tokens.revoke(token);
      // A late credit for this completed resource must not affect the next one.
      pipe.credit(id, 2);
      pipe.open(2, 'mcp', 'GET', {'token': token});
      pipe.end(2);
      pipe.credit(2, 1);
      expect((await pipe.next('resource.head'))['status'], 401);
      final chunk = await pipe.next('resource.responseChunk');
      expect(utf8.decode(base64Decode(chunk['data'])), isNot(contains(token)));
      expect((await pipe.next('resource.end'))['rid'], 2);

      pipe.open(3, 'mcp', 'HEAD', {'token': token});
      pipe.end(3);
      pipe.credit(3, 1);
      expect((await pipe.next('resource.head'))['status'], 405);
      await pipe.next('resource.responseChunk');
      await pipe.next('resource.end');
    },
  );

  test(
    'bounded chunks and credit do not block concurrent WebSocket RPC',
    () async {
      const id = 1;
      final token = tokens.issueForSession(sessionId: 'session');
      final protocol = 'x' * (140 * 1024);
      final body = utf8.encode(
        jsonEncode({
          'jsonrpc': '2.0',
          'id': id,
          'method': 'initialize',
          'params': {'protocolVersion': protocol},
        }),
      );
      pipe.open(id, 'mcp', 'POST', {'token': token});
      expect((await pipe.next('resource.credit'))['chunks'], 2);
      for (var offset = 0; offset < body.length; offset += 65536) {
        pipe.frame({
          'kind': 'resource.requestChunk',
          'rid': id,
          'data': base64Encode(
            body.sublist(offset, (offset + 65536).clamp(0, body.length)),
          ),
        });
        expect((await pipe.next('resource.credit'))['chunks'], 1);
      }
      pipe.end(id);
      final head = await pipe.next('resource.head');
      expect(head['status'], 200);
      expect(head['mode'], 'body');

      pipe.credit(id, 1);
      final initial = base64Decode(
        (await pipe.next('resource.responseChunk'))['data'],
      );
      expect(initial.length, 65536);
      pipe.frame({'kind': 'open', 'id': id, 'compact': true});
      pipe.frame({
        'kind': 'text',
        'id': id,
        'text': '{"jsonrpc":"2.0","id":1,"method":"core.ping"}',
      });
      final ws = await pipe.next('text');
      expect(ws['id'], id);
      expect(jsonDecode(ws['text'])['result']['ok'], true);

      pipe.credit(id, 2);
      final remaining = [
        for (var index = 0; index < 2; index++)
          ...base64Decode((await pipe.next('resource.responseChunk'))['data']),
      ];
      expect((await pipe.next('resource.end'))['rid'], id);
      expect(
        int.parse(head['headers']['content-length']),
        initial.length + remaining.length,
      );
      final decoded = jsonDecode(utf8.decode([...initial, ...remaining]));
      expect(decoded['result']['protocolVersion'], protocol);
    },
  );

  test(
    'invalid chunk and canceled response only end their own resource',
    () async {
      final token = tokens.issueForSession(sessionId: 'session');
      pipe.open(1, 'mcp', 'POST', {'token': token});
      await pipe.next('resource.credit');
      pipe.frame({
        'kind': 'resource.requestChunk',
        'rid': 1,
        'data': '**bad**',
      });
      expect((await pipe.next('resource.error'))['category'], 'badRequest');

      pipe.open(2, 'mcp', 'PUT', {'token': token});
      pipe.end(2);
      expect((await pipe.next('resource.head'))['status'], 405);
      pipe.frame({'kind': 'resource.cancel', 'rid': 2});
      pipe.credit(2, 2);
      pipe.open(3, 'mcp', 'GET', {'token': token});
      pipe.end(3);
      expect((await pipe.next('resource.head'))['rid'], 3);
      expect((await pipe.next('resource.end'))['rid'], 3);
    },
  );

  test(
    'generated image uses the scoped store and rejects cross-origin and HEAD',
    () async {
      const png =
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aFioAAAAASUVORK5CYII=';
      final sessionId = (await core.sessionRepo.create(
        agentType: 'general',
      )).id;
      final saved = GeneratedImageStore.current.save(
        sessionId,
        null,
        base64Decode(png),
      );
      final query =
          'sessionId=$sessionId&attachmentId=${saved['attachment_id']}';
      pipe.open(1, 'generatedImage', 'GET', {
        'host': 'localhost',
        'query': query,
      });
      pipe.end(1);
      pipe.credit(1, 1);
      final head = await pipe.next('resource.head');
      expect(head['status'], 200);
      expect(head['headers']['cross-origin-resource-policy'], 'same-origin');
      expect(head['headers']['content-type'], 'image/png');
      expect((await pipe.next('resource.responseChunk'))['data'], png);
      await pipe.next('resource.end');

      for (final (id, method, site) in [
        (2, 'GET', 'cross-site'),
        (3, 'HEAD', 'same-origin'),
      ]) {
        pipe.open(id, 'generatedImage', method, {
          'host': 'localhost',
          'query': query,
          'fetchSite': site,
        });
        pipe.end(id);
        pipe.credit(id, 1);
        expect((await pipe.next('resource.head'))['status'], 403);
        await pipe.next('resource.responseChunk');
        await pipe.next('resource.end');
      }
    },
  );
}

class _Pipe {
  _Pipe(HeadlessCore core) {
    frames = StreamIterator(
      outgoing.stream.transform(utf8.decoder).transform(const LineSplitter()),
    );
    output = IOSink(_ForwardConsumer(outgoing));
    finished = serveCorePipe(core, input.stream, output);
  }

  final input = StreamController<List<int>>();
  final outgoing = StreamController<List<int>>();
  late final StreamIterator<String> frames;
  late final IOSink output;
  late final Future<ShutdownReport> finished;

  Future<Map> next(String kind) async {
    expect(await frames.moveNext().timeout(const Duration(seconds: 5)), true);
    final decoded = jsonDecode(frames.current) as Map;
    expect(decoded['kind'], kind);
    return decoded;
  }

  void frame(Map<String, Object> data) =>
      input.add(utf8.encode('${jsonEncode(data)}\n'));

  void open(int id, String route, String method, Map metadata) => frame({
    'kind': 'resource.open',
    'rid': id,
    'route': route,
    'method': method,
    'metadata': metadata,
  });

  void end(int id) => frame({'kind': 'resource.requestEnd', 'rid': id});

  void credit(int id, int chunks) =>
      frame({'kind': 'resource.credit', 'rid': id, 'chunks': chunks});

  Future<void> dispose() async {
    unawaited(input.close());
    await finished.timeout(const Duration(seconds: 10));
    await frames.cancel();
    await output.close();
  }
}

class _ForwardConsumer implements StreamConsumer<List<int>> {
  _ForwardConsumer(this.sink);

  final StreamController<List<int>> sink;

  @override
  Future<void> addStream(Stream<List<int>> stream) async {
    await for (final block in stream) {
      sink.add(block);
    }
  }

  @override
  Future<void> close() => sink.close();
}
