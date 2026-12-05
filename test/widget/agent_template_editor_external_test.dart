import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/services/agent_template_controller.dart';
import 'package:alias_agent/ui/agent_template_editor.dart';

/// Flutter 模板编辑器对 Codex provider 的只读分支（change
/// `add-external-harness-agent` 任务 9.5）。
void main() {
  const template = AgentTypeConfig(
    name: 'codex-writer',
    provider: 'codex-local',
    model: 'gpt-6.2-sol',
    systemPrompt: '你是 Codex 写作者。',
    thinkingEffort: 'ultra',
  );

  Future<void> pumpEditor(
    WidgetTester tester, {
    required Future<void> Function(AgentTemplateDraft) onSave,
    AgentTypeConfig? original = template,
  }) async {
    await tester.pumpWidget(MaterialApp(
      home: Scaffold(
        body: AgentTemplateEditor(
          original: original,
          providers: const ['codex-local', 'http-one'],
          availableTools: const ['read_file'],
          externalProviders: const {'codex-local'},
          onSave: onSave,
        ),
      ),
    ));
    await tester.pumpAndSettle();
  }

  testWidgets('Codex 模板：只读提示 + 保存禁用 + 展示模型/提示词/档位', (tester) async {
    var saved = 0;
    await pumpEditor(tester, onSave: (draft) async => saved++);

    expect(find.byKey(const ValueKey('template-editor-external-readonly')),
        findsOneWidget);
    expect(find.textContaining('请在 web 管理屏编辑'), findsWidgets,
        reason: '只读提示与模型 helper 都点名去 web 编辑');
    expect(
      tester
          .widget<FilledButton>(find.byKey(const ValueKey('save-template')))
          .onPressed,
      isNull,
      reason: '外部 provider 的模板不得在桌面端保存',
    );
    expect(
      tester
          .widget<TextField>(find.byKey(const ValueKey('template-model')))
          .controller!
          .text,
      'gpt-6.2-sol',
    );
    expect(
      tester
          .widget<TextField>(find.byKey(const ValueKey('template-system-prompt')))
          .controller!
          .text,
      '你是 Codex 写作者。',
    );
    // 点击保存不会触发回调（按钮禁用）。
    await tester.tap(find.byKey(const ValueKey('save-template')),
        warnIfMissed: false);
    await tester.pump();
    expect(saved, 0);
    // 不因为 HTTP 目录为空/密钥缺失误报（没有 provider 报错块）。
    expect(find.byKey(const ValueKey('template-editor-error')), findsNothing);
  });

  testWidgets('HTTP provider 的模板保存仍可用（逐字不变）', (tester) async {
    var saved = 0;
    await pumpEditor(
      tester,
      original: const AgentTypeConfig(
        name: 'http-template',
        provider: 'http-one',
        model: 'claude-x',
        systemPrompt: '你是 HTTP。',
        maxContextTokens: 200000,
        tools: [],
      ),
      onSave: (draft) async => saved++,
    );
    expect(find.byKey(const ValueKey('template-editor-external-readonly')),
        findsNothing);
    expect(
      tester
          .widget<FilledButton>(find.byKey(const ValueKey('save-template')))
          .onPressed,
      isNotNull,
    );
    await tester.tap(find.byKey(const ValueKey('save-template')));
    await tester.pumpAndSettle();
    expect(saved, 1);
  });
}
