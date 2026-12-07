import '../models/message.dart';

String? publicImageReferenceNote(Message message) {
  if (message.isPrivate || message.attachmentIds.isEmpty) return null;
  final refs = message.attachmentIds.toSet().map((id) => 'attachment:$id');
  return '[公开图片：${refs.join("、")}。需要查看时，用 read_image 的 path 传入对应引用。]';
}
