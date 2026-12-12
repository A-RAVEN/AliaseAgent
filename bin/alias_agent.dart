import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/core_cli.dart';
import 'package:alias_agent/core/core_protocol.dart';
import 'package:alias_agent/core/management_method_help.dart';
import 'package:alias_agent/services/logging.dart';
import 'package:alias_agent/services/runtime_paths.dart';

const _packaged = bool.fromEnvironment('ALIASAGENT_PACKAGED_CLI');
const _version = String.fromEnvironment(
  'ALIASAGENT_RELEASE_VERSION',
  defaultValue: 'dev',
);
const _usage =
    '''
AliasAgent CLI $_version
aliasagent [--profile daily|dev|test] [--port N] [--config PATH] methods [NAME]
aliasagent [--profile daily|dev|test] [--port N] [--config PATH] call NAME [--empty]
aliasagent [环境选项] mobile status|enable|apply|disable|pair|revoke [--empty]
aliasagent [环境选项] task status --group G --send-id K
aliasagent [环境选项] task wait --group G --send-id K [--timeout 秒]

methods 列举方法或显示指定方法的说明，无需连接核心。
call 从标准输入读取 UTF-8 JSON 对象至 EOF。空输入或 --empty 表示 {}。
mobile 使用同一核心的本机管理入口。enable/apply 和 revoke 从标准输入读取 JSON。
先验证核心身份，再发起调用。成功向 stdout 写一个 JSON 值。
退出码：2 输入错误，3 连接或身份错误，4 核心方法错误，5 等待超时，6 任务失败、提前停止或证据不足。任务结果写 stdout，诊断写 stderr。
''';

const _mobileActions = {
  'status',
  'enable',
  'apply',
  'disable',
  'pair',
  'revoke',
};

Future<void> main(List<String> args) async {
  stdout.encoding = utf8;
  stderr.encoding = utf8;
  debugPrint = (message, {wrapWidth}) => stderr.writeln(message);
  RuntimePaths? runtime;
  String? target;
  try {
    final index = args.indexWhere(
      const {'methods', 'call', 'task', 'mobile'}.contains,
    );
    final options = parseCoreArgs(index < 0 ? args : args.take(index).toList());
    if (options.help) {
      stdout.write(_usage);
      return;
    }
    if (index < 0 ||
        options.dataRoot != null ||
        options.lockPath != null ||
        options.webRoot != null) {
      throw const CoreCliException(_usage);
    }

    final command = args[index];
    final trailing = args.skip(index + 1).toList();
    if (command == 'methods' && trailing.isEmpty) {
      stdout.writeln(jsonEncode(kCoreRpcMethodNames));
      return;
    }
    final mobile = command == 'mobile';
    final empty =
        (command == 'call' || mobile) &&
        trailing.length == 2 &&
        trailing.last == '--empty';
    final task = command == 'task' ? _TaskQuery.parse(trailing) : null;
    if (task == null &&
        ((!empty && trailing.length != 1) ||
            !(mobile ? _mobileActions : kCoreRpcMethodNames).contains(
              trailing.first,
            ))) {
      throw CoreCliException(
        trailing.isEmpty ? _usage : '方法或参数无效：${trailing.join(' ')}',
      );
    }

    final method = task == null ? trailing.first : 'group.task.get';
    if (command == 'methods') {
      stdout.writeln(
        jsonEncode({
          'method': method,
          'documentation': 'Docs/user-guide/web-core-shim.md',
          ...?managementMethodHelp[method],
        }),
      );
      return;
    }

    final raw =
        empty ||
            task != null ||
            (mobile && const {'status', 'disable', 'pair'}.contains(method))
        ? ''
        : await utf8.decoder.bind(stdin).join();
    final input =
        task?.params ??
        (raw.trim().isEmpty ? <String, dynamic>{} : jsonDecode(raw));
    if (input is! Map<String, dynamic>) {
      throw const CoreCliException('标准输入必须是 UTF-8 JSON 对象');
    }

    runtime = RuntimePaths.resolve(
      profile: options.profile,
      defaultProfile:
          _packaged ||
              Platform.environment.containsKey('ALIASAGENT_PROGRAM_ROOT')
          ? RuntimeProfile.daily
          : RuntimeProfile.dev,
    );
    final configPath = runtime.validateOverride(options.configPath);
    final port = resolveCorePortWithSource(
      cliPort: options.port,
      configPath: configPath,
      runtime: runtime,
    ).port;
    if (port == 0) {
      throw const CoreCliException('连接需要实际监听端口，请用 --port 指定');
    }
    final uri = Uri(
      scheme: 'ws',
      host: kCoreBindHost,
      port: port,
      path: kCoreWebSocketPath,
    );
    target = '${runtime.profile.name} $uri';
    final checkDataRoot =
        runtime.profile != RuntimeProfile.test ||
        (Platform.environment['ALIASAGENT_PROFILE'] == 'test' &&
            Platform.environment.containsKey('ALIASAGENT_DATA_ROOT'));
    final result = task != null && task.wait
        ? await task.untilFinished(
            (remaining) => _call(
              uri,
              runtime!,
              checkDataRoot,
              method,
              input,
              remaining: remaining,
            ),
          )
        : await _call(
            uri,
            runtime,
            checkDataRoot,
            method,
            input,
            mobile: mobile,
          );
    stdout.writeln(jsonEncode(result));
  } on CoreCliException catch (error) {
    _fail(2, 'input', error.message);
  } on FormatException catch (error) {
    _fail(2, 'input', error.message);
  } on _MethodError catch (error) {
    _fail(4, 'rpc', error.error, target: target);
  } on Exception catch (error) {
    _fail(3, 'connection', error.toString(), target: target);
  } finally {
    runtime?.dispose();
  }
}

