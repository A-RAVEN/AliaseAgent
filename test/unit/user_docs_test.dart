import 'dart:io';

import 'package:alias_agent/services/runtime_paths.dart';
import 'package:flutter_test/flutter_test.dart';

/// 用户文档 ↔ 代码 的一致性检查（change `add-user-docs`，design D4）。
///
/// 这个测试**只核对名字对不对得上**，不判断"说明写得准不准"—— 后者写不成一条
/// 能失败的断言（只能写成恒真的"文档非空"），所以不写。内容准不准靠人读。
///
/// 五条检查：
///   ① `Docs/user-guide/` 下每份文档都在 README 的功能索引里被链接；
///   ② README 索引里链的每个文件都真实存在（与①合起来即"双向一致"）；
///   ③ 文档里出现的配置键，都能在产品代码的配置解析路径里找到；
///   ④ 文档里出现的工具名与工具参数名，都能在 `lib/main.dart` 的工具定义里找到；
///   ⑤ 反向：代码里注册的每个工具名、代码里解析的每个配置键，都必须在文档里出现过
///      （加了工具或配置键却不写文档 ⇒ 红）；
///   ⑥ 文档里标成"界面文案"的句子，必须在 `lib/` 下原样找得到（见
///      [_uiTextMarker]）—— 界面上改了文案而文档没跟着改 ⇒ 红。
///
/// 断言前逐条打印现场：找到几份文档、索引里有几条、每个名字在哪儿找到的。

/// 用户文档所在目录（相对仓库根）。
const _userGuideDir = 'Docs/user-guide';

/// README 里功能索引那一节的标题。
const _indexHeading = '## 功能文档索引';

/// 产品代码里"配置键的解析路径"，Dart 侧。文档中的配置键必须能在这些文件里找到。
const _dartConfigSourcePaths = <String>[
  'lib/models/app_config.dart', // version / providers / agent_types / search / profile
  'lib/models/agent_type_config.dart', // provider / model / system_prompt / tools / avatar_path ...
  'lib/models/user_profile.dart', // profile 块的 avatar_path / user_id（change chat-bubbles-avatars）
  'lib/models/provider_config.dart', // api_key / base_url
  // 外部 MCP 服务器块（change add-mcp-client）：servers / command / args / env / cwd /
  // url / headers / enabled / 三个超时键都在这里解析；文档里的这些键必须能在该文件找到。
  'lib/models/mcp_config.dart',
  // 第一次启动的对话框写出的那份配置：providers 里的键名 anthropic、
  // agent_types 里的键名 general 都在这里写出来。
  'lib/ui/setup_dialog.dart',
];

/// 产品代码里"配置键的解析路径"，C++ 侧（`search` 段里各搜索服务的键）。
/// 只取"读配置"那一段函数，不取同一个文件里"拼响应"用的键（那些不是配置键）。
const _cppConfigSourcePaths = <String>[
  'sidecar/src/search_provider.cpp',
];
const _cppConfigRegionStart = 'ensure_search_infra_impl';
const _cppConfigRegionEnd = 'get_search_providers_json';

/// 工具定义所在文件。
///
/// change `web-ui-core-shim` 任务 2.1：工具目录播种（基础工具 + load_skill schema、
/// 浏览器/搜索条件注册）从 `lib/main.dart` 抽取为共享函数供 Flutter 与无头核心两侧
/// 调用，定义表随之搬到 `lib/services/tool_bootstrap.dart`。这里只改**源码位置**，
/// 断言（文档里的名字必须都能在工具定义里找到）不变。
const _mainDartPath = 'lib/services/tool_bootstrap.dart';

/// 工具定义那一段的起止标记（用标记而不是行号，行号会被后续编辑顶偏）。
const _toolRegionStart = 'final base = <String, Map<String, dynamic>>{';

/// 工具定义写完、注册进唯一目录的那一刻（change `add-agent-object-and-templates`
/// 任务 1.3 之后，终点从私有 `_toolDefs` 改成 `ToolCatalog`）。
const _toolRegionEnd = 'ToolCatalog.instance.seed(base);';

/// 第二个工具定义来源：`load_skill` 的定义常量（change `add-skill-mechanism`）。
const _skillToolDefinitionPath = 'lib/services/skills/skill_catalog_service.dart';
const _skillToolDefinitionStart =
    'const Map<String, dynamic> kLoadSkillToolDefinition = {';

