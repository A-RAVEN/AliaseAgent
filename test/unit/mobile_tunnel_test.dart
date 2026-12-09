import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'package:alias_agent/core/mobile_gateway.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:flutter_test/flutter_test.dart';

class FixtureProcess extends Fake implements Process {
  final log = StreamController<List<int>>();
  final stopped = Completer<int>();
  @override
  Stream<List<int>> get stdout => log.stream;
  @override
  Stream<List<int>> get stderr => const Stream.empty();
  @override
  Future<int> get exitCode => stopped.future;
  @override
  bool kill([ProcessSignal signal = ProcessSignal.sigterm]) {
    stopped.complete(0);
    unawaited(log.close());
    return true;
  }
}

void main() {
  test('reserved name, legacy full host and clearing the reservation', () {
    MobileTunnelOptions parse(Map values) => MobileTunnelOptions.parse(values);
    final fixed = parse({'reservedSubdomain': ' My-App ', 'region': 'cn'});
    expect(parse(fixed.toJson()).subdomain, 'my-app');
    final legacy = parse({'fixedHost': 'demo.cpolar.cn', 'region': 'cn'});
    expect(parse(legacy.toJson()).fixedHost, 'demo.cpolar.cn');
    expect(
      parse({
        'reservedSubdomain': 'https://demo.cpolar.cn/',
        'region': 'cn',
      }).fixedHost,
      'demo.cpolar.cn',
    );
    final cleared = parse({...legacy.toJson(), 'reservedSubdomain': ' '});
    expect(cleared.subdomain, isEmpty);
    expect(cleared.region, isEmpty);
    expect(() => parse({'reservedSubdomain': 'my-app'}), throwsFormatException);
    expect(
      () => parse({'reservedSubdomain': 'bad_name', 'region': 'cn'}),
      throwsFormatException,
    );
  });
  test('isolated cpolar account, named HTTPS endpoint and ownership', () async {
    final home = Directory.systemTemp.createTempSync('aa-mobile-cpolar-');
    addTearDown(() => home.deleteSync(recursive: true));
    final exe = File('${home.path}/fixture.exe')..createSync();
    final accountDir = Directory('${home.path}/.cpolar')..createSync();
    final account = File('${accountDir.path}/cpolar.yml');
    const other = 'authtoken: fixture-only\ntunnels:\n  unrelated: {}\n';
    final fixed = MobileTunnelOptions.parse({
      'reservedSubdomain': 'demo',
      'region': 'cn',
      'executable': exe.path,
    });
    expect(
      () => MobileTunnelOptions.parse({'mode': 'fixed', 'region': 'cn'}),
      throwsFormatException,
    );
    final child = FixtureProcess();
    final root = Directory('${home.path}/profile');
    final tunnel = MobileTunnel(
      environment: {'USERPROFILE': home.path},
      launch: (path, args, dir) async {
        expect(path, exe.path);
        expect(args.last, 'aliasagent');
        expect(args.join(), isNot(contains('fixture-only')));
        final yaml = File('$dir/cpolar.private.yml').readAsStringSync();
        expect(yaml, contains('subdomain: demo'));
        expect(yaml, contains('bind_tls: true'));
        expect(yaml, isNot(contains('unrelated')));
        return child;
      },
    );
    Future<void> start(void Function(Uri) addr, void Function(String) failed) =>
        tunnel.start(root, 12345, fixed, addr, failed);
    await expectLater(start((_) {}, (_) {}), throwsStateError);
    account.writeAsStringSync(other);
    final urls = <Uri>[], failures = <String>[];
    await start(urls.add, failures.add);
    child.log.add(
      utf8.encode('Tunnel established at https://wrong.cpolar.top\n'),
    );
    child.log.add(utf8.encode('level=error msg="quota"\n'));
    child.log.add(
      utf8.encode('Tunnel established at https://demo.cpolar.top\n'),
    );
    await Future<void>.delayed(Duration.zero);
    expect(failures, hasLength(2));
    expect(urls.single.host, 'demo.cpolar.top');
    await tunnel.stop();
    expect(child.stopped.isCompleted, isTrue);
    expect(account.readAsStringSync(), other);
    expect(File('${root.path}/cpolar.private.yml').existsSync(), isFalse);
  });

  test('launch uses a private copy of the bytes verified by digest', () async {
    final home = Directory.systemTemp.createTempSync('aa-verified-cpolar-');
    addTearDown(() => home.deleteSync(recursive: true));
    final source = File('${home.path}/cpolar.exe')
      ..writeAsStringSync('approved client');
    final account = File('${home.path}/.cpolar/cpolar.yml')
      ..createSync(recursive: true)
      ..writeAsStringSync('authtoken: fixture-only\n');
    expect(account.existsSync(), true);
    final root = Directory('${home.path}/profile');
    final child = FixtureProcess();
    String? launched;
    final tunnel = MobileTunnel(
      environment: {'USERPROFILE': home.path},
      launch: (path, args, dir) async {
        expect(path, isNot(source.path));
        source.writeAsStringSync('changed before process launch');
        expect(File(path).readAsStringSync(), 'approved client');
        launched = path;
        return child;
      },
    );
    addTearDown(tunnel.stop);
    final digest = await tunnel.clientDigest(source.path);
    final options = MobileTunnelOptions(
      executable: source.path,
      verifiedDigest: digest,
    );
    await tunnel.start(root, 12345, options, (_) {}, (_) {});
    await tunnel.stop();
    expect(File(launched!).existsSync(), false);
    await expectLater(
      tunnel.start(root, 12345, options, (_) {}, (_) {}),
      throwsStateError,
    );
  });

  test(
    'failed attempt releases its listener, retries, persists only explicit enablement',
    () async {
      final root = Directory.systemTemp.createTempSync('aa-mobile-lifecycle-');
      addTearDown(() => root.deleteSync(recursive: true));
      int runs = 0, stops = 0;
      MobileGateway gateway(Directory dir) => MobileGateway(
        dir,
        serveAsset: (_) async {},
        serveSocket: (_, _, _) async {},
        allowCpolar: true,
        verify: (_, _) async => true,
        tunnelFactory: () => _ScriptedTunnel(() => ++runs, () => stops++),
      );
      final a = gateway(root), b = gateway(Directory('${root.path}/other'));
      addTearDown(a.shutdown);
      addTearDown(b.shutdown);
      await a.restore();
      await b.restore();
      expect(a.port, isNull);
      expect(b.port, isNull);
      await a.enable(MobileTunnelOptions());
      await Future<void>.delayed(const Duration(milliseconds: 40));
      expect(a.port, isNull);
      expect(stops, 1);
      final deadline = DateTime.now().add(const Duration(seconds: 6));
      while (a.status()['origin'] == null &&
          DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 25));
      }
      expect(a.status()['origin'], 'https://demo.cpolar.top');
      await b.enable(MobileTunnelOptions());
      expect(b.port, isNot(a.port));
      await a.shutdown();
      expect(b.status()['origin'], isNotNull);
      final restarted = gateway(root);
      addTearDown(restarted.shutdown);
      await restarted.restore();
      expect(restarted.status()['origin'], 'https://demo.cpolar.top');
      await restarted.disable();
      final closed = gateway(root);
      await closed.restore();
      expect(closed.port, isNull);
    },
  );
}

class _ScriptedTunnel extends MobileTunnel {
  _ScriptedTunnel(this.next, this.stopped);
  final int Function() next;
  final void Function() stopped;
  @override
  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) address,
    void Function(String) failed,
  ) async {
    if (next() == 1) {
      failed('模拟隧道配额不足');
    } else {
      address(Uri.parse('https://demo.cpolar.top'));
    }
  }

  @override
  Future<void> stop() async {
    stopped();
  }
}
