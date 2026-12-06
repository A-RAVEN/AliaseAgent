import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/external/codex_event_translator.dart';

/// Codex 事件翻译（change `add-external-harness-agent` 任务 5.1 / design D7）。
///
/// 把 App Server 通知翻译成动作序列：thinking / toolStart / toolEnd / textDelta /
/// finalMessage / usage / failed / unknown。未知类型必须可见（动作 + 每类型一行日志），
/// usage 缺字段按 0 并留日志。
void main() {
  late List<String> logs;
  late void Function(String?, {int? wrapWidth}) originalDebugPrint;
  late CodexEventTranslator translator;

  setUp(() {
    logs = <String>[];
    originalDebugPrint = debugPrint;
    debugPrint = (String? message, {int? wrapWidth}) {
      if (message != null) logs.add(message);
    };
    translator = CodexEventTranslator();
  });

  tearDown(() {
    debugPrint = originalDebugPrint;
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Map<String, dynamic> itemNotification({
    String method = 'item/completed',
    required Map<String, dynamic> item,
    String turnId = 'turn-1',
  }) =>
      {
        'method': method,
        'params': {
          'threadId': 'thr-1',
          'turnId': turnId,
          'completedAtMs': 1,
          'item': item,
        },
      };

  test('reasoning 项 ⇒ thinking 动作（summary + content 合并）', () {
    final actions = translator.translate(itemNotification(item: {
      'id': 'r1',
      'type': 'reasoning',
      'summary': ['先看需求', '再写代码'],
      'content': ['细节'],
    }));
    obs('actions=$actions');
    expect(actions, hasLength(1));
    final thinking = actions.single as ThinkingAction;
    expect(thinking.text, '先看需求\n再写代码\n细节');
  });

  test('命令执行：started ⇒ toolStart（命令/cwd），completed ⇒ toolEnd（输出）', () {
    final start = translator.translate(itemNotification(
      method: 'item/started',
      item: {
        'id': 'c1',
        'type': 'commandExecution',
        'command': 'echo hi',
        'commandActions': <Object>[],
        'cwd': r'C:\work',
        'status': 'inProgress',
      },
    ));
    expect(translator.translate({
      'method': 'item/commandExecution/outputDelta',
      'params': {'itemId': 'c1', 'delta': 'hi'},
    }), isEmpty, reason: '命令输出应留在工具详情内，不能插入一条未知事件并拆开工具组');
    final end = translator.translate(itemNotification(item: {
      'id': 'c1',
      'type': 'commandExecution',
      'command': 'echo hi',
      'commandActions': <Object>[],
      'cwd': r'C:\work',
      'status': 'completed',
      'exitCode': 0,
      'aggregatedOutput': 'hi',
    }));
    obs('start=$start end=$end');
    final toolStart = start.single as ToolStartAction;
    expect(toolStart.id, 'c1');
    expect(toolStart.toolName, 'command');
    expect(toolStart.input['command'], 'echo hi');
    expect(toolStart.input['cwd'], r'C:\work');
    final toolEnd = end.single as ToolEndAction;
    expect(toolEnd.id, 'c1');
    expect(toolEnd.result, 'hi');
    expect(toolEnd.isError, isFalse);
  });

  test('命令退出码非 0 ⇒ toolEnd.isError=true', () {
    final actions = translator.translate(itemNotification(item: {
      'id': 'c2',
      'type': 'commandExecution',
      'command': 'false',
      'commandActions': <Object>[],
      'cwd': r'C:\work',
      'status': 'completed',
      'exitCode': 2,
      'aggregatedOutput': 'boom',
    }));
    final end = actions.single as ToolEndAction;
    obs('非 0 退出 ⇒ isError=${end.isError} result=${end.result}');
    expect(end.isError, isTrue);
    expect(end.result, 'boom');
  });

  test('agentMessage：delta ⇒ textDelta，completed ⇒ finalMessage', () {
    final delta = translator.translate({
      'method': 'item/agentMessage/delta',
      'params': {
        'threadId': 'thr-1',
        'turnId': 'turn-1',
        'itemId': 'item-1',
        'delta': '结论',
      },
    });
    final finalMsg = translator.translate(
      itemNotification(
        item: {
          'id': 'item-1',
          'type': 'agentMessage',
          'text': '结论是 A',
          'phase': 'final_answer',
        },
      ),
    );
    obs('delta=$delta final=$finalMsg');
    expect((delta.single as TextDeltaAction).delta, '结论');
    expect((delta.single as TextDeltaAction).itemId, 'item-1');
    expect((finalMsg.single as FinalMessageAction).text, '结论是 A');
    expect((finalMsg.single as FinalMessageAction).itemId, 'item-1');
    expect((finalMsg.single as FinalMessageAction).phase, 'final_answer');
  });

  test('thread/tokenUsage/updated ⇒ usage 动作（last 的输入/输出等）', () {
    final actions = translator.translate({
      'method': 'thread/tokenUsage/updated',
      'params': {
        'threadId': 'thr-1',
        'turnId': 'turn-1',
        'tokenUsage': {
          'last': {
            'inputTokens': 12,
            'outputTokens': 7,
            'cachedInputTokens': 3,
            'reasoningOutputTokens': 2,
            'totalTokens': 24,
          },
          'total': {
            'inputTokens': 100,
            'outputTokens': 50,
            'cachedInputTokens': 0,
            'reasoningOutputTokens': 0,
            'totalTokens': 150,
          },
          'modelContextWindow': 200000,
        },
      },
    });
    final usage = actions.single as UsageAction;
    obs('usage=$usage');
    expect(usage.inputTokens, 12);
    expect(usage.outputTokens, 7);
    expect(usage.cachedInputTokens, 3);
    expect(usage.reasoningOutputTokens, 2);
    expect(usage.totalTokens, 24);
    expect(usage.modelContextWindow, 200000);
    expect(usage.missingFields, isEmpty);
  });

  test('usage 缺字段：按 0 并打一行点名缺失字段的日志', () {
    logs.clear();
    final actions = translator.translate({
      'method': 'thread/tokenUsage/updated',
      'params': {
        'threadId': 'thr-1',
        'tokenUsage': {
          'last': {'inputTokens': 5},
        },
      },
    });
    final usage = actions.single as UsageAction;
    obs('缺字段 usage：input=${usage.inputTokens} output=${usage.outputTokens} '
        'missing=${usage.missingFields} logs=$logs');
    expect(usage.inputTokens, 5);
    expect(usage.outputTokens, 0);
    expect(usage.missingFields, contains('outputTokens'));
    expect(logs.join('\n'), contains('outputTokens'));
  });

  test('turn/completed failed 与 error 通知 ⇒ failed 动作', () {
    final failed = translator.translate({
      'method': 'turn/completed',
      'params': {
        'threadId': 'thr-1',
        'turn': {
          'id': 'turn-9',
          'status': 'failed',
          'items': <Object>[],
          'error': {'message': '模型拒绝了请求'},
        },
      },
    });
    final errorNote = translator.translate({
      'method': 'error',
      'params': {
        'threadId': 'thr-1',
        'turnId': 'turn-9',
        'willRetry': true,
        'error': {'message': '暂时性错误'},
      },
    });
    obs('failed=$failed error=$errorNote');
    final a = failed.single as FailedAction;
    expect(a.message, contains('模型拒绝了请求'));
    expect(a.turnId, 'turn-9');
    final b = errorNote.single as FailedAction;
    expect(b.message, '暂时性错误');
    expect(b.willRetry, isTrue);
  });

  test('未知 item 类型：给 unknown 动作（带类型名），每类型只记一次', () {
    logs.clear();
    final first = translator.translate(itemNotification(
      item: {'id': 'x1', 'type': 'futureThing'},
    ));
    final second = translator.translate(itemNotification(
      item: {'id': 'x2', 'type': 'futureThing'},
    ));
    obs('第一次=$first 第二次=$second 日志=$logs');
    expect(first.single, isA<UnknownAction>());
    expect((first.single as UnknownAction).type, 'futureThing');
    expect(second, isEmpty, reason: '同类型不再刷屏（已有一条可见行）');
    expect(logs.where((l) => l.contains('futureThing')).length, 1);
  });

  test('Codex goal cleanup stays quiet and MCP result errors fail the tool', () {
    final translator = CodexEventTranslator();
    expect(translator.translate({'method': 'thread/goal/cleared'}), isEmpty);
    final result = translator.translate({
      'method': 'item/completed',
      'params': {
        'item': {
          'id': 'mcp-1',
          'type': 'mcpToolCall',
          'server': 'bridge',
          'tool': 'read_file',
          'status': 'completed',
          'result': {'isError': true, 'content': []},
        },
      },
    });
    expect((result.single as ToolEndAction).isError, isTrue);
  });

  test('未知通知类型：给 unknown 动作（带方法名），每类型只记一次', () {
    logs.clear();
    final first = translator.translate({'method': 'future/notification'});
    final second = translator.translate({'method': 'future/notification'});
    obs('第一次=$first 第二次=$second');
    expect((first.single as UnknownAction).type, 'future/notification');
    expect(second, isEmpty);
    expect(logs.where((l) => l.contains('future/notification')).length, 1);
  });

  test('live 实测确认的状态通知不产生可见动作、每类型只打一次日志；'
      'warning 每条打日志不落可见行；真未知类型维持可见行（13.1）', () {
    logs.clear();
    const informational = [
      'mcpServer/startupStatus/updated',
      'thread/status/changed',
      'account/updated',
      'account/rateLimits/updated',
    ];
    for (final method in informational) {
      final first =
          translator.translate({'method': method, 'params': {'x': 1}});
      final second =
          translator.translate({'method': method, 'params': {'x': 2}});
      obs('$method 第一次=$first 第二次=$second');
      expect(first, isEmpty, reason: '$method 是状态噪音，不得产出可见行');
      expect(second, isEmpty);
      expect(logs.where((l) => l.contains(method)).length, 1,
          reason: '$method 每类型只打一次日志');
    }
    logs.clear();
    final warn1 = translator.translate({
      'method': 'warning',
      'params': {'message': 'rate limit near'},
    });
    final warn2 = translator.translate({
      'method': 'warning',
      'params': {'message': 'another warning'},
    });
    obs('warning 第一次=$warn1 第二次=$warn2');
    expect(warn1, isEmpty, reason: 'warning 不落可见行');
    expect(warn2, isEmpty);
    expect(logs.where((l) => l.contains('rate limit near')).length, 1,
        reason: 'warning 每条都进日志（含内容）');
    expect(logs.where((l) => l.contains('another warning')).length, 1);
    // 真未知类型维持可见行不变。
    final unknown = translator.translate({'method': 'future/whatever'});
    expect((unknown.single as UnknownAction).type, 'future/whatever');
  });

  test('thread/started、turn/started 等状态通知不产生内容动作（由 runner 处理状态）', () {
    for (final method in ['thread/started', 'turn/started']) {
      final actions = translator.translate({
        'method': method,
        'params': {
          'thread': {'id': 'thr-1'},
          'threadId': 'thr-1',
          'turn': {'id': 'turn-1', 'status': 'inProgress', 'items': <Object>[]},
        },
      });
      // ignore: avoid_print
      print('  [OBS] $method ⇒ $actions');
      expect(actions, isEmpty);
    }
  });
}