/// 第三类来源：**终态控制工具**（`group_route` / `group_react`）的定义常量。
///
/// 它们不进 `ToolCatalog`（调用时被 Agent 拦截、不写 tool 行），但用户文档会把它们的
/// 字段名当代码名写（`pass` / `message` / `members`）——名字必须能在真实定义里核到，
/// 所以单独作为"工具定义"来源参与文档一致性检查（不混进"注册的工具"反向检查）。
const _routeToolDefinitionPath = 'lib/services/group_router.dart';
const _routeToolDefinitionStart =
    'const Map<String, dynamic> kGroupRouteToolDefinition = {';
const _reactToolDefinitionPath = 'lib/services/group_reaction.dart';
const _reactToolDefinitionStart =
    'const Map<String, dynamic> kGroupReactToolDefinition = {';

/// 文档里允许出现的、既不是配置键也不是工具/参数名，但确实是代码里存在的名字。
/// 每条都要写清"它在哪个文件里出现"，测试会逐条去该文件里核对 —— 核对不上的条目
/// 会让测试变红，所以这份清单自己也会腐烂不了。
const _otherCodeNames = <String, String>{
  // 可用性探测：启动时问一次"本机浏览器能不能用"，用来决定四个浏览器工具要不要
  // 注册。模型不能调用它，它不是工具。
  'browser_available': 'lib/services/sidecar_bridge.dart',
  // PowerShell 的换目录命令名。命令工具的说明文字里写着"pass workdir instead of
  // using cd"（告诉模型别用 cd），用户文档讲"要不要 cd"时也会把这两个字母括起来，
  // 所以文档一致性检查会在产品代码里逐一核到这个记号。工具说明随
  // `web-ui-core-shim` 2.1 搬到了共享播种文件。
  'cd': 'lib/services/tool_bootstrap.dart',
  // 子运行的可区分失败码（add-spawn-subagent-tool）：它们不是工具名也不是配置键，
  // 但会在用户文档与工具结果里原样出现；每个都必须在运行器里真实存在。
  'invalid_task': 'lib/services/subagent_runner.dart',
  'invalid_agent_type': 'lib/services/subagent_runner.dart',
  // 群主合并轮的可归因失败码（change `persistent-group-owner` 11.5）：用户文档会写出
  // 它们，但它们是错误码不是工具参数；定义在 group_router.dart 的常量里。
  'missing_group_route': 'lib/services/group_router.dart',
  'invalid_group_route': 'lib/services/group_router.dart',
  // 工具协议字段名（12 错误走返回值）：文档会写 is_error / tool_result；它们在
  // agent.dart 的请求装配里真实存在，不是工具名/配置键。
  'is_error': 'lib/services/agent.dart',
  'tool_result': 'lib/services/agent.dart',
  'workspace_unavailable': 'lib/services/subagent_runner.dart',
  'child_session_failed': 'lib/services/subagent_runner.dart',
  'child_create_failed': 'lib/services/subagent_runner.dart',
  'subagent_failed': 'lib/services/subagent_runner.dart',
  'subagent_cancelled': 'lib/services/subagent_runner.dart',
  'empty_final_response': 'lib/services/subagent_runner.dart',
  'subagent_busy': 'lib/services/subagent_runner.dart',
  'subagent_exception': 'lib/services/subagent_runner.dart',
  'cleanup_failed': 'lib/services/subagent_runner.dart',
  // 模型目录条目的 JSON 字段名（add-provider-model-discovery）：不是配置键（它们
  // 只出现在 `providers.<名>.models` 数组的元素里），但用户文档讲解目录字段时
  // 会用反引号写出来，逐个到解析它们的文件里核对存在性。
  // 群聊的消息作者与可见性（change agent-group-chat）：不是配置键也不是工具名，
  // 但用户文档讲"谁写的、谁能看"时会用反引号写出来；到真实解析符号所在的
  // Message.toRow / fromRow 里核对（列名与缺省值都在那个文件）。
  'author': 'lib/models/message.dart',
  'visibility': 'lib/models/message.dart',
  'public': 'lib/models/message.dart',
  'display_name': 'lib/models/model_catalog_entry.dart',
  'context_window': 'lib/models/model_catalog_entry.dart',
  'native_endpoints': 'lib/models/model_catalog_entry.dart',
  'pricing': 'lib/models/model_catalog_entry.dart',
  // 技能 frontmatter 的规范字段名（add-skill-mechanism）：用户文档讲"SKILL.md 怎么写"
  // 时会用反引号写出这些可选字段名。它们不是配置键、也不是工具参数，但确实在解析
  // 这些字段的那个文件里逐一存在。
  'license': 'lib/services/skills/skill_frontmatter.dart',
  'metadata': 'lib/services/skills/skill_frontmatter.dart',
  'compatibility': 'lib/services/skills/skill_frontmatter.dart',
  // 无头核心 message.query 的 RPC 参数名与 anchor 取值（web-chat-screen）：用户文档
  // 讲分页（尾锚/反向游标）时用反引号写出这些名字。它们不是工具参数，但确实在解析
  // 它们的 headless_core.dart 里逐一存在（params['anchor'/'before'/'cursor']、
  // anchor 取值 'tail'/'head'）。
  'anchor': 'lib/core/headless_core.dart',
  'tail': 'lib/core/headless_core.dart',
  'head': 'lib/core/headless_core.dart',
  'cursor': 'lib/core/headless_core.dart',
  'before': 'lib/core/headless_core.dart',
  // web 管理屏的 RPC 参数名与阶段名（change `web-management-ui`）：用户文档讲管理
  // RPC 参数、模板删除守卫与附件上传时用反引号写出这些名字。它们不是配置键也不是
  // 工具参数，但确实在解析/产生它们的文件里逐一存在。
  'attachments': 'lib/core/headless_core.dart',
  'base64': 'lib/core/headless_core.dart',
  'filename': 'lib/core/headless_core.dart',
  'rename_from': 'lib/core/headless_core.dart',
  // 会话表里的模板引用列名（模板删除守卫讲的"悬空引用"就是它）。
  'agent_type': 'lib/models/session.dart',
  // 会话 / 组的工作路径设置值（change `custom-workspace`）：不是配置键，是
  // `sessions.workspace` 列；文档讲「显示 / 切换 / 落库」时用反引号写它，到 Session
  // 的读写字段里核对存在性。
  'workspace': 'lib/models/session.dart',
  // 文件夹选择框（`workspace.listDirs`）回包的字段名（change `custom-workspace` 返工
  // 任务 12.7）：用户文档讲「列子目录 / 上级 / 存在性」时用反引号写出它们；不是配置
  // 键也不是工具参数，到产生它们的 `WorkspaceDirListing` / `WorkspaceDirEntry` 里核对。
  'parent': 'lib/services/workspace.dart',
  'directories': 'lib/services/workspace.dart',
  'exists': 'lib/services/workspace.dart',
  // 自发反应的开关与反应链词汇（change `group-reactive-mode`）：用户文档讲开关、哨兵、
  // 步骤状态与调度时用反引号写出这些名字。它们不是配置键（开关是 sessions 列）也不是
  // 工具参数，但确实是代码里的名字 —— 逐条指到它出现的文件。
  'reactions_enabled': 'lib/models/session.dart',
  'reactionsEnabled': 'lib/models/session.dart',
  // 并行反应开关（change `group-parallel-reactions` D1）：用户文档讲「组设置、sessions
  // 列、不是 config.json 键」时写出列名；到迁移语句/模型注释所在的文件里核对。
  'parallel_enabled': 'lib/services/database_service.dart',
  // 群主成员 id（change `group-smart-routing` D1 / schema v13→v14）：用户文档讲
  // 「群主是 sessions 表的一列、不是 config.json 键」时写出列名；到迁移语句所在的
  // 文件里核对（`ADD COLUMN owner_member_id TEXT`）。
  'owner_member_id': 'lib/services/database_service.dart',
  // 每组的反应轮数上限（change `group-reactive-mode` R.5 / design D13）：文档讲
  // 「默认 8、范围 1..50、留空恢复默认、不是 config.json 键」时写出这些名字。
  'max_reaction_rounds': 'lib/models/session.dart',
  // 链的封闭取值（kGroupChainStatuses / kGroupChainStopReasons 里就是这些词）。
  'idle': 'lib/services/group_reaction.dart',
  'running': 'lib/services/group_reaction.dart',
  'completed': 'lib/services/group_reaction.dart',
  'cancelled': 'lib/services/group_reaction.dart',
  'failed': 'lib/services/group_reaction.dart',
  'all_passed': 'lib/services/group_reaction.dart',
  'round_cap': 'lib/services/group_reaction.dart',
  'no_members': 'lib/services/group_reaction.dart',
  // 表名与列名（文档说清「它是 sessions 表的列，不是 config.json 键」）。
  'sessions': 'lib/services/database_service.dart',
  'created_at': 'lib/models/message.dart',
  'seq': 'lib/models/message.dart',
  // 反应链 step 的封闭取值（`kReactionStepStatuses` 里就是这几个词）。
  'empty': 'lib/services/group_reaction.dart',
  'forced_pass': 'lib/services/group_reaction.dart',
  'forced_empty': 'lib/services/group_reaction.dart',
  // 可归因错误码与调度状态字段（GroupException.code / GroupSendOutcome.toJson）。
  'no_speaker': 'lib/services/group_service.dart',
  'no_trigger': 'lib/services/group_service.dart',
  'started': 'lib/services/group_service.dart',
  'busy': 'lib/services/group_service.dart',
  'speaker': 'lib/core/headless_core.dart',
  'steps': 'lib/services/group_service.dart',
  'rounds': 'lib/services/group_service.dart',
  'status': 'lib/services/group_service.dart',
  'error': 'lib/services/group_service.dart',
  // 成员快照的 JSON 字段（change `group-chat-layout` 成员视图）：用户文档讲「真实上下文」
  // 时用反引号写出 `system` / `messages` / `tools`；`tools` 同时是配置键，另两个到产生
  // 它们（ContextSnapshot.toJson）的文件里核对存在性。
  'system': 'lib/services/context_snapshot.dart',
  'messages': 'lib/services/context_snapshot.dart',
  // 组上下文随核心重启丢失时的 sidecar 错误码（change `group-chat-layout` R.14）：
  // 用户文档讲「重启后回落缺省、不会报 unknown_context」时用反引号写出它；到定义
  // getWorkspace 契约（未知句柄返回什么）的文件里核对。
  'unknown_context': 'lib/services/sidecar_bridge.dart',
  // 结构化 PASS（change group-reactive-mode R.10）：终态工具名、可归因错误码与 steps
  // 状态都由 group_reaction.dart / group_service.dart 产生；用户文档讲「怎么沉默」时
  // 会用反引号写出它们。
  'group_react': 'lib/services/group_reaction.dart',
  // 外部 harness 的 CLI 名（change dd-external-harness-agent 10.5）：用户文档用
  // 反引号写它；产品代码里的发现链真实存在这个可执行文件名。
  'codex': 'lib/services/external/codex_locator.dart',
  'missing_group_react': 'lib/services/group_reaction.dart',
  'invalid_group_react': 'lib/services/group_reaction.dart',
  'message': 'lib/services/group_reaction.dart',
  // 持久群主的路由轮（change `persistent-group-owner`）：终态控制工具 `group_route`
  // 与 `group_react` 同口径 —— 不进 ToolCatalog，只在该轮注入 toolsJson；文档讲
  // 「路由轮只暴露一个工具」时用反引号写出它，所以指到定义它的文件。
  'group_route': 'lib/services/group_router.dart',
  'passed': 'lib/services/group_service.dart',
  'replied': 'lib/services/group_service.dart',
  // 外部 MCP 服务器（change `add-mcp-client`）：用户文档讲协议时代 / 传输 / 状态时用
  // 反引号写出这些名字。它们不是配置键也不是工具名，但确实是代码里的枚举值、日志词或
  // 状态 JSON 字段 —— 逐条指到它出现的文件（`mcp_manager.dart` 的日志与状态 JSON、
  // `mcp_connection.dart` 的握手方法名、`mcp_tools.dart` 的公开名前缀常量）。
  'stdio': 'lib/services/mcp/mcp_manager.dart',
  'transport': 'lib/services/mcp/mcp_manager.dart',
  'state': 'lib/services/mcp/mcp_manager.dart',
  'disabled': 'lib/services/mcp/mcp_manager.dart',
  'connecting': 'lib/services/mcp/mcp_manager.dart',
  'connected': 'lib/services/mcp/mcp_manager.dart',
  'era': 'lib/services/mcp/mcp_manager.dart',
  'modern': 'lib/services/mcp/mcp_connection.dart',
  'legacy': 'lib/services/mcp/mcp_connection.dart',
  'reconnected': 'lib/services/mcp/mcp_manager.dart',
  'closed': 'lib/services/mcp/mcp_manager.dart',
  'initialize': 'lib/services/mcp/mcp_connection.dart',
  'mcp__': 'lib/services/mcp/mcp_tools.dart',
  // 浏览器按需截图的响应字段与可归因错误码（change browser-headless-panel）：用户
  // 文档讲 `browser.screenshot` 的返回形状与「无存活会话」失败时用反引号写出它们。
  // 不是配置键也不是工具参数，但确实在产生/解析它们的文件里逐一存在：
  // `image`/`mime` 是核心转发的 JSON 字段（headless_core.dart），`no_session` 是
  // sidecar 在 browser_screenshot 里给出的可归因 code（browser.cpp）。
  'image': 'lib/core/headless_core.dart',
  'mime': 'lib/core/headless_core.dart',
  'no_session': 'sidecar/src/browser.cpp',
};

