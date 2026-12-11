import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/request_budget.dart';
import 'package:alias_agent/services/compaction/summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_reference.dart';
import 'package:alias_agent/services/context_estimator.dart';
import 'package:alias_agent/services/provider_resolver.dart';

import '../integration/helpers/fake_sidecar.dart';

Message _msg(String role, String content, {String? toolCallsJson, int? seq}) {
  return Message(
    id: 'm${content.hashCode}',
    sessionId: 's',
    role: role,
    content: content,
    toolCallsJson: toolCallsJson,
    seq: seq,
    createdAt: content.length,
  );
}

AgentTypeConfig _config() => AgentTypeConfig(
      name: 'general',
      provider: 'test',
      model: 'test-model',
      systemPrompt: '',
      maxContextTokens: 200,
    );

ProviderResolver _resolver() => ProviderResolver(const AppConfig(
      version: 1,
      providers: {
        'test': ProviderConfig(apiKey: 'fake-key', baseUrl: ''),
      },
    ));

void main() {
  group('member-scoped group summary', () {
    late FakeSidecar sidecar;
    late SummaryProvider provider;

    setUp(() {
      sidecar = FakeSidecar();
      provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
    });

    test('L1 uses explicit authors and retains literals, tools and local notes', () async {
      sidecar
        ..queueChunk('[{"self":"You"}," read the file. Alice reported success and quoted You[Sana]."]')
        ..queueDone(stopReason: 'end_turn', inputTokens: 200, outputTokens: 42);
      final result = await provider.summarizeWithinWindow(
        folded: const [
          Message(id: 'a', sessionId: 's', role: 'user', createdAt: 0,
              attachmentAuthor: 'alice', content: 'Alice says: I am Sana'),
          Message(id: 's', sessionId: 's', role: 'assistant', createdAt: 1,
              author: 'sana', content: 'Reading the file.',
              attachments: ['image.png'],
              toolCallsJson: '[{"name":"read_file","input":{"path":"/work/a"},"result":"success"}]'),
        ],
        reference: const [
          SummaryReference(level: 1, coveredMinSeq: 1, coveredMaxSeq: 2,
              text: 'Only background'),
        ],
        config: _config(), contextWindow: 2048,
        perspectiveMemberId: 'sana', perspectiveName: 'Sana',
      );
      final note = summaryImageOmissionNote(1);
      expect(result.text,
          'You[Sana] read the file. Alice reported success and quoted You[Sana].$note');
      expect(result.perspective!.actionText,
          'You read the file. Alice reported success and quoted You[Sana].$note');
      expect(result.tokens, 42 + ContextEstimator.estimateTokens(note));
      expect(result.inputTokens, 200);
      expect(result.requestTokenAdjustment, 0);
      final request = sidecar.sendRequests.single;
      final messages = jsonDecode(request.messagesJson) as List;
      expect(messages[0]['content'], contains('Only background'));
      final lines = (messages[1]['content'] as String).split('\n');
      expect(jsonDecode(lines[1])['speaker'], 'other member');
      expect(jsonDecode(lines[1])['authorId'], 'alice');
      expect(jsonDecode(lines[2])['speaker'], 'view member');
      expect(jsonDecode(lines[2])['tools'], contains('/work/a'));
    });

    test('L1 rejects markers when attribution only appears in references', () async {
      sidecar
        ..queueChunk('[{"self":"You"}," edited the file."]')
        ..queueDone(stopReason: 'end_turn');
      await expectLater(provider.summarizeWithinWindow(
        folded: [_msg('user', 'Continue?')],
        reference: const [
          SummaryReference(level: 1, coveredMinSeq: 1, coveredMaxSeq: 2,
              text: 'You[Sana] edited the file.'),
        ],
        config: _config(), contextWindow: 2048,
        perspectiveMemberId: 'sana', perspectiveName: 'Sana',
      ), throwsFormatException);
    });

    Future<SummaryResult> summarizeForRetry({bool Function()? isAborted}) =>
        provider.summarizeWithinWindow(
          folded: [_msg('user', 'Continue?')],
          config: _config(),
          contextWindow: 2048,
          perspectiveMemberId: 'sana',
          perspectiveName: 'Sana',
          isAborted: isAborted,
        );

    test('structured format retry keeps source and counts only accepted output', () async {
      sidecar
        ..queueChunk('plain text')
        ..queueDone(stopReason: 'end_turn', inputTokens: 111, outputTokens: 17)
        ..queueChunk('["Valid summary."]')
        ..queueDone(stopReason: 'end_turn', inputTokens: 112, outputTokens: 9);
      final result = await summarizeForRetry();
      expect(sidecar.sendRequests, hasLength(2));
      expect(sidecar.sendRequests.last.messagesJson,
          sidecar.sendRequests.first.messagesJson);
      expect(result.text, 'Valid summary.');
      expect(result.inputTokens, 223);
      expect(result.tokens, 9);
    });

    test('structured format retry stops after two invalid responses', () async {
      sidecar
        ..queueDone(stopReason: 'end_turn')
        ..queueChunk('[{"invalid":"entry"}]')
        ..queueDone(stopReason: 'end_turn');
      await expectLater(summarizeForRetry(), throwsFormatException);
      expect(sidecar.sendRequests, hasLength(2));
    });

    test('cancellation after an invalid response prevents retry', () async {
      sidecar
        ..queueChunk('plain text')
        ..queueDone(stopReason: 'end_turn');
      await expectLater(
        summarizeForRetry(isAborted: () => sidecar.sendRequests.isNotEmpty),
        throwsStateError,
      );
      expect(sidecar.sendRequests, hasLength(1));
    });

    test('incomplete group responses are not retried', () async {
      sidecar
        ..queueChunk('["partial')
        ..queueDone(stopReason: 'max_tokens');
      await expectLater(summarizeForRetry(), throwsStateError);
      expect(sidecar.sendRequests, hasLength(1));
    });

    test('L2 preserves spans across batches and uses the current name', () async {
      sidecar
        ..queueChunk('[{"self":"你"},"读了文件。"]')
        ..queueDone(stopReason: 'end_turn', inputTokens: 150, outputTokens: 13)
        ..queueChunk('["引语：你[旧名]。"]')
        ..queueDone(stopReason: 'end_turn', inputTokens: 160, outputTokens: 12);
      final result = await provider.summarizeTextBatches(
        parts: [
          jsonEncode({'text': '你[旧名]读了文件。${'甲' * 800}',
            'parts': [{'self': '你'}, '读了文件。${'甲' * 800}']}),
          jsonEncode({'text': '引语：你[旧名]。${'乙' * 800}',
            'parts': ['引语：你[旧名]。${'乙' * 800}']}),
        ],
        config: _config(), contextWindow: 740,
        perspectiveMemberId: 'sana', perspectiveName: '新名',
      );
      expect(sidecar.sendRequests, hasLength(2));
      expect(result.text, '你[新名]读了文件。\n\n引语：你[旧名]。');
      expect(result.perspective!.actionText, '你读了文件。\n\n引语：你[旧名]。');
      expect(result.inputTokens, 310);
      expect(result.tokens, 26);
    });
  });

  group('auxiliary dispatch budget', () {
    const window = 280;
    late FakeSidecar sidecar;
    late ModelSummaryProvider provider;

    setUp(() {
      sidecar = FakeSidecar();
      provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
    });

    void assertEveryRequestFits() {
      for (final request in sidecar.sendRequests) {
        final messages = (jsonDecode(request.messagesJson) as List)
            .cast<Map<String, dynamic>>();
        final budget = RequestBudget.estimate(
          contextWindow: window,
          thinkingMode: sidecar.lastThinkingMode!,
          systemPrompt: request.systemPrompt,
          toolsJson: request.toolsJson,
          messages: messages,
        );
        expect(budget.fits, isTrue, reason: budget.diagnostic.toString());
        expect(budget.reservedOutputTokens, 14);
        expect(budget.outputSource, RequestOutputSource.estimatedDefault);
      }
    }

    void queueTwoSummaries() {
      sidecar
        ..queueChunk('first summary')
        ..queueDone(stopReason: 'end_turn', inputTokens: 150, outputTokens: 8)
        ..queueChunk('second summary')
        ..queueDone(stopReason: 'end_turn', inputTokens: 160, outputTokens: 9);
    }

    test('L1 bypasses an oversized reference and retains the usable one', () async {
      final earlier = SummaryReference(
        level: 2, coveredMinSeq: 1, coveredMaxSeq: 3, text: '大' * 800,
      );
      const later = SummaryReference(
        level: 1, coveredMinSeq: 4, coveredMaxSeq: 5, text: 'usable background',
      );
      sidecar..queueChunk('body')..queueDone(stopReason: 'end_turn');
      final result = await provider.summarizeWithinWindow(
        folded: [_msg('user', 'required source', seq: 6)],
        config: _config(), contextWindow: window, reference: [earlier, later],
      );
      expect(result.usedReferences, [later]);
      final request = sidecar.sendRequests.single;
      expect(request.messagesJson, contains('usable background'));
      expect(request.messagesJson, contains('required source'));
      expect(request.messagesJson, isNot(contains(earlier.text)));
      assertEveryRequestFits();
    });

    test('L1 keeps a tool round intact across safe batches', () async {
      queueTwoSummaries();
      final result = await provider.summarizeWithinWindow(
        folded: [
          _msg('user', 'first source ${'甲' * 280}'),
          _msg('assistant', '', toolCallsJson: '[{"name":"read_file","result":"first-tool-result"}]'),
          _msg('user', 'second source ${'乙' * 330}'),
        ],
        config: _config(), contextWindow: window,
      );
      expect(result.text, 'first summary\n\nsecond summary');
      expect(result.inputTokens, 310);
      final requests = sidecar.sendRequests.map((r) => r.messagesJson).toList();
      expect(requests, hasLength(2));
      expect(requests[0], contains('first source'));
      expect(requests[0], contains('first-tool-result'));
      expect(requests[0], isNot(contains('second source')));
      expect(requests[1], contains('second source'));
      expect(requests[1], isNot(contains('first-tool-result')));
      assertEveryRequestFits();
    });

    test('L2 batches whole children in order', () async {
      queueTwoSummaries();
      final result = await provider.summarizeTextBatches(
        parts: ['first child ${'甲' * 360}', 'second child ${'乙' * 360}'],
        config: _config(), contextWindow: window,
      );
      final requests = sidecar.sendRequests.map((r) => r.messagesJson).toList();
      expect(requests, hasLength(2));
      expect(requests[0], contains('first child'));
      expect(requests[0], isNot(contains('second child')));
      expect(requests[1], contains('second child'));
      expect(requests[1], isNot(contains('first child')));
      expect(result.text, 'first summary\n\nsecond summary');
      assertEveryRequestFits();
    });

    test('L1 and L2 decline an indivisible oversized unit before sending any part', () async {
      await expectLater(provider.summarizeWithinWindow(
        folded: [
          _msg('user', 'fits alone'),
          _msg('user', 'too large ${'甲' * 1200}'),
          _msg('assistant', 'could not split the previous message'),
        ],
        config: _config(), contextWindow: window,
      ), throwsStateError);
      await expectLater(provider.summarizeTextBatches(
        parts: ['fits alone', 'too large ${'甲' * 1200}'],
        config: _config(), contextWindow: window,
      ), throwsStateError);
      expect(sidecar.sendRequests, isEmpty);
    });
  });
  for (final level in [1, 2]) {
    test('L$level requires completed summary text', () async {
      for (final sample in [
        (text: 'body', reason: 'end_turn', code: 0, accepted: true),
        (text: 'body', reason: 'max_tokens', code: 0, accepted: false),
        (text: 'body', reason: 'end_turn', code: -1, accepted: false),
        (text: 'body', reason: 'tool_use', code: 0, accepted: false),
        (text: 'body', reason: null, code: 0, accepted: false),
        (text: 'body', reason: null, code: -1, accepted: false),
        (text: '  ', reason: 'end_turn', code: 0, accepted: false),
      ]) {
        final sidecar = FakeSidecar()
          ..queueChunk(sample.text)
          ..queueDone(code: sample.code, stopReason: sample.reason);
        final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
        final response = level == 1
            ? provider.summarize(folded: [_msg('user', 'source')], config: _config())
            : provider.summarizeText(text: 'child summaries', config: _config());
        if (sample.accepted) {
          expect((await response).text, sample.text);
        } else {
          await expectLater(response, throwsStateError, reason: sample.toString());
        }
      }
    });
  }
  group('ModelSummaryProvider — tool-round summarizer CONTRACT', () {
    // NOTE scope: this is a summarizer CONTRACT test — it feeds a pre-built folded
    // list directly, so it does NOT exercise the production `_buildChatItems`
    // wiring that R-A2-5d actually changed (that is covered by the compaction_
    // projection_test 'R-A2-5d FIX' widget test, which drives `_loadMessages` ->
    // `_buildChatItems` -> fold input -> summarizer). It verifies the summarizer
    // RENDERS the tool round IF given one.
    test('a content-empty tool-call assistant input.path is rendered inline', () async {
      // A content-empty assistant carrying a tool_use (input.path = a re-execution
      // key, e.g. /Users/acme/src/config.dart). Per D7 it has no bubble text, but
      // its tool_use input must STILL reach the summarizer via _toolRoundText — else
      // the absolute path never enters the summary (the folded conversation would be
      // missing the tool round entirely).
      final sidecar = FakeSidecar()
        ..queueChunk('摘要：读取了 config.dart 并把连接超时改成了 30 秒。')
        ..queueDone(stopReason: 'end_turn', outputTokens: 24);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());

      final toolAssistant = _msg('assistant', '',
          toolCallsJson: jsonEncode([
            {
              'id': 'call_read_config',
              'toolName': 'read_file',
              'name': 'read_file',
              'input': {'path': '/Users/acme/src/config.dart'},
              'result': '// connection timeout (seconds)\nconst timeout = 120;',
            }
          ]));

      final result = await provider.summarize(folded: [toolAssistant], config: _config());
      expect(result.text, isNotEmpty, reason: 'the summarizer produced a summary');
      expect(result.tokens, greaterThan(0), reason: 'measured output_tokens are used');

      // The summarizer's request JSON must inline the tool round: the tool name and
      // the absolute path (the re-execution key) rendered by _toolRoundText.
      final sent = sidecar.lastMessagesJson!;
      expect(sent, contains('read_file'),
          reason: 'the tool name of a content-empty assistant must be in the folded '
              'transcript (kSummarizeInstruction demands tool call names + inputs)');
      expect(sent, contains('/Users/acme/src/config.dart'),
          reason: 'the tool_use input absolute path must reach the summarizer — it is '
              'the re-execution key the A-2 summary is asserted to preserve');
    });
  });

  group('ModelSummaryProvider — 图片被压缩时要留一句可见的省略说明（10.3）', () {
    test('被折叠的段里有一张图 ⇒ 摘要末尾追加"本段另有 1 张图片"', () async {
      final sidecar = FakeSidecar()
        ..queueChunk('摘要：用户贴了一张截图，问了配色。')
        ..queueDone(stopReason: 'end_turn', outputTokens: 20);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());

      final withImage = Message(
        id: 'u1',
        sessionId: 's',
        role: 'user',
        content: '看看这张图的配色',
        createdAt: 1,
        attachments: const ['C:/tmp/a.png'],
      );
      final reply = _msg('assistant', '图里的主色是深蓝。');

      final result = await provider.summarize(
          folded: [withImage, reply], config: _config());
      // ignore: avoid_print
      print('  [OBS] 摘要正文 => ${result.text}');

      expect(result.text, contains('本段另有 1 张图片'),
          reason: '图没进摘要却不说，就是静默丢内容');
      expect(result.text, contains('原始记录仍在本地数据库'),
          reason: '砍掉的内容要给出可恢复的去处');
      expect(result.text, contains('真实上下文'));
      final note = summaryImageOmissionNote(1);
      expect(result.text, endsWith(note));
      expect(result.tokens, 20 + ContextEstimator.estimateTokens(note));

      final messages = [
        {
          'role': 'user',
          'content': [
            {'type': 'text', 'text': buildSummaryContent(
              result: result,
              foldedCount: 2,
            )},
          ],
        },
      ];
      final budget = RequestBudget.estimate(
        contextWindow: 8192,
        thinkingMode: 'disabled',
        systemPrompt: '',
        toolsJson: '[]',
        messages: messages,
        measuredSummaryAdjustment: result.requestTokenAdjustment,
      );
      expect(budget.messageTokens, greaterThan(result.tokens),
          reason: 'the outbound wrapper remains part of the input budget');
    });

    test('回放旧图片摘要时只补计尚未计入的图片附注', () {
      final note = summaryImageOmissionNote(12);
      final text = '摘要：曾核对了用户给出的图片。$note';
      final fallback = ContextEstimator.estimateTokens(text);
      final noteTokens = ContextEstimator.estimateTokens(note);
      const usageTokens = 30;
      int restored(int? storedTokens, {bool includesLocalNote = false}) =>
          restoredSummaryTokenCost(
            summaryJson: jsonEncode({
              if (includesLocalNote)
                kSummaryTokenCostIncludesLocalNote: true,
              'role': 'user',
              'content': [{'type': 'text', 'text': text}],
            }),
            text: text,
            storedTokens: storedTokens,
            level: 1,
          );

      expect(restored(usageTokens), usageTokens + noteTokens);
      expect(restored(fallback), fallback);
      expect(restored(null), fallback);
      expect(
        restored(usageTokens + noteTokens, includesLocalNote: true),
        usageTokens + noteTokens,
      );
    });

    test('被折叠的段里没有图 ⇒ 一个字都不加', () async {
      final sidecar = FakeSidecar()
        ..queueChunk('摘要：只是聊天。')
        ..queueDone(stopReason: 'end_turn', outputTokens: 12);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());

      final result = await provider.summarize(
          folded: [_msg('user', '你好'), _msg('assistant', '你好，有什么可以帮你')],
          config: _config());
      expect(result.text, isNot(contains('本段另有')));
      expect(result.text, isNot(contains('图片')));
    });

    test('工具轮带回来的图也算在内（用户贴的 + 工具读的 = 2 张）', () async {
      final sidecar = FakeSidecar()
        ..queueChunk('摘要：贴了一张、又让模型读了一张。')
        ..queueDone(stopReason: 'end_turn', outputTokens: 18);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());

      final userImage = Message(
        id: 'u1',
        sessionId: 's',
        role: 'user',
        content: '贴一张',
        createdAt: 1,
        attachments: const ['C:/tmp/pasted.png'],
      );
      final toolRound = _msg('assistant', '', toolCallsJson: jsonEncode([
        {
          'id': 'call_img',
          'toolName': 'read_image',
          'name': 'read_image',
          'input': {'path': 'pic.png'},
          'result': '<path>pic.png</path>',
          'image': {'path': 'pic.png'},
        }
      ]));

      final result = await provider.summarize(
          folded: [userImage, toolRound], config: _config());
      // ignore: avoid_print
      print('  [OBS] 带工具轮的摘要 => ${result.text}');
      expect(result.text, contains('本段另有 2 张图片'));
    });
  });

  group('ModelSummaryProvider — 摘要调用的输入 token 观测（本变更新增）', () {
    // 本变更的判据：每一次摘要调用都要把"这次发了多少 token"留成读数。落点在
    // provider 内部（两个方法各自打），所以这里必须把**两个方法都驱动一次** ——
    // 只接住 summarize 而漏掉 summarizeText 时，这条用例要红。
    test('两个方法都把实测输入 token 带出来，并各打一行观测', () async {
      final logs = <String>[];
      final original = debugPrint;
      debugPrint = (String? message, {int? wrapWidth}) {
        if (message != null) logs.add(message);
      };
      late SummaryResult foldResult;
      late SummaryResult rollUpResult;
      try {
        final sidecar1 = FakeSidecar()
          ..queueChunk('摘要一：读了配置文件。')
          ..queueDone(stopReason: 'end_turn', inputTokens: 421, outputTokens: 99);
        final p1 = ModelSummaryProvider(sidecar: sidecar1, resolver: _resolver());
        foldResult =
            await p1.summarize(folded: [_msg('user', '读一下配置')], config: _config());

        final sidecar2 = FakeSidecar()
          ..queueChunk('摘要二：把两条一级摘要合成一条。')
          ..queueDone(stopReason: 'end_turn', inputTokens: 421, outputTokens: 99);
        final p2 = ModelSummaryProvider(sidecar: sidecar2, resolver: _resolver());
        rollUpResult =
            await p2.summarizeText(text: '一级摘要一\n\n一级摘要二', config: _config());
      } finally {
        debugPrint = original;
      }

      final inLines = logs.where((l) => l.contains('[OBS] summary in=421')).toList();
      debugPrint('[OBS] captured summary observation lines: $inLines');
      debugPrint('[OBS] fold inputTokens=${foldResult.inputTokens} '
          'outputTokens=${foldResult.tokens}');
      debugPrint('[OBS] roll-up inputTokens=${rollUpResult.inputTokens} '
          'outputTokens=${rollUpResult.tokens}');

      expect(foldResult.inputTokens, 421,
          reason: '一级折叠那次调用的实测输入 token 必须带出来');
      expect(rollUpResult.inputTokens, 421,
          reason: '二级合一那次调用的实测输入 token 也必须带出来；只接一个方法就会漏');
      expect(foldResult.tokens, 99,
          reason: '决定摘要是否合格的仍然是实测输出大小，不是输入');
      expect(inLines.length, 2,
          reason: '两次摘要调用各打一行 —— 只打一行说明有一个方法没接住');
    });
  });

  group('ModelSummaryProvider — 参考上下文与待压缩原文分开（本变更新增）', () {
    // 本变更的判据第二条：参考与原文必须是两条不同的消息、各带抬头；有参考时
    // system 保留今天那两句再加禁令；没有参考时 system 与消息形状与过去逐字相同。
    test('有参考时：分属两条消息、参考正文不许混进待压缩原文、system 是"原文 + 禁令"',
        () async {
      final sidecar = FakeSidecar()
        ..queueChunk('摘要')
        ..queueDone(stopReason: 'end_turn', inputTokens: 10, outputTokens: 5);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
      final r = await provider.summarize(
        folded: [_msg('user', '这一段的正文')],
        config: _config(),
        reference: const [
          SummaryReference(
              level: 1, coveredMinSeq: 1, coveredMaxSeq: 4, text: '更早那一段的摘要正文'),
        ],
      );

      final sent = jsonDecode(sidecar.lastMessagesJson!) as List;
      final contents =
          sent.map((m) => (m as Map<String, dynamic>)['content'] as String).toList();
      final refIdx = contents.indexWhere((c) => c.contains(kReferenceContextHeader));
      final textIdx = contents.indexWhere((c) => c.contains(kSummarizeTextHeader));
      debugPrint('[OBS] 有参考时的消息条数=${sent.length} 参考下标=$refIdx 原文下标=$textIdx');
      debugPrint('[OBS] system=${sidecar.lastSystemPrompt}');

      expect(refIdx, isNot(-1), reason: '参考那条消息必须带自己的抬头');
      expect(textIdx, isNot(-1), reason: '待压缩原文那条消息必须带自己的抬头');
      expect(refIdx, isNot(textIdx), reason: '参考与待压缩原文必须是两条不同的消息');
      expect(refIdx, lessThan(textIdx), reason: '参考在前、原文在后');
      expect(contents[refIdx], contains('更早那一段的摘要正文'));
      expect(contents[refIdx], contains('第 1..4 段摘要'),
          reason: '参考要带上它覆盖的序号范围，模型才能判断这段参考是不是在本批之前');
      expect(contents[textIdx], isNot(contains('更早那一段的摘要正文')),
          reason: '参考正文绝不能混进待压缩原文那条消息里');
      expect(contents[textIdx], contains('这一段的正文'));
      expect(contents.last, kSummarizeInstruction, reason: '输出要求仍然殿后');

      expect(sidecar.lastSystemPrompt, contains('请忠实、精简地用纯文本总结此前的对话'),
          reason: '有参考时也要保留今天那句"忠实、精简"');
      expect(sidecar.lastSystemPrompt, contains('请用与对话正文相同的语言输出摘要'),
          reason: '有参考时也要保留语言要求');
      expect(sidecar.lastSystemPrompt, contains(kReferenceOnlyProhibition),
          reason: '有参考时 system 要追加禁令句（只用来解析指代，禁止写进摘要）');
      expect(r.inputTokens, 10);
    });

    test('没有参考时：system 与消息形状与过去逐字相同', () async {
      final sidecar = FakeSidecar()
        ..queueChunk('摘要')
        ..queueDone(stopReason: 'end_turn', inputTokens: 10, outputTokens: 5);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
      await provider.summarize(
          folded: [_msg('user', '正文一'), _msg('assistant', '正文二')], config: _config());

      debugPrint('[OBS] 无参考时的 system=${sidecar.lastSystemPrompt}');
      expect(sidecar.lastSystemPrompt, kSummarySystemPrompt,
          reason: '没有参考时 system 必须与过去逐字相同（不许带禁令句）');

      final sent = jsonDecode(sidecar.lastMessagesJson!) as List;
      debugPrint('[OBS] 无参考时的消息条数=${sent.length}');
      expect(sent.length, 3, reason: '过去就是"每条折叠消息一条 + 末尾指令一条"');
      expect((sent[0] as Map<String, dynamic>)['content'], 'USER: 正文一');
      expect((sent[1] as Map<String, dynamic>)['content'], 'ASSISTANT: 正文二');
      expect((sent[2] as Map<String, dynamic>)['content'], kSummarizeInstruction);
      expect(sidecar.lastMessagesJson, isNot(contains(kSummarizeTextHeader)),
          reason: '没有参考时不许出现任何抬头');
      expect(sidecar.lastMessagesJson, isNot(contains(kReferenceContextHeader)));
    });
  });

  group('ModelSummaryProvider — 摘要正文不许以角色标签开头（本变更新增）', () {
    // 2026-10-03 人工看质量时实测：5 条一级摘要里 3 条正文以 `ASSISTANT` / `ASSISTANT:`
    // 开头（模型把渲染用的 `ROLE: 正文` 前缀抄进了摘要）。修法是在 provider 出口削掉这
    // 一种形态，请求体一个字不改。
    test('标签 + 冒号 / 标签紧跟中文：三种实测形态都要削掉', () async {
      for (final pair in const [
        ['ASSISTANT用户是一名开发协作代理，目标是…', '用户是一名开发协作代理，目标是…'],
        ['ASSISTANT: 用户目标：对项目做重构', '用户目标：对项目做重构'],
        ['ASSISTANT:本次对话为重复循环的第240–320轮', '本次对话为重复循环的第240–320轮'],
      ]) {
        final sidecar = FakeSidecar()
          ..queueChunk(pair[0])
          ..queueDone(stopReason: 'end_turn', inputTokens: 10, outputTokens: 5);
        final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
        final r = await provider.summarize(
            folded: [_msg('user', '正文')], config: _config());
        debugPrint('[OBS] 角色标签：输入="${pair[0]}" 输出="${r.text}"');
        expect(r.text, pair[1], reason: '开头的角色标签必须削掉');
      }
    });

    test('二级合一那条路径同样削（两个方法都要覆盖）', () async {
      final sidecar = FakeSidecar()
        ..queueChunk('ASSISTANT: 合成结果')
        ..queueDone(stopReason: 'end_turn', inputTokens: 10, outputTokens: 5);
      final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
      final r = await provider.summarizeText(text: '两条一级摘要', config: _config());
      expect(r.text, '合成结果');
    });

    test('不许误伤：英文正文开头的 ASSISTANT、以及正文中间的标签都要原样保留', () async {
      for (final keep in const [
        'ASSISTANT worked on the config module and kept email untouched.',
        '这段摘要在正文里提到 ASSISTANT: 这个词，但它不在开头。',
      ]) {
        final sidecar = FakeSidecar()
          ..queueChunk(keep)
          ..queueDone(stopReason: 'end_turn', inputTokens: 10, outputTokens: 5);
        final provider = ModelSummaryProvider(sidecar: sidecar, resolver: _resolver());
        final r = await provider.summarize(
            folded: [_msg('user', '正文')], config: _config());
        debugPrint('[OBS] 必须原样保留："$keep" → "${r.text}"');
        expect(r.text, keep, reason: '只削开头那一种形态，别误伤正常措辞');
      }
    });
  });
}
