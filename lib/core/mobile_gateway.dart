import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'package:path/path.dart' as p;
import 'mobile_credentials.dart';
import 'mobile_tunnel.dart';

typedef MobileSocketHandler =
    Future<void> Function(HttpRequest, String, String);

class MobileGateway {
  MobileGateway(
    this.root, {
    required this.serveAsset,
    required this.serveSocket,
    required this.allowCpolar,
    MobileTunnel Function()? tunnelFactory,
    Future<bool> Function(Uri, String)? verify,
  }) : credentials = MobileCredentials(root),
       newTunnel = tunnelFactory ?? MobileTunnel.new,
       verifyEndpoint = verify ?? _verify;
  final Directory root;
  final bool allowCpolar;
  final Future<void> Function(HttpRequest) serveAsset;
  final MobileSocketHandler serveSocket;
  final MobileCredentials credentials;
  final MobileTunnel Function() newTunnel;
  final Future<bool> Function(Uri, String) verifyEndpoint;
  MobileTunnelOptions options = MobileTunnelOptions();
  HttpServer? _server;
  MobileTunnel? _tunnel;
  Timer? _retry, _timeout;
  int _attempts = 0, _generation = 0;
  bool _enabled = false;
  Uri? _origin;
  String _challenge = '';
  String state = '已关闭';
  final _sockets =
      <WebSocket, ({String device, String session, Timer timer})>{};
  Future<void> _queue = Future.value();
  File get _settings => File(p.join(root.path, 'settings.json'));
  int? get port => _server?.port;

  Future<T> _serial<T>(Future<T> Function() action) {
    final task = _queue.then((_) => action());
    _queue = task.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return task;
  }

  Future<void> restore() async {
    if (!_settings.existsSync()) return;
    try {
      final data = jsonDecode(_settings.readAsStringSync()) as Map;
      options = MobileTunnelOptions.parse(data);
      if (data['verifiedDigest'] case final Object digest) {
        if (options.executable.isEmpty ||
            digest is! String ||
            !RegExp(r'^[a-f0-9]{64}$').hasMatch(digest)) {
          throw const FormatException('无效的 cpolar 文件摘要');
        }
        options = options.withVerifiedDigest(digest);
      }
      if (data['enabled'] == true && allowCpolar) await enable(options);
    } catch (_) {
      state = '无法恢复移动访问，请在桌面检查设置';
    }
  }

  Map<String, dynamic> status() => {
    'enabled': _enabled,
    'state': state,
    'origin': _origin?.origin,
    'options': options.toJson(),
    'devices': credentials.devices,
  };
  Future<void> enable(MobileTunnelOptions next) => _serial(() => _enable(next));

  Future<void> _enable(MobileTunnelOptions next) async {
    if (!allowCpolar) throw StateError('测试环境不能连接真实 cpolar 账号');
    await _stop();
    options = next;
    _enabled = true;
    _saveSettings(enabled: true);
    await _start();
  }

  Future<void> _start() async {
    final generation = ++_generation;
    try {
      _server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      _server!.listen(
        _handle,
        onError: (Object _) => _failure(generation, '网关连接异常'),
        onDone: () => _failure(generation, '网关监听已断开'),
      );
      _challenge = mobileSecret();
      state = '网关已就绪，正在连接 cpolar';
      final tunnel = _tunnel = newTunnel();
      _timeout = Timer(
        const Duration(seconds: 45),
        () => _failure(generation, 'cpolar 连接超时'),
      );
      await tunnel.start(root, port!, options, (uri) async {
        if (generation != _generation || _retry != null) return;
        state = '正在验证公网入口';
        final ok = await verifyEndpoint(uri, _challenge);
        if (generation != _generation || _retry != null) return;
        if (!ok) {
          _failure(generation, '公网入口验证失败');
          return;
        }
        _timeout?.cancel();
        if (_origin != uri) {
          _forgetSessions();
          credentials.bind(uri.origin);
        }
        _origin = uri;
        state = '公网入口已就绪';
        _attempts = 0;
      }, (reason) => _failure(generation, reason));
    } catch (error) {
      _failure(
        generation,
        error is StateError ? error.message : '无法启动 cpolar，请检查客户端和账号配置',
      );
    }
  }

