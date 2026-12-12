import 'dart:async';

import 'headless_core.dart';
import 'mobile_credentials.dart';
import 'mobile_gateway.dart';

typedef _ListenerResult = ({int? port, String? error});
const _operationTimeout = Duration(seconds: 5);

/// Mobile transport control and WS admission on the inherited core pipe.
class CorePipeMobile implements MobileListenerTransport {
  CorePipeMobile(this.core, this.send);

  final HeadlessCore core;
  final void Function(Map<String, Object>) send;
  final _operations = <int, ({int epoch, Completer<_ListenerResult> result})>{};
  final _permits =
      <int, ({String token, MobileAuthorization auth, DateTime until})>{};
  int _nextOperation = 0;
  bool _closed = false;

  MobileGateway get gateway => core.pipeMobileGateway;

  void start() {
    gateway.attachTransport(this);
    unawaited(gateway.restore());
  }

  @override
  Future<int> listen(int epoch) async {
    final result = await _operate('mobile.listen', epoch);
    if (result.port case final port? when result.error == null) return port;
    throw StateError('无法启动移动监听（${result.error ?? 'missingPort'}）');
  }

  @override
  Future<void> unlisten(int epoch) async {
    _permits.removeWhere((_, permit) => permit.auth.epoch == epoch);
    if (_closed) return;
    final result = await _operate('mobile.unlisten', epoch);
    if (result.error != null) throw StateError('无法关闭移动监听');
  }

  Future<_ListenerResult> _operate(String kind, int epoch) async {
    if (_closed) return (port: null, error: 'closed');
    final opId = ++_nextOperation;
    final done = Completer<_ListenerResult>();
    _operations[opId] = (epoch: epoch, result: done);
    send({'kind': kind, 'epoch': epoch, 'opId': opId});
    try {
      return await done.future.timeout(_operationTimeout);
    } finally {
      _operations.remove(opId);
    }
  }

  void receive(Map frame) {
    final epoch = frame['epoch'];
    if (epoch is! int || epoch <= 0) {
      throw const FormatException('Invalid mobile listener epoch');
    }
    switch (frame['kind']) {
      case 'mobile.listenerResult':
        final opId = frame['opId'];
        final port = frame['port'];
        final error = frame['error'];
        if (opId is! int ||
            opId <= 0 ||
            port != null && (port is! int || port < 1 || port > 65535) ||
            error != null && error is! String) {
          throw const FormatException('Invalid mobile listener result');
        }
        final pending = _operations[opId];
        if (pending?.epoch == epoch) {
          _operations.remove(opId);
          pending!.result.complete((
            port: port as int?,
            error: error as String?,
          ));
        }
      case 'mobile.listenerLost':
        if (!_closed) gateway.listenerLost(epoch);
      case 'mobile.releasePermit':
        final id = frame['connId'];
        if (id is! int || id <= 0) {
          throw const FormatException('Invalid mobile connection ID');
        }
        if (_permits[id]?.auth.epoch == epoch) _permits.remove(id);
      default:
        throw const FormatException('Unknown mobile pipe frame kind');
    }
  }

  String? issue(int id, MobileAuthorization auth) {
    final now = DateTime.now();
    _permits.removeWhere(
      (_, permit) =>
          !permit.until.isAfter(now) ||
          !gateway.validAuthorization(permit.auth),
    );
    if (_closed ||
        _permits.length >= 128 ||
        _permits.containsKey(id) ||
        !gateway.validAuthorization(auth)) {
      return null;
    }
    final token = mobileSecret();
    _permits[id] = (
      token: token,
      auth: auth,
      until: now.add(_operationTimeout),
    );
    return token;
  }

  MobileAuthorization? consume(int id, String token) {
    final permit = _permits.remove(id);
    if (permit == null ||
        permit.token != token ||
        !permit.until.isAfter(DateTime.now()) ||
        !gateway.validAuthorization(permit.auth)) {
      return null;
    }
    return permit.auth;
  }

  void close() {
    _closed = true;
    for (final pending in _operations.values) {
      // The host is gone, so its listener is already closed.
      pending.result.complete((port: null, error: null));
    }
    _operations.clear();
    _permits.clear();
  }
}
