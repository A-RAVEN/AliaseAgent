// stdio 传输（change `add-mcp-client` 任务 6.3 / design D7）。
//
// 规范 §3.1：客户端起子进程，stdin/stdout 上**每行一条 JSON-RPC 消息**；stderr 是
// 日志通道（**不是**错误信号，只逐行转发）。关闭序列：关 stdin → 等它自行退出
// （不超过 `shutdown_timeout_ms`）→ 强制终止；Windows 用 `taskkill /PID <pid> /T /F`
// 杀进程树，避免 `npx` → `node` 这类孙进程残留。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../runtime_paths.dart';

import '../logging.dart';
import 'mcp_transport.dart';

/// 名字里带这些片段的父环境变量不交给第三方工具进程（第三方工具不该默认拿到本机密钥）。
final RegExp kMcpSecretEnvPattern =
    RegExp(r'KEY|TOKEN|SECRET|PASSWORD', caseSensitive: false);

class StdioMcpTransport extends McpTransport {
  StdioMcpTransport({
    required this.serverName,
    required this.command,
    this.args = const <String>[],
    this.env = const <String, String>{},
    this.cwd,
    required this.shutdownTimeoutMs,
  });

  final String serverName;
  final String command;
  final List<String> args;

  /// 配置里显式给出的环境变量（合并到清洗后的父环境上，显式值优先）。
  final Map<String, String> env;

  final String? cwd;

  /// 关闭时"等它自行退出"的上限（`shutdown_timeout_ms`）。
  final int shutdownTimeoutMs;

  final StreamController<Map<String, dynamic>> _controller =
      StreamController<Map<String, dynamic>>();
  Process? _process;
  StreamSubscription<String>? _stdoutSub;
  StreamSubscription<String>? _stderrSub;
  bool _started = false;
  bool _closed = false;
  bool _controllerClosed = false;

  /// 最近一次观测到的退出码（进程还在跑时为 null）。
  int? get exitCode => _exitCode;
  int? _exitCode;

  /// 子进程 pid（测试用来 kill / 断言存活；产品路径不读它）。
  int? get processPid => _process?.pid;

  @override
  Future<void> start() async {
    if (_started) return;
    _started = true;
    debugPrint('[MCP] $serverName connecting stdio: $command ${args.join(' ')}'
        '${cwd == null ? '' : ' (cwd=$cwd)'}');
    final Process process;
    try {
      process = await Process.start(
        command,
        args,
        workingDirectory: cwd,
        environment: _scrubbedEnvironment(env),
        // 只给清洗后的环境（不是照搬父环境）。
        includeParentEnvironment: false,
        // Windows 上 `npx` / `uvx` 这类 `.cmd`/`.bat` 需要 shell 解析。
        runInShell: Platform.isWindows,
      );
    } catch (e) {
      throw StateError('MCP $serverName: 无法启动命令 "$command"：$e');
    }
    _process = process;

    _stdoutSub = process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(_onStdoutLine, onError: (Object error) {
      debugPrint('[MCP] $serverName stdout error: $error');
    });
    _stderrSub = process.stderr
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen((line) {
      // 规范明确 stderr 不是错误信号：只记录、不做判定。
      debugPrint('[MCP:$serverName] stderr: $line');
    }, onError: (Object error) {
      debugPrint('[MCP] $serverName stderr error: $error');
    });

    unawaited(process.exitCode.then((code) {
      _exitCode = code;
      debugPrint('[MCP] $serverName 子进程已退出（exitCode=$code）');
      _emit(<String, dynamic>{
        kMcpTransportEvent: 'stdio',
        kMcpTransportError: code == 0
            ? '子进程已退出（exitCode=0）'
            // 非 0 退出通常意味着命令本身没起来（找不到 / 立即报错）：把 command
            // 原文写进失败原因，否则用户看到的只有一句"已退出"。
            : '命令 "$command" 启动失败或立即退出（exitCode=$code）',
      });
      unawaited(_closeController());
    }));
  }

