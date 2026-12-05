// bootstrap 情境（change `add-external-harness-agent` 任务 4.2 / design D3、D4）。
//
// 新 thread 的第一条 turn 输入：单聊/群名、当前工作区、群名册（**只含显示名**）、当前
// 触发它的公开消息（若有）。**人格不在这里**（由 thread/start 的 developerInstructions
// 承载）；这里也不出现模板名/角色名（身份只用显示名）。
//
// 文本明确写「更早的 native 历史不在本 thread 里」：bootstrap 不是"最近 N 条"窗口，
// 更早的公开上下文由共享工作区的文件与后续增量承担。
library;

/// 历史边界的固定句（测试与用户文档引用同一句，改一处两边一起变）。
const String kBootstrapHistoryBoundary =
    '更早的 native 历史不在本 thread 里：本 thread 从上面的情境与触发消息开始，'
    '之前发生的对话不在其中。';

/// 组装一条 bootstrap 情境文本。
///
/// [rosterDisplayNames] 只放**显示名**（不含模板名/角色名）；[triggeredByName] 可选，
/// 用来给触发消息加归属前缀（例如「用户」或成员显示名）。
String buildBootstrapPrompt({
  required bool isGroup,
  String? groupName,
  required String workspace,
  List<String> rosterDisplayNames = const <String>[],
  String? triggerMessage,
  String? triggeredByName,
}) {
  final lines = <String>[
    if (isGroup)
      '【情境】你正在参与群聊'
          '${groupName == null || groupName.trim().isEmpty ? '' : '「${groupName.trim()}」'}。'
    else
      '【情境】你正在与用户单聊。',
    '【工作区】$workspace',
    if (isGroup && rosterDisplayNames.isNotEmpty)
      '【群成员】${rosterDisplayNames.join('、')}',
  ];
  final message = triggerMessage?.trim();
  if (message != null && message.isNotEmpty) {
    final by = triggeredByName?.trim();
    lines.add(by != null && by.isNotEmpty
        ? '【触发消息】$by：$message'
        : '【触发消息】$message');
  }
  lines.add('【历史边界】$kBootstrapHistoryBoundary');
  return lines.join('\n');
}
