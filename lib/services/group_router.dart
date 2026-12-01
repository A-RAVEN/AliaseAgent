// 群主路由的**可归因记录 + 调用实现**（change `group-smart-routing` D2 / D4 / D7）。
//
// 本文件分三段落，与任务序一致：
//   - 任务 1.2：`group.chain.routingDecisions` 的数组项类型（RPC 契约的 additive 字段；
//     `steps` 的封闭枚举不动，路由记录**不进 steps**）；
//   - 任务 2.1：路由调用（输入装配 / 独立 handle / 无状态 / token 计量）；
//   - 任务 2.2 / 2.3：输出解析与校验、纠正重试与可见降级。
//
// 关键口径（design D2）：
//   - 以**群主的生效 provider/model + 生效提示词**执行（模板 + 覆盖层；生效配置由
//     调用方经 `agent_factory.resolveCandidate` 解析后经 [GroupRouterConfigResolver]
//     交进来——解析路径只有一条，测试可注入同形状的桩）；
//   - 输入只含**显示名**：模板名 / 角色名 MUST NOT 进模型请求（与「成员自我身份锚」的
//     `agentTypeName` 禁入口径一致）。成员名单**只从 `member.name` 渲染**；
//   - **无状态**：不复用群主成员的会话视图 / 历史、不写任何消息行、无持久状态；
//   - 独立 handle（`<groupId>::_router`）经 sidecar 网关调用，避免与群主在途成员轮
//     共享 `_chains` 串行闸门与 `cancelRequest(handle)` 的误伤面。
import 'dart:convert';

import '../models/group_member.dart';
import '../models/message.dart';
import '../models/session.dart';
import 'group_reaction.dart' show kMaxGroupReactRetries;
import 'logging.dart';
import 'message_repository.dart';
import 'sidecar_bridge.dart';

/// 路由输入里"最近若干条公开行"的条数。
///
/// **实现起点 5**：无既有出处（design D2 / Open Questions 明确挂账）；live 观察后按实测
/// 回填依据。它不是配置键，也不当定论。
const int kGroupRouterRecentPublicLines = 5;

/// 路由指令段（拼在群主生效提示词之后；design D2 的措辞按「宁缺毋滥」写）。
///
/// 写成代码常量：单测 / live 能逐字断言「指令里真的要求了严格 JSON 与宁缺毋滥」。
const String kGroupRouterInstruction = '你是本群的群主，负责**发言编排**（不是发言本身）：'
    '这一轮你要判断群里刚出现的这条消息该由哪些成员回应。'
    '只选与该消息**实质相关**的成员，宁缺毋滥——没有相关成员就选空数组，'
    '这比让无关成员陪聊更好。'
    '成员名单只给显示名；输出里的名字必须与名单**逐字一致**'
    '（不要写模板名、角色名或成员 id）。'
    '输出**严格 JSON**，只有这一个对象：{"react": ["显示名", ...]}'
    '（数组有序 = 回应优先级；可以是空数组 []）。'
    '不要输出解释、不要输出代码块、不要在 JSON 前后写任何文字。';

/// 路由输出非法时回投给模型的**纠正消息**（D4：按 `kMaxGroupReactRetries` 重试）。
///
/// 与 `group_react` 的纠正先例同形态：点名错误 + 明确形状 + 明确"只输出 JSON"。
String kGroupRouterCorrectionPrompt(String error) =>
    '你上一次的输出无法使用（$error）。请**纠正**后重答：'
    '只输出严格 JSON：{"react": ["显示名", ...]}；'
    '名字必须与成员名单逐字一致（不要写模板名、角色名或 id），'
    '无人需要回应就输出 {"react": []}。'
    '不要解释、不要代码块、不要在 JSON 前后写任何文字。';

/// 群主生效配置（路由调用只需要这四项）。
///
/// 生产由 `GroupService` 用 `AgentFactory.resolveCandidate(owner.templateName,
/// overrides: owner.overrides)` 组装（模板 + 覆盖层 → 生效 provider/model/提示词），
/// 单测直接构造同形状的桩：解析只有一条路径，不在这里另写一套。
class GroupRouterOwnerConfig {
  const GroupRouterOwnerConfig({
    required this.model,
    required this.apiKey,
    required this.baseUrl,
    required this.systemPrompt,
  });

