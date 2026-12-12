import 'dart:convert';

import 'package:sqflite_common/sqflite.dart';
import 'package:uuid/uuid.dart';

import 'database_service.dart';

class PromptLibraryException implements Exception {
  const PromptLibraryException(this.code, this.message);
  final String code;
  final String message;

  @override
  String toString() => message;
}

/// Constructed by the host from the caller's bound instance and permissions.
class PromptActor {
  const PromptActor({
    required this.sceneId,
    required this.sessionId,
    this.memberId,
    this.canWrite = false,
  });

  final String sceneId;
  final String sessionId;
  final String? memberId;
  final bool canWrite;
}

class ScenarioPromptService {
  const ScenarioPromptService();

  static const sharedSceneId = 'shared';
  static const _unavailable = PromptLibraryException(
    'unavailable',
    '资料目标不可用，请检查当前场景及接收者。',
  );
  static const _forbidden = PromptLibraryException(
    'forbidden',
    '当前实例未获准执行此资料操作。',
  );
  static const _conflict = PromptLibraryException(
    'conflict',
    '资料已更新，请读取当前修订后重试。',
  );

  Future<List<Map<String, dynamic>>> listScenes({PromptActor? actor}) async {
    final db = await DatabaseService.database;
    return db.query(
      'prompt_scenes',
      where: actor == null ? null : 'id = ?',
      whereArgs: actor == null ? null : [actor.sceneId],
      orderBy: 'name, id',
    );
  }

  Future<Map<String, dynamic>> createScene(String name) async {
    final scene = {
      'id': const Uuid().v4(),
      'name': _requiredText(name, 'name'),
    };
    await (await DatabaseService.database).insert('prompt_scenes', scene);
    return scene;
  }

  Future<List<Map<String, dynamic>>> search(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    final scene = _sceneScope(args, actor);
    if (scene == null) _invalid('请选择场景（sceneId）。');
    final query = _optionalText(args['query'], 'query').trim().toLowerCase();
    final tags = _strings(args['tags'], 'tags').map((tag) => tag.toLowerCase());
    final kind = args['kind'] == null ? null : _kind(args['kind']);
    final db = await DatabaseService.database;
    final rows = await db.rawQuery(
      '''
      SELECT i.*, r.revision, r.content_json FROM prompt_items i
      JOIN prompt_revisions r ON r.item_id = i.id AND r.revision = i.latest_revision
      WHERE i.scene_id = ? AND i.archived = 0
      ORDER BY i.rowid
    ''',
      [scene],
    );
    return rows
        .map(_item)
        .where((item) {
          final itemTags = (item['tags'] as List).cast<String>().map(
            (tag) => tag.toLowerCase(),
          );
          final terms = [item['name'], item['summary'], ...itemTags];
          return (kind == null || item['kind'] == kind) &&
              tags.every(itemTags.contains) &&
              terms.any(
                (term) => (term as String).toLowerCase().contains(query),
              );
        })
        .map(
          (item) => {
            for (final field in [
              'id',
              'sceneId',
              'kind',
              'revision',
              'name',
              'summary',
              'tags',
            ])
              field: item[field],
          },
        )
        .toList();
  }

  Future<Map<String, dynamic>> read(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    final scene = _sceneScope(args, actor);
    return _readRevision(
      await DatabaseService.database,
      _requiredText(args['id'], 'id'),
      _revision(args['revision']),
      sceneIds: scene == null ? null : [scene],
    );
  }

  Future<Map<String, dynamic>> save(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    final scene = _sceneScope(args, actor);
    if (scene == null) _invalid('请选择场景（sceneId）。');
    final id = args['id'];
    if (actor != null &&
        (!actor.canWrite || id != null || scene == sharedSceneId)) {
      throw _forbidden;
    }
    final db = await DatabaseService.database;
    return db.transaction((txn) async {
      if (id == null) {
        if (scene == sharedSceneId) throw _forbidden;
        await _requireScene(txn, scene);
        return _insertItem(txn, scene, _kind(args['kind']), args);
      }
      final itemId = _requiredText(id, 'id');
      final row = await _latest(txn, itemId, sceneIds: [scene]);
      if (row['archived'] == 1) throw _unavailable;
      if (_revision(args['baseRevision']) != row['revision']) throw _conflict;
      final kind = (row['kind'] as String);
      if (args['kind'] != null && args['kind'] != kind) _invalid('资料类型不能更改。');
      final revision = (row['revision'] as int) + 1;
      final content = _content({..._item(row), ...args}, kind);
      await txn.insert('prompt_revisions', {
        'item_id': itemId,
        'revision': revision,
        'content_json': jsonEncode(content),
      });
      await txn.update(
        'prompt_items',
        {'latest_revision': revision},
        where: 'id = ?',
        whereArgs: [itemId],
      );
      return _item({
        ...row,
        'revision': revision,
        'content_json': jsonEncode(content),
      });
    });
  }

