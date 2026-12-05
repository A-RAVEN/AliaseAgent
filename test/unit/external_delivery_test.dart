import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/external/external_delivery.dart';

/// 外部成员的增量投递（change `add-external-harness-agent` 任务 4.1 / design D3）。
///
/// 规则：只取 `visibility=public`、`seq > watermark`、丢掉作者是自己的行；他人公开行
/// 加「Y 说：」；用户消息原样；按 seq 升序拼成一条输入；空增量不产生文本。
/// 他人私有行（thinking / tool）**永不出现**。
void main() {
  void obs(String line) {
    // ignore: avoid_print
    print('  [OBS] $line');
  }

  Message row({
    required int seq,
    String? author,
    String role = 'user',
    String content = '内容',
    String visibility = Message.visibilityPublic,
  }) =>
      Message(
        id: 'm$seq',
        seq: seq,
        sessionId: 'g1',
        role: role,
        content: content,
        createdAt: seq,
        author: author,
        visibility: visibility,
      );

  test('只取公开行：他人私有 thinking / tool 行不进增量文本', () {
    final rows = [
      row(seq: 1, content: '用户提问'),
      row(
        seq: 2,
        author: 'm-b',
        role: 'assistant',
        content: 'THINKING_SECRET',
        visibility: Message.visibilityPrivateToAuthor,
      ),
      row(
        seq: 3,
        author: 'm-b',
        role: 'assistant',
        content: 'TOOL_CALL_SECRET',
        visibility: Message.visibilityPrivateToAuthor,
      ),
      row(seq: 4, author: 'm-b', role: 'assistant', content: '公开回复'),
    ];
    final result = assembleGroupIncrement(
      rows: rows,
      watermark: 0,
      memberId: 'm-a',
      displayNames: const {'m-a': '甲', 'm-b': '乙'},
    );
    obs('文本=${result.text.replaceAll('\n', ' | ')} watermark=${result.watermark}');
    expect(result.text, '用户提问\n乙 说：公开回复');
    expect(result.text, isNot(contains('SECRET')));
    expect(result.watermark, 4);
  });

  test('不回声自己：作者是本成员的行全部丢掉', () {
    final rows = [
      row(seq: 1, author: 'm-a', role: 'assistant', content: '我上次的回复'),
      row(seq: 2, author: 'm-b', role: 'assistant', content: '别人说的'),
    ];
    final result = assembleGroupIncrement(
      rows: rows,
      watermark: 0,
      memberId: 'm-a',
      displayNames: const {'m-a': '甲', 'm-b': '乙'},
    );
    obs('文本=${result.text} watermark=${result.watermark}');
    expect(result.text, '乙 说：别人说的');
    expect(result.text, isNot(contains('我上次的回复')));
  });

  test('水位之前的内容不投递；新水位 = 已考虑行的最大 seq（含被过滤的行）', () {
    final rows = [
      row(seq: 1, content: '旧消息'),
      row(seq: 3, content: '新消息 3'),
      row(seq: 5, author: 'm-b', role: 'assistant', content: '新消息 5'),
      row(
        seq: 6,
        author: 'm-b',
        role: 'assistant',
        content: '私有',
        visibility: Message.visibilityPrivateToAuthor,
      ),
    ];
    final result = assembleGroupIncrement(
      rows: rows,
      watermark: 2,
      memberId: 'm-a',
      displayNames: const {'m-a': '甲', 'm-b': '乙'},
    );
    obs('文本=${result.text.replaceAll('\n', ' | ')} watermark=${result.watermark}');
    expect(result.text, '新消息 3\n乙 说：新消息 5');
    expect(result.watermark, 6,
        reason: '被过滤的私有行不需要下一轮重新扫描（可见性不可变）');
  });

  test('顺序：输入乱序也按 seq 升序拼装', () {
    final rows = [
      row(seq: 9, content: '第九'),
      row(seq: 4, content: '第四'),
      row(seq: 7, author: 'm-b', role: 'assistant', content: '第七'),
    ];
    final result = assembleGroupIncrement(
      rows: rows,
      watermark: 0,
      memberId: 'm-a',
      displayNames: const {'m-b': '乙'},
    );
    obs('文本=${result.text.replaceAll('\n', ' | ')}');
    expect(result.text, '第四\n乙 说：第七\n第九');
  });

  test('空增量：没有可投递行 ⇒ 空文本、水位只按已考虑行推进', () {
    final result = assembleGroupIncrement(
      rows: [
        row(seq: 2, author: 'm-a', role: 'assistant', content: '自己'),
        row(
          seq: 3,
          author: 'm-b',
          role: 'assistant',
          content: '私有',
          visibility: Message.visibilityPrivateToAuthor,
        ),
      ],
      watermark: 1,
      memberId: 'm-a',
      displayNames: const {'m-a': '甲', 'm-b': '乙'},
    );
    obs('空增量 text="${result.text}" watermark=${result.watermark}');
    expect(result.text, isEmpty);
    expect(result.isEmpty, isTrue);
    expect(result.watermark, 3);
  });

  test('没有新行：水位原样（不前进，也不回退）', () {
    final result = assembleGroupIncrement(
      rows: [row(seq: 1, content: '旧')],
      watermark: 10,
      memberId: 'm-a',
      displayNames: const {},
    );
    obs('没有新行 ⇒ text="${result.text}" watermark=${result.watermark}');
    expect(result.text, isEmpty);
    expect(result.watermark, 10);
  });

  test('归属名兜底：displayNames 缺作者时用稳定 author id（不丢归属）', () {
    final result = assembleGroupIncrement(
      rows: [row(seq: 1, author: 'ghost-id', role: 'assistant', content: '...')],
      watermark: 0,
      memberId: 'm-a',
      displayNames: const {},
    );
    obs('缺名归属=${result.text}');
    expect(result.text, 'ghost-id 说：...');
  });

  test('单聊：只投递新用户消息，助手自己的回复不回灌', () {
    final rows = [
      row(seq: 1, content: '旧用户消息'),
      row(seq: 2, role: 'assistant', content: '旧助手回复'),
      row(seq: 3, content: '新用户消息'),
      row(seq: 4, role: 'assistant', content: '新助手回复'),
    ];
    final result = assembleSingleChatIncrement(rows: rows, watermark: 2);
    obs('单聊增量 text="${result.text}" watermark=${result.watermark}');
    expect(result.text, '新用户消息');
    expect(result.watermark, 4);
  });
}
