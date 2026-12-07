import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

import 'config_service.dart';
import 'database_service.dart';
import '../models/message.dart';
import 'image_budget.dart';
import 'image_probe.dart';

/// The caller's trusted scope selects the directory. No caller-supplied ID
/// or upstream filename is ever interpreted as a path.
class GeneratedImageStore {
  GeneratedImageStore(this.root);
  final String root;
  static GeneratedImageStore get current =>
      GeneratedImageStore(p.join(ConfigService.configDir, 'generated-images'));

  String _key(List<Object?> parts) =>
      const Uuid().v5(Namespace.url.value, jsonEncode(parts));
  Directory _owner(String session, String? owner) =>
      Directory(p.join(root, _key([session, owner])));
  static final _attachmentId = RegExp(r'^img_[a-f0-9-]{36}$');
  File fileFor(String session, String? owner, String id) {
    if (!_attachmentId.hasMatch(id)) {
      throw const FormatException('图片引用无效');
    }
    final file = File(p.join(_owner(session, owner).path, id));
    if (!file.existsSync()) throw const FormatException('图片不存在或不可见');
    return file;
  }

  bool owns(String session, String? owner, String id) {
    try {
      return fileFor(session, owner, id).existsSync();
    } on FormatException {
      return false;
    }
  }

  Future<(ImageInfo, Uint8List)> readBytes(
    String session,
    String? owner,
    String id,
  ) async {
    final file = fileFor(session, owner, id);
    if (await file.length() > kMaxImageBytes) {
      throw const FormatException('图片过大');
    }
    final bytes = await file.readAsBytes();
    return (validate(bytes), bytes);
  }

  Future<Map<String, dynamic>> read(
    String session,
    String? owner,
    String id,
  ) async {
    final (info, bytes) = await readBytes(session, owner, id);
    return {'mediaType': info.mediaType, 'base64': base64Encode(bytes)};
  }

  /// Resolve only the calling instance's own files or persisted public attachments.
  Future<Map<String, dynamic>> readVisible(
    String session,
    String? member,
    String id,
  ) async {
    if (owns(session, member, id)) return read(session, member, id);
    if (member != null && _attachmentId.hasMatch(id)) {
      final db = await DatabaseService.database;
      final rows = await db.query(
        'messages',
        columns: ['author', 'attachments'],
        where:
            "session_id = ? AND visibility = ? AND role = 'assistant' "
            "AND author IS NOT NULL AND instr(attachments, ?) > 0",
        whereArgs: [session, Message.visibilityPublic, id],
      );
      for (final row in rows) {
        final links = jsonDecode(row['attachments'] as String);
        if (links is List &&
            links.any((link) => link is Map && link['id'] == id)) {
          return read(session, row['author'] as String, id);
        }
      }
    }
    throw const FormatException('图片不存在或不可见');
  }

  static ImageInfo validate(Uint8List bytes) {
    final info = probeImageBytes(bytes);
    if (bytes.length > kMaxImageBytes ||
        !info.ok ||
        info.width > kMaxImageSide ||
        info.height > kMaxImageSide) {
      throw const FormatException('图片格式损坏或超出尺寸限制');
    }
    return info;
  }

  String contentId(String session, String? owner, Uint8List bytes) =>
      'img_${_key([session, owner, sha256.convert(bytes).toString()])}';

  String importBytes(String session, String? owner, Uint8List bytes) {
    validate(bytes);
    final id = contentId(session, owner, bytes);
    if (!owns(session, owner, id)) save(session, owner, bytes, reservedId: id);
    return id;
  }

  /// Read a local raster explicitly supplied for delivery. The source is never
  /// exposed as a GUI file-reading endpoint. Cap the actual read, even on growth.
  Future<Uint8List> localImageBytes(String path) async {
    if (!p.isAbsolute(path) ||
        path.startsWith(r'\\') ||
        path.startsWith('//') ||
        (Platform.isWindows &&
            (path.length < 3 || path.substring(2).contains(':')))) {
      throw const FormatException('需要本机图片文件');
    }
    final resolved = await File(path).resolveSymbolicLinks();
    final local = resolved.startsWith('\\\\?\\')
        ? resolved.substring(4)
        : resolved;
    if (local.startsWith(r'\\') ||
        local.startsWith('//') ||
        local.startsWith('UNC\\') ||
        (p.basename(p.dirname(p.dirname(local))).toLowerCase() ==
                'generated-images' &&
            RegExp(
              r'^img_[a-f0-9-]{36}$',
              caseSensitive: false,
            ).hasMatch(p.basename(local))) ||
        await FileSystemEntity.type(local) != FileSystemEntityType.file) {
      throw const FormatException('需要本机普通图片文件；会话私有附件请使用附件 ID');
    }
    final handle = await File(local).open();
    try {
      final length = await handle.length();
      if (length <= 0 || length > kMaxImageBytes) {
        throw const FormatException('图片大小无效');
      }
      final bytes = await handle.read(length);
      if (bytes.length != length) throw const FormatException('图片读取不完整');
      validate(bytes);
      return bytes;
    } finally {
      await handle.close();
    }
  }

