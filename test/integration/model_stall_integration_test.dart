// 模型流停滞的集成测试（change `core-health-watchdog` 任务 4.2）。
//
// 两件事都对「假网关」做（不是 mock 探测器）：
//   ① 静默网关：accept 了请求、**一个字节都不回**、也不断连 ⇒ 有界时间内出现停滞 WARN，
//      且归因字段齐全（provider / model / 用途 / 已等待 / 已收字节）；
//   ② 正常流式：网关按小间隔吐合法 SSE `content_block_delta` ⇒ **不许**误报。
//
// 起真核心（真 sidecar.dll、真 HTTP 到本进程里的假网关），临时 USERPROFILE / config / lock。
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'core_health_support.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[stall-it] $label: $value');
}

/// 假网关：要么静默挂着，要么按间隔吐合法 SSE 增量。
class FakeGateway {
  FakeGateway._(this.server);

  final HttpServer server;
  final List<HttpRequest> _held = <HttpRequest>[];
  int get port => server.port;
  int accepted = 0;

  static Future<FakeGateway> start({
    required bool silent,
    int chunkIntervalMs = 400,
    int chunks = 6,
  }) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final gateway = FakeGateway._(server);
    server.listen((request) async {
      gateway.accepted++;
      if (silent) {
        // 收下请求就挂着：不回数据、不断连。
        gateway._held.add(request);
        return;
      }

      request.response.statusCode = 200;
      request.response.headers.contentType = ContentType('text', 'event-stream', charset: 'utf-8');
      // 合法的 Anthropic 流：message_start → N 个 text_delta → message_stop。
      request.response.write('data: {"type":"message_start"}\n\n');
      for (var i = 0; i < chunks; i++) {
        await Future<void>.delayed(Duration(milliseconds: chunkIntervalMs));
        request.response.write(
            'data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"块$i"}}\n\n');
        await request.response.flush();
      }

      request.response.write('data: {"type":"message_stop"}\n\n');
      await request.response.flush();
      await request.response.close();
    });
    return gateway;
  }

  Future<void> close() async {
    for (final request in _held) {
      try {
        await request.response.close();
      } catch (_) {}
    }
    _held.clear();
    try {
      await server.close(force: true);
    } catch (_) {}
  }
}

String _configJson(FakeGateway gateway) => jsonEncode({
      'version': 1,
      'providers': {
        'fake': {
          'api_key': 'stall-it-key',
          'base_url': 'http://127.0.0.1:${gateway.port}',
        },
      },
      'agent_types': {
        'general': {
          'provider': 'fake',
          'model': 'stall-it-model',
          'system_prompt': '你是停滞集成测试的模板。',
          'tools': <String>[],
          'max_context_tokens': 200000,
        },
      },
      'core': {
        'health': {
          'ping_interval_ms': 500,
          'ping_timeout_ms': 400,
          'ping_failures': 3,
          // model_stall_ms 的合法下界是 5000（spec 表），这里取它。
          'model_stall_ms': 5000,
          'heartbeat_interval_ms': 1000,
          'vm_service': false,
        },
      },
    });

void main() {
  test('静默网关：有界时间内出现归因齐全的停滞 WARN，同期 ping 仍通', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final gateway = await FakeGateway.start(silent: true);
    final home = healthTempHome('stall_silent');
    final configPath = p.join(home.path, 'config.json');
    File(configPath).writeAsStringSync(_configJson(gateway));
    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      _obs('就绪行', ready);
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}');

      final created = await core.rpc(port, 'session.create', {'title': '停滞集成'});
      final sessionId =
          ((created!['result'] as Map)['session'] as Map)['id'] as String;
      _obs('会话', sessionId);

      // `agent.send` 整轮结束才回包 ⇒ 静默网关下它永远不回，所以不 await。
      final sendSocket = await core.fireAndForget(
          port, 'agent.send', {'sessionId': sessionId, 'text': '请等上游（静默网关）'});
      expect(sendSocket, isNotNull);

      final warnLine = await core.waitForLine('模型流停滞',
          timeout: const Duration(seconds: 40));
      _obs('WARN 行', warnLine);
      expect(warnLine, isNotNull,
          reason: '静默网关超过 model_stall_ms 仍无 WARN（停滞探测器没接线）：${core.stdoutText}');
      for (final anchor in const [
        'provider=fake',
        'model=stall-it-model',
        '用途=',
        '已等待=',
        '已收字节=',
      ]) {
        _obs('WARN 是否含 $anchor', warnLine!.contains(anchor));
        expect(warnLine, contains(anchor), reason: 'WARN 缺少归因字段 $anchor');
      }

      // 同期 ping 仍通：说明这不是假死（事件循环活着，D 类不归 B 管）。
      final ping = await core.rpc(port, 'core.ping', null, const Duration(seconds: 10));
      _obs('core.ping', ping?['result']);
      expect(ping, isNotNull);
      expect((ping!['result'] as Map)['ok'], isTrue);

      await sendSocket!.close();
    } finally {
      await core.killAndWait();
      await gateway.close();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));

  test('正常流式（合法 SSE 小间隔增量）不误报停滞', () async {
    final prerequisite = await healthSubprocessPrerequisite();
    if (prerequisite != null) {
      _obs('跳过（环境不满足）', prerequisite);
      return;
    }

    final gateway = await FakeGateway.start(silent: false, chunkIntervalMs: 400, chunks: 8);
    final home = healthTempHome('stall_stream');
    final configPath = p.join(home.path, 'config.json');
    File(configPath).writeAsStringSync(_configJson(gateway));
    final port = await healthFreePort();
    final core = await HealthCoreProcess.start(
      tempHome: home.path,
      configPath: configPath,
      lockPath: p.join(home.path, 'core.lock'),
      port: port,
    );
    try {
      final ready = await core.waitForLine(RegExp('http://127\\.0\\.0\\.1:$port'));
      expect(ready, isNotNull, reason: '核心没有就绪：${core.stdoutText}');
      final created = await core.rpc(port, 'session.create', {'title': '流式正常'});
      final sessionId = ((created!['result'] as Map)['session'] as Map)['id'] as String;

      // 这一轮的流会正常结束（message_stop）⇒ `agent.send` 会在有界时间内回包。
      final send = await core.rpc(
          port, 'agent.send', {'sessionId': sessionId, 'text': '给我几块流式文本'},
          const Duration(seconds: 40));
      _obs('agent.send 回包', send == null ? '(超时)' : (send['result'] as Map?)?.keys.toList());
      expect(send, isNotNull, reason: '正常流式下 agent.send 应当结束（message_stop）');
      _obs('假网关被请求次数', gateway.accepted);
      expect(gateway.accepted, greaterThanOrEqualTo(1));

      // 流已经走过 ⇒ 再观察 6 秒（> model_stall_ms），确认没有误报。
      await Future<void>.delayed(const Duration(seconds: 6));

      final warnings = core.stdoutLines
          .where((line) => line.contains('模型流停滞'))
          .toList();
      _obs('停滞 WARN 条数', warnings.length);
      expect(warnings, isEmpty,
          reason: 'token 间隔 400ms 远低于 5000ms 阈值，不许误报：$warnings');
    } finally {
      await core.killAndWait();
      await gateway.close();
      try {
        home.deleteSync(recursive: true);
      } catch (_) {}
    }
  }, timeout: const Timeout(Duration(minutes: 5)));
}