  void _failure(int generation, String reason) {
    if (generation != _generation || _retry != null) return;
    final failed = ++_generation;
    _timeout?.cancel();
    _forgetSessions();
    state = reason;
    final delay = Duration(seconds: min(60, 2 << min(5, _attempts++)));
    unawaited(
      _serial(() async {
        if (failed != _generation) return;
        await _release();
        _retry = Timer(
          delay,
          () => _serial(() async {
            if (failed != _generation || !_enabled) return;
            _retry = null;
            await _start();
          }),
        );
      }),
    );
  }

  static Future<bool> _verify(Uri uri, String nonce) async {
    final client = HttpClient()..connectionTimeout = const Duration(seconds: 6);
    try {
      final request = await client.getUrl(uri.resolve('/mobile-health'));
      request.followRedirects = false;
      final res = await request.close().timeout(const Duration(seconds: 8));
      if (res.statusCode != 200) return false;
      final bytes = <int>[];
      await for (final chunk in res.timeout(const Duration(seconds: 6))) {
        if (bytes.length + chunk.length > nonce.length) return false;
        bytes.addAll(chunk);
      }
      return utf8.decode(bytes) == nonce;
    } catch (_) {
      return false;
    } finally {
      client.close(force: true);
    }
  }

  void _forgetSessions() {
    _origin = null;
    credentials.bind(null);
    for (final socket in _sockets.keys.toList()) {
      unawaited(socket.close(4001, 'renew'));
    }
  }

  Future<void> _stop() async {
    ++_generation;
    _retry?.cancel();
    _retry = null;
    _timeout?.cancel();
    _forgetSessions();
    await _release();
  }

  Future<void> _release() async {
    await _server?.close(force: true);
    _server = null;
    await _tunnel?.stop();
    _tunnel = null;
  }

  Future<void> shutdown() => _serial(_stop);
  Future<void> disable() => _serial(_disable);

  Future<void> _disable() async {
    _saveSettings(enabled: false);
    _enabled = false;
    await _stop();
    state = '已关闭';
    _attempts = 0;
  }

  void _saveSettings({required bool enabled}) {
    saveMobileJson(_settings, {
      'enabled': enabled,
      ...options.toJson(),
      'verifiedDigest': ?options.verifiedDigest,
    });
  }

  Future<MobileTunnelOptions> _verifyRemoteOptions(Map body) async {
    final next = MobileTunnelOptions.parse({
      'executable': options.executable,
      ...body,
    });
    if (next.executable.isEmpty) return next;
    final tunnel = _tunnel ?? newTunnel();
    final digest = await tunnel.clientDigest(next.executable);
    if (digest == options.verifiedDigest)
      return next.withVerifiedDigest(digest);
    final installed = tunnel.findExecutable('', localOnly: true);
    final selected =
        options.verifiedDigest == null && options.executable.isNotEmpty
        ? tunnel.findExecutable(options.executable, localOnly: true)
        : null;
    final trustedPaths = {?selected, ?installed};
    if (trustedPaths.isEmpty && options.verifiedDigest == null) {
      throw StateError('找不到电脑已信任的 cpolar，请先安装或在电脑上配置客户端');
    }
    for (final path in trustedPaths) {
      if (digest == await tunnel.clientDigest(path)) {
        return next.withVerifiedDigest(digest);
      }
    }
    throw StateError('所选文件与电脑上已信任的 cpolar 客户端内容不一致');
  }

  bool validSession(String key) => credentials.authorize(key) != null;
  void track(WebSocket socket, String device, String session) {
    if (!validSession(session)) {
      unawaited(socket.close(4001, 'renew'));
      return;
    }
    final timer = Timer.periodic(const Duration(seconds: 5), (_) {
      if (!validSession(session)) unawaited(socket.close(4001, 'renew'));
    });
    _sockets[socket] = (device: device, session: session, timer: timer);
  }

