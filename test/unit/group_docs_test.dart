// 群聊用户文档守卫（change `agent-group-chat` 任务 9.5 / design D15；
// change `group-reactive-mode` 任务 6.3 增自发反应锚点与 web 文案扫描源）。
//
// 与既有 web 文档守卫（整份文档子串包含，从宽）不同，这条**解析 RPC 表行**：
// `group-chat.md` 里必须有一张表，每行第一列是群聊方法名；文档任意处出现不算过。
//
// 另外几条：
//   ② 覆盖层三字段名取自产品解析路径的常量（`instance_overrides.dart`）；
//   ③ `界面文案：` 句子必须在 `lib/` 里逐字存在（只扫 lib/，与既有守卫同口径）；
//   ④ 已知限制锚点存在（重启后视图为空 / 已移除只读 / 空视图与 prefill 错误）；
//   ⑤ **新增**：自发反应的锚点（开关 / `[PASS]` / 取消 / 无深度上限 / `reactions_enabled`），
//      哨兵与开关名取自代码常量；
//   ⑥ **新增**：`界面文案（web）：` 标记的文案必须在 `web/src/group/GroupView.tsx`
//      里逐字存在（新扫描源；不放宽 ③ 的 lib-only 口径）。
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

import 'package:alias_agent/core/headless_core.dart';
import 'package:alias_agent/models/instance_overrides.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/group_reaction.dart';

void _obs(String label, Object? value) {
  // ignore: avoid_print
  print('[群聊文档守卫] $label: $value');
}

/// 解析一份 markdown 里的**表格行**：返回每行去掉首尾 `|` 后按 `|` 切出的单元格。
///
/// 只认以 `|` 开头、以 `|` 结尾的行；表头分隔行（`---`）跳过。这不是"整份文档
/// 子串包含"——方法名必须出现在第一列。
List<List<String>> tableRows(String markdown) {
  final rows = <List<String>>[];
  for (final line in markdown.split('\n')) {
    final trimmed = line.trim();
    if (!trimmed.startsWith('|') || !trimmed.endsWith('|')) continue;
    final cells = trimmed
        .substring(1, trimmed.length - 1)
        .split('|')
        .map((cell) => cell.trim())
        .toList();
    if (cells.every((cell) => RegExp(r'^:?-{2,}:?$').hasMatch(cell))) continue;
    rows.add(cells);
  }
  return rows;
}

