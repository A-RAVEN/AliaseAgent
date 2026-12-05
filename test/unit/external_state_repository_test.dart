import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/external/external_thread_state.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

/// 外部线程状态的原地写入口（change `add-external-harness-agent` 任务 2.3 / design D8）。
///
/// 两个仓储各提供一条写入口：写 `external_thread_id` + `external_last_seq`，
/// **核对恰好一行**；0 行（行不存在 / 已删除）显式失败，不静默 no-op。
void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;
  late SessionRepository sessions;
  late GroupMemberRepository members;

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('external_state_repo_');
    await DatabaseService.openAt(tempDir.path);
    sessions = SessionRepository();
    members = GroupMemberRepository();
  });

  tearDown(() async {
    await DatabaseService.close();
    try {
      if (tempDir.existsSync()) tempDir.deleteSync(recursive: true);
    } catch (_) {}
  });

  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  group('SessionRepository.updateExternalState', () {
    test('唯一行：写入后读回逐字相等，其它行不受影响', () async {
      final a = await sessions.create(title: 'A');
      final b = await sessions.create(title: 'B');
      await sessions.updateExternalState(a.id, threadId: 'thr_x', lastSeq: 42);
      final readA = await sessions.get(a.id);
      final readB = await sessions.get(b.id);
      obs('A ⇒ thread=${readA!.externalThreadId} seq=${readA.externalLastSeq}；'
          'B ⇒ thread=${readB!.externalThreadId} seq=${readB.externalLastSeq}');
      expect(readA.externalThreadId, 'thr_x');
      expect(readA.externalLastSeq, 42);
      expect(readB.externalThreadId, isNull, reason: '只更新目标行');
      expect(readB.externalLastSeq, isNull);
    });

    test('0 行（不存在的 id）显式失败，数据库不变', () async {
      final created = await sessions.create(title: '存在的会话');
      Object? error;
      try {
        await sessions.updateExternalState('ghost',
            threadId: 'thr_ghost', lastSeq: 1);
      } catch (e) {
        error = e;
      }
      obs('写不存在行 ⇒ $error');
      expect(error, isA<ExternalStateUpdateException>());
      expect('$error', contains('ghost'));
      expect('$error', contains('唯一'), reason: '错误必须说明没更新到唯一既有行');
      final unchanged = await sessions.get(created.id);
      expect(unchanged!.externalThreadId, isNull);
      expect(unchanged.externalLastSeq, isNull);
    });

    test('传 null / null = 清空两列（切模板 / 重建实例用）', () async {
      final a = await sessions.create(title: 'A');
      await sessions.updateExternalState(a.id, threadId: 'thr', lastSeq: 9);
      await sessions.updateExternalState(a.id, threadId: null, lastSeq: null);
      final reread = await sessions.get(a.id);
      obs('清空后 ⇒ thread=${reread!.externalThreadId} '
          'seq=${reread.externalLastSeq}');
      expect(reread.externalThreadId, isNull);
      expect(reread.externalLastSeq, isNull);
    });

    test('不碰 updated_at（它是会话活动时间，不是外部状态）', () async {
      final a = await sessions.create(title: 'A');
      await sessions.updateExternalState(a.id, threadId: 'thr', lastSeq: 1);
      final row = (await (await DatabaseService.database)
              .query('sessions', where: 'id = ?', whereArgs: [a.id]))
          .first;
      obs('updated_at=${row['updated_at']}（创建时 ${a.updatedAt}）');
      expect(row['updated_at'], a.updatedAt);
    });
  });

  group('GroupMemberRepository.updateExternalState', () {
    test('唯一行：写入后读回逐字相等，其它成员不受影响', () async {
      final group = await sessions.create(title: '组', kind: Session.kindGroup);
      final a = await members.add(
          groupId: group.id, name: '甲', templateName: 'general');
      final b = await members.add(
          groupId: group.id, name: '乙', templateName: 'general');
      await members.updateExternalState(a.id, threadId: 'thr_m', lastSeq: 7);
      final readA = await members.get(a.id);
      final readB = await members.get(b.id);
      obs('甲 ⇒ thread=${readA!.externalThreadId} seq=${readA.externalLastSeq}；'
          '乙 ⇒ thread=${readB!.externalThreadId} seq=${readB.externalLastSeq}');
      expect(readA.externalThreadId, 'thr_m');
      expect(readA.externalLastSeq, 7);
      expect(readB.externalThreadId, isNull);
      expect(readB.externalLastSeq, isNull);
    });

    test('0 行（不存在的成员 id）显式失败', () async {
      Object? error;
      try {
        await members.updateExternalState('ghost-member',
            threadId: 'thr', lastSeq: 2);
      } catch (e) {
        error = e;
      }
      obs('写不存在成员 ⇒ $error');
      expect(error, isA<ExternalStateUpdateException>());
      expect('$error', contains('ghost-member'));
      expect('$error', contains('唯一'));
    });

    test('清空两列（成员编辑重建实例用）', () async {
      final group = await sessions.create(title: '组', kind: Session.kindGroup);
      final a = await members.add(
          groupId: group.id, name: '甲', templateName: 'general');
      await members.updateExternalState(a.id, threadId: 'thr_m', lastSeq: 3);
      await members.updateExternalState(a.id, threadId: null, lastSeq: null);
      final reread = await members.get(a.id);
      obs('清空后 ⇒ thread=${reread!.externalThreadId} '
          'seq=${reread.externalLastSeq}');
      expect(reread.externalThreadId, isNull);
      expect(reread.externalLastSeq, isNull);
    });
  });
}
