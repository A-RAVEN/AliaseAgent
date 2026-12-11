import 'package:uuid/uuid.dart';

import 'database_service.dart';
import 'group_task_store.dart';

typedef GroupActivityKey = ({String memberId, String runId, String callId});
typedef GroupActivityUpdate = ({
  Map<String, Object?>? summary,
  Map<String, int> anchor,
});

/// Stores the operator's activity projection outside the model's message log.
class GroupActivityRepository {
  static const _uuid = Uuid();
  final _processId = _uuid.v4();
  static final _identifier = RegExp(r'^[a-zA-Z][a-zA-Z0-9_.-]{0,79}$');

  static String newRunId() => _uuid.v4();

  Future<GroupActivityUpdate> record({
    required String groupId,
    required String memberId,
    required String runId,
    required String callId,
    required String toolName,
    GroupTaskStore? task,
    required bool isStart,
    required String status,
  }) async {
    final db = await DatabaseService.database;
    final shortName = toolName.startsWith('mcp:')
        ? toolName.substring(4).split('/').last
        : toolName;
    final displayName = _identifier.hasMatch(shortName) ? shortName : '工具调用';
    final control = const {'group_react', 'group_route'}.contains(displayName);

    return db.transaction((txn) async {
      final prior = await txn.query(
        'group_activities',
        where: 'group_id = ? AND member_id = ? AND run_id = ? AND call_id = ?',
        whereArgs: [groupId, memberId, runId, callId],
      );
      if (prior.isNotEmpty) {
        final row = prior.single;
        if (isStart || row['status'] != 'executing') {
          return (summary: null, anchor: _anchor(row));
        }
        await txn.update(
          'group_activities',
          {'status': status},
          where: 'id = ?',
          whereArgs: [row['id']],
        );
        final summary = project({...row, 'status': status});
        if (summary != null) await task?.linkTool(txn, row['id'] as String);
        return (
          summary: summary,
          anchor: _anchor(row),
        );
      }

      final positions = (await txn.rawQuery(
        '''
        SELECT coalesce(max(seq), 0) AS position,
          coalesce(max(CASE WHEN visibility = 'public' THEN seq END), 0) AS after_seq
        FROM messages WHERE session_id = ?
      ''',
        [groupId],
      )).single;
      final row = <String, Object?>{
        'id': _uuid.v4(),
        'group_id': groupId,
        'member_id': memberId,
        'run_id': runId,
        'process_id': _processId,
        'call_id': callId,
        'tool_name': displayName,
        'position': isStart || (control && status == 'error')
            ? positions['position']
            : -1,
        'after_seq': positions['after_seq'],
        'status': status,
        'control': control ? 1 : 0,
      };
      // A completion without a start cannot place an ordinary tool in history.
      // Control calls are exposed only on error, at the observed failure point.
      final order = await txn.insert('group_activities', row);
      final inserted = {...row, 'activity_order': order};
      final summary = project(inserted);
      if (summary != null) await task?.linkTool(txn, row['id'] as String);
      return (summary: summary, anchor: _anchor(inserted));
    });
  }

  Future<List<Map<String, Object?>>> finish(
    String groupId,
    String memberId,
    String runId, {
    bool cancelled = false,
  }) async {
    final db = await DatabaseService.database;
    const where =
        'group_id = ? AND member_id = ? AND run_id = ? AND status = ?';
    final args = [groupId, memberId, runId, 'executing'];
    final status = cancelled ? 'cancelled' : 'unknown';
    return db.transaction((txn) async {
      final rows = await txn.query(
        'group_activities',
        where: where,
        whereArgs: args,
      );
      if (rows.isNotEmpty) {
        await txn.update(
          'group_activities',
          {'status': status},
          where: where,
          whereArgs: args,
        );
      }
      return [
        for (final row in rows) ?project({...row, 'status': status}),
      ];
    });
  }

  Future<List<Map<String, Object?>>> page(
    String groupId, {
    int? lower,
    int? upper,
  }) async {
    final db = await DatabaseService.database;
    final rows = await db.query(
      'group_activities',
      where: [
        'group_id = ?',
        'position >= 0',
        if (lower != null) 'position >= ?',
        if (upper != null) 'position < ?',
        "(control = 0 OR status = 'error')",
      ].join(' AND '),
      whereArgs: [groupId, ?lower, ?upper],
      orderBy: 'activity_order ASC',
    );
    return [for (final row in rows) project(row)!];
  }

  Future<Map<GroupActivityKey, Map<String, int>>> privateAnchors(
    String groupId,
    Set<String> runIds,
  ) async {
    if (runIds.isEmpty) return const {};
    final db = await DatabaseService.database;
    final runs = runIds.toList();
    final anchors = <GroupActivityKey, Map<String, int>>{};
    // Limit bound parameters for SQLite builds with a 999-variable ceiling.
    const batchSize = 500;
    for (var start = 0; start < runs.length; start += batchSize) {
      final batch = runs.skip(start).take(batchSize).toList();
      final parameters = List.filled(batch.length, '?').join(', ');
      final rows = await db.query(
        'group_activities',
        columns: [
          'member_id',
          'run_id',
          'call_id',
          'position',
          'activity_order',
        ],
        where: 'group_id = ? AND run_id IN ($parameters) AND position >= 0',
        whereArgs: [groupId, ...batch],
      );
      for (final row in rows) {
        anchors[(
          memberId: row['member_id'] as String,
          runId: row['run_id'] as String,
          callId: row['call_id'] as String,
        )] = _anchor(
          row,
        );
      }
    }
    return anchors;
  }

  Map<String, int> _anchor(Map<String, Object?> row) {
    final position = row['position'] as int;
    return position < 0
        ? const {}
        : {
            'startedAfterSeq': position,
            'startOrder': row['activity_order'] as int,
          };
  }

  Map<String, Object?>? project(Map<String, Object?> row) {
    if (row['position'] == -1) return null;
    final status =
        row['status'] == 'executing' && row['process_id'] != _processId
        ? 'unknown'
        : row['status'];
    if (row['control'] == 1 && status != 'error') return null;
    return {
      'id': row['id'],
      'memberId': row['member_id'],
      'runId': row['run_id'],
      'callId': row['id'],
      'toolName': row['tool_name'],
      'afterSeq': row['after_seq'],
      'order': row['activity_order'],
      'status': status,
    };
  }
}
