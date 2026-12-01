// 工作区写锁的纯逻辑单测（change `group-parallel-reactions` 任务 3.1 / design D6）。
//
// 红先口径：实现前 `WorkspaceWriteLock` 不存在（文件/类缺失即编译红）；实现后这里钉住：
//   ① 同一锁键 FIFO 串行（第二个写必须等第一个完成）；
//   ② 不同锁键互不阻塞（读并行 / 不同工作区并行）；
//   ③ 异常也释放锁（不把同工作区的后续写永久挂住）；
//   ④ 锁键规范化：同一目录的不同写法落到同一个键（Windows 大小写不敏感）。
import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/workspace_write_lock.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

void main() {
  setUp(WorkspaceWriteLock.resetForTest);
  tearDown(WorkspaceWriteLock.resetForTest);

  test('3.1 同一锁键 FIFO 串行：第二个写等第一个完成', () async {
    final events = <String>[];
    final releaseA = Completer<void>();
    final aStarted = Completer<void>();
    final a = WorkspaceWriteLock.run('C:\\work\\g', () async {
      events.add('a-start');
      aStarted.complete();
      await releaseA.future;
      events.add('a-end');
    });
    await aStarted.future;
    final b = WorkspaceWriteLock.run('C:\\work\\g', () async {
      events.add('b-start');
      events.add('b-end');
    });
    await Future<void>.delayed(const Duration(milliseconds: 20));
    _obs('第一个未释放时的事件', events.toList());
    expect(events, ['a-start'], reason: '同键的第二个写不得在第一个完成前开始');
    expect(WorkspaceWriteLock.activeKeyCount, 1);
    releaseA.complete();
    await Future.wait([a, b]);
    _obs('串行完成顺序', events.toList());
    expect(events, ['a-start', 'a-end', 'b-start', 'b-end']);
    expect(WorkspaceWriteLock.activeKeyCount, 0, reason: '队列清空后不残留锁键');
    expect(WorkspaceWriteLock.acquisitions, 2);
  });

  test('3.1 不同锁键互不阻塞（不同工作区 / 读路径不共用这把锁）', () async {
    final started = <String>[];
    final releaseA = Completer<void>();
    final releaseB = Completer<void>();
    final a = WorkspaceWriteLock.run('C:\\work\\a', () async {
      started.add('a');
      await releaseA.future;
    });
    final b = WorkspaceWriteLock.run('C:\\work\\b', () async {
      started.add('b');
      await releaseB.future;
    });
    await Future<void>.delayed(const Duration(milliseconds: 20));
    _obs('不同键同时开始', started.toList());
    expect(started.toSet(), {'a', 'b'},
        reason: '不同工作区的写不得互相阻塞');
    releaseA.complete();
    releaseB.complete();
    await Future.wait([a, b]);
  });

  test('3.1 异常也释放锁：后续同键写可继续（不会永久挂住）', () async {
    Object? caught;
    try {
      await WorkspaceWriteLock.run('k', () async {
        throw StateError('写失败');
      });
    } catch (error) {
      caught = error;
    }
    _obs('第一个写的异常', caught);
    expect(caught, isA<StateError>());
    final value = await WorkspaceWriteLock.run('k', () async => 42);
    _obs('异常后第二个写的返回值', value);
    expect(value, 42, reason: '异常必须释放队尾，否则同工作区后续写会永久挂住');
    expect(WorkspaceWriteLock.activeKeyCount, 0);
  });

  test('3.1 锁键规范化：同一目录的不同写法落到同一个键', () {
    final base = normalizeWorkspaceLockKey('C:\\work\\project');
    _obs('基准键', base);
    expect(normalizeWorkspaceLockKey('C:\\work\\project\\'), base);
    expect(normalizeWorkspaceLockKey('C:/work/project'), base);
    expect(normalizeWorkspaceLockKey('C:\\work\\sub\\..\\project'), base);
    if (Platform.isWindows) {
      expect(normalizeWorkspaceLockKey('c:\\WORK\\Project'), base,
          reason: 'Windows 路径大小写不敏感：不同大小写必须同键，否则跨成员写等于没锁');
    }
    expect(normalizeWorkspaceLockKey('C:\\work\\other'), isNot(base));
  });

  test('3.1 写工具名清单：只含文件写子集，不含 run_command', () {
    _obs('写锁工具清单', kWorkspaceWriteToolNames);
    expect(kWorkspaceWriteToolNames, {'write_file', 'edit_file'});
    expect(kWorkspaceWriteToolNames, isNot(contains('run_command')),
        reason: 'run_command 不排队是 design D6 的已知限制，不许悄悄加进锁');
  });
}
