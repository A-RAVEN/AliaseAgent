import 'dart:async';

import 'package:sqflite_common/sqflite.dart';
import 'package:uuid/uuid.dart';

import '../models/message.dart';
import 'database_service.dart';
import 'group_task_store.dart';
import 'send_receipt.dart';

/// Lifetime of a Rust dispatch's public delivery. Private tool and thinking
/// rows continue through their existing repositories.
class GroupPublicationGuard {
  const GroupPublicationGuard({
    required this.groupId,
    required this.memberId,
    required this.prepare,
    required this.validate,
    required this.acknowledge,
  });

  static const zoneKey = #aliasGroupPublication;
  final String groupId;
  final String memberId;
  final Future<bool> Function() prepare;
  final Future<bool> Function(DatabaseExecutor txn) validate;
  final Future<void> Function(int? publicSeq) acknowledge;
}

class MessageRepository {
  static const _uuid = Uuid();

  Future<Message> insert({
    SendReceipt? receipt,
    required String sessionId,
    required String role,
    required String content,
    String? toolCallsJson,
    String? thinkingJson,
    String? displayPartsJson,
    int? tokenCount,
    int? outputTokenCount,
    List<String> attachments = const [],
    List<String> attachmentIds = const [],
    String? author,
    String visibility = Message.visibilityPublic,
  }) async {
    final db = await DatabaseService.database;
    final msg = Message(
      id: _uuid.v4(),
      sessionId: sessionId,
      role: role,
      content: content,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      displayPartsJson: displayPartsJson,
      tokenCount: tokenCount,
      outputTokenCount: outputTokenCount,
      createdAt: DateTime.now().millisecondsSinceEpoch,
      attachments: attachments,
      attachmentIds: attachmentIds,
      author: author,
      visibility: visibility,
    );
    // seq is the message's stable ordering key. Assign it from the SQLite
    // rowid (monotonic per insert, unique even under same-millisecond inserts)
    // so compaction tree spans are stable. Two-step: insert (seq NULL) then
    // set seq = rowid.
    final groupPublic = author != null && role == 'assistant' &&
        visibility == Message.visibilityPublic;
    final guard = groupPublic
        ? Zone.current[GroupPublicationGuard.zoneKey] as GroupPublicationGuard?
        : null;
    if (guard != null && (guard.groupId != sessionId || guard.memberId != author ||
        !await guard.prepare())) {
      throw StateError('Group publication lease is no longer current');
    }
    int? committedSeq;
    try {
      committedSeq = await db.transaction((txn) async {
        if (guard != null && !await guard.validate(txn)) {
          throw StateError('Group publication member or settings changed');
        }
        final seq = await txn.insert('messages', msg.toRow());
        await txn.update('messages', {'seq': seq},
            where: 'id = ?', whereArgs: [msg.id]);
        await receipt?.accept(txn, userSeq: seq);
        final task = GroupTaskStore.current;
        if (task != null && task.groupId == sessionId && groupPublic) {
          await task.linkPublicMessage(txn, seq);
        }
        return seq;
      });
    } finally {
      await guard?.acknowledge(committedSeq);
    }
    final rowId = committedSeq;
    final inserted = Message(
      id: msg.id,
      seq: rowId,
      sessionId: sessionId,
      role: role,
      content: content,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      displayPartsJson: displayPartsJson,
      tokenCount: tokenCount,
      outputTokenCount: outputTokenCount,
      createdAt: msg.createdAt,
      attachments: attachments,
      attachmentIds: attachmentIds,
      author: author,
      visibility: visibility,
    );
    return inserted;
  }

  Future<void> updateToolCalls(String id, String toolCallsJson) async {
    final db = await DatabaseService.database;
    await db.update(
      'messages',
      {'tool_calls': toolCallsJson},
      where: 'id = ?',
      whereArgs: [id],
    );
  }

  Future<List<Message>> queryBySession(String sessionId) async {
    final db = await DatabaseService.database;
    final rows = await db.query(
      'messages',
      where: 'session_id = ?',
      whereArgs: [sessionId],
      // seq is the deterministic tiebreaker when created_at collides
      // (same-millisecond tool-loop inserts).
      orderBy: 'created_at ASC, seq ASC',
    );
    return rows.map(Message.fromRow).toList();
  }

  /// 按 `seq` 区间读**原始行**（成员视图的增量装配入口，change `agent-group-chat`
  /// 任务 4.2 / design D9）。
  ///
  /// 只读 `seq > afterSeq` 的那一段，**不**提供"整条会话"的形态：成员装配不允许
  /// 退化成 `queryBySession` 全量载入（那条路径有专门的红靶用例）。
  Future<List<Map<String, dynamic>>> queryRawAfterSeq(
      String sessionId, int afterSeq) async {
    final db = await DatabaseService.database;
    return db.query(
      'messages',
      where: 'session_id = ? AND seq > ?',
      whereArgs: [sessionId, afterSeq],
      orderBy: 'seq ASC',
    );
  }

  /// 按 `seq` 闭区间读原始行（被成员摘要覆盖的区间"需要时按需读"）。
  Future<List<Map<String, dynamic>>> queryRawInRange(
      String sessionId, int minSeq, int maxSeq) async {
    final db = await DatabaseService.database;
    return db.query(
      'messages',
      where: 'session_id = ? AND seq >= ? AND seq <= ?',
      whereArgs: [sessionId, minSeq, maxSeq],
      orderBy: 'seq ASC',
    );
  }
}
