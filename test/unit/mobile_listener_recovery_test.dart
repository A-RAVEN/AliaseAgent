import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/mobile_gateway.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:flutter_test/flutter_test.dart';

const _origin = 'https://fixture.invalid';

class _Listener implements MobileListenerTransport {
  int? activeEpoch;
  final listens = <int>[];
  final unlistens = <int>[];
  bool failNextUnlisten = false;
  bool releaseBeforeTimeout = false;
  Completer<void>? delayedAcknowledgement;

  @override
  Future<int> listen(int epoch) async {
    listens.add(epoch);
    if (activeEpoch != null) throw StateError('listener busy');
    activeEpoch = epoch;
    return 32123;
  }

  @override
  Future<void> unlisten(int epoch) async {
    unlistens.add(epoch);
    final delayed = delayedAcknowledgement;
    delayedAcknowledgement = null;
    await delayed?.future;
    if (failNextUnlisten) {
      failNextUnlisten = false;
      if (releaseBeforeTimeout && activeEpoch == epoch) activeEpoch = null;
      await Future<void>.delayed(const Duration(milliseconds: 10));
      throw TimeoutException('simulated missing listener acknowledgement');
    }
    if (activeEpoch == epoch) activeEpoch = null;
  }
}

class _Tunnel extends MobileTunnel {
  late void Function(String) failed;
  late void Function(Uri) address;
  bool stopped = false;

  @override
  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) onAddress,
    void Function(String) onFailure,
  ) async {
    failed = onFailure;
    address = onAddress;
    onAddress(Uri.parse(_origin));
  }

  @override
  Future<void> stop() async {
    stopped = true;
  }
}

Future<void> _waitFor(bool Function() condition) async {
  final end = DateTime.now().add(const Duration(seconds: 10));
  while (!condition() && DateTime.now().isBefore(end)) {
    await Future<void>.delayed(const Duration(milliseconds: 15));
  }
  expect(condition(), isTrue, reason: 'mobile listener did not settle');
}

