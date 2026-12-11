@Tags(['live'])
library;

import 'dart:convert';
import 'dart:io';

import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/group_prompts.dart';
import 'package:alias_agent/services/group_view_projection.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:alias_agent/services/sidecar_bridge.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final configPath =
      Platform.environment['ALIAS_PERSPECTIVE_GENERATION_CONFIG'];
  test(
    'DeepSeek generates projectable group summaries at L1 and L2',
    () async {
      final config = AppConfig.fromJson(
        jsonDecode(await File(configPath!).readAsString())
            as Map<String, dynamic>,
      );
      final template = config.agentTypes.values.firstWhere(
        (template) => template.model.toLowerCase().contains('deepseek'),
      );
      final provider = ModelSummaryProvider(
        sidecar: SidecarBridge.instance,
        resolver: ProviderResolver(config),
      );
      const session = 'live-perspective-generation';
      await SidecarBridge.instance.ensureContext(session);
      addTearDown(() => SidecarBridge.instance.disposeContext(session));
      const member = 'member-lin';
      const quote = '你[小林]负责乙方的文件';
      Message row(
        int seq,
        String text, {
        String? author,
        String? toolCallsJson,
      }) => Message(
        id: 'm$seq',
        seq: seq,
        sessionId: session,
        role: author == null ? 'user' : 'assistant',
        content: text,
        createdAt: seq,
        author: author,
        toolCallsJson: toolCallsJson,
        visibility: toolCallsJson == null
            ? Message.visibilityPublic
            : Message.visibilityPrivateToAuthor,
      );
      final view = GroupViewProjection.project(
        raw: [
          row(1, '请逐字保留这句错误示例原话「$quote」。实际分工是小林只负责甲方文件 a.txt，小周只负责乙方文件 b.txt。'),
          row(2, '我认领甲方文件 a.txt。', author: member),
          row(3, '我报告已修改乙方文件 b.txt，但没有在群里展示工具回执。', author: 'member-zhou'),
          row(
            4,
            '',
            author: member,
            toolCallsJson: jsonEncode([
              {
                'id': 'call-1',
                'toolName': 'write_file',
                'input': {'path': 'a.txt'},
                'result': '失败：权限拒绝',
              },
            ]),
          ),
          row(5, '我尝试写 a.txt 失败了，尚未完成。', author: member),
        ],
        memberId: member,
        displayNames: const {member: '小林', 'member-zhou': '小周'},
      );
      final levelOne = await provider.summarizeWithinWindow(
        folded: view.messages,
        config: template,
        contextWindow: 10000,
        sessionId: session,
        systemPromptSuffix: kGroupSummaryPromptSuffix,
        perspectiveMemberId: member,
        perspectiveName: '小林',
      );
      final levelTwo = await provider.summarizeTextBatches(
        parts: [
          jsonEncode({
            'text': levelOne.text,
            'parts': levelOne.perspective!.typedParts,
          }),
          jsonEncode({
            'text': '用户要求继续原分工，并保留错误示例原话「$quote」。',
            'parts': ['用户要求继续原分工，并保留错误示例原话「$quote」。'],
          }),
        ],
        config: template,
        contextWindow: 10000,
        sessionId: session,
        perspectiveMemberId: member,
        perspectiveName: '林队长',
      );
      for (final (level, name, result) in [
        (1, '小林', levelOne),
        (2, '林队长', levelTwo),
      ]) {
        final metadata = jsonDecode(jsonEncode(result.perspective!.toJson()));
        final restored = SummaryPerspective.restore(
          result.text,
          member,
          metadata,
        )!;
        stdout.writeln('L$level canonical: ${result.text}');
        stdout.writeln('L$level action: ${restored.actionText}');
        expect(result.text, contains('你[$name]'));
        expect(restored.actionText, contains(quote));
        final canonicalNarration = result.text.replaceAll(quote, '');
        final actionNarration = restored.actionText.replaceAll(quote, '');
        final parts = restored.typedParts;
        final assignments = <({String pronoun, String clause})>[];
        for (var i = 0; i + 1 < parts.length; i++) {
          final self = parts[i];
          final following = parts[i + 1];
          if (self is! Map<String, String> || following is! String) continue;
          final clause = following.split(RegExp(r'[。！？；;，,\n]')).first;
          if (RegExp(r'负责|认领|承担|处理|分工|分配|接手|接下|包办|任务|管').hasMatch(clause) &&
              (clause.contains('甲方') || clause.contains('a.txt'))) {
            assignments.add((pronoun: self['self']!, clause: clause));
          }
        }
        expect(assignments, isNotEmpty, reason: 'L$level 本人分工或认领须由 self 标记引领');
        for (final assignment in assignments) {
          expect(
            canonicalNarration,
            contains('${assignment.pronoun}[$name]${assignment.clause}'),
          );
          expect(
            actionNarration,
            contains('${assignment.pronoun}${assignment.clause}'),
          );
        }
        expect(actionNarration, isNot(contains(name)));

        expect(restored.actionText, contains('小周'));
        expect(restored.actionText, contains('a.txt'));
        expect(restored.actionText, contains('b.txt'));
        expect(restored.actionText, contains('权限拒绝'));
      }
    },
    skip: configPath == null
        ? 'Set ALIAS_PERSPECTIVE_GENERATION_CONFIG to an isolated live config.'
        : false,
  );
}
