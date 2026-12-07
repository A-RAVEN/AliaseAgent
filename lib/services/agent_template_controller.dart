import '../models/image_generation_target.dart';
import '../models/agent_type_config.dart';
import '../models/app_config.dart';
import 'agent_config_resolver.dart';
import 'agent_type_registry.dart';
import 'config_service.dart';
import 'logging.dart';
import 'provider_resolver.dart';
import 'tool_catalog.dart';

/// 模板生效时机的唯一正文（界面与用户文档说同一句话）。
///
/// 抽成常量是为了让"界面文案"与"文档验收"能对上同一个字符串：改一处，两边一起变。
/// 它住在**非 UI 文件**里：无头核心的 `template.list` 也返回同一句话给 web 模板页，
/// 而核心不能依赖 Flutter UI（`ui/agent_template_menu.dart` 只是重导出）。
///
/// 口径（change `model-truth-from-gateway` D7）：**推理强度**每轮装配重解析，所以
/// 改它对已经跑着的对话从**下一条消息**起就生效；其余字段（窗口、工具、模型、系统
/// 提示词）仍是实例创建时冻结，只对新会话（之后创建或恢复的实例）生效。
const String kAgentTemplateEffectiveNote =
    '只有推理强度从下一条消息起对运行中对话生效，其余字段对新会话生效。';

/// 模板编辑器提交的一份草稿。
///
/// 窗口用文本传进来（界面上就是一个输入框），因为"非整数"本身要作为一条可显示的
/// 校验错误，而不是在界面层被 `int.tryParse` 悄悄吞掉。
class AgentTemplateDraft {
  /// `null` 表示**添加**；非空表示修改该名字的既有模板。
  final String? originalName;

  final String name;
  final String provider;
  final String model;

  /// 空串表示推理已关闭；其余必须是 [AgentConfigResolver.kThinkingEfforts] 之一。
  final String thinkingEffort;

  final String systemPrompt;
  final ImageGenerationTarget? imageGenerationModel;
  final bool replaceImageGenerationModel;
  final Map<String, dynamic>? promptComposition;
  final bool replacePromptComposition;
  final List<String> tools;

  /// 窗口**覆盖值**的输入文本。空串 = 不写 `max_context_tokens`（缺席合法：生效窗口
  /// 取网关目录值；目录也没有时创建会显式失败）。非空则必须是正整数。
  final String maxContextTokensText;

  /// 编辑器里勾选的输入模态。null = 旧调用方（未经过编辑器），沿用模板既有值。
  /// 取值只能是 `text` / `image`；目录里的 `video` 等由编辑器回填时剔除，不进这里。
  final List<String>? inputModalities;

  /// 压缩阈值百分比（change `web-management-ui` D9）：1..100 的整数；null = 沿用
  /// 既有值（既有模板）或 general 的当前值（新增模板）。web 模板页显式编辑它。
  final int? compactionThresholdPercent;

  /// 等待阈值百分比（同上）：1..100；null = 沿用既有值。
  final int? compactionWaitThresholdPercent;

  /// 头像字段（change `chat-bubbles-avatars` D3）的**三态**：
  /// `null` = 不改（既有模板沿用原值；**新增模板 = 没有头像**，不继承 general）、
  /// `''` = 清除、非空字符串 = 设为该路径。
  ///
  /// 类型校验（数字 / 对象 ⇒ `-32602`）在 RPC 层做，草稿里只会是字符串或 null。
  final String? avatarPath;

  const AgentTemplateDraft({
    this.originalName,
    required this.name,
    required this.provider,
    required this.model,
    required this.thinkingEffort,
    required this.systemPrompt,
    this.imageGenerationModel,
    this.replaceImageGenerationModel = false,
    this.promptComposition,
    this.replacePromptComposition = false,
    required this.tools,
    required this.maxContextTokensText,
    this.inputModalities,
    this.compactionThresholdPercent,
    this.compactionWaitThresholdPercent,
    this.avatarPath,
  });

  bool get isNew => originalName == null;
}

/// 模板保存成功后的结果（新的完整配置 + 注册后的模板）。
class AgentTemplateSaveResult {
  final AppConfig config;
  final AgentTypeConfig template;
  final bool created;

  const AgentTemplateSaveResult({
    required this.config,
    required this.template,
    required this.created,
  });
}

/// 模板字段校验失败。`field` 是用户能看懂的那一项名字，界面据此指出哪个输入框错了。
class AgentTemplateValidationException implements Exception {
  final String field;
  final String message;

  const AgentTemplateValidationException(this.field, this.message);

  @override
  String toString() => message;
}

/// 协调一次模板保存：校验 → 改 `AppConfig.agentTypes` → 写回完整配置 → 更新模板注册表。
///
/// 它**不管理运行中的 Agent**：保存只影响之后创建或恢复的实例（运行实例持有自己的
/// 不可变生效配置），所以这里没有任何热更新入口。
class AgentTemplateController {
  final AgentTypeRegistry registry;
  final Set<String> Function() knownTools;

