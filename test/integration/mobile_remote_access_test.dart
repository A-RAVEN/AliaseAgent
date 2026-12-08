import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:alias_agent/core/mobile_credentials.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/tool_catalog.dart';
import 'package:flutter_test/flutter_test.dart';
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
            if (line.startsWith('https://127.0.0.1:')) {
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
      final core = await buildHeadlessCore(
        config: kGroupTestConfig,
        sidecar: FakeSidecar(),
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
      await control('enable');
      expect((await control('status'))['origin'], tunnel.origin);
      Future<String> pair() async {
        final link = Uri.parse((await control('pair'))['url'] as String);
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
      final a = await pair(), b = await pair();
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
        404,
      );
      final first = await ws(a), second = await ws(b);
      addTearDown(() => second.close());
      final stream = StreamIterator(second);
      Future<Map> rpc(String name, [Map params = const {}]) async {
        second.add(
          jsonEncode({
            'jsonrpc': '2.0',
            'method': name,
            'id': 1,
            'params': params,
          }),
        );
        while (await stream.moveNext()) {
          final v = jsonDecode(stream.current as String) as Map;
          if (v['id'] == 1) return v;
        }
        throw StateError('socket closed');
      }

      expect((await rpc('core.shutdown'))['error']['code'], -32601);
      expect((await rpc('workspace.listDirs'))['error']['code'], -32601);
      expect(
        (await rpc('group.workspaceDirectories', {
          'groupId': 'missing',
        }))['error'],
        isNotNull,
      );
      final groupId = (await rpc('group.create'))['result']['group']['id'];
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
      expect(
        (await rpc('session.create', {'workspace': root.path}))['error'],
        isNotNull,
      );
      final sessionId =
          (await rpc('session.create'))['result']['session']['id'] as String;
      expect(sessionId, isNotEmpty);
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
      await control('revoke', {'id': id});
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
      await stream.cancel();
      await control('disable');
      expect((await control('status'))['enabled'], false);
    },
  );
}
