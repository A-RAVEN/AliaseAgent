// 外部 harness 的 App Server 进程管理（change `add-external-harness-agent`
// 任务 3.2 / design D2、D12）。
//
// 职责：
//   - 用 codex_locator 的结果启动 `codex app-server`（显式 command 优先；MSIX 包内是原生
//     `codex.exe`，每次启动现解析；npm 的 `.cmd` / `.bat` 经 `cmd.exe /c`，参数仍按列表传）；
//   - 懒启动：第一次要发轮时才起进程；同一成员**最多一个**进程，并发的 ensure 共享同一次
//     启动；
//   - 记录 pid / 退出码 / stderr 尾部（脱敏后）；
//   - 关闭顺序：关 stdin → 等 `shutdown_timeout_ms` → 强杀进程树（Windows
//     `taskkill /PID <pid> /T /F`，其它平台 `Process.kill`），并清理"父进程自行退出"时
//     遗留的孙进程 —— 不留孤儿。
import 'dart:async';
import 'dart:io';

import '../../core/host_execution.dart';

import '../runtime_paths.dart';

import '../../models/provider_config.dart';
import '../logging.dart';
import '../windows_process_tree.dart';
import 'app_server_client.dart';
import 'rust_codex_process.dart';
import 'codex_locator.dart';

/// 启动一个 App Server 子进程（可注入：测试用假 App Server 脚本，生产走 [Process.start]）。
typedef AppServerLauncher = Future<Process> Function(
  String executable,
  List<String> arguments, {
  String? workingDirectory,
  Map<String, String>? environment,
});

/// 启动 / 握手失败：点名 provider、命令、阶段与原因（退出码 / stderr 尾部 / 超时）。
class ExternalStartupException implements Exception {
  const ExternalStartupException({
    required this.providerName,
    required this.command,
    required this.phase,
    required this.cause,
    this.pid,
    this.exitCode,
    this.stderrTail,
  });

  final String providerName;
  final String? command;
  final String phase;
  final Object cause;
  final int? pid;
  final int? exitCode;
  final String? stderrTail;

  @override
  String toString() {
    final details = <String>[
      'Codex provider "$providerName" 的 App Server 启动失败（$phase）',
      if (command != null && command!.isNotEmpty) '命令：$command',
      if (pid != null) 'pid=$pid',
      if (exitCode != null) 'exitCode=$exitCode',
      if (stderrTail != null && stderrTail!.isNotEmpty) 'stderr 尾部：$stderrTail',
      '原因：$cause',
    ];
    return details.join('；');
  }
}

/// 进程宿主的最小面（runner 依赖它；测试可注入进程内假实现）。
abstract interface class ExternalProcessHost {
  int? get pid;
  bool get isRunning;
  Future<AppServerConnection> ensureStarted({
    required String workspace,
    List<String> extraArguments = const <String>[],
    Map<String, String>? environment,
  });
  Future<void> forceKill({String reason});
  Future<void> dispose();
}

/// 后代 PID 快照的注入点（测试可模拟 PowerShell 超时）。
///
/// 返回 `null` = 快照不可用/不可靠；返回 `[]` = 确认没有后代。
typedef DescendantPidSnapshot = Future<List<int>?> Function(int rootPid);

/// 一个外部成员 / 单聊会话的 App Server 进程（懒启动、单进程、可回收）。
class AppServerProcessManager implements ExternalProcessHost {
  AppServerProcessManager({
    required this.label,
    required this.providerName,
    required this.provider,
    CodexLocator Function()? locatorFactory,
    AppServerLauncher? launcher,
    this.descendantSnapshot,
  })  : _locatorFactory = locatorFactory ??
            (() => CodexLocator(
                  providerName: providerName,
                  command: provider.command,
                )),
        _launcher = launcher ?? _defaultLauncher,
        _supportsRust = launcher == null;

  /// 实例标识（成员句柄或单聊会话 id）：只进日志/错误文本，**不是**令牌。
  final String label;

  final String providerName;
  final ProviderConfig provider;

  final CodexLocator Function() _locatorFactory;
  final AppServerLauncher _launcher;
  final bool _supportsRust;

  /// 测试注入：模拟后代快照不可用。生产为 null，走真实快照。
  final DescendantPidSnapshot? descendantSnapshot;