  Future<Map<String, dynamic>> archive(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    if (actor != null) throw _forbidden;
    final scene = _sceneScope(args, actor);
    final id = _requiredText(args['id'], 'id');
    final db = await DatabaseService.database;
    return db.transaction((txn) async {
      final row = await _latest(
        txn,
        id,
        sceneIds: scene == null ? null : [scene],
      );
      if (_revision(args['baseRevision'] ?? args['revision']) !=
          row['revision']) {
        throw _conflict;
      }
      await txn.update(
        'prompt_items',
        {'archived': 1},
        where: 'id = ?',
        whereArgs: [id],
      );
      return {'id': id, 'revision': row['revision'], 'archived': true};
    });
  }

  Future<Map<String, dynamic>> publish(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    if (actor != null) throw _forbidden;
    final scene = _sceneScope(args, actor);
    final id = _requiredText(args['id'], 'id');
    final revision = _revision(args['revision']);
    final db = await DatabaseService.database;
    return db.transaction((txn) async {
      final source = await _readRevision(
        txn,
        id,
        revision,
        sceneIds: scene == null ? null : [scene],
      );
      if (source['sceneId'] == sharedSceneId) return source;
      final published = await txn.query(
        'prompt_items',
        columns: ['id'],
        where: 'published_from_id = ? AND published_from_revision = ?',
        whereArgs: [id, revision],
      );
      if (published.isNotEmpty) {
        return _readRevision(txn, published.single['id'] as String, 1);
      }
      return _insertItem(
        txn,
        sharedSceneId,
        source['kind'] as String,
        source,
        sourceId: id,
        sourceRevision: revision,
      );
    });
  }

  Future<void> validateComposition(Map<String, dynamic> composition) async {
    await _resolve(await DatabaseService.database, composition);
  }

  Future<Map<String, dynamic>> preview(
    Map<String, dynamic> args, {
    PromptActor? actor,
  }) async {
    if (actor != null) {
      if ((args.containsKey('sessionId') &&
              args['sessionId'] != actor.sessionId) ||
          (args.containsKey('memberId') &&
              args['memberId'] != actor.memberId) ||
          (args.containsKey('sceneId') && args['sceneId'] != actor.sceneId) ||
          args.keys.any(
            (key) => !['sessionId', 'memberId', 'sceneId'].contains(key),
          )) {
        throw _unavailable;
      }
      final snapshot = await readSnapshot(
        actor.sessionId,
        memberId: actor.memberId,
      );
      if (snapshot == null || snapshot['sceneId'] != actor.sceneId) {
        throw _unavailable;
      }
      return snapshot;
    }
    final db = await DatabaseService.database;
    final composition = args['promptComposition'];
    if (composition != null && composition is! Map<String, dynamic>) {
      _invalid('promptComposition 必须为对象。');
    }
    final materials = composition == null
        ? <Map<String, dynamic>>[]
        : await _resolve(db, composition as Map<String, dynamic>);
    final sessionId = args['sessionId'] as String?;
    final memberId = args['memberId'] as String?;
    if (sessionId != null) {
      await _requireRecipient(db, sessionId, memberId, allowGroup: true);
    }
    if (sessionId == null && memberId != null) throw _unavailable;
    final stored = sessionId == null || args.containsKey('privateNotes')
        ? null
        : await readSnapshot(sessionId, memberId: memberId);
    final commonNotes = args.containsKey('commonNotes')
        ? _optionalText(args['commonNotes'], 'commonNotes')
        : sessionId == null
        ? ''
        : (await readCommonNotes(sessionId)) ?? '';
    final privateNotes = args.containsKey('privateNotes')
        ? _optionalText(args['privateNotes'], 'privateNotes')
        : (stored?['segments'] as List? ?? const [])
              .whereType<Map>()
              .where((segment) => segment['source'] == 'private_notes')
              .map((segment) => segment['text'] as String)
              .join('\n\n');
    final tools = _strings(args['tools'], 'tools').toSet();
    final missingCapabilities = <String>{};
    final segments = <Map<String, dynamic>>[];
    void add(
      String source,
      String value, [
      Map<String, dynamic> origin = const {},
    ]) {
      if (value.trim().isNotEmpty) {
        segments.add({'source': source, 'text': value, ...origin});
      }
    }

    add('system_prompt', _optionalText(args['systemPrompt'], 'systemPrompt'));
    for (final item in materials) {
      final body = <String>[item['body'] as String];
      if (item['kind'] == 'role') {
        final duties = (item['duties'] as List).cast<String>();
        final deliverables = (item['deliverables'] as List).cast<String>();
        if (duties.isNotEmpty) {
          body.add(
            '### Duties\n${duties.map((value) => '- $value').join('\n')}',
          );
        }
        if (deliverables.isNotEmpty) {
          body.add(
            '### Deliverables\n${deliverables.map((value) => '- $value').join('\n')}',
          );
        }
        missingCapabilities.addAll(
          (item['capabilities'] as List).cast<String>().where(
            (capability) => !tools.contains(capability),
          ),
        );
      }
      add(item['kind'] as String, body.join('\n\n'), {
        for (final key in ['id', 'revision', 'sceneId', 'name']) key: item[key],
      });
    }
    add('common_notes', commonNotes);
    add('private_notes', privateNotes);
    add(
      'append',
      _optionalText(args['systemPromptAppend'], 'systemPromptAppend'),
    );
    return {
      'sceneId': (composition as Map?)?['sceneId'],
      'sessionId': ?sessionId,
      'memberId': ?memberId,
      'promptComposition': composition,
      'rendered': segments.map((segment) => segment['text']).join('\n\n'),
      'segments': segments,
      'missingCapabilities': missingCapabilities.toList(),
    };
  }

