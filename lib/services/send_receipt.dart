import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:sqflite_common/sqflite.dart';

import 'database_service.dart';

class SendReceipt {
  SendReceipt(
    this.sessionId,
    this.clientSendId,
    this.kind,
    List<Object?> payload,
  ) : fingerprint = sha256.convert(utf8.encode(jsonEncode(payload))).toString();

  final String sessionId;
  final String clientSendId;
  final String kind;
  final String fingerprint;

  static const table = 'send_receipts';
  static const _key = 'session_id = ? AND client_send_id = ?';

  static Future<Map<String, Object?>?> read(
    String sessionId,
    String clientSendId,
  ) async {
    final db = await DatabaseService.database;
    final rows = await db.query(
      table,
      where: _key,
      whereArgs: [sessionId, clientSendId],
    );
    return rows.isEmpty ? null : rows.single;
  }

  static Map<String, dynamic> describe(
    String sessionId,
    String clientSendId,
    Map<String, Object?>? row,
  ) => {
    'sessionId': sessionId,
    'clientSendId': clientSendId,
    'status': row?['status'] ?? 'unknown',
    if (row?['user_seq'] != null) 'userSeq': row!['user_seq'],
    if (row?['result_json'] case String json) 'result': jsonDecode(json),
  };

  Future<Map<String, dynamic>> status() async =>
      describe(sessionId, clientSendId, await read(sessionId, clientSendId));

  /// Used in the message transaction. The primary key rolls back a duplicate
  /// message insert together with its duplicate receipt.
  Future<void> accept(DatabaseExecutor db, {int? userSeq}) async {
    await db.insert(table, {
      'session_id': sessionId,
      'client_send_id': clientSendId,
      'kind': kind,
      'fingerprint': fingerprint,
      'user_seq': userSeq,
      'status': 'accepted',
    });
  }

  Future<void> acceptWithoutMessage() async =>
      accept(await DatabaseService.database);

  Future<void> finish(String status, Map<String, dynamic> result) async {
    final db = await DatabaseService.database;
    await db.update(
      table,
      {'status': status, 'result_json': jsonEncode(result)},
      where: "$_key AND status = 'accepted'",
      whereArgs: [sessionId, clientSendId],
    );
  }
}
