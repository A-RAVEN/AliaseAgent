const kGroupImageDeliveryInstruction =
    '群里发图时，AliasAgent generate_image 的结果可用 attachment_ids 提交；'
    'Codex 原生生图或已有本机图片可在交卷 message 中写 ![说明](<完整图片路径>)，'
    '图片会在该位置公开，无须复制或重新生成。需要查看群里已分享的图时，将 attachment:ID 传给 read_image 的 path。';

/// Shared submission contract for gateway and external group members.
const groupAttachmentSchema = {
  'type': 'array',
  'items': {'type': 'string'},
  'description':
      '要公开的本成员生成图片 ID，可只发图。在 message 中用 ![说明](attachment:ID) 指定位置；未指定的图附在文末。',
};

List<String>? parseGroupAttachmentIds(Map input, bool Function(String)? owns) {
  if (input['pass'] == true || !input.containsKey('attachment_ids')) {
    return const [];
  }
  final values = input['attachment_ids'];
  if (values is! List) return null;
  final ids = <String>{};
  for (final id in values) {
    if (id is! String || id.isEmpty || owns?.call(id) != true) return null;
    ids.add(id);
  }
  return List.unmodifiable(ids);
}
