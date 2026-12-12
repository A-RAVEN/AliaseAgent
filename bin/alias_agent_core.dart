// Headless runtime entry. Source defaults to dev, packaged launches default to
// daily, and tests use a private test root. The core serves loopback HTTP/WS.
import 'dart:async';
import 'dart:io';

import 'package:path/path.dart' as p;

import 'package:alias_agent/core/core_cli.dart';
import 'package:alias_agent/core/core_pipe.dart';
import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/core/mobile_tunnel.dart';
import 'package:alias_agent/services/runtime_paths.dart';

Future<void> main(List<String> args) => runCoreEntrypoint(args);

Future<void> runCoreEntrypoint(
  List<String> args, {
  MobileTunnel Function()? mobileTunnel,
  Future<bool> Function(Uri, String)? verifyMobileEndpoint,
  DateTime Function()? mobileClock,
}) async {
  final pipeWorker = Platform.environment['ALIASAGENT_PIPE_WORKER'] == '1';
  if (!pipeWorker) {
    await _run(
      args,
      mobileTunnel: mobileTunnel,
      verifyMobileEndpoint: verifyMobileEndpoint,
      mobileClock: mobileClock,
    );
    return;
  }
  await runZoned(
    () => _run(
      args,
      pipeWorker: true,
      mobileTunnel: mobileTunnel,
      verifyMobileEndpoint: verifyMobileEndpoint,
      mobileClock: mobileClock,
    ),
    zoneSpecification: ZoneSpecification(
      print: (_, _, _, line) => stderr.writeln(line),
    ),
  );
}

Future<void> _run(
  List<String> args, {
  bool pipeWorker = false,
  MobileTunnel Function()? mobileTunnel,
  Future<bool> Function(Uri, String)? verifyMobileEndpoint,
  DateTime Function()? mobileClock,
}) async {
  final CoreCliOptions options;
  try {
    options = parseCoreArgs(args);
  } on CoreCliException catch (e) {
    stderr.writeln(e.message);
    stderr.write(kCoreCliUsage);
    exitCode = 2;
    return;
  }
  if (options.help) {
    (pipeWorker ? stderr : stdout).write(kCoreCliUsage);
    return;
  }

  final environment = Platform.environment;
  final inheritedProfile = environment['ALIASAGENT_PROFILE'];
  final selectedProfile = options.profile ?? inheritedProfile;
  final packagedPipe = pipeWorker &&
      (environment['ALIASAGENT_PROGRAM_ROOT'] ?? '').isNotEmpty;
  final pipePort = pipeWorker
      ? int.tryParse(environment['ALIASAGENT_PIPE_PORT'] ?? '')
      : null;
  if (pipeWorker && !packagedPipe && selectedProfile != 'test') {
    stderr.writeln('Unpackaged core pipe requires a test profile');
    exitCode = 2;
    return;
  }
  if (pipeWorker &&
      (pipePort == null ||
          pipePort < 1 ||
          pipePort > 65535 ||
          (inheritedProfile != null && selectedProfile != inheritedProfile) ||
          (packagedPipe &&
              (options.profile == null ||
                  inheritedProfile == null ||
                  options.port != pipePort ||
                  options.dataRoot != null ||
                  (environment['ALIASAGENT_LAUNCH_ID'] ?? '').isEmpty ||
                  !p.isAbsolute(environment['ALIASAGENT_DATA_ROOT'] ?? ''))))) {
    stderr.writeln(
      'Core pipe profile, listener port or inherited desktop context is invalid',
    );
    exitCode = 2;
    return;
  }

  if ((mobileTunnel != null ||
          verifyMobileEndpoint != null ||
          mobileClock != null) &&
      selectedProfile != 'test') {
    stderr.writeln('Mobile fixture injection requires a test profile');
    exitCode = 2;
    return;
  }

  RuntimePaths? runtime;
  try {
    runtime = RuntimePaths.resolve(
      profile: options.profile,
      testParent: options.dataRoot,
      defaultProfile:
          Platform.environment.containsKey('ALIASAGENT_PROGRAM_ROOT')
          ? RuntimeProfile.daily
          : RuntimeProfile.dev,
    );
    final configPath = runtime.validateOverride(options.configPath);
    final lockPath = runtime.validateOverride(options.lockPath);
    final webRoot = runtime.validateOverride(options.webRoot, web: true);
    if (packagedPipe &&
        (lockPath == null ||
            !p.equals(lockPath, p.join(runtime.dataRoot, 'core.lock')) ||
            webRoot == null)) {
      throw const FormatException(
        'Packaged core pipe requires the data-root lock and packaged Web root',
      );
    }
    runtime.activate();
    await _serve(
      options,
      configPath,
      lockPath,
      webRoot,
      runtime,
      pipePort,
      packagedPipe,
      mobileTunnel,
      verifyMobileEndpoint,
      mobileClock,
    );
  } on FormatException catch (e) {
    stderr.writeln(e.message);
    exitCode = 2;
  } finally {
    runtime?.dispose();
  }
}

