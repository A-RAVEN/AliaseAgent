import 'group_generated_images.dart';
// **持久群主的路由轮契约 + 归因记录**（change `persistent-group-owner` D2 / D4 / D7 / D13）。
//
// 本文件装两件事：
//   1. 归因记录类型 [GroupRoutingDecision]（`group.chain.routingDecisions` 的数组项；
//      RPC 契约的 additive 字段，8 个键，`steps` 的封闭枚举不动，路由记录**不进 steps**）；
//   2. 路由轮的工具契约：`group_route` 终态控制工具的定义、路由指令段、纠正文案、
//      以及 `parseGroupRouteCalls` 这个**纯函数**校验器（显示名 → 有序显示名；
//      显示名 → memberId 的映射留给调度方 `GroupService`，这里不碰成员行）。
//
// 关键口径（design D2 / D3 / D13）：
//   - 路由轮是群主**成员实例**上的私有轮（`Agent.send(..., routing: true)`）：输入是该
//     实例的逐成员投影 + 一条**不落库**的请求尾轮；本文件不装配输入、不发请求；
//   - 输出只认 `group_route` 的参数（**绝不解析正文**，台账 #29）；名字必须 trim 后
//     逐字命中未移除成员的显示名；`members: []` 合法 = 无人需要回应；
//   - 工具名 / 描述 / 指令 / 纠正文案写成常量：单测与 live 能逐字断言。
//
// 历史：change `group-smart-routing` 的无状态裸调用（独立的路由专用 handle、
// 手工拼「最近 N 条公开行」）已整体退役——那段代码已随本 change 删除，本文件不再
// 依赖 sidecar / 消息仓储 / 成员行，只剩纯契约与纯函数。

// ---------------------------------------------------------------------------
// 路由轮契约（change `persistent-group-owner` 任务 1.2 / design D2 / D3 / D13）
// ---------------------------------------------------------------------------

/// 路由轮的**终态控制工具名**（镜像 `group_react`；design D2）。
///
/// 它**不是** `ToolCatalog` 里的普通工具：只在路由轮的 `toolsJson` 里出现（且是该轮
/// 唯一的工具），Agent 的模型循环拦截它并结束本轮（不执行、不写 tool 行）。
const String kGroupRouteToolName = 'group_route';

/// 路由轮结束却没有调用 `group_route` 时的可归因错误（design D2）。
const String kMissingGroupRouteError = 'missing_group_route';

/// `group_route` 调用多次 / 参数形状非法 / 名字不在名单里时的可归因错误（design D2）。
const String kInvalidGroupRouteError = 'invalid_group_route';

/// `group_route` 的工具定义（**合并轮**：`pass` / `message` / `members` 三必填）。
///
/// `pass` / `message` 是群主**自己作为普通成员**的反应（与 `group_react` 同语义）；
/// `members` 是它安排的**下一波**接话成员（有序；`[]` 合法；写自己不生效）。
/// 它不进工具目录、不进模板工具清单、也不写 tool 行。
const Map<String, dynamic> kGroupRouteToolDefinition = {
  'name': kGroupRouteToolName,
  'description': '本轮终态控制工具（合并轮）：同时决定你自己说不说、说什么，以及安排谁接话。'
      'pass=true 表示你这轮沉默（message 被忽略）；pass=false 表示你这轮发言，公开内容取 message 和可选 attachment_ids。'
      'members 是本群未移除成员的**显示名**数组，**有序** = 下一波起跑优先级；'
      '名字与成员名单**空白不敏感**匹配（不要写模板名、角色名或成员 id）；'
      '没有人需要接话就给空数组 []。写你自己不会生效——你这一轮说不说只由 pass 决定。'
      '**交卷纪律**：你可以先用工具干活（读文件、查配置、跑命令都可以）；但本轮的'
      '**最后一次输出必须恰好是一次 group_route 调用**——先用 pass/message 总结你这轮'
      '说不说、说什么，再用 members 安排下一波。没有 group_route 收尾 = 本轮作废'
      '（这一轮记为失败、无人接话）；每轮必须**恰好一次**调用 group_route。',
  'input_schema': {
    'type': 'object',
    'properties': {
      'attachment_ids': groupAttachmentSchema,
      'pass': {
        'type': 'boolean',
        'description': 'true = 你这轮沉默（message 被忽略）；false = 你这轮发言。必填。',
      },
      'message': {
        'type': 'string',
        'description': 'pass=false 时公开正文（自包含：结论 + 文件指针）；'
            'pass=true 时被忽略。必填。',
      },
      'members': {
        'type': 'array',
        'items': {'type': 'string'},
        'description': '有序的显示名数组（下一波起跑优先级）；无人需要接话就给空数组 []。必填。',
      },
    },
    'required': ['pass', 'message', 'members'],
  },
};

