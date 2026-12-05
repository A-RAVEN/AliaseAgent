import '../models/instance_overrides.dart';

/// 组的**反应轮数上限**产品默认值。
///
/// 取值 100：2026-12-01 用户拍板「把上限搞大，给个100之类的」——并行模式下每次成员
/// 起跑都计 1 份预算（design D4），默认 8 在 3 人组只够约 2.7 批，长任务链会被
/// `round_cap` 提前切断；100 让保险丝仍然在（防无限互聊）但不妨碍长链。
/// （历史：初版默认 8 取自 `group-reactive-mode` design D13 的串行口径。）
/// 它是**代码常量**，不是 `config.json` 键；`sessions.max_reaction_rounds` 为 NULL 时用它。
const int kDefaultMaxReactionRounds = 100;

/// 上限的合法下界（0 / 负数被拒绝，不静默截断）。
const int kMinMaxReactionRounds = 1;

/// 上限的合法上界（2026-12-01 用户拍板「给个100之类的」，范围随之 1..100）。
const int kMaxMaxReactionRounds = 100;

/// 上限是不是一个可接受的显式值（组设置的唯一判据；`null` = 用默认，也合法）。
bool isValidMaxReactionRounds(int? value) =>
    value == null || (value >= kMinMaxReactionRounds && value <= kMaxMaxReactionRounds);

class Session {
  /// 单 Agent 会话（缺省；变更前的所有会话都是它）。
  static const String kindSingle = 'single';

  /// 组会话：成员共享一份原文，单 Agent 入口一律拒绝（`agent-group-chat` D16）。
  static const String kindGroup = 'group';

  static const Set<String> kKindValues = {kindSingle, kindGroup};

  final String id;
  final String title;
  final String agentType;

  /// 会话种类（config 里没有这一项：它是数据库列，见 `session-persistence`）。
  ///
  /// 旧行 / 旧创建路径没有这一列 ⇒ 读成 `single`；非法值同样回落 `single`
  /// （一条手改出来的 `kind` 不该把会话凭空变成组）。
  final String kind;

  /// 单 Agent 会话的覆盖层（`sessions.overrides_json`，可空）。
  ///
  /// 与成员行的 `overrides_json` 走**同一个解析器**（`AgentInstanceOverrides`）。
  final String? overridesJson;

  /// 父会话 id：普通顶层会话为 `null`；一次性子 Agent 的运行记录指向父会话。
  /// 普通列表只返回该字段为 `null` 的顶层会话（见 `SessionRepository.list`）。
  final String? parentSessionId;
  final int createdAt;
  final int updatedAt;

  /// 组的**自发反应开关**（`sessions.reactions_enabled`，change
  /// `group-reactive-mode` D1 / D8）。它是组的持久属性，不是 `config.json` 键。
  ///
  /// 三处口径（design D8 第 5 条）：
  ///   - 构造函数缺省 `true`（**新建组默认开启**；点名不该是默认体验）；
  ///   - `toRow` 写成 1/0；
  ///   - `fromRow` 在**列缺失或为 null** 时按 `false` 解释（未迁移的旧库 / 手工夹具
  ///     = 旧点名行为），列存在时按值解释。
  ///
  /// 单会话行也带这一列，但它不影响单 Agent 的任何行为（`group_reactive` 只读组行）。
  final bool reactionsEnabled;

  /// 组的**反应轮数上限**（`sessions.max_reaction_rounds`，可空；change
  /// `group-reactive-mode` R.1 / design D13）。
  ///
  /// `null` = 用产品默认 [kDefaultMaxReactionRounds]（组设置，**不是** `config.json` 键）。
  /// 范围 [kMinMaxReactionRounds]..[kMaxMaxReactionRounds]：越界由 `group.update` 拒绝
  /// （`-32602`），不静默截断。单会话行也带该列，但值不影响单 Agent 行为。
  final int? maxRounds;