/// 文档里"允许出现的、既不是配置键也不是工具名、但确实是代码里存在的名字"清单。
const _uiTextMarker = '界面文案：';

void main() {
  group('用户文档与代码的一致性', () {
    test('README 的功能索引与 Docs/user-guide/ 双向一致', () {
      final docsDir = Directory(_userGuideDir);
      final readme = File('README.md').readAsStringSync();

      // ---- 现场：目录里有哪些文档 ----
      final docFiles = <String>[];
      if (docsDir.existsSync()) {
        for (final f in docsDir.listSync().whereType<File>()) {
          final n = f.uri.pathSegments.last;
          if (n.endsWith('.md')) docFiles.add(n);
        }
      }
      docFiles.sort();
      // ignore: avoid_print
      print('[文档] $_userGuideDir 下共 ${docFiles.length} 份：$docFiles');

      // ---- 现场：README 索引里链了哪些文档 ----
      final headingAt = readme.indexOf(_indexHeading);
      // ignore: avoid_print
      print('[索引] README 里 "$_indexHeading" 出现在第 '
          '${headingAt < 0 ? '(缺失)' : '${readme.substring(0, headingAt).split('\n').length} 行'}');
      final linkPattern =
          RegExp(r'\]\((?:\./)?' + RegExp.escape(_userGuideDir) + r'/([A-Za-z0-9._-]+\.md)\)');
      final linked = linkPattern
          .allMatches(readme)
          .map((m) => m.group(1)!)
          .toSet()
          .toList()
        ..sort();
      // ignore: avoid_print
      print('[索引] 链了 ${linked.length} 份：$linked');

      expect(headingAt >= 0, isTrue,
          reason: 'README 里找不到功能索引那一节（标题应为 "$_indexHeading"）');
      expect(docFiles, isNotEmpty,
          reason: '$_userGuideDir 下没有任何使用文档 —— 每个面向用户的功能都要有一份');

      // ---- ① 目录 → 索引 ----
      final missingFromIndex =
          docFiles.where((n) => !linked.contains(n)).toList();
      // ignore: avoid_print
      print('[① 目录里有、索引里没链] $missingFromIndex');
      expect(missingFromIndex, isEmpty,
          reason: '这些文档存在但 README 索引里没有链接：$missingFromIndex');

      // ---- ② 索引 → 目录 ----
      final missingOnDisk =
          linked.where((n) => !docFiles.contains(n)).toList();
      // ignore: avoid_print
      print('[② 索引里链了、磁盘上没有] $missingOnDisk');
      expect(missingOnDisk, isEmpty,
          reason: 'README 索引链了不存在的文件：$missingOnDisk');
    });

    test('文档里的配置键都能在代码的配置解析路径里找到', () {
      final configKeys = _configKeysFromCode();
      final configKeyList = configKeys.toList()..sort();
      // ignore: avoid_print
      print('[代码] 配置解析路径里的键（${configKeys.length} 个）：$configKeyList');

      final docFiles = _docFiles();
      expect(docFiles, isNotEmpty, reason: '$_userGuideDir 下没有任何使用文档');

      // 文档里"当成配置键写出来"的地方 = ```json 代码块里形如 "键": 的行。
      final usedKeys = <String, List<String>>{}; // 键 → 出现在哪些文档
      for (final file in docFiles) {
        for (final key in _jsonKeysInFencedBlocks(file.readAsStringSync())) {
          usedKeys.putIfAbsent(key, () => []).add(_name(file));
        }
      }
      // ignore: avoid_print
      print('[文档] 当成配置键写出来的 ${usedKeys.length} 个：');
      for (final entry in usedKeys.entries) {
        final known = configKeys.contains(entry.key);
        // ignore: avoid_print
        print('    ${entry.key} ← ${entry.value.join(", ")}'
            '${known ? "" : "   ← 代码里找不到"}');
      }

      // ---- ③ 文档 → 代码 ----
      final unknown =
          usedKeys.keys.where((k) => !configKeys.contains(k)).toList()..sort();
      expect(unknown, isEmpty,
          reason: '这些键在文档里当成配置键写，但代码的配置解析路径里没有：$unknown');

      // ---- ⑤ 反向：代码 → 文档 ----
      final undocumented =
          configKeys.where((k) => !usedKeys.containsKey(k)).toList()..sort();
      // ignore: avoid_print
      print('[⑤ 代码里有、文档里没写] $undocumented');
      expect(undocumented, isEmpty,
          reason: '代码解析这些配置键，但没有一份文档把它们写成配置键：$undocumented');
    });

    test('文档里的工具名与工具参数名都能在工具定义里找到', () {
      final registered = _registeredToolNames();
      final definitionNames = _toolDefinitionNames();
      final registeredList = registered.toList()..sort();
      final definitionList = definitionNames.toList()..sort();
      // ignore: avoid_print
      print('[代码] 注册的工具（${registered.length} 个）：$registeredList');
      // ignore: avoid_print
      print('[代码] 工具定义里出现的名字（${definitionNames.length} 个）：$definitionList');

      final docFiles = _docFiles();
      expect(docFiles, isNotEmpty, reason: '$_userGuideDir 下没有任何使用文档');

      // 文档里用反引号写出来的、形如 read_file / offset 的名字。
      final mentioned = <String, List<String>>{};
      for (final file in docFiles) {
        for (final name in _backtickedCodeNames(file.readAsStringSync())) {
          mentioned.putIfAbsent(name, () => []).add(_name(file));
        }
      }

      final configKeys = _configKeysFromCode();
      final unresolved = <String>[];
      // ignore: avoid_print
      print('[文档] 反引号里写出的 ${mentioned.length} 个代码名：');
      for (final entry in mentioned.entries) {
        final name = entry.key;
        String? where;
        if (registered.contains(name)) {
          where = '注册的工具';
        } else if (definitionNames.contains(name)) {
          where = '工具定义';
        } else if (configKeys.contains(name)) {
          where = '配置键';
        } else if (RuntimeProfile.values.asNameMap().containsKey(name)) {
          where = '运行环境';
        } else if (_otherCodeNames.containsKey(name)) {
          where = _otherCodeNames[name]!;
        }
        if (where == null) {
          unresolved.add(name);
        }
        // ignore: avoid_print
        print('    $name ← ${entry.value.join(", ")}'
            '${where == null ? "   ← 代码里找不到" : "   ✓ $where"}');
      }

      // ---- ④ 文档 → 代码 ----
      expect(unresolved, isEmpty,
          reason: '这些名字在文档里当成代码名写，但代码里找不到：$unresolved');

      // ---- ⑤ 反向：代码 → 文档 ----
      final undocumented =
          registered.where((t) => !mentioned.containsKey(t)).toList()..sort();
      // ignore: avoid_print
      print('[⑤ 注册了但文档里没提] $undocumented');
      expect(undocumented, isEmpty,
          reason: '这些工具已注册，但没有一份文档提到它们：$undocumented');
    });

    test('额外允许的代码名确实存在于它们声称的文件里', () {
      for (final entry in _otherCodeNames.entries) {
        final file = File(entry.value);
        expect(file.existsSync(), isTrue,
            reason: '${entry.key} 声称出现在 ${entry.value}，但该文件不存在');
        final hit = file.readAsStringSync().contains(entry.key);
        // ignore: avoid_print
        print('[清单] ${entry.key} ← ${entry.value}：${hit ? "找到了" : "没找到"}');
        expect(hit, isTrue,
            reason: '${entry.key} 声称出现在 ${entry.value}，但那里找不到它');
      }
    });

    test('文档里标成"界面文案"的句子，在 lib/ 下原样找得到（⑥）', () {
      // 抽出产品代码的全部 Dart 源码，逐条核对文档里标出来的界面文案。
      final sources = <String>[];
      final libDir = Directory('lib');
      if (libDir.existsSync()) {
        for (final f in libDir.listSync(recursive: true).whereType<File>()) {
          if (f.path.endsWith('.dart')) sources.add(f.readAsStringSync());
        }
      }

      final rows = <({String doc, String text})>[];
      for (final f in _docFiles()) {
        for (final line in f.readAsStringSync().split('\n')) {
          final at = line.indexOf(_uiTextMarker);
          if (at < 0) continue;
          for (final m
              in RegExp(r'`([^`]+)`').allMatches(line.substring(at))) {
            rows.add((doc: _name(f), text: m.group(1)!));
          }
        }
      }

      // ignore: avoid_print
      print('[⑥ 界面文案] 共 ${rows.length} 条：');
      for (final r in rows) {
        final hit = sources.any((s) => s.contains(r.text));
        // ignore: avoid_print
        print('[⑥ 界面文案]   ${r.doc}：「${r.text}」→ ${hit ? "代码里有" : "代码里没有"}');
      }
      expect(rows, isNotEmpty,
          reason: '一份文档都没标出界面文案（写法：$_uiTextMarker + 反引号里的原句）'
              '，这条检查会变成空转');

      final missing = [
        for (final r in rows)
          if (!sources.any((s) => s.contains(r.text))) '${r.doc}：「${r.text}」',
      ];
      expect(missing, isEmpty,
          reason: '这些标成界面文案的句子在 lib/ 下找不到（界面改了文案、文档没跟着改？）：'
              '$missing');
    });

    test('配置文档写出 profile 块与模板头像字段（change `chat-bubbles-avatars` 7.5）', () {
      final configDoc = File('$_userGuideDir/configuration.md');
      expect(configDoc.existsSync(), isTrue, reason: '缺少配置文档');
      final configText = configDoc.readAsStringSync();
      // 配置示例（json 代码块）里必须真的出现这些键：反向检查（代码解析了、文档没写）
      // 在 `_configKeysFromCode` 那条用例里，这里补"示例块里看得见"这一层。
      for (final key in const ['profile', 'user_id', 'avatar_path']) {
        // ignore: avoid_print
        print('[配置文档] json 示例含 "$key"=${configText.contains('"$key"')}');
        expect(configText, contains('"$key"'),
            reason: '配置文档的 json 示例缺少 "$key"（模型字段与用户资料块都要可见）');
      }
      // 回退边界：旧版本不认识这些键，保存会丢掉它们（design Risks）。
      expect(configText, contains('旧版本'),
          reason: '配置文档必须写明旧版本不认这两个键、保存会丢');
      expect(configText, contains('备份'),
          reason: '配置文档必须提示降级前备份配置');
    });
  });
}