  /// 保存写到哪份配置；`null` = 产品默认的 `~/.aliasagent/config.json`。
  /// 单元测试注入临时路径，避免碰用户的真实配置。
  final String? configPath;

  AppConfig _config;

  AgentTemplateController({
    required this.registry,
    required AppConfig config,
    required this.knownTools,
    this.configPath,
  }) : _config = config;

  AppConfig get config => _config;

  /// Providers 管理页改动配置后同步：下次打开模板编辑器时，provider 下拉与目录
  /// 必须来自新的配置，不能还拿着打开页面时的旧快照。
  void replaceConfig(AppConfig config) {
    _config = config;
  }

  /// 只校验，不落盘。编辑器在保存前调它，失败时保留用户输入。
  AgentTypeConfig validate(AgentTemplateDraft draft, {AgentTypeConfig? source}) {
    final name = draft.name.trim();
    if (name.isEmpty) {
      throw const AgentTemplateValidationException('模板名', '模板名不能为空');
    }
    final existing = registry.lookup(name);
    if (draft.isNew) {
      if (existing != null || _config.agentTypes.containsKey(name)) {
        throw AgentTemplateValidationException(
            '模板名', '模板名 "$name" 已存在：添加被拒绝，既有同名模板保持不变');
      }
    } else {
      if (draft.originalName!.trim() != name) {
        throw const AgentTemplateValidationException(
            '模板名', '模板名创建后不可修改：只允许在添加时确定');
      }
      if (existing == null || !_config.agentTypes.containsKey(name)) {
        throw AgentTemplateValidationException(
            '模板名', '模板 "$name" 不存在：修改被拒绝，不会新建同名模板');
      }
    }

    final model = draft.model.trim();
    final provider = draft.provider.trim();
    final providerConfig = ProviderResolver(_config).resolve(provider);
    if (model.isEmpty && !identical(providerConfig, localCodexRuntime)) {
      throw const AgentTemplateValidationException('模型', '模型不能为空');
    }

    if (providerConfig == null) {
      throw AgentTemplateValidationException(
          'provider', 'provider "$provider" 未定义：请从已配置的 provider 中选择');
    }
    // change `add-external-harness-agent` D1：kind 的合法性在 provider 保存 / 配置校验 /
    // 候选预检三处一致校验。模板保存写的是整份配置，这里拒绝未知 kind，不让一个手误的
    // 值被静默当 HTTP provider 使用。
    final kindError = providerConfig.kindValidationError;
    if (kindError != null) {
      throw AgentTemplateValidationException(
          'provider', 'provider "$provider"：$kindError');
    }
    // change `add-external-harness-agent` D1 / 任务 14.5：Codex provider 的模板
    // 窗口/压缩/档位白名单不是它的配置面（跳过），但 `tools` 与内置**同语义**——
    // 勾选的工具会经 MCP 桥真实暴露，所以名字照常校验（2026-12-05 用户裁定）。
    final isCodex = providerConfig.isCodex;

    final effort = draft.thinkingEffort.trim();
    if (!isCodex &&
        effort.isNotEmpty &&
        !AgentConfigResolver.kThinkingEfforts.contains(effort)) {
      throw AgentTemplateValidationException(
          '推理强度',
          '推理强度 "$effort" 不合法：只能是 '
              '${AgentConfigResolver.kThinkingEfforts.join(" / ")} 或关闭');
    }

    final windowText = draft.maxContextTokensText.trim();
    // 缺席从此是合法状态（change `model-truth-from-gateway` D1/D3）：窗口覆盖是可选的，
    // 不写就用网关目录值。只有"写了但写错"才拒绝 —— 静默吞掉非法输入等于把用户
    // 亲手写的覆盖值丢掉，那比报错更糟。
    // Codex provider 下窗口不参与执行：无效值只记一行日志、不写回（也不拒绝保存）。
    final int? window;
    if (windowText.isEmpty) {
      window = null;
    } else {
      final parsed = int.tryParse(windowText);
      if (parsed == null || parsed <= 0) {
        if (!isCodex) {
          throw const AgentTemplateValidationException(
              '上下文窗口',
              '上下文窗口必须是正整数（当前输入不合法）：留空表示用网关目录的窗口，'
              '填了就是目录缺失时的覆盖值');
        }
        debugPrint('[AliasAgent] 模板 "$name" 的 max_context_tokens="$windowText" '
            '对 Codex provider 不适用且不是正整数：忽略，不写回');
        window = null;
      } else {
        window = parsed;
      }
    }

    // 工具名两类 provider 都校验（未知名字必须显式拒绝，不静默删除）。
    final unknownTools = <String>[
      for (final t in draft.tools)
        if (!knownTools().contains(t)) t,
    ];
    if (unknownTools.isNotEmpty) {
      throw AgentTemplateValidationException(
          '工具', '未知工具：${unknownTools.join("、")}（不在工具目录中，不会被静默删除）');
    }

    // 修改和派生保留模板已有的高级字段；从零添加时沿用 general 的当前取值。
    final base = draft.isNew
        ? (source ?? _config.agentTypes['general'])
        : _config.agentTypes[name];

    // 输入模态：编辑器传来的值必须仍只放行 text/image（目录里的 video 等
    // 在编辑器回填时就已经剔除并打日志，不会到这里）。未传时沿用 base。
    List<String> modalities;
    if (draft.inputModalities == null) {
      modalities = List<String>.from(
          base?.inputModalities ?? AgentTypeConfig.kDefaultInputModalities);
    } else {
      final illegal = [
        for (final m in draft.inputModalities!)
          if (!AgentTypeConfig.kAllowedInputModalities.contains(m)) m,
      ];
      if (illegal.isNotEmpty) {
        throw AgentTemplateValidationException(
            '输入模态',
            '输入模态只能是 '
                '${AgentTypeConfig.kAllowedInputModalities.join(" / ")}：'
                '不接受 ${illegal.join("、")}');
      }
      final unique = <String>[];
      for (final m in draft.inputModalities!) {
        if (!unique.contains(m)) unique.add(m);
      }
      modalities = unique.isEmpty
          ? List<String>.from(AgentTypeConfig.kDefaultInputModalities)
          : unique;
    }

    // 头像（change `chat-bubbles-avatars` D3）：三态语义与"新模板不继承头像"。
    // 从零添加不继承 general 的头像；派生时沿用指定源模板的头像。
    final String? avatarPath;
    if (draft.avatarPath == null) {
      avatarPath = draft.isNew ? source?.avatarPath : base?.avatarPath;
    } else if (draft.avatarPath!.trim().isEmpty) {
      avatarPath = null;
    } else {
      avatarPath = draft.avatarPath!.trim();
    }

    return AgentTypeConfig(
      name: name,
      provider: provider,
      model: model,
      systemPrompt: draft.systemPrompt,
      imageGenerationModel: draft.replaceImageGenerationModel ? draft.imageGenerationModel : (source ?? existing)?.imageGenerationModel,
      promptComposition: draft.replacePromptComposition
          ? draft.promptComposition
          : draft.promptComposition ??
                source?.promptComposition ??
                existing?.promptComposition,
      tools: List<String>.unmodifiable(draft.tools),
      toolsExplicit:
          name == 'general' && ToolCatalog.isLegacyDefaultTools(draft.tools),
      thinkingEffort: effort.isEmpty ? null : effort,
      maxContextTokens: window,
      compactionThresholdPercent: _compactionPercent(
        draft.compactionThresholdPercent,
        base?.compactionThresholdPercent ??
            AgentTypeConfig.kDefaultCompactionThresholdPercent,
        '压缩阈值',
        strict: !isCodex,
      ),
      compactionWaitThresholdPercent: _compactionPercent(
        draft.compactionWaitThresholdPercent,
        base?.compactionWaitThresholdPercent ??
            AgentTypeConfig.kDefaultCompactionWaitThresholdPercent,
        '等待阈值',
        strict: !isCodex,
      ),
      inputModalities: List<String>.unmodifiable(modalities),
      avatarPath: avatarPath,
      commandTimeoutMs:
          base?.commandTimeoutMs ?? AgentTypeConfig.kDefaultCommandTimeoutMs,
      commandMaxTimeoutMs: base?.commandMaxTimeoutMs ??
          AgentTypeConfig.kDefaultCommandMaxTimeoutMs,
      standingRequirements:
          List.unmodifiable(base?.standingRequirements ?? const []),
    );
  }

