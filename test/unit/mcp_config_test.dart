// `mcp` 配置块的单元测试（change `add-mcp-client` 任务 2.1，先红后绿）。
//
// 覆盖哪几件事（每条都能在实现坏掉时变红）：
//   ① stdio 项解析出 command / args / env / cwd 与传输类型；
//   ② HTTP 项解析出 url / headers；
//   ③ 六种非法写法（同给 command+url、都不给、名字非法、args 不是字符串数组、
//      env 不是字符串映射、enabled 不是布尔）**每种都点名「服务器名 + 键 + 原因」**，
//      且同一份配置里的合法项照常解析（局部失效不拖垮其它项）；
//   ④ 三个超时的缺省值 = 60000 / 120000 / 5000；写成 0、负数、字符串、越界 ⇒ 回落
//      缺省并各留一行日志；
//   ⑤ `enabled` 缺省 true，false 可读；
//   ⑥ `McpConfig.isEmpty` 对 null / 空 servers 为真；
//   ⑦ `AppConfig.fromJson` / `toJson` / `copyWith` 保真 `mcp` 块（含 env / headers /
//      enabled），没有内容时不写空块。
//
// 日志捕获方式照 `app_config_core_port_test.dart`：本用例自己重赋可复位的
// `debugPrint` shim，并在每个用例前清掉「已报过一次」的静态标志。
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/mcp_config.dart';

/// 抓一段同步代码里的 `debugPrint` 输出（之后一定恢复原函数）。
List<String> _captureLogs(void Function() body) {
  final captured = <String>[];
  final original = debugPrint;
  debugPrint = (String? message, {int? wrapWidth}) {
    if (message != null) captured.add(message);
  };
  try {
    body();
  } finally {
    debugPrint = original;
  }
  return captured;
}