/// 合并轮的纪律段（追加在群主轮系统提示词末尾，与 `group_react` 的反应段同一位置）。
///
/// 写成代码常量：单测 / live 能逐字断言「恰好一次」「pass」「members」「[]」都在。
const String kGroupRouteInstruction = '这一轮你是**本群的主持人**（合并轮）：在同一个决定里，'
    '既要决定**你自己**这一轮说不说、说什么（pass / message，与普通成员的反应完全一样），'
    '又要安排**下一波**由哪些成员接话（members）。'
    '只选与该消息**实质相关**的成员，宁缺毋滥——**无人需要接话**就给空数组 []。'
    '成员名单只给**显示名**；members 里的名字与名单**空白不敏感**匹配'
    '（不要写模板名、角色名或成员 id）。'
    'members 数组**有序** = 下一波起跑优先级；**写你自己不会生效**——'
    '你这一轮说不说只由 pass 决定。'
    '$kGroupImageDeliveryInstruction'
    '本轮必须**恰好调用一次** group_route，不要用正文代替结论。';

/// 纯文本轮（没有调用任何工具）时追加的一句话提醒（12.3；不落库、无上限）。
const String kGroupRouteReminder = '请以 group_route 收尾。';

/// 非法 `group_route` 调用的**工具错误返回值**（极简一行，不复述 schema）。
///
/// 错误走返回值（12.1）：原因 + 名单 + 重调；模型像处理普通工具错误一样自行重试。
String groupRouteErrorResult(String error, List<String> rosterNames) {
  final reason = error
      .replaceFirst(RegExp(r'^(missing|invalid)_group_route：'), '')
      .replaceAll('\n', ' ')
      .trim();
  final roster = rosterNames.isEmpty ? '（空）' : rosterNames.join('、');
  return '$reason；名单：$roster。修正后重新调用 group_route。';
}

/// `group_route` 的校验结果：成功（`pass` / `message` / 有序显示名）或非法（可归因原因）。
///
/// 显示名 → memberId 的映射与**自点名过滤**由调度方做（它手里有成员行）；
/// 本类只保证参数形状与名字真的在名单里、去重、保序。
class GroupRouteParse {
  const GroupRouteParse.ok({
    required this.pass,
    required this.message,
    required this.names,
    this.attachmentIds = const [],
  }) : error = null;

  const GroupRouteParse.invalid(this.error)
      : pass = false,
        message = '',
        names = const [],
        attachmentIds = const [];

  /// 群主这一轮**自己**是否沉默（`pass=true` 时 `message` 忽略）。
  final bool pass;

  /// 群主这一轮**自己**要公开的内容（`pass=false` 时唯一公开内容；可为空串）。
  final String message;

  /// 安排的成员**显示名**（有序 = 下一波优先级；空 = 无人需要接话，**合法**）。
  final List<String> names;
  final List<String> attachmentIds;

  /// 非法的可归因原因（缺调用 / 多次调用 / 形状不对 / 未知名字）。
  final String? error;

  bool get isOk => error == null;
}

