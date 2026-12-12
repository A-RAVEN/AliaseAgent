// 外部轮的输入装配（change `add-external-harness-agent` 任务 4.3 / design D3）。
//
// 供 `ExternalHarnessRunner` 调用：首轮用 bootstrap 情境（4.2），之后用增量（4.1）。
// **水位只在 turn/completed 成功后写库**：本类只计算 `ExternalTurnPlan.watermark`，
// 真正的写库在 `commitGroupMember` / `commitSession`，由 runner 在成功路径调用。
import 'dart:async';
import 'dart:math' as math;

import '../../models/group_member.dart';
import '../../models/message.dart';
import '../../models/session.dart';
import '../group_member_repository.dart';
import '../message_repository.dart';
import '../session_repository.dart';
import 'bootstrap_prompt.dart';
import '../public_image_context.dart';
import 'external_delivery.dart';

/// 一次外部 turn 的输入计划。
class ExternalTurnPlan {
  const ExternalTurnPlan({
    required this.threadId,
    required this.isBootstrap,
    required this.text,
    required this.watermark,
  });

  /// 已持久化的 native thread id（null = 还没起过 thread ⇒ 本轮是 bootstrap）。
  final String? threadId;

  final bool isBootstrap;

  /// 发给 App Server 的 turn 输入。
  final String text;

  /// turn 成功后要写回的 `external_last_seq`（失败时**不要**用它写库）。
  final int? watermark;
}

/// 外部轮的输入装配器。
class ExternalTurnAssembler {
  const ExternalTurnAssembler({
    required this.messageRepo,
    required this.sessionRepo,
    required this.memberRepo,
  });

  final MessageRepository messageRepo;
  final SessionRepository sessionRepo;
  final GroupMemberRepository memberRepo;

  /// 群成员的一轮输入。
  ///
  /// [roster] 是该组**全部**成员（含已移除：历史行的归属还要解析显示名）；bootstrap
  /// 的名册只列未移除成员。触发消息由调用方给出（它通常已写进 messages 表，本轮
  /// bootstrap 会把它写进情境，水位也会跨过它）。
  Future<ExternalTurnPlan> planForGroupMember({
    required Session group,
    required GroupMember member,
    required List<GroupMember> roster,
    required String workspace,
    String? triggerMessage,
    bool forceBootstrap = false,
  }) async {
    // 从库里重读成员行：外部状态是持久事实，不能拿调用方手里的旧快照。
    final current = await memberRepo.get(member.id) ?? member;
    final watermark = current.externalLastSeq;
    final rows = await _loadRowsAfter(group.id, watermark,
        through: Zone.current[#aliasGroupVisibilitySeq] as int?);
    final maxSeq = _maxSeq(rows) ?? watermark;
    final displayNames = <String, String>{
      for (final member in roster) member.id: member.name,
    };

    final bootstrap = forceBootstrap || current.externalThreadId == null;
    if (bootstrap) {
      final latestImage = rows.reversed
          .where(
            (row) =>
                row.author != member.id &&
                publicImageReferenceNote(row) != null,
          )
          .firstOrNull;
      final activeNames = <String>[
        for (final member in roster)
          if (!member.isRemoved) member.name,
      ];
      return ExternalTurnPlan(
        threadId: null,
        isBootstrap: true,
        text: [
          buildBootstrapPrompt(
            isGroup: true,
            groupName: group.title,
            workspace: workspace,
            rosterDisplayNames: activeNames,
            triggerMessage: triggerMessage,
          ),
          if (latestImage != null)
            '${displayNames[latestImage.author] ?? latestImage.author}：${publicImageReferenceNote(latestImage)}',
        ].join('\n'),
        watermark: maxSeq,
      );
    }

    final increment = assembleGroupIncrement(
      rows: rows,
      watermark: watermark,
      memberId: current.id,
      displayNames: displayNames,
    );
    return ExternalTurnPlan(
      threadId: current.externalThreadId,
      isBootstrap: false,
      text: increment.text,
      watermark: increment.watermark,
    );
  }

  /// 单聊的一轮输入。
  Future<ExternalTurnPlan> planForSingle({
    required Session session,
    required String workspace,
    String? triggerMessage,
    bool forceBootstrap = false,
  }) async {
    final current = await sessionRepo.get(session.id) ?? session;
    final watermark = current.externalLastSeq;
    final rows = await _loadRowsAfter(session.id, watermark);
    final maxSeq = _maxSeq(rows) ?? watermark;

    if (forceBootstrap || current.externalThreadId == null) {
      return ExternalTurnPlan(
        threadId: null,
        isBootstrap: true,
        text: buildBootstrapPrompt(
          isGroup: false,
          workspace: workspace,
          triggerMessage: triggerMessage,
        ),
        watermark: maxSeq,
      );
    }

    final increment = assembleSingleChatIncrement(
      rows: rows,
      watermark: watermark,
    );
    return ExternalTurnPlan(
      threadId: current.externalThreadId,
      isBootstrap: false,
      text: increment.text,
      watermark: increment.watermark,
    );
  }

  /// turn 成功后写群成员的外部状态（thread id + 水位一起写）。
  Future<void> commitGroupMember({
    required String memberId,
    required String threadId,
    required int? watermark,
  }) =>
      memberRepo.updateExternalState(
        memberId,
        threadId: threadId,
        lastSeq: watermark,
      );

  /// turn 成功后写单聊会话的外部状态。
  Future<void> commitSession({
    required String sessionId,
    required String threadId,
    required int? watermark,
  }) =>
      sessionRepo.updateExternalState(
        sessionId,
        threadId: threadId,
        lastSeq: watermark,
      );

  Future<List<Message>> _loadRowsAfter(String sessionId, int? watermark,
      {int? through}) async {
    final after = watermark ?? 0;
    if (through != null && through <= after) return [];
    final raw = through == null
        ? await messageRepo.queryRawAfterSeq(sessionId, after)
        : await messageRepo.queryRawInRange(sessionId, after + 1, through);
    return [for (final row in raw) Message.fromRow(row)];
  }

  static int? _maxSeq(List<Message> rows) {
    int? maxSeq;
    for (final row in rows) {
      final seq = row.seq;
      if (seq == null) continue;
      maxSeq = maxSeq == null ? seq : math.max(maxSeq, seq);
    }
    return maxSeq;
  }
}