  Future<void> writeSnapshot(
    DatabaseExecutor db, {
    required String sessionId,
    String? memberId,
    required Map<String, dynamic> snapshot,
  }) async {
    try {
      await _requireRecipient(db, sessionId, memberId);
      await db.insert('prompt_snapshots', {
        'session_id': sessionId,
        'recipient_key': memberId ?? '',
        'member_id': memberId,
        'snapshot_json': jsonEncode({
          ...snapshot,
          'sessionId': sessionId,
          'memberId': memberId,
        }),
      });
    } on DatabaseException {
      throw const PromptLibraryException('storage', '提示词快照保存失败。请检查本地数据库后重试。');
    }
  }

  Future<Map<String, dynamic>?> readSnapshot(
    String sessionId, {
    String? memberId,
  }) async {
    final rows = await (await DatabaseService.database).query(
      'prompt_snapshots',
      columns: ['snapshot_json'],
      where: 'session_id = ? AND recipient_key = ?',
      whereArgs: [sessionId, memberId ?? ''],
    );
    return rows.isEmpty ? null : _json(rows.single['snapshot_json']);
  }

  Future<void> writeCommonNotes(
    DatabaseExecutor db,
    String sessionId,
    String commonNotes,
  ) async {
    try {
      if (commonNotes.trim().isEmpty) {
        await db.delete('prompt_common_notes', where: 'session_id = ?', whereArgs: [sessionId]);
        return;
      }
      await db.insert('prompt_common_notes', {
        'session_id': sessionId,
        'body': commonNotes,
      }, conflictAlgorithm: ConflictAlgorithm.replace);
    } on DatabaseException {
      throw const PromptLibraryException('storage', '共用说明保存失败。请检查本地数据库后重试。');
    }
  }

  Future<String?> readCommonNotes(String sessionId) async {
    final rows = await (await DatabaseService.database).query(
      'prompt_common_notes',
      columns: ['body'],
      where: 'session_id = ?',
      whereArgs: [sessionId],
    );
    return rows.isEmpty ? null : rows.single['body'] as String;
  }

  /// Render current member instructions without modifying the original snapshot.
  Future<String> groupPrompt(
    String groupId,
    Map<String, dynamic>? snapshot,
    String fallback, {
    required String? append,
  }) async {
    return renderGroupPrompt(
      snapshot,
      fallback,
      await readCommonNotes(groupId),
      append: append,
    );
  }

