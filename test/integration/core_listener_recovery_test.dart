import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'helpers/external_group_harness.dart';
import 'helpers/group_core_harness.dart';

// Optional local acceptance probe. No model turn or account credentials are
// required to ask the installed Codex for its own thread's catalog.
Future<void> checkInstalledCatalog(
  Directory root,
  Uri endpoint, {
  required bool ready,
}) async {
  final exe = Platform.environment['ALIASAGENT_PROBE_CODEX'];
  if (exe == null) return;
  final shellProbe = await Process.run('pwsh', [
    '-NoProfile',
    '-NonInteractive',
    '-Command',
    "Add-Type -Path (Resolve-Path 'shell/dist/AliasAgent.Desktop.dll')\n"
        r'$probe = [AliasAgent.Desktop.CorePingClient]::new($null,$null)'
        '\n\$probe.PingAsync(${endpoint.port},[timespan]::FromSeconds(3),'
        '[threading.CancellationToken]::None).GetAwaiter().GetResult()',
  ]);
  expect(shellProbe.exitCode, 0);
  expect(shellProbe.stdout.toString().trim(), ready ? 'Ok' : 'NotResponding');
  final home = await Directory(p.join(root.path, 'probe-home')).create();
  final process = await Process.start(
    exe,
    ['-c', 'mcp_servers.aliasagent.url="$endpoint"', 'app-server'],
    workingDirectory: root.path,
    environment: {
      'CODEX_HOME': home.path,
      'NO_PROXY': '127.0.0.1,localhost',
      'CODEX_SQLITE_HOME': home.path,
    },
  );
  const timeout = Duration(seconds: 30);
  final client = AppServerClient.attach(
    process,
    label: 'catalog-probe',
    startupTimeout: timeout,
  );
  try {
    await client.handshake();
    final thread = await client.request(
      'thread/start',
      params: {'cwd': root.path, 'ephemeral': true},
      timeout: timeout,
    );
    final status = await client.request(
      'mcpServerStatus/list',
      params: {
        'threadId': thread['thread']['id'],
        'serverName': 'aliasagent',
        'detail': 'toolsAndAuthOnly',
      },
      timeout: timeout,
    );
    final servers = (status['data'] as List).where(
      (s) => s['name'] == 'aliasagent',
    );
    final tools = servers.isEmpty ? null : servers.first['tools'];
    expect(tools is Map && tools.containsKey('group_route'), ready);
    if (!ready) {
      expect(
        client.memberMcpInitFailureCount(endpoint.toString()),
        greaterThan(0),
      );
    }
    // ignore: avoid_print
    print('loopback port=${endpoint.port} pid=$pid shellPing=${shellProbe.stdout.toString().trim()} '
        'codexGroupRoute=$ready');
  } finally {
    await client.closeInput();
    await process.exitCode.timeout(
      timeout,
      onTimeout: () {
        process.kill();
        return process.exitCode;
      },
    );
    client.dispose();
  }
}

void main() {
  test(
    'lost loopback listener recovers on the same port with a live group',
    () async {
      final outer = Zone.current;
      final allowRebind = Completer<void>();
      ServerSocket? original;
      await IOOverrides.runZoned(
        () async {
          final h = await ExternalGroupHarness.start(
            monitorHealth: true,
            reactScript: 'route-empty',
          );
          try {
            final group = await h.createGroup(
              reactionsEnabled: true,
              maxRounds: 1,
            );
            final owner = await h.addMember(
              group,
              'Owner',
              templateName: 'external',
            );
            await h.addMember(group, 'Worker');
            await h.ws.request('group.update', {
              'groupId': group,
              'ownerMemberId': owner,
            });
            final wsUrl = h.core.websocketUrl;
            final token = h.core.externalMcpServer!.tokens.issue(
              groupId: group,
              memberId: owner,
            );
            final mcp = h.core.url.replace(path: '/mcp/$token');

            Future<Map> rpc(String method) async {
              final client = HttpClient()..findProxy = (_) => 'DIRECT';
              try {
                final request = await client.postUrl(mcp);
                request.headers.contentType = ContentType.json;
                request.write(
                  jsonEncode({'jsonrpc': '2.0', 'id': 1, 'method': method}),
                );
                final response = await request.close();
                return jsonDecode(await utf8.decoder.bind(response).join())
                    as Map;
              } finally {
                client.close(force: true);
              }
            }

            expect((await rpc('initialize'))['result'], isA<Map>());
            await original!.close();
            final ping = await h.ws.request('core.ping');
            expect(ping['result']['ok'], true);
            await expectLater(
              WsRpcClient.connect(wsUrl),
              throwsA(isA<SocketException>()),
            );
            await expectLater(
              rpc('initialize'),
              throwsA(isA<SocketException>()),
            );
            await checkInstalledCatalog(h.root, mcp, ready: false);
            final hb = File(p.join(h.root.path, 'core.heartbeat'));
            final before = hb.readAsStringSync();
            await h.ws.request('group.send', {
              'groupId': group,
              'text': 'first trigger',
            });
            final failed = await h.waitForChain(group);
            expect(failed['routingDecisions'], isEmpty);
            expect(
              (failed['steps'] as List).single['error'],
              contains('本地工具服务'),
            );
            expect(h.turnInputs(), isEmpty);
            expect(hb.readAsStringSync(), isNot(before));
            expect(
              h.appServerRequests().any(
                (r) => r['payload']?['method'] == 'mcpServerStatus/list',
              ),
              true,
            );
            allowRebind.complete();
            WsRpcClient? fresh;
            for (var i = 0; i < 24 && fresh == null; i++) {
              try {
                fresh = await WsRpcClient.connect(wsUrl);
              } on SocketException {
                await Future<void>.delayed(const Duration(milliseconds: 50));
              }
            }
            expect(
              fresh,
              isNotNull,
              reason: 'same endpoint must accept new connections',
            );
            await fresh!.close();
            final tools = (await rpc('tools/list'))['result']['tools'] as List;
            expect(tools.map((t) => t['name']), contains('group_route'));
            await checkInstalledCatalog(h.root, mcp, ready: true);
            await h.ws.request('group.send', {
              'groupId': group,
              'text': 'second trigger',
            });
            final recovered = await h.waitForChain(group);
            expect(recovered['routingDecisions'], hasLength(1));
            expect(h.turnInputs(), hasLength(1));
          } finally {
            if (!allowRebind.isCompleted) allowRebind.complete();
            await h.stop();
          }
        },
        serverSocketBind:
            (
              address,
              port, {
              backlog = 0,
              v6Only = false,
              shared = false,
            }) async {
              if (original != null) await allowRebind.future;
              final socket = await outer.run(
                () => ServerSocket.bind(
                  address,
                  port,
                  backlog: backlog,
                  v6Only: v6Only,
                  shared: shared,
                ),
              );
              original ??= socket;
              return socket;
            },
      );
    },
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