  Process? _process;
  RustCodexProcess? _rustProcess;
  HostExecution? _selectedRustExecution;
  bool _preferRust = false;
  int _startGeneration = 0;
  AppServerClient? _client;
  Future<AppServerClient>? _starting;
  CodexExecutable? _executable;
  bool _disposed = false;

  /// 当前进程的 pid（未启动 / 已释放时为 null）。
  @override
  int? get pid => _rustProcess?.pid ?? _process?.pid;

  /// Only the ordinary persisted single-chat runner selects this transport.
  void preferRustForSingleChat() {
    if (_supportsRust) _preferRust = true;
  }

  /// 最近一次观测到的退出码（还在跑时为 null）。
  int? get exitCode => _client?.observedExitCode;

  /// 最后一行 stderr（诊断用）。
  String? get stderrTail => _client?.stderrTail;

  /// 当前是否有一个活着的进程。
  @override
  bool get isRunning => _client != null && !_client!.isClosed;

  /// 当前已握手的客户端（未启动 / 已退出时为 null）。
  AppServerClient? get client => _client;

  /// locator 采纳的可执行文件（启动后才有值；诊断用）。
  CodexExecutable? get executable => _executable;

  /// 懒启动并完成握手。已有活着的进程直接复用（同一成员最多一个进程）。
  ///
  /// [extraArguments] 追加在 `app-server` 之后（change 6.4 的 `--config` 注入面）；
  /// [environment] 只用于该子进程（测试注入 `FAKE_CODEX_*`，6.4 注入 `CODEX_HOME`）。
  @override
  Future<AppServerConnection> ensureStarted({
    required String workspace,
    List<String> extraArguments = const <String>[],
    Map<String, String>? environment,
    Duration? startupBudget,
  }) {
    if (_disposed) {
      throw StateError('App Server 进程管理器（$label）已释放：拒绝重新启动');
    }
    final existing = _client;
    if (existing != null && !existing.isClosed) return Future.value(existing);
    final starting = _starting;
    if (starting != null) return starting;
    final future = _start(
      workspace: workspace,
      extraArguments: extraArguments,
      environment: environment,
      startupBudget: startupBudget,
    );
    _starting = future;
    return future.whenComplete(() {
      if (identical(_starting, future)) _starting = null;
    });
  }

  /// 兜底强杀当前进程树（取消超时时用）：清掉跟踪状态，但**不**把管理器标记为已释放
  /// —— 下一次用户轮可以重新懒启动一个全新进程。
  @override
  Future<void> forceKill({String reason = '取消超时'}) async {
    _startGeneration++;
    final client = _client;
    final process = _process;
    final rustProcess = _rustProcess;
    _client = null;
    _process = null;
    _rustProcess = null;
    if (rustProcess != null) {
      try {
        rustProcess.cancel();
        await rustProcess.exitCode.timeout(const Duration(seconds: 10));
      } finally {
        client?.dispose();
      }
      return;
    }
    if (process == null) return;
    debugPrint('[AliasAgent] app-server($label) 兜底终止进程树（$reason）');
    // 进程已经自己退出（例如启动阶段取消时握手先报错）：不再补一次 taskkill。
    // 补刀既拖慢"同一轮取消"的收尾，也会在 Windows 上刷出一次无意义的失败。
    if (client?.observedExitCode == null) {
      await _forceKillTree(process);
    } else {
      debugPrint('[AliasAgent] app-server($label) 进程已退出'
          '（exitCode=${client?.observedExitCode}），跳过补刀');
    }
    try {
      await process.exitCode.timeout(const Duration(seconds: 10));
    } catch (_) {
      // 收不到退出码也不阻塞取消流程。
    }
    client?.dispose();
  }