  void untrack(WebSocket socket) => _sockets.remove(socket)?.timer.cancel();
  void revoke(String id) {
    credentials.revoke(id);
    for (final e in _sockets.entries.toList()) {
      if (e.value.device == id) unawaited(e.key.close(4003, 'revoked'));
    }
  }

  static Future<void> _reply(
    HttpRequest r,
    int code, [
    String body = '',
  ]) async {
    r.response.statusCode = code;
    r.response.write(body);
    await r.response.close();
  }

  static Future<String> _body(HttpRequest r) async {
    final data = <int>[];
    await for (final chunk in r) {
      if (data.length + chunk.length > 4096) {
        throw const FormatException('请求过大');
      }
      data.addAll(chunk);
    }
    return utf8.decode(data);
  }

  Future<void> control(HttpRequest r) async {
    final host = r.headers.value('host');
    final localPort = r.connectionInfo?.localPort;
    if (r.method != 'POST' ||
        !{'127.0.0.1:$localPort', 'localhost:$localPort'}.contains(host) ||
        r.headers.value('origin') != 'http://$host') {
      await _reply(r, 403);
      return;
    }
    await _applyControl(r);
  }

  Future<void> _applyControl(HttpRequest r, {String? session}) async {
    r.response.headers.set('cache-control', 'no-store');
    r.response.headers.contentType = ContentType.json;
    try {
      final body = jsonDecode(await _body(r)) as Map;
      if (session != null && !validSession(session)) {
        await _reply(r, 401);
        return;
      }
      Object result;
      switch (r.uri.path) {
        case '/mobile-control/status':
          result = status();
        case '/mobile-control/enable':
          if (session != null) {
            await _serial(() async {
              if (!validSession(session)) {
                await _reply(r, 401);
                return;
              }
              if (!allowCpolar) throw StateError('此环境未启用隧道');
              final next = await _verifyRemoteOptions(body);
              if (!validSession(session)) {
                await _reply(r, 401);
                return;
              }
              await _reply(
                r,
                202,
                jsonEncode({...status(), 'state': '正在应用新的入口设置'}),
              );
              await _enable(next);
            });
            return;
          }
          await enable(MobileTunnelOptions.parse(body));
          result = status();
        case '/mobile-control/disable':
          if (session != null) {
            await _serial(() async {
              if (!validSession(session)) {
                await _reply(r, 401);
                return;
              }
              // Flush the acknowledgement before closing this very HTTP listener.
              await _reply(
                r,
                202,
                jsonEncode({
                  ...status(),
                  'enabled': false,
                  'origin': null,
                  'state': '正在关闭远程访问',
                }),
              );
              await _disable();
            });
            return;
          }
          await disable();
          result = status();
        case '/mobile-control/pair':
          result = credentials.openPairing();
        case '/mobile-control/revoke':
          revoke(body['id'] as String);
          result = status();
        default:
          await _reply(r, 404);
          return;
      }
      await _reply(r, 200, jsonEncode(result));
    } catch (e) {
      await _reply(
        r,
        400,
        jsonEncode({'error': e is StateError ? e.message : '请检查移动访问设置'}),
      );
    }
  }