void main() {
  late Directory root;
  late _Listener listener;
  late List<_Tunnel> tunnels;
  late MobileGateway gateway;

  MobileGateway createGateway(_Listener transport) => MobileGateway(
    root,
    serveAsset: (_) async {},
    serveSocket: (_, _, _) async {},
    allowCpolar: true,
    tunnelFactory: () {
      final tunnel = _Tunnel();
      tunnels.add(tunnel);
      return tunnel;
    },
    verify: (_, _) async => true,
  )..attachTransport(transport);

  setUp(() {
    root = Directory.systemTemp.createTempSync('aliasagent-mobile-recovery-');
    listener = _Listener();
    tunnels = [];
    gateway = createGateway(listener);
  });

  tearDown(() async {
    listener.failNextUnlisten = false;
    await gateway.shutdown();
    root.deleteSync(recursive: true);
  });

  test(
    'lost unlisten request retries the same epoch before reconnecting',
    () async {
      await gateway.enable(MobileTunnelOptions());
      await _waitFor(() => gateway.status()['origin'] == _origin);
      final originalEpoch = listener.activeEpoch!;
      final originalTunnel = tunnels.single;
      final invite = Uri.parse(
        gateway.credentials.openPairing()['url'] as String,
      );
      final session = gateway.credentials.exchange(invite.fragment)!.session;
      final closes = <int>[];
      final socket = Object();
      final auth = (
        device: gateway.credentials.authorize(session)!,
        session: session,
        epoch: originalEpoch,
      );
      expect(
        gateway.track(socket, auth, (code, _) => closes.add(code)),
        isTrue,
      );

      listener.failNextUnlisten = true;
      originalTunnel.failed('fixture lost tunnel');
      await _waitFor(
        () => listener.unlistens.isNotEmpty && originalTunnel.stopped,
      );
      expect(gateway.status()['origin'], isNull);
      expect(gateway.validSession(session), isFalse);
      expect(closes, [4001]);
      expect(listener.activeEpoch, originalEpoch);
      originalTunnel.address(Uri.parse(_origin));
      originalTunnel.failed('late failure');

      await _waitFor(
        () => gateway.status()['origin'] == _origin && tunnels.length == 2,
      );
      expect(listener.unlistens, [originalEpoch, originalEpoch]);
      expect(listener.listens, hasLength(2));
      expect(listener.activeEpoch, listener.listens.last);
      expect(gateway.validSession(session), isFalse);
    },
  );

  test(
    'manual close and enable recover when an applied close acknowledgement is lost',
    () async {
      await gateway.enable(MobileTunnelOptions());
      await _waitFor(() => gateway.status()['origin'] == _origin);
      final old = listener.activeEpoch!;
      final originalTunnel = tunnels.single;
      listener.failNextUnlisten = true;
      listener.releaseBeforeTimeout = true;

      await gateway.disable();
      expect(gateway.status()['enabled'], isFalse);
      expect(gateway.status()['origin'], isNull);
      expect(originalTunnel.stopped, isTrue);
      expect(listener.activeEpoch, isNull);
      await gateway.enable(MobileTunnelOptions());
      await _waitFor(() => gateway.status()['origin'] == _origin);
      originalTunnel.failed('old tunnel exit');
      expect(listener.unlistens, [old, old]);
      expect(listener.listens, hasLength(2));
      expect(listener.activeEpoch, listener.listens.last);
      await gateway.disable();
      expect(listener.activeEpoch, isNull);
      expect(listener.unlistens, [old, old, listener.listens.last]);
    },
  );

  test(
    'manual close invalidates authorization before a delayed listener acknowledgement',
    () async {
      await gateway.enable(MobileTunnelOptions());
      await _waitFor(() => gateway.status()['origin'] == _origin);
      final old = listener.activeEpoch!;
      final oldTunnel = tunnels.single;
      final invite = Uri.parse(
        gateway.credentials.openPairing()['url'] as String,
      );
      final session = gateway.credentials.exchange(invite.fragment)!.session;
      final acknowledged = Completer<void>();
      listener.delayedAcknowledgement = acknowledged;
      final stopping = gateway.disable();
      try {
        await _waitFor(() => listener.unlistens.isNotEmpty);
        expect(gateway.status()['enabled'], isFalse);
        expect(gateway.status()['origin'], isNull);
        expect(gateway.port, isNull);
        expect(gateway.validSession(session), isFalse);
        expect(listener.activeEpoch, old);
      } finally {
        acknowledged.complete();
        await stopping;
      }
      expect(listener.unlistens, [old]);
      expect(listener.activeEpoch, isNull);
      expect(oldTunnel.stopped, isTrue);
      oldTunnel.address(Uri.parse(_origin));
      oldTunnel.failed('late close');
      expect(gateway.status()['origin'], isNull);
    },
  );

  test('an enable awaiting cleanup reports the reconnecting state', () async {
    await gateway.enable(MobileTunnelOptions());
    await _waitFor(() => gateway.status()['state'] == '公网入口已就绪');
    final old = listener.activeEpoch!;
    listener.failNextUnlisten = true;

    await gateway.enable(MobileTunnelOptions());
    expect(gateway.status()['enabled'], isTrue);
    expect(gateway.status()['origin'], isNull);
    expect(gateway.status()['state'], '正在启动移动访问');
    expect(listener.activeEpoch, old);
    expect(listener.listens, [old]);

    await _waitFor(() => gateway.status()['state'] == '公网入口已就绪');
    expect(listener.unlistens, [old, old]);
    expect(listener.activeEpoch, listener.listens.last);
    expect(listener.activeEpoch, isNot(old));
  });

  test(
    'desktop HTTP enable cannot reopen the listener behind shutdown',
    () async {
      await gateway.enable(MobileTunnelOptions());
      await _waitFor(() => gateway.status()['origin'] == _origin);
      final old = listener.activeEpoch!;
      final settings = File('${root.path}/settings.json');
      final saved = settings.readAsStringSync();
      final acknowledged = Completer<void>();
      listener.delayedAcknowledgement = acknowledged;
      final stopping = gateway.shutdown();

      final http = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final client = HttpClient();
      final received = Completer<void>();
      http.listen((request) {
        received.complete();
        unawaited(gateway.control(request));
      });
      try {
        await _waitFor(() => listener.unlistens.isNotEmpty);
        final origin = 'http://127.0.0.1:${http.port}';
        final request = await client.postUrl(
          Uri.parse('$origin/mobile-control/enable'),
        );
        request.headers.set('origin', origin);
        request.write(jsonEncode({'executable': 'unused-test-path'}));
        final responseFuture = request.close();
        await received.future;
        acknowledged.complete();
        await stopping;
        final response = await responseFuture;
        await response.drain<void>();
        expect(
          response.statusCode,
          400,
          reason:
              'desktop enable must be rejected '
              '(listener epochs: ${listener.listens}, active: ${listener.activeEpoch}, '
              'settings changed: ${settings.readAsStringSync() != saved})',
        );
        expect(listener.listens, [old]);
        expect(listener.activeEpoch, isNull);
        expect(tunnels, hasLength(1));
        expect(tunnels.single.stopped, isTrue);
        expect(gateway.status()['origin'], isNull);
        expect(settings.readAsStringSync(), saved);
        expect(jsonDecode(saved)['enabled'], isTrue);
      } finally {
        if (!acknowledged.isCompleted) acknowledged.complete();
        client.close(force: true);
        await http.close(force: true);
      }

      final freshListener = _Listener();
      final restored = createGateway(freshListener);
      try {
        await restored.restore();
        await _waitFor(() => restored.status()['origin'] == _origin);
        expect(freshListener.activeEpoch, isNotNull);
        expect(restored.status()['enabled'], isTrue);
        expect(restored.options.executable, isEmpty);
      } finally {
        await restored.shutdown();
      }
    },
  );
}
