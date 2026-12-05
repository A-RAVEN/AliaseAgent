import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import 'package:alias_agent/services/external/codex_locator.dart';

/// Codex CLI 自动发现链（change `add-external-harness-agent` 任务 1.6 / design D12）。
///
/// 假目录布局 + 假 `--version` 执行器，**不依赖真实安装**：
///   - 显式 `command` 优先，且不 `--version` 失败后偷偷回落发现链；
///   - PATH → MSIX 商店包（每次现解析）→ npm 全局 → 版本管理器 shim 的顺序；
///   - 每个候选必须 `--version` 成功才采纳；全部落空可归因（点名 provider 与试过的位置）；
///   - 两个 Codex provider 各自解析自己的 command。
void main() {
  late Directory root;
  late Directory pathBin;
  late Directory appData;
  late Directory localAppData;
  late Directory userProfile;
  late Directory windowsApps;
  late Map<String, ProcessResult> versions;
  late List<String> probed;

  setUp(() {
    root = Directory.systemTemp.createTempSync('codex_locator_');
    pathBin = Directory(p.join(root.path, 'path-bin'))..createSync(recursive: true);
    appData = Directory(p.join(root.path, 'appdata'))..createSync(recursive: true);
    localAppData = Directory(p.join(root.path, 'localappdata'))
      ..createSync(recursive: true);
    userProfile = Directory(p.join(root.path, 'userprofile'))
      ..createSync(recursive: true);
    windowsApps = Directory(p.join(root.path, 'WindowsApps'))
      ..createSync(recursive: true);
    versions = <String, ProcessResult>{};
    probed = <String>[];
  });

  tearDown(() {
    try {
      root.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  String makeExe(String path, {String version = 'codex-cli 0.171.0-alpha.13.2'}) {
    final file = File(path);
    file.parent.createSync(recursive: true);
    file.writeAsStringSync('fake');
    versions[p.normalize(file.path)] = ProcessResult(0, 0, version, '');
    return file.path;
  }

  CodexDiscoveryEnvironment env({
    List<String>? pathDirs,
    Future<String?> Function()? queryMsix,
  }) =>
      CodexDiscoveryEnvironment(
        isWindows: true,
        pathDirs: pathDirs ?? [pathBin.path],
        appDataDir: appData.path,
        localAppDataDir: localAppData.path,
        userProfileDir: userProfile.path,
        windowsAppsDirs: [windowsApps.path],
        queryMsixInstallLocation: queryMsix ?? () async => null,
        runVersion: (executable, args) async {
          final key = p.normalize(executable);
          probed.add(key);
          return versions[key] ??
              ProcessResult(1, 1, '', '--version 失败：未登记的候选');
        },
      );

  test('显式 command 优先：不再探测 PATH / MSIX / npm / 版本管理器', () async {
    final explicit = makeExe(p.join(root.path, 'custom', 'codex.exe'));
    final pathHit = makeExe(p.join(pathBin.path, 'codex.exe'));
    final located = await CodexLocator(
      providerName: 'codex-local',
      command: explicit,
      environment: env(),
    ).locate();
    obs('显式优先 ⇒ ${located.path}（source=${located.source}）probed=$probed');
    expect(p.equals(located.path, explicit), isTrue);
    expect(located.source, 'explicit');
    expect(probed, [p.normalize(explicit)],
        reason: '显式配置生效时不该再去探测别的位置');
    expect(p.equals(located.path, pathHit), isFalse);
  });

  test('显式 command 的 --version 失败：可归因失败，不偷偷回落发现链', () async {
    final explicit = makeExe(p.join(root.path, 'custom', 'codex.exe'));
    versions[p.normalize(explicit)] = ProcessResult(1, 3, '', '未登录');
    final pathHit = makeExe(p.join(pathBin.path, 'codex.exe'));
    Object? error;
    try {
      await CodexLocator(
        providerName: 'codex-broken',
        command: explicit,
        environment: env(),
      ).locate();
    } catch (e) {
      error = e;
    }
    obs('显式失败 ⇒ $error；probed=$probed');
    expect(error, isA<CodexLocatorException>());
    final text = '$error';
    expect(text, contains('codex-broken'));
    expect(text, contains('custom'));
    expect(text, contains('未登录'));
    expect(probed, [p.normalize(explicit)],
        reason: '显式命令失败不许回落到 PATH（那会让用户以为配置没生效）');
    expect(probed.contains(p.normalize(pathHit)), isFalse);
  });

  test('PATH 命中：按目录顺序找到第一个 --version 成功的 codex', () async {
    final firstDir = Directory(p.join(root.path, 'empty-bin'))..createSync();
    final hit = makeExe(p.join(pathBin.path, 'codex.exe'));
    final located = await CodexLocator(
      providerName: 'codex-path',
      environment: env(pathDirs: [firstDir.path, pathBin.path]),
    ).locate();
    obs('PATH 命中 ⇒ ${located.path}（source=${located.source}）');
    expect(p.equals(located.path, hit), isTrue);
    expect(located.source, 'path');
    expect(located.version, contains('codex-cli'));
  });

  test('command == "codex"（默认值）按缺省走发现链，不当作显式路径', () async {
    final hit = makeExe(p.join(pathBin.path, 'codex.cmd'));
    final located = await CodexLocator(
      providerName: 'codex-default',
      command: 'codex',
      environment: env(),
    ).locate();
    obs('command=codex ⇒ ${located.path}（source=${located.source}）');
    expect(p.equals(located.path, hit), isTrue);
    expect(located.source, 'path');
  });

  test('MSIX 命中：Get-AppxPackage 的 InstallLocation 优先，路径每次现解析', () async {
    final install1 = p.join(windowsApps.path,
        'OpenAI.Codex_1.0.0.0_x64__2p2nqsd0c76g0');
    makeExe(p.join(install1, 'app', 'resources', 'codex.exe'));
    var currentInstall = install1;
    final located1 = await CodexLocator(
      providerName: 'codex-msix',
      environment: env(queryMsix: () async => currentInstall),
    ).locate();
    obs('MSIX 第一次 ⇒ ${located1.path}（source=${located1.source}）');
    expect(p.equals(located1.path,
            p.join(install1, 'app', 'resources', 'codex.exe')),
        isTrue);
    expect(located1.source, 'msix');

    // 商店更新：InstallLocation 的版本目录变了 —— 新的 locator 必须解析出新路径。
    final install2 = p.join(windowsApps.path,
        'OpenAI.Codex_2.0.0.0_x64__2p2nqsd0c76g0');
    makeExe(p.join(install2, 'app', 'resources', 'codex.exe'));
    currentInstall = install2;
    final located2 = await CodexLocator(
      providerName: 'codex-msix',
      environment: env(queryMsix: () async => currentInstall),
    ).locate();
    obs('MSIX 第二次 ⇒ ${located2.path}（旧=${located1.path}）');
    expect(p.equals(located2.path,
            p.join(install2, 'app', 'resources', 'codex.exe')),
        isTrue);
    expect(p.equals(located1.path, located2.path), isFalse,
        reason: '版本目录变化后必须重新解析，不能缓存/写死旧路径');
  });

  test('MSIX 无 Get-AppxPackage 结果时，回退 glob WindowsApps\\OpenAI.Codex_*', () async {
    final install = p.join(windowsApps.path,
        'OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0');
    makeExe(p.join(install, 'app', 'resources', 'codex.exe'));
    final located = await CodexLocator(
      providerName: 'codex-glob',
      environment: env(queryMsix: () async => null),
    ).locate();
    obs('MSIX glob ⇒ ${located.path}（source=${located.source}）');
    expect(located.source, 'msix');
    expect(p.equals(located.path, p.join(install, 'app', 'resources', 'codex.exe')),
        isTrue);
  });

  test('npm 全局命中：%APPDATA%\\npm\\codex.cmd', () async {
    final npm = makeExe(p.join(appData.path, 'npm', 'codex.cmd'));
    final located = await CodexLocator(
      providerName: 'codex-npm',
      environment: env(),
    ).locate();
    obs('npm 命中 ⇒ ${located.path}（source=${located.source}）');
    expect(p.equals(located.path, npm), isTrue);
    expect(located.source, 'npm');
  });

  test('版本管理器 shim 命中：Volta / scoop', () async {
    final volta = makeExe(p.join(localAppData.path, 'Volta', 'bin', 'codex.exe'));
    final located = await CodexLocator(
      providerName: 'codex-volta',
      environment: env(),
    ).locate();
    obs('Volta 命中 ⇒ ${located.path}（source=${located.source}）');
    expect(p.equals(located.path, volta), isTrue);
    expect(located.source, 'version-manager');
  });

  test('全部落空：可归因错误列出 provider、试过的位置与各候选 --version 结果', () async {
    // 一个"存在但 --version 失败"的候选，用来证明错误里带该候选的输出。
    final broken = makeExe(p.join(pathBin.path, 'codex.exe'));
    versions[p.normalize(broken)] = ProcessResult(1, 7, '', 'access denied');
    Object? error;
    try {
      await CodexLocator(
        providerName: 'codex-nowhere',
        environment: env(),
      ).locate();
    } catch (e) {
      error = e;
    }
    final text = '$error';
    obs('全部落空 ⇒ $text');
    expect(error, isA<CodexLocatorException>());
    expect(text, contains('codex-nowhere'));
    expect(text, contains('PATH'));
    expect(text, contains('MSIX'));
    expect(text, contains('npm'));
    expect(text, contains('版本管理器'));
    expect(text, contains('access denied'), reason: '要带每个候选的 --version 结果');
    expect(text, contains(p.normalize(broken)));
  });

  test('两个 Codex provider 各自解析自己的 command（互不覆盖）', () async {
    final a = makeExe(p.join(root.path, 'a', 'codex.exe'));
    final b = makeExe(p.join(root.path, 'b', 'codex.exe'));
    final locatedA = await CodexLocator(
      providerName: 'codex-a',
      command: a,
      environment: env(),
    ).locate();
    final locatedB = await CodexLocator(
      providerName: 'codex-b',
      command: b,
      environment: env(),
    ).locate();
    obs('两个 provider ⇒ a=${locatedA.path} b=${locatedB.path}');
    expect(p.equals(locatedA.path, a), isTrue);
    expect(p.equals(locatedB.path, b), isTrue);
    expect(p.equals(locatedA.path, locatedB.path), isFalse);
  });
}