  /// 组的**并行反应开关**（`sessions.parallel_enabled`，change
  /// `group-parallel-reactions` D1；schema v12→v13）。
  ///
  /// 三处口径（与 [reactionsEnabled] 同一先例）：
  ///   - 构造函数缺省 `true`（**新建组默认开启**；`SessionRepository.create` 显式写 1）；
  ///   - `toRow` 写成 1/0；
  ///   - `fromRow` 在**列缺失或为 null** 时按 `false` 解释（未迁移的旧库 / 手工夹具
  ///     = 既有串行行为），列存在时按值解释。
  ///
  /// v12→v13 迁移把**既有行回填 0**（升级不改变旧组体验）；单会话行也带这一列，
  /// 但它不影响单 Agent 的任何行为。
  final bool parallelEnabled;

  /// 会话 / 组的**工作路径设置值**（`sessions.workspace`，可空；change
  /// `custom-workspace` design D2 / D4）。
  ///
  /// `null` = **未设置**：恢复时沿用产品既有缺省 `ConfigService.homeDir`（本 change
  /// 不改缺省口径），库里的 NULL 不会被回填成主目录。组会话的该列就是组的**共享**
  /// 工作区（成员继承，没有私有工作区）。
  ///
  /// 存的是「设置值」（规范化后的用户输入，保留其分隔符风格）；上下文里的是 sidecar
  /// 规范化后的「生效值」。两者指向同一目录，比较用 `p.equals`。
  final String? workspace;

  /// 组的**群主成员 id**（`sessions.owner_member_id`，可空；change
  /// `group-smart-routing` D1；schema v13→v14）。
  ///
  /// `null` = **无群主**（含全部迁移组与默认新建组）：没有发言路由，既有「全员可反应」
  /// 行为逐字不变。非 null = 该成员担任群主 ⇒ **指定即开启**发言路由（没有独立的
  /// routing 开关）。群主必须是该组**未移除**成员（`group.update` 用原子条件写入保证），
  /// 成员软删时在同一事务内清空（不产生悬空引用）。
  ///
  /// 单会话行也带该列，但值不影响单 Agent 的任何行为。
  final String? ownerMemberId;

  /// 外部 harness 的 native thread id（`sessions.external_thread_id`，可空；
  /// change `add-external-harness-agent` D8 / schema v15）。
  ///
  /// `null` = 未启动过 / 内置种类；非空 = 该单聊会话的外部 thread（重启后用
  /// `thread/resume` 续上）。它只对 provider `kind=codex` 的会话有意义。
  final String? externalThreadId;

  /// 外部 harness 的增量投递水位（`sessions.external_last_seq`，可空）。
  ///
  /// 只在外部 turn `turn/completed` 成功后推进；NULL 语义同 [externalThreadId]。
  final int? externalLastSeq;

  const Session({
    required this.id,
    required this.title,
    this.agentType = 'general',
    this.parentSessionId,
    required this.createdAt,
    required this.updatedAt,
    this.kind = kindSingle,
    this.overridesJson,
    this.reactionsEnabled = true,
    this.maxRounds,
    this.workspace,
    this.parallelEnabled = true,
    this.ownerMemberId,
    this.externalThreadId,
    this.externalLastSeq,
  }) : assert(
          kind == kindSingle || kind == kindGroup,
          'kind 只能是 single 或 group：收到 "$kind"',
        );

  /// 是不是组会话。
  bool get isGroup => kind == kindGroup;

  /// 会话级覆盖层；null = 没有覆盖（列缺失 / 坏 JSON 都按无覆盖处理）。
  AgentInstanceOverrides? get overrides => AgentInstanceOverrides.parse(overridesJson);