  @override
  void send(Map<String, dynamic> message) {
    final process = _process;
    if (process == null || _closed) {
      throw StateError('MCP $serverName: stdio 传输已关闭，无法发送消息');
    }
    try {
      // 规范：消息内 MUST NOT 含换行；`writeln` 加的那一个换行就是分帧。
      process.stdin.writeln(jsonEncode(message));
    } catch (e) {
      _emit(<String, dynamic>{
        kMcpTransportEvent: 'stdio',
        kMcpTransportError: '写入 stdin 失败：$e',
      });
      throw StateError('MCP $serverName: 写入 stdin 失败：$e');
    }
  }

  @override
  Stream<Map<String, dynamic>> get messages => _controller.stream;

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    final process = _process;
    if (process != null) {
      // 必须在关 stdin **之前**快照后代：根进程（可能是 cmd.exe → dart.exe 链）
      // 一旦自己退出，父子链就断了，`taskkill /T` 与 Win32_Process 都再枚举不到
      // 已经变成孤儿的孙进程（spec 明确禁止）。
      final descendants = await _snapshotDescendants(process.pid);
      try {
        await process.stdin.close();
      } catch (_) {
        // stdin 可能已经断了：继续走强杀路径。
      }
      var exited = false;
      try {
        await process.exitCode.timeout(Duration(milliseconds: shutdownTimeoutMs));
        exited = true;
      } on TimeoutException {
        exited = false;
      }
      if (!exited) {
        // 根进程还活着 ⇒ `taskkill /T` 能枚举整棵树。
        await _forceKillTree(process);
      }
      // 让退出码与流结束先落地（有界，不无限等）。
      try {
        await process.exitCode.timeout(const Duration(seconds: 10));
      } catch (_) {
        // 强杀之后仍收不到退出码：不阻塞关闭流程。
      }
      if (exited && descendants.isNotEmpty) {
        // 只有**父进程自行退出**这一路才需要额外清理后代：强制终止那条路
        // `taskkill /T /F` 已经杀掉整棵树（根还活着时枚举得到）。
        // **必须先验证父子关系再杀**：pid 会被系统复用，照着旧名单直接 kill 可能
        // 杀掉与本次连接无关的进程（并发测试里实测踩到）。
        await _killVerifiedDescendants(process.pid, descendants);
      }
    }
    await _stdoutSub?.cancel();
    _stdoutSub = null;
    await _stderrSub?.cancel();
    _stderrSub = null;
    await _closeController();
    _process = null;
    debugPrint('[MCP] $serverName closed');
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  void _onStdoutLine(String line) {
    final trimmed = line.trim();
    if (trimmed.isEmpty) return;
    Object? decoded;
    try {
      decoded = jsonDecode(trimmed);
    } catch (_) {
      // 服务端协议错误：记日志并丢弃该行，不中断连接。
      debugPrint('[MCP] $serverName 丢弃非 JSON 的 stdout 行：$trimmed');
      return;
    }
    if (decoded is! Map) {
      debugPrint('[MCP] $serverName 丢弃非对象消息：$trimmed');
      return;
    }
    _emit(Map<String, dynamic>.from(decoded));
  }

  void _emit(Map<String, dynamic> message) {
    if (_controllerClosed) return;
    _controller.add(message);
  }

  Future<void> _closeController() async {
    if (_controllerClosed) return;
    _controllerClosed = true;
    try {
      await _controller.close();
    } catch (_) {
      // 已经关了：忽略。
    }
  }

  Future<void> _forceKillTree(Process process) async {
    debugPrint('[MCP] $serverName 未在 $shutdownTimeoutMs ms 内退出，强制终止');
    if (Platform.isWindows) {
      try {
        final result = await Process.run(
          'taskkill',
          <String>['/PID', '${process.pid}', '/T', '/F'],
        );
        debugPrint('[MCP] $serverName taskkill exitCode=${result.exitCode} '
            'out=${(result.stdout as Object?)?.toString().trim()}');
      } catch (e) {
        debugPrint('[MCP] $serverName taskkill 失败：$e');
      }
      // 兜底：直接杀直接子进程（/T 已覆盖树，这里只是双保险）。
      try {
        process.kill(ProcessSignal.sigkill);
      } catch (_) {}
      return;
    }
    try {
      process.kill(ProcessSignal.sigkill);
    } catch (e) {
      debugPrint('[MCP] $serverName kill 失败：$e');
    }
  }

