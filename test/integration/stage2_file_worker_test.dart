import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:alias_agent/services/workspace_write_lock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test(
    'physical workspace shares the write queue and holds cancellation until result',
    () async {
      final root = await Directory.systemTemp.createTemp(
        'aliasagent-write-worker-',
      );
      addTearDown(() => root.delete(recursive: true));
      final physical = await Directory(
        p.join(root.path, 'Physical Workspace'),
      ).create();
      final alias = p.join(root.path, 'Alternate workspace');
      if (Platform.isWindows) {
        final junction = await Process.run(
          'powershell.exe',
          [
            '-NoProfile',
            '-NonInteractive',
            '-Command',
            r'New-Item -ErrorAction Stop -ItemType Junction '
                r'-Path $env:AA_TEST_JUNCTION -Target $env:AA_TEST_PHYSICAL | Out-Null',
          ],
          environment: {
            'AA_TEST_JUNCTION': alias,
            'AA_TEST_PHYSICAL': physical.path,
          },
        );
        expect(
          junction.exitCode,
          0,
          reason: 'Create a real Windows directory junction',
        );
      } else {
        await Link(alias).create(physical.path);
      }
      final bridge = SidecarBridge.instance;
      const left = 'file-worker-physical';
      const right = 'file-worker-alias';
      await bridge.ensureContext(left, defaultWorkspace: physical.path);
      await bridge.ensureContext(right, defaultWorkspace: alias);
      addTearDown(() async {
        await bridge.disposeContext(right);
        await bridge.disposeContext(left);
      });

      final file = await File(
        p.join(physical.path, 'a.txt'),
      ).writeAsString('old\n');
      expect(jsonDecode(bridge.readFile(left, 'a.txt'))['ok'], isTrue);
      final key = normalizeWorkspaceLockKey(
        await physical.resolveSymbolicLinks(),
      );
      final initialAcquisitions = WorkspaceWriteLock.acquisitions;
      final release = Completer<void>();
      final held = WorkspaceWriteLock.run(key, () => release.future);
      final cancel = Completer<void>();
      final writing = bridge.callFileWriteOnWorker('write_file', right, {
        'path': 'cancelled.txt',
        'content': 'must never publish',
      }, cancellation: cancel.future);
      final editing = bridge.callFileWriteOnWorker('edit_file', left, {
        'path': 'a.txt',
        'edits': [
          {'old_text': 'old', 'new_text': 'new'},
        ],
      });
      try {
        final deadline = DateTime.now().add(const Duration(seconds: 10));
        while (WorkspaceWriteLock.acquisitions < initialAcquisitions + 3 &&
            DateTime.now().isBefore(deadline)) {
          await Future<void>.delayed(const Duration(milliseconds: 10));
        }
        expect(WorkspaceWriteLock.acquisitions, initialAcquisitions + 3);
        expect(
          WorkspaceWriteLock.activeKeys,
          [key],
          reason: 'Junction and physical paths share one queue',
        );
        expect(await file.readAsString(), 'old\n');
        cancel.complete();
      } finally {
        release.complete();
        await held;
        final cancelledResult = jsonDecode(await writing);
        final editedResult = jsonDecode(await editing);
        expect(cancelledResult['cancelled'], isTrue);
        expect(editedResult['ok'], isTrue);
      }
      expect(
        await File(p.join(physical.path, 'cancelled.txt')).exists(),
        isFalse,
      );
      expect(await file.readAsString(), 'new\n');
    },
  );
}
