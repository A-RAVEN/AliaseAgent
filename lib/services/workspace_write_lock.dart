// 共享工作区的**文件写锁**（change `group-parallel-reactions` design D6 / 任务 3.1）。
//
// 口径：
//   - 锁键 = **规范化工作区路径**（不是组 id、不是成员 id、不是句柄）：组成员共享组工作区
//     自然同键；成员经 `spawn_subagent` 派生的子 Agent 继承父工作区（同一条绝对路径），
//     因此同键被覆盖、不逃逸（用句柄 / 组 id 做键时子 Agent 会判不出来）。
//   - 只覆盖**文件写工具**（`write_file` / `edit_file`）；读类工具不取锁（跨成员并行），
//     `run_command` 不取锁（任意命令无法安全串行化，见用户文档的已知限制）。
//   - 进程内 FIFO：同一锁键的写操作按到达顺序串行；不同锁键互不阻塞。
//
// 这是一个**纯 Dart 的进程内互斥**（无超时魔数：写工具是本地快速操作；极端挂死时同工作区
// 写工具排队，逃生通道是用户取消链 —— design 的 Risks 已如实记录）。
import 'dart:async';
import 'dart:io';

import 'package:path/path.dart' as p;

/// 取工作区写锁的工具名（**文件写子集**；`run_command` 刻意不在里面）。
///
/// 清单依据（design D6）：`write_file` / `edit_file` 是既有有状态串行集合
/// （`kSerialToolNames`）中可在 Dart 分发层安全串行化的文件写子集。
const Set<String> kWorkspaceWriteToolNames = <String>{'write_file', 'edit_file'};

/// 把一个工作区路径规范成锁键：折叠分隔符 / `..`，Windows 大小写不敏感。
///
/// 同一目录的两种写法（`C:\work\a` 与 `c:/work/a`）必须落到同一个键，否则跨成员写
/// 会各取各的锁、等于没锁。
String normalizeWorkspaceLockKey(String path) {
  final normalized = p.normalize(path.trim());
  return Platform.isWindows ? normalized.toLowerCase() : normalized;
}

/// 进程内按锁键的 FIFO 写锁。
class WorkspaceWriteLock {
  WorkspaceWriteLock._();

  /// 每个锁键的队尾 Future（完成即轮到下一个持有者）。
  static final Map<String, Future<void>> _tails = {};

  /// 当前有排队 / 持锁者的锁键数（诊断与测试用；空闲时为 0）。
  static int get activeKeyCount => _tails.length;

  /// 累计取锁次数（诊断与测试用：证明文件写工具真的走了锁，而不是只有锁类存在）。
  static int acquisitions = 0;

  /// 当前占用中的锁键快照（诊断与测试用）。
  static List<String> get activeKeys =>
      List<String>.unmodifiable(_tails.keys.toList());

  /// 在 [key] 对应的写锁内执行 [action]：同一键串行、不同键并行。
  ///
  /// 异常也会释放锁（`finally` 完成队尾），不会把同工作区的后续写永久挂住。
  static Future<T> run<T>(String key, Future<T> Function() action) async {
    acquisitions += 1;
    final previous = _tails[key] ?? Future<void>.value();
    final gate = Completer<void>();
    final tail = gate.future;
    _tails[key] = tail;
    await previous;
    try {
      return await action();
    } finally {
      if (!gate.isCompleted) gate.complete();
      if (identical(_tails[key], tail)) _tails.remove(key);
    }
  }

  /// 只给测试用：清空注册表（避免用例间互相污染）。
  static void resetForTest() {
    _tails.clear();
    acquisitions = 0;
  }
}