  final String model;
  final String apiKey;
  final String baseUrl;

  /// 群主模板的**生效提示词**（模板 + 覆盖层追加）。
  final String systemPrompt;
}

/// 成员 → 群主生效配置的解析器（生产实现 = `AgentFactory.resolveCandidate`）。
typedef GroupRouterConfigResolver = GroupRouterOwnerConfig Function(
    GroupMember owner);

/// 一次路由调用的原始结果（未解析）。
class GroupRouterCallResult {
  const GroupRouterCallResult({
    required this.text,
    this.error,
    this.inputTokens = 0,
    this.outputTokens = 0,
  });

  final String text;

  /// 调用失败的可归因原因（provider 错误 / 超时 / 桥抛错）；成功后为 null。
  final String? error;

  final int inputTokens;
  final int outputTokens;

  bool get isFailed => error != null;
}

/// 路由解析结果：成功（有序 memberId）或非法（可归因原因）。
class GroupRouterParse {
  const GroupRouterParse.ok(this.memberIds) : error = null;

  const GroupRouterParse.invalid(this.error) : memberIds = const [];

  /// 选中的成员 id（有序 = 起跑优先级；空数组 = 无人需要反应，**合法**）。
  final List<String> memberIds;

  /// 非法的可归因原因（未知成员名 / 不是 JSON / 形状不对）。
  final String? error;

  bool get isOk => error == null;
}

/// 解析路由输出（任务 2.2）。
///
/// 口径：
///   - 允许模型把 JSON 包在 **一个** 代码块里（` ```json … ``` `）——实测常见；除此之外
///     前后带任何文字都算非法（"严格 JSON"）；
///   - 必须是对象，且 `react` 是字符串数组；额外键忽略（模型噪声不该触发重试）；
///   - 每个名字必须**逐字**命中一个**未移除**成员的显示名；未知名字 = 非法；
///   - 重复名字去重（保持首次出现顺序）；`{"react": []}` 合法。
GroupRouterParse parseGroupRouterOutput(
  String text,
  List<GroupMember> members,
) {
  final raw = text.trim();
  if (raw.isEmpty) {
    return const GroupRouterParse.invalid('输出为空');
  }
  final body = _stripSingleCodeFence(raw);
  if (body == null) {
    return const GroupRouterParse.invalid('输出不是严格 JSON（JSON 前后不得有其它文字）');
  }
  Object? decoded;
  try {
    decoded = jsonDecode(body);
  } on FormatException catch (error) {
    return GroupRouterParse.invalid('不是合法 JSON：${error.message}');
  }
  if (decoded is! Map) {
    return const GroupRouterParse.invalid('输出必须是 JSON 对象 {"react": [...]}');
  }
  if (!decoded.containsKey('react')) {
    return const GroupRouterParse.invalid('JSON 对象缺少 "react" 字段');
  }
  final react = decoded['react'];
  if (react is! List) {
    return const GroupRouterParse.invalid('"react" 必须是字符串数组');
  }
  final nameToMember = <String, GroupMember>{
    for (final member in members)
      if (!member.isRemoved) member.name: member,
  };
  final selected = <String>[];
  for (final entry in react) {
    if (entry is! String) {
      return const GroupRouterParse.invalid('"react" 里出现了非字符串项');
    }
    final name = entry.trim();
    if (name.isEmpty) {
      return const GroupRouterParse.invalid('"react" 里出现了空名字');
    }
    final member = nameToMember[name];
    if (member == null) {
      // 未知名字 = 非法（spec）：纠正重试后仍非法就降级全员。
      return GroupRouterParse.invalid('未知成员名「$name」（不在本群未移除成员名单里）');
    }
    if (!selected.contains(member.id)) selected.add(member.id);
  }
  return GroupRouterParse.ok(selected);
}