  Map<String, dynamic> save(
    String session,
    String? owner,
    Uint8List bytes, {
    String? reservedId,
  }) {
    final info = validate(bytes);
    final dir = _owner(session, owner)..createSync(recursive: true);
    final id = reservedId ?? 'img_${const Uuid().v4()}';
    if (!RegExp(r'^img_[a-f0-9-]{36}$').hasMatch(id)) {
      throw const FormatException('图片引用无效');
    }
    final file = File(p.join(dir.path, id));
    final temp = File('${file.path}.partial');
    try {
      temp.writeAsBytesSync(bytes, flush: true);
      temp.renameSync(file.path);
    } finally {
      if (temp.existsSync()) temp.deleteSync();
    }
    return {'attachment_id': id, 'media_type': info.mediaType};
  }

  static final _queues = <String, Future<void>>{};

  /// Serialize posts in a user request. A same-ID replay receives the committed
  /// result; an independent call proceeds when the earlier outcome is known.
  Future<Map<String, dynamic>> submit({
    required String session,
    required String? owner,
    required String request,
    required String call,
    required Map<String, String> Function() target,
    required Future<Map<String, dynamic>> Function(String attachmentId)
    generate,
  }) async {
    final queue = p.join(root, _key([session, owner, request]));
    final previous = _queues[queue];
    final done = Completer<void>();
    _queues[queue] = done.future;
    try {
      if (previous != null) await previous;
      return await _submitSerial(
        session: session,
        owner: owner,
        request: request,
        call: call,
        target: target,
        generate: generate,
      );
    } finally {
      done.complete();
      if (identical(_queues[queue], done.future)) _queues.remove(queue);
    }
  }

  /// A request is the persisted user-message identity, shared by all agent
  /// follow-up turns. A pending marker survives a crash at either side of POST.
  Future<Map<String, dynamic>> _submitSerial({
    required String session,
    required String? owner,
    required String request,
    required String call,
    required Map<String, String> Function() target,
    required Future<Map<String, dynamic>> Function(String attachmentId)
    generate,
  }) async {
    final dir = Directory(
      p.join(_owner(session, owner).path, 'calls', _key([request])),
    )..createSync(recursive: true);
    final key = _key([call]);
    final complete = File(p.join(dir.path, '$key.json'));
    if (complete.existsSync()) {
      return jsonDecode(complete.readAsStringSync()) as Map<String, dynamic>;
    }
    final pending = File(p.join(dir.path, '$key.pending'));
    for (final marker in dir.listSync().whereType<File>()) {
      if (!marker.path.endsWith('.pending')) continue;
      final finished = File(p.setExtension(marker.path, '.json'));
      if (finished.existsSync()) continue;
      // A crash can land after the validated image rename and before its
      // result record. The reservation already identifies that exact file.
      try {
        final meta = jsonDecode(marker.readAsStringSync());
        if (meta is! Map || meta['attachment_id'] is! String) {
          return unknownResult;
        }
        final file = fileFor(session, owner, meta['attachment_id'] as String);
        if (file.lengthSync() > kMaxImageBytes) return unknownResult;
        final info = validate(file.readAsBytesSync());
        final recovered = {
          ...Map<String, dynamic>.from(meta),
          'media_type': info.mediaType,
        };
        final result = {
          'ok': true,
          ...recovered,
          'content': jsonEncode(recovered),
        };
        _finish(finished, marker, result);
        if (finished.path == complete.path) return result;
      } on FormatException {
        return unknownResult;
      }
    }
    final id = 'img_${const Uuid().v4()}';
    final destination = {...target(), 'attachment_id': id};
    try {
      pending.createSync(exclusive: true);
    } on FileSystemException {
      if (pending.existsSync()) return unknownResult;
      rethrow;
    }
    try {
      pending.writeAsStringSync(jsonEncode(destination), flush: true);
    } on FileSystemException {
      pending.deleteSync();
      rethrow;
    }
    final result = await generate(id);
    if (result['unknown'] == true) return result;
    _finish(complete, pending, result);
    return result;
  }

  void _finish(File complete, File pending, Map<String, dynamic> result) {
    final tmp = File('${complete.path}.partial');
    tmp.writeAsStringSync(jsonEncode(result), flush: true);
    tmp.renameSync(complete.path);
    pending.deleteSync();
  }

  static const unknownResult = <String, dynamic>{
    'ok': false,
    'unknown': true,
    'error': '生成结果未知，可能已计费。请告知用户，勿自动重试；用户明确要求重新生成后再调用。',
  };
}
