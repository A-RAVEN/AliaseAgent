import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'package:path/path.dart' as p;
import 'mobile_credentials.dart';
import 'mobile_tunnel.dart';

typedef MobileSocketHandler =
    Future<void> Function(HttpRequest, String, String);

typedef MobileAuthorization = ({String device, String session, int epoch});
typedef MobileResponseWriter = Future<bool> Function(MobileReply reply);

abstract interface class MobileListenerTransport {
  Future<int> listen(int epoch);
  Future<void> unlisten(int epoch);
}

class MobileRequest {
  const MobileRequest({
    required this.method,
    required this.path,
    required this.query,
    required this.localPort,
    required this.headers,
    required this.body,
  });

  final String method;
  final String path;
  final String query;
  final int localPort;
  final List<(String, String)> headers;
  final Future<String> Function() body;

  String? header(String name) {
    final values = headers.where((item) => item.$1.toLowerCase() == name);
    if (values.length > 1) throw const FormatException('重复的请求头');
    return values.firstOrNull?.$2;
  }

  String? cookie(String name) {
    for (final (key, value) in headers) {
      if (key.toLowerCase() != 'cookie') continue;
      for (final segment in value.split(';')) {
        final item = segment.trimLeft();
        if (item.startsWith('$name=')) return item.substring(name.length + 1);
      }
    }
    return null;
  }
}

class MobileReply {
  const MobileReply(
    this.status, {
    this.headers = const {},
    this.cookies = const [],
    this.body = '',
    this.afterDelivery = false,
    this.asset,
    this.authorization,
  });

  final int status;
  final Map<String, String> headers;
  final List<String> cookies;
  final String body;
  final bool afterDelivery;
  final String? asset;
  final MobileAuthorization? authorization;

  MobileReply withHeaders(Map<String, String> extra) => MobileReply(
    status,
    headers: {...extra, ...headers},
    cookies: cookies,
    body: body,
    afterDelivery: afterDelivery,
    asset: asset,
    authorization: authorization,
  );
}

class MobileGateway {
  MobileGateway(
    this.root, {
    required this.serveAsset,
    required this.serveSocket,
    required this.allowCpolar,
    MobileTunnel Function()? tunnelFactory,
    Future<bool> Function(Uri, String)? verify,
    DateTime Function()? clock,
  }) : credentials = MobileCredentials(root, clock: clock),
       newTunnel = tunnelFactory ?? MobileTunnel.new,
       verifyEndpoint = verify ?? verifyHealth;
  final Directory root;
  final bool allowCpolar;
  final Future<void> Function(HttpRequest) serveAsset;
  final MobileSocketHandler serveSocket;
  final MobileCredentials credentials;
  final MobileTunnel Function() newTunnel;
  final Future<bool> Function(Uri, String) verifyEndpoint;
  MobileTunnelOptions options = MobileTunnelOptions();
  HttpServer? _server;
  MobileListenerTransport? _transport;
  int? _remotePort, _listenerEpoch;
  MobileTunnel? _tunnel;
  Timer? _retry, _timeout;
  int _attempts = 0, _generation = 0;
  bool _enabled = false;
  bool _shuttingDown = false;
  Uri? _origin;
  String _challenge = '';
  String state = '已关闭';
  final _sockets =
      <
        Object,
        ({
          MobileAuthorization auth,
          Timer timer,
          void Function(int, String) close,
        })
      >{};

  Future<void> _queue = Future.value();
  File get _settings => File(p.join(root.path, 'settings.json'));
  int? get port => _remotePort ?? _server?.port;
  int get epoch => _generation;

  void attachTransport(MobileListenerTransport transport) {
    if (_server != null || _transport != null) throw StateError('移动监听已配置');
    _transport = transport;
  }