  /// 校验一个压缩百分比草稿值：null = 沿用 [fallback]；非 1..100 整数 = 可归因拒绝。
  ///
  /// [strict] 为假（Codex provider，压缩不参与执行）时不拒绝：回落 [fallback] 并打
  /// 一行日志（值不适用，但用户不该因为一个不适用的字段保存失败）。
  int _compactionPercent(int? draft, int fallback, String fieldLabel,
      {bool strict = true}) {
    if (draft == null) return fallback;
    if (draft < 1 || draft > 100) {
      if (!strict) {
        debugPrint('[AliasAgent] $fieldLabel=$draft 对 Codex provider 不适用且越界：'
            '回落 $fallback');
        return fallback;
      }
      throw AgentTemplateValidationException(
          fieldLabel, '$fieldLabel 必须是 1 到 100 的整数（当前 $draft）');
    }
    return draft;
  }

  /// 校验并保存。写回的是**完整** `AppConfig`（providers / search / spill / 其它模板
  /// 全部原样保留），然后才更新内存注册表 —— 写盘失败时注册表也不会先变。
  AgentTemplateSaveResult save(AgentTemplateDraft draft,
      {AgentTypeConfig? source}) {
    final template = validate(draft, source: source);
    final types = Map<String, AgentTypeConfig>.from(_config.agentTypes)
      ..[template.name] = template;
    final next = _config.copyWith(agentTypes: types);
    ConfigService.save(next, configPath: configPath);
    if (draft.isNew) {
      registry.add(template);
    } else {
      registry.update(template);
    }
    _config = next;
    return AgentTemplateSaveResult(
      config: next,
      template: template,
      created: draft.isNew,
    );
  }
}
