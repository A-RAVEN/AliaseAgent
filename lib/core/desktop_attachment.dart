import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;

import '../services/runtime_paths.dart';

/// Rendezvous for a CLI-started development core. Only the challenge crosses
/// the socket. A stale file cannot authenticate a replacement listener.
class DesktopAttachment {
  DesktopAttachment._(this.file, this._key);

  final File file;
  final List<int> _key;

  static DesktopAttachment publish(
    RuntimePaths runtime,
    int port,
    String config,
    String webRoot,
  ) {
    final path = p.join(runtime.dataRoot, 'core.desktop.json');
    if (!p.equals(runtime.validateOverride(path)!, path)) {
      throw FileSystemException('Invalid desktop attachment path', path);
    }
    final random = Random.secure();
    final key = List.generate(32, (_) => random.nextInt(256));
    final pending = File('$path.$pid.tmp');
    pending.createSync(exclusive: true);
    try {
      pending.writeAsStringSync(
        jsonEncode({
          'key': base64Encode(key),
          'pid': pid,
          'port': port,
          'config': RuntimePaths.canonicalPath(p.absolute(config)),
          'webRoot': RuntimePaths.canonicalPath(p.absolute(webRoot)),
        }),
        flush: true,
      );
      pending.renameSync(path);
    } finally {
      if (pending.existsSync()) pending.deleteSync();
    }
    return DesktopAttachment._(File(path), key);
  }

  String? prove(Object? challenge) {
    if (challenge is! String ||
        !RegExp(r'^[0-9A-F]{64}$').hasMatch(challenge)) {
      return null;
    }
    return base64Encode(
      Hmac(sha256, _key).convert(utf8.encode(challenge)).bytes,
    );
  }
}
