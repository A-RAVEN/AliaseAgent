// 假 Codex App Server（test fixture）。
//
// 用途：`test/integration/*` 里用真实子进程演练 stdio JSONL / JSON-RPC 2.0 的手写协议，
// **不依赖真实 Codex CLI**。协议形状按 change `add-external-harness-agent` design D2 与
// 本地 v2 schema 核对过的字段（线上省略 `"jsonrpc":"2.0"`、newline-delimited JSON）。
//
// 用法：
//   dart fake_codex_app_server.dart --version            → 打印 codex-cli 版本后退出
//   dart fake_codex_app_server.dart app-server           → stdio 服务
//
// 行为可用环境变量微调（测试用）：
//   FAKE_CODEX_LOG=<path>               每个收到的请求/发出的通知各写一行 JSON
//   FAKE_CODEX_STARTUP_HANG=1           收到 initialize 后不回包（测握手超时）
//   FAKE_CODEX_BAD_STDOUT=1             启动后先往 stdout 打一行非 JSON
//   FAKE_CODEX_RESUME_FAIL=1            thread/resume 一律返回错误（测 thread 恢复）
//   FAKE_CODEX_TURN_TEXT=<text>         turn/completed 前发一条 agentMessage 的文本
//   FAKE_CODEX_NO_ASSISTANT=1           turn 里不发 agentMessage（测失败/空回复路径）
//   FAKE_CODEX_HANG_METHOD=<method>     收到该方法后不回包（测在途请求与进程退出）
//   FAKE_CODEX_IGNORE_INITIALIZE=1      initialize 不回包（测握手超时；业务请求仍会被门禁拒）
//   FAKE_CODEX_CHILD_PID_FILE=<path>    启动后另起一个长命子进程，把 pid 写进该文件
//                                       （测 dispose 杀进程树、不留孤儿）
//   FAKE_CODEX_IGNORE_STDIN_CLOSE=1      stdin 关闭后仍不退出（测 shutdown_timeout 强杀）
//   FAKE_CODEX_REASONING=1              turn 里带一条 reasoning 项
//   FAKE_CODEX_TOOL=1                   turn 里带一条 commandExecution 项
//   FAKE_CODEX_FAIL_TURN=1              turn 以 failed 结束（error 通知 + turn.status=failed）
//   FAKE_CODEX_UNKNOWN_ITEM=1           turn 里带一条未知 item 类型（测可见保留）
//   FAKE_CODEX_TURN_HANG=1              turn 停在 inProgress，只有 turn/interrupt 才收尾
//   FAKE_CODEX_INTERRUPT_IGNORE=1       turn/interrupt 不回包（测取消超时兜底杀进程）
//   FAKE_CODEX_DELTAS=1                 发两条 item/agentMessage/delta（测流式回调）
//   FAKE_CODEX_MCP_URL=<url>            本进程像真实 Codex 一样调用这个 MCP 端点
//   FAKE_CODEX_REACT_SCRIPT=<s;e;g>     每轮（1-based）的 group_react 行为：
//                                       text / invalid / valid / pass / empty /
//                                       valid-extra / invalid-valid（分号分隔；缺省 = text）
//   FAKE_CODEX_PID_FILE=<path>          启动即写自己的 pid（生命周期用例检查进程被回收）
//
// 退出：stdin 关闭 → 退出 0（让「关 stdin → 等退出」的 dispose 顺序可测）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

