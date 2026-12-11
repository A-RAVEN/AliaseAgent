import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/model_catalog_entry.dart';
import 'package:alias_agent/services/external/codex_locator.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/runtime_paths.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:alias_agent/services/tool_bootstrap.dart';
import 'package:alias_agent/services/tool_catalog.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

const _sample = '样稿中只有这一处引文：极光抵达海岸。';

List<Map> _toolResults(Map body) => (body['messages'] as List)
    .expand((row) => row['content'] is List ? row['content'] as List : const [])
    .whereType<Map>()
    .where((block) => block['type'] == 'tool_result')
    .toList();

void main() {
  test('实际 CLI 示例创建、修改、读取样稿和归因群派工', () async {
    final parent = Directory.systemTemp.createTempSync('management-examples-');
    addTearDown(() => parent.delete(recursive: true));
    final runtime = RuntimePaths.resolve(
      profile: 'test',
      testParent: parent.path,
    );
    final fixture = Directory(p.join(runtime.dataRoot, 'fixture'))
      ..createSync();
    final configPath = p.join(runtime.dataRoot, 'config.json');
    final buildDir = p.join(parent.path, 'cli-build');
    final compiler = await Process.run('dart', [
      'build',
      'cli',
      '-t',
      'bin/alias_agent.dart',
      '-o',
      buildDir,
    ], runInShell: Platform.isWindows);
    expect(
      compiler.exitCode,
      0,
      reason: '${compiler.stdout}\n${compiler.stderr}',
    );
    final executable = p.join(
      buildDir,
      'bundle',
      'bin',
      Platform.isWindows ? 'alias_agent.exe' : 'alias_agent',
    );
    await File(p.join(fixture.path, 'sample.txt')).writeAsString(_sample);
    final gateway = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => gateway.close(force: true));
    final bodies = <Map>[];
    var failReviewer = false;
    Completer<void>? holdRoute;
    gateway.listen((request) async {
      final body = jsonDecode(await utf8.decoder.bind(request).join()) as Map;
      bodies.add(body);
      final tools = (body['tools'] as List).map((item) => item['name']).toSet();
      final response = request.response;
      if (failReviewer && tools.contains('group_react')) {
        response.statusCode = HttpStatus.badRequest;
        response.headers.contentType = ContentType.json;
        response.write(
          jsonEncode({
            'error': {'message': 'fixture reviewer rejected'},
          }),
        );
        await response.close();
        return;
      }
      response.headers.contentType = ContentType(
        'text',
        'event-stream',
        charset: 'utf-8',
      );
      void event(String kind, Map fields) {
        response.write('data: ${jsonEncode({'type': kind, ...fields})}\n\n');
      }

      final results = _toolResults(body);
      Map? call;
      if (tools.contains('group_route')) {
        await holdRoute?.future;
        call = {
          'name': 'group_route',
          'args': {
            'pass': true,
            'message': '',
            'members': ['审稿员'],
          },
        };
      } else if (results.isEmpty) {
        call = {
          'name': 'read_file',
          'args': {'path': 'sample.txt'},
        };
      } else if (tools.contains('group_react')) {
        call = {
          'name': 'group_react',
          'args': {'pass': false, 'message': '审稿结论：$_sample'},
        };
      }

      event('message_start', {
        'message': {
          'usage': {'input_tokens': 10},
        },
      });
      final block = call == null
          ? {'type': 'text', 'text': ''}
          : {
              'type': 'tool_use',
              'id': 'fixture-call',
              'name': call['name'],
              'input': {},
            };
      final delta = call == null
          ? {'type': 'text_delta', 'text': '审稿结论：$_sample'}
          : {
              'type': 'input_json_delta',
              'partial_json': jsonEncode(call['args']),
            };
      event('content_block_start', {'index': 0, 'content_block': block});
      event('content_block_delta', {'index': 0, 'delta': delta});
      event('content_block_stop', {'index': 0});
      event('message_delta', {
        'delta': {'stop_reason': call == null ? 'end_turn' : 'tool_use'},
        'usage': {'output_tokens': 3},
      });
      event('message_stop', {});
      await response.close();
    });

    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    final config = AppConfig(
      version: 1,
      providers: {
        'fixture': ProviderConfig(
          apiKey: 'fixture',
          baseUrl: 'http://127.0.0.1:${gateway.port}',
          models: const [
            ModelCatalogEntry(id: 'fixture-model', contextWindow: 100000),
          ],
        ),
      },
      agentTypes: const {
        'editor': AgentTypeConfig(
          name: 'editor',
          provider: 'fixture',
          model: 'fixture-model',
          systemPrompt: '主编负责派工。',
          tools: ['read_file'],
        ),
      },
    );
    await File(configPath).writeAsString(jsonEncode(config.toJson()));
    final previous = RuntimePaths.current;
    runtime.activate();
    addTearDown(() {
      previous.activate();
      runtime.dispose();
    });
    final core = await buildHeadlessCore(
      config: config,
      sidecar: SidecarBridge.instance,
      openDatabase: () => DatabaseService.openAt(runtime.dataRoot),
      bootstrapTools: () async {
        ToolCatalog.instance.seed({
          'read_file': {
            'name': 'read_file',
            'description': 'Read a file',
            'input_schema': {
              'type': 'object',
              'properties': {
                'path': {'type': 'string'},
              },
            },
          },
        });
        return const ToolBootstrapResult(
          browserAvailable: false,
          searchProviderNames: [],
          skillNoticeLines: [],
          skillFailureNotice: null,
        );
      },
      codexDiscoveryEnvironment: CodexDiscoveryEnvironment(
        isWindows: Platform.isWindows,
        pathDirs: const [],
        appDataDir: null,
        localAppDataDir: null,
        userProfileDir: null,
        windowsAppsDirs: const [],
        queryMsixInstallLocation: () async => null,
      ),
      backgroundFoldEnabled: false,
      configPath: configPath,
      attachmentsDir: p.join(runtime.dataRoot, 'attachments'),
      homeDir: runtime.dataRoot,
    );
    await core.start();
    addTearDown(core.stop);

    Future<Map> example(String script, List<String> args, int code) async {
      final result = await Process.run(
        'python',
        [
          'scripts/agent_management/$script.py',
          '--cli',
          executable,
          '--profile',
          'test',
          '--port',
          '${core.url.port}',
          '--workspace',
          fixture.path,
          '--sample',
          'sample.txt',
          ...args,
        ],
        stdoutEncoding: utf8,
        stderrEncoding: utf8,
        environment: runtime.subprocessEnvironment,
        includeParentEnvironment: false,
      );
      expect(
        result.exitCode,
        code,
        reason: '${result.stdout}\n${result.stderr}',
      );
      final report = jsonDecode(result.stdout as String) as Map;
      stdout.writeln(
        '[OBS] $script status=${report['status']} '
        'group=${report['groupId']} trigger=${report['triggerSeq']} '
        'routes=${report['routingDecisions']} failed=${report['failedSteps']}',
      );
      return report;
    }

    expect(await core.groups.listGroups(), isEmpty);
    final single = await example('create_reviewer', [
      '--name',
      'reviewer',
      '--provider',
      'fixture',
      '--model',
      'fixture-model',
    ], 0);
    final trials = (single['trials'] as List).cast<Map>();
    expect(trials.map((item) => item['sessionId']).toSet(), hasLength(2));
    final starts = bodies.where((body) => _toolResults(body).isEmpty).toList();
    expect(starts, hasLength(2));
    for (var index = 0; index < starts.length; index++) {
      final prompt = trials[index]['template']['system_prompt'];
      expect(
        jsonEncode(starts[index]['system']),
        contains(
          jsonEncode(prompt).substring(1, jsonEncode(prompt).length - 1),
        ),
      );
      expect((starts[index]['tools'] as List).map((item) => item['name']), [
        'read_file',
        'load_skill',
      ]);
    }
    expect(
      bodies
          .expand(_toolResults)
          .map(jsonEncode)
          .where((value) => value.contains(_sample)),
      hasLength(2),
    );
    expect(trials.first['template']['system_prompt'], contains('三条修改意见'));
    expect(trials.last['template']['system_prompt'], contains('一条修改意见'));

    const groupArgs = ['--editor', 'editor', '--reviewer', 'reviewer'];
    final success = await example('review_group', groupArgs, 0);
    final reviewer = success['reviewerMemberId'];
    final route = (success['routingDecisions'] as List).first;
    expect(route['ownerMemberId'], success['ownerMemberId']);
    expect(route['selectedMemberIds'], [reviewer]);
    expect(route['fallback'], false);
    expect(
      (success['steps'] as List)
          .where((step) => step['memberId'] == reviewer)
          .single['source'],
      'reaction',
    );
    expect((success['toolSummaries'] as List).single['memberId'], reviewer);
    expect((success['publicMessages'] as List).single['author'], reviewer);
    expect(jsonEncode(success['publicMessages']), contains(_sample));

    failReviewer = true;
    final failed = await example('review_group', groupArgs, 1);
    expect(failed['accepted']['status'], 'started');
    expect(
      (failed['failedSteps'] as List).single['memberId'],
      failed['reviewerMemberId'],
    );
    expect(
      jsonEncode(failed['failedSteps']),
      contains('fixture reviewer rejected'),
    );
    holdRoute = Completer<void>();
    try {
      final timedOut = await example('review_group', [
        ...groupArgs,
        '--timeout',
        '12',
      ], 2);
      expect(timedOut['status'], 'timeout');
      expect(timedOut['groupId'], isNotEmpty);
      expect(timedOut['triggerSeq'], isA<int>());
      expect(timedOut['chain']['status'], 'running');
    } finally {
      holdRoute.complete();
    }
    final composition = await Process.run('python', [
      'scripts/agent_management/compose_scenario.py',
      '--cli', executable, '--profile', 'test', '--port', '${core.port}',
      '--source', 'editor',
    ], stdoutEncoding: utf8, stderrEncoding: utf8,
       environment: runtime.subprocessEnvironment, includeParentEnvironment: false);
    expect(composition.exitCode, 0, reason: '${composition.stdout}\n${composition.stderr}');
    final composed = jsonDecode(composition.stdout as String) as Map;
    expect(composed['memberId'], isNotEmpty);
    expect(composed['rendered'], contains('主编负责派工。'));
    expect(composed['rendered'], contains('核对本次清单。'));
  }, timeout: const Timeout(Duration(minutes: 5)));
}