  /// 关闭进程：关 stdin → 等 `shutdown_timeout_ms` → 强杀进程树 → 清孙进程。
  ///
  /// 幂等；释放后该实例不再启动新进程（下次用户轮应由新的实例负责）。
  ///
  /// 关键顺序：后代快照必须在**父进程仍存活**时取。快照不可用时**不得**先优雅关闭父进程 —— 那会让它
  /// 刚起的子进程变成孤儿，之后再 `taskkill /T` 也枚举不到。此时直接按已持有的
  /// root pid 做树杀（Windows `taskkill /PID <root> /T /F`）。
  @override
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    _startGeneration++;
    final client = _client;
    final process = _process;
    final rustProcess = _rustProcess;
    _client = null;
    _process = null;
    _rustProcess = null;
    if (rustProcess != null) {
      try {
        await rustProcess.closeInput();
        await rustProcess.exitCode.timeout(
            Duration(milliseconds: provider.shutdownTimeoutMs + 6000));
      } catch (_) {
        rustProcess.cancel();
        await rustProcess.exitCode.timeout(const Duration(seconds: 10));
      } finally {
        client?.dispose();
      }
      return;
    }
    if (process != null) {
      // 必须在父进程退出前快照：根进程（cmd.exe → dart.exe 链）自己退出后，
      // 父子链就断了，之后 `/T` 枚举不到已经变成孤儿的孙进程。
      final descendants = await _snapshotDescendants(process.pid);
      if (descendants == null) {
        // 快照失败：父进程还活着，按根 pid 直接杀整棵树。
        debugPrint('[AliasAgent] app-server($label) 后代快照不可用：父进程仍存活，'
            '按 root pid=${process.pid} 立即终止进程树（不再先优雅关闭）');
        await _forceKillTree(process);
        try {
          await process.exitCode.timeout(const Duration(seconds: 10));
        } catch (_) {
          // 强杀之后仍收不到退出码：不阻塞关闭流程。
        }
        client?.dispose();
        return;
      }
      await client?.closeInput();
      var exited = false;
      try {
        await process.exitCode
            .timeout(Duration(milliseconds: provider.shutdownTimeoutMs));
        exited = true;
      } on TimeoutException {
        exited = false;
      }
      if (!exited) {
        await _forceKillTree(process);
        try {
          await process.exitCode.timeout(const Duration(seconds: 10));
        } catch (_) {
          // 强杀之后仍收不到退出码：不阻塞关闭流程。
        }
      }
      if (descendants.isNotEmpty) {
        // 父进程自行退出（或强杀前一刻退出）都可能留下孙进程；
        // 用退出前的快照按 pid+父子关系复核后再清，避免误杀复用的 pid。
        await _killVerifiedDescendants(process.pid, descendants);
      }
      debugPrint('[AliasAgent] app-server($label) 已关闭'
          '（pid=${process.pid}，exitCode=${client?.observedExitCode}）');
    }
    client?.dispose();
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<AppServerClient> _start({
    required String workspace,
    required List<String> extraArguments,
    required Map<String, String>? environment,
    required Duration? startupBudget,
  }) async {
    final elapsed = Stopwatch()..start();
    final generation = _startGeneration;
    final CodexExecutable executable;
    try {
      executable = await _locatorFactory().locate();
    } on CodexLocatorException catch (e) {
      throw ExternalStartupException(
        providerName: providerName,
        command: provider.command,
        phase: '发现可用 CLI',
        cause: e,
      );
    }
    _executable = executable;
    final runtime = RuntimePaths.current;
    final arguments = <String>[
      'app-server',
      if (runtime.profile == RuntimeProfile.test) ...[
        '-c',
        'cli_auth_credentials_store="file"',
      ],
      ...extraArguments,
    ];
    final launchEnvironment = <String, String>{
      ...runtime.subprocessEnvironment,
      if (runtime.profile == RuntimeProfile.dev) ...{
        'CODEX_HOME': runtime.codexAccountHome,
        for (final key in ['OPENAI_API_KEY', 'CODEX_API_KEY', 'CODEX_ACCESS_TOKEN'])
          key: ?Platform.environment[key],
      },
      ...?environment,
      ...runtime.childContext,
    };
    debugPrint('[AliasAgent] app-server($label) 启动：'
        '${executable.path} app-server（cwd=$workspace，'
        'source=${executable.source}，version=${executable.version}）');
    final execution = _preferRust ? (_selectedRustExecution ??= HostExecution.active) : null;
    if (execution != null) {
      AppServerClient? client;
      RustCodexProcess? process;
      var phase = '创建 Rust 子进程';
      try {
        if (_disposed || generation != _startGeneration) {
          throw StateError('Codex App Server startup cancelled');
        }
        final configured = Duration(milliseconds: provider.startupTimeoutMs);
        final budget = startupBudget == null || startupBudget > configured ? configured : startupBudget;
        Duration remaining() {
          final left = budget - elapsed.elapsed;
          if (left <= Duration.zero) {
            throw AppServerTimeoutException(method: 'initialize', timeout: budget);
          }
          return left;
        }
        final spawnBudget = remaining();
        process = RustCodexProcess(execution.start('codex.appServer', {
          'executable': executable.path,
          'workspace': workspace,
          'arguments': arguments,
          'environment': Platform.isWindows
              ? {
                  for (final entry in launchEnvironment.entries)
                    entry.key.toUpperCase(): entry.value,
                }
              : launchEnvironment,
          'inheritEnvironment': runtime.profile == RuntimeProfile.daily,
          'startupTimeoutMs': spawnBudget.inMilliseconds.clamp(100, 600000),
          'shutdownTimeoutMs': provider.shutdownTimeoutMs,
        }));
        _rustProcess = process;
        await process.started.timeout(spawnBudget);
        if (_disposed || generation != _startGeneration) {
          throw StateError('Codex App Server startup cancelled');
        }
        phase = '握手';
        client = AppServerClient.attachHost(process, label: label, startupTimeout: remaining());
        _client = client;
        await client.handshake();
        if (_disposed || generation != _startGeneration) {
          throw StateError('Codex App Server startup cancelled');
        }
        return client;
      } catch (e) {
        if (identical(_rustProcess, process)) _rustProcess = null;
        if (identical(_client, client)) _client = null;
        if (process != null) {
          try {
            process.cancel();
            await process.exitCode.timeout(const Duration(seconds: 10));
          } catch (_) {
            debugPrint('[AliasAgent] app-server($label) Rust 子进程未确认退出');
          }
        }
        client?.dispose();
        throw ExternalStartupException(
          providerName: providerName,
          command: executable.path,
          phase: phase,
          cause: e,
          pid: process?.pid,
          exitCode: client?.observedExitCode,
          stderrTail: client?.stderrTail,
        );
      }
    }
    Process process;
    try {
      process = await _launcher(
        executable.path,
        arguments,
        workingDirectory: workspace,
        environment: launchEnvironment,
      );
    } catch (e) {
      throw ExternalStartupException(
        providerName: providerName,
        command: executable.path,
        phase: '创建子进程',
        cause: e,
      );
    }
    _process = process;
    final configured = Duration(milliseconds: provider.startupTimeoutMs);
    final remaining = startupBudget == null
        ? configured
        : startupBudget - elapsed.elapsed;
    final client = AppServerClient.attach(
      process,
      label: label,
      startupTimeout: remaining < configured ? remaining : configured,
    );
    _client = client;
    try {
      if (remaining <= Duration.zero) {
        throw AppServerTimeoutException(
          method: 'initialize',
          timeout: startupBudget ?? configured,
        );
      }
      await client.handshake();
      return client;
    } catch (e) {
      final pid = process.pid;
      final exitCode = client.observedExitCode;
      final stderrTail = client.stderrTail;
      // 握手失败且进程已经退出（启动阶段取消的常见结局）⇒ 不再补一次 taskkill。
      if (exitCode == null) await _forceKillTree(process);
      client.dispose();
      if (identical(_client, client)) _client = null;
      if (identical(_process, process)) _process = null;
      throw ExternalStartupException(
        providerName: providerName,
        command: executable.path,
        phase: '握手',
        cause: e,
        pid: pid,
        exitCode: exitCode,
        stderrTail: stderrTail,
      );
    }
  }

