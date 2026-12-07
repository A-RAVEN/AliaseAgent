// 外部事件的历史落库（change `add-external-harness-agent` 任务 5.2 / design D7）。
//
// 复用既有的 `MessageRepository` / `SessionRepository.touch`，不新造第二套历史表。
// 形状与内置 Agent 对齐：
//   - 群成员：thinking / 工具 ⇒ `private-to-author` 私有行（author = 成员 id）；
//     最终公开行**只存正文**，`tool_calls` 与 `thinking_json` 都是 NULL。
//   - 单聊：中间 assistant 行带 `toolCallsJson`（+ 当轮 thinking），最终 assistant 行
//     聚合整轮的 `toolCallsJson` / 最后一轮 `thinkingJson`（与内置分轮口径一致）。
import 'dart:convert';
import 'dart:io';
import '../image_budget.dart';
import '../local_image_delivery.dart';
import '../generated_image_store.dart';

import '../../models/display_turn.dart';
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
    this.groupActivityRunId,
    this.workspace,
    String? userMessageId,
  }) : display = memberId == null && userMessageId != null
           ? DisplayTurn(userMessageId)
           : null;

  final MessageRepository messageRepo;
  final SessionRepository sessionRepo;

  /// 消息写进哪个会话（群成员写组会话，单聊写自己的会话）。
  final String sessionId;

  /// 群成员 id；null = 单聊。
  final String? memberId;
  final String? groupActivityRunId;
  final String? workspace;

  bool get isMember => memberId != null;
  final DisplayTurn? display;
  final _writtenParts = <String>{};
  final _thinkingParts = <Map<String, dynamic>>[];

  /// 单聊：还没落库的 thinking 块（下一行中间消息 / 最终消息带走）。
  final List<Map<String, dynamic>> _thinkingBuffer = <Map<String, dynamic>>[];

  /// 整轮工具活动（最终单聊行要聚合；群成员的最终公开行不带）。
  final List<Map<String, dynamic>> _allToolActivities =
      <Map<String, dynamic>>[];

  /// 已开始、未结束的工具（ToolEnd 补齐 input）。
  final Map<String, ToolCallActivity> _pendingTools =
      <String, ToolCallActivity>{};

  /// 已结束的工具 id：重复的结束通知不能再写一行 / 再计一次数。
  final Set<String> _completedToolIds = <String>{};

  /// 同一活动 id 的开始参数合并：先到的非空参数优先，后来者只补缺。
  static Map<String, dynamic> mergeToolInput(
    Map<String, dynamic> current,
    Map<String, dynamic> incoming,
  ) {
    if (incoming.isEmpty) return current;
    if (current.isEmpty) return Map<String, dynamic>.from(incoming);
    return <String, dynamic>{...current, ...incoming};
  }

  int _inputTokens = 0;
  int _outputTokens = 0;

  /// reasoning 项 ⇒ 群成员立刻落一条 private thinking 行；单聊先缓冲。
  Future<void> recordThinking(
    ThinkingAction action, {
    Map<String, dynamic>? displayPart,
  }) async {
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
    if (displayPart != null) _thinkingParts.add(displayPart);
  }

  /// 工具开始：只记在内存里（ToolEnd 时落一行完整活动）。
  ///
  /// 返回**新活动**（首次见到该 id）供实时回调使用；重复通知返回 null —— 调用方
  /// 不能因为同一条开始通知到两次就在界面/历史里多出一张卡（任务 1.2）。
  ToolCallActivity? recordToolStart(ToolStartAction action) {
    final existing = _pendingTools[action.id];
    if (existing != null) {
      _pendingTools[action.id] =
          existing.copyWith(input: mergeToolInput(existing.input, action.input));
      return null;
    }
    if (_completedToolIds.contains(action.id)) return null; // 迟到的开始：活动已结束
    final activity = ToolCallActivity(
      id: action.id,
      toolName: action.toolName,
      input: Map<String, dynamic>.from(action.input),
      status: ToolCallStatus.executing,
    );
    _pendingTools[action.id] = activity;
    display?.tool(action.id);
    return activity;
  }

  Future<List<ToolCallActivity>> cancelPendingGroupTools() async {
    if (!isMember) return const [];
    final cancelled = <ToolCallActivity>[];
    for (final pending in _pendingTools.values.toList()) {
      final result = await recordToolEnd(
        ToolEndAction(
          id: pending.id,
          toolName: pending.toolName,
          result: '因取消未取回结果（本轮被取消，该工具结果未取回）。',
          isError: true,
        ),
        cancelled: true,
      );
      if (result != null) cancelled.add(result);
    }
    return cancelled;
  }

  /// 工具结束：落一行（群成员 private；单聊 public 中间行），并累计到整轮列表。
  ///
  /// 返回落库的**同一条**活动（实时回调与 SQLite 回读因此一致）；重复的结束通知
  /// 返回 null，不重复写行。结束先于开始时按"参数不可用"落库，不伪造空参数。
  Future<ToolCallActivity?> recordToolEnd(ToolEndAction action,
      {bool cancelled = false}) async {
    if (!_completedToolIds.add(action.id)) return null;
    final native = action.nativeImage;
    if (native != null) {
      final store = GeneratedImageStore.current;
      String? id;
      final sources = [
        if (native.path != null) native.path!,
        ...nativeImageCandidates(native.threadId, action.id, memberId),
      ];
      for (final path in sources) {
        try {
          id = store.importBytes(sessionId, memberId, await store.localImageBytes(path));
          break;
        } on FileSystemException { continue; } on FormatException { continue; }
      }
      final encoded = native.base64;
      if (id == null && encoded != null && encoded.isNotEmpty &&
          encoded.length <= ((kMaxImageBytes + 2) ~/ 3) * 4) {
        try {
          id = store.importBytes(sessionId, memberId, base64Decode(encoded));
        } on FormatException { /* Display an unavailable result below. */ }
      }
      action = ToolEndAction(id: action.id, toolName: action.toolName,
        input: const {}, isError: id == null,
        result: id == null ? '无法读取 Codex 生成的图片文件' : jsonEncode({'attachment_id': id}));
    }
    final started = _pendingTools.remove(action.id);
    final endInput = action.input;
    final ToolCallActivity activity;
    if (started == null) {
      // 没有开始通知：结束通知自带的参数仍然可用；连它都没有才是"参数不可用"。
      activity = ToolCallActivity(
        id: action.id,
        toolName: action.toolName,
        input: endInput == null
            ? const <String, dynamic>{}
            : Map<String, dynamic>.from(endInput),
        inputAvailable: endInput != null,
        status: action.isError ? ToolCallStatus.error : ToolCallStatus.done,
        cancelled: cancelled,
        result: action.result,
      );
    } else {
      activity = started.copyWith(
        input: mergeToolInput(
          started.input,
          endInput ?? const <String, dynamic>{},
        ),
        status: action.isError ? ToolCallStatus.error : ToolCallStatus.done,
        cancelled: cancelled,
        result: action.result,
      );
    }
    _allToolActivities.add(activity.toJson());
    final toolPart = display?.tool(activity.id);
    await _insertRow(
      content: '',
      toolCallsJson: jsonEncode([
        {...activity.toJson(), 'runId': ?groupActivityRunId},
      ]),
      thinkingJson: isMember ? null : _takeThinkingJson(),
      displayParts: [
        ..._thinkingParts,
        ?toolPart,
      ],
      visibility: isMember
          ? Message.visibilityPrivateToAuthor
          : Message.visibilityPublic,
    );
    _thinkingParts.clear();
    return activity;
  }

  /// usage 通知 ⇒ 最终行上的 input/output 计（缺失字段已被翻译器按 0 计）。
  void recordUsage(UsageAction action) {
    _inputTokens = action.inputTokens;
    _outputTokens = action.outputTokens;
  }

  /// 未知事件：写一条**可见**的文本行（群成员 private；单聊 public 中间行）。
  Future<Message> recordUnknown(UnknownAction action) {
    final text = '[外部事件] ${action.type}（${action.detail}）';
    return _insertRow(
      content: text,
      displayParts: [?display?.standaloneText(text)],
      visibility: isMember
          ? Message.visibilityPrivateToAuthor
          : Message.visibilityPublic,
    );
  }

  /// 写最终回复：单聊 = 助手消息；群成员 = 公开回复（只存正文）。
  ///
  /// 调用方负责"turn 失败/取消时不调用它"（失败路径 MUST NOT 写公开成功行）。
  Future<Message> writeFinal(String text, {List<String> attachmentIds = const []}) async {
    final thinkingJson = isMember ? null : _takeThinkingJson();
    final toolCallsJson = isMember
        ? null
        : (_allToolActivities.isEmpty ? null : jsonEncode(_allToolActivities));
    final message = await _insertRow(
      attachmentIds: attachmentIds,
      content: text,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      // Completed items can correct deltas on either side of a tool call.
      displayParts: _unwrittenDisplayParts(),
      visibility: Message.visibilityPublic,
      role: 'assistant',
    );
    return message;
  }

  Future<Message?> writeDisplayRemainder() async {
    final parts = _unwrittenDisplayParts();
    if (parts.isEmpty) return null;
    return _insertRow(
      content: '',
      visibility: Message.visibilityPublic,
      displayParts: parts,
      thinkingJson: _takeThinkingJson(),
      toolCallsJson: _pendingTools.isEmpty
          ? null
          : jsonEncode(_pendingTools.values.map((tool) => tool.toJson()).toList()),
    );
  }

  // ---------------------------------------------------------------------------
  // 内部
  // ---------------------------------------------------------------------------

  Future<Message> _insertRow({
    List<String> attachmentIds = const [],
    required String content,
    String? toolCallsJson,
    String? thinkingJson,
    List<Map<String, dynamic>> displayParts = const [],
    required String visibility,
    String role = 'assistant',
  }) async {
    if (visibility == Message.visibilityPublic && role == 'assistant') {
      final delivery = await prepareImageMessage(content, sessionId, memberId, displayParts,
          workspace: workspace, ids: attachmentIds);
      content = delivery.text;
      attachmentIds = delivery.ids;
      displayParts = delivery.parts;
    }
    final message = await messageRepo.insert(
      attachmentIds: attachmentIds,
      sessionId: sessionId,
      role: role,
      content: content,
      toolCallsJson: toolCallsJson,
      thinkingJson: thinkingJson,
      displayPartsJson: displayParts.isEmpty ? null : jsonEncode(displayParts),
      tokenCount: _inputTokens,
      outputTokenCount: _outputTokens,
      author: memberId,
      visibility: visibility,
    );
    _writtenParts.addAll(displayParts.map((part) => part['id'] as String));
    await sessionRepo.touch(sessionId);
    return message;
  }

  List<Map<String, dynamic>> _unwrittenDisplayParts() => [
        for (final part in display?.partsSince(0) ?? const <Map<String, dynamic>>[])
          if (!_writtenParts.contains(part['id'])) part,
      ];

  String? _takeThinkingJson() {
    if (_thinkingBuffer.isEmpty) return null;
    final encoded = jsonEncode(_thinkingBuffer);
    _thinkingBuffer.clear();
    return encoded;
  }
}