  factory Session.fromRow(Map<String, dynamic> row) {
    final rawKind = row['kind'] as String?;
    // `containsKey == false`（旧库缺列）与显式 null 都按 false 解释：那是「旧点名
    // 行为」，不是新默认 true（design D8 第 5 条）。
    final rawReactions = row['reactions_enabled'];
    final reactionsEnabled = rawReactions is int && rawReactions != 0;
    // 上限：缺列 / null 都读成 null（= 用产品默认，design D13）。
    final rawMaxRounds = row['max_reaction_rounds'];
    final maxRounds = rawMaxRounds is int ? rawMaxRounds : null;
    // 并行开关：缺列 / null 都按 false 解释（旧库 / 手工夹具 = 既有串行行为）。
    final rawParallel = row['parallel_enabled'];
    final parallelEnabled = rawParallel is int && rawParallel != 0;
    return Session(
      id: row['id'] as String,
      title: row['title'] as String,
      agentType: row['agent_type'] as String? ?? 'general',
      parentSessionId: row['parent_session_id'] as String?,
      createdAt: row['created_at'] as int,
      updatedAt: row['updated_at'] as int,
      kind: kKindValues.contains(rawKind) ? rawKind! : kindSingle,
      overridesJson: row['overrides_json'] as String?,
      reactionsEnabled: reactionsEnabled,
      maxRounds: maxRounds,
      parallelEnabled: parallelEnabled,
      // 缺列（旧库 / 手工夹具）与显式 NULL 都读成 null：语义是「未设置、用缺省」。
      workspace: row['workspace'] as String?,
      // 群主（v14）：缺列同样读成 null = 无群主（不猜）。
      ownerMemberId: row['owner_member_id'] as String?,
      // 外部线程（v15）：缺列 / NULL 都读成 null = 未启动过 / 内置（不猜）。
      externalThreadId: row['external_thread_id'] as String?,
      externalLastSeq: row['external_last_seq'] as int?,
    );
  }

  Map<String, dynamic> toRow() => {
        'id': id,
        'title': title,
        'agent_type': agentType,
        'parent_session_id': parentSessionId,
        'created_at': createdAt,
        'updated_at': updatedAt,
        'kind': kind,
        'overrides_json': overridesJson,
        'reactions_enabled': reactionsEnabled ? 1 : 0,
        'max_reaction_rounds': maxRounds,
        'workspace': workspace,
        'parallel_enabled': parallelEnabled ? 1 : 0,
        'owner_member_id': ownerMemberId,
        'external_thread_id': externalThreadId,
        'external_last_seq': externalLastSeq,
      };

  Session copyWith({
    String? title,
    String? agentType,
    int? updatedAt,
    String? overridesJson,
    bool clearOverrides = false,
    bool? reactionsEnabled,
    int? maxRounds,
    bool clearMaxRounds = false,
    String? workspace,
    bool clearWorkspace = false,
    bool? parallelEnabled,
    String? ownerMemberId,
    bool clearOwnerMemberId = false,
    String? externalThreadId,
    int? externalLastSeq,
    bool clearExternalThreadId = false,
    bool clearExternalLastSeq = false,
  }) {
    return Session(
      id: id,
      title: title ?? this.title,
      agentType: agentType ?? this.agentType,
      parentSessionId: parentSessionId,
      createdAt: createdAt,
      updatedAt: updatedAt ?? this.updatedAt,
      kind: kind,
      overridesJson:
          clearOverrides ? null : (overridesJson ?? this.overridesJson),
      reactionsEnabled: reactionsEnabled ?? this.reactionsEnabled,
      // `maxRounds: null` 与「不传」在命名参数上不可区分（同 `clearOverrides`
      // 的先例）：要恢复默认显式传 `clearMaxRounds: true`。
      maxRounds: clearMaxRounds ? null : (maxRounds ?? this.maxRounds),
      // workspace 同理：`null` 与「不传」不可区分，清空要显式传 `clearWorkspace: true`。
      workspace: clearWorkspace ? null : (workspace ?? this.workspace),
      parallelEnabled: parallelEnabled ?? this.parallelEnabled,
      // 群主同理：`null` 与「不传」不可区分，取消群主要显式传 `clearOwnerMemberId: true`。
      ownerMemberId:
          clearOwnerMemberId ? null : (ownerMemberId ?? this.ownerMemberId),
      // 外部线程状态同理：清空要在重建实例时发生，必须用显式开关表达。
      externalThreadId: clearExternalThreadId
          ? null
          : (externalThreadId ?? this.externalThreadId),
      externalLastSeq: clearExternalLastSeq
          ? null
          : (externalLastSeq ?? this.externalLastSeq),
    );
  }
}
