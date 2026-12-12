import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/core/mobile_gateway.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:path/path.dart' as p;

import '../../bin/alias_agent_core.dart';

Future<void> main(List<String> args) async {
  final root = Platform.environment['ALIASAGENT_DATA_ROOT'];
  if (Platform.environment['ALIASAGENT_PROFILE'] != 'test' || root == null) {
    stderr.writeln('The mobile fixture requires an isolated test profile.');
    exitCode = 2;
    return;
  }
  try {
    final config =
        jsonDecode(File(p.join(root, 'mobile-fixture.json')).readAsStringSync())
            as Map<String, dynamic>;
    final origin = Uri.parse(config['origin'] as String);
    final tlsPort = config['tlsPort'] as int;
    if (origin.scheme != 'https' ||
        origin.origin != origin.toString() ||
        (origin.host != '127.0.0.1' &&
            origin.host != 'aliasagent-fixture.cpolar.cn' &&
            origin.host != 'aliasagent-fixture-second.cpolar.cn') ||
        tlsPort < 1 ||
        tlsPort > 65535 ||
        (origin.host == '127.0.0.1' && origin.port != tlsPort)) {
      throw const FormatException('Invalid loopback fixture endpoint');
    }
    final portFile = File(p.join(root, 'mobile-fixture-port'));
    final ca = SecurityContext(withTrustedRoots: false)
      ..setTrustedCertificates(p.join(root, 'mobile-fixture-ca.pem'));
    final timeOffset = File(p.join(root, 'mobile-fixture-clock-offset-ms'));
    DateTime clock() {
      final offset = timeOffset.existsSync()
          ? int.parse(timeOffset.readAsStringSync().trim())
          : 0;
      if (offset < 0 || offset > const Duration(hours: 2).inMilliseconds) {
        throw const FormatException('Invalid fixture clock offset');
      }
      return DateTime.now().add(Duration(milliseconds: offset));
    }

    await runCoreEntrypoint(
      args,
      mobileTunnel: () => _FixtureTunnel(origin, portFile),
      mobileClock: clock,
      verifyMobileEndpoint: (uri, nonce) => MobileGateway.verifyHealth(
        uri,
        nonce,
        clientFactory: () => HttpClient(context: ca)
          ..findProxy = ((_) => 'DIRECT')
          ..connectionFactory = (url, proxyHost, proxyPort) async {
            if (url.origin != origin.origin ||
                proxyHost != null ||
                proxyPort != null) {
              throw const SocketException('Unexpected fixture TLS destination');
            }
            final connection = await Socket.startConnect(
              InternetAddress.loopbackIPv4,
              tlsPort,
            );
            final secure = connection.socket.then(
              (socket) =>
                  SecureSocket.secure(socket, host: url.host, context: ca),
            );
            return ConnectionTask.fromSocket(secure, connection.cancel);
          },
      ),
    );
  } catch (error) {
    stderr.writeln('Mobile fixture failed (${error.runtimeType}).');
    exitCode = 1;
  }
}

class _FixtureTunnel extends MobileTunnel {
  _FixtureTunnel(this.origin, this.portFile);

  final Uri origin;
  final File portFile;

  @override
  Future<void> start(
    Directory root,
    int port,
    MobileTunnelOptions options,
    void Function(Uri) onAddress,
    void Function(String) onFailure,
  ) async {
    await portFile.writeAsString('$port\n', flush: true);
    onAddress(origin);
  }

  @override
  Future<void> stop() async {
    if (await portFile.exists()) await portFile.delete();
  }
}
