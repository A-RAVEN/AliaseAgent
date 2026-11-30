// 集成测试（change `browser-headless-panel` 任务 5.6）：`browser.screenshot` 的
// 真实 JSON-RPC 通道 + 真实 HttpServer/WebSocket + 临时 sqlite + 假 sidecar。
//
// 覆盖：
//   ① 单聊：handle = sessionId，省略参数走配置缺省（quality/maxWidth）；
//   ② 群成员：groupId+memberId ⇒ handle = G::m1 / G::m2（两成员各自路由、不串）；
//   ③ 按组 id（无 groupId/memberId）⇒ handle = 组 id，sidecar 回 no_session ⇒
//      可归因 JSON-RPC 错误，不是空白页/空图；
//   ④ 超范围参数回落配置缺省；响应严格是八项；失败/畸形响应都可归因。
//
// 所有断言前先打印现场（TESTING.md §3.1）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/database_service.dart';

import 'helpers/fake_sidecar.dart';

const AgentTypeConfig _generalTemplate = AgentTypeConfig(
  name: 'general',
  provider: 'p',
  model: 'm',
  systemPrompt: '',
  tools: ['read_file'],
  maxContextTokens: 100000,
);

/// 配置里把三个截图键设成非缺省值：用来证明「省略参数 ⇒ 走配置缺省」。
final AppConfig _testConfig = AppConfig(
  version: 1,
  providers: const {
    'p': ProviderConfig(apiKey: 'k', baseUrl: 'http://127.0.0.1:1'),
  },
  agentTypes: const {'general': _generalTemplate},
  browserScreenshotQuality: 42,
  browserScreenshotMaxWidth: 800,
  browserScreenshotIntervalMs: 400,
);

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 按 handle 返回不同结果的假 sidecar：handle == 'G'（组 context 本身）回 no_session；
/// 其它 handle（单聊 id / 成员句柄）回一张「图像里带 handle 标签」的成功响应。
class _ScreenshotSidecar extends FakeSidecar {
  final List<String> handles = [];
  final List<String> requests = [];

  /// 非空时原样返回它（用来构造「ok 但没有图像」「非 JSON」等畸形响应）。
  String? fixedResponse;

  @override
  Future<String> browserScreenshot(String handle, String requestJson) {
    handles.add(handle);
    requests.add(requestJson);
    if (fixedResponse != null) return Future.value(fixedResponse);
    if (handle == 'G') {
      return Future.value(jsonEncode({
        'ok': false,
        'dead': true,
        'code': 'no_session',
        'error': "no live browser session for context 'G'",
      }));
    }
    final tag = handle.replaceAll(':', '_');
    return Future.value(jsonEncode({
      'ok': true,
      'image': 'IMG-$tag',
      'mime': 'image/jpeg',
      'width': 640,
      'height': 360,
      'byteLength': 4,
      'url': 'https://example.test/$tag',
      'title': 'TITLE-$tag',
    }));
  }
}

class _WsClient {
  _WsClient._(this._socket) {
    _subscription = _socket.listen((data) {
      final decoded = jsonDecode(data as String) as Map<String, dynamic>;
      final id = decoded['id'];
      if (id is int) {
        final pending = _pending.remove(id);
        pending?.complete(decoded);
      }
    });
  }

  final WebSocket _socket;
  late final StreamSubscription<dynamic> _subscription;
  final Map<int, Completer<Map<String, dynamic>>> _pending = {};
  int _nextId = 1;

  static Future<_WsClient> connect(Uri uri) async =>
      _WsClient._(await WebSocket.connect(uri.toString()));

  Future<Map<String, dynamic>> request(
    String method, [
    Map<String, dynamic> params = const {},
  ]) {
    final id = _nextId++;
    final completer = Completer<Map<String, dynamic>>();
    _pending[id] = completer;
    _socket.add(jsonEncode({
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      'params': params,
    }));
    return completer.future.timeout(const Duration(seconds: 15));
  }

  Future<void> close() async {
    await _subscription.cancel();
    await _socket.close();
  }
}

