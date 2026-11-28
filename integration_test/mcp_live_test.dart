@Tags(['live'])
library;

// 真模型 + 真 MCP 服务端的窗口用例（change `add-mcp-client` 任务 14.1）。
//
// 跑法（唯一允许的 live 形态）：
//   flutter test --tags live --run-skipped integration_test/mcp_live_test.dart -d windows
//
// 关键设计（与假服务端用例的区别）：
//   - MCP 服务端是**真的**：`npx -y @modelcontextprotocol/server-filesystem <临时目录>`
//     （首次运行需要联网拉包）。绝不用假服务端冒充 live。
//   - 模型是**真的**（`ConfigService.load()` 里的 provider / model），窗口是**真的**
//     （`-d windows`），所以工具卡片与截图都是产品真实渲染。
//   - **不写用户真实 `~/.aliasagent` 的 config / db / lock / logs**：配置用
//     `AppShell(configLoader: ...)` 注入内存里的副本（只在副本上增加 `mcp` 块），
//     数据库用临时目录 `DatabaseService.openAt`。
//   - 前置缺失（无 npx / 包拉不下来 / 模型配置不全）⇒ `markTestSkipped` 并打印现场，
//     不是 fail（TESTING.md §3.2）。
//   - 断言前 `dumpToolCards` 打印每个工具卡的名字 / 入参 / 结果；`try/finally` 里
//     `captureLiveShot` 留 `test/live_visual/mcp_live_*.png`。
import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/main.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/mcp_config.dart';
import 'package:alias_agent/models/tool_call_activity.dart';
import 'package:alias_agent/services/config_service.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/mcp/mcp_manager.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:alias_agent/services/tool_catalog.dart';
import 'package:alias_agent/ui/chat_area.dart';
import 'package:alias_agent/ui/tool_call_card.dart';

import 'live_observability.dart';

Future<void> _pumpUntil(
  WidgetTester tester,
  bool Function() predicate, {
  int timeoutSec = 240,
  String what = '条件',
}) async {
  final end = DateTime.now().add(Duration(seconds: timeoutSec));
  while (DateTime.now().isBefore(end)) {
    await tester.pump(const Duration(seconds: 1));
    if (predicate()) return;
  }
  throw TimeoutException('等待「$what」超时（${timeoutSec}s）');
}

Future<void> _waitTurnComplete(WidgetTester tester, {int timeoutSec = 240}) async {
  final end = DateTime.now().add(Duration(seconds: timeoutSec));
  while (DateTime.now().isBefore(end)) {
    await tester.pump(const Duration(seconds: 1));
    final areas = tester.widgetList<ChatArea>(find.byType(ChatArea));
    if (areas.isNotEmpty && !areas.last.isStreaming) return;
  }
  throw TimeoutException('整轮没有在 ${timeoutSec}s 内完成');
}