class _TaskQuery {
  const _TaskQuery(this.params, this.wait, this.timeout);
  final Map<String, dynamic> params;
  final bool wait;
  final Duration timeout;

  factory _TaskQuery.parse(List<String> args) {
    if (args.isEmpty || !{'status', 'wait'}.contains(args.first)) {
      throw const CoreCliException(_usage);
    }
    final wait = args.first == 'wait';
    final options = <String, String>{};
    final allowed = {'--group', '--send-id', if (wait) '--timeout'};
    for (var i = 1; i < args.length; i += 2) {
      final key = args[i];
      if (!allowed.contains(key) ||
          options.containsKey(key) ||
          i + 1 >= args.length ||
          args[i + 1].trim().isEmpty ||
          allowed.contains(args[i + 1])) {
        throw const CoreCliException(_usage);
      }
      options[key] = args[i + 1];
    }
    final seconds = int.tryParse(options['--timeout'] ?? '60');
    if (!options.containsKey('--group') ||
        !options.containsKey('--send-id') ||
        seconds == null ||
        seconds <= 0 ||
        Duration(seconds: seconds).inSeconds != seconds) {
      throw const CoreCliException(_usage);
    }
    return _TaskQuery(
      {'groupId': options['--group'], 'clientSendId': options['--send-id']},
      wait,
      Duration(seconds: seconds),
    );
  }

  Future<Object?> untilFinished(Future<Object?> Function(Duration) read) async {
    final clock = Stopwatch()..start();
    Map<String, dynamic>? last;
    while (clock.elapsed < timeout) {
      try {
        final value = await read(timeout - clock.elapsed);
        if (value is! Map<String, dynamic>) {
          throw const _MethodError('group.task.get 的结果必须是 JSON 对象');
        }
        last = value;
        switch (value['status']) {
          case 'completed':
            return value;
          case 'failed':
          case 'superseded':
          case 'cancelled':
          case 'interrupted':
          case 'indeterminate':
            exitCode = 6;
            return value;
          case 'unknown':
          case 'accepted':
          case 'running':
            break;
          default:
            throw _MethodError('group.task.get 返回未知状态 ${value['status']}');
        }
      } on TimeoutException {
        if (clock.elapsed < timeout) rethrow;
        break;
      }
      final remaining = timeout - clock.elapsed;
      if (remaining > Duration.zero) {
        const interval = Duration(milliseconds: 250);
        await Future<void>.delayed(remaining < interval ? remaining : interval);
      }
    }
    exitCode = 5;
    return {...params, ...?last, 'timedOut': true};
  }
}

void _fail(int code, String kind, Object error, {String? target}) {
  exitCode = code;
  stderr.writeln(jsonEncode({'kind': kind, 'target': ?target, 'error': error}));
}

class _MethodError implements Exception {
  const _MethodError(this.error);

  final Object error;
}

Future<Map<String, dynamic>> _mobileControl(
  HttpClient client,
  Uri socketUri,
  String action,
  Map<String, dynamic> params,
) async {
  final uri = socketUri.replace(
    scheme: 'http',
    path: '/mobile-control/$action',
  );
  final request = await client.postUrl(uri);
  request.followRedirects = false;
  request.headers.set('origin', uri.origin);
  request.headers.contentType = ContentType.json;
  request.write(jsonEncode(params));
  final response = await request.close();
  if (response.statusCode != HttpStatus.ok) {
    throw _MethodError({'action': action, 'httpStatus': response.statusCode});
  }
  final Object? value;
  try {
    value = jsonDecode(await utf8.decoder.bind(response).join());
  } on FormatException {
    throw const HttpException('移动访问控制返回无效 JSON');
  }
  if (value is! Map<String, dynamic>) {
    throw const HttpException('移动访问控制响应须为 JSON 对象');
  }
  return value;
}

