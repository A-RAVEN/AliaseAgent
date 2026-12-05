import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the sidecar DLL loaded by the suite is the newest build (else: sync it)', () {
    final root = Directory.current.path;
    final candidates = [
      'sidecar/build/windows/Debug/sidecar.dll',
      'build/windows/x64/runner/Debug/sidecar.dll',
    ].map((p) => File('$root${Platform.pathSeparator}'
        '${p.replaceAll('/', Platform.pathSeparator)}')).where((f) => f.existsSync());

    if (candidates.isEmpty) {
      markTestSkipped('no built sidecar.dll on disk -- nothing to compare against');
      return;
    }
    final pointer = File('$root/build/dev-native/current.txt');
    expect(pointer.existsSync(), isTrue, reason: 'Run scripts/sync_sidecar_dll.ps1');
    final revision = pointer.readAsStringSync().trim();
    expect(revision, matches(RegExp(r'^[a-f0-9]{64}$')));
    final loaded = File('$root/build/dev-native/$revision/sidecar.dll');

    final newest = candidates.reduce((a, b) =>
        a.lastModifiedSync().isAfter(b.lastModifiedSync()) ? a : b);
    final newestBytes = newest.readAsBytesSync();
    final loadedBytes = loaded.readAsBytesSync();

    debugPrint('[OBS] dll-freshness loaded=${loaded.path} '
        '(${loadedBytes.length} bytes, ${loaded.lastModifiedSync()})');
    debugPrint('[OBS] dll-freshness newest=${newest.path} '
        '(${newestBytes.length} bytes, ${newest.lastModifiedSync()})');

    expect(loadedBytes.length == newestBytes.length &&
            _sameBytes(loadedBytes, newestBytes),
        isTrue,
        reason: 'The published development DLL is NOT the newest build '
            '(${newest.path}). Every real-DLL test will fail with confusing '
            '"Failed to lookup symbol" errors instead of telling you this. '
            'Fix it with:  powershell -NoProfile -File scripts\\sync_sidecar_dll.ps1');
  });
}

bool _sameBytes(List<int> a, List<int> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
