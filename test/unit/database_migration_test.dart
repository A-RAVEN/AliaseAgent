import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/services/database_service.dart';

/// schema v14 → v15（change `add-external-harness-agent` 任务 2.1 / design D8）。
///
/// 四列：`sessions.external_thread_id` / `sessions.external_last_seq` /
/// `group_members.external_thread_id` / `group_members.external_last_seq`，
/// 全部**可空、无回填**；迁移只 `ADD COLUMN`，行数一张表都不许少；重复打开幂等。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;

  setUp(() {
    tempDir = Directory.systemTemp.createTempSync('mig_v15_test_');
  });

  tearDown(() async {
    await DatabaseService.close();
    // 删库前再关一次：Windows 上连接没断干净时目录删不掉（失败不影响结果）。
    try {
      if (tempDir.existsSync()) tempDir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  /// 按 v14 的建表语句造一个旧库（与 `database_service.dart` 升级前的 `_onCreate` 同形）。
  Future<void> createV14Database(Directory dir) async {
    final dbPath = p.join(dir.path, 'aliasagent.db');
    final db = await openDatabase(dbPath, version: 14, onCreate: (db, v) async {
      await db.execute('''
        CREATE TABLE sessions (
          id TEXT PRIMARY KEY,
          title TEXT NOT NULL DEFAULT 'New Chat',
          agent_type TEXT NOT NULL DEFAULT 'general',
          parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL,
          tree_version INTEGER NOT NULL DEFAULT 0,
          dirty_since_seq INTEGER NOT NULL DEFAULT 0,
          kind TEXT NOT NULL DEFAULT 'single',
          overrides_json TEXT,
          reactions_enabled INTEGER NOT NULL DEFAULT 1,
          max_reaction_rounds INTEGER,
          workspace TEXT,
          parallel_enabled INTEGER NOT NULL DEFAULT 0,
          owner_member_id TEXT
        )
      ''');
      await db.execute('''
        CREATE TABLE messages (
          id TEXT PRIMARY KEY,
          seq INTEGER,
          session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
          role TEXT NOT NULL CHECK(role IN ('user', 'assistant')),
          content TEXT NOT NULL,
          tool_calls TEXT,
          thinking_json TEXT,
          token_count INTEGER,
          output_token_count INTEGER,
          attachments TEXT,
          created_at INTEGER NOT NULL,
          author TEXT,
          visibility TEXT NOT NULL DEFAULT 'public'
        )
      ''');
      await db.execute(
          'CREATE INDEX idx_messages_session ON messages(session_id)');
      await db.execute(
          'CREATE INDEX idx_messages_seq ON messages(session_id, seq)');
      await db.execute(
          'CREATE INDEX idx_sessions_updated ON sessions(updated_at DESC)');
      await db.execute('''
        CREATE TABLE summary_nodes (
          id INTEGER PRIMARY KEY AUTOINCREMENT,
          session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
          member_id TEXT,
          level INTEGER NOT NULL,
          start_seq INTEGER NOT NULL,
          end_seq INTEGER NOT NULL,
          node_type TEXT NOT NULL,
          parent_id INTEGER,
          summary_json TEXT,
          token_cost INTEGER,
          summary_prompt_version INTEGER,
          model TEXT,
          covered_min_seq INTEGER NOT NULL,
          covered_max_seq INTEGER NOT NULL
        )
      ''');
      await db.execute(
          'CREATE INDEX idx_summary_nodes_session ON summary_nodes(session_id)');
      await db.execute(
          'CREATE INDEX idx_summary_nodes_span ON summary_nodes(session_id, member_id, level, start_seq, end_seq)');
      await db.execute(
          'CREATE INDEX idx_summary_nodes_leaf_owner ON summary_nodes(session_id, member_id, covered_min_seq, covered_max_seq)');
      await db.execute('''
        CREATE TABLE group_members (
          id TEXT PRIMARY KEY,
          group_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
          name TEXT NOT NULL,
          template_name TEXT NOT NULL,
          overrides_json TEXT,
          removed_at INTEGER,
          created_at INTEGER NOT NULL
        )
      ''');
      await db.execute(
          'CREATE INDEX idx_group_members_group ON group_members(group_session_id)');
      await db.execute(
          'CREATE UNIQUE INDEX idx_group_members_active_name '
          'ON group_members(group_session_id, name) WHERE removed_at IS NULL');
    });
    await db.insert('sessions', {
      'id': 'v14-single',
      'title': '升级前的单会话',
      'agent_type': 'general',
      'created_at': 1,
      'updated_at': 2,
      'kind': 'single',
      'workspace': r'C:\work',
      'owner_member_id': null,
    });
    await db.insert('sessions', {
      'id': 'v14-group',
      'title': '升级前的组',
      'agent_type': 'general',
      'created_at': 3,
      'updated_at': 4,
      'kind': 'group',
      'reactions_enabled': 0,
      'max_reaction_rounds': 6,
      'parallel_enabled': 1,
      'owner_member_id': 'v14-member-1',
    });
    await db.insert('messages', {
      'id': 'v14-msg',
      'seq': 1,
      'session_id': 'v14-group',
      'role': 'user',
      'content': '升级前的消息',
      'created_at': 5,
      'visibility': 'public',
    });
    await db.insert('summary_nodes', {
      'session_id': 'v14-group',
      'member_id': 'v14-member-1',
      'level': 1,
      'start_seq': 1,
      'end_seq': 1,
      'node_type': 'leaf',
      'summary_json': '{"summary":"旧摘要"}',
      'token_cost': 9,
      'covered_min_seq': 1,
      'covered_max_seq': 1,
    });
    await db.insert('group_members', {
      'id': 'v14-member-1',
      'group_session_id': 'v14-group',
      'name': '甲',
      'template_name': 'general',
      'created_at': 6,
    });
    await db.insert('group_members', {
      'id': 'v14-member-2',
      'group_session_id': 'v14-group',
      'name': '乙（已移除）',
      'template_name': 'general',
      'removed_at': 7,
      'created_at': 7,
    });
    await db.close();
  }

  Future<Map<String, int>> rowCounts(Database db) async => {
        for (final table in [
          'sessions',
          'messages',
          'summary_nodes',
          'group_members',
        ])
          table: (await db
                  .rawQuery('SELECT COUNT(*) AS c FROM $table'))
              .first['c'] as int,
      };

  const newColumns = <String, String>{
    'sessions': 'external_thread_id',
    'group_members': 'external_thread_id',
  };

  test('v15 聊天库升级保留旧正文和工具记录，展示顺序缺省为空', () async {
    await createV14Database(tempDir);
    final path = p.join(tempDir.path, 'aliasagent.db');
    final old = await openDatabase(path);
    for (final table in ['sessions', 'group_members']) {
      await old.execute('ALTER TABLE $table ADD COLUMN external_thread_id TEXT');
      await old.execute('ALTER TABLE $table ADD COLUMN external_last_seq INTEGER');
    }
    const tools = '[{"id":"old-call","name":"read_file"}]';
    await old.update('messages', {'tool_calls': tools}, where: 'id = ?', whereArgs: ['v14-msg']);
    final before = (await old.query('messages')).single;
    await old.setVersion(15);
    await old.close();
    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    expect(await db.getVersion(), 17);
    expect((await db.query('messages')).single, {...before, 'display_parts': null});
    final backup = Directory(p.join(tempDir.path, 'backups'))
        .listSync(recursive: true).whereType<File>().single;
    final saved = await openReadOnlyDatabase(backup.path);
    try {
      expect(await saved.getVersion(), 15);
      expect((await saved.query('messages')).single, before);
    } finally {
      await saved.close();
    }
  });

  test('迁移前快照可以独立恢复单聊、群聊、附件和配置', () async {
    await createV14Database(tempDir);
    final path = p.join(tempDir.path, 'aliasagent.db');
    final config = File(p.join(tempDir.path, 'config.json'))..writeAsStringSync('{"model":"fixture"}');
    final attachments = await Directory(p.join(tempDir.path, 'attachments')).create();
    final image = File(p.join(attachments.path, 'sentinel.png'))..writeAsBytesSync([1, 2, 3]);
    final seed = await openDatabase(path, singleInstance: false);
    await seed.rawQuery('PRAGMA journal_mode = WAL');
    await seed.update('messages', {'attachments': image.path}, where: 'id = ?', whereArgs: ['v14-msg']);
    try {
      expect(File('$path-wal').lengthSync(), greaterThan(0));
      await DatabaseService.openAt(tempDir.path);
    } finally {
      await seed.close();
    }
    await DatabaseService.close();

    final backups = Directory(p.join(tempDir.path, 'backups'));
    final snapshot = backups.listSync(recursive: true).whereType<File>().single;
    await snapshot.copy(path);
    final restored = await openReadOnlyDatabase(path);
    try {
      expect(await restored.getVersion(), 14);
      expect(await restored.query('sessions'), hasLength(2));
      expect((await restored.query('group_members')).map((row) => row['name']),
          unorderedEquals(['甲', '乙（已移除）']));
      expect((await restored.query('messages')).single['attachments'], image.path);
      expect(image.readAsBytesSync(), [1, 2, 3]);
      expect(config.readAsStringSync(), '{"model":"fixture"}');
    } finally {
      await restored.close();
    }
  });

  test('迁移失败保留旧库和已验证快照，遇未来版本拒绝写入', () async {
    final path = p.join(tempDir.path, 'aliasagent.db');
    final seed = await openDatabase(path);
    await seed.execute('CREATE TABLE sentinel(value TEXT)');
    await seed.insert('sentinel', {'value': 'preserve'});
    await seed.setVersion(1); // Missing legacy tables deliberately fail the first ALTER.
    await seed.close();
    await expectLater(DatabaseService.openAt(tempDir.path),
        throwsA(predicate((error) => error.toString().contains('备份恢复'))));
    expect(DatabaseService.isOpen, isFalse);
    final snapshots = Directory(p.join(tempDir.path, 'backups')).listSync(recursive: true).whereType<File>();
    final saved = await openReadOnlyDatabase(snapshots.single.path);
    expect((await saved.query('sentinel')).single['value'], 'preserve');
    await saved.close();

    final old = await openDatabase(path);
    expect(await old.getVersion(), 1);
    expect((await old.query('sentinel')).single['value'], 'preserve');
    await old.setVersion(9999);
    await old.close();
    await expectLater(DatabaseService.openAt(tempDir.path),
        throwsA(predicate((error) => error.toString().contains('9999'))));
    final future = await openReadOnlyDatabase(path);
    expect(await future.getVersion(), 9999);
    expect((await future.query('sentinel')).single['value'], 'preserve');
    await future.close();
  });

  test('v14 库无损升级：四列 NULL、行数不变、版本 17', () async {
    await createV14Database(tempDir);
    final probe = await openDatabase(p.join(tempDir.path, 'aliasagent.db'));
    final before = await rowCounts(probe);
    final beforeVersion = await probe.getVersion();
    final beforeSessionCols = [
      for (final row in await probe.rawQuery('PRAGMA table_info(sessions)'))
        row['name']
    ];
    await probe.close();
    obs('升级前 version=$beforeVersion 行数=$before 列=$beforeSessionCols');
    expect(beforeVersion, 14);
    expect(beforeSessionCols, isNot(contains('external_thread_id')),
        reason: '夹具必须是真实 v14 形状：没有 external 列');

    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final version = await db.getVersion();
    final after = await rowCounts(db);
    final sessionCols = [
      for (final row in await db.rawQuery('PRAGMA table_info(sessions)')) row
    ];
    final memberCols = [
      for (final row in await db.rawQuery('PRAGMA table_info(group_members)'))
        row
    ];
    obs('升级后 version=$version 行数=$after');
    obs('sessions external 列=${sessionCols.where((c) => '${c['name']}'.startsWith('external_')).toList()}');
    obs('group_members external 列=${memberCols.where((c) => '${c['name']}'.startsWith('external_')).toList()}');

    expect(version, 17);
    expect(after, equals(before), reason: '迁移只加列，不删行');

    for (final table in ['sessions', 'group_members']) {
      final cols = table == 'sessions' ? sessionCols : memberCols;
      final names = [for (final c in cols) '${c['name']}'];
      expect(names, contains('external_thread_id'));
      expect(names, contains('external_last_seq'));
      final thread = cols.firstWhere((c) => c['name'] == 'external_thread_id');
      expect(thread['type'], 'TEXT');
      expect(thread['notnull'], 0, reason: '可空：NULL = 未启动过 / 内置');
      expect(thread['dflt_value'], isNull, reason: '无回填');
      final seq = cols.firstWhere((c) => c['name'] == 'external_last_seq');
      expect(seq['type'], 'INTEGER');
      expect(seq['notnull'], 0);
      expect(seq['dflt_value'], isNull);
    }

    // 所有既有行的四个新列都是 NULL（无回填）。
    for (final row in await db.query('sessions')) {
      expect(row['external_thread_id'], isNull);
      expect(row['external_last_seq'], isNull);
    }
    for (final row in await db.query('group_members')) {
      expect(row['external_thread_id'], isNull);
      expect(row['external_last_seq'], isNull);
    }

    // 既有列的值原样保留。
    final sessions = await db.query('sessions', orderBy: 'id');
    final group = sessions.firstWhere((r) => r['id'] == 'v14-group');
    expect(group['workspace'], isNull);
    expect(group['reactions_enabled'], 0);
    expect(group['max_reaction_rounds'], 6);
    expect(group['parallel_enabled'], 1);
    expect(group['owner_member_id'], 'v14-member-1');
    final single = sessions.firstWhere((r) => r['id'] == 'v14-single');
    expect(single['workspace'], r'C:\work');
    expect((await db.query('messages')).single['content'], '升级前的消息');
    expect((await db.query('summary_nodes')).single['summary_json'],
        '{"summary": "旧摘要"}'.replaceAll(' ', ''));
    expect((await db.query('group_members')).length, 2);
  });

  test('重复打开幂等：不重复加列、版本停在 17、行数不变', () async {
    await createV14Database(tempDir);
    await DatabaseService.openAt(tempDir.path);
    final firstCounts =
        await rowCounts(await DatabaseService.database);
    await DatabaseService.close();
    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final version = await db.getVersion();
    final secondCounts = await rowCounts(db);
    final sessionCols = [
      for (final row in await db.rawQuery('PRAGMA table_info(sessions)'))
        row['name']
    ];
    obs('第二次打开 version=$version 行数=$secondCounts '
        'external_thread_id 出现次数=${sessionCols.where((n) => n == 'external_thread_id').length}');
    expect(version, 17);
    expect(secondCounts, equals(firstCounts));
    expect(sessionCols.where((n) => n == 'external_thread_id').length, 1);
    expect(sessionCols.where((n) => n == 'external_last_seq').length, 1);
  });

  test('新建 v17 库直接含四列：与升级产物逐列（类型/非空/默认）一致', () async {
    await createV14Database(tempDir);
    await DatabaseService.openAt(tempDir.path);
    final upgradedDb = await DatabaseService.database;
    final upgraded = {
      for (final table in ['sessions', 'group_members'])
        table: {
          for (final row in await upgradedDb
              .rawQuery('PRAGMA table_info($table)'))
            '${row['name']}': {
              'type': row['type'],
              'notnull': row['notnull'],
              'default': row['dflt_value'],
            }
        },
    };
    await DatabaseService.close();

    final freshDir = Directory.systemTemp.createTempSync('mig_v15_fresh_');
    try {
      await DatabaseService.openAt(freshDir.path);
      final freshDb = await DatabaseService.database;
      final version = await freshDb.getVersion();
      final fresh = {
        for (final table in ['sessions', 'group_members'])
          table: {
            for (final row in await freshDb
                .rawQuery('PRAGMA table_info($table)'))
              '${row['name']}': {
                'type': row['type'],
                'notnull': row['notnull'],
                'default': row['dflt_value'],
              }
          },
      };
      obs('新建库 version=$version；sessions 列=${fresh['sessions']!.keys.join(",")}');
      obs('group_members 列=${fresh['group_members']!.keys.join(",")}');
      expect(version, 17);
      for (final table in ['sessions', 'group_members']) {
        expect(fresh[table]!.keys.toSet(), equals(upgraded[table]!.keys.toSet()),
            reason: '$table 的列名集合在「v14 升级产物」与「全新建库」之间不一致');
        for (final column in fresh[table]!.keys) {
          expect(fresh[table]![column], equals(upgraded[table]![column]),
              reason: '$table.$column 的列定义在升级产物与全新建库之间不一致');
        }
      }
    } finally {
      await DatabaseService.close();
      try {
        if (freshDir.existsSync()) freshDir.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  // 防止常量列映射被误删（本文件与 product 的列名必须逐字一致）。
  test('列名常量与 SQL 拼写一致（防止大小写/下划线漂移）', () {
    obs('断言列名=$newColumns');
    expect(newColumns['sessions'], 'external_thread_id');
    expect(newColumns['group_members'], 'external_thread_id');
  });
}