// ---------------------------------------------------------------------------
// 从文档里抽名字
// ---------------------------------------------------------------------------

String _name(File f) => f.uri.pathSegments.last;

List<File> _docFiles() {
  final dir = Directory(_userGuideDir);
  if (!dir.existsSync()) return const [];
  return dir
      .listSync()
      .whereType<File>()
      .where((f) => f.path.endsWith('.md'))
      .toList()
    ..sort((a, b) => a.path.compareTo(b.path));
}

/// ```json 代码块里形如 `"键":` 的键（文档中"当成配置键写出来"的地方）。
Set<String> _jsonKeysInFencedBlocks(String markdown) {
  final keys = <String>{};
  var inside = false;
  for (final line in markdown.split('\n')) {
    final trimmed = line.trimLeft();
    if (trimmed.startsWith('```')) {
      inside = !inside && trimmed.toLowerCase().contains('json');
      continue;
    }
    if (!inside) continue;
    final m = RegExp(r'^"([a-z][a-z0-9_]*)"\s*:').firstMatch(trimmed);
    if (m != null) keys.add(m.group(1)!);
  }
  return keys;
}

/// 文档里用反引号写出的、全小写下划线形式的代码名（工具名、参数名、配置键）。
Set<String> _backtickedCodeNames(String markdown) {
  final names = <String>{};
  for (final m in RegExp(r'`([a-z][a-z0-9_]{1,40})`').allMatches(markdown)) {
    names.add(m.group(1)!);
  }
  return names;
}

