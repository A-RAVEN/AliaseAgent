import 'dart:async';
import 'dart:convert';

import 'package:sqflite_common/sqflite.dart';

import '../models/message.dart';
import 'database_service.dart';
import 'group_activity_repository.dart';
import 'send_receipt.dart';

/// Persistent evidence for one tracked group request. Bodies and tool results
/// stay in their existing stores; only public row references are associated.
class GroupTaskStore {
  const GroupTaskStore(this.groupId, this.clientSendId);

  final String groupId;
  final String clientSendId;
  static const zoneKey = #aliasGroupTask;
  static GroupTaskStore? get current =>
      Zone.current[zoneKey] as GroupTaskStore?;
  static const _where = 'group_id = ? AND client_send_id = ?';
  List<String> get _key => [groupId, clientSendId];

  Future<void> setStatus(String status, {String? stopReason}) async {
    final db = await DatabaseService.database;
    await db.update(
      'group_tasks',
      {'status': status, 'stop_reason': stopReason},
      where: _where,
      whereArgs: _key,
    );
  }

  Future<void> _append(
    DatabaseExecutor txn,
    String kind, {
    String? ref,
    Map<String, dynamic>? detail,
  }) async {
    await txn.insert('group_task_evidence', {
      'group_id': groupId,
      'client_send_id': clientSendId,
      'kind': kind,
      'ref': ref,
      'detail': detail == null ? null : jsonEncode(detail),
    }, conflictAlgorithm: ConflictAlgorithm.ignore);
  }

  Future<void> linkTool(DatabaseExecutor txn, String activityId) =>
      _append(txn, 'toolSummaries', ref: activityId);

  Future<void> linkPublicMessage(DatabaseExecutor txn, int seq) =>
      _append(txn, 'publicMessages', ref: seq.toString());

  Future<void> step(Map<String, dynamic> step) async {
    final db = await DatabaseService.database;
    await db.transaction((txn) async {
      final detail = {
        for (final key in const [
          'memberId',
          'source',
          'status',
          'triggerSeq',
          'publicSeq',
          'stepId',
          'attemptId',
          'error',
          'reasonCode',
          'correctionsUsed',
        ])
          if (step.containsKey(key)) key: step[key],
      };
      await _append(
        txn,
        'steps',
        ref: step['attemptId'] as String?,
        detail: detail,
      );
      if (step['publicSeq'] case int seq) {
        await linkPublicMessage(txn, seq);
      }
    });
  }

  Future<void> route(Map<String, dynamic> route) async {
    final db = await DatabaseService.database;
    await _append(db, 'routingDecisions', detail: route);
  }

  Future<Map<String, dynamic>> get({
    int cursor = 0,
    int pageSize = 50,
    required GroupActivityRepository activities,
  }) async {
    final db = await DatabaseService.database;
    return db.transaction((txn) async {
      final receipts = await txn.query(
        'send_receipts',
        where: "session_id = ? AND client_send_id = ? AND kind = 'group'",
        whereArgs: _key,
      );
      final row = receipts.firstOrNull;
      final receipt = SendReceipt.describe(groupId, clientSendId, row);
      final task = (await txn.query(
        'group_tasks',
        where: _where,
        whereArgs: _key,
      )).firstOrNull;
      final result = <String, dynamic>{
        'groupId': groupId,
        'clientSendId': clientSendId,
        'userSeq': row?['user_seq'],
        'status':
            task?['status'] ??
            (row == null
                ? 'unknown'
                : row['status'] == 'interrupted'
                ? 'interrupted'
                : 'indeterminate'),
        'stopReason':
            task?['stop_reason'] ??
            (task == null && row != null
                ? (receipt['result']?['stopReason'] ?? row['status'])
                : null),
        'evidenceCompleteness': task != null
            ? 'complete'
            : row != null
            ? 'limited'
            : 'unknown',
        'receipt': receipt,
        'nextCursor': null,
        for (final key in [
          'steps',
          'routingDecisions',
          'publicMessages',
          'toolSummaries',
        ])
          key: <Map<String, dynamic>>[],
      };
      if (task == null) return result;
      final events = await txn.query(
        'group_task_evidence',
        where: '$_where AND id > ?',
        whereArgs: [..._key, cursor],
        orderBy: 'id ASC',
        limit: pageSize + 1,
      );
      for (final event in events.take(pageSize)) {
        final kind = event['kind'] as String;
        final ref = event['ref'];
        Map<String, dynamic>? value;
        if (kind == 'publicMessages') {
          final rows = await txn.query(
            'messages',
            where:
                "session_id = ? AND seq = ? AND visibility = 'public' AND role = 'assistant'",
            whereArgs: [groupId, ref],
          );
          if (rows.isNotEmpty) {
            final message = Message.fromRow(rows.single);
            value = {
              'id': message.id,
              'seq': message.seq,
              'role': message.role,
              'author': message.author,
              'visibility': message.visibility,
              'content': message.content,
              'attachments': message.attachments,
              if (message.attachmentIds.isNotEmpty)
                'attachment_ids': message.attachmentIds,
            };
          }
        } else if (kind == 'toolSummaries') {
          final rows = await txn.query(
            'group_activities',
            where: 'group_id = ? AND id = ?',
            whereArgs: [groupId, ref],
          );
          if (rows.isNotEmpty) value = activities.project(rows.single);
        } else {
          value = jsonDecode(event['detail'] as String) as Map<String, dynamic>;
        }
        if (value != null) (result[kind] as List).add(value);
      }
      if (events.length > pageSize) {
        result['nextCursor'] = events[pageSize - 1]['id'];
      }
      return result;
    });
  }
}
