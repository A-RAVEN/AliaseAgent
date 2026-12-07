import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/app_tool_executor.dart';
import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/image_generation_tool.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/image_generation_target.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/services/agent_factory.dart';
import 'package:alias_agent/services/agent_registry.dart';
import 'package:alias_agent/services/agent_type_registry.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/runtime_paths.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/tool_catalog.dart';
import 'package:alias_agent/services/summary_node_repository.dart';
import '../widget/helpers/fakes.dart';
import 'helpers/fake_sidecar.dart';

void main() {
  const png =
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+XkhMAAAAASUVORK5CYII=';
  late Directory root;
  late HttpServer server;
  late GeneratedImageStore store;
  late ImageGenerationTool tool;
  late String user;
  late int calls;
  late Future<void> Function(HttpRequest) reply;
  late List<Map<String, dynamic>> sent;
  setUp(() async {
    root = await Directory.systemTemp.createTemp('alias-image-test');
    store = GeneratedImageStore(root.path);
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    calls = 0;
    user = 'user-turn';
    sent = [];
    server.listen((request) async {
      if (request.method == 'POST') {
        calls++;
        sent.add(
          jsonDecode(await utf8.decoder.bind(request).join())
              as Map<String, dynamic>,
        );
      }
      await reply(request);
    });
    reply = (request) async {
      request.response.write(
        jsonEncode({
          'data': [
            {'b64_json': png},
          ],
        }),
      );
      await request.response.close();
    };
    tool = ImageGenerationTool(
      session: 'room',
      owner: 'artist',
      resolve: () => (
        provider: 'gateway',
        model: 'qwen/paint',
        key: 'secret',
        url: Uri.parse('http://127.0.0.1:${server.port}/v1/images/generations'),
      ),
      userRequest: () async => user,
      store: store,
      timeout: const Duration(seconds: 4),
    );
  });
  tearDown(() async {
    tool.cancel();
    await server.close(force: true);
    await root.delete(recursive: true);
  });

  test(
    'gateway Agent.send uses live default and keeps pinned instances on first provider',
    () async {
      final previous = RuntimePaths.current;
      final runtime = RuntimePaths.resolve(
        profile: 'test',
        testParent: root.path,
      );
      runtime.activate();
      addTearDown(previous.activate);
      final other = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      addTearDown(() => other.close(force: true));
      int secondCalls = 0;
      other.listen((request) async {
        secondCalls++;
        expect(
          (jsonDecode(await utf8.decoder.bind(request).join()) as Map)['model'],
          'paint-b',
        );
        request.response.write(
          jsonEncode({
            'data': [
              {'b64_json': png},
            ],
          }),
        );
        await request.response.close();
      });
      const a = ImageGenerationTarget('a-id', 'paint-a', 'manual');
      const b = ImageGenerationTarget('b-id', 'paint-b', 'manual');
      const follow = AgentTypeConfig(
        name: 'follow',
        provider: 'a',
        model: 'text',
        systemPrompt: '',
        maxContextTokens: 100000,
        tools: ['generate_image'],
      );
      const pinned = AgentTypeConfig(
        name: 'pinned',
        provider: 'a',
        model: 'text',
        systemPrompt: '',
        maxContextTokens: 100000,
        tools: ['generate_image'],
        imageGenerationModel: a,
      );
      AppConfig config(ImageGenerationTarget target) => AppConfig(
        version: 1,
        providers: {
          'a': ProviderConfig(
            providerId: 'a-id',
            baseUrl: 'http://127.0.0.1:${server.port}',
            apiKey: 'a-key',
          ),
          'b': ProviderConfig(
            providerId: 'b-id',
            baseUrl: 'http://127.0.0.1:${other.port}',
            apiKey: 'b-key',
          ),
        },
        agentTypes: {'follow': follow, 'pinned': pinned},
        imageGenerationDefault: target,
      );
      final original = config(a);
      final configPath = '${runtime.dataRoot}/custom-provider.json';
      ConfigService.save(original, configPath: configPath);
      final sessions = [
        for (final name in ['follow', 'pinned'])
          Session(
            id: name,
            title: name,
            agentType: name,
            createdAt: 1,
            updatedAt: 1,
          ),
      ];
      final messages = FakeMessageRepository();
      final sidecar = FakeSidecar();
      ToolCatalog.instance.seed({
        'generate_image': {
          'name': 'generate_image',
          'description': 'image',
          'input_schema': {'type': 'object'},
        },
      });
      addTearDown(ToolCatalog.instance.reset);
      final factory = AgentFactory(
        configPath: configPath,
        templates: AgentTypeRegistry()
          ..register(follow)
          ..register(pinned),
        providerResolver: () => ProviderResolver(original),
        config: original,
        sidecar: sidecar,
        sessionRepo: FakeSessionRepository(sessions),
        messageRepo: messages,
        summaryNodeRepo: SummaryNodeRepository(),
        registry: AgentRegistry(),
        backgroundFoldEnabled: false,
        summaryStoreOpen: () => false,
      );
      final follower = await factory.create(sessions.first);
      final fixed = await factory.create(sessions.last);
      void queue(String id) {
        sidecar.queueToolCall(
          jsonEncode({
            'type': 'tool_use',
            'id': id,
            'name': 'generate_image',
            'input': {'prompt': id},
          }),
        );
        sidecar.queueDone();
        sidecar.queueChunk('done');
        sidecar.queueDone();
      }

      queue('one');
      await follower.send('one');
      ConfigService.save(config(b), configPath: configPath);
      queue('two');
      await follower.send('two');
      queue('three');
      await fixed.send('three');
      expect([calls, secondCalls], [2, 1]);
      expect(sent.map((row) => row['model']), ['paint-a', 'paint-a']);
      await follower.dispose();
      await fixed.dispose();
    },
  );

  test(
    'cancel leaves an unknown reservation across a fresh store and tool instance',
    () async {
      final received = Completer<void>();
      final release = Completer<void>();
      reply = (req) async {
        received.complete();
        await release.future;
        await req.response.close();
      };
      final started = tool.execute({'prompt': 'wait'}, 'first');
      await received.future;
      tool.cancel();
      expect((await started)['unknown'], true);
      release.complete();
      final recovered = ImageGenerationTool(
        session: 'room',
        owner: 'artist',
        resolve: tool.resolve,
        userRequest: tool.userRequest,
        store: GeneratedImageStore(root.path),
        timeout: tool.timeout,
      );
      expect(
        (await recovered.execute({'prompt': 'repeat'}, 'second'))['unknown'],
        true,
      );
      expect(calls, 1);
    },
  );

  test(
    'overlapping duplicate and independent calls send only distinct images',
    () async {
      final received = Completer<void>(), release = Completer<void>();
      reply = (req) async {
        if (!received.isCompleted) received.complete();
        await release.future;
        req.response.write(
          jsonEncode({
            'data': [
              {'b64_json': png},
            ],
          }),
        );
        await req.response.close();
      };
      final first = tool.execute({'prompt': 'A'}, 'a');
      await received.future;
      final duplicate = tool.execute({'prompt': 'A'}, 'a');
      final independent = tool.execute({'prompt': 'B'}, 'b');
      release.complete();
      final results = await Future.wait([first, duplicate, independent]);
      expect(results.every((r) => r['ok'] == true), true);
      expect(results[0], results[1]);
      expect(results[0]['attachment_id'], isNot(results[2]['attachment_id']));
      expect(calls, 2);
    },
  );

  test(
    'recover after saved bytes but before committing the result record',
    () async {
      await expectLater(
        store.submit(
          session: 'room',
          owner: 'artist',
          request: user,
          call: 'a',
          target: () => {'model': 'paint', 'provider': 'one'},
          generate: (id) async {
            store.save('room', 'artist', base64Decode(png), reservedId: id);
            throw StateError('interrupted before recording success');
          },
        ),
        throwsStateError,
      );
      final replay = await tool.execute({'prompt': 'same'}, 'a');
      expect(replay['ok'], true);
      expect(replay['model'], 'paint');
      expect(calls, 0);
    },
  );

  test('two valid images have independent links, scope and replay', () async {
    final first = await tool.execute({'prompt': 'first'}, 'a');
    expect(first['ok'], true, reason: '$first');
    expect(await tool.execute({'prompt': 'first'}, 'a'), first);
    final second = await tool.execute({'prompt': 'second'}, 'b');
    expect(second['attachment_id'], isNot(first['attachment_id']));
    expect(calls, 2);
    expect(sent.first, {'prompt': 'first', 'model': 'qwen/paint', 'n': 1});
    final id = first['attachment_id'] as String;
    expect((await store.read('room', 'artist', id))['base64'], png);
    expect(store.owns('room', 'other', id), isFalse);
    expect(store.owns('other', 'artist', id), isFalse);
    expect(
      GeneratedImageStore('${root.path}/another').owns('room', 'artist', id),
      isFalse,
    );
    expect(jsonEncode(first), isNot(contains(png)));
  });

  test(
    'Codex calls do not duplicate a submitted request on disconnect or on a changed id',
    () async {
      final sidecar = FakeSidecar();
      final executor = AppToolExecutor(
        imageTool: tool,
        handle: 'member',
        sidecar: sidecar,
        model: 'text',
        commandTimeoutMs: 0,
        commandMaxTimeoutMs: 0,
        spillPreviewChars: 512,
        acceptsImages: false,
      );
      final bridge = ExternalToolBridge(
        identity: ExternalMcpIdentity(sessionId: 'room', memberId: 'artist'),
        sidecar: sidecar,
        handle: 'member',
        toolNames: ['generate_image'],
        executor: executor,
      );
      final tokens = ExternalMcpTokenRegistry();
      final token = tokens.issue(groupId: 'room', memberId: 'artist');
      final mcp = ExternalMcpServer(
        tokens: tokens,
        appTools: ExternalMcpToolRegistry()..register(bridge),
      );
      final listener = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      listener.listen(mcp.handle);
      final client = HttpClient();
      addTearDown(() async {
        client.close(force: true);
        await listener.close(force: true);
      });
      Future<ExternalToolCallResult> call(
        String toolName,
        Map<String, dynamic> args, {
        required String callId,
      }) async {
        final http = await client.postUrl(
          Uri.parse('http://127.0.0.1:${listener.port}/mcp/$token'),
        );
        http.headers.contentType = ContentType.json;
        http.write(
          jsonEncode({
            'jsonrpc': '2.0',
            'id': callId,
            'method': 'tools/call',
            'params': {'name': toolName, 'arguments': args},
          }),
        );
        final payload = jsonDecode(
          await utf8.decoder.bind(await http.close()).join(),
        );
        final result = payload['result'];
        return ExternalToolCallResult(
          text: result['content'][0]['text'] as String,
          isError: result['isError'] == true,
        );
      }

      final received = Completer<void>();
      final release = Completer<void>();
      reply = (request) async {
        if (!received.isCompleted) received.complete();
        await release.future;
        final socket = await request.response.detachSocket(writeHeaders: false);
        socket.destroy();
      };
      final initial = call('generate_image', {'prompt': 'one'}, callId: 'a');
      await received.future;
      final duplicate = call('generate_image', {'prompt': 'one'}, callId: 'a');
      release.complete();
      expect((await duplicate).text, contains('结果未知'));
      final result = await initial;
      expect(result.isError, true);
      expect(result.text, isNot(contains('修正后重新调用')));
      expect(
        (await call('generate_image', {
          'prompt': 'one again',
        }, callId: 'b')).isError,
        true,
      );
      expect(calls, 1);
      user = 'explicit-regeneration';
      await call('generate_image', {'prompt': 'one'}, callId: 'c');
      expect(calls, 2);
    },
  );

  test(
    'download uses no gateway bearer and validates actual image bytes',
    () async {
      final headers = <String?>[];
      reply = (request) async {
        headers.add(request.headers.value(HttpHeaders.authorizationHeader));
        if (request.method == 'POST') {
          request.response.write(
            jsonEncode({
              'data': [
                {'url': '/asset'},
              ],
            }),
          );
        } else {
          request.response.add(base64Decode(png));
        }
        await request.response.close();
      };
      expect((await tool.execute({'prompt': 'url'}, 'a'))['ok'], true);
      expect(headers, ['Bearer secret', null]);
      reply = (request) async {
        request.response.write(
          jsonEncode({
            'data': [
              {'b64_json': 'eA=='},
            ],
          }),
        );
        await request.response.close();
      };
      expect((await tool.execute({'prompt': 'bad'}, 'b'))['ok'], false);
      expect(
        (await tool.execute({'prompt': 'x', 'model': 'override'}, 'c'))['ok'],
        false,
      );
      expect(calls, 2);
    },
  );
}