Future<Object?> _call(
  Uri uri,
  RuntimePaths runtime,
  bool checkDataRoot,
  String method,
  Map<String, dynamic> params, {
  Duration? remaining,
  bool mobile = false,
}) async {
  final elapsed = Stopwatch()..start();
  Duration limit(Duration normal) {
    if (remaining == null) return normal;
    final left = remaining - elapsed.elapsed;
    return left < normal ? left : normal;
  }

  final client = HttpClient()..connectionTimeout = const Duration(seconds: 3);
  if (mobile) client.findProxy = (_) => 'DIRECT';
  WebSocket? socket;
  StreamIterator<dynamic>? incoming;
  StreamSubscription<dynamic>? subscription;
  try {
    final connection = await WebSocket.connect(
      uri.toString(),
      customClient: client,
    ).timeout(limit(const Duration(seconds: 5)));
    socket = connection;
    final messages = StreamController<dynamic>();
    subscription = connection.listen(
      messages.add,
      onError: messages.addError,
      onDone: messages.close,
    );
    final frames = StreamIterator<dynamic>(messages.stream);
    incoming = frames;

    Future<Object?> request(
      int id,
      String name,
      Map<String, dynamic> args,
      Duration timeout,
    ) async {
      connection.add(
        jsonEncode({
          'jsonrpc': '2.0',
          'id': id,
          'method': name,
          'params': args,
        }),
      );
      final deadline = Stopwatch()..start();
      while (await frames.moveNext().timeout(
        limit(timeout - deadline.elapsed),
      )) {
        final frame = frames.current;
        if (frame is! String) {
          throw const WebSocketException('核心返回了非文本消息');
        }
        final Object? response;
        try {
          response = jsonDecode(frame);
        } on FormatException {
          throw const WebSocketException('核心返回无效 JSON');
        }
        if (response is! Map<String, dynamic> || response['jsonrpc'] != '2.0') {
          throw const WebSocketException('核心返回无效 RPC 消息');
        }
        if (response['id'] != id) continue; // 核心也会在同一通道发送事件。
        final error = response['error'];
        if (error is Map<String, dynamic>) {
          if (id == 1) {
            throw WebSocketException('核心身份核验失败：${jsonEncode(error)}');
          }
          throw _MethodError(
            name == 'group.task.get' && error['code'] == -32601
                ? {
                    ...error,
                    'method': name,
                    'hint': '目标核心未提供群任务查询，请核对核心与 CLI 版本。',
                  }
                : error,
          );
        }
        if (!response.containsKey('result')) {
          throw const WebSocketException('RPC 响应缺少 result');
        }
        return response['result'];
      }
      throw const WebSocketException('核心关闭了连接');
    }

    final identity = await request(
      1,
      'core.ping',
      {},
      const Duration(seconds: 5),
    );
    if (identity is! Map<String, dynamic> ||
        identity['ok'] != true ||
        identity['service'] != kCoreService ||
        identity['protocolVersion'] != kCoreProtocolVersion ||
        identity['profile'] != runtime.profile.name) {
      throw WebSocketException('核心身份不匹配：${jsonEncode(identity)}');
    }
    final root = identity['dataRoot'];
    if (checkDataRoot &&
        (root is! String ||
            !RuntimePaths.contains(runtime.dataRoot, root) ||
            !RuntimePaths.contains(root, runtime.dataRoot))) {
      throw WebSocketException('核心数据根不匹配：期望 ${runtime.dataRoot}，收到 $root');
    }
    if (mobile) {
      // Keep the checked WebSocket open while using that same loopback listener.
      final action = method == 'apply' ? 'enable' : method;
      return await _mobileControl(
        client,
        uri,
        action,
        params,
      ).timeout(const Duration(seconds: 30));
    }
    if (method == 'core.ping' && params.isEmpty) return identity;
    return await request(2, method, params, const Duration(minutes: 5));
  } finally {
    final closing = socket?.close();
    client.close(force: true);
    try {
      await closing?.timeout(const Duration(seconds: 1), onTimeout: () {});
    } finally {
      await subscription?.cancel();
      await incoming?.cancel();
    }
  }
}