  static String renderGroupPrompt(
    Map<String, dynamic>? snapshot,
    String fallback,
    String? notes, {
    required String? append,
  }) {
    final segments = (snapshot?['segments'] as List?)?.cast<Map>();
    final before = <String>[];
    final after = <String>[];
    if (segments == null) {
      // Existing members without a snapshot already have their override in fallback.
      if (fallback.isNotEmpty) before.add(fallback);
    } else {
      for (final segment in segments) {
        final source = segment['source'];
        if (source == 'common_notes' || source == 'append') continue;
        final target = source == 'private_notes' ? after : before;
        target.add(segment['text'] as String);
      }
      if (append != null && append.trim().isNotEmpty) after.add(append);
    }
    return [
      ...before,
      if (notes != null && notes.isNotEmpty) '当前群公告：\n$notes',
      ...after,
    ].join('\n\n');
  }

  Future<String?> commonNotesForMember(
    String groupId, [
    String? supplied,
  ]) async {
    final db = await DatabaseService.database;
    final groups = await db.query(
      'sessions',
      columns: ['id'],
      where: "id = ? AND kind = 'group'",
      whereArgs: [groupId],
    );
    if (groups.isEmpty) throw _unavailable;
    final stored = await readCommonNotes(groupId);
    if (supplied != null && supplied != (stored ?? '')) {
      _invalid('共用说明属于群聊，请使用群聊保存的内容。');
    }
    return stored;
  }

  Future<void> _requireRecipient(
    DatabaseExecutor db,
    String sessionId,
    String? memberId, {
    bool allowGroup = false,
  }) async {
    if (memberId != null) {
      final rows = await db.query(
        'group_members',
        columns: ['id'],
        where: 'id = ? AND group_session_id = ? AND removed_at IS NULL',
        whereArgs: [memberId, sessionId],
      );
      if (rows.isEmpty) throw _unavailable;
      return;
    }
    final rows = await db.query(
      'sessions',
      columns: ['id'],
      where: allowGroup ? 'id = ?' : "id = ? AND kind = 'single'",
      whereArgs: [sessionId],
    );
    if (rows.isEmpty) throw _unavailable;
  }

  Future<List<Map<String, dynamic>>> _resolve(
    DatabaseExecutor db,
    Map<String, dynamic> composition,
  ) async {
    if (composition.keys.any(
      (key) => !const {'sceneId', 'role', 'fragments'}.contains(key),
    )) {
      _invalid('模板组合只保存场景和素材版本。本次资料请填写在会话或成员说明中。');
    }
    final scene = _requiredText(composition['sceneId'], 'sceneId');
    await _requireScene(db, scene);
    final role = composition['role'];
    final fragments = composition['fragments'] ?? const [];
    if (fragments is! List) _invalid('fragments 必须为列表。');
    final seen = <String>{};
    Future<Map<String, dynamic>> resolve(Object? value, String kind) async {
      if (value is Map &&
          value.keys.any((key) => key != 'id' && key != 'revision')) {
        _invalid('素材引用只接受 id 和 revision。');
      }
      if (value is! Map) _invalid('每个素材引用必须为对象。');
      final id = _requiredText(value['id'], 'id');
      final revision = _revision(value['revision']);
      if (!seen.add(id)) _invalid('同一素材只能选入一次。');
      try {
        final item = await _readRevision(
          db,
          id,
          revision,
          sceneIds: [scene, sharedSceneId],
        );
        if (item['kind'] != kind) _invalid('素材 $id 的类型与选项不符。');
        return item;
      } on PromptLibraryException catch (error) {
        if (error.code != 'unavailable') rethrow;
        throw PromptLibraryException(
          'unavailable',
          '素材 $id 的修订 $revision 不可用，请重新选择本环境中的版本。',
        );
      }
    }

    return [
      if (role != null) await resolve(role, 'role'),
      for (final fragment in fragments) await resolve(fragment, 'fragment'),
    ];
  }

  Future<void> _requireScene(DatabaseExecutor db, String scene) async {
    if ((await db.query(
      'prompt_scenes',
      columns: ['id'],
      where: 'id = ?',
      whereArgs: [scene],
    )).isEmpty) {
      throw _unavailable;
    }
  }

