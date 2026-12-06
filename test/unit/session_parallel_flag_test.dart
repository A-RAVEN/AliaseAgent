// 群聊并行开关（`sessions.parallel_enabled`，schema v12→v13）的**模型 + 迁移**单测
// （change `group-parallel-reactions` 任务 1.1 / design D1；spec `session-persistence`）。
//
// 红先口径（实现前跑这条用例会红）：
//   - 迁移前 schema 是 12：`DatabaseService.openAt` 不会把 v12 库升到当前版本（14），
//     `PRAGMA table_info(sessions)` 里没有 `parallel_enabled`，旧组行读不到该列；
//   - 新建组默认开启：`SessionRepository.create(kind: group)` 的落库行没有该列 /
//     `serializeSession` 里没有 `parallelEnabled` 键。
//
// 隔离：数据库在临时目录（`DatabaseService.openAt`），绝不碰用户真实 `~/.aliasagent`。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_service.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 打印现场（TESTING.md §3.1：断言前先给出实际读数）。
void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 按 **v12**（`custom-workspace` 的终点）造一个旧库：两条会话（组 / 单聊）。
Future<void> _createV12Database(Directory dir) async {
  final db12 = await openDatabase(
    p.join(dir.path, 'aliasagent.db'),
    version: 12,
    onCreate: (db, version) async {
      await db.execute('''CREATE TABLE sessions (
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
        workspace TEXT)''');
      await db.execute('''CREATE TABLE messages (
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
        visibility TEXT NOT NULL DEFAULT 'public')''');
      await db.execute(
          'CREATE INDEX idx_messages_session ON messages(session_id)');
      await db.execute(
          'CREATE INDEX idx_messages_seq ON messages(session_id, seq)');
      await db.execute(
          'CREATE INDEX idx_sessions_updated ON sessions(updated_at DESC)');
    },
  );
  await db12.insert('sessions', {
    'id': 'v12-group',
    'title': '升级前的组',
    'agent_type': 'general',
    'created_at': 11,
    'updated_at': 22,
    'kind': 'group',
    'reactions_enabled': 1,
    'max_reaction_rounds': 6,
    'workspace': 'C:\\work\\old',
  });
  await db12.insert('sessions', {
    'id': 'v12-single',
    'title': '升级前的单聊',
    'agent_type': 'general',
    'created_at': 33,
    'updated_at': 44,
    'kind': 'single',
    'reactions_enabled': 0,
    'workspace': null,
  });
  await db12.close();
}