List<ToolCallActivity> _mcpCards(WidgetTester tester) => tester
    .widgetList<ToolCallCard>(find.byWidgetPredicate(
        (w) => w is ToolCallCard && w.activity.toolName.startsWith('mcp__')))
    .map((w) => w.activity)
    .toList();

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  late Directory tempDir;
  late Directory mcpRoot;

  setUpAll(clearLiveVisualDir);

  // 严格配置门：api_key + base_url + model 全非空（与 live_file_tools 同一口径）。
  final configResult = ConfigService.load();
  bool hasCompleteConfig = false;
  AppConfig? userConfig;
  if (configResult.status == ConfigStatus.ok) {
    final config = configResult.config!;
    final general = config.agentTypes['general'];
    final provider = general != null ? config.providers[general.provider] : null;
    hasCompleteConfig = general != null &&
        provider != null &&
        provider.apiKey.isNotEmpty &&
        provider.baseUrl.isNotEmpty &&
        general.model.isNotEmpty;
    if (hasCompleteConfig) userConfig = config;
  }

  setUp(() async {
    tempDir = Directory.systemTemp.createTempSync('aliasagent_mcp_live_');
    mcpRoot = Directory('${tempDir.path}/mcp_root')..createSync();
    File('${mcpRoot.path}/pre-set.txt')
        .writeAsStringSync('MCP-LIVE-MARKER\n');
    await DatabaseService.openAt(tempDir.path);
  });

  tearDown(() async {
    await DatabaseService.close();
    if (tempDir.existsSync()) {
      try {
        tempDir.deleteSync(recursive: true);
      } catch (_) {
        // Windows 文件锁：交给 OS 清理。
      }
    }
  });

  testWidgets(
    'MCP live: 真模型用真 MCP 工具列出预置文件',
    (tester) async {
      if (!hasCompleteConfig || userConfig == null) {
        markTestSkipped('模型配置不完整（${ConfigService.configPath}）：'
            '需要 general 模板的 api_key + base_url + model 全非空；'
            '本次不跑（不是失败）');
        return;
      }

      // npx 可用性（拉包需要网络；不可用 ⇒ skip 而不是 fail）。
      ProcessResult npxProbe;
      try {
        npxProbe = await Process.run('npx', <String>['--version'],
            runInShell: Platform.isWindows);
      } catch (e) {
        markTestSkipped('无法执行 npx：$e');
        return;
      }
      debugPrint('[OBS] npx --version exit=${npxProbe.exitCode} '
          'stdout=${npxProbe.stdout}');
      if (npxProbe.exitCode != 0) {
        markTestSkipped('本机没有可用的 npx（exitCode=${npxProbe.exitCode}）：'
            'live 需要 npx 拉取 @modelcontextprotocol/server-filesystem');
        return;
      }

      // 注入配置：用户配置的副本 + 一个真实的 stdio MCP 服务器。**不写用户文件**。
      final base = userConfig;
      final general = base.agentTypes['general']!;
      if (ToolCatalog.isLegacyDefaultTools(general.tools)) {
        // 这个形状会让 AppShell 触发"旧工具清单迁移"并**写回真实配置**（产品行为）。
        // 为了不碰用户文件，这种环境下直接跳过而不是改配置。
        markTestSkipped('配置里的 general 模板是旧版两项默认清单（read_file + list_dir）：'
            'AppShell 会触发迁移写回，live 用例为避免写用户真实配置而跳过');
        return;
      }
      final configWithMcp = base.copyWith(
        mcp: McpConfig(
          servers: <String, McpServerConfig>{
            'filesystem': McpServerConfig(
              name: 'filesystem',
              transport: McpTransportKind.stdio,
              command: 'npx',
              args: <String>[
                '-y',
                '@modelcontextprotocol/server-filesystem',
                mcpRoot.path,
              ],
              enabled: true,
            ),
          },
          // 首次 npx 拉包可能很慢：连接超时放宽到 180s（配置项，不是写死的魔数）。
          connectTimeoutMs: 180000,
          toolCallTimeoutMs: 120000,
          shutdownTimeoutMs: 5000,
        ),
      );

      // 预建一个会话（临时库），让 AppShell 打开就有东西可发。
      final sessionRepo = SessionRepository();
      await sessionRepo.create(title: 'MCP live', agentType: general.name);
      debugPrint('[OBS] 已建会话；MCP 服务器命令=npx -y '
          '@modelcontextprotocol/server-filesystem ${mcpRoot.path}');

      final captureKey = GlobalKey();
      try {
        await tester.pumpWidget(RepaintBoundary(
          key: captureKey,
          child: MaterialApp(
            home: AppShell(configLoader: () => ConfigResult.ok(configWithMcp)),
          ),
        ));
        await tester.pump(const Duration(seconds: 2));

        // 等发送入口就绪（MCP 连接在后台并发进行，不挡门禁）。
        await _pumpUntil(
          tester,
          () => find.byTooltip('Send').evaluate().isNotEmpty,
          what: '发送按钮就绪',
        );
        debugPrint('[OBS] MCP 状态（发送前）='
            '${McpManager.instance.statuses.map((s) => s.toJson()).toList()}');

        // 工作区指到 MCP 根目录（不给模型碰用户主目录的机会）。
        final chatState = tester.state<ChatScreenState>(find.byType(ChatScreen));
        final wsError = await chatState.setCurrentWorkspace(mcpRoot.path);
        debugPrint('[OBS] setCurrentWorkspace=${wsError ?? "ok"}');
        expect(wsError, isNull, reason: '工作区必须切到临时目录');

        // 等 MCP 发现完成（若 npx 拉包失败，这里会以 failed 结束并 skip）。
        final deadline = DateTime.now().add(const Duration(seconds: 200));
        while (DateTime.now().isBefore(deadline)) {
          await tester.pump(const Duration(seconds: 1));
          final statuses = McpManager.instance.statuses;
          if (statuses.isNotEmpty &&
              statuses.every((s) => s.state != McpServerState.connecting)) {
            break;
          }
        }
        final statuses = McpManager.instance.statuses;
        debugPrint('[OBS] MCP 状态（发现后）='
            '${statuses.map((s) => s.toJson()).toList()}');
        if (statuses.isEmpty || statuses.every((s) => s.state != McpServerState.connected)) {
          await dumpToolCards(tester, phase: 'MCP 未连上时的工具卡');
          markTestSkipped('真 MCP 服务端没连上（多半是 npx 拉包失败/无网络）：'
              '${statuses.map((s) => s.toJson()).toList()}');
          return;
        }

        await tester.enterText(
          find.byType(TextField),
          'Use the MCP filesystem tool to list the files in "${mcpRoot.path}". '
          'Then tell me the file names you saw.',
        );
        await tester.tap(find.byTooltip('Send'));
        await tester.pump();

        // 等出现至少一个 mcp__ 工具卡（成或败都要看现场）。
        try {
          await _pumpUntil(
            tester,
            () => _mcpCards(tester).isNotEmpty,
            timeoutSec: 240,
            what: '出现 mcp__ 工具卡',
          );
        } on TimeoutException {
          await dumpToolCards(tester, phase: 'MCP live 等待工具卡超时');
          final reply = readFinalAssistantReply(tester);
          if (reply != null && reply.startsWith('Error:')) {
            markTestSkipped('模型 API 不可用：$reply');
            return;
          }
          fail('模型没有调用任何 mcp__ 工具（240s）');
        }

        // 整轮完成（工具结果回喂后的最终回复）。
        try {
          await _waitTurnComplete(tester);
        } on TimeoutException {
          await dumpToolCards(tester, phase: 'MCP live 整轮未完成');
          rethrow;
        }

        // 断言前：打印实际工具卡（名字 / 入参 / 结果）——可观察性硬要求。
        await dumpToolCards(tester, phase: 'MCP live 断言前');
        final cards = _mcpCards(tester);
        debugPrint('[TEST] mcp__ 工具卡 ${cards.length} 张：'
            '${cards.map((a) => '${a.toolName}:${a.status.name}').toList()}');
        final done = cards
            .where((a) => a.status == ToolCallStatus.done)
            .toList();
        expect(done, isNotEmpty,
            reason: '至少一张 mcp__ 工具卡必须状态 done（实际：'
                '${cards.map((a) => '${a.toolName}:${a.status.name}')}）');
        final results = done
            .map((a) => a.result ?? '')
            .join('\n');
        debugPrint('[TEST] mcp__ done 结果预览：'
            '${results.length > 800 ? results.substring(0, 800) : results}');
        expect(results, contains('pre-set.txt'),
            reason: 'MCP 工具结果里必须出现预置文件名（证明真的读到了那个目录）');
        final reply = readFinalAssistantReply(tester);
        debugPrint('[TEST] 最终回复：${reply ?? "(空)"}');
        expect(reply, isNotNull);
        debugPrint('[TEST] OK — 真模型 + 真 MCP 服务端：'
            '${done.map((a) => a.toolName).toList()}');
      } finally {
        await captureLiveShot(tester, captureKey, 'mcp_live_filesystem');
      }
    },
    timeout: const Timeout(Duration(seconds: 600)),
  );
}