void main() {
  // 真实 IO（HttpServer / WebSocket / sqlite），不初始化 TestWidgetsFlutterBinding。
  late Directory dbDir;
  late HeadlessCore core;
  late _WsClient ws;
  late _ScreenshotSidecar sidecar;

  setUp(() async {
    dbDir = Directory.systemTemp.createTempSync('browser_screenshot_rpc_');
    sqfliteFfiInit();
    databaseFactory = databaseFactoryFfi;
    sidecar = _ScreenshotSidecar();
    core = await buildHeadlessCore(
      config: _testConfig,
      sidecar: sidecar,
      openDatabase: () => DatabaseService.openAt(dbDir.path),
      configPath: p.join(dbDir.path, 'config.json'),
      attachmentsDir: p.join(dbDir.path, 'attachments'),
      homeDir: dbDir.path,
    );
    await core.start();
    ws = await _WsClient.connect(core.websocketUrl);
  });

  tearDown(() async {
    await ws.close();
    await core.stop();
    try {
      dbDir.deleteSync(recursive: true);
    } catch (_) {
      // Windows 文件锁：临时目录删不掉不影响结果。
    }
  });

  test('单聊：handle = sessionId，省略参数走配置缺省 42/800，响应是八项', () async {
    final response = await ws.request('browser.screenshot', {'sessionId': 'single-1'});
    _obs('单聊响应', response);
    _obs('sidecar 收到的 handle', sidecar.handles);
    _obs('sidecar 收到的请求', sidecar.requests);
    expect(response.containsKey('error'), isFalse, reason: '单聊截图不该失败');
    final result = response['result'] as Map<String, dynamic>;
    expect(result.keys.toSet(),
        equals({'ok', 'image', 'mime', 'width', 'height', 'byteLength', 'url', 'title'}));
    expect(result['ok'], isTrue);
    expect(result['image'], 'IMG-single-1');
    expect(result['mime'], 'image/jpeg');
    expect(sidecar.handles, ['single-1'], reason: '单聊 handle 必须是 sessionId');
    final request = jsonDecode(sidecar.requests.single) as Map<String, dynamic>;
    expect(request['quality'], 42, reason: '省略 quality ⇒ 配置缺省 42');
    expect(request['maxWidth'], 800, reason: '省略 maxWidth ⇒ 配置缺省 800');
  });

  test('群成员：两成员各自 handle 路由、截图不串；组 id 路由回 no_session', () async {
    final m1 = await ws.request('browser.screenshot',
        {'sessionId': 'G', 'groupId': 'G', 'memberId': 'm1'});
    final m2 = await ws.request('browser.screenshot',
        {'sessionId': 'G', 'groupId': 'G', 'memberId': 'm2'});
    _obs('m1 响应', m1);
    _obs('m2 响应', m2);
    _obs('sidecar handles', sidecar.handles);
    expect((m1['result'] as Map)['image'], 'IMG-G__m1');
    expect((m2['result'] as Map)['image'], 'IMG-G__m2');
    expect((m1['result'] as Map)['url'], 'https://example.test/G__m1');
    expect((m2['result'] as Map)['url'], 'https://example.test/G__m2');
    expect(sidecar.handles, ['G::m1', 'G::m2'],
        reason: '核心必须构造成员句柄，不许把组 id 当成员 context 名');

    // 按组 id（无 groupId/memberId）：handle = 'G'，sidecar 回 no_session。
    final groupOnly = await ws.request('browser.screenshot', {'sessionId': 'G'});
    _obs('组 id 路由响应', groupOnly);
    expect(sidecar.handles.last, 'G');
    expect(groupOnly.containsKey('error'), isTrue,
        reason: '组 context 没有浏览器会话 ⇒ 必须回可归因错误，而不是空白图');
    final error = groupOnly['error'] as Map<String, dynamic>;
    expect(error['code'], -32603);
    expect('${error['message']}', contains('browser.screenshot 失败'));
    expect('${error['message']}', contains('handle "G"'));
    expect('${error['message']}', contains('no_session'));
    expect('${error['message']}', contains('no live browser session'));
  });

  test('超范围参数回落配置缺省（quality 999 / maxWidth -1 ⇒ 42/800）', () async {
    final response = await ws.request('browser.screenshot',
        {'sessionId': 'single-2', 'quality': 999, 'maxWidth': -1});
    _obs('超范围响应', response);
    expect(response.containsKey('error'), isFalse);
    final request = jsonDecode(sidecar.requests.single) as Map<String, dynamic>;
    _obs('实际请求', request);
    expect(request['quality'], 42);
    expect(request['maxWidth'], 800);
  });

  test('缺 sessionId / 类型错误 ⇒ -32602，且根本不调 sidecar', () async {
    final missing = await ws.request('browser.screenshot', {});
    final badGroup = await ws.request('browser.screenshot',
        {'sessionId': 's', 'groupId': 7, 'memberId': 'm'});
    _obs('缺 sessionId', missing);
    _obs('groupId 类型错', badGroup);
    expect((missing['error'] as Map)['code'], -32602);
    expect((badGroup['error'] as Map)['code'], -32602);
    expect(sidecar.handles, isEmpty, reason: '参数不合法时不许向 sidecar 发请求');
  });

  test('sidecar 回 ok 但没有图像 / 非 JSON ⇒ 可归因错误（不返回空图）', () async {
    sidecar.fixedResponse = '{"ok":true,"mime":"image/jpeg"}';
    final noImage = await ws.request('browser.screenshot', {'sessionId': 's'});
    _obs('无图像响应', noImage);
    expect(noImage.containsKey('error'), isTrue);
    expect('${(noImage['error'] as Map)['message']}', contains('没有图像'));

    sidecar.fixedResponse = 'not json at all';
    final garbled = await ws.request('browser.screenshot', {'sessionId': 's'});
    _obs('非 JSON 响应', garbled);
    expect(garbled.containsKey('error'), isTrue);
    expect('${(garbled['error'] as Map)['message']}', contains('无法解析'));
  });
}
