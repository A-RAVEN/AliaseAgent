import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/group_member.dart';
import 'package:alias_agent/models/session.dart';

/// `Session` / `GroupMember` 的外部线程字段（change `add-external-harness-agent` 任务 2.2）。
///
/// 四列可空：`external_thread_id`（外部 harness 的 native thread）+ `external_last_seq`
/// （增量投递水位）。`fromRow` 在缺列（旧库 / 手工夹具）时读 null，`toRow` 写出，
/// `copyWith` 支持显式清空（重建实例 ⇒ 新 thread + bootstrap）。
void main() {
  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Map<String, dynamic> sessionRow({
    Object? threadId = 'thr-1',
    Object? lastSeq = 42,
  }) =>
      <String, dynamic>{
        'id': 's-1',
        'title': '会话',
        'agent_type': 'general',
        'created_at': 1,
        'updated_at': 2,
        'kind': 'single',
        if (threadId != _absent) 'external_thread_id': threadId,
        if (lastSeq != _absent) 'external_last_seq': lastSeq,
      };

  Map<String, dynamic> memberRow({
    Object? threadId = 'thr-m',
    Object? lastSeq = 7,
  }) =>
      <String, dynamic>{
        'id': 'm-1',
        'group_session_id': 'g-1',
        'name': '甲',
        'template_name': 'general',
        'created_at': 1,
        if (threadId != _absent) 'external_thread_id': threadId,
        if (lastSeq != _absent) 'external_last_seq': lastSeq,
      };

  group('Session 外部线程字段', () {
    test('fromRow 读出、toRow 写出（键名即数据库列名）', () {
      final session = Session.fromRow(sessionRow());
      obs('读出：thread=${session.externalThreadId} seq=${session.externalLastSeq}');
      expect(session.externalThreadId, 'thr-1');
      expect(session.externalLastSeq, 42);

      final row = session.toRow();
      obs('toRow 的外部字段=${row['external_thread_id']}/${row['external_last_seq']}');
      expect(row['external_thread_id'], 'thr-1');
      expect(row['external_last_seq'], 42);
    });

    test('缺列（旧库 / 手工夹具）读作 null，不抛错', () {
      final session = Session.fromRow(
          sessionRow(threadId: _absent, lastSeq: _absent));
      obs('缺列 ⇒ thread=${session.externalThreadId} seq=${session.externalLastSeq}');
      expect(session.externalThreadId, isNull);
      expect(session.externalLastSeq, isNull);
      final row = session.toRow();
      expect(row.containsKey('external_thread_id'), isTrue);
      expect(row['external_thread_id'], isNull);
      expect(row['external_last_seq'], isNull);
    });

    test('列存在但为 NULL：读作 null（未启动过 / 内置）', () {
      final session = Session.fromRow(sessionRow(threadId: null, lastSeq: null));
      obs('NULL ⇒ thread=${session.externalThreadId} seq=${session.externalLastSeq}');
      expect(session.externalThreadId, isNull);
      expect(session.externalLastSeq, isNull);
    });

    test('copyWith 设置与显式清空（两个字段各自可清）', () {
      final base = Session.fromRow(sessionRow());
      final updated = base.copyWith(
        externalThreadId: 'thr-2',
        externalLastSeq: 99,
      );
      obs('设置后：${updated.externalThreadId}/${updated.externalLastSeq}；'
          '原对象=${base.externalThreadId}/${base.externalLastSeq}');
      expect(updated.externalThreadId, 'thr-2');
      expect(updated.externalLastSeq, 99);
      expect(base.externalThreadId, 'thr-1', reason: 'copyWith 不改原对象');

      final cleared = updated.copyWith(
        clearExternalThreadId: true,
        clearExternalLastSeq: true,
      );
      obs('清空后：thread=${cleared.externalThreadId} seq=${cleared.externalLastSeq}');
      expect(cleared.externalThreadId, isNull);
      expect(cleared.externalLastSeq, isNull);
      expect(cleared.toRow()['external_thread_id'], isNull);
    });
  });

  group('GroupMember 外部线程字段', () {
    test('fromRow 读出、toRow 写出', () {
      final member = GroupMember.fromRow(memberRow());
      obs('读出：thread=${member.externalThreadId} seq=${member.externalLastSeq}');
      expect(member.externalThreadId, 'thr-m');
      expect(member.externalLastSeq, 7);
      final row = member.toRow();
      expect(row['external_thread_id'], 'thr-m');
      expect(row['external_last_seq'], 7);
    });

    test('缺列 / NULL 读作 null；copyWith 设置与清空', () {
      final missing = GroupMember.fromRow(
          memberRow(threadId: _absent, lastSeq: _absent));
      final nullRow =
          GroupMember.fromRow(memberRow(threadId: null, lastSeq: null));
      obs('缺列=${missing.externalThreadId}/${missing.externalLastSeq} '
          'NULL=${nullRow.externalThreadId}/${nullRow.externalLastSeq}');
      expect(missing.externalThreadId, isNull);
      expect(missing.externalLastSeq, isNull);
      expect(nullRow.externalThreadId, isNull);
      expect(nullRow.externalLastSeq, isNull);

      final set = nullRow.copyWith(
          externalThreadId: 'thr-new', externalLastSeq: 5);
      expect(set.externalThreadId, 'thr-new');
      expect(set.externalLastSeq, 5);
      final cleared = set.copyWith(
          clearExternalThreadId: true, clearExternalLastSeq: true);
      obs('设置后清空：${cleared.externalThreadId}/${cleared.externalLastSeq}');
      expect(cleared.externalThreadId, isNull);
      expect(cleared.externalLastSeq, isNull);
      // 其它字段不受影响。
      expect(cleared.id, 'm-1');
      expect(cleared.name, '甲');
      expect(cleared.templateName, 'general');
    });
  });
}

/// 哨兵：表示"这一列根本不在 row 里"（与显式 null 区分）。
const Object _absent = Object();