/// 只剥**一个**包裹整段输出的代码块（` ```json … ``` `）；其它形态原样返回。
///
/// 这不是放宽"严格 JSON"：代码块内的内容仍必须能被 `jsonDecode` 吃下，且块外不得有
/// 任何文字（首尾各一个围栏、无其它内容才剥）。
String? _stripSingleCodeFence(String text) {
  if (!text.startsWith('```')) return text;
  final firstNewline = text.indexOf('\n');
  if (firstNewline < 0) return null;
  if (!text.endsWith('```')) return null;
  final inner = text.substring(firstNewline + 1, text.length - 3).trim();
  return inner.isEmpty ? null : inner;
}

/// 一次群主路由决策的**可归因记录**（`group.chain.routingDecisions` 的数组项；
/// change `group-smart-routing` D7 / 任务 1.2）。
///
/// 字段与 spec 一一对应：`{triggerSeq, ownerMemberId, selectedMemberIds, fallback,
/// reason, model, inputTokens, outputTokens}`。`reason` 是**可空字符串**——降级原因 /
/// 选空说明；无话可说时是 null（不是缺键）。
class GroupRoutingDecision {
  const GroupRoutingDecision({
    required this.triggerSeq,
    required this.ownerMemberId,
    required this.selectedMemberIds,
    required this.fallback,
    this.reason,
    required this.model,
    this.inputTokens = 0,
    this.outputTokens = 0,
  });

  /// 这次决策对应哪条公开消息的 seq（安静态定向轮不经过路由，所以不会为 null）。
  final int? triggerSeq;

  /// 执行这次路由的群主成员 id。
  final String ownerMemberId;

  /// 被选中成员的 id（**有序** = 起跑优先级）；降级时是全组成员。
  final List<String> selectedMemberIds;

  /// true = 本次是**可见降级**（非法输出重试后仍非法 / 调用失败）：全员可反应。
  final bool fallback;

  /// 降级原因 / 选空说明（可空）。
  final String? reason;

  /// 实际使用的模型（群主生效 model）。
  final String model;

  /// 路由调用的实测 token 计量（多次纠正重试时累计）。
  final int inputTokens;
  final int outputTokens;

  Map<String, dynamic> toJson() => {
        'triggerSeq': triggerSeq,
        'ownerMemberId': ownerMemberId,
        'selectedMemberIds': List<String>.unmodifiable(selectedMemberIds),
        'fallback': fallback,
        'reason': reason,
        'model': model,
        'inputTokens': inputTokens,
        'outputTokens': outputTokens,
      };
}

/// 群主路由调用（任务 2.1 / 2.2 / 2.3）。
///
/// 无状态：每次 [route] 都独立装配请求、独立调用；不读群主成员的视图 / 历史，不写库。
class GroupRouter {
  GroupRouter({
    required this.sidecar,
    required this.messageRepo,
    required this.resolveOwner,
  });

  final ISidecar sidecar;
  final MessageRepository messageRepo;
  final GroupRouterConfigResolver resolveOwner;

  /// 路由调用的独立 handle（D2）：`<groupId>::_router`。
  ///
  /// 不复用群主成员的 handle —— 那会与它在途的成员轮共享同一个 sidecar 串行闸门，
  /// 也会让 `cancelRequest(handle)` 误伤（群主取消自己的发言不该连带取消路由）。
  static String handleFor(String groupId) => '$groupId::_router';

