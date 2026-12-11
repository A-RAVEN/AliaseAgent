import '../models/agent_type_config.dart';
import '../models/app_config.dart';

/// 未知工具名：**显式报错并列出名字**，不静默从请求里删掉。
class UnknownToolsException implements Exception {
  final List<String> names;
  final String context;

  const UnknownToolsException(this.names, {this.context = ''});

  @override
  String toString() => '未知工具：${names.join("、")}'
      '${context.isEmpty ? "" : "（$context）"}：不在 ToolCatalog 中。'
      '不会静默丢弃；请修正模板的工具清单。';
}

/// 工具定义的**唯一只读目录**。
///
/// 工具定义原来只活在 `lib/main.dart` 的私有字段 `_toolDefs` 里，菜单、Agent 与
/// 测试各拿不到同一份真相。现在 `_initSearchAndTools()` 仍然负责"什么时候注册哪些
/// 工具"（基础工具在 await 之前同步注册、浏览器四件套与搜索工具按可用性条件注册），
/// 但它把结果写进本目录；读取方（Agent、模板编辑器、只读测试出口）只从目录读。
///
/// **外部 MCP 工具不在这里**（change `add-mcp-client` design D4）：目录是
/// 「模板可写清单」的校验源（[resolve] 对未知名字抛 [UnknownToolsException]），而
/// MCP 工具是运行时的、会随服务端离线而消失的集合。写进目录意味着用户模板可以引用
/// 它们，随后服务器离线 ⇒ 创建/发送直接抛 `UnknownToolsException`，把「可选外部
/// 能力」变成「启动失败」。因此它们由 `Agent.toolDefinitions` 在装配时无条件追加
/// （与 `load_skill` 同一先例），`ToolCatalog.nameSet` 永远不含 `mcp__` 前缀。
///
/// 目录对外是只读视图（[definitions] / [names] 均不可修改）；修改只能走
/// [seed]、[registerDynamic] 与 [reset] 这三个维护入口。
class ToolCatalog {
  ToolCatalog._();

  /// 进程内唯一目录（产品只有一个工具来源）。
  static final ToolCatalog instance = ToolCatalog._();

  final Map<String, Map<String, dynamic>> _defs = <String, Map<String, dynamic>>{};

  /// 当前目录里的全部工具定义（只读）。
  Map<String, Map<String, dynamic>> get definitions =>
      Map<String, Map<String, dynamic>>.unmodifiable(_defs);

  /// 当前目录里的全部工具名（只读）。
  List<String> get names => List<String>.unmodifiable(_defs.keys);

  bool contains(String name) => _defs.containsKey(name);

  Map<String, dynamic>? definition(String name) => _defs[name];

  /// 当前目录里的工具名集合（只读，供模板校验使用）。
  Set<String> get nameSet => Set<String>.unmodifiable(_defs.keys);

  static const _groups = [
    (id:'image-generation',label:'图片生成',summaries:{'generate_image':'按提示生成一张会话图片'}),
    (
      id: 'file-read',
      label: '查找与读取文件',
      summaries: {
        'list_dir': '列出目录中的文件与子目录',
        'glob_file': '按路径通配符查找文件',
        'grep_file': '在文件内容中搜索匹配的文本',
        'read_file': '读取文本文件，可指定行范围',
        'read_image': '读取图片文件供模型查看',
      },
    ),
    (
      id: 'file-write',
      label: '写入与编辑文件',
      summaries: {'write_file': '创建文件或覆盖其内容', 'edit_file': '替换文件中匹配的文本'},
    ),
    (
      id: 'web',
      label: '搜索与读取网页',
      summaries: {'web_search': '搜索网页并返回相关结果', 'web_fetch': '读取指定网址的网页内容'},
    ),
    (
      id: 'browser',
      label: '操作浏览器',
      summaries: {
        'browser_navigate': '在浏览器中打开网址',
        'browser_click': '点击页面元素',
        'browser_type': '在页面元素中输入文本',
        'browser_snapshot': '查看当前页面的结构与内容',
      },
    ),
    (id: 'command', label: '执行命令', summaries: {'run_command': '运行本机命令并读取执行结果'}),
    (
      id: 'prompt-library',
      label: '角色卡与提示词',
      summaries: {
        'prompt_lookup': '查找当前场景的素材或查看自己的组合',
        'prompt_draft': '在当前场景起草可复用的角色卡与规则片段',
      },
    ),
    (
      id: 'utilities',
      label: '辅助工具',
      summaries: {
        'get_current_time': '查询当前时间',
        'read_spill': '读取保存在溢写文件中的完整工具输出',
        'spawn_subagent': '将任务委派给子 agent',
        'load_skill': '加载技能说明。网关会自动提供此工具，取消勾选后仍可使用',
      },
    ),
  ];

  /// 将当前已注册的可选工具按用途分组，供模板目录返回。
  List<Map<String, Object>> get toolGroups {
    final ungrouped = Map.of(_defs);
    final groups = <Map<String, Object>>[];
    for (final group in _groups) {
      final tools = [
        for (final entry in group.summaries.entries)
          if (ungrouped.remove(entry.key) != null)
            {'name': entry.key, 'summary': entry.value},
      ];
      if (tools.isNotEmpty) {
        groups.add({'id': group.id, 'label': group.label, 'tools': tools});
      }
    }
    if (ungrouped.isNotEmpty) {
      groups.add({
        'id': 'other',
        'label': '其他',
        'tools': [
          for (final entry in ungrouped.entries)
            {
              'name': entry.key,
              'summary': entry.value['description']?.toString() ?? entry.key,
            },
        ],
      });
    }
    return groups;
  }

