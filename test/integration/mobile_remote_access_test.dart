import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:alias_agent/core/mobile_credentials.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/codex_locator.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/runtime_paths.dart';
import 'package:alias_agent/services/tool_catalog.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';
import 'helpers/fake_sidecar.dart';
import 'helpers/group_core_harness.dart';

class _LoopbackTunnel extends MobileTunnel {
  Uri? frontend;
  void Function(int)? onPort;
  late Uri local;
  late String origin;
  @override
  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) onAddress,
    void Function(String) onFailure,
  ) async {
    local = Uri.parse('http://127.0.0.1:$port');
    origin = frontend?.origin ?? 'https://${local.authority}';
    onPort?.call(port);
    onAddress(Uri.parse(origin));
  }

  @override
  Future<void> stop() async {}
}

void main() {
  test(
    'mobile CLI uses desktop control after checking the isolated core identity',
    () async {
      sqfliteFfiInit();
      databaseFactory = databaseFactoryFfi;
      final runtime = RuntimePaths.current;
      final root = runtime.dataRoot;
      final buildDir = Directory(p.join(root, 'mobile-cli-build'));
      final compiler = await Process.run('dart', [
        'build',
        'cli',
        '-t',
        'bin/alias_agent.dart',
        '-o',
        buildDir.path,
      ], runInShell: Platform.isWindows);
      expect(compiler.exitCode, 0, reason: '${compiler.stderr}');
      final executable = p.join(
        buildDir.path,
        'bundle',
        'bin',
        Platform.isWindows ? 'alias_agent.exe' : 'alias_agent',
      );
      final tunnel = _LoopbackTunnel();
      final core = await buildHeadlessCore(
        config: kGroupTestConfig,
        sidecar: FakeSidecar(),
        openDatabase: () => DatabaseService.openAt(root),
        configPath: p.join(root, 'config.json'),
        attachmentsDir: p.join(root, 'attachments'),
      );
      addTearDown(core.stop);
      await core.start(
        mobileTunnel: () => tunnel,
        verifyMobileEndpoint: (_, _) async => true,
      );

      Future<Map<String, dynamic>> run(
        String action, {
        Map<String, Object?>? input,
        String? wrongRoot,
        int exit = 0,
      }) async {
        final process = await Process.start(
          executable,
          [
            '--profile',
            'test',
            '--port',
            '${core.url.port}',
            'mobile',
            action,
            if (input == null) '--empty',
          ],
          environment: {
            ...runtime.subprocessEnvironment,
            if (wrongRoot != null) 'ALIASAGENT_DATA_ROOT': wrongRoot,
          },
          includeParentEnvironment: false,
        );
        final stdout = utf8.decoder.bind(process.stdout).join();
        final stderr = utf8.decoder.bind(process.stderr).join();
        if (input != null) process.stdin.write(jsonEncode(input));
        await process.stdin.close();
        expect(
          await process.exitCode,
          exit,
          reason: 'mobile $action exit status',
        );
        final err = await stderr;
        final out = await stdout;
        expect(exit == 0 ? err.isEmpty : out.isEmpty, isTrue);
        return jsonDecode(exit == 0 ? out : err) as Map<String, dynamic>;
      }

      expect((await run('status'))['enabled'], isFalse);
      final other = Directory(p.join(root, 'other'))..createSync();
      await run('enable', wrongRoot: other.path, exit: 3);
      expect((await run('status'))['enabled'], isFalse);
      expect((await run('enable'))['enabled'], isTrue);
      final bad = await run(
        'apply',
        input: {'reservedSubdomain': 'fixture'},
        exit: 4,
      );
      expect(bad['error'], {'action': 'enable', 'httpStatus': 400});
      final configured = await run(
        'apply',
        input: {'reservedSubdomain': 'fixture', 'region': 'cn'},
      );
      expect(configured['options']['reservedSubdomain'], 'fixture');
      expect(configured['options']['region'], 'cn');

      final invitation = Uri.parse((await run('pair'))['url'] as String);
      expect(
        invitation.origin == tunnel.origin &&
            invitation.path == '/pair' &&
            invitation.hasFragment,
        isTrue,
      );
      final http = HttpClient();
      addTearDown(() => http.close(force: true));
      final request = await http.postUrl(
        tunnel.local.resolve('/pair/exchange'),
      );
      request.headers.set('origin', tunnel.origin);
      request.write(invitation.fragment);
      final paired = await request.close();
      expect(paired.statusCode, 204);
      await paired.drain<void>();
      final devices = (await run('status'))['devices'] as List;
      expect(devices.length, 1);
      final id = (devices.single as Map)['id'] as String;
      expect((await run('revoke', input: {'id': id}))['devices'], isEmpty);
      expect((await run('disable'))['enabled'], isFalse);
      final after = await run('pair', exit: 4);
      expect(after['error'], {'action': 'pair', 'httpStatus': 400});
    },
    timeout: const Timeout(Duration(minutes: 4)),
  );

  test(
    'mobile browser pairs through TLS from the desktop QR and resumes its session',
    () async {
      sqfliteFfiInit();
      databaseFactory = databaseFactoryFfi;
      // Use a project-local disposable workspace for shareable screenshots.
      final fixtureParent =
          Platform.environment.containsKey('ALIASAGENT_GROUP_GUI_EVIDENCE')
          ? (Directory('build/gui-fixtures').absolute
              ..createSync(recursive: true))
          : Directory.systemTemp;
      final root = fixtureParent.createTempSync('aliasagent_mobile_browser_');
      addTearDown(() => root.deleteSync(recursive: true));
      final tunnel = _LoopbackTunnel();
      File(
        '${root.path}/config.json',
      ).writeAsStringSync(jsonEncode(kGroupTestConfig.toJson()));
      final fake = FakeSidecar()
        ..queueToolCall(
          '{"type":"tool_use","id":"mobile-tool","name":"read_file","input":{"path":"note.txt"}}',
        )
        ..queueDone()
        ..queueChunk('Mobile browser reply')
        ..queueDone()
        ..queueChunk('Group browser reply [测试报告](note.md)')
        ..queueDone();
      ToolCatalog.instance.seed({
        'read_file': {'name': 'read_file'},
      });
      File('${root.path}/note.md').writeAsStringSync('MOBILE_PREVIEW_OK');
      Directory('${root.path}/group-project').createSync();
      final core = await buildHeadlessCore(
        config: kGroupTestConfig,
        sidecar: fake,
        openDatabase: () => DatabaseService.openAt(root.path),
        configPath: '${root.path}/config.json',
        attachmentsDir: '${root.path}/attachments',
      );
      await core.start(
        mobileTunnel: () => tunnel,
        verifyMobileEndpoint: (_, _) async => true,
        webRoot: Directory('web/dist').absolute.path,
      );
      addTearDown(core.stop);
      final group = await core.groups.createGroup(
        title: 'Mobile fixture group',
        workspace: root.path,
        reactionsEnabled: false,
      );
      final member = await core.groups.addMember(
        groupId: group.id,
        name: '测试成员',
        templateName: 'general',
      );
      final browser = await Process.start('node', [
        'web/e2e/mobile_pairing.mjs',
        core.url.toString(),
        root.path,
        group.id,
        member.id,
      ]);
      addTearDown(() => browser.kill());
      final output = <String>[];
      final stdoutDone = browser.stdout
          .transform(utf8.decoder)
          .transform(const LineSplitter())
          .forEach((line) {
            if (line.startsWith('https://127.0.0.1:') ||
                line == 'https://aliasagent-fixture.cpolar.cn') {
              tunnel.frontend = Uri.parse(line);
            } else {
              output.add(line);
            }
          });
      tunnel.onPort = (port) => browser.stdin.writeln(port);
      final errors = browser.stderr.transform(utf8.decoder).join();
      final code = await browser.exitCode.timeout(const Duration(seconds: 100));
      await stdoutDone;
      expect(
        code,
        0,
        reason: (await errors).replaceAll(
          RegExp(r'/pair#[\w-]+'),
          '/pair#[redacted]',
        ),
      );
      expect(output.join(), contains('PASS desktop QR'));
    },
    skip: Platform.environment['ALIASAGENT_MOBILE_BROWSER_TEST'] != '1',
    timeout: const Timeout(Duration(minutes: 2)),
  );
  test(
    'one-time grants bind to the origin and survive only until expiry or revocation',
    () {
      final root = Directory.systemTemp.createTempSync('aliasagent_grants_');
      addTearDown(() => root.deleteSync(recursive: true));
      var time = DateTime.utc(2026);
      MobileCredentials load() =>
          MobileCredentials(root, clock: () => time)
            ..bind('https://phone.example');
      final store = load();
      String pair() => Uri.parse(store.openPairing()['url'] as String).fragment;
      final stale = pair(), first = pair();
      expect(store.exchange(stale), isNull);
      final grant = store.exchange(first)!;
      expect(store.exchange(first), isNull);
      expect(store.authorize(grant.session), grant.id);
      final expired = pair();
      time = time.add(const Duration(minutes: 31));
      expect(store.exchange(expired), isNull);
      expect(store.authorize(grant.session), isNull);
      final fresh = load();
      expect(fresh.renew(grant.device), isNotNull);
      fresh.bind('https://changed.example');
      expect(fresh.renew(grant.device), isNull);
      fresh.bind('https://phone.example');
      fresh.revoke(grant.id);
      expect(load().renew(grant.device), isNull);
      expect(
        File('${root.path}/devices.json').readAsStringSync(),
        isNot(contains(grant.device!)),
      );
    },
  );
  test(
    'desktop enables an isolated gateway, two phones pair and only the revoked socket closes',
    () async {
      sqfliteFfiInit();
      databaseFactory = databaseFactoryFfi;
      final root = Directory.systemTemp.createTempSync(
        'aliasagent_mobile_e2e_',
      );
      addTearDown(() => root.deleteSync(recursive: true));
      final tunnel = _LoopbackTunnel();
      final installedCodex = p.join(
        root.path,
        Platform.isWindows ? 'codex.exe' : 'codex',
      );
      final probedCommands = <String>[];
      final sidecar = FakeSidecar()
        ..stubBrowserScreenshot(
          '{"ok":true,"image":"fixture-screenshot","mime":"image/jpeg"}',
        )
        ..queueChunk('Paired context reply')
        ..queueDone();
      final core = await buildHeadlessCore(
        config: kGroupTestConfig,
        sidecar: sidecar,
        openDatabase: () => DatabaseService.openAt(root.path),
        configPath: '${root.path}/config.json',
        attachmentsDir: '${root.path}/attachments',
        codexDiscoveryEnvironment: CodexDiscoveryEnvironment(
          isWindows: Platform.isWindows,
          pathDirs: [root.path],
          appDataDir: null,
          localAppDataDir: null,
          userProfileDir: null,
          windowsAppsDirs: [],
          queryMsixInstallLocation: () async => null,
          isFile: (path) => path == installedCodex,
          runVersion: (executable, _) async {
            probedCommands.add(executable);
            return ProcessResult(0, 0, 'codex fixture', '');
          },
        ),
      );
      await core.start(
        mobileTunnel: () => tunnel,
        verifyMobileEndpoint: (_, _) async => true,
        webRoot: Directory('web/dist').absolute.path,
      );
      addTearDown(core.stop);
      final http = HttpClient();
      addTearDown(() => http.close(force: true));
      Future<({int code, String text, String cookie})> req(
        Uri uri, {
        String? body,
        String? origin,
        String? cookie,
      }) async {
        final r = await http.openUrl(body == null ? 'GET' : 'POST', uri);
        r.followRedirects = false;
        if (origin != null) r.headers.set('origin', origin);
        if (cookie != null) r.headers.set('cookie', cookie);
        if (body != null) r.write(body);
        final response = await r.close();
        return (
          code: response.statusCode,
          text: await utf8.decoder.bind(response).join(),
          cookie: response.cookies
              .map((c) => '${c.name}=${c.value}')
              .join('; '),
        );
      }

      Future<Map> control(String action, [Map body = const {}]) async {
        final r = await req(
          core.url.resolve('/mobile-control/$action'),
          body: jsonEncode(body),
          origin: core.url.origin,
        );
        expect(r.code, 200);
        return jsonDecode(r.text) as Map;
      }

      expect((await control('status'))['enabled'], false);
      expect(
        (await req(
          core.url.resolve('/mobile-control/enable'),
          body: '{}',
          origin: 'https://wrong.example',
        )).code,
        403,
      );
      final selectedClient = '${root.path}/approved/cpolar.exe';
      final matchingClient = '${root.path}/same-client/cpolar.exe';
      final differentClient = '${root.path}/unapproved/cpolar.exe';
      for (final entry in {
        selectedClient: 'trusted client fixture',
        matchingClient: 'trusted client fixture',
        differentClient: 'different client fixture',
      }.entries) {
        final file = File(entry.key);
        file.parent.createSync(recursive: true);
        file.writeAsStringSync(entry.value);
      }
      await control('enable', {'executable': selectedClient});
      expect((await control('status'))['origin'], tunnel.origin);
      Future<({int code, String text, String cookie})> remoteControl(
        String action,
        String cookie, [
        Map body = const {},
      ]) => req(
        tunnel.local.resolve('/mobile-control/$action'),
        body: jsonEncode(body),
        cookie: cookie,
        origin: tunnel.origin,
      );

      Future<String> pair({String? inviter}) async {
        final Map invitation;
        if (inviter == null) {
          invitation = await control('pair');
        } else {
          final result = await remoteControl('pair', inviter);
          expect(result.code, 200);
          invitation = jsonDecode(result.text) as Map;
        }
        final link = Uri.parse(invitation['url'] as String);
        final redeem = tunnel.local.resolve('/pair/exchange');
        final result = await req(
          redeem,
          body: link.fragment,
          origin: tunnel.origin,
        );
        expect(result.code, 204);
        expect(
          (await req(redeem, body: link.fragment, origin: tunnel.origin)).code,
          401,
        );
        return result.cookie;
      }

      final wsUrl = tunnel.local.replace(scheme: 'ws', path: '/ws').toString();
      Future<WebSocket> ws(String cookie, [String? origin]) =>
          WebSocket.connect(
            wsUrl,
            headers: {'origin': origin ?? tunnel.origin, 'cookie': cookie},
          );
      expect((await req(tunnel.local)).code, 303);
      expect((await req(tunnel.local.resolve('/generated-image'))).code, 401);
      await expectLater(ws(''), throwsA(isA<WebSocketException>()));
      final a = await pair(), b = await pair(inviter: a);
      await expectLater(
        ws(a, 'https://wrong.example'),
        throwsA(isA<WebSocketException>()),
      );
      expect(
        (await req(
          tunnel.local.resolve('/mobile-control/status'),
          body: '{}',
          cookie: a,
          origin: tunnel.origin,
        )).code,
        200,
      );
      for (final action in ['status', 'pair', 'revoke', 'enable', 'disable']) {
        final uri = tunnel.local.resolve('/mobile-control/$action');
        expect((await req(uri, body: '{}', origin: tunnel.origin)).code, 401);
        expect(
          (await req(
            uri,
            body: '{}',
            origin: 'https://wrong.example',
            cookie: a,
          )).code,
          403,
        );
      }
      final unapproved = await remoteControl('enable', a, {
        'executable': differentClient,
      });
      expect(unapproved.code, 400);
      expect(
        (await remoteControl('enable', a, {
          'executable': r'\\fixture.invalid\shared\cpolar.exe',
        })).code,
        400,
      );
      expect(
        (await control('status'))['options']['executable'],
        selectedClient,
      );
      final first = await ws(a), second = await ws(b);
      addTearDown(() => second.close());
      final stream = StreamIterator(second);
      final events = <Map>[];
      Future<Map> nextMessage() async {
        if (await stream.moveNext()) {
          final value = jsonDecode(stream.current as String) as Map;
          if (value['method'] == 'agent.event') {
            events.add(value['params'] as Map);
          }
          return value;
        }
        throw StateError('socket closed');
      }

      Future<Map> rpc(String name, [Map params = const {}]) async {
        second.add(
          jsonEncode({
            'jsonrpc': '2.0',
            'method': name,
            'id': 1,
            'params': params,
          }),
        );
        while (true) {
          final v = await nextMessage();
          if (v['id'] == 1) return v;
        }
      }

      expect((await rpc('core.shutdown'))['error']['code'], -32601);
      expect((await rpc('debug.stall'))['error']['code'], -32601);
      final config = (await rpc('config.get'))['result'] as Map;
      final provider = config['providers']['p'] as Map;
      expect(provider['hasApiKey'], true);
      expect(provider.containsKey('api_key'), false);
      expect(provider.containsKey('apiKey'), false);
      final saved =
          (await rpc('config.save', {
                'providers': {
                  'p': {'base_url': provider['baseUrl']},
                },
              }))['result']
              as Map;
      expect(saved['config']['providers']['p']['hasApiKey'], true);
      final configEvent = events.singleWhere(
        (event) => event['type'] == 'config.changed',
      );
      expect(configEvent['data'], isEmpty);
      Future<Map> saveCodexCommand(String command) => rpc('config.save', {
        'providers': {
          'p': {'base_url': provider['baseUrl']},
          'codex-fixture': {'kind': 'codex', 'command': command},
        },
      });
      expect(
        (await saveCodexCommand(differentClient))['error']['code'],
        -32602,
      );
      expect(
        (await saveCodexCommand(
          installedCodex,
        ))['result']['config']['providers']['codex-fixture']['command'],
        installedCodex,
      );
      expect(probedCommands, [installedCodex]);
      final templates = (await rpc('template.list'))['result'] as Map;
      expect(templates['fields'], contains('systemPrompt'));
      expect(
        (await rpc('template.derive', {
          'name': 'paired-template',
          'source': 'general',
          'changes': {'systemPrompt': 'Paired configuration'},
        }))['result']['template']['system_prompt'],
        'Paired configuration',
      );
      expect(
        (await rpc('scene.create', {'name': 'Paired scene'}))['result'],
        isNotNull,
      );
      expect(
        (await rpc('workspace.listDirs', {
          'path': root.path,
        }))['result']['directories'],
        isA<List>(),
      );
      expect(
        (await rpc('workspace.listDirs', {'path': false}))['error']['code'],
        -32602,
      );
      expect(
        (await rpc('group.workspaceDirectories', {
          'groupId': 'missing',
        }))['error'],
        isNotNull,
      );
      final group =
          (await rpc('group.create', {
                'workspace': root.path,
                'reactionsEnabled': false,
                'commonNotes': 'Shared notes',
              }))['result']['group']
              as Map;
      expect(group['commonNotes'], 'Shared notes');
      final groupId = group['id'];
      final member =
          (await rpc('group.member.add', {
                'groupId': groupId,
                'name': 'Fixture',
                'templateName': 'paired-template',
                'overrides': {'systemPromptAppend': 'Initial override'},
              }))['result']['member']
              as Map;
      expect(member['overrides']['systemPromptAppend'], 'Initial override');
      final updated =
          (await rpc('group.member.update', {
                'groupId': groupId,
                'memberId': member['id'],
                'overrides': {'systemPromptAppend': 'Updated override'},
              }))['result']['member']
              as Map;
      expect(updated['overrides']['systemPromptAppend'], 'Updated override');
      final handle = "$groupId::${member['id']}";
      for (var i = 0; i < 5; i++) {
        sidecar.queueChunkFor(handle, '等待有效交卷');
        sidecar.queueDoneFor(handle);
      }
      await core.groups.send(groupId: groupId, memberId: null, text: '@Fixture 请回应');
      await core.groups.waitForChain(groupId).timeout(kTestChainTimeout);
      final step = (await rpc('group.chain', {'groupId': groupId}))['result']['steps'].single;
      expect(step['canEnd'], true);
      final action = {'groupId': groupId, 'stepId': step['stepId'], 'attemptId': step['attemptId']};
      expect((await rpc('group.step.end', action))['result']['steps'].single['resolution'], 'ended');
      expect((await rpc('group.step.retry', action))['result']['steps'].single['canRetry'], false);
      expect(core.groups.chainOf(groupId).steps.single.toJson()['resolution'], 'ended');

      // The original paired socket never reads its acknowledgement. Another
      // connection using the same grant can query before that request arrives.
      final original = await ws(b);
      addTearDown(original.close);
      final receiptParams = {
        'sessionId': groupId,
        'clientSendId': 'paired-late-send',
      };
      final originalPayload = {
        'groupId': groupId,
        'speaker': member['id'],
        'text': 'Paired late send',
        'clientSendId': receiptParams['clientSendId'],
      };
      var originalRequests = 0;
      final readsBefore = sidecar.countOf('read_file');
      expect(
        (await rpc('send.status', receiptParams))['result']['status'],
        'unknown',
      );
      expect(originalRequests, 0);
      expect(sidecar.countOf('read_file'), readsBefore);
      sidecar
        ..stubReadFile('{"ok":true,"content":"saved content"}')
        ..queueToolCallFor(
          handle,
          jsonEncode({
            'type': 'tool_use',
            'id': 'paired-read',
            'name': 'read_file',
            'input': {'path': 'saved.txt'},
          }),
        )
        ..queueDoneFor(handle, stopReason: 'tool_use')
        ..queueGroupReactFor(
          handle,
          pass: false,
          message: 'Paired read complete',
        )
        ..queueDoneFor(handle);
      originalRequests++;
      original.add(
        jsonEncode({
          'jsonrpc': '2.0',
          'id': 42,
          'method': 'group.send',
          'params': originalPayload,
        }),
      );
      final deadline = DateTime.now().add(kTestChainTimeout);
      Map receipt;
      do {
        receipt = (await rpc('send.status', receiptParams))['result'] as Map;
        if (receipt['status'] != 'unknown') break;
        if (DateTime.now().isAfter(deadline))
          fail('Paired send was never accepted');
        await Future<void>.delayed(const Duration(milliseconds: 10));
      } while (true);
      await original.close();
      // Receipt acceptance can precede registration of the running group chain.
      // Observe this send's durable outcome from the other client after disconnect.
      final completionDeadline = DateTime.now().add(kTestChainTimeout);
      while (true) {
        final response = await rpc('send.status', receiptParams);
        expect(response['error'], isNull, reason: 'Read the paired send receipt');
        final task = response['result'] as Map;
        if (task['status'] == 'completed') break;
        if (!{'unknown', 'accepted', 'queued', 'running'}.contains(task['status']) ||
            DateTime.now().isAfter(completionDeadline)) {
          fail('Disconnected mobile task did not complete: ${task['status']}');
        }
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
      final beforeReconnect = (await rpc('group.chain', {
        'groupId': groupId,
      }))['result']['steps'].single;
      final reconnected = await ws(b);
      addTearDown(reconnected.close);
      final resumed = StreamIterator(reconnected);
      Future<Map> resumeRpc(String method, Map params, int id) async {
        reconnected.add(
          jsonEncode({
            'jsonrpc': '2.0',
            'id': id,
            'method': method,
            'params': params,
          }),
        );
        while (await resumed.moveNext().timeout(kTestChainTimeout)) {
          final response = jsonDecode(resumed.current as String) as Map;
          if (response['id'] == id) {
            expect(response['error'], isNull, reason: method);
            return response['result'] as Map;
          }
        }
        throw StateError('Reconnected socket closed');
      }

      final settled = await resumeRpc('send.status', receiptParams, 1);
      expect(settled['clientSendId'], receiptParams['clientSendId']);
      expect(settled['userSeq'], receipt['userSeq']);
      final resumedChain = await resumeRpc('group.chain', {
        'groupId': groupId,
      }, 2);
      final resumedStep = resumedChain['steps'].single;
      expect(resumedStep['stepId'], beforeReconnect['stepId']);
      expect(resumedStep['attemptId'], beforeReconnect['attemptId']);
      expect(resumedStep['triggerSeq'], settled['userSeq']);
      final history = await resumeRpc('message.query', {
        'sessionId': groupId,
        'pageSize': 50,
      }, 3);
      final messages = (history['messages'] as List).where(
        (row) => row['content'] == originalPayload['text'],
      );
      expect(messages.single['seq'], settled['userSeq']);
      expect(originalRequests, 1);
      expect(sidecar.countOf('read_file'), readsBefore + 1);
      await resumed.cancel();
      await reconnected.close();

      final directoryParams = {'groupId': groupId, 'path': root.path};
      Directory('${root.path}/selectable').createSync();
      File('${root.path}/private.txt').writeAsStringSync('fixture');
      final listing = (await rpc(
        'group.workspaceDirectories',
        directoryParams,
      ))['result'];
      final names = (listing['directories'] as List).map(
        (entry) => entry['name'],
      );
      expect(names, contains('selectable'));
      expect(names, isNot(contains('private.txt')));
      expect(
        (await rpc('group.setWorkspace', {
          'groupId': groupId,
          'workspace': '${root.path}/private.txt',
        }))['error'],
        isNotNull,
      );
      final sessionId =
          (await rpc('session.create', {
                'workspace': root.path,
                'agentType': 'paired-template',
                'overrides': {'systemPromptAppend': 'Single-chat override'},
              }))['result']['session']['id']
              as String;
      expect(
        (await rpc('session.setWorkspace', {
          'sessionId': sessionId,
          'workspace': '${root.path}/selectable',
        }))['result'],
        isNotNull,
      );
      expect(
        (await rpc('browser.screenshot', {
          'sessionId': sessionId,
        }))['result']['image'],
        'fixture-screenshot',
      );
      expect(
        (await rpc('context.detail', {
          'sessionId': sessionId,
          'capturedAt': 'no-current-snapshot',
        }))['error']['code'],
        -32602,
      );
      expect(sessionId, isNotEmpty);
      expect(
        (await rpc('agent.send', {
          'sessionId': sessionId,
          'text': 'Capture a paired context',
        }))['result'],
        isNotNull,
      );
      Map? snapshotEvent() => events
          .where(
            (event) =>
                event['sessionId'] == sessionId &&
                event['type'] == 'context.snapshot',
          )
          .lastOrNull;
      while (snapshotEvent() == null) {
        await nextMessage().timeout(const Duration(seconds: 5));
      }
      final snapshot = snapshotEvent()!['data'] as Map;
      expect(snapshot.containsKey('system'), false);
      final raw =
          (await rpc('context.detail', {
                'sessionId': sessionId,
                'capturedAt': snapshot['capturedAt'],
              }))['result']
              as Map;
      expect(raw['messages'], isA<List>());
      expect(raw['system'], isNotNull);
      const imageId = 'img_00000000-0000-4000-8000-000000000001';
      final png = base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAFgQIAHl6u2QAAAABJRU5ErkJggg==',
      );
      GeneratedImageStore.current.save(
        sessionId,
        null,
        png,
        reservedId: imageId,
      );
      await core.messageRepo.insert(
        sessionId: sessionId,
        role: 'assistant',
        content: '图片',
        attachmentIds: [imageId],
      );
      final imageUrl = tunnel.local.replace(
        path: '/generated-image',
        queryParameters: {'sessionId': sessionId, 'attachmentId': imageId},
      );
      expect((await req(imageUrl)).code, 401);
      final imageRequest = await http.getUrl(imageUrl);
      imageRequest.headers.set('cookie', b);
      final imageResult = await imageRequest.close();
      expect(imageResult.statusCode, 200);
      expect(
        await imageResult.fold<List<int>>([], (all, part) => all..addAll(part)),
        png,
      );
      final detached = File('${root.path}/attachments/unshared.png');
      detached.parent.createSync(recursive: true);
      detached.writeAsBytesSync(png);
      expect(
        (await rpc('attachment.read', {'path': detached.path}))['error'],
        isNotNull,
      );
      expect(
        (await rpc('profile.save', {
          'avatarPath': detached.path,
        }))['error']['code'],
        -32602,
      );
      final avatar =
          (await rpc('attachment.upload', {
                'filename': 'paired-avatar.png',
                'base64': base64Encode(png),
              }))['result']['path']
              as String;
      expect(
        (await rpc('profile.save', {
          'avatarPath': avatar,
        }))['result']['profile']['avatarPath'],
        avatar,
      );
      expect(
        (await rpc('config.get'))['result']['profile']['avatarPath'],
        avatar,
      );
      await core.messageRepo.insert(
        sessionId: sessionId,
        role: 'user',
        content: '附件',
        attachments: [detached.path],
      );
      expect(
        (await rpc('attachment.read', {
          'path': detached.path,
        }))['result']['base64'],
        base64Encode(png),
      );
      expect((await rpc('session.list'))['result']['sessions'], isNotEmpty);
      expect(
        (await rpc('reference.preview', {
          'sessionId': 'missing',
          'seq': 1,
          'target': 'secret.txt',
        }))['error'],
        isNotNull,
      );
      final closed = first.drain<void>();
      final id = (await control('status'))['devices'][0]['id'];
      expect((await remoteControl('revoke', b, {'id': id})).code, 200);
      await closed.timeout(const Duration(seconds: 5));
      expect(first.closeCode, 4003);
      expect(
        (await req(
          tunnel.local.resolve('/pair/renew'),
          body: '',
          origin: tunnel.origin,
          cookie: a,
        )).code,
        401,
      );
      expect((await rpc('core.ping'))['result']['ok'], true);
      expect((await remoteControl('pair', a)).code, 401);
      await stream.cancel();
      final changed = await remoteControl('enable', b, {
        'reservedSubdomain': 'paired-subdomain',
        'region': 'cn',
        'executable': matchingClient,
      });
      expect(changed.code, 202);
      for (var attempt = 0; attempt < 50; attempt++) {
        final status = await control('status');
        if (status['origin'] != null &&
            status['options']['reservedSubdomain'] == 'paired-subdomain') {
          break;
        }
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      final updatedTunnel = await control('status');
      expect(updatedTunnel['options']['executable'], matchingClient);
      expect(updatedTunnel['options']['reservedSubdomain'], 'paired-subdomain');
      expect(updatedTunnel['origin'], tunnel.origin);
      final renewed = await pair();
      expect((await remoteControl('disable', renewed)).code, 202);
      for (var attempt = 0; attempt < 50; attempt++) {
        if ((await control('status'))['enabled'] == false) break;
        await Future<void>.delayed(const Duration(milliseconds: 50));
      }
      expect((await control('status'))['enabled'], false);
    },
  );
}