  void listenerLost(int epoch) => _failure(epoch, '网关监听已断开');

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
    if (_shuttingDown) throw StateError('移动访问正在停止');
    if (!allowCpolar) throw StateError('测试环境不能连接真实 cpolar 账号');
    _saveSettings(enabled: true, next: next);
    options = next;
    _enabled = true;
    state = '正在启动移动访问';
    final generation = _invalidateCurrent();
    await _releaseOrRetry(generation, onReleased: _start);
  }

  Future<void> _start() async {
    final generation = ++_generation;
    try {
      final transport = _transport;
      if (transport == null) {
        _server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        _server!.listen(
          _handle,
          onError: (Object _) => _failure(generation, '网关连接异常'),
          onDone: () => listenerLost(generation),
        );
      } else {
        _listenerEpoch = generation;
        _remotePort = await transport.listen(generation);
      }
      if (generation != _generation) return;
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
    final delay = _retryDelay();
    unawaited(
      _serial(
        () => _releaseOrRetry(
          failed,
          onReleased: () async {
            if (_enabled) _retryAfter(failed, delay, _start);
          },
        ),
      ),
    );
  }

  Duration _retryDelay() =>
      Duration(seconds: min(60, 2 << min(5, _attempts++)));

  void _retryAfter(
    int generation,
    Duration delay,
    Future<void> Function() attempt,
  ) {
    _retry = Timer(delay, () {
      unawaited(
        _serial(() async {
          if (generation != _generation) return;
          _retry = null;
          await attempt();
        }),
      );
    });
  }

  Future<void> _releaseOrRetry(
    int generation, {
    Future<void> Function()? onReleased,
  }) async {
    if (generation != _generation) return;
    try {
      await _release();
    } catch (_) {
      if (generation == _generation) {
        _retryAfter(
          generation,
          _retryDelay(),
          () => _releaseOrRetry(generation, onReleased: onReleased),
        );
      }
      return;
    }
    if (generation == _generation) await onReleased?.call();
  }

  static Future<bool> verifyHealth(
    Uri uri,
    String nonce, {
    HttpClient Function()? clientFactory,
  }) async {
    final client = (clientFactory?.call() ?? HttpClient())
      ..connectionTimeout = const Duration(seconds: 6);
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
    for (final id in _sockets.keys.toList()) {
      _closeSocket(id, 4001, 'renew');
    }
  }

  int _invalidateCurrent() {
    final generation = ++_generation;
    _retry?.cancel();
    _retry = null;
    _timeout?.cancel();
    _forgetSessions();
    return generation;
  }

  Future<void> _release() async {
    await _server?.close(force: true);
    _server = null;
    final epoch = _listenerEpoch;
    _remotePort = null;
    final tunnel = _tunnel;
    _tunnel = null;
    try {
      if (epoch != null) {
        // A timeout does not say whether Rust still owns the listener. Keep
        // the epoch until the same unlisten operation is acknowledged.
        await _transport!.unlisten(epoch);
        _listenerEpoch = null;
      }
    } finally {
      await tunnel?.stop();
    }
  }

  Future<void> shutdown() {
    if (!_shuttingDown) {
      _shuttingDown = true;
      _invalidateCurrent();
    }
    return _serial(_release);
  }

  Future<void> disable() => _serial(_disable);

  Future<void> _disable() async {
    if (_shuttingDown) throw StateError('移动访问正在停止');
    _saveSettings(enabled: false);
    _enabled = false;
    final generation = _invalidateCurrent();
    state = '已关闭';
    _attempts = 0;
    await _releaseOrRetry(generation);
  }

  void _saveSettings({required bool enabled, MobileTunnelOptions? next}) {
    final selected = next ?? options;
    saveMobileJson(_settings, {
      'enabled': enabled,
      ...selected.toJson(),
      'verifiedDigest': ?selected.verifiedDigest,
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
    if (digest == options.verifiedDigest) {
      return next.withVerifiedDigest(digest);
    }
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

  bool validAuthorization(MobileAuthorization auth) =>
      auth.epoch == epoch && credentials.authorize(auth.session) == auth.device;

  bool track(
    Object socket,
    MobileAuthorization auth,
    void Function(int, String) close,
  ) {
    if (!validAuthorization(auth)) {
      close(4001, 'renew');
      return false;
    }
    final timer = Timer.periodic(const Duration(seconds: 5), (_) {
      if (!validAuthorization(auth)) _closeSocket(socket, 4001, 'renew');
    });
    _sockets[socket] = (auth: auth, timer: timer, close: close);
    return true;
  }

  void untrack(Object socket) => _sockets.remove(socket)?.timer.cancel();

  void _closeSocket(Object socket, int code, String reason) {
    final tracked = _sockets.remove(socket);
    tracked?.timer.cancel();
    tracked?.close(code, reason);
  }

  void revoke(String id) {
    credentials.revoke(id);
    for (final item in _sockets.entries.toList()) {
      if (item.value.auth.device == id) _closeSocket(item.key, 4003, 'revoked');
    }
  }

  static const _securityHeaders = {
    'cache-control': 'no-store',
    'referrer-policy': 'no-referrer',
    'x-content-type-options': 'nosniff',
    'x-frame-options': 'DENY',
  };

  Future<void> control(HttpRequest request) =>
      controlRequest(_request(request), (reply) => _writeHttp(request, reply));

  Future<void> _handle(HttpRequest request) =>
      mobileRequest(_request(request), (reply) => _writeHttp(request, reply));

  MobileRequest _request(HttpRequest request) {
    final headers = <(String, String)>[];
    request.headers.forEach((name, values) {
      for (final value in values) {
        headers.add((name, value));
      }
    });
    return MobileRequest(
      method: request.method,
      path: request.uri.path,
      query: request.uri.query,
      localPort: request.connectionInfo?.localPort ?? 0,
      headers: headers,
      body: () async {
        final bytes = <int>[];
        await for (final chunk in request) {
          if (bytes.length + chunk.length > 4096) {
            throw const FormatException('请求过大');
          }
          bytes.addAll(chunk);
        }
        return utf8.decode(bytes);
      },
    );
  }

  Future<bool> _writeHttp(HttpRequest request, MobileReply reply) async {
    final response = request.response;
    for (final MapEntry(key: name, value: value) in reply.headers.entries) {
      response.headers.set(name, value);
    }
    for (final cookie in reply.cookies) {
      response.headers.add('set-cookie', cookie);
    }
    if (reply.asset != null) {
      await serveAsset(request);
    } else if (reply.authorization case final auth?) {
      await serveSocket(request, auth.device, auth.session);
    } else {
      response.statusCode = reply.status;
      response.write(reply.body);
      await response.close();
    }
    return true;
  }

  Future<void> controlRequest(
    MobileRequest request,
    MobileResponseWriter respond,
  ) async {
    try {
      final host = request.header('host');
      if (request.method != 'POST' ||
          !{
            '127.0.0.1:${request.localPort}',
            'localhost:${request.localPort}',
          }.contains(host) ||
          request.header('origin') != 'http://$host') {
        await respond(const MobileReply(403));
        return;
      }
      await _applyControl(request, respond);
    } on FormatException {
      await respond(const MobileReply(400));
    }
  }

  Future<void> _applyControl(
    MobileRequest request,
    MobileResponseWriter response, {
    MobileAuthorization? auth,
  }) async {
    var responded = false;
    Future<bool> reply(int status, [Object? body, bool afterDelivery = false]) {
      if (responded) return Future.value(false);
      responded = true;
      return response(
        MobileReply(
          status,
          headers: const {
            'cache-control': 'no-store',
            'content-type': 'application/json; charset=utf-8',
          },
          body: body == null ? '' : jsonEncode(body),
          afterDelivery: afterDelivery,
        ),
      );
    }

    try {
      final body = jsonDecode(await request.body()) as Map;
      if (auth != null && !validAuthorization(auth)) {
        await reply(401);
        return;
      }
      Object result;
      switch (request.path) {
        case '/mobile-control/status':
          result = status();
        case '/mobile-control/enable':
          if (auth != null) {
            await _serial(() async {
              if (!validAuthorization(auth)) {
                await reply(401);
                return;
              }
              if (!allowCpolar) throw StateError('此环境未启用隧道');
              final next = await _verifyRemoteOptions(body);
              if (!validAuthorization(auth)) {
                await reply(401);
                return;
              }
              if (await reply(202, {
                    ...status(),
                    'state': '正在应用新的入口设置',
                  }, true) &&
                  validAuthorization(auth)) {
                await _enable(next);
              }
            });
            return;
          }
          await enable(MobileTunnelOptions.parse(body));
          result = status();
        case '/mobile-control/disable':
          if (auth != null) {
            await _serial(() async {
              if (!validAuthorization(auth)) {
                await reply(401);
                return;
              }
              if (await reply(202, {
                    ...status(),
                    'enabled': false,
                    'origin': null,
                    'state': '正在关闭远程访问',
                  }, true) &&
                  validAuthorization(auth)) {
                await _disable();
              }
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
          await reply(404);
          return;
      }
      await reply(200, result);
    } catch (error) {
      await reply(400, {
        'error': error is StateError ? error.message : '请检查移动访问设置',
      });
    }
  }

  Future<void> mobileRequest(
    MobileRequest request,
    MobileResponseWriter response, {
    int? listenerEpoch,
  }) async {
    Future<bool> reply(MobileReply result) =>
        response(result.withHeaders(_securityHeaders));
    try {
      if (listenerEpoch != null && listenerEpoch != _listenerEpoch) {
        await reply(const MobileReply(403));
        return;
      }
      final generation = epoch;
      final path = request.path;
      if (path == '/mobile-health' && request.method == 'GET') {
        await reply(MobileReply(200, body: _challenge));
        return;
      }
      final origin = _origin;
      if (origin == null || request.header('host') != origin.authority) {
        await reply(const MobileReply(403));
        return;
      }
      final key = request.cookie('__Host-aa_session');
      final id = credentials.authorize(key);
      final auth = id == null
          ? null
          : (device: id, session: key!, epoch: generation);
      if (path == '/pair' && request.method == 'GET') {
        await reply(
          const MobileReply(
            200,
            headers: {'content-type': 'text/html; charset=utf-8'},
            body: _pairPage,
          ),
        );
        return;
      }
      if (request.method == 'POST' &&
          (path == '/pair/exchange' || path == '/pair/renew')) {
        if (request.header('origin') != origin.origin) {
          await reply(const MobileReply(403));
          return;
        }
        if (path == '/pair/renew' && auth != null) {
          await reply(const MobileReply(204));
          return;
        }
        final MobileGrant? grant;
        if (path == '/pair/exchange') {
          final code = await request.body();
          if (epoch != generation || _origin != origin) {
            await reply(const MobileReply(403));
            return;
          }
          grant = credentials.exchange(
            code,
            label: _deviceLabel(request.header('user-agent') ?? ''),
          );
        } else {
          grant = credentials.renew(request.cookie('__Host-aa_device'));
        }
        if (grant == null) {
          await reply(const MobileReply(401));
          return;
        }
        String cookie(String name, String value, int seconds) =>
            (Cookie(name, value)
                  ..path = '/'
                  ..secure = true
                  ..httpOnly = true
                  ..sameSite = SameSite.strict
                  ..maxAge = seconds)
                .toString();
        await reply(
          MobileReply(
            204,
            cookies: [
              cookie('__Host-aa_session', grant.session, 1800),
              if (grant.device case final device?)
                cookie('__Host-aa_device', device, 90 * 86400),
            ],
          ),
        );
        return;
      }
      if (auth == null) {
        await reply(
          path == '/' && request.method == 'GET'
              ? const MobileReply(303, headers: {'location': '/pair'})
              : const MobileReply(401),
        );
        return;
      }
      if (path.startsWith('/mobile-control/')) {
        if (request.method != 'POST' ||
            request.header('origin') != origin.origin) {
          await reply(const MobileReply(403));
          return;
        }
        await _applyControl(request, reply, auth: auth);
        return;
      }
      if (path == '/ws') {
        if (request.header('origin') != origin.origin) {
          await reply(const MobileReply(403));
          return;
        }
        await reply(MobileReply(200, authorization: auth));
        return;
      }
      if ((request.method == 'GET' || request.method == 'HEAD') &&
          (path == '/' ||
              path == '/generated-image' ||
              path.startsWith('/assets/'))) {
        await reply(
          MobileReply(
            200,
            asset: switch (path) {
              '/' => 'mobileIndex',
              '/generated-image' => 'generatedImage',
              _ => 'mobileAsset',
            },
          ),
        );
        return;
      }
      await reply(const MobileReply(404));
    } catch (_) {
      try {
        await reply(const MobileReply(400));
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
