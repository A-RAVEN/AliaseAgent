import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

final class _ProcessEntry extends Struct {
  @Uint32()
  external int size;

  @Uint32()
  external int usage;

  @Uint32()
  external int pid;

  @UintPtr()
  external int defaultHeapId;

  @Uint32()
  external int moduleId;

  @Uint32()
  external int threadCount;

  @Uint32()
  external int parentPid;

  @Int32()
  external int basePriority;

  @Uint32()
  external int flags;

  @Array(260)
  external Array<Uint16> executable;
}

typedef _ReadEntry = Int32 Function(IntPtr, Pointer<_ProcessEntry>);

final _kernel = DynamicLibrary.open('kernel32.dll');
final _createSnapshot = _kernel
    .lookupFunction<IntPtr Function(Uint32, Uint32), int Function(int, int)>(
      'CreateToolhelp32Snapshot',
    );
final _first = _kernel
    .lookupFunction<_ReadEntry, int Function(int, Pointer<_ProcessEntry>)>(
      'Process32FirstW',
      isLeaf: true,
    );
final _next = _kernel
    .lookupFunction<_ReadEntry, int Function(int, Pointer<_ProcessEntry>)>(
      'Process32NextW',
      isLeaf: true,
    );
final _lastError = _kernel.lookupFunction<Uint32 Function(), int Function()>(
  'GetLastError',
  isLeaf: true,
);
final _closeHandle = _kernel
    .lookupFunction<Int32 Function(IntPtr), int Function(int)>('CloseHandle');

Map<int, int> _snapshotParents() {
  const snapshotProcesses = 0x00000002;
  const noMoreFiles = 18;
  // Resolve the binding before calling an API whose thread-local error we read.
  final lastError = _lastError;
  final entry = calloc<_ProcessEntry>();
  try {
    final snapshot = _createSnapshot(snapshotProcesses, 0);
    if (snapshot == -1) {
      throw const OSError('CreateToolhelp32Snapshot failed');
    }
    try {
      entry.ref.size = sizeOf<_ProcessEntry>();
      final parents = <int, int>{};
      if (_first(snapshot, entry) == 0) {
        throw OSError('Process32FirstW', lastError());
      }
      do {
        parents[entry.ref.pid] = entry.ref.parentPid;
      } while (_next(snapshot, entry) != 0);
      final error = lastError();
      if (error != noMoreFiles) throw OSError('Process32NextW', error);
      return parents;
    } finally {
      _closeHandle(snapshot);
    }
  } finally {
    calloc.free(entry);
  }
}

/// Enumerate descendants before closing stdin, without starting PowerShell or WMI.
List<int> snapshotWindowsDescendants(int rootPid) {
  final childrenByParent = <int, List<int>>{};
  for (final entry in _snapshotParents().entries) {
    childrenByParent.putIfAbsent(entry.value, () => []).add(entry.key);
  }
  final visited = <int>{rootPid};
  final descendants = <int>[];
  descendants.addAll(
    (childrenByParent[rootPid] ?? const []).where(visited.add),
  );
  for (var index = 0; index < descendants.length; index++) {
    final children = childrenByParent[descendants[index]] ?? const [];
    descendants.addAll(children.where(visited.add));
  }
  return descendants;
}

/// Recheck a captured PID against the current parent table before killing it.
/// A live orphan retains the PID of its original parent in this table.
List<int> killVerifiedWindowsDescendants(int rootPid, List<int> descendants) {
  final parents = _snapshotParents();
  final tree = <int>{rootPid, ...descendants};
  return [
    for (final pid in descendants.reversed)
      if (pid != rootPid &&
          tree.contains(parents[pid]) &&
          Process.killPid(pid, ProcessSignal.sigkill))
        pid,
  ];
}
