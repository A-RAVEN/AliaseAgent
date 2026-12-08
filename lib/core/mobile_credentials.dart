import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;

String mobileSecret() {
  final random = Random.secure();
  return base64Url
      .encode(List.generate(32, (_) => random.nextInt(256)))
      .replaceAll('=', '');
}

String _digest(String value) => sha256.convert(utf8.encode(value)).toString();

void saveMobileJson(File file, Object value) {
  file.parent.createSync(recursive: true);
  final pending = File('${file.path}.pending');
  pending.writeAsStringSync(jsonEncode(value), flush: true);
  pending.renameSync(file.path);
}

typedef MobileGrant = ({String id, String session, String? device});

class MobileCredentials {
  MobileCredentials(Directory root, {DateTime Function()? clock})
    : file = File(p.join(root.path, 'devices.json')),
      now = clock ?? DateTime.now;

  final File file;
  final DateTime Function() now;
  final _sessions = <String, ({String id, int until})>{};
  late final Map<String, dynamic> _devices = file.existsSync()
      ? jsonDecode(file.readAsStringSync()) as Map<String, dynamic>
      : {};
  String? _origin, _pairHash;
  int _pairUntil = 0;
  int _failed = 0;
  int get _time => now().millisecondsSinceEpoch;

  void bind(String? origin) {
    _origin = origin;
    _pairHash = null;
    _sessions.clear();
  }

  Map<String, dynamic> openPairing() {
    if (_origin == null) throw StateError('公网入口尚未就绪');
    final code = mobileSecret();
    _pairHash = _digest(code);
    _pairUntil = _time + const Duration(minutes: 2).inMilliseconds;
    _failed = 0;
    return {'url': '$_origin/pair#$code', 'expiresAt': _pairUntil};
  }

  MobileGrant? exchange(String code, {String label = '手机浏览器'}) {
    if (_origin == null ||
        _pairHash == null ||
        _time >= _pairUntil ||
        _failed >= 20) {
      return null;
    }
    if (_digest(code) != _pairHash) {
      _failed++;
      return null;
    }
    _pairHash = null;
    final device = mobileSecret();
    final id = mobileSecret().substring(0, 16);
    final entry = {
      'label': label,
      'origin': _origin,
      'digest': _digest(device),
      'created': _time,
      'lastSeen': _time,
      'expires': _time + const Duration(days: 90).inMilliseconds,
    };
    final updated = {..._devices, id: entry};
    updated.removeWhere((_, value) => value['expires'] <= _time);
    saveMobileJson(file, updated);
    _devices
      ..clear()
      ..addAll(updated);
    return _issue(id, device);
  }

  MobileGrant _issue(String id, String? device) {
    _sessions.removeWhere((_, s) => s.until <= _time);
    final key = mobileSecret();
    _sessions[_digest(key)] = (
      id: id,
      until: _time + const Duration(minutes: 30).inMilliseconds,
    );
    return (id: id, session: key, device: device);
  }

  String? authorize(String? key) {
    if (key == null || key.length != 43) return null;
    final s = _sessions[_digest(key)];
    if (s == null || s.until <= _time) return null;
    final entry = _devices[s.id];
    return entry != null &&
            entry['origin'] == _origin &&
            entry['expires'] > _time
        ? s.id
        : null;
  }

  MobileGrant? renew(String? device) {
    if (_origin == null || device == null || device.length != 43) return null;
    final hash = _digest(device);
    for (final entry in _devices.entries) {
      if (entry.value['digest'] == hash &&
          entry.value['origin'] == _origin &&
          entry.value['expires'] > _time) {
        entry.value['lastSeen'] = _time;
        saveMobileJson(file, _devices);
        return _issue(entry.key, null);
      }
    }
    return null;
  }

  List<Map<String, dynamic>> get devices => [
    for (final e in _devices.entries)
      if (e.value['expires'] > _time)
        {
          'id': e.key,
          'label': e.value['label'] ?? '手机浏览器',
          'origin': e.value['origin'],
          'created': e.value['created'],
          'lastSeen': e.value['lastSeen'],
        },
  ];

  void revoke(String id) {
    final updated = {..._devices}..remove(id);
    saveMobileJson(file, updated);
    _devices.remove(id);
    _sessions.removeWhere((_, v) => v.id == id);
  }
}