/// 校验本轮的 `group_route` 调用（纯函数；design D2）。
///
/// 口径：
///   - 恰好一次调用；`input.members` 必须是字符串数组；
///   - 名字匹配**空白不敏感**：两侧去掉全部空白后相等即命中（`小C` ≡ `小 C`），
///     命中按名单里的**规范名**返回（2026-12-02 实测事故：显示名是标签不是标识符，
///     模型无法可靠复现空格；旧版「逐字匹配」把合法成员判成未知，触发纠正重试）；
///   - 未命中（含已移除成员 / 模板名 / 成员 id）⇒ [kInvalidGroupRouteError]，原因
///     点名**原输入名**；
///   - 重复名字按规范名去重（保持首次出现顺序）；`members: []` 合法。
GroupRouteParse parseGroupRouteCalls(
  List<Map<String, dynamic>> calls,
  List<String> rosterNames, {bool Function(String)? owns}
) {
  if (calls.isEmpty) {
    return const GroupRouteParse.invalid(kMissingGroupRouteError);
  }
  if (calls.length != 1) {
    return GroupRouteParse.invalid(
        '$kInvalidGroupRouteError：本轮调用了 ${calls.length} 次，必须恰好一次');
  }
  final input = calls.single['input'];
  if (input is! Map) {
    return const GroupRouteParse.invalid(
        '$kInvalidGroupRouteError：input 必须是对象 '
        '{"pass": boolean, "message": string, "members": [显示名, ...]}');
  }
  final pass = input['pass'];
  if (pass is! bool) {
    return const GroupRouteParse.invalid(
        '$kInvalidGroupRouteError：pass 必须是布尔（true = 本轮沉默，false = 本轮发言）');
  }
  final message = input['message'];
  if (message is! String) {
    return const GroupRouteParse.invalid(
        '$kInvalidGroupRouteError：message 必须是字符串（pass=false 时是唯一公开内容）');
  }
  final members = input['members'];
  if (members is! List) {
    return const GroupRouteParse.invalid(
        '$kInvalidGroupRouteError：members 必须是字符串数组');
  }
  // 空白归一：去掉全部空白后比较（显示名是**标签**，空格差异不该改变身份）。
  String normalize(String name) => name.replaceAll(RegExp(r'\s+'), '');

  // 名单按归一化形态索引，回传**名单里的规范名**（下游 memberId 映射只认它）。
  // 归一化后重名的极端情况按名单顺序取第一个（显示名本应在未移除成员间唯一）。
  final roster = <String, String>{};
  for (final name in rosterNames) {
    roster.putIfAbsent(normalize(name), () => name);
  }
  final selected = <String>[];
  for (final entry in members) {
    if (entry is! String) {
      return const GroupRouteParse.invalid(
          '$kInvalidGroupRouteError：members 里出现了非字符串项');
    }
    final name = entry.trim();
    if (name.isEmpty) {
      return const GroupRouteParse.invalid(
          '$kInvalidGroupRouteError：members 里出现了空名字');
    }
    final canonical = roster[normalize(name)];
    if (canonical == null) {
      return GroupRouteParse.invalid(
          '$kInvalidGroupRouteError：未知成员名「$name」（不在本群未移除成员名单里）');
    }
    if (!selected.contains(canonical)) selected.add(canonical);
  }
  // 自点名**不在校验层拒绝**：调度方消费时过滤并写日志（design D2）。
  final ids = parseGroupAttachmentIds(input, owns);
  if (ids == null) return const GroupRouteParse.invalid('$kInvalidGroupRouteError：图片引用无效或不属于本成员');
  return GroupRouteParse.ok(
    attachmentIds: ids,
    pass: pass,
    message: message,
    names: selected,
  );
}

/// 一次群主路由决策的**可归因记录**（`group.chain.routingDecisions` 的数组项；
/// change `group-smart-routing` D7 / change `persistent-group-owner` D5 / D12）。
///
/// 字段与 spec 一一对应：`{triggerSeq, ownerMemberId, selectedMemberIds, fallback,
/// reason, model, inputTokens, outputTokens}`。`reason` 是**可空字符串**——降级原因 /
/// 选空说明；无话可说时是 null（不是缺键）。形状从 change `group-smart-routing` 起
/// **不变**（web 契约）；语义改为实例口径：`model` = 群主实例的生效 model，
/// `inputTokens`/`outputTokens` = 该路由轮相对实例累计计量的**增量**。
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

  /// true = 本次是**可见降级**（路由轮可归因失败 / 群主实例不可用 / 悬空群主）：
  /// 全员可反应。
  final bool fallback;

  /// 降级原因 / 选空说明（可空）。
  final String? reason;

  /// 实际使用的模型（群主实例的生效 model）。
  final String model;

  /// 路由轮的实测 token **增量**（多次纠正重试时累计；不是实例累计值）。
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