  Future<void> _handle(HttpRequest r) async {
    try {
      r.response.headers.set('cache-control', 'no-store');
      r.response.headers.set('referrer-policy', 'no-referrer');
      r.response.headers.set('x-content-type-options', 'nosniff');
      r.response.headers.set('x-frame-options', 'DENY');
      final path = r.uri.path;
      if (path == '/mobile-health' && r.method == 'GET') {
        await _reply(r, 200, _challenge);
        return;
      }
      final origin = _origin;
      if (origin == null || r.headers.value('host') != origin.authority) {
        await _reply(r, 403);
        return;
      }
      String? cookie(String name) =>
          r.cookies.where((c) => c.name == name).firstOrNull?.value;
      final key = cookie('__Host-aa_session');
      final id = credentials.authorize(key);
      if (path == '/pair' && r.method == 'GET') {
        r.response.headers.contentType = ContentType.html;
        await _reply(r, 200, _pairPage);
        return;
      }
      if (r.method == 'POST' &&
          (path == '/pair/exchange' || path == '/pair/renew')) {
        if (r.headers.value('origin') != origin.origin) {
          await _reply(r, 403);
          return;
        }
        if (path == '/pair/renew' && id != null) {
          await _reply(r, 204);
          return;
        }
        final grant = path == '/pair/exchange'
            ? credentials.exchange(
                await _body(r),
                label: _deviceLabel(r.headers.value('user-agent') ?? ''),
              )
            : credentials.renew(cookie('__Host-aa_device'));
        if (grant == null) {
          await _reply(r, 401);
          return;
        }
        void set(String name, String value, int seconds) {
          r.response.cookies.add(
            Cookie(name, value)
              ..path = '/'
              ..secure = true
              ..httpOnly = true
              ..sameSite = SameSite.strict
              ..maxAge = seconds,
          );
        }

        set('__Host-aa_session', grant.session, 1800);
        if (grant.device != null) {
          set('__Host-aa_device', grant.device!, 90 * 86400);
        }
        await _reply(r, 204);
        return;
      }
      if (id == null) {
        if (path == '/' && r.method == 'GET') {
          r.response.headers.set('location', '/pair');
          await _reply(r, 303);
        } else {
          await _reply(r, 401);
        }
        return;
      }
      if (path.startsWith('/mobile-control/')) {
        if (r.method != 'POST' || r.headers.value('origin') != origin.origin) {
          await _reply(r, 403);
          return;
        }
        await _applyControl(r, session: key!);
        return;
      }
      if (path == '/ws') {
        if (r.headers.value('origin') != origin.origin) {
          await _reply(r, 403);
          return;
        }
        await serveSocket(r, id, key!);
        return;
      }
      if ((r.method == 'GET' || r.method == 'HEAD') &&
          (path == '/' ||
              path == '/generated-image' ||
              path.startsWith('/assets/'))) {
        await serveAsset(r);
        return;
      }
      await _reply(r, 404);
    } catch (_) {
      try {
        await _reply(r, 400);
      } catch (_) {}
    }
  }
}

String _deviceLabel(String agent) {
  if (agent.contains('Android')) return 'Android 手机';
  if (agent.contains('iPhone')) return 'iPhone';
  if (agent.contains('iPad')) return 'iPad';
  if (agent.contains('Windows')) return 'Windows 浏览器';
  return '手机浏览器';
}

const _pairPage =
    '''<!doctype html><html lang="zh-CN" data-aliasagent-mobile="pairing"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>连接 AliasAgent</title><style>body{color-scheme:dark;background:#111521;color:#e7ebf3;font:1rem/1.6 system-ui;margin:12vh auto;max-width:30rem;padding:1.5rem}button{font:inherit;padding:.4em 1em}</style>
<h1>连接 AliasAgent</h1><p id="status" role="status">正在连接电脑…</p><button hidden id="retry">重试连接</button>
<script>const code=location.hash.slice(1);history.replaceState(null,'','/pair');
window.addEventListener('hashchange',()=>{if(location.hash)location.reload()});
const retry=document.getElementById('retry'),statusText=document.getElementById('status');
const mobile=document.documentElement.dataset;
async function connect(){mobile.aliasagentMobile='pairing';retry.hidden=true;statusText.textContent='正在连接电脑…';try {
async function post(path,body){return fetch(path,{method:'POST',body,cache:'no-store'})}
let res=await post('/pair/renew');if(res.status===401&&code)res=await post('/pair/exchange',code);
if(res.ok){location.replace('/');return}
mobile.aliasagentMobile=res.status===401?'unauthorized':'offline';
retry.hidden=res.status===401;
statusText.textContent=res.status===401?'请在电脑的「移动访问」中生成新二维码，用手机相机扫码。':'连接失败，请检查电脑上的移动访问状态。';
}catch{mobile.aliasagentMobile='offline';statusText.textContent='暂时连不上电脑，请检查网络后重试。';retry.hidden=false}}
retry.onclick=connect;connect()</script></html>''';
