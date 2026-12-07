// 外部成员的增量投递（change `add-external-harness-agent` 任务 4.1 / design D3）。
//
// 纯逻辑：给一批历史行 + 持久水位，算出"这一轮要发给 App Server 的一条 user 输入"与
// 新的水位。隐私边界复用群聊投影的既有语义：
//   - 只取 `visibility=public`（他人私有 thinking / tool 行永不进入）；
//   - 丢掉作者是本人的行（它已经在 native thread 里）；
//   - 他人公开行加「Y 说：」归属前缀；用户消息原样；
//   - 按 `seq` 升序拼接。
//
// 水位只在外部 turn 成功后由调用方写库（本文件只计算，不落库）：失败时水位不动，
// 下一轮会重发同一批增量（at-least-once，宁可重复不可丢）。
import '../../models/message.dart';
import '../public_image_context.dart';

/// 一次增量投递的结果。
class ExternalIncrement {
  const ExternalIncrement({required this.text, required this.watermark});

  /// 拼好的输入文本；空串 = 这一轮没有可投递的新内容。
  final String text;

  /// 计算后的新水位（调用方只在 turn 成功后才写库）。没有新行时与输入相同。
  final int? watermark;

  bool get isEmpty => text.isEmpty;
}

/// 群聊：自 [watermark] 之后的新公开行（剔除本人作者行）。
///
/// [displayNames] 是成员 id → 显示名；缺条目时兜底用 author id（不丢归属）。
ExternalIncrement assembleGroupIncrement({
  required List<Message> rows,
  required int? watermark,
  required String memberId,
  required Map<String, String> displayNames,
}) {
  final considered = <Message>[
    for (final Message message in rows)
      if (message.seq != null &&
          (watermark == null || message.seq! > watermark))
        message,
  ]..sort((Message a, Message b) => a.seq!.compareTo(b.seq!));

  var nextWatermark = watermark;
  final lines = <String>[];
  for (final message in considered) {
    final seq = message.seq!;
    if (nextWatermark == null || seq > nextWatermark) nextWatermark = seq;
    // 私有行先丢弃（可见性是最硬的边界，先于作者过滤，避免任何泄漏路径）。
    if (message.isPrivate) continue;
    if (message.author == memberId) continue;
    if (message.author == null) {
      lines.add(message.content);
      continue;
    }
    final name = displayNames[message.author] ?? message.author!;
    lines.add('$name 说：${message.content}');
    final images = publicImageReferenceNote(message);
    if (images != null) lines.add(images);
  }
  return ExternalIncrement(text: lines.join('\n'), watermark: nextWatermark);
}

/// 单聊：自 [watermark] 之后的新**用户消息**（助手自己的回复已在 native thread 里）。
///
/// 水位仍推进到"已考虑行"的最大 seq（含助手行）：它们不需要下一轮重新扫描。
ExternalIncrement assembleSingleChatIncrement({
  required List<Message> rows,
  required int? watermark,
}) {
  final considered = <Message>[
    for (final Message message in rows)
      if (message.seq != null &&
          (watermark == null || message.seq! > watermark))
        message,
  ]..sort((Message a, Message b) => a.seq!.compareTo(b.seq!));

  var nextWatermark = watermark;
  final lines = <String>[];
  for (final message in considered) {
    final seq = message.seq!;
    if (nextWatermark == null || seq > nextWatermark) nextWatermark = seq;
    if (message.role != 'user') continue;
    if (message.isPrivate) continue;
    lines.add(message.content);
  }
  return ExternalIncrement(text: lines.join('\n'), watermark: nextWatermark);
}