Future<void> main(List<String> args) async {
  if (args.contains('--version')) {
    stdout.writeln('codex-cli 0.171.0-alpha.13.2');
    await stdout.flush();
    exit(0);
  }
  if (args.contains('--sleep-child')) {
    // 长命子进程：只等被强杀（不监听 stdin，父进程死后仍活着 —— 这正是孤儿）。
    await Future<void>.delayed(const Duration(minutes: 10));
    exit(0);
  }

  final pidFile = Platform.environment['FAKE_CODEX_PID_FILE'];
  if (pidFile != null && pidFile.isNotEmpty) {
    try {
      File(pidFile).writeAsStringSync('$pid', flush: true);
    } catch (_) {}
  }

  final childPidFile = Platform.environment['FAKE_CODEX_CHILD_PID_FILE'];
  if (childPidFile != null && childPidFile.isNotEmpty) {
    final child = await Process.start(
      Platform.resolvedExecutable,
      <String>[Platform.script.toFilePath(), '--sleep-child'],
    );
    try {
      File(childPidFile).writeAsStringSync('${child.pid}', flush: true);
    } catch (_) {}
  }

  final logPath = Platform.environment['FAKE_CODEX_LOG'];
  final log = <Map<String, dynamic>>[];
  void record(Map<String, dynamic> entry) {
    log.add(entry);
    if (logPath != null && logPath.isNotEmpty) {
      try {
        File(logPath).writeAsStringSync(
          '${jsonEncode(entry)}\n',
          mode: FileMode.append,
          flush: true,
        );
      } catch (_) {}
    }
  }

  if (Platform.environment['FAKE_CODEX_BAD_STDOUT'] == '1') {
    stdout.writeln('this line is not json (diagnostic noise)');
  }

  var threadCounter = 0;
  var turnCounter = 0;
  String? currentThreadId;
  var initializedResponseSent = false;
  var initializedNotificationSeen = false;

  void send(Map<String, dynamic> payload) {
    stdout.writeln(jsonEncode(payload));
    record({'direction': 'out', 'payload': payload});
  }

  void respond(Object? id, Map<String, dynamic> result) {
    send({'id': id, 'result': result});
  }

  void respondError(Object? id, int code, String message) {
    send({
      'id': id,
      'error': {'code': code, 'message': message},
    });
  }

  void notify(String method, Map<String, dynamic> params) {
    send({'method': method, 'params': params});
  }

  var mcpRequestCounter = 0;

  /// 解析要调用的 MCP 端点：显式 env 优先；否则像真实 Codex 一样读
  /// `$CODEX_HOME/config.toml` 里的 `[mcp_servers.aliasagent] url = "..."`。
  Future<String?> resolveMcpUrl() async {
    final explicit = Platform.environment['FAKE_CODEX_MCP_URL'];
    if (explicit != null && explicit.isNotEmpty) return explicit;
    final home = Platform.environment['CODEX_HOME'];
    if (home == null || home.isEmpty) return null;
    final configFile =
        File('$home${Platform.pathSeparator}config.toml');
    if (!configFile.existsSync()) return null;
    final match = RegExp(r'url\s*=\s*"([^"]+)"')
        .firstMatch(configFile.readAsStringSync());
    return match?.group(1);
  }

  /// 像真实 Codex 一样，通过 Streamable HTTP 调我们的 MCP server。
  Future<Map<String, dynamic>?> callMcp(
    String toolName,
    Map<String, dynamic> arguments,
  ) async {
    final url = await resolveMcpUrl();
    if (url == null || url.isEmpty) return null;
    final client = HttpClient();
    try {
      final request = await client.postUrl(Uri.parse(url));
      request.headers.contentType =
          ContentType('application', 'json', charset: 'utf-8');
      request.headers.set('accept', 'application/json, text/event-stream');
      mcpRequestCounter++;
      request.add(utf8.encode(jsonEncode({
        'jsonrpc': '2.0',
        'id': 9000 + mcpRequestCounter,
        'method': 'tools/call',
        'params': {
          'name': toolName,
          'arguments': arguments,
        },
      })));
      final response = await request.close();
      final body = await utf8.decoder.bind(response).join();
      final decoded = jsonDecode(body);
      record({
        'direction': 'mcp',
        'tool': toolName,
        'arguments': arguments,
        'response': decoded,
      });
      return decoded is Map ? Map<String, dynamic>.from(decoded) : null;
    } catch (e) {
      record({
        'direction': 'mcp',
        'tool': toolName,
        'arguments': arguments,
        'error': '$e',
      });
      return null;
    } finally {
      client.close(force: true);
    }
  }

  Future<Map<String, dynamic>?> callGroupReact(
          Map<String, dynamic> arguments) =>
      callMcp('group_react', arguments);

  /// 像真实 Codex 一样请求 tools/list（任务 14.1：调用方只能看到模板勾选的工具）。
  Future<void> listMcpTools() async {
    final url = await resolveMcpUrl();
    if (url == null || url.isEmpty) return;
    final client = HttpClient();
    try {
      final request = await client.postUrl(Uri.parse(url));
      request.headers.contentType =
          ContentType('application', 'json', charset: 'utf-8');
      request.headers.set('accept', 'application/json, text/event-stream');
      mcpRequestCounter++;
      request.add(utf8.encode(jsonEncode({
        'jsonrpc': '2.0',
        'id': 9000 + mcpRequestCounter,
        'method': 'tools/list',
      })));
      final response = await request.close();
      final body = await utf8.decoder.bind(response).join();
      record({
        'direction': 'mcp-list',
        'response': jsonDecode(body),
      });
    } catch (e) {
      record({'direction': 'mcp-list', 'error': '$e'});
    } finally {
      client.close(force: true);
    }
  }

  /// 任务 14.1/14.3：像真实 Codex 一样调用模板勾选的应用工具。
  ///
  /// 格式：`name=argumentsJson`，多条用 `;;` 分隔（JSON 里不出现 `;;`）。
  Future<void> runAppToolScript() async {
    final script = Platform.environment['FAKE_CODEX_APP_TOOL_SCRIPT'];
    if (script == null || script.trim().isEmpty) return;
    for (final part in script.split(';;')) {
      final trimmed = part.trim();
      if (trimmed.isEmpty) continue;
      final eq = trimmed.indexOf('=');
      final name = eq < 0 ? trimmed : trimmed.substring(0, eq).trim();
      final rawArgs = eq < 0 ? '{}' : trimmed.substring(eq + 1).trim();
      Map<String, dynamic> arguments;
      try {
        arguments = Map<String, dynamic>.from(jsonDecode(rawArgs) as Map);
      } catch (_) {
        arguments = <String, dynamic>{};
      }
      await callMcp(name, arguments);
    }
  }

  Future<void> runReactScript(int turnIndex) async {
    await runAppToolScript();
    if (Platform.environment['FAKE_CODEX_LIST_TOOLS'] == '1') {
      await listMcpTools();
    }
    final script = Platform.environment['FAKE_CODEX_REACT_SCRIPT'];
    if (script == null || script.isEmpty) return;
    final parts = script.split(';');
    final behavior =
        turnIndex - 1 < parts.length ? parts[turnIndex - 1].trim() : 'text';
    final routeMembersRaw =
        Platform.environment['FAKE_CODEX_ROUTE_MEMBERS_B64'] != null
            ? utf8.decode(base64Decode(
                Platform.environment['FAKE_CODEX_ROUTE_MEMBERS_B64']!))
            : (Platform.environment['FAKE_CODEX_ROUTE_MEMBERS'] ?? '');
    final routeMembers = [
      for (final name in routeMembersRaw.split(','))
        if (name.trim().isNotEmpty) name.trim(),
    ];
    switch (behavior) {
      case 'invalid':
        await callGroupReact({'pass': false});
      case 'empty':
        await callGroupReact({'pass': false, 'message': ''});
      case 'valid':
        await callGroupReact(
            {'pass': false, 'message': '第 $turnIndex 轮发言'});
      case 'pass':
        await callGroupReact({'pass': true, 'message': ''});
      case 'valid-extra':
        await callGroupReact(
            {'pass': false, 'message': '第 $turnIndex 轮发言'});
        await callGroupReact({'pass': true, 'message': '重复交卷'});
      case 'invalid-valid':
        await callGroupReact({'pass': false});
        await callGroupReact(
            {'pass': false, 'message': '第 $turnIndex 轮修正后发言'});
      case 'route':
        await callMcp('group_route', {
          'pass': false,
          'message': '第 $turnIndex 轮群主发言',
          'members': routeMembers,
        });
      case 'route-pass':
        await callMcp('group_route', {
          'pass': true,
          'message': '沉默',
          'members': routeMembers,
        });
      case 'route-empty':
        await callMcp('group_route', {
          'pass': false,
          'message': '群主选空',
          'members': <String>[],
        });
      case 'route-invalid':
        await callMcp('group_route', {
          'pass': false,
          'message': '缺 members',
        });
      case 'route-extra':
        await callMcp('group_route', {
          'pass': false,
          'message': '第 $turnIndex 轮群主发言',
          'members': routeMembers,
        });
        await callMcp('group_route', {
          'pass': true,
          'message': '重复交卷',
          'members': <String>[],
        });
      case 'route-then-react':
        await callMcp('group_route', {
          'pass': false,
          'message': '第 $turnIndex 轮群主发言',
          'members': routeMembers,
        });
        await callGroupReact({'pass': false, 'message': '交错交卷'});
      case 'react-then-route':
        await callGroupReact({'pass': false, 'message': '交错交卷'});
        await callMcp('group_route', {
          'pass': false,
          'message': '第 $turnIndex 轮群主发言',
          'members': routeMembers,
        });
      case 'text':
      default:
        break;
    }
  }

  Future<void> handle(Map<String, dynamic> message) async {
    record({'direction': 'in', 'payload': message});
    final method = message['method'];
    final id = message['id'];
    final params = message['params'] is Map
        ? Map<String, dynamic>.from(message['params'] as Map)
        : <String, dynamic>{};

    if (method == 'initialize') {
      if (Platform.environment['FAKE_CODEX_IGNORE_INITIALIZE'] == '1' ||
          Platform.environment['FAKE_CODEX_STARTUP_HANG'] == '1') {
        return;
      }
      initializedResponseSent = true;
      respond(id, {
        'userAgent': 'fake-codex/0.0.0',
        'platformFamily': 'windows',
        'platformOs': 'windows',
      });
      return;
    }
    if (method == 'initialized') {
      initializedNotificationSeen = true;
      return;
    }
    // 握手门：与真实 App Server 一致 —— 没完成 initialize + initialized 之前，
    // 业务请求一律被拒（客户端漏了初始化会在这里红）。
    if (!(initializedResponseSent && initializedNotificationSeen)) {
      respondError(id, -32000, 'Not initialized: call initialize then initialized '
          'before $method');
      return;
    }
    if (Platform.environment['FAKE_CODEX_HANG_METHOD'] == method) {
      // 故意不回包：测在途请求的可归因失败（进程退出 / 取消）。
      return;
    }

    switch (method) {
      case 'thread/start':
        threadCounter++;
        currentThreadId = 'thr-fake-$threadCounter';
        respond(id, {
          'thread': {'id': currentThreadId, 'turns': []},
          'model': params['model'] ?? 'fake-model',
        });
        notify('thread/started', {
          'thread': {'id': currentThreadId, 'turns': []},
        });
      case 'thread/resume':
        final requested = params['threadId'];
        if (Platform.environment['FAKE_CODEX_RESUME_FAIL'] == '1') {
          respondError(id, -32000, 'thread not found: $requested');
          return;
        }
        currentThreadId = requested is String ? requested : 'thr-resumed';
        respond(id, {
          'thread': {'id': currentThreadId, 'turns': []},
          'model': params['model'] ?? 'fake-model',
        });
      case 'thread/started':
        break;
      case 'turn/start':
        turnCounter++;
        final turnId = 'turn-fake-$turnCounter';
        final threadId = currentThreadId ?? 'thr-fake-1';
        String status = 'completed';
        if (Platform.environment['FAKE_CODEX_FAIL_TURN'] == '1') {
          status = 'failed';
        }
        respond(id, {
          'turn': {'id': turnId, 'status': 'inProgress', 'items': []},
        });
        notify('turn/started', {
          'threadId': threadId,
          'turn': {'id': turnId, 'status': 'inProgress', 'items': []},
        });
        if (Platform.environment['FAKE_CODEX_TURN_HANG'] == '1') {
          // 停在 inProgress：等 turn/interrupt（或取消超时后进程被杀）。
          return;
        }
        final text = Platform.environment['FAKE_CODEX_TURN_TEXT'] ??
            'fake assistant reply';
        final noAssistant =
            Platform.environment['FAKE_CODEX_NO_ASSISTANT'] == '1';
        if (Platform.environment['FAKE_CODEX_REASONING'] == '1') {
          notify('item/completed', {
            'threadId': threadId,
            'turnId': turnId,
            'completedAtMs': 1,
            'item': {
              'id': 'reason-$turnCounter',
              'type': 'reasoning',
              'summary': ['先想一下'],
              'content': [],
            },
          });
        }
        if (Platform.environment['FAKE_CODEX_TOOL'] == '1') {
          notify('item/started', {
            'threadId': threadId,
            'turnId': turnId,
            'startedAtMs': 1,
            'item': {
              'id': 'cmd-$turnCounter',
              'type': 'commandExecution',
              'command': 'echo hi',
              'commandActions': <Object>[],
              'cwd': Directory.current.path,
              'status': 'inProgress',
            },
          });
          notify('item/completed', {
            'threadId': threadId,
            'turnId': turnId,
            'completedAtMs': 2,
            'item': {
              'id': 'cmd-$turnCounter',
              'type': 'commandExecution',
              'command': 'echo hi',
              'commandActions': <Object>[],
              'cwd': Directory.current.path,
              'status': 'completed',
              'exitCode': 0,
              'aggregatedOutput': 'hi',
            },
          });
        }
        if (Platform.environment['FAKE_CODEX_DELTAS'] == '1') {
          notify('item/agentMessage/delta', {
            'threadId': threadId,
            'turnId': turnId,
            'itemId': 'item-$turnCounter',
            'delta': '结论',
          });
          notify('item/agentMessage/delta', {
            'threadId': threadId,
            'turnId': turnId,
            'itemId': 'item-$turnCounter',
            'delta': '如下',
          });
        }
        if (status == 'completed') {
          // 模拟真实 Codex：tool 调用经我们自己的 MCP server（group_react）。
          await runReactScript(turnCounter);
        }
        if (!noAssistant && status == 'completed') {
          notify('item/completed', {
            'threadId': threadId,
            'turnId': turnId,
            'completedAtMs': 3,
            'item': {
              'id': 'item-$turnCounter',
              'type': 'agentMessage',
              'text': text,
              'phase': 'final_answer',
            },
          });
        }
        if (Platform.environment['FAKE_CODEX_UNKNOWN_ITEM'] == '1') {
          notify('item/completed', {
            'threadId': threadId,
            'turnId': turnId,
            'completedAtMs': 4,
            'item': {
              'id': 'future-$turnCounter',
              'type': 'futureThing',
            },
          });
        }
        // 真实 schema：usage 不在 turn/completed 里，而是单独的
        // thread/tokenUsage/updated 通知（ThreadTokenUsage = last/total/modelContextWindow）。
        notify('thread/tokenUsage/updated', {
          'threadId': threadId,
          'turnId': turnId,
          'tokenUsage': {
            'last': {
              'inputTokens': 12,
              'outputTokens': 7,
              'cachedInputTokens': 0,
              'reasoningOutputTokens': 0,
              'totalTokens': 19,
            },
            'total': {
              'inputTokens': 12,
              'outputTokens': 7,
              'cachedInputTokens': 0,
              'reasoningOutputTokens': 0,
              'totalTokens': 19,
            },
            'modelContextWindow': 200000,
          },
        });
        if (status == 'failed') {
          notify('error', {
            'threadId': threadId,
            'turnId': turnId,
            'willRetry': false,
            'error': {'message': 'fake turn failure'},
          });
        }
        notify('turn/completed', {
          'threadId': threadId,
          'turn': {
            'id': turnId,
            'status': status,
            'items': <Object>[],
            if (status == 'failed')
              'error': {'message': 'fake turn failure'},
          },
        });
      case 'turn/interrupt':
        if (Platform.environment['FAKE_CODEX_INTERRUPT_IGNORE'] == '1') {
          // 不回包、也不发 turn/completed：测取消超时后的兜底杀进程。
          return;
        }
        final turnId = params['turnId'] ?? 'turn-fake-1';
        final threadId = params['threadId'] ?? currentThreadId ?? 'thr-fake-1';
        respond(id, {});
        notify('turn/completed', {
          'threadId': threadId,
          'turn': {'id': turnId, 'status': 'interrupted', 'items': []},
        });
      case 'model/list':
        if (Platform.environment['FAKE_CODEX_MODEL_PAGING'] == '1') {
          final cursor = params['cursor'];
          if (cursor == null) {
            respond(id, {
              'data': [
                {
                  'id': 'gpt-page-1',
                  'displayName': '第一页模型',
                  'inputModalities': ['text'],
                  'supportedReasoningEfforts': ['low', 'high'],
                  'defaultReasoningEffort': 'high',
                },
              ],
              'nextCursor': 'page2',
            });
          } else {
            respond(id, {
              'data': [
                {
                  'id': 'gpt-page-2',
                  'displayName': '第二页模型',
                  'inputModalities': ['text'],
                  'supportedReasoningEfforts': ['low', 'ultra'],
                  'defaultReasoningEffort': 'ultra',
                },
              ],
              'nextCursor': null,
            });
          }
          return;
        }
        respond(id, {
          'data': [
            {
              'id': 'gpt-6.2-sol',
              'displayName': 'GPT 6.2 Sol',
              'inputModalities': ['text'],
              'supportedReasoningEfforts': ['low', 'high', 'ultra'],
              'defaultReasoningEffort': 'high',
            },
            {
              'id': 'gpt-6.2-mini',
              'displayName': 'GPT 6.2 Mini',
              'inputModalities': ['text'],
              'supportedReasoningEfforts': ['low', 'high'],
              'defaultReasoningEffort': 'low',
            },
          ],
          'nextCursor': null,
        });
      default:
        respondError(id, -32601, 'Method not found: $method');
    }
  }

  var tail = Future<void>.value();
  final completer = Completer<void>();
  stdin
      .transform(utf8.decoder)
      .transform(const LineSplitter())
      .listen((line) {
    Map<String, dynamic>? message;
    try {
      final decoded = jsonDecode(line);
      if (decoded is Map) message = Map<String, dynamic>.from(decoded);
    } catch (_) {
      stderr.writeln('fake_codex_app_server bad line: $line');
    }
    if (message == null) return;
    tail = tail.then((_) => handle(message!));
  }, onDone: () {
    if (Platform.environment['FAKE_CODEX_IGNORE_STDIN_CLOSE'] == '1') {
      // 故意不退出：测「关 stdin 后等 shutdown_timeout_ms 再强杀」的关闭序列。
      return;
    }
    tail.whenComplete(() {
      if (!completer.isCompleted) completer.complete();
    });
  }, onError: (Object _) {
    if (!completer.isCompleted) completer.complete();
  });

  await completer.future;
  await stdout.flush();
  exit(0);
}