void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;

  setUp(() {
    tempDir = Directory.systemTemp.createTempSync('parallel_flag_');
  });

  tearDown(() async {
    await DatabaseService.close();
    if (tempDir.existsSync()) {
      try {
        tempDir.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('1.1 v12 库升级到当前版本：parallel_enabled 列就位、旧行回填 0、其它值不动、二次打开不重复迁移',
      () async {
    await _createV12Database(tempDir);

    // 前置事实：夹具真的是 v12 形状（没有 parallel_enabled），否则用例测的是别的东西。
    final probe = await openDatabase(p.join(tempDir.path, 'aliasagent.db'));
    final beforeCols = await probe.rawQuery('PRAGMA table_info(sessions)');
    final beforeNames = [for (final row in beforeCols) row['name']];
    final beforeVersion = await probe.getVersion();
    await probe.close();
    _obs('升级前 version / sessions 列', '$beforeVersion / $beforeNames');
    expect(beforeVersion, 12);
    expect(beforeNames, isNot(contains('parallel_enabled')),
        reason: '夹具必须是真实 v12 形状：sessions 没有 parallel_enabled 列');

    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final version = await db.getVersion();
    final cols = await db.rawQuery('PRAGMA table_info(sessions)');
    final names = [for (final row in cols) row['name']];
    final sessions = await db.query('sessions', orderBy: 'id');
    _obs('升级后 version', version);
    _obs('升级后 sessions 列', names);
    _obs('升级后会话行',
        sessions.map((row) => '${row['id']}: parallel=${row['parallel_enabled']} '
            'reactions=${row['reactions_enabled']} '
            'max=${row['max_reaction_rounds']} workspace=${row['workspace']}'));
    expect(version, 16,
        reason: 'schema 版本必须从 12 升到当前版本 16（v13 并行开关 + v14 群主列 + v15 external 线程状态）');
    expect(names, contains('parallel_enabled'));

    final column =
        cols.firstWhere((row) => row['name'] == 'parallel_enabled');
    expect(column['type'], 'INTEGER');
    expect(column['notnull'], 1, reason: 'NOT NULL（0 = 串行、1 = 并行）');
    expect('${column['dflt_value']}', '0');

    expect(sessions.length, 2, reason: '迁移不删行');
    final groupRow = sessions.firstWhere((row) => row['id'] == 'v12-group');
    final singleRow = sessions.firstWhere((row) => row['id'] == 'v12-single');
    expect(groupRow['parallel_enabled'], 0,
        reason: '既有组行必须回填 0（升级不改变旧组体验）');
    expect(singleRow['parallel_enabled'], 0,
        reason: '既有单聊行同样回填 0（列默认值，不影响单聊行为）');
    // 既有列的值原样保留。
    expect(groupRow['reactions_enabled'], 1);
    expect(groupRow['max_reaction_rounds'], 6);
    expect(groupRow['workspace'], 'C:\\work\\old');
    expect(singleRow['reactions_enabled'], 0);

    // 模型读出同一口径：旧组 false。
    expect(Session.fromRow(groupRow).parallelEnabled, isFalse);
    expect(serializeSession(Session.fromRow(groupRow))['parallelEnabled'],
        isFalse);

    // 二次打开：版本仍是当前版本（15）、不重复迁移（重复 ADD COLUMN 会抛 duplicate column）、
    // 行数与值都不变。
    await DatabaseService.close();
    await DatabaseService.openAt(tempDir.path);
    final reopened = await DatabaseService.database;
    final reopenedVersion = await reopened.getVersion();
    final reopenedRows = await reopened.query('sessions', orderBy: 'id');
    _obs('二次打开 version / 行数',
        '$reopenedVersion / ${reopenedRows.length}');
    expect(reopenedVersion, 16);
    expect(reopenedRows.length, 2);
    expect(
        reopenedRows.firstWhere((row) => row['id'] == 'v12-group')
            ['parallel_enabled'],
        0);
  });

  test('1.1 新建组默认开启（落库 1、序列化 true）；显式 false 落 0', () async {
    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final repo = SessionRepository();

    final created = await repo.create(title: '新组', kind: Session.kindGroup);
    final row = (await db.query('sessions',
            where: 'id = ?', whereArgs: [created.id]))
        .first;
    final serialized = serializeSession(created);
    _obs('新建组模型 / 行 / JSON',
        '${created.parallelEnabled} / ${row['parallel_enabled']} / '
            '${serialized['parallelEnabled']}');
    expect(created.parallelEnabled, isTrue, reason: '新建组默认开启');
    expect(row['parallel_enabled'], 1, reason: '新建组代码路径显式写 1');
    expect(serialized['parallelEnabled'], isTrue,
        reason: 'group.list / session.list 的 JSON 必须带 parallelEnabled=true');

    final quiet = await repo.create(
        title: '显式串行组', kind: Session.kindGroup, parallelEnabled: false);
    final quietRow = (await db.query('sessions',
            where: 'id = ?', whereArgs: [quiet.id]))
        .first;
    _obs('显式 false 组', '${quiet.parallelEnabled} / ${quietRow['parallel_enabled']}');
    expect(quiet.parallelEnabled, isFalse);
    expect(quietRow['parallel_enabled'], 0);
  });

  test('1.2 group.chain 序列化带 runningMemberIds（复数数组；空链为空数组）', () {
    final running = GroupChainSnapshot(
      groupId: 'g',
      status: 'running',
      rounds: 2,
      steps: const [],
      triggerSeq: 7,
      runningMemberIds: const ['m-1', 'm-2'],
    );
    final idle = GroupChainSnapshot(
      groupId: 'g',
      status: 'idle',
      rounds: 0,
      steps: const [],
    );
    _obs('running JSON', running.toJson()['runningMemberIds']);
    _obs('idle JSON', idle.toJson()['runningMemberIds']);
    expect(running.toJson()['runningMemberIds'], ['m-1', 'm-2']);
    expect(idle.toJson()['runningMemberIds'], isEmpty,
        reason: '无在途成员时必须是空数组（不是 null）');
  });

  test('1.1 旧行缺列（未迁移夹具）按 false 解释：不把旧行为变成并行', () async {
    // 手工行（缺 parallel_enabled 键）= 未迁移旧库 / 手工夹具的形状。
    final legacy = Session.fromRow({
      'id': 'legacy',
      'title': '老组',
      'agent_type': 'general',
      'created_at': 1,
      'updated_at': 2,
      'kind': 'group',
      'reactions_enabled': 0,
    });
    _obs('缺列行的 parallelEnabled / JSON',
        '${legacy.parallelEnabled} / ${serializeSession(legacy)['parallelEnabled']}');
    expect(legacy.parallelEnabled, isFalse,
        reason: '缺列按 false（旧点名/串行行为），不是新默认 true');
    expect(serializeSession(legacy)['parallelEnabled'], isFalse);
    expect(legacy.copyWith(parallelEnabled: true).parallelEnabled, isTrue);
  });
}