  /// 父环境清洗：剔除名字匹配 [kMcpSecretEnvPattern] 的变量，再合并配置里的 `env`。
  static Map<String, String> _scrubbedEnvironment(Map<String, String> extra) {
    final environment = <String, String>{};
    final runtime = RuntimePaths.current;
    final inherited = runtime.profile == RuntimeProfile.daily
        ? Platform.environment
        : runtime.subprocessEnvironment;
    for (final entry in inherited.entries) {
      if (kMcpSecretEnvPattern.hasMatch(entry.key)) continue;
      environment[entry.key] = entry.value;
    }
    environment.addAll(extra);
    environment.addAll(runtime.childContext);
    return environment;
  }

  /// 关闭前快照 [rootPid] 的全部后代 pid（广度优先，含孙进程与更深层）。
  ///
  /// Windows 用 `Get-CimInstance Win32_Process` 一次调用建父子表；POSIX 用
  /// `ps -eo pid=,ppid=`。快照失败不阻塞关闭（只影响"父进程自行退出时清孙进程"这一层
  /// 兜底，运行中父进程仍在时 `taskkill /T` 已覆盖整棵树）。
  Future<List<int>> _snapshotDescendants(int rootPid) async {
    try {
      if (Platform.isWindows) {
        final script = r'''
__ROOT__
$all = Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId
$out = @()
$frontier = @($root)
while ($frontier.Count -gt 0) {
  $next = @()
  foreach ($p in $frontier) {
    $children = @($all | Where-Object { $_.ParentProcessId -eq $p })
    foreach ($c in $children) { $out += [int]$c.ProcessId; $next += [int]$c.ProcessId }
  }
  $frontier = $next
}
$out -join ","
'''
            .replaceFirst('__ROOT__', '\$root = $rootPid');
        final result = await Process.run(
          'powershell',
          <String>['-NoProfile', '-NonInteractive', '-Command', script],
        ).timeout(const Duration(seconds: 5));
        return _parsePidList('${result.stdout}');
      }
      final result = await Process.run('ps', <String>['-eo', 'pid=,ppid='])
          .timeout(const Duration(seconds: 5));
      return _parsePidTree('${result.stdout}', rootPid);
    } catch (e) {
      debugPrint('[MCP] $serverName 后代进程快照失败：$e');
      return const <int>[];
    }
  }

  /// 把快照里仍存活的后代强杀，**但只在父子关系仍然成立时**。
  ///
  /// 为什么不能照着旧名单直接杀：pid 会被系统复用。快照到清理之间隔了几秒（等
  /// 子进程自行退出），旧 pid 可能已经属于一个无关进程（例如并发跑着的另一个测试
  /// 的夹具进程）。判据：该进程当前的 `ParentProcessId` 仍在我们记录的那棵子树里
  /// （父进程已死也没关系 —— Win32_Process 里子进程行的 ParentProcessId 保留原值）。
  /// 复用出来的进程父进程不会是我们的 pid，因此不会被误杀。
  Future<void> _killVerifiedDescendants(int rootPid, List<int> pids) async {
    try {
      if (Platform.isWindows) {
        final set = <int>[rootPid, ...pids].join(',');
        final script = r'''
$set = @(__SET__)
$live = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId |
  Where-Object { $set -contains $_.ProcessId }
foreach ($p in $live) {
  if ($p.ProcessId -ne __ROOT__ -and $set -contains $p.ParentProcessId) {
    Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    Write-Output $p.ProcessId
  }
}
'''
            .replaceFirst('__SET__', set)
            .replaceFirst('__ROOT__', '$rootPid');
        final result = await Process.run(
          'powershell',
          <String>['-NoProfile', '-NonInteractive', '-Command', script],
        ).timeout(const Duration(seconds: 10));
        final killed = '${result.stdout}'.trim();
        if (killed.isNotEmpty) {
          debugPrint('[MCP] $serverName 清理残留子进程：'
              '${killed.split(RegExp(r'\s+')).where((s) => s.isNotEmpty).join(', ')}');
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
        debugPrint('[MCP] $serverName 清理残留子进程 pid=$pid');
      }
    } catch (e) {
      debugPrint('[MCP] $serverName 清理残留子进程失败：$e');
    }
  }

  static List<int> _parsePidList(String text) => <int>[
        for (final part in text.split(','))
          if (int.tryParse(part.trim()) != null) int.parse(part.trim()),
      ];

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