  /// 执行一次路由：返回**决策记录**（含 fallback / reason / 计量）。
  ///
  /// 2.1 口径：装配输入 → 一次调用 → 解析；非法/失败先抛 [GroupRouterException]
  /// （任务 2.3 把它换成纠正重试 + 可见降级）。
  Future<GroupRoutingDecision> route({
    required Session group,
    required GroupMember owner,
    required List<GroupMember> allMembers,
    required int triggerSeq,
  }) async {
    final ownerConfig = resolveOwner(owner);
    final activeMembers = [
      for (final member in allMembers)
        if (!member.isRemoved) member,
    ];
    final allNames = {
      for (final member in allMembers) member.id: member.name,
    };
    final rows = await messageRepo.queryBySession(group.id);
    final publicRows = [
      for (final row in rows)
        if (row.visibility == Message.visibilityPublic && row.seq != null)
          row,
    ];
    final beforeTrigger = [
      for (final row in publicRows)
        if (row.seq! < triggerSeq) row,
    ];
    final recent = beforeTrigger.length > kGroupRouterRecentPublicLines
        ? beforeTrigger.sublist(
            beforeTrigger.length - kGroupRouterRecentPublicLines)
        : beforeTrigger;
    final triggerRow = publicRows.where((row) => row.seq == triggerSeq).isEmpty
        ? null
        : publicRows.firstWhere((row) => row.seq == triggerSeq);

    final userBlock = _buildUserBlock(
      triggerSeq: triggerSeq,
      activeMembers: activeMembers,
      allNames: allNames,
      recent: recent,
      triggerRow: triggerRow,
    );
    final systemPrompt = [
      if (ownerConfig.systemPrompt.trim().isNotEmpty)
        ownerConfig.systemPrompt.trim(),
      kGroupRouterInstruction,
    ].join('\n\n');

    // 上下文：独立 handle 必须存在才能发请求（真实 sidecar 对未知 handle 回
    // unknown_context）。工作区沿用组的设置值；路由不调工具，不存在越界读。
    await sidecar.ensureContext(
      handleFor(group.id),
      defaultWorkspace: group.workspace,
    );

    final messages = <Map<String, dynamic>>[
      {'role': 'user', 'content': userBlock},
    ];
    final allActiveIds = [for (final member in activeMembers) member.id];
    var inputTokens = 0;
    var outputTokens = 0;
    var attempts = 0;
    while (true) {
      final call = await _callOnce(
        handle: handleFor(group.id),
        ownerConfig: ownerConfig,
        systemPrompt: systemPrompt,
        messages: messages,
      );
      inputTokens += call.inputTokens;
      outputTokens += call.outputTokens;
      debugPrint('[OBS] 群主路由调用：group=${group.id} triggerSeq=$triggerSeq '
          'attempt=${attempts + 1} model=${ownerConfig.model} '
          'in=${call.inputTokens} out=${call.outputTokens} '
          'error=${call.error ?? '(无)'}');
      if (call.isFailed) {
        // 调用失败（provider 错误 / 超时 / 桥抛错）：**不重试**，直接可见降级（D4）。
        return _degraded(
          group: group,
          owner: owner,
          triggerSeq: triggerSeq,
          model: ownerConfig.model,
          allActiveIds: allActiveIds,
          inputTokens: inputTokens,
          outputTokens: outputTokens,
          reason: '群主路由调用失败（降级为全员可反应）：${call.error}',
        );
      }
      final parsed = parseGroupRouterOutput(call.text, activeMembers);
      if (parsed.isOk) {
        return GroupRoutingDecision(
          triggerSeq: triggerSeq,
          ownerMemberId: owner.id,
          selectedMemberIds: parsed.memberIds,
          fallback: false,
          reason: parsed.memberIds.isEmpty ? '群主判断无人需要回应（选空）' : null,
          model: ownerConfig.model,
          inputTokens: inputTokens,
          outputTokens: outputTokens,
        );
      }
      if (attempts >= kMaxGroupReactRetries) {
        return _degraded(
          group: group,
          owner: owner,
          triggerSeq: triggerSeq,
          model: ownerConfig.model,
          allActiveIds: allActiveIds,
          inputTokens: inputTokens,
          outputTokens: outputTokens,
          reason: '群主路由输出非法（已纠正重试 $attempts 次仍非法，降级为全员可反应）：'
              '${parsed.error}',
        );
      }
      // 回投纠正：让模型看到自己上一轮的输出 + 明确的形状要求（同 `group_react` 先例）。
      messages.add({
        'role': 'assistant',
        'content': call.text.trim().isEmpty ? '（空输出）' : call.text,
      });
      messages.add({
        'role': 'user',
        'content': kGroupRouterCorrectionPrompt(parsed.error!),
      });
      attempts += 1;
    }
  }

  /// 可见降级：全员可反应 + `fallback: true` + 原因（写核心日志，不静默）。
  GroupRoutingDecision _degraded({
    required Session group,
    required GroupMember owner,
    required int triggerSeq,
    required String model,
    required List<String> allActiveIds,
    required int inputTokens,
    required int outputTokens,
    required String reason,
  }) {
    debugPrint('[AliasAgent] 群主路由降级（fallback）：组 "${group.id}" '
        'triggerSeq=$triggerSeq 群主=${owner.name}（${owner.id}） 原因=$reason');
    return GroupRoutingDecision(
      triggerSeq: triggerSeq,
      ownerMemberId: owner.id,
      selectedMemberIds: allActiveIds,
      fallback: true,
      reason: reason,
      model: model,
      inputTokens: inputTokens,
      outputTokens: outputTokens,
    );
  }