  /// 生产启动器：Windows 的 `.cmd` / `.bat` 经 `cmd.exe /c`（参数仍按列表传，不拼 shell
  /// 字符串）；其它形态直接起进程。
  static Future<Process> _defaultLauncher(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  }) {
    final inherit = RuntimePaths.current.profile == RuntimeProfile.daily;
    final isBatch = Platform.isWindows &&
        (executable.toLowerCase().endsWith('.cmd') ||
            executable.toLowerCase().endsWith('.bat'));
    if (isBatch) {
      return Process.start(
        'cmd.exe',
        <String>['/c', executable, ...arguments],
        workingDirectory: workingDirectory,
        environment: environment,
        includeParentEnvironment: inherit,
      );
    }
    return Process.start(
      executable,
      arguments,
      workingDirectory: workingDirectory,
      environment: environment,
      includeParentEnvironment: inherit,
    );
  }

  Future<void> _forceKillTree(Process process) async {
    debugPrint('[AliasAgent] app-server($label) 终止进程树'
        '（root pid=${process.pid}${Platform.isWindows ? '，taskkill /T' : ''}）');
    if (Platform.isWindows) {
      try {
        final result = await Process.run(
          'taskkill',
          <String>['/PID', '${process.pid}', '/T', '/F'],
        );
        debugPrint('[AliasAgent] app-server($label) taskkill '
            'exitCode=${result.exitCode}');
      } catch (e) {
        debugPrint('[AliasAgent] app-server($label) taskkill 失败：$e');
      }
      try {
        process.kill(ProcessSignal.sigkill);
      } catch (_) {}
      return;
    }
    try {
      process.kill(ProcessSignal.sigkill);
    } catch (e) {
      debugPrint('[AliasAgent] app-server($label) kill 失败：$e');
    }
  }

  /// 关闭前快照 [rootPid] 的全部后代 pid（广度优先；Windows Tool Help API，
  /// POSIX `ps`）。
  ///
  /// 返回 `null` = 快照不可用/不可靠（超时、命令失败）——调用方必须改用
  /// "父进程仍存活时按 root pid 树杀"的兜底；返回 `[]` = 确认没有后代。
  Future<List<int>?> _snapshotDescendants(int rootPid) async {
    final override = descendantSnapshot;
    if (override != null) return override(rootPid);
    try {
      if (Platform.isWindows) {
        return snapshotWindowsDescendants(rootPid);
      }
      final result = await Process.run('ps', <String>['-eo', 'pid=,ppid='])
          .timeout(const Duration(seconds: 5));
      return _parsePidTree('${result.stdout}', rootPid);
    } catch (e) {
      debugPrint('[AliasAgent] app-server($label) 后代进程快照失败：$e');
      return null;
    }
  }

  /// 清理父进程自行退出后残留的后代：**只杀父子关系仍成立的 pid**（pid 会被系统复用）。
  Future<void> _killVerifiedDescendants(int rootPid, List<int> pids) async {
    try {
      if (Platform.isWindows) {
        final killed = killVerifiedWindowsDescendants(rootPid, pids);
        if (killed.isNotEmpty) {
          debugPrint(
            '[AliasAgent] app-server($label) 清理残留子进程：${killed.join(', ')}',
          );
        }
        return;
      }
      final result = await Process.run('ps', <String>['-eo', 'pid=,ppid='])
          .timeout(const Duration(seconds: 10));
      final set = <int>{rootPid, ...pids};
      for (final line in '${result.stdout}'.split('\n')) {
        final fields = line.trim().split(RegExp(r'\s+'));
        if (fields.length < 2) continue;
        final pid = int.tryParse(fields[0]);
        final ppid = int.tryParse(fields[1]);
        if (pid == null || ppid == null) continue;
        if (pid == rootPid || !set.contains(pid)) continue;
        if (!set.contains(ppid)) continue;
        Process.killPid(pid, ProcessSignal.sigkill);
        debugPrint('[AliasAgent] app-server($label) 清理残留子进程 pid=$pid');
      }
    } catch (e) {
      debugPrint('[AliasAgent] app-server($label) 清理残留子进程失败：$e');
    }
  }

  static List<int> _parsePidTree(String psOutput, int rootPid) {
    final childrenOf = <int, List<int>>{};
    for (final line in psOutput.split('\n')) {
      final fields = line.trim().split(RegExp(r'\s+'));
      if (fields.length < 2) continue;
      final pid = int.tryParse(fields[0]);
      final ppid = int.tryParse(fields[1]);
      if (pid == null || ppid == null) continue;
      childrenOf.putIfAbsent(ppid, () => <int>[]).add(pid);
    }
    final out = <int>[];
    var frontier = <int>[rootPid];
    while (frontier.isNotEmpty) {
      final next = <int>[];
      for (final parent in frontier) {
        final children = childrenOf[parent] ?? const <int>[];
        out.addAll(children);
        next.addAll(children);
      }
      frontier = next;
    }
    return out;
  }
}
