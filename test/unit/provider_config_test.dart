import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/models/provider_config.dart';

/// Provider 的 `kind` 与 Codex 专属字段（change `add-external-harness-agent` 任务 1.1）。
///
/// 覆盖：
///   - 旧 HTTP provider（无 `kind`）往返逐字不变，`toJson` 不新增键；
///   - Codex provider 允许没有 `api_key` / `base_url`，`kind` / `command` / 超时往返；
///   - 未知 `kind` 由上层拒绝，`fromJson` 不崩（这里只证明解析不抛错 + 支持值集合）；
///   - 超时缺省 / 非法回落，缺省与范围**复用 MCP 常量**（不另写数字）；
///   - 两个 Codex 条目结构不拒绝、各自 `command` 互不覆盖；
///   - HTTP provider 上的 Codex 专属键只忽略（有日志）不生效。
void main() {
  late List<String> logs;
  late void Function(String?, {int? wrapWidth}) originalDebugPrint;

  setUp(() {
    logs = <String>[];
    originalDebugPrint = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
  });

  tearDown(() {
    debugPrint = originalDebugPrint;
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  group('Provider kind 与 Codex 字段', () {
    test('旧 HTTP provider（无 kind）往返不变：toJson 不新增任何键', () {
      final json = {
        'api_key': 'sk-ant-secret',
        'base_url': 'https://api.anthropic.com',
      };
      final provider = ProviderConfig.fromJson(json, name: 'anthropic');
      obs('旧 HTTP provider：kind=${provider.kind} command=${provider.command} '
          'startup=${provider.startupTimeoutMs} shutdown=${provider.shutdownTimeoutMs}');
      expect(provider.kind, isNull);
      expect(provider.isExternal, isFalse);
      expect(provider.apiKey, 'sk-ant-secret');
      expect(provider.baseUrl, 'https://api.anthropic.com');
      expect(provider.command, isNull);
      expect(provider.startupTimeoutMs, kMcpDefaultConnectTimeoutMs);
      expect(provider.shutdownTimeoutMs, kMcpDefaultShutdownTimeoutMs);

      final round = provider.toJson();
      obs('旧 HTTP provider toJson=$round');
      expect(round, equals(json),
          reason: 'HTTP provider 的序列化必须与引入 kind 之前逐字一致');
      expect(round.containsKey('kind'), isFalse);
      expect(round.containsKey('command'), isFalse);
      expect(round.containsKey('startup_timeout_ms'), isFalse);
      expect(round.containsKey('shutdown_timeout_ms'), isFalse);
      expect(logs, isEmpty, reason: '没有 Codex 键就不该有回落日志');
    });

    test('kind 为空串 = HTTP（不写回 kind）', () {
      final provider = ProviderConfig.fromJson({
        'kind': '',
        'api_key': 'sk-x',
        'base_url': 'https://x.example',
      }, name: 'empty-kind');
      obs('kind=""：kind=${provider.kind} isExternal=${provider.isExternal} '
          'toJson=${provider.toJson()}');
      expect(provider.kind, isNull, reason: '空串语义 = HTTP，按缺席处理');
      expect(provider.toJson().containsKey('kind'), isFalse);
      expect(provider.toJson().containsKey('api_key'), isTrue);
    });

    test('Codex provider 无 api_key/base_url 往返：只写 kind/command/超时', () {
      final provider = ProviderConfig.fromJson({
        'kind': 'codex',
        'command': r'C:\Program Files\WindowsApps\OpenAI.Codex_x\app\resources\codex.exe',
        'startup_timeout_ms': 12000,
        'shutdown_timeout_ms': 800,
      }, name: 'codex-local');
      obs('Codex provider：kind=${provider.kind} command=${provider.command} '
          'startup=${provider.startupTimeoutMs} shutdown=${provider.shutdownTimeoutMs} '
          'apiKey=${provider.apiKey} baseUrl=${provider.baseUrl}');
      expect(provider.isExternal, isTrue);
      expect(provider.isCodex, isTrue);
      expect(provider.apiKey, isEmpty);
      expect(provider.baseUrl, isEmpty);
      expect(provider.startupTimeoutMs, 12000);
      expect(provider.shutdownTimeoutMs, 800);

      final round = provider.toJson();
      obs('Codex provider toJson=$round');
      expect(round['kind'], 'codex');
      expect(round['command'], contains('codex.exe'));
      expect(round['startup_timeout_ms'], 12000);
      expect(round['shutdown_timeout_ms'], 800);
      expect(round.containsKey('api_key'), isFalse);
      expect(round.containsKey('base_url'), isFalse);
      expect(logs, isEmpty);
    });

    test('Codex provider 省略 command：toJson 不写 command（缺省 = 自动发现链）', () {
      final provider =
          ProviderConfig.fromJson({'kind': 'codex'}, name: 'codex-auto');
      final round = provider.toJson();
      obs('Codex 无 command toJson=$round');
      expect(provider.command, isNull);
      expect(round.containsKey('command'), isFalse,
          reason: '缺省 command 用自动发现链，不能写一个假命令');
      expect(round['startup_timeout_ms'], kMcpDefaultConnectTimeoutMs);
      expect(round['shutdown_timeout_ms'], kMcpDefaultShutdownTimeoutMs);
    });

    test('未知 kind：fromJson 不崩、不被当成 HTTP，支持值只有 codex', () {
      // 手误 / 未实现的值：解析阶段必须活着（否则整个应用启动失败），
      // 由 provider 保存 / 配置校验 / 候选预检拒绝。
      final gemini = ProviderConfig.fromJson({'kind': 'gemini'}, name: 'g');
      final claude =
          ProviderConfig.fromJson({'kind': 'claude-code'}, name: 'c');
      obs('未知 kind：gemini.kind=${gemini.kind} claude.kind=${claude.kind} '
          'isExternal=${gemini.isExternal} 支持值=$kExternalProviderKinds');
      expect(gemini.kind, 'gemini');
      expect(claude.kind, 'claude-code');
      expect(gemini.isExternal, isTrue,
          reason: '非空 kind 不能被静默当成 HTTP provider');
      expect(gemini.isCodex, isFalse);
      expect(kExternalProviderKinds, {'codex'});

      final errors = [
        gemini.kindValidationError,
        claude.kindValidationError,
      ].whereType<String>().toList();
      obs('未知 kind 的可归因错误=$errors');
      expect(errors, hasLength(2));
      expect(errors.first, contains('gemini'));
      expect(errors.first, contains('codex'));
    });

    test('超时缺省 / 非法回落：复用 MCP 常量且逐键留日志（点名 provider 与原始值）', () {
      // 常量本身必须还是 MCP 那一套（不另编数字）。
      expect(kMcpDefaultConnectTimeoutMs, 60000);
      expect(kMcpDefaultShutdownTimeoutMs, 5000);

      final provider = ProviderConfig.fromJson({
        'kind': 'codex',
        'startup_timeout_ms': 0,
        'shutdown_timeout_ms': 'soon',
      }, name: 'codex-bad');
      obs('非法超时 ⇒ startup=${provider.startupTimeoutMs} '
          'shutdown=${provider.shutdownTimeoutMs}；日志=$logs');
      expect(provider.startupTimeoutMs, kMcpDefaultConnectTimeoutMs);
      expect(provider.shutdownTimeoutMs, kMcpDefaultShutdownTimeoutMs);
      final joined = logs.join('\n');
      expect(joined, contains('codex-bad'), reason: '日志必须点名该 provider');
      expect(joined, contains('startup_timeout_ms'));
      expect(joined, contains('0'));
      expect(joined, contains('shutdown_timeout_ms'));
      expect(joined, contains('soon'));
    });

    test('超时合法边界沿用 MCP 范围（越界回落、边界保留）', () {
      final low = ProviderConfig.fromJson({
        'kind': 'codex',
        'startup_timeout_ms': kMcpMinConnectTimeoutMs,
        'shutdown_timeout_ms': kMcpMinShutdownTimeoutMs,
      }, name: 'codex-low');
      obs('下边界 ⇒ ${low.startupTimeoutMs}/${low.shutdownTimeoutMs}');
      expect(low.startupTimeoutMs, kMcpMinConnectTimeoutMs);
      expect(low.shutdownTimeoutMs, kMcpMinShutdownTimeoutMs);

      logs.clear();
      final high = ProviderConfig.fromJson({
        'kind': 'codex',
        'startup_timeout_ms': kMcpMaxConnectTimeoutMs + 1,
        'shutdown_timeout_ms': kMcpMaxShutdownTimeoutMs + 1,
      }, name: 'codex-high');
      obs('越界 ⇒ ${high.startupTimeoutMs}/${high.shutdownTimeoutMs}；日志=$logs');
      expect(high.startupTimeoutMs, kMcpDefaultConnectTimeoutMs);
      expect(high.shutdownTimeoutMs, kMcpDefaultShutdownTimeoutMs);
      expect(logs.join('\n'), contains('codex-high'));
    });

    test('两个 Codex 条目：结构不拒绝、各自 command 往返保真、互不覆盖', () {
      final config = AppConfig.fromJson({
        'version': 1,
        'providers': {
          'codex-a': {
            'kind': 'codex',
            'command': r'C:\tools\a\codex.exe',
          },
          'codex-b': {
            'kind': 'codex',
            'command': r'C:\tools\b\codex.exe',
            'startup_timeout_ms': 3000,
          },
        },
        'agent_types': {},
      });
      obs('两个 Codex provider：${config.providers.keys.toList()} '
          'a=${config.providers['codex-a']?.command} '
          'b=${config.providers['codex-b']?.command}');
      expect(config.providers.keys.toSet(), {'codex-a', 'codex-b'});
      expect(config.providers['codex-a']!.command, r'C:\tools\a\codex.exe');
      expect(config.providers['codex-b']!.command, r'C:\tools\b\codex.exe');
      expect(config.providers['codex-b']!.startupTimeoutMs, 3000);

      final round = AppConfig.fromJson(config.toJson());
      obs('两个 Codex provider 重新读回：a=${round.providers['codex-a']?.command} '
          'b=${round.providers['codex-b']?.command}');
      expect(round.providers['codex-a']!.command, r'C:\tools\a\codex.exe');
      expect(round.providers['codex-b']!.command, r'C:\tools\b\codex.exe');
      expect(round.providers['codex-a']!.toJson().containsKey('api_key'), isFalse);
      expect(round.providers['codex-b']!.toJson().containsKey('api_key'), isFalse);
    });

    test('Codex provider 上的 models / discovered_at 与 HTTP 共用同一解析', () {
      final provider = ProviderConfig.fromJson({
        'kind': 'codex',
        'models': [
          {'id': 'gpt-x', 'display_name': 'GPT X'},
        ],
        'discovered_at': '2026-12-04T00:00:00.000Z',
      }, name: 'codex-catalog');
      obs('Codex 目录：${provider.models.map((m) => m.id).toList()} '
          'discoveredAt=${provider.discoveredAt}');
      expect(provider.models.single.id, 'gpt-x');
      expect(provider.discoveredAt, '2026-12-04T00:00:00.000Z');
      final round = ProviderConfig.fromJson(provider.toJson(),
          name: 'codex-catalog');
      expect(round.models.single.id, 'gpt-x');
      expect(round.discoveredAt, '2026-12-04T00:00:00.000Z');
    });

    test('HTTP provider 上的 Codex 专属键：只忽略并留日志，不影响 HTTP 行为', () {
      final provider = ProviderConfig.fromJson({
        'api_key': 'sk-x',
        'base_url': 'https://x.example',
        'command': r'C:\tools\codex.exe',
        'startup_timeout_ms': 1234,
        'shutdown_timeout_ms': 567,
      }, name: 'http-with-codex-keys');
      obs('HTTP + Codex 键 ⇒ kind=${provider.kind} command=${provider.command} '
          'startup=${provider.startupTimeoutMs} 日志=$logs');
      expect(provider.isExternal, isFalse);
      expect(provider.command, isNull);
      expect(provider.startupTimeoutMs, kMcpDefaultConnectTimeoutMs);
      expect(provider.shutdownTimeoutMs, kMcpDefaultShutdownTimeoutMs);
      final joined = logs.join('\n');
      expect(joined, contains('http-with-codex-keys'));
      expect(joined, contains('command'));
      expect(joined, contains('startup_timeout_ms'));
      expect(joined, contains('shutdown_timeout_ms'));

      final round = provider.toJson();
      expect(round, {
        'api_key': 'sk-x',
        'base_url': 'https://x.example',
      });
    });

    test('copyWith 保真 kind / command / 两个超时；显式清除 command', () {
      final base = ProviderConfig.fromJson({
        'kind': 'codex',
        'command': r'C:\tools\codex.exe',
        'startup_timeout_ms': 2000,
        'shutdown_timeout_ms': 300,
      }, name: 'codex-copy');
      final next = base.copyWith(startupTimeoutMs: 9000);
      obs('copyWith 后：kind=${next.kind} command=${next.command} '
          'startup=${next.startupTimeoutMs} shutdown=${next.shutdownTimeoutMs}');
      expect(next.kind, 'codex');
      expect(next.command, r'C:\tools\codex.exe');
      expect(next.startupTimeoutMs, 9000);
      expect(next.shutdownTimeoutMs, 300);

      final cleared = next.copyWith(clearCommand: true);
      obs('清除 command 后 toJson=${cleared.toJson()}');
      expect(cleared.command, isNull);
      expect(cleared.toJson().containsKey('command'), isFalse);
    });
  });
}