// ---------------------------------------------------------------------------
// 从代码里抽名字
// ---------------------------------------------------------------------------

/// 代码的配置解析路径里出现的键。
Set<String> _configKeysFromCode() {
  final keys = <String>{};
  for (final path in _dartConfigSourcePaths) {
    final src = _readSource(path);
    // Dart：json['键'] 与 '键':（toJson）
    for (final m in RegExp(r'''\[['"]([a-z][a-z0-9_]*)['"]\]''').allMatches(src)) {
      keys.add(m.group(1)!);
    }
    for (final m in RegExp(r'''['"]([a-z][a-z0-9_]*)['"]\s*:''').allMatches(src)) {
      keys.add(m.group(1)!);
    }
  }
  for (final path in _cppConfigSourcePaths) {
    final full = _readSource(path);
    final start = full.indexOf(_cppConfigRegionStart);
    final end = full.indexOf(_cppConfigRegionEnd);
    expect(start >= 0 && end > start, isTrue,
        reason: '$path 里找不到读配置那一段（标记 "$_cppConfigRegionStart" → "$_cppConfigRegionEnd"）');
    final src = full.substring(start, end);
    // C++：cfg.contains("键") 与 cfg["键"]
    for (final m in RegExp(r'''contains\(\s*"([a-z][a-z0-9_]*)"''').allMatches(src)) {
      keys.add(m.group(1)!);
    }
    for (final m in RegExp(r'''\["([a-z][a-z0-9_]*)"\]''').allMatches(src)) {
      keys.add(m.group(1)!);
    }
  }
  expect(keys.length, greaterThanOrEqualTo(10),
      reason: '从配置解析路径里只认出 ${keys.length} 个键，抽取本身可能坏了');
  return keys;
}