  Future<Map<String, dynamic>> _insertItem(
    DatabaseExecutor db,
    String scene,
    String kind,
    Map<String, dynamic> args, {
    String? sourceId,
    int? sourceRevision,
  }) async {
    final id = const Uuid().v4();
    final content = _content(args, kind);
    final row = <String, dynamic>{
      'id': id,
      'scene_id': scene,
      'kind': kind,
      'latest_revision': 1,
      'published_from_id': sourceId,
      'published_from_revision': sourceRevision,
    };
    await db.insert('prompt_items', row);
    await db.insert('prompt_revisions', {
      'item_id': id,
      'revision': 1,
      'content_json': jsonEncode(content),
    });
    return _item({...row, 'revision': 1, 'content_json': jsonEncode(content)});
  }

  Future<Map<String, Object?>> _latest(
    DatabaseExecutor db,
    String id, {
    List<String>? sceneIds,
  }) => _row(db, id, null, sceneIds);

  Future<Map<String, dynamic>> _readRevision(
    DatabaseExecutor db,
    String id,
    int revision, {
    List<String>? sceneIds,
  }) async => _item(await _row(db, id, revision, sceneIds));

  Future<Map<String, Object?>> _row(
    DatabaseExecutor db,
    String id,
    int? revision,
    List<String>? sceneIds,
  ) async {
    final scope = sceneIds == null
        ? ''
        : ' AND i.scene_id IN (${List.filled(sceneIds.length, '?').join(', ')})';
    final rows = await db.rawQuery(
      '''
      SELECT i.*, r.revision, r.content_json FROM prompt_items i
      JOIN prompt_revisions r ON r.item_id = i.id
      WHERE i.id = ? AND r.revision = ${revision == null ? 'i.latest_revision' : '?'}$scope
    ''',
      [id, ?revision, ...?sceneIds],
    );
    if (rows.isEmpty) throw _unavailable;
    return rows.single;
  }

  Map<String, dynamic> _item(Map<String, Object?> row) => {
    'id': row['id'],
    'sceneId': row['scene_id'],
    'kind': row['kind'],
    'revision': row['revision'],
    'archived': row['archived'] == 1,
    if (row['published_from_id'] != null)
      'publishedFrom': {
        'id': row['published_from_id'],
        'revision': row['published_from_revision'],
      },
    ..._json(row['content_json']),
  };

  Map<String, dynamic> _content(Map<String, dynamic> args, String kind) => {
    'name': _requiredText(args['name'], 'name'),
    'summary': _requiredText(args['summary'], 'summary'),
    'body': _requiredText(args['body'], 'body'),
    'tags': _strings(args['tags'], 'tags'),
    if (kind == 'role') ...{
      'duties': _strings(args['duties'], 'duties'),
      'deliverables': _strings(args['deliverables'], 'deliverables'),
      'capabilities': _strings(args['capabilities'], 'capabilities'),
    },
  };

  String? _sceneScope(Map<String, dynamic> args, PromptActor? actor) {
    final scene = args['sceneId'];
    if (actor != null) {
      if ((scene != null && scene != actor.sceneId) ||
          args.keys.any(
            (key) => [
              'sessionId',
              'memberId',
              'privateNotes',
              'commonNotes',
            ].contains(key),
          )) {
        throw _unavailable;
      }
      return actor.sceneId;
    }
    return scene == null ? null : _requiredText(scene, 'sceneId');
  }

  static Map<String, dynamic> _json(Object? value) =>
      jsonDecode(value as String) as Map<String, dynamic>;

  static String _kind(Object? kind) {
    if (kind == 'role' || kind == 'fragment') return kind as String;
    _invalid('kind 必须为 role 或 fragment。');
  }

  static String _requiredText(Object? value, String key) {
    if (value is String && value.trim().isNotEmpty) return value;
    _invalid('$key 必须为非空字符串。');
  }

  static String _optionalText(Object? value, String key) {
    if (value == null) return '';
    if (value is String) return value;
    _invalid('$key 必须为字符串。');
  }

  static List<String> _strings(Object? value, String key) {
    if (value == null) return [];
    if (value is List && value.every((item) => item is String)) {
      return value.cast<String>();
    }
    _invalid('$key 必须为字符串列表。');
  }

  static int _revision(Object? value) {
    if (value is int && value > 0) return value;
    _invalid('请指定正整数修订号。');
  }

  static Never _invalid(String message) =>
      throw PromptLibraryException('invalid', message);
}
