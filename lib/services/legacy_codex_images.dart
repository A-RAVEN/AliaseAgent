import 'dart:io';

import '../models/message.dart';
import 'database_service.dart';
import 'generated_image_store.dart';
import 'local_image_delivery.dart';

/// Old clients stored a native generation as a private "unknown item" and
/// published a file link. Only restore bytes matching that author's native
/// output in the same round. Other old prose is left alone.
Future<Message> restoreNativeImageLinks(
  Message message,
  String? workspace,
) async {
  if (message.role != 'assistant' ||
      message.visibility != Message.visibilityPublic ||
      message.author == null ||
      message.seq == null ||
      message.attachmentIds.isNotEmpty ||
      !hasLocalImageLink(message.content)) {
    return message;
  }
  final db = await DatabaseService.database;
  final rows = await db.rawQuery(
    '''
    SELECT m.content, g.external_thread_id FROM messages m
    JOIN group_members g ON g.id=m.author AND g.group_session_id=m.session_id
    WHERE m.session_id=? AND m.author=? AND m.visibility='private-to-author'
      AND m.seq<? AND m.content LIKE '[外部事件] imageGeneration%'
      AND m.seq>COALESCE((SELECT MAX(seq) FROM messages WHERE session_id=m.session_id
        AND seq<? AND visibility='public' AND (role='user' OR author=m.author)), 0)
  ''',
    [message.sessionId, message.author, message.seq, message.seq],
  );
  if (rows.isEmpty) return message;
  final store = GeneratedImageStore.current;
  final verified = <String>{};
  for (final row in rows) {
    final item = RegExp(
      r'（id=([a-zA-Z0-9_-]+)）',
    ).firstMatch(row['content'] as String)?[1];
    if (item == null) continue;
    for (final path in nativeImageCandidates(
      row['external_thread_id'] as String?,
      item,
      message.author,
    )) {
      try {
        verified.add(
          store.contentId(
            message.sessionId,
            message.author,
            await store.localImageBytes(path),
          ),
        );
        break;
      } on FileSystemException {
        continue;
      } on FormatException {
        continue;
      }
    }
  }
  if (verified.isEmpty) return message;
  final delivery = await importLinkedImages(
    message.content,
    message.sessionId,
    message.author!,
    workspace: workspace,
    verifiedIds: verified,
  );
  if (delivery.ids.isEmpty) return message;
  final restored = message.copyWith(
    content: delivery.text,
    attachmentIds: delivery.ids,
  );
  await db.update(
    'messages',
    {
      'content': restored.content,
      'attachments': restored.toRow()['attachments'],
    },
    where: 'id=? AND content=?',
    whereArgs: [message.id, message.content],
  );
  return restored;
}
