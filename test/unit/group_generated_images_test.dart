import 'dart:convert';

import 'package:alias_agent/core/event_serialization.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/api_message_builder.dart';
import 'package:alias_agent/services/generated_image_store.dart';
import 'package:alias_agent/services/group_reaction.dart';
import 'package:alias_agent/services/group_router.dart';
import 'package:alias_agent/services/group_view_projection.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const group = 'illustrators';
  final png = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aV1sAAAAASUVORK5CYII=',
  );

  test('提交先验证全组附件，沉默时忽略附件并保留群主名单', () {
    final store = GeneratedImageStore.current;
    final mine = store.save(group, 'a', png)['attachment_id'] as String;
    final other = store.save(group, 'b', png)['attachment_id'] as String;
    bool owns(String id) => store.owns(group, 'a', id);
    final input = <String, dynamic>{
      'message': '',
      'pass': false,
      'attachment_ids': [mine, other],
      'members': ['乙'],
    };
    final calls = [
      {'input': input},
    ];
    expect(parseGroupReactDecision(calls, owns: owns).isFailed, isTrue);
    expect(parseGroupRouteCalls(calls, ['乙'], owns: owns).isOk, isFalse);
    input['pass'] = true;
    expect(parseGroupReactDecision(calls, owns: owns).attachmentIds, isEmpty);
    final silent = parseGroupRouteCalls(calls, ['乙'], owns: owns);
    expect(silent.attachmentIds, isEmpty);
    expect(silent.names, ['乙']);
    input['pass'] = false;
    input['attachment_ids'] = [mine, mine];
    expect(parseGroupReactDecision(calls, owns: owns).attachmentIds, [mine]);
    expect(parseGroupRouteCalls(calls, ['乙'], owns: owns).attachmentIds, [
      mine,
    ]);
  });

  test('纯图公开行往返及投影：视觉与文本模型均只收到引用', () {
    final id =
        GeneratedImageStore.current.save(group, 'a', png)['attachment_id']
            as String;
    final original = Message(
      id: 'm',
      seq: 2,
      sessionId: group,
      role: 'assistant',
      content: '',
      createdAt: 1,
      author: 'a',
      attachmentIds: [id],
    );
    final restored = Message.fromRow(original.toRow());
    expect(serializeMessage(restored)['attachment_ids'], [id]);
    expect(serializeMessage(restored)['attachments'], isEmpty);
    final view = GroupViewProjection.project(
      raw: [restored],
      memberId: 'b',
      displayNames: {'a': '甲'},
    );
    final visual = jsonEncode(
      buildApiMessages(view.messages, acceptsImages: true, model: 'vision'),
    );
    expect(visual, isNot(contains(base64Encode(png))));
    expect(visual, contains('attachment:$id'));
    final text = jsonEncode(
      buildApiMessages(view.messages, acceptsImages: false, model: 'text'),
    );
    expect(text, contains(id));
    expect(text, isNot(contains(base64Encode(png))));
    expect(text, isNot(contains('generated-images')));
    final private = restored.copyWith(
      visibility: Message.visibilityPrivateToAuthor,
    );
    expect(
      GroupViewProjection.project(
        raw: [private],
        memberId: 'b',
        displayNames: {},
      ).messages,
      isEmpty,
    );
  });
}