  /// 装配路由请求的**用户段**（成员名单 + 最近公开行 + 本次触发消息）。
  ///
  /// 成员名单**只含显示名**（`member.name`）：模板名 / 角色名 / 成员 id 不进请求
  /// （身份锚守卫：tasks 3.5⑪）。
  String _buildUserBlock({
    required int triggerSeq,
    required List<GroupMember> activeMembers,
    required Map<String, String> allNames,
    required List<Message> recent,
    required Message? triggerRow,
  }) {
    final buffer = StringBuffer();
    buffer.writeln('【本群成员】（只含显示名，按加入顺序）');
    buffer.writeln(activeMembers.isEmpty
        ? '（空）'
        : activeMembers.map((member) => member.name).join('、'));
    buffer.writeln();
    buffer.writeln('【最近公开消息】（更早的不在本次路由输入里）');
    if (recent.isEmpty) {
      buffer.writeln('（无）');
    } else {
      for (final row in recent) {
        buffer.writeln(_renderLine(row, allNames));
      }
    }
    buffer.writeln();
    buffer.writeln('【本次触发消息】');
    buffer.writeln(triggerRow == null
        ? '（seq=$triggerSeq 的触发消息读不到正文）'
        : _renderLine(triggerRow, allNames));
    buffer.writeln();
    buffer.writeln('只输出严格 JSON：{"react": ["显示名", ...]}（无人需要回应就 {"react": []}）。');
    return buffer.toString().trimRight();
  }

  /// 一条公开行的人读形态：`用户：…` / `显示名：…`（未知作者只标「成员」，不猜名字）。
  static String _renderLine(Message row, Map<String, String> allNames) {
    final author = row.author;
    final label = author == null ? '用户' : (allNames[author] ?? '成员');
    return '$label：${row.content}';
  }

  /// 一次模型调用（经 sidecar 网关；thinking 关闭、不写 max_tokens —— 复用既有
  /// `summary` profile 的网关口径，本 change 不改 C++）。
  Future<GroupRouterCallResult> _callOnce({
    required String handle,
    required GroupRouterOwnerConfig ownerConfig,
    required String systemPrompt,
    required List<Map<String, dynamic>> messages,
  }) async {
    final text = StringBuffer();
    var doneCode = 0;
    String? doneError;
    var inputTokens = 0;
    var outputTokens = 0;
    try {
      await sidecar.sendMessage(
        handle: handle,
        apiKey: ownerConfig.apiKey,
        baseUrl: ownerConfig.baseUrl,
        model: ownerConfig.model,
        systemPrompt: systemPrompt,
        messagesJson: jsonEncode(messages),
        toolsJson: '[]',
        thinkingMode: 'summary',
        thinkingEffort: '',
        onChunk: (chunk) => text.write(chunk),
        onToolCall: (_) {},
        onDone: (code, err, stop, inTok, outTok) {
          doneCode = code;
          doneError = err;
          inputTokens = inTok ?? 0;
          outputTokens = outTok ?? 0;
        },
      );
    } catch (error) {
      return GroupRouterCallResult(
        text: text.toString(),
        error: '$error',
        inputTokens: inputTokens,
        outputTokens: outputTokens,
      );
    }
    if (doneCode != 0) {
      return GroupRouterCallResult(
        text: text.toString(),
        error: 'provider 错误（code=$doneCode）：${doneError ?? '未知原因'}',
        inputTokens: inputTokens,
        outputTokens: outputTokens,
      );
    }
    return GroupRouterCallResult(
      text: text.toString(),
      inputTokens: inputTokens,
      outputTokens: outputTokens,
    );
  }
}

/// 路由调用 / 解析的可归因异常（任务 2.1 的中间形态；任务 2.3 起由可见降级取代）。
class GroupRouterException implements Exception {
  const GroupRouterException(this.message);

  final String message;

  @override
  String toString() => message;
}
