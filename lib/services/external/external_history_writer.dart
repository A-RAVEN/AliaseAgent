// 外部事件的历史落库（change `add-external-harness-agent` 任务 5.2 / design D7）。
//
// 复用既有的 `MessageRepository` / `SessionRepository.touch`，不新造第二套历史表。
// 形状与内置 Agent 对齐：
//   - 群成员：thinking / 工具 ⇒ `private-to-author` 私有行（author = 成员 id）；
//     最终公开行**只存正文**，`tool_calls` 与 `thinking_json` 都是 NULL。
//   - 单聊：中间 assistant 行带 `toolCallsJson`（+ 当轮 thinking），最终 assistant 行
//     聚合整轮的 `toolCallsJson` / 最后一轮 `thinkingJson`（与内置分轮口径一致）。
import 'dart:convert';

import '../../models/message.dart';
import '../../models/tool_call_activity.dart';
import '../message_repository.dart';
import '../session_repository.dart';
import 'codex_event_translator.dart';

class ExternalHistoryWriter {
  ExternalHistoryWriter({
    required this.messageRepo,
    required this.sessionRepo,
    required this.sessionId,
    this.memberId,
  });

  final MessageRepository messageRepo;
  final SessionRepository sessionRepo;

  /// 消息写进哪个会话（群成员写组会话，单聊写自己的会话）。
  final String sessionId;

  /// 群成员 id；null = 单聊。
  final String? memberId;

  bool get isMember => memberId != null;

  /// 单聊：还没落库的 thinking 块（下一行中间消息 / 最终消息带走）。
  final List<Map<String, dynamic>> _thinkingBuffer = <Map<String, dynamic>>[];

  /// 整轮工具活动（最终单聊行要聚合；群成员的最终公开行不带）。
  final List<Map<String, dynamic>> _allToolActivities = <Map<String, dynamic>>[];

  /// 已开始、未结束的工具（ToolEnd 补齐 input）。
  final Map<String, ToolCallActivity> _pendingTools =
      <String, ToolCallActivity>{};

  int _inputTokens = 0;
  int _outputTokens = 0;

  /// reasoning 项 ⇒ 群成员立刻落一条 private thinking 行；单聊先缓冲。
  Future<void> recordThinking(ThinkingAction action) async {
    final block = <String, dynamic>{
      'type': 'thinking',
      'thinking': action.text,
    };
    if (isMember) {
      await _insertRow(
        content: '',
        thinkingJson: jsonEncode([block]),
        visibility: Message.visibilityPrivateToAuthor,
      );
      return;
    }
    _thinkingBuffer.add(block);
  }

  /// 工具开始：只记在内存里（ToolEnd 时落一行完整活动）。
  void recordToolStart(ToolStartAction action) {
    _pendingTools[action.id] = ToolCallActivity(
      id: action.id,
      toolName: action.toolName,
      input: action.input,
      status: ToolCallStatus.executing,
    );
  }

  /// 工具结束：落一行（群成员 private；单聊 public 中间行），并累计到整轮列表。
  Future<void> recordToolEnd(ToolEndAction action) async {
    final started = _pendingTools.remove(action.id);
    final activity = (started ??
            ToolCallActivity(
              id: action.id,
              toolName: action.toolName,
              input: const <String, dynamic>{},
            ))
        .copyWith(
      status: action.isError ? ToolCallStatus.error : ToolCallStatus.done,
      result: action.result,
    );
    _allToolActivities.add(activity.toJson());
    await _insertRow(
      content: '',
      toolCallsJson: jsonEncode([activity.toJson()]),
      thinkingJson: isMember ? null : _takeThinkingJson(),
      visibility: isMember
          ? Message.visibilityPrivateToAuthor
          : Message.visibilityPublic,
    );
  }

  /// usage 通知 ⇒ 最终行上的 input/output 计（缺失字段已被翻译器按 0 计）。
  void recordUsage(UsageAction action) {
    _inputTokens = action.inputTokens;
    _outputTokens = action.outputTokens;
  }

  /// 未知事件：写一条**可见**的文本行（群成员 private；单聊 public 中间行）。
  Future<void> recordUnknown(UnknownAction action) async {
    await _insertRow(
      content: '[外部事件] ${action.type}（${action.detail}）',
      visibility: isMember
          ? Message.visibilityPrivateToAuthor
          : Message.visibilityPublic,
    );
  }

  /// 写最终回复：单聊 = 助手消息；群成员 = 公开回复（只存正文）。
  ///
  /// 调用方负责"turn 失败/取消时不调用它"（失败路径 MUST NOT 写公开成功行）。
  Future<Message> writeFinal(String text) async {
    final thinkingJson = isMember ? null : _takeThinkingJson();
    final toolCallsJson = isMember
        ? null
        : (_allToolActivities.isEmpty
            ? null
            : jsonEncode(_allToolActivities));
    final message = await _insertRow(
      content: text,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      visibility: Message.visibilityPublic,
      role: 'assistant',
    );
    return message;
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<Message> _insertRow({
    required String content,
    String? toolCallsJson,
    String? thinkingJson,
    required String visibility,
    String role = 'assistant',
  }) async {
    final message = await messageRepo.insert(
      sessionId: sessionId,
      role: role,
      content: content,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      tokenCount: _inputTokens,
      outputTokenCount: _outputTokens,
      author: memberId,
      visibility: visibility,
    );
    await sessionRepo.touch(sessionId);
    return message;
  }

  String? _takeThinkingJson() {
    if (_thinkingBuffer.isEmpty) return null;
    final encoded = jsonEncode(_thinkingBuffer);
    _thinkingBuffer.clear();
    return encoded;
  }
}