void main() {
  final doc = File('Docs/user-guide/group-chat.md');

  test('文档存在且 README 功能索引指向它', () {
    _obs('文档路径', doc.path);
    expect(doc.existsSync(), isTrue, reason: '缺少 Docs/user-guide/group-chat.md');
    final readme = File('README.md').readAsStringSync();
    expect(readme, contains('Docs/user-guide/group-chat.md'),
        reason: 'README 的功能文档索引必须加入群聊文档');
  });

  test('① 解析 RPC 表行：十三个群聊方法逐个出现在第一列', () {
    final markdown = doc.readAsStringSync();
    final rows = tableRows(markdown);
    // ignore: avoid_print
    print('[群聊文档守卫] 表格行数: ${rows.length}');
    final firstColumn = {
      for (final row in rows)
        if (row.isNotEmpty) row.first.replaceAll('`', ''),
    };
    final missing = [
      for (final method in kCoreRpcMethodNames)
        if (method.startsWith('group.') && !firstColumn.contains(method)) method,
    ];
    _obs('代码里的群聊方法', kCoreRpcMethodNames.where((m) => m.startsWith('group.')).toList());
    _obs('表格第一列', firstColumn);
    _obs('表里缺的方法', missing);
    expect(kCoreRpcMethodNames.where((m) => m.startsWith('group.')).length, 13,
        reason: '群聊方法包括重试和结束暂停步骤的 group.step.retry 与 group.step.end');
    expect(missing, isEmpty,
        reason: '群聊 RPC 表必须逐行列出这些方法（第一列），文档任意处出现不算过：$missing');
    expect(firstColumn, contains('group.update'),
        reason: 'group.update 必须是表里的**独立一行**（不是正文提一句）');
    expect(firstColumn, contains('group.chain'),
        reason: 'group.chain 必须是表里的**独立一行**（异步链状态）');
    // agent.cancel 的组路由行为也要写进表里（9.4 的行为说明在 web 文档，
    // 这里要求群聊文档也提到它）。
    expect(markdown, contains('agent.cancel'));
  });

  test('⑤ 自发反应锚点齐备（哨兵与开关名取自代码常量）', () {
    final markdown = doc.readAsStringSync();
    // 哨兵名取自代码常量本身，不是文档里手抄的字符串。
    _obs('哨兵常量', kGroupPassSentinel);
    expect(markdown, contains(kGroupPassSentinel),
        reason: '文档必须写出静默哨兵 `$kGroupPassSentinel`（取自 kGroupPassSentinel）');
    // 开关名取自**序列化契约**：`session.list` / `group.list` 的 JSON 键。
    final serialized = serializeSession(Session(
      id: 'probe',
      title: 't',
      createdAt: 1,
      updatedAt: 1,
      kind: Session.kindGroup,
    ));
    final flagKey = serialized.keys.firstWhere(
      (key) => key.toLowerCase().contains('reaction'),
      orElse: () => '',
    );
    _obs('序列化契约里的开关键', flagKey);
    expect(flagKey, isNotEmpty, reason: 'serializeSession 必须带自发反应开关');
    expect(markdown, contains(flagKey),
        reason: '文档必须写出开关的 JSON 字段名 `$flagKey`（取自序列化契约）');
    // 数据库列名（文档要说清它是 sessions 列、不是 config.json 键）。
    expect(markdown, contains('reactions_enabled'));

    // 每组的反应轮数上限（change `group-reactive-mode` R.5 / D13）：字段名、列名与
    // 默认值都取自代码常量 / 序列化契约，不手抄。
    final maxRoundsKey = serialized.keys.firstWhere(
      (key) => key.toLowerCase().contains('maxround'),
      orElse: () => '',
    );
    _obs('序列化契约里的上限字段', maxRoundsKey);
    expect(maxRoundsKey, isNotEmpty, reason: 'serializeSession 必须带 maxRounds');
    expect(markdown, contains(maxRoundsKey));
    expect(markdown, contains('max_reaction_rounds'));
    _obs('上限默认值常量', '$kDefaultMaxReactionRounds..$kMaxMaxReactionRounds');
    expect(markdown, contains('默认 $kDefaultMaxReactionRounds'),
        reason: '文档必须写出产品默认上限（取自代码常量）');
    expect(markdown, contains('1..$kMaxMaxReactionRounds'),
        reason: '文档必须写出允许范围（取自代码常量）');

    for (final anchor in <String>[
      '自发反应',
      '取消',
      '每组上限',
      '异步',
      'maxRounds',
      '已达轮数上限',
      '关闭自发反应后仍只支持点名',
      '默认开',
    ]) {
      _obs('自发反应锚点', anchor);
      expect(markdown, contains(anchor), reason: '文档缺少自发反应锚点「$anchor」');
    }
    // 旧的「只支持点名」断言**改写不删除**：关闭开关后的口径仍然要可失败。
    expect(markdown, contains('关闭自发反应后仍只支持点名'));
    // 旧的「无深度上限」表述必须被每组上限替换（不许两者并存）。
    expect(markdown, isNot(contains('无深度上限')),
        reason: '文档已改为「每组上限（默认 8，范围 1..50）」；旧表述留下就是自相矛盾');
    expect(markdown, contains('不是 `config.json` 键'));
    // R.9 / R.10：结构化 PASS 与默认沉默框架必须写进用户文档（且指向真实代码名）。
    for (final anchor in <String>[
      '默认沉默',
      kGroupReactToolName,
      'pass=true',
      'pass=false',
      '群聊礼仪',
      '错误返回值',
      '自己的名字',
      '裸名点名',
      '本群成员',
      '替其它成员发言',
      '第一人称',
      '不编造',
      '请以 group_react 收尾。',
    ]) {
      _obs('结构化 PASS 锚点', anchor);
      expect(markdown, contains(anchor),
          reason: '文档缺少结构化 PASS / 默认沉默锚点「$anchor」');
    }
  });

  test('⑥ 界面文案（web）：标记的文案在 web/src/group 的组件/纯逻辑里逐字存在', () {
    final markdown = doc.readAsStringSync();
    final lines = markdown
        .split('\n')
        .where((line) => line.contains('界面文案（web）：'))
        .toList();
    expect(lines, isNotEmpty,
        reason: '群聊文档至少要标出一条 web 界面文案（新标记 `界面文案（web）：`）');
    final viewSource = File('web/src/group/GroupView.tsx');
    expect(viewSource.existsSync(), isTrue,
        reason: 'web 组视图源文件必须存在（新扫描源）');
    // 部分失败提示的文案由纯逻辑 `model.ts` 生成（可单测），因此 web 文案的扫描源
    // 是 `web/src/group/` 下的组件 + 纯逻辑两份；「并行反应（默认开）」在组件里，
    // 「链已结束，但有」在 model.ts 里（change `group-parallel-reactions` 任务 6.2）。
    final modelSource = File('web/src/group/model.ts');
    expect(modelSource.existsSync(), isTrue,
        reason: 'web 组视图纯逻辑源文件必须存在（部分失败提示的文案来源）');
    final haystack =
        '${viewSource.readAsStringSync()}\n${modelSource.readAsStringSync()}';
    for (final line in lines) {
      final match = RegExp(r'界面文案（web）：「([^」]+)」').firstMatch(line);
      expect(match, isNotNull, reason: 'web 界面文案必须写在「」里：$line');
      final text = match!.group(1)!;
      _obs('web 界面文案', text);
      expect(haystack, contains(text),
          reason: '文档里的 web 界面文案「$text」在 web/src/group 里找不到（界面改了、文档没跟上？）');
    }
  });

  test('② 覆盖层三字段名与代码常量一致', () {
    final markdown = doc.readAsStringSync();
    for (final field in [
      kOverrideToolsSubsetKey,
      kOverrideSystemPromptAppendKey,
      kOverrideThinkingEffortKey,
    ]) {
      _obs('覆盖层字段', field);
      expect(markdown, contains(field),
          reason: '文档必须写出覆盖层字段 `$field`（名字取自代码常量）');
    }
    expect(markdown, contains('空值三态'));
    expect(markdown, contains('不是 `config.json` 键'));
  });

  test('③ 界面文案句子在 lib/ 下逐字存在', () {
    final markdown = doc.readAsStringSync();
    final lines = markdown
        .split('\n')
        .where((line) => line.contains('界面文案：'))
        .toList();
    expect(lines, isNotEmpty, reason: '群聊文档至少要标出一条界面文案');
    final libSources = <String>[];
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is File && entity.path.endsWith('.dart')) {
        libSources.add(entity.readAsStringSync());
      }
    }
    final haystack = libSources.join('\n');
    for (final line in lines) {
      final match = RegExp(r'界面文案：「([^」]+)」').firstMatch(line);
      expect(match, isNotNull, reason: '界面文案必须写在「」里：$line');
      final text = match!.group(1)!;
      _obs('界面文案', text);
      expect(haystack, contains(text),
          reason: '文档里的界面文案「$text」在 lib/ 下找不到（界面改了、文档没跟着改？）');
    }
  });

  test('④ 已知限制锚点齐备', () {
    final markdown = doc.readAsStringSync();
    final anchors = <String>[
      '重启后',
      '已移除',
      '空视图',
      'prefill',
      '看不到他人私有过程',
      '关闭自发反应后仍只支持点名',
      '请在 web 组视图打开',
      // change `group-parallel-reactions`：旧断言「无并行」已不成立，替换为并行模式的
      // 三条真实限制（命令不排队 / 看不到在途回复 / 并发请求更多）。
      'run_command',
      '不做跨成员排队',
      'catch-up',
      '无 token 预算治理',
      '旧组升级后默认关闭',
    ];
    for (final anchor in anchors) {
      _obs('已知限制锚点', anchor);
      expect(markdown, contains(anchor), reason: '文档缺少已知限制锚点「$anchor」');
    }
    expect(markdown, isNot(contains('无并行')),
        reason: '旧句「无并行」必须删掉（并行模式已实现，留着就是自相矛盾）');
  });

  test('⑦ 布局重构锚点与旧句（change `group-chat-layout`）', () {
    final markdown = doc.readAsStringSync();
    // 正向锚点：常驻列表、双标签、成员右置、抽屉、成员视图四态/空态/未知作者、
    // 群行删除与模板口径都必须写进用户文档。
    for (final anchor in <String>[
      '会话列表',
      '群聊',
      '成员视图',
      '成员名单',
      '右侧',
      '抽屉',
      '底部分栏',
      '未知作者',
      '本次已加载页里没有私有行',
      '群聊模板由各成员决定',
      // change `gui-polish-batch` 4.1：群聊没有会话级模板入口（不是「禁用」）。
      '群聊没有会话级模板入口',
      'group.delete',
      '空聊天屏',
    ]) {
      _obs('布局锚点', anchor);
      expect(markdown, contains(anchor), reason: '文档缺少布局锚点「$anchor」');
    }
    // 负向：旧布局句子必须删掉（底部私有分栏不再是布局的一部分）。
    for (final old in <String>[
      '公开时间线与成员私有分栏会一起补更早的一页',
      '每个成员一栏',
      '分栏里的「真实上下文」',
      // change `gui-polish-batch` 4.1：旧口径「会话列表底部的模板下拉在群聊打开时禁用」。
      '会话列表底部的模板下拉在群聊打开时',
    ]) {
      _obs('旧句（必须不存在）', old);
      expect(
        markdown,
        isNot(contains(old)),
        reason: '旧布局句「$old」必须删掉（成员视图已取代底部分栏）',
      );
    }
    // 窄屏「成员」按钮的文本必须恰为「成员」：用 testid 邻域正则，不拿通用子串冒充。
    final viewSource = File('web/src/group/GroupView.tsx').readAsStringSync();
    final toggleText = RegExp(
      r'data-testid="group-members-toggle"[\s\S]{0,600}?>\s*成员\s*<',
    );
    expect(
      toggleText.hasMatch(viewSource),
      isTrue,
      reason: 'group-members-toggle 的按钮文本必须恰为「成员」（testid 邻域正则）',
    );
  });

  test('⑧ 返工后的行为锚点：重载失败保留内容 / 抽屉跨断点 / 成员按钮只在群聊标签 / 旧链提示不重放（change `group-chat-layout` 3.5）', () {
    final markdown = doc.readAsStringSync();
    for (final anchor in <String>[
      '重载失败保留已加载内容',
      '抽屉跨断点',
      '成员按钮只在群聊标签',
      '换群不重放旧链提示',
      '滚动位置',
    ]) {
      _obs('返工锚点', anchor);
      expect(markdown, contains(anchor), reason: '群聊文档缺少返工行为锚点「$anchor」');
    }
  });

  test('⑨ R.14/R.15 用户可见行为：group.chain 行含 error / 链失败显示真因 / 重启后工作区保留（change `group-chat-layout` R.17 / `custom-workspace`）', () {
    final markdown = doc.readAsStringSync();
    // **按表行**断言：整篇出现 `error` 早就成立（`steps` 段就写了），那种锚点修前也红不了。
    final rows = tableRows(markdown);
    final chainRows = rows
        .where((row) =>
            row.isNotEmpty && row.first.replaceAll('`', '') == 'group.chain')
        .toList();
    _obs('group.chain 表行', chainRows);
    expect(chainRows, isNotEmpty,
        reason: 'group.chain 必须是群聊 RPC 表里的独立一行（第一列）');
    final hasErrorField = chainRows.any(
      (row) => row.any((cell) => RegExp(r'\berror\b').hasMatch(cell)),
    );
    _obs('group.chain 行是否写出 error 字段', hasErrorField);
    expect(hasErrorField, isTrue,
        reason: 'group.chain 表行必须写出 error 字段（失败真因；整篇子串 `error` 不算过）');

    // change `custom-workspace`：工作路径已持久化，旧锚点「重启后工作区回落缺省」不再成立；
    // 换成文档里的新句（只换锚点，其它断言不动）。
    for (final anchor in <String>['链失败显示真因', '重启后工作区保留']) {
      _obs('R.14/R.15 文档锚点', anchor);
      expect(markdown, contains(anchor), reason: '群聊文档缺少锚点「$anchor」');
    }
  });

  test('⑩ web 气泡与成员卡片锚点（change `chat-bubbles-avatars`）', () {
    final markdown = doc.readAsStringSync();
    final viewSource = File('web/src/group/GroupView.tsx').readAsStringSync();
    // 锚点写死为"期望存在"：组件还没长出这两处文案时就先红（不是拿既有旧文案当锚点，
    // 那会恒绿）。它们分别标在齿轮面板的生效结果标题与成员卡片的 aria-label 上。
    for (final anchor in const ['生效结果', '成员卡片']) {
      _obs('组件锚点', anchor);
      expect(viewSource, contains(anchor),
          reason: 'GroupView.tsx 缺少新成员卡片/齿轮面板的锚点「$anchor」');
    }
    // 文档必须覆盖的七件事（与 7.2 写进群聊文档的文字逐字对应）。
    for (final anchor in const [
      '左右气泡',
      '状态点',
      '紧凑环',
      'tokens 详情',
      '生效结果',
      '只读',
      '靠名字',
    ]) {
      _obs('群聊文档锚点', anchor);
      expect(markdown, contains(anchor),
          reason: '群聊文档缺少气泡/成员卡片锚点「$anchor」');
    }
    // 头像来源两侧都要写清（用户 / 成员）。
    for (final anchor in const ['用户头像', '成员头像']) {
      _obs('头像来源锚点', anchor);
      expect(markdown, contains(anchor), reason: '群聊文档缺少「$anchor」的说明');
    }
  });

  test('⑪ 并行反应锚点：开关名 / JSON 字段 / 列名 / 界面与代码一致（能失败）', () {
    final markdown = doc.readAsStringSync();
    // 字段名取自序列化契约（不是文档里手抄的字符串）。
    final serialized = serializeSession(Session(
      id: 'probe-parallel',
      title: 't',
      createdAt: 1,
      updatedAt: 1,
      kind: Session.kindGroup,
    ));
    final parallelKey = serialized.keys.firstWhere(
      (key) => key.toLowerCase().contains('parallel'),
      orElse: () => '',
    );
    _obs('序列化契约里的并行字段', parallelKey);
    expect(parallelKey, isNotEmpty,
        reason: 'serializeSession 必须带并行反应开关');
    expect(serialized[parallelKey], isTrue, reason: '新建组默认开启并行（代码常量口径）');
    expect(markdown, contains(parallelKey),
        reason: '文档必须写出开关的 JSON 字段名 `$parallelKey`（取自序列化契约）');
    expect(markdown, contains('parallel_enabled'),
        reason: '文档必须写出数据库列名（组设置，不是 config.json 键）');
    expect(markdown, contains('parallel-toggle'),
        reason: '文档必须写出界面 testid，读者/守卫能对上真实控件');
    for (final anchor in <String>[
      '并行反应',
      '默认开',
      '新反应启动预算',
      '绝不打断',
      'catch-up',
      '全部在途成员',
      '不做跨成员排队',
      '部分失败可辨',
    ]) {
      _obs('并行反应锚点', anchor);
      expect(markdown, contains(anchor), reason: '文档缺少并行反应锚点「$anchor」');
    }
    // 开关真的在 web 组件里（文档写的名字与代码 grep 一致，不是自说自话）。
    final viewSource = File('web/src/group/GroupView.tsx').readAsStringSync();
    expect(viewSource, contains('data-testid="parallel-toggle"'),
        reason: 'GroupView.tsx 必须真的有「并行反应」开关（data-testid=parallel-toggle）');
    expect(viewSource, contains('并行反应（默认开）'),
        reason: '界面文案必须是「并行反应（默认开）」（与文档一致）');
  });

  test('⑫ 群主与发言路由锚点：字段名 / 列名 / testid / 文案与代码一致（能失败）', () {
    final markdown = doc.readAsStringSync();
    // 字段名取自序列化契约（不是文档里手抄的字符串）。
    final serialized = serializeSession(Session(
      id: 'probe-owner',
      title: 't',
      createdAt: 1,
      updatedAt: 1,
      kind: Session.kindGroup,
    ));
    final ownerKey = serialized.keys.firstWhere(
      (key) => key.toLowerCase().contains('owner'),
      orElse: () => '',
    );
    _obs('序列化契约里的群主字段', ownerKey);
    expect(ownerKey, isNotEmpty, reason: 'serializeSession 必须带群主字段');
    expect(serialized[ownerKey], isNull, reason: '新建组默认无群主（opt-in）');
    expect(markdown, contains(ownerKey),
        reason: '文档必须写出群主的 JSON 字段名 `$ownerKey`（取自序列化契约）');
    expect(markdown, contains('owner_member_id'),
        reason: '文档必须写出数据库列名（组设置，不是 config.json 键）');
    // 界面 testid：读者与守卫都能对上真实控件。
    for (final testId in <String>[
      'group-owner',
      'group-owner-routing',
      'member-set-owner-',
      'member-clear-owner-',
      'member-owner-badge-',
      'group-owner-removed',
    ]) {
      _obs('群主界面 testid', testId);
      expect(markdown, contains(testId), reason: '文档缺少群主界面 testid「$testId」');
    }
    for (final anchor in <String>[
      '群主',
      '设为群主',
      '取消群主',
      '指定即开启',
      '群主路由：',
      '群主已被移除，编排已关闭',
      'routingDecisions',
      'fallback',
      '首个反应轮',
      // change `persistent-group-owner` 10.16：群主是**主持人**（合并轮 + wave），
      // 旧口径「幕后调用 / 私有决策行 / 不占轮数」必须消失。
      '群主只看得到群主自己那份视图',
      '主持人循环',
    ]) {
      _obs('群主文档锚点', anchor);
      expect(markdown, contains(anchor), reason: '文档缺少群主锚点「$anchor」');
    }
    // 旧口径（v1 的「只判断不发言」与「私有决策行」）必须一处都搜不到。
    for (final forbidden in <String>[
      '群主主持',
      '群主公开发言',
      '群主会公开发言',
      '幕后调用',
      '私有决策行',
      '不占',
    ]) {
      _obs('禁止口径', forbidden);
      expect(markdown, isNot(contains(forbidden)),
          reason: '文档不得再出现旧口径「$forbidden」（合并轮里群主每轮都可发言）');
    }

    // 界面文案与代码 grep 一致（文档锚点 + 组件/纯逻辑源码双向核对，改一边就红）。
    final viewSource = File('web/src/group/GroupView.tsx').readAsStringSync();
    final modelSource = File('web/src/group/model.ts').readAsStringSync();
    final haystack = '$viewSource\n$modelSource';
    for (final text in <String>[
      '设为群主',
      '取消群主',
      '群主已被移除，编排已关闭',
      '群主路由：全员（降级）',
      '群主：未设置',
      '指定即开启发言路由：每次触发多一次群主模型调用；未设置则保持全员可反应。',
    ]) {
      _obs('群主界面文案（代码）', text);
      expect(haystack, contains(text),
          reason: '文档承诺的群主文案「$text」在 web/src/group 里找不到（界面改了、文档没跟上？）');
    }
    for (final testId in <String>[
      'data-testid="group-owner"',
      'data-testid="group-owner-routing"',
      r'data-testid={`member-set-owner-${member.id}`}',
      r'data-testid={`member-clear-owner-${member.id}`}',
      r'data-testid={`member-owner-badge-${member.id}`}',
      'data-testid="group-owner-removed"',
    ]) {
      _obs('群主控件（代码）', testId);
      expect(viewSource, contains(testId),
          reason: 'GroupView.tsx 缺少文档写明的群主控件「$testId」');
    }
  });

  test('⑬ 群主主持人循环 + 失败静默口径：新说法存在、旧口径（幕后 / 私有决策行 / 不占上限 / 降级全员）不存在（能失败）', () {
    final markdown = doc.readAsStringSync();
    // 正向锚点：主持人循环 / 每轮可发言 / 点名 / wave / 预算按成员计 / 失败静默 / 守卫改写。
    for (final anchor in <String>[
      '主持人循环',
      '群主每一轮都可以自己发言',
      '安排谁接话',
      '等这一波被点名的成员',
      '群主轮同样计 1',
      '群主轮的错误走返回值',
      '同一群主步骤最多自动纠正四次',
      '请以 group_route 收尾。',
      '静默失败',
      '零接话',
      '不产生 `routingDecisions`',
      '无人需要回应',
      '用户注记',
      '记忆就是',
      '群主可能话多',
    ]) {
      _obs('群主主持人循环锚点', anchor);
      expect(markdown, contains(anchor),
          reason: '群聊文档缺少主持人循环锚点「$anchor」（新口径）');
    }
    // 负向：v1 的旧口径与旧降级口径必须删干净（能失败：加回任意一句就红）。
    for (final old in <String>[
      '私有决策行',
      '幕后调用',
      '不占',
      '最近 5 条',
      '最近几条公开行',
      '最近若干条',
      '降级为全员可反应',
      '全员（降级）',
      '没有次数上限',
      '没有重试上限',
    ]) {
      _obs('旧口径（必须不存在）', old);
      expect(markdown, isNot(contains(old)),
          reason: '旧口径「$old」必须删掉（群主是主持人：每轮可发言、占轮数、无私有决策行；失败静默不降级）');
    }
    // `lib/` 里旧常量必须已删（grep 式文件扫描，与既有 `界面文案（web）：` 扫描同口径）。
    final libSources = <String>[];
    for (final entity in Directory('lib').listSync(recursive: true)) {
      if (entity is File && entity.path.endsWith('.dart')) {
        libSources.add(entity.readAsStringSync());
      }
    }
    final stillThere = libSources
        .any((source) => source.contains('kGroupRouterRecentPublicLines'));
    _obs('lib/ 里是否还有 kGroupRouterRecentPublicLines', stillThere);
    expect(stillThere, isFalse,
        reason: '旧常量 kGroupRouterRecentPublicLines 必须已从 lib/ 删除（这条守卫要能失败）');
  });
}