String _readSource(String path) {
  final file = File(path);
  expect(file.existsSync(), isTrue,
      reason: '配置解析路径里的 $path 不存在 —— 检查本身需要修');
  return file.readAsStringSync();
}

/// 工具定义那一段的源码（用标记切出来，不用行号）。
///
/// change `add-skill-mechanism` 之后，工具定义不再只有 `lib/main.dart` 一处：
/// `load_skill` 的定义常量住在 `skill_catalog_service.dart`（design D9：不进
/// `kBaseToolNames`，由装配层无条件追加）。两段一起返回，否则文档里写出的
/// `load_skill` / `skill` / `file` 会被判成"代码里找不到"，而它们其实真实存在。
String _toolDefinitionRegion() {
  final src = File(_mainDartPath).readAsStringSync();
  final start = src.indexOf(_toolRegionStart);
  expect(start >= 0, isTrue,
      reason: '$_mainDartPath 里找不到工具定义的起点标记 "$_toolRegionStart"');
  final end = src.lastIndexOf(_toolRegionEnd);
  expect(end > start, isTrue,
      reason: '$_mainDartPath 里找不到工具定义的终点标记 "$_toolRegionEnd"');
  final region = src.substring(start, end);

  final skillSrc = File(_skillToolDefinitionPath).readAsStringSync();
  final skillStart = skillSrc.indexOf(_skillToolDefinitionStart);
  expect(skillStart >= 0, isTrue,
      reason: '$_skillToolDefinitionPath 里找不到工具定义起点标记 '
          '"$_skillToolDefinitionStart"');
  final skillEnd = skillSrc.indexOf('\n};', skillStart);
  expect(skillEnd > skillStart, isTrue,
      reason: '$_skillToolDefinitionPath 里的工具定义常量没有闭合');
  final skillRegion = skillSrc.substring(skillStart, skillEnd);

  // ignore: avoid_print
  print('[代码] 工具定义那一段共 ${region.split('\n').length} 行'
      '（另有技能工具定义 ${skillRegion.split('\n').length} 行）');
  return '$region\n$skillRegion';
}

