import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// 外部 harness 文档守卫（change `add-external-harness-agent` 任务 10.6）。
///
/// 一条命令同时核对：
///   ① provider 的 `kind` / `command` / 两个超时键在 `ProviderConfig.fromJson` 与
///      `configuration.md` 的 providers 示例里；
///   ② 文档写「Claude Code 不支持」且不出现「支持 Claude Code」；
///   ③ 文档不再出现 `external_harness` 顶层块，也不给模板加 `kind`；
///   ④ 群聊文档的「外部」文案在产品代码里真的 grep 得到。
void main() {
  String read(String path) => File(path).readAsStringSync();

  test('provider 键、能力声明与界面文案：文档与代码双向对得上', () {
    final providerConfig = read('lib/models/provider_config.dart');
    final configuration = read('Docs/user-guide/configuration.md');
    final externalDoc = read('Docs/user-guide/external-harness-agent.md');
    final groupDoc = read('Docs/user-guide/group-chat.md');
    final readme = read('README.md');

    // ① provider 条目的四个配置键：代码解析路径 ↔ 配置文档。
    for (final key in const [
      'kind',
      'command',
      'startup_timeout_ms',
      'shutdown_timeout_ms',
    ]) {
      // ignore: avoid_print
      print('[① 配置键] $key：'
          '代码=${providerConfig.contains("'$key'")} '
          '文档=${configuration.contains('"$key"')}');
      expect(providerConfig, contains("'$key'"),
          reason: 'ProviderConfig.fromJson 必须解析 $key');
      expect(configuration, contains('"$key"'),
          reason: 'configuration.md 的 providers 示例/键表必须写出 $key');
    }
    expect(configuration, contains('"providers"'),
        reason: '配置键必须在 providers 示例里出现');

    // ② 能力声明：只支持 Codex，Claude Code 明确不支持。
    // ignore: avoid_print
    print('[② 能力] 文档含「Claude Code 不支持」='
        '${externalDoc.contains('Claude Code 不支持')}');
    expect(externalDoc, contains('Claude Code 不支持'));
    expect(
      RegExp(r'(?<!不)支持 Claude Code').hasMatch(externalDoc),
      isFalse,
      reason: '不得声称支持 Claude Code（「不支持」是唯一允许的写法）',
    );
    expect(externalDoc, contains('Gemini'),
        reason: 'Gemini 后续支持要说清楚');

    // ③ 不再出现 external_harness 顶层块 / 模板级 kind。
    final allDocs = [
      for (final entity in Directory('Docs/user-guide').listSync())
        if (entity is File && entity.path.endsWith('.md')) entity.path,
      'README.md',
    ];
    for (final path in allDocs) {
      final text = read(path);
      expect(text, isNot(contains('external_harness')),
          reason: '$path 不得再出现 external_harness 顶层块');
      final typesAt = text.indexOf('"agent_types"');
      if (typesAt >= 0) {
        // 只在该 JSON 代码块内判断（同一文档后面的 provider 示例也有 "kind"）。
        final blockStart = text.lastIndexOf('```', typesAt);
        final blockEnd = text.indexOf('```', typesAt);
        final slice = blockStart >= 0 && blockEnd > blockStart
            ? text.substring(blockStart, blockEnd)
            : text.substring(typesAt, (typesAt + 1200).clamp(0, text.length));
        // ignore: avoid_print
        print('[③ 模板 kind] $path 的 agent_types 代码块含 "kind"='
            '${slice.contains('"kind"')}');
        expect(slice, isNot(contains('"kind"')),
            reason: '$path 的 agent_types 示例不得有模板级 kind');
      }
    }
    expect(externalDoc, isNot(contains('模板级 `kind`')),
        reason: '新文档不描述模板级 kind 字段');

    // ④ 2026-12-05 用户裁定后的新口径：外部成员可任群主、应用工具经桥真实暴露。
    // 旧口径（「不能担任群主」「工具不适用 / 工具由外部 harness 自带」）必须从所有
    // 用户文档消失；新口径必须能被 grep 到。任何一条被改回旧文案，这里就红。
    final toolsBrowserDoc = read('Docs/user-guide/tools-browser.md');
    final templatesDoc = read('Docs/user-guide/agent-templates.md');
    final allUserDocs = [
      for (final entity in Directory('Docs/user-guide').listSync())
        if (entity is File && entity.path.endsWith('.md')) read(entity.path),
      readme,
    ];
    for (final old in const [
      '外部成员暂不能担任群主',
      '不能担任群主',
      '工具由外部 harness 自带',
      '工具不适用',
    ]) {
      for (final text in allUserDocs) {
        // ignore: avoid_print
        print('[④ 旧口径]「$old」仍在= ${text.contains(old)}');
        expect(text, isNot(contains(old)),
            reason: '用户文档不得再出现旧口径「$old」（2026-12-05 用户裁定已废除）');
      }
    }
    final groupAndExternal = '$groupDoc\n$externalDoc';
    for (final anchor in const [
      '外部成员当群主',
      'group_route',
      '工具经 MCP 桥暴露',
    ]) {
      // ignore: avoid_print
      print('[④ 新口径]「$anchor」= ${groupAndExternal.contains(anchor)}');
      expect(groupAndExternal, contains(anchor),
          reason: '群聊/外部文档必须写清新口径「$anchor」');
    }
    expect(toolsBrowserDoc, contains('Codex'),
        reason: '浏览器工具文档必须说明外部成员可用');
    expect(toolsBrowserDoc, contains('MCP 桥'));
    expect(templatesDoc, contains('工具勾选保留'));
    // 新口径必须由产品代码兜底（不是只有文档在说）。
    final mcpServer = read('lib/services/external/mcp_server.dart');
    final routeBridge = read('lib/services/external/group_route_bridge.dart');
    // ignore: avoid_print
    print('[④ 代码] ExternalToolBridge=${mcpServer.contains('ExternalToolBridge')} '
        'group_route=${routeBridge.contains('groupRouteErrorResult')}');
    expect(mcpServer, contains('ExternalToolBridge'));
    expect(routeBridge, contains('groupRouteErrorResult'));

    // README 索引确实链到新文档。
    expect(readme, contains('external-harness-agent.md'));
    expect(File('Docs/user-guide/external-harness-agent.md').existsSync(), isTrue);
  });
}