Future<void> _serve(
  CoreCliOptions options,
  String? configPath,
  String? lockPath,
  String? webRoot,
  RuntimePaths runtime,
  int? pipePort,
  bool packagedPipe,
  MobileTunnel Function()? mobileTunnel,
  Future<bool> Function(Uri, String)? verifyMobileEndpoint,
  DateTime Function()? mobileClock,
) async {
  final CorePortResolution resolution;
  try {
    resolution = resolveCorePortWithSource(
      cliPort: options.port,
      configPath: configPath,
    );
  } on CoreCliException catch (e) {
    stderr.writeln(e.message);
    exitCode = 2;
    return;
  }

  final HeadlessCore core;
  try {
    core = await HeadlessCoreRunner.start(
      configPath: configPath,
      lockPath: lockPath,
      enforceDataLock: true,
      webRoot: webRoot,
      port: pipePort ?? resolution.port,
      pipeWorker: pipePort != null,
      manageVmService: packagedPipe,
      mobileTunnel: mobileTunnel,
      verifyMobileEndpoint: verifyMobileEndpoint,
      mobileClock: mobileClock,
      // 健康输出（change `core-health-watchdog` 2.1 / 3.1）：心跳与 VM service URI 都
      // 落在 `~/.aliasagent/` 下（与配置/锁同目录）。**只有这条生产入口会传根目录**：
      // 测试若也默认开始写，就会写进用户真实目录（铁律：测试必须隔离）。
      healthRoot: runtime.dataRoot,
    );
  } on HeadlessCoreStartupException catch (e) {
    stderr.writeln(e.message);
    exitCode = 1;
    return;
  } catch (e, st) {
    stderr.writeln('无头核心启动失败：$e\n$st');
    exitCode = 1;
    return;
  }

  if (pipePort != null) {
    try {
      final report = await serveCorePipe(core, stdin, stdout);
      exitCode = report.exitCode;
    } catch (error) {
      stderr.writeln(error);
      exitCode = 1;
    }
    return;
  }

  stdout.writeln('AliasAgent 无头核心已启动');
  // 端口来源要写明（配置 / 参数 / 默认）：固定端口只有地址稳定才有价值，
  // 用户得知道这个地址是怎么定下来的。
  stdout.writeln('  端口来源: ${resolution.describeSource()}');
  final notice = core.startupNotice;
  if (notice != null) {
    // change `web-management-ui` D2：空配置启动时把原因写清楚（web 端会显示首启向导）。
    stdout.writeln('  $notice');
  }
  stdout.writeln('  URL:       ${core.url}');
  stdout.writeln('  WebSocket: ${core.websocketUrl}');
  stdout.writeln('  RPC:       ${core.rpcMethods.join(', ')}');
  stdout.writeln('  （同一时刻只跑一个核心；按 Ctrl+C 退出，或经 WS 调 core.shutdown）');
  await stdout.flush();

  // 入口与集成测试**共用**同一个停机等待点（先回包、再停机；SIGINT 也走这里）。
  final report = await core.serveUntilShutdown();
  stdout.writeln('已退出。');
  if (report.hasWarnings) {
    stderr.writeln('停机有告警（退出码 ${report.exitCode}）：');
    for (final warning in report.warnings) {
      stderr.writeln('  - $warning');
    }
    exitCode = report.exitCode;
  }
}
