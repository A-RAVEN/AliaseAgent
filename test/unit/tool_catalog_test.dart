import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/services/tool_catalog.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';

/// 工具目录（change `add-agent-object-and-templates` 任务 1.3）。
///
/// 固定的是：目录是读取工具定义的唯一入口、未知名字必须显式报错并列名、
/// 条件注册与读取看到的是同一份真相。
void main() {
  Map<String, dynamic> def(String name) => {
        'name': name,
        'description': 'definition of $name',
        'input_schema': {
          'type': 'object',
          'properties': {},
          'required': [],
        },
      };

  setUp(() => ToolCatalog.instance.reset());
  tearDown(() => ToolCatalog.instance.reset());

  test('已有模板缺省工具及旧工具迁移均不会授权生图', () {
    final catalog = ToolCatalog.instance;
    catalog.seed({for (final name in [...ToolCatalog.kBaseToolNames, 'generate_image']) name:def(name)});
    for (final tools in [null, <String>[], ['read_file'], ['read_file','list_dir']]) {
      final template = AgentTypeConfig.fromJson('general', {
        'provider':'p','model':'chat', if (tools != null) 'tools': tools,
      });
      final old = AppConfig(version:1,providers:const {},agentTypes:{'general':template});
      final upgraded = ToolListMigration.migrate(old).config.agentTypes['general']!;
      expect(upgraded.tools,isNot(contains('generate_image')));
      expect(catalog.resolve(upgraded.tools).map((e)=>e['name']),isNot(contains('generate_image')));
    }
    expect(catalog.recommendedTools(isCodex:false),isNot(contains('generate_image')));
    expect(catalog.recommendedTools(isCodex:true),isNot(contains('generate_image')));
  });

  test('工具组覆盖注册目录，条件缺席与新工具回退随目录变化', () {
    final catalog = ToolCatalog.instance;
    catalog.seed({
      for (final name in ToolCatalog.kBaseToolNames) name: def(name),
      'load_skill': def('load_skill'),
      'new_tool': def('new_tool'),
    });
    final initial = catalog.toolGroups;
    expect(initial.map((group) => group['id']), [
      'file-read',
      'file-write',
      'command',
      'utilities',
      'other',
    ]);
    expect(initial.last['tools'], [
      {'name': 'new_tool', 'summary': 'definition of new_tool'},
    ]);
    catalog.registerDynamic('web_fetch', def('web_fetch'));
    catalog.registerDynamic('browser_snapshot', def('browser_snapshot'));
    final groups = catalog.toolGroups;
    expect(groups.map((group) => group['id']), [
      'file-read',
      'file-write',
      'web',
      'browser',
      'command',
      'utilities',
      'other',
    ]);
    final tools = groups.expand(
      (group) => group['tools'] as List<Map<String, String>>,
    );
    expect(tools.map((tool) => tool['name']), unorderedEquals(catalog.names));
    expect(
      tools.singleWhere((tool) => tool['name'] == 'load_skill')['summary'],
      contains('网关会自动提供'),
    );
  });

  test('推荐工具限于已注册的基础工具，Codex 保留图片读取', () {
    final catalog = ToolCatalog.instance;
    catalog.seed({
      'read_file': def('read_file'),
      'read_image': def('read_image'),
      'web_search': def('web_search'),
    });
    expect(catalog.recommendedTools(isCodex: false), [
      'read_file',
      'read_image',
    ]);
    expect(catalog.recommendedTools(isCodex: true), ['read_image']);
  });

  test('注册与读取的是同一份目录：names 与 definitions 的键完全一致', () {
    ToolCatalog.instance.seed({
      'alpha': def('alpha'),
      'beta': def('beta'),
    });
    final names = ToolCatalog.instance.names;
    final defs = ToolCatalog.instance.definitions;
    // ignore: avoid_print
    print('  [OBS] names=$names definitions键=${defs.keys.toList()} '
        '每个定义的 name 字段=${defs.values.map((d) => d['name']).toList()}');
    expect(names, ['alpha', 'beta']);
    expect(defs.keys.toList(), names);
    expect(defs.values.every((d) => names.contains(d['name'])), isTrue,
        reason: '目录里的键必须与定义自己的 name 对得上，否则读取方会认错工具');
    expect(ToolCatalog.instance.definition('alpha'), same(defs['alpha']));
  });

  test('未知工具名必须显式报错并列出名字，不静默过滤', () {
    ToolCatalog.instance.seed({'alpha': def('alpha')});
    var message = '';
    try {
      ToolCatalog.instance.resolve(['alpha', 'nope', 'also_missing']);
      fail('未知工具必须让解析失败，不许只把 known 的返回');
    } on UnknownToolsException catch (e) {
      message = e.toString();
      expect(e.names, ['nope', 'also_missing']);
    }
    // ignore: avoid_print
    print('  [OBS] 未知工具报错=$message');
    expect(message, contains('nope'));
    expect(message, contains('also_missing'));
    expect(message, contains('不会静默丢弃'));
  });

  test('解析按模板清单的顺序返回定义，并只返回清单里的工具', () {
    ToolCatalog.instance.seed({
      'alpha': def('alpha'),
      'beta': def('beta'),
      'gamma': def('gamma'),
    });
    final resolved = ToolCatalog.instance.resolve(['gamma', 'alpha']);
    // ignore: avoid_print
    print('  [OBS] 模板清单 [gamma, alpha] -> '
        '${resolved.map((d) => d['name']).toList()}');
    expect(resolved.map((d) => d['name']).toList(), ['gamma', 'alpha']);
  });

  test('目录对外只读：改返回的集合不会改到目录本体', () {
    ToolCatalog.instance.seed({'alpha': def('alpha')});
    expect(() => ToolCatalog.instance.names.add('x'), throwsUnsupportedError);
    expect(() => ToolCatalog.instance.definitions['x'] = def('x'),
        throwsUnsupportedError);
    expect(() => ToolCatalog.instance.nameSet.add('x'), throwsUnsupportedError);
    expect(ToolCatalog.instance.names, ['alpha']);
  });

  test('条件注册可追加工具；reset 之后目录为空', () {
    ToolCatalog.instance.seed({'alpha': def('alpha')});
    ToolCatalog.instance.registerDynamic('web_search', def('web_search'));
    // ignore: avoid_print
    print('  [OBS] 条件注册后=${ToolCatalog.instance.names}');
    expect(ToolCatalog.instance.names, ['alpha', 'web_search']);
    ToolCatalog.instance.reset();
    expect(ToolCatalog.instance.names, isEmpty);
  });

  test('基础工具名覆盖当前十一项基础能力（含 spawn_subagent）', () {
    // ignore: avoid_print
    print('  [OBS] 基础工具=${ToolCatalog.kBaseToolNames}');
    expect(ToolCatalog.kBaseToolNames.length, 11);
    expect(
        ToolCatalog.kBaseToolNames,
        containsAll([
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
        ]));
  });

  test('旧默认清单只认"恰好 read_file + list_dir 两项"这一种形状', () {
    // ignore: avoid_print
    print('  [OBS] 旧形状判定：两项=${ToolCatalog.isLegacyDefaultTools(['read_file', 'list_dir'])} '
        '顺序反转=${ToolCatalog.isLegacyDefaultTools(['list_dir', 'read_file'])} '
        '三项=${ToolCatalog.isLegacyDefaultTools(['read_file', 'list_dir', 'run_command'])} '
        '一项=${ToolCatalog.isLegacyDefaultTools(['read_file'])}');
    expect(ToolCatalog.isLegacyDefaultTools(['read_file', 'list_dir']), isTrue);
    expect(ToolCatalog.isLegacyDefaultTools(['list_dir', 'read_file']), isTrue);
    expect(
        ToolCatalog.isLegacyDefaultTools(['read_file', 'list_dir', 'run_command']),
        isFalse);
    expect(ToolCatalog.isLegacyDefaultTools(['read_file']), isFalse);
  });
}
