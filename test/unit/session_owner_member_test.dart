// 群主列（`sessions.owner_member_id`，schema v13→v14）的**模型 + 迁移 + 原子写入**单测
// （change `group-smart-routing` 任务 1.1 / 1.2；spec `session-persistence` /
// `agent-group-chat` 的「群主与发言路由」D1）。
//
// 红先口径（实现前跑这条用例会红）：
//   - 迁移前 schema 是 13：`DatabaseService.openAt` 不会把 v13 库升到 14，
//     `PRAGMA table_info(sessions)` 里没有 `owner_member_id`；
//   - `Session` 没有 `ownerMemberId`、`serializeSession` 里没有 `ownerMemberId` 键；
//   - `SessionRepository` 没有 `updateOwnerMember`（原子条件写入）。
//
// 隔离：数据库在临时目录（`DatabaseService.openAt`），绝不碰用户真实 `~/.aliasagent`。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 打印现场（TESTING.md §3.1：断言前先给出实际读数）。
void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[OBS] $label: $value');
}

/// 按 **v13**（`group-parallel-reactions` 的终点）造一个旧库：一个组 + 一个单聊 +
/// 一条未移除成员（群主校验/原子写入要用真实 `group_members` 行）。
Future<void> _createV13Database(Directory dir) async {
  final db13 = await openDatabase(
    p.join(dir.path, 'aliasagent.db'),
    version: 13,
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
        workspace TEXT,
        parallel_enabled INTEGER NOT NULL DEFAULT 0)''');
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
      await db.execute('''CREATE TABLE group_members (
        id TEXT PRIMARY KEY,
        group_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        template_name TEXT NOT NULL,
        overrides_json TEXT,
        removed_at INTEGER,
        created_at INTEGER NOT NULL)''');
      await db.execute(
          'CREATE UNIQUE INDEX idx_group_members_active_name '
          'ON group_members(group_session_id, name) WHERE removed_at IS NULL');
    },
  );
  await db13.insert('sessions', {
    'id': 'v13-group',
    'title': '升级前的组',
    'agent_type': 'general',
    'created_at': 11,
    'updated_at': 22,
    'kind': 'group',
    'reactions_enabled': 1,
    'max_reaction_rounds': 6,
    'workspace': 'C:\\work\\old',
    'parallel_enabled': 1,
  });
  await db13.insert('sessions', {
    'id': 'v13-single',
    'title': '升级前的单聊',
    'agent_type': 'general',
    'created_at': 33,
    'updated_at': 44,
    'kind': 'single',
    'reactions_enabled': 0,
    'parallel_enabled': 0,
  });
  await db13.insert('group_members', {
    'id': 'm-old',
    'group_session_id': 'v13-group',
    'name': '甲',
    'template_name': 'general',
    'created_at': 1,
  });
  await db13.close();
}

void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;

  setUp(() {
    tempDir = Directory.systemTemp.createTempSync('owner_member_');
  });

  tearDown(() async {
    await DatabaseService.close();
    if (tempDir.existsSync()) {
      try {
        tempDir.deleteSync(recursive: true);
      } catch (_) {}
    }
  });

  test('1.1 v13 库升级到 v14：owner_member_id 可空列就位、旧行 NULL、其它值不动、二次打开不重复迁移',
      () async {
    await _createV13Database(tempDir);

    // 前置事实：夹具真的是 v13 形状（没有 owner_member_id），否则用例测的是别的东西。
    final probe = await openDatabase(p.join(tempDir.path, 'aliasagent.db'));
    final beforeCols = await probe.rawQuery('PRAGMA table_info(sessions)');
    final beforeNames = [for (final row in beforeCols) row['name']];
    final beforeVersion = await probe.getVersion();
    await probe.close();
    _obs('升级前 version / sessions 列', '$beforeVersion / $beforeNames');
    expect(beforeVersion, 13);
    expect(beforeNames, isNot(contains('owner_member_id')),
        reason: '夹具必须是真实 v13 形状：sessions 没有 owner_member_id 列');

    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final version = await db.getVersion();
    final cols = await db.rawQuery('PRAGMA table_info(sessions)');
    final names = [for (final row in cols) row['name']];
    final sessions = await db.query('sessions', orderBy: 'id');
    _obs('升级后 version', version);
    _obs('升级后 sessions 列', names);
    _obs(
        '升级后会话行',
        sessions.map((row) =>
            '${row['id']}: owner=${row['owner_member_id']} '
            'parallel=${row['parallel_enabled']} '
            'reactions=${row['reactions_enabled']} '
            'max=${row['max_reaction_rounds']} workspace=${row['workspace']}'));
    expect(version, 15,
        reason: 'schema 版本必须从 13 升到 15（v14 群主列 + v15 四列 external 线程状态）');
    expect(names, contains('owner_member_id'));

    final column = cols.firstWhere((row) => row['name'] == 'owner_member_id');
    expect(column['type'], 'TEXT');
    expect(column['notnull'], 0, reason: '可空列：NULL = 无群主');
    expect(column['dflt_value'], isNull, reason: '不加默认值（NULL 就是语义）');

    expect(sessions.length, 2, reason: '迁移不删行');
    final groupRow = sessions.firstWhere((row) => row['id'] == 'v13-group');
    final singleRow = sessions.firstWhere((row) => row['id'] == 'v13-single');
    expect(groupRow['owner_member_id'], isNull, reason: '既有组行不回填（NULL = 无群主）');
    expect(singleRow['owner_member_id'], isNull);
    // 既有列的值原样保留。
    expect(groupRow['reactions_enabled'], 1);
    expect(groupRow['max_reaction_rounds'], 6);
    expect(groupRow['workspace'], 'C:\\work\\old');
    expect(groupRow['parallel_enabled'], 1);
    expect(singleRow['reactions_enabled'], 0);

    // 模型读出同一口径：旧组无群主。
    expect(Session.fromRow(groupRow).ownerMemberId, isNull);
    expect(serializeSession(Session.fromRow(groupRow))['ownerMemberId'], isNull,
        reason: 'group.list / session.list 的 JSON 必须带 ownerMemberId=null');

    // 二次打开：版本仍是 15、不重复迁移（重复 ADD COLUMN 会抛 duplicate column）。
    await DatabaseService.close();
    await DatabaseService.openAt(tempDir.path);
    final reopened = await DatabaseService.database;
    final reopenedVersion = await reopened.getVersion();
    final reopenedRows = await reopened.query('sessions', orderBy: 'id');
    _obs('二次打开 version / 行数', '$reopenedVersion / ${reopenedRows.length}');
    expect(reopenedVersion, 15);
    expect(reopenedRows.length, 2);
    expect(
        reopenedRows.firstWhere((row) => row['id'] == 'v13-group')
            ['owner_member_id'],
        isNull);
  });

  test('1.1 新建组默认无群主（落库 NULL、序列化 null）；模型往返一致', () async {
    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final repo = SessionRepository();

    final created = await repo.create(title: '新组', kind: Session.kindGroup);
    final row = (await db.query('sessions',
            where: 'id = ?', whereArgs: [created.id]))
        .first;
    final serialized = serializeSession(created);
    _obs('新建组模型 / 行 / JSON',
        '${created.ownerMemberId} / ${row['owner_member_id']} / '
            '${serialized['ownerMemberId']}');
    expect(created.ownerMemberId, isNull, reason: '新建组默认无群主（opt-in）');
    expect(row['owner_member_id'], isNull, reason: '落库是 NULL，不是空串');
    expect(serialized['ownerMemberId'], isNull,
        reason: '无群主时 JSON 必须如实写 null（不是缺键）');

    // 缺列（未迁移夹具 / 手工行）⇒ null，不炸、不猜一个群主。
    final legacy = Session.fromRow({
      'id': 'legacy',
      'title': '老组',
      'agent_type': 'general',
      'created_at': 1,
      'updated_at': 2,
      'kind': 'group',
      'reactions_enabled': 0,
    });
    _obs('缺列行的 ownerMemberId', legacy.ownerMemberId);
    expect(legacy.ownerMemberId, isNull);

    // copyWith：设置 / 清除两态。
    final withOwner = created.copyWith(ownerMemberId: 'm-old');
    _obs('copyWith 设置后 / 清除后',
        '${withOwner.ownerMemberId} / ${withOwner.copyWith(clearOwnerMemberId: true).ownerMemberId}');
    expect(withOwner.ownerMemberId, 'm-old');
    expect(withOwner.copyWith(clearOwnerMemberId: true).ownerMemberId, isNull);
  });

  test('1.2 原子条件写入：目标仍是未移除成员才写；已移除成员 ⇒ 0 行且值不变；显式 null 清空',
      () async {
    await DatabaseService.openAt(tempDir.path);
    final db = await DatabaseService.database;
    final repo = SessionRepository();

    final group = await repo.create(title: '组', kind: Session.kindGroup);
    await db.insert('group_members', {
      'id': 'm-live',
      'group_session_id': group.id,
      'name': '甲',
      'template_name': 'general',
      'created_at': 1,
    });
    await db.insert('group_members', {
      'id': 'm-gone',
      'group_session_id': group.id,
      'name': '乙',
      'template_name': 'general',
      'removed_at': 99,
      'created_at': 2,
    });

    final written = await repo.updateOwnerMember(group.id, 'm-live');
    final reread = await repo.get(group.id);
    _obs('写入未移除成员的行数 / 回读', '$written / ${reread!.ownerMemberId}');
    expect(written, 1, reason: '原子条件写入必须命中唯一一行');
    expect(reread.ownerMemberId, 'm-live');

    // 已移除成员：条件写不命中（0 行），库里的值保持不变（不产生悬空引用）。
    final rejected = await repo.updateOwnerMember(group.id, 'm-gone');
    final afterRejected = await repo.get(group.id);
    _obs('写入已移除成员的行数 / 回读',
        '$rejected / ${afterRejected!.ownerMemberId}');
    expect(rejected, 0, reason: '已移除成员不能被写成群主（WHERE EXISTS 不命中）');
    expect(afterRejected.ownerMemberId, 'm-live', reason: '被拒绝的写入不得改动既有值');

    // 不是本组成员的 id 同样不命中。
    final foreign = await repo.updateOwnerMember(group.id, 'm-foreign');
    expect(foreign, 0);

    // 显式 null = 取消群主。
    final cleared = await repo.updateOwnerMember(group.id, null);
    final afterClear = await repo.get(group.id);
    _obs('取消群主的行数 / 回读', '$cleared / ${afterClear!.ownerMemberId}');
    expect(cleared, 1);
    expect(afterClear.ownerMemberId, isNull);
  });
}