void main() {
  setUp(McpConfig.resetLogReportsForTests);

  Map<String, dynamic> jsonWithServers(Map<String, dynamic> servers) =>
      <String, dynamic>{'servers': servers};

  group('传输推断与字段（① ②）', () {
    test('stdio 项解析出 command / args / env / cwd 与传输类型', () {
      final config = McpConfig.fromJson(jsonWithServers({
        'filesystem': <String, dynamic>{
          'command': 'npx',
          'args': <String>['-y', '@modelcontextprotocol/server-filesystem', r'E:\work'],
          'env': <String, String>{'EXPLICIT_KEY': 'v'},
          'cwd': r'E:\work',
        },
      }));
      final server = config.servers['filesystem'];
      // ignore: avoid_print
      print('[mcp 配置] 解析结果 servers=${config.servers.keys.toList()} '
          'invalid=${config.invalid}');
      expect(config.invalid, isEmpty);
      expect(server, isNotNull);
      expect(server!.transport, McpTransportKind.stdio);
      expect(server.command, 'npx');
      expect(server.args, ['-y', '@modelcontextprotocol/server-filesystem', r'E:\work']);
      expect(server.env, {'EXPLICIT_KEY': 'v'});
      expect(server.cwd, r'E:\work');
      expect(server.url, isNull);
      expect(server.enabled, isTrue, reason: 'enabled 缺省 true');
    });

    test('HTTP 项解析出 url / headers', () {
      final config = McpConfig.fromJson(jsonWithServers({
        'remote': <String, dynamic>{
          'url': 'https://example.com/mcp',
          'headers': <String, String>{'Authorization': 'Bearer x'},
        },
      }));
      final server = config.servers['remote'];
      // ignore: avoid_print
      print('[mcp 配置] 解析结果 servers=${config.servers.keys.toList()} '
          'invalid=${config.invalid}');
      expect(config.invalid, isEmpty);
      expect(server, isNotNull);
      expect(server!.transport, McpTransportKind.streamableHttp);
      expect(server.url, 'https://example.com/mcp');
      expect(server.headers, {'Authorization': 'Bearer x'});
      expect(server.command, isNull);
    });
  });

  group('非法项可归因且局部化（③）', () {
    /// 一份「一坏一好」的配置：坏项要给出 名字+键+原因，好项必须仍在 servers 里。
    void expectInvalid(String name, Map<String, dynamic> bad, String expectFragment) {
      final config = McpConfig.fromJson(jsonWithServers({
        name: bad,
        'good': <String, dynamic>{'command': 'node', 'args': <String>['ok.js']},
      }));
      // ignore: avoid_print
      print('[mcp 配置] 非法项 "$name" 的归因=${config.invalid[name]}；'
          '合法项还在=${config.servers.containsKey('good')}');
      expect(config.servers.containsKey('good'), isTrue,
          reason: '一项坏不许拖垮其它项');
      expect(config.servers.containsKey(name), isFalse);
      final reason = config.invalid[name];
      expect(reason, isNotNull, reason: '非法项必须被记录（不能静默丢弃）');
      expect(reason, contains(name), reason: '失败信息必须点名服务器名');
      expect(reason, contains(expectFragment),
          reason: '失败信息必须点名键与原因（实际：$reason）');
    }

    test('同时给 command 与 url', () {
      expectInvalid(
        'both',
        <String, dynamic>{'command': 'node', 'url': 'https://example.com/mcp'},
        'command',
      );
      final config = McpConfig.fromJson(jsonWithServers({
        'both': <String, dynamic>{
          'command': 'node',
          'url': 'https://example.com/mcp'
        },
      }));
      expect(config.invalid['both'], contains('url'));
    });

    test('两者都不给', () {
      expectInvalid('neither', <String, dynamic>{'args': <String>['x']}, 'command');
    });

    test('服务器名含空格 / 中文 / 33 字符', () {
      for (final badName in ['bad name', '中文名', 'a' * 33]) {
        final config = McpConfig.fromJson(jsonWithServers({
          badName: <String, dynamic>{'command': 'node'},
          'good': <String, dynamic>{'command': 'node'},
        }));
        final reason = config.invalid[badName];
        // ignore: avoid_print
        print('[mcp 配置] 名字 "$badName" 的归因=$reason');
        expect(reason, isNotNull, reason: '非法服务器名必须被记录');
        expect(reason, contains(badName), reason: '必须点名服务器名');
        expect(reason, contains('A-Za-z0-9_-'),
            reason: '原因要说明允许的字符集与长度（实际：$reason）');
        expect(config.servers.containsKey('good'), isTrue);
      }
    });

    test('args 不是字符串数组', () {
      expectInvalid(
        'badargs',
        <String, dynamic>{'command': 'node', 'args': <Object>[1, 2]},
        'args',
      );
    });

    test('env 不是字符串映射', () {
      expectInvalid(
        'badenv',
        <String, dynamic>{
          'command': 'node',
          'env': <String, dynamic>{'A': 1}
        },
        'env',
      );
    });

    test('enabled 不是布尔', () {
      expectInvalid(
        'badenabled',
        <String, dynamic>{'command': 'node', 'enabled': 'yes'},
        'enabled',
      );
    });

    test('servers 不是对象 ⇒ 整块读作空并点名', () {
      late McpConfig config;
      final logs = _captureLogs(() {
        config = McpConfig.fromJson(<String, dynamic>{'servers': 'nope'});
      });
      // ignore: avoid_print
      print('[mcp 配置] servers 非对象 ⇒ servers=${config.servers} 日志=$logs');
      expect(config.servers, isEmpty);
      expect(config.isEmpty, isTrue);
      expect(logs.join('\n'), contains('servers'));
    });
  });

  group('超时缺省与回落（④）', () {
    test('缺省值 = 60000 / 120000 / 5000', () {
      final config = McpConfig.fromJson(const <String, dynamic>{});
      // ignore: avoid_print
      print('[mcp 配置] 缺省超时 = ${config.connectTimeoutMs} / '
          '${config.toolCallTimeoutMs} / ${config.shutdownTimeoutMs}');
      expect(config.connectTimeoutMs, 60000);
      expect(config.toolCallTimeoutMs, 120000);
      expect(config.shutdownTimeoutMs, 5000);
    });

    test('0 / 负数 / 字符串 / 越界 ⇒ 回落缺省且各留一行日志', () {
      for (final raw in <Object>[0, -5, '9000', 999999999]) {
        McpConfig.resetLogReportsForTests();
        late McpConfig config;
        final logs = _captureLogs(() {
          config = McpConfig.fromJson(<String, dynamic>{
            'connect_timeout_ms': raw,
            'tool_call_timeout_ms': raw,
            'shutdown_timeout_ms': raw,
          });
        });
        // ignore: avoid_print
        print('[mcp 配置] 三个超时都写 $raw ⇒ '
            '${config.connectTimeoutMs}/${config.toolCallTimeoutMs}/'
            '${config.shutdownTimeoutMs}；日志=${logs.length} 条');
        expect(config.connectTimeoutMs, 60000);
        expect(config.toolCallTimeoutMs, 120000);
        expect(config.shutdownTimeoutMs, 5000);
        final text = logs.join('\n');
        expect(text, contains('connect_timeout_ms'));
        expect(text, contains('tool_call_timeout_ms'));
        expect(text, contains('shutdown_timeout_ms'));
      }
    });

    test('合法值被读入（含边界）', () {
      final config = McpConfig.fromJson(<String, dynamic>{
        'connect_timeout_ms': 1000,
        'tool_call_timeout_ms': 600000,
        'shutdown_timeout_ms': 100,
      });
      // ignore: avoid_print
      print('[mcp 配置] 边界值 = ${config.connectTimeoutMs}/'
          '${config.toolCallTimeoutMs}/${config.shutdownTimeoutMs}');
      expect(config.connectTimeoutMs, 1000);
      expect(config.toolCallTimeoutMs, 600000);
      expect(config.shutdownTimeoutMs, 100);
    });
  });

  test('enabled 缺省 true，false 可读（⑤）', () {
    final config = McpConfig.fromJson(jsonWithServers({
      'on': <String, dynamic>{'command': 'node'},
      'off': <String, dynamic>{'command': 'node', 'enabled': false},
    }));
    // ignore: avoid_print
    print('[mcp 配置] enabled: on=${config.servers['on']?.enabled} '
        'off=${config.servers['off']?.enabled}');
    expect(config.servers['on']!.enabled, isTrue);
    expect(config.servers['off']!.enabled, isFalse);
  });

  test('McpConfig.isEmpty 对 null / 空 servers 为真（⑥）', () {
    expect(McpConfig.fromJson(null).isEmpty, isTrue);
    expect(McpConfig.fromJson(const <String, dynamic>{}).isEmpty, isTrue);
    expect(
        McpConfig.fromJson(const <String, dynamic>{'servers': <String, dynamic>{}})
            .isEmpty,
        isTrue);
    expect(
        McpConfig.fromJson(jsonWithServers({
          'a': <String, dynamic>{'command': 'node'}
        })).isEmpty,
        isFalse);
  });

  group('AppConfig 接线（⑦）', () {
    Map<String, dynamic> appJson({Object? mcp}) {
      final map = <String, dynamic>{
        'version': 1,
        'providers': <String, dynamic>{},
        'agent_types': <String, dynamic>{},
      };
      if (mcp != null) map['mcp'] = mcp;
      return map;
    }

    test('fromJson / toJson 保真（含 env / headers / enabled）', () {
      final app = AppConfig.fromJson(appJson(mcp: {
        'servers': <String, dynamic>{
          'stdio-one': <String, dynamic>{
            'command': 'node',
            'args': <String>['server.js'],
            'env': <String, String>{'A': '1'},
            'cwd': r'C:\tmp',
            'enabled': true,
          },
          'http-one': <String, dynamic>{
            'url': 'https://example.com/mcp',
            'headers': <String, String>{'X-Test': 'yes'},
            'enabled': false,
          },
        },
        'connect_timeout_ms': 3000,
        'tool_call_timeout_ms': 4000,
        'shutdown_timeout_ms': 500,
      }));
      final written = app.toJson();
      // ignore: avoid_print
      print('[mcp 配置] AppConfig.toJson() 的 mcp 块 = ${written['mcp']}');
      final reread = AppConfig.fromJson(written);
      final mcp = reread.mcp!;
      expect(mcp.servers.length, 2);
      expect(mcp.servers['stdio-one']!.env, {'A': '1'});
      expect(mcp.servers['stdio-one']!.cwd, r'C:\tmp');
      expect(mcp.servers['http-one']!.headers, {'X-Test': 'yes'});
      expect(mcp.servers['http-one']!.enabled, isFalse);
      expect(mcp.connectTimeoutMs, 3000);
      expect(mcp.toolCallTimeoutMs, 4000);
      expect(mcp.shutdownTimeoutMs, 500);
    });

    test('没有 mcp 块 ⇒ 不写空块', () {
      final app = AppConfig.fromJson(appJson());
      // ignore: avoid_print
      print('[mcp 配置] 无 mcp 时 toJson 含 mcp 键=${app.toJson().containsKey('mcp')}');
      expect(app.mcp, isNull);
      expect(app.toJson().containsKey('mcp'), isFalse);
    });

    test('copyWith 保留 mcp 块，clearMcp 可清除', () {
      final app = AppConfig.fromJson(appJson(mcp: {
        'servers': <String, dynamic>{
          'a': <String, dynamic>{'command': 'node'}
        },
      }));
      final copied = app.copyWith(version: 2);
      expect(copied.mcp, isNotNull);
      expect(copied.mcp!.servers.containsKey('a'), isTrue);
      final cleared = app.copyWith(clearMcp: true);
      expect(cleared.mcp, isNull);
      // ignore: avoid_print
      print('[mcp 配置] copyWith 保留=${copied.mcp?.servers.keys.toList()} '
          'clearMcp=${cleared.mcp}');
    });
  });
}