  static const _codexOverlaps = {
    'read_file',
    'list_dir',
    'glob_file',
    'grep_file',
    'write_file',
    'edit_file',
    'run_command',
  };

  List<String> recommendedTools({required bool isCodex}) => [
    for (final name in kBaseToolNames)
      if (contains(name) && (!isCodex || !_codexOverlaps.contains(name))) name,
  ];

  /// 用一份完整定义表替换目录内容（`_initSearchAndTools()` 同步/条件注册后调用）。
  void seed(Map<String, Map<String, dynamic>> defs) {
    _defs
      ..clear()
      ..addAll(defs);
  }

  /// 条件注册单条工具（浏览器 / 搜索工具就绪时使用）。
  void registerDynamic(String name, Map<String, dynamic> definition) {
    _defs[name] = definition;
  }

  void reset() => _defs.clear();

  /// 按模板的工具清单挑出实际要交给模型的定义，保持清单顺序。
  ///
  /// 任何不在目录里的名字都会让整次解析**失败**并列出名字（不静默少给）。
  List<Map<String, dynamic>> resolve(List<String> toolNames,
      {String context = ''}) {
    final unknown = <String>[
      for (final name in toolNames)
        if (!_defs.containsKey(name)) name,
    ];
    if (unknown.isNotEmpty) {
      throw UnknownToolsException(unknown, context: context);
    }
    return [
      for (final name in toolNames) _defs[name]!,
    ];
  }

  /// 基础工具名（首启默认清单就是这一份，顺序与注册顺序一致）。
  ///
  /// 覆盖 `read_file` / `write_file` / `edit_file` / `list_dir` /
  /// `get_current_time` / `glob_file` / `grep_file` / `read_image` /
  /// `run_command` / `read_spill` / `spawn_subagent` —— 这十一项都是当前产品
  /// 无条件提供的基础能力（`spawn_subagent` 的实际执行见 `lib/services/subagent_runner.dart`）。
  static const List<String> kBaseToolNames = [
    'read_file',
    'write_file',
    'edit_file',
    'list_dir',
    'get_current_time',
    'glob_file',
    'grep_file',
    'read_image',
    'run_command',
    'read_spill',
    'spawn_subagent',
  ];

  /// 旧版首启写出的两项默认工具清单（`read_file`、`list_dir`）。
  ///
  /// 兼容判断必须**针对这个形状**：不多不少正好这两项，且顺序不限。
  static bool isLegacyDefaultTools(List<String> tools) {
    if (tools.length != 2) return false;
    return tools.toSet().containsAll(const ['read_file', 'list_dir']);
  }
}

/// 旧默认工具清单迁移的结果。
class ToolListMigrationResult {
  final AppConfig config;

  /// 每条都是给用户看的一句话（界面上显示；不只是一行日志）。
  final List<String> notices;

  /// 被升级的模板名。
  final List<String> migratedTemplates;

  const ToolListMigrationResult({
    required this.config,
    required this.notices,
    required this.migratedTemplates,
  });

  bool get changed => migratedTemplates.isNotEmpty;
}

/// 旧版首启写出的两项默认清单 → 当前基础工具清单。
///
/// 只改**旧默认形状**（恰好 `read_file` + `list_dir` 两项）：用户自定义的其它清单
/// （收窄或扩展过的）原样保留。升级必须**可见**：返回的
/// [ToolListMigrationResult.notices] 由界面显示，不能只写一行日志。
class ToolListMigration {
  const ToolListMigration._();

  static ToolListMigrationResult migrate(AppConfig config) {
    final notices = <String>[];
    final migrated = <String>[];
    final types = <String, AgentTypeConfig>{};
    for (final entry in config.agentTypes.entries) {
      final template = entry.value;
      if (entry.key != 'general' ||
          template.toolsExplicit ||
          !ToolCatalog.isLegacyDefaultTools(template.tools)) {
        types[entry.key] = template;
        continue;
      }
      final upgraded = AgentTypeConfig(
        name: template.name,
        provider: template.provider,
        model: template.model,
        systemPrompt: template.systemPrompt,
        promptComposition: template.promptComposition,
        imageGenerationModel: template.imageGenerationModel,
        tools: List<String>.unmodifiable(ToolCatalog.kBaseToolNames),
        thinkingEffort: template.thinkingEffort,
        maxContextTokens: template.maxContextTokens,
        compactionThresholdPercent: template.compactionThresholdPercent,
        compactionWaitThresholdPercent:
            template.compactionWaitThresholdPercent,
        inputModalities: template.inputModalities,
        commandTimeoutMs: template.commandTimeoutMs,
        commandMaxTimeoutMs: template.commandMaxTimeoutMs,
        standingRequirements: template.standingRequirements,
      );
      types[entry.key] = upgraded;
      migrated.add(entry.key);
      notices.add('Agent 模板 "${entry.key}" 的工具清单是旧版首启默认的两项'
          '（read_file、list_dir），已升级为当前 ${ToolCatalog.kBaseToolNames.length} '
          '项基础工具；自定义清单不会被改动。');
    }
    return ToolListMigrationResult(
      config: migrated.isEmpty ? config : config.copyWith(agentTypes: types),
      notices: List<String>.unmodifiable(notices),
      migratedTemplates: List<String>.unmodifiable(migrated),
    );
  }
}