/// 两个**终态控制工具**的定义源码（`group_route` / `group_react`）。
///
/// 它们不进 `ToolCatalog`、不是"注册的工具"，但确实是产品里的工具定义；用户文档写出的
/// `pass` / `message` / `members` 等字段名必须能在这里核到（否则就是文档写了不存在的
/// 代码名）。用标记切常量，不用行号。
String _controlToolDefinitionRegion() {
  String readDefinition(String path, String start, String label) {
    final src = File(path).readAsStringSync();
    final begin = src.indexOf(start);
    expect(begin >= 0, isTrue,
        reason: '$path 里找不到$label定义起点 "$start"');
    final end = src.indexOf('\n};', begin);
    expect(end > begin, isTrue, reason: '$path 里的$label定义常量没有闭合');
    return src.substring(begin, end);
  }

  final route = readDefinition(
      _routeToolDefinitionPath, _routeToolDefinitionStart, ' `group_route` ');
  final react = readDefinition(
      _reactToolDefinitionPath, _reactToolDefinitionStart, ' `group_react` ');
  // ignore: avoid_print
  print('[代码] 终态控制工具定义共 ${route.split('\n').length + react.split('\n').length} 行');
  return '$route\n$react';
}

/// 真正注册给模型的工具名（工具定义里的 `'name': 'x'`）。
Set<String> _registeredToolNames() {
  final names = <String>{};
  for (final m in RegExp(r"'name':\s*'([a-z][a-z0-9_]*)'")
      .allMatches(_toolDefinitionRegion())) {
    names.add(m.group(1)!);
  }
  expect(names.length, greaterThanOrEqualTo(13),
      reason: '只认出 ${names.length} 个工具，抽取本身可能坏了');
  return names;
}

/// 工具定义里出现的所有名字（工具名 + 输入参数名 + schema 自身的键 + 枚举取值）。
///
/// 除了基础工具与 `load_skill`，还要算上两个**终态控制工具**（它们不进工具目录，
/// 但定义常量真实存在；文档会写它们的三字段）。
Set<String> _toolDefinitionNames() {
  final region =
      '${_toolDefinitionRegion()}\n${_controlToolDefinitionRegion()}';
  final names = <String>{};
  for (final m in RegExp(r"'([a-z][a-z0-9_]*)':").allMatches(region)) {
    names.add(m.group(1)!);
  }
  // 枚举取值（例如 depth 的 basic / deep）也是文档里会写出来的名字。
  for (final m in RegExp(r"'([a-z][a-z0-9_]*)'").allMatches(region)) {
    names.add(m.group(1)!);
  }
  return names;
}
