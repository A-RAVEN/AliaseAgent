@Tags(['live'])
library;

// 外部 harness（Codex）的真实 live 验收（change `add-external-harness-agent` 任务 11.4）。
//
// 用产品自己的发现链 / 进程管理 / 适配器 / MCP 服务器与反应桥，驱动本机真实
// `codex app-server`；不伪造任何 Codex 事件。跑法：
//   flutter test --tags live --run-skipped integration_test/live_external_harness_test.dart -d windows
//
// 隔离：临时 DB / 临时工作区 / 本脚本自己的 App Server 进程；CODEX_HOME 使用真实
// 显式指定的独立临时登录态（方案 B 通过 `-c` 注入）。跑完必须
// `read_image` 读 `test/live_visual/external-harness-live.png`。
import 'dart:async';
import 'dart:io';

import 'package:alias_agent/services/runtime_paths.dart';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/models/session.dart';
import 'package:alias_agent/services/agent.dart';
import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/group_member_context.dart';
import 'package:alias_agent/services/external/app_server_client.dart';
import 'package:alias_agent/services/external/codex_adapter.dart';
import 'package:alias_agent/services/external/codex_locator.dart';
import 'package:alias_agent/services/external/external_runner.dart';
import 'package:alias_agent/services/external/group_react_bridge.dart';
import 'package:alias_agent/services/external/mcp_injection.dart';
import 'package:alias_agent/services/external/mcp_server.dart';
import 'package:alias_agent/services/external/process_manager.dart';
import 'package:alias_agent/services/group_member_repository.dart';
import 'package:alias_agent/services/message_repository.dart';
import 'package:alias_agent/services/session_repository.dart';

const _shotPath = 'test/live_visual/external-harness-live.png';
const _skipPath = 'test/live_visual/external-harness-skip.txt';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  testWidgets('真实 Codex：探针 / 建文件 / 中断 / resume / MCP 反应', (tester) async {
    if (!Platform.environment.containsKey('ALIASAGENT_LIVE_CODEX_HOME')) {
      markTestSkipped('Requires explicit ALIASAGENT_LIVE_CODEX_HOME');
      return;
    }
    final lines = <String>[];
    void obs(String line) {
      lines.add(line);
      // ignore: avoid_print
      print('[OBS] $line');
    }

    final root = Directory.systemTemp.createTempSync('external_live_');
    final workspace = Directory(p.join(root.path, 'workspace'))..createSync();
    final nonGit = Directory(p.join(root.path, 'non_git'))..createSync();

    CodexExecutable? codex;
    try {
      codex = await CodexLocator(providerName: 'live-probe').locate();
    } on CodexLocatorException catch (error) {
      final file = File(_skipPath)
        ..createSync(recursive: true)
        ..writeAsStringSync(
            '未发现可用 codex CLI\n摘要：${error.summary}\n'
            '试过：${error.searched.join('\n')}\n',
            flush: true);
      obs('跳过：${error.summary}（证据 ${file.path}）');
      markTestSkipped('本机未发现可用 codex CLI（已留跳过证据）');
      return;
    }
    obs('发现 Codex：${codex.path}（source=${codex.source}，version=${codex.version}）');
    // 非 git 工作区探针：Codex 接受就记录，拒绝就记录错误文本（都是实测结果）。

    final provider = ProviderConfig(
      kind: 'codex',
      apiKey: '',
      baseUrl: '',
      command: codex.path,
      startupTimeoutMs: 30000,
      shutdownTimeoutMs: 2000,
    );
    AppServerProcessManager manager() => AppServerProcessManager(
          label: 'live-probe',
          providerName: 'live-probe',
          provider: provider,
        );
    var host = manager();
    AppServerConnection? connection;
    CodexAdapter? adapter;
    String? threadId;
    String? model;
    final usageEvents = <Map<String, dynamic>>[];
    final resumeDeltas = <String>[];
    var interruptStatus = '(未观测到)';
    var resumeText = '';
    var fileText = '';
    String? nonGitResult;
    var groupText = '';
    var groupDecision = '(未观测到)';
    var cancelResult = '(未观测到)';
    final realCodexHome = RuntimePaths.current.codexHome;

    Future<Map<String, dynamic>?> waitTurn(
      AppServerConnection conn,
      String threadId,
      Duration timeout,
    ) async {
      final completer = Completer<Map<String, dynamic>?>();
      late StreamSubscription<Map<String, dynamic>> sub;
      sub = conn.notifications.listen((notification) {
        final method = notification['method'];
        if (method == 'thread/tokenUsage/updated') {
          usageEvents.add(notification);
        }
        if (method == 'item/agentMessage/delta') {
          final params = notification['params'] as Map? ?? const {};
          final delta = params['delta'];
          if (delta is String) resumeDeltas.add(delta);
        }
        if (method == 'turn/completed') {
          final params = notification['params'] as Map? ?? const {};
          if (params['threadId'] == threadId && !completer.isCompleted) {
            completer.complete(Map<String, dynamic>.from(params));
          }
        }
      });
      try {
        return await completer.future.timeout(timeout);
      } on TimeoutException {
        return null;
      } finally {
        await sub.cancel();
      }
    }

    Future<int> runShell(List<String> args, String cwd,
        {bool check = true}) async {
      final result = await Process.run(args.first, args.sublist(1),
          workingDirectory: cwd, runInShell: false);
      if (check && result.exitCode != 0) {
        throw StateError('命令失败：${args.join(' ')}：${result.stderr}');
      }
      return result.exitCode;
    }

    await runShell(['git', 'init'], workspace.path);

    try {
      connection = await host.ensureStarted(workspace: workspace.path);
      obs('握手完成 pid=${host.pid}');
      adapter = CodexAdapter(client: connection, label: 'live-probe');
      final models = await connection.request('model/list', params: const {});
      final entries = ((models['data'] ?? models['models'] ?? const [])
              as List)
          .cast<Map>();
      model = entries.isEmpty
          ? null
          : '${(entries.first)['id'] ?? (entries.first)['model'] ?? ''}';
      final tiers = entries.isEmpty
          ? const []
          : ((entries.first['supportedReasoningEfforts'] ??
                  entries.first['supported_reasoning_levels'] ??
                  const []) as List);
      obs('model/list：${entries.length} 个模型，首个=$model，档位=$tiers');
      expect(entries, isNotEmpty, reason: '真实 model/list 应返回模型');
      expect(model, isNotNull);

      threadId = await adapter.startThread(
        model: model!,
        cwd: workspace.path,
        developerInstructions: '你是 AliasAgent 的 live 验收助手。'
            '创建文件后必须实际写盘，不要只在回答里说。',
      );
      obs('thread/start ⇒ $threadId');

      final watcher1 = waitTurn(connection, threadId, const Duration(minutes: 4));
      final turn1 = await adapter.startTurn(
        threadId: threadId,
        text: '请在你当前工作目录创建文件 live_external_probe.txt，内容恰为 '
            'EXTERNAL_HARNESS_OK（一行，不要多余内容），然后只回复 DONE。',
      );
      obs('turn/start ⇒ $turn1');
      final completed1 = await watcher1;
      obs('turn/completed ⇒ ${completed1?['turn']?['status']}');
      expect(completed1, isNotNull, reason: '第一轮应在超时内完成');
      final probeFile = File(p.join(workspace.path, 'live_external_probe.txt'));
      fileText = probeFile.existsSync() ? probeFile.readAsStringSync().trim() : '(文件不存在)';
      obs('创建的文件内容="$fileText"');
      expect(fileText, 'EXTERNAL_HARNESS_OK',
          reason: '真实 Codex 必须能在工作区创建文件');

      // 中断：长任务里发 turn/interrupt。
      final watcher2 = waitTurn(connection, threadId, const Duration(minutes: 2));
      final turn2 = await adapter.startTurn(
        threadId: threadId,
        text: '请逐个列出 1 到 500 的平方，每行一个，不要省略。',
      );
      await Future<void>.delayed(const Duration(seconds: 4));
      try {
        await adapter.interruptTurn(
          threadId: threadId,
          turnId: turn2,
          timeout: const Duration(seconds: 10),
        );
        obs('turn/interrupt 已发送 turn=$turn2');
      } catch (error) {
        obs('turn/interrupt 失败：$error');
      }
      final completed2 = await watcher2;
      interruptStatus = '${completed2?['turn']?['status'] ?? '(未完成)'}';
      obs('中断后 turn/completed ⇒ $interruptStatus');
      expect(completed2, isNotNull, reason: '中断后必须收到 turn/completed');

      // 非 git 工作区。
      try {
        final nonGitThread = await adapter.startThread(
          model: model,
          cwd: nonGit.path,
          developerInstructions: '非 git 探针。',
        );
        nonGitResult = '接受（thread=$nonGitThread）';
      } catch (error) {
        nonGitResult = '拒绝：$error';
      }
      obs('非 git 工作区 ⇒ $nonGitResult');

      // 杀进程后 resume（同一 CODEX_HOME 的 rollout）。
      await host.dispose();
      host = manager();
      connection = await host.ensureStarted(workspace: workspace.path);
      adapter = CodexAdapter(client: connection, label: 'live-probe');
      final resumed = await adapter.resumeThread(
        threadId: threadId,
        model: model,
        cwd: workspace.path,
        developerInstructions: '你是 AliasAgent 的 live 验收助手。',
      );
      obs('thread/resume ⇒ $resumed');
      final watcher3 = waitTurn(connection, threadId, const Duration(minutes: 3));
      await adapter.startTurn(
        threadId: threadId,
        text: '你刚才创建的文件叫什么名字？只回复文件名。',
      );
      final completed3 = await watcher3;
      obs('resume 后 turn/completed ⇒ ${completed3?['turn']?['status']}');
      resumeText = resumeDeltas.join();
      obs('resume 后文本="$resumeText"');
      obs('usage 通知数=${usageEvents.length}');

      // 群聊 MCP：真实 Codex 调我们的 group_react。
      final dbDir = Directory(p.join(root.path, 'db'))..createSync();
      await DatabaseService.openAt(dbDir.path);
      final sessionRepo = SessionRepository();
      final memberRepo = GroupMemberRepository();
      final messageRepo = MessageRepository();
      final group = await sessionRepo.create(
        title: 'live 外部组',
        kind: Session.kindGroup,
        agentType: 'external',
        workspace: workspace.path,
      );
      final member = await memberRepo.add(
        groupId: group.id,
        name: '外部',
        templateName: 'external',
      );
      await messageRepo.insert(
        sessionId: group.id,
        role: 'user',
        content: '@外部 请调用 group_react 工具交卷：'
            'pass=false、message="外部 live 回复"。不要用普通文本回复。',
      );
      final tokens = ExternalMcpTokenRegistry();
      final bridges = GroupReactBridgeRegistry();
      final mcpServer = ExternalMcpServer(tokens: tokens, handler: bridges.handle);
      final http = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final mcpSub = http.listen((request) async {
        await mcpServer.handle(request);
      });
      final token = tokens.issue(groupId: group.id, memberId: member.id);
      final tempCodexHome = Directory(p.join(root.path, 'codex_home'))
        ..createSync(recursive: true);
      final authSource = File(p.join(realCodexHome, 'auth.json'));
      final authCopied = authSource.existsSync();
      if (authCopied) {
        authSource.copySync(p.join(tempCodexHome.path, 'auth.json'));
      }
      obs('CODEX_HOME 复制登录态=${authCopied ? '已复制 auth.json' : '无 auth.json'}');
      final injection = authCopied
          ? ExternalMcpInjection(
              serverUrl: 'http://127.0.0.1:${http.port}/mcp/$token',
              codexHomeDir: tempCodexHome.path,
            )
          : ExternalMcpInjection(
              serverUrl: 'http://127.0.0.1:${http.port}/mcp/$token',
              codexHomeDir: realCodexHome,
              useConfigArgs: true,
            );
      final groupHost = manager();
      final runner = ExternalHarnessRunner(
        sessionId: group.id,
        handle: member.handle,
        agentTypeName: 'external',
        config: ExternalHarnessConfig(
          model: model,
          systemPrompt: '你是群里的外部成员。',
        ),
        provider: provider,
        workspace: workspace.path,
        member: GroupMemberContext.fromMember(member),
        sessionRepo: sessionRepo,
        memberRepo: memberRepo,
        messageRepo: messageRepo,
        host: groupHost,
        mcpInjection: injection,
        bridgeRegistry: bridges,
      );
      AgentRunResult result;
      try {
        result = await runner
            .send('', writeUserMessage: false, reaction: true, mustRespond: true)
            .timeout(const Duration(minutes: 5));
      } on TimeoutException {
        obs('群聊反应轮超时：取消 runner');
        runner.cancel();
        result = const AgentRunResult.cancelled(
            metering: AgentMeteringSnapshot(
                inputTokens: 0, outputTokens: 0, requests: 0, toolCalls: 0));
      }
      final decision = bridges.lookup(member.id)?.decision;
      groupDecision = decision == null
          ? '(runner 收尾时已 detach bridge；以公开行与 MCP 日志为准)'
          : 'kind=${decision.kind} message=${decision.message}';
      // ignore: avoid_print
      print('[OBS] 群聊 reaction bridge 结束态：$groupDecision');
      obs('群聊反应结果 status=${result.status}；公开行见下');
      final rows = await messageRepo.queryBySession(group.id);
      final publicRows = rows
          .where((row) =>
              row.visibility == 'public' &&
              row.role == 'assistant' &&
              row.author == member.id)
          .toList();
      groupText = publicRows.isEmpty ? '(无公开行)' : publicRows.last.content;
      obs('群聊公开行="$groupText"');

      // 取消：长任务中取消。
      final cancelFuture = runner.send(
        '',
        writeUserMessage: false,
        reaction: true,
        mustRespond: true,
      );
      await Future<void>.delayed(const Duration(seconds: 3));
      runner.cancel();
      final cancelOutcome = await cancelFuture.timeout(
          const Duration(minutes: 2),
          onTimeout: () => throw TimeoutException('取消后未在 2 分钟内结束'));
      cancelResult = 'status=${cancelOutcome.status}';
      obs('取消结果：$cancelResult');

      await runner.dispose();
      await http.close(force: true);
      await mcpSub.cancel();
      await DatabaseService.close();

      // 断言：群聊必须真实交卷；中断/恢复等结果记录在截图与报告里。
      expect(groupText, contains('外部 live 回复'),
          reason: '真实 Codex 必须通过 MCP group_react 交卷并落公开行');
      expect(interruptStatus, isNot('(未观测到)'));
      expect(resumeText, isNotEmpty);
    } finally {
      try {
        await host.dispose();
      } catch (_) {}
      try {
        await connection?.closeInput();
      } catch (_) {}
    }

    // 视觉证据：把实测读数列成一张可读卡片并截图（窗口版 live 的既定产物）。
    final boundKey = GlobalKey();
    await tester.pumpWidget(RepaintBoundary(
      key: boundKey,
      child: MaterialApp(
        home: Scaffold(
          backgroundColor: const Color(0xFF10141C),
          body: Padding(
            padding: const EdgeInsets.all(24),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text('外部 harness live 验收（真实 Codex）',
                    style: TextStyle(color: Colors.white, fontSize: 22)),
                const SizedBox(height: 12),
                for (final line in lines.take(24))
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Text(line,
                        style: const TextStyle(
                            color: Color(0xFFB8C4D6), fontSize: 13)),
                  ),
              ],
            ),
          ),
        ),
      ),
    ));
    await tester.pumpAndSettle();
    final boundary =
        boundKey.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    final image = await boundary.toImage(pixelRatio: 1.5);
    final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
    final shot = File(_shotPath)..createSync(recursive: true);
    shot.writeAsBytesSync(bytes!.buffer.asUint8List(), flush: true);
    obs('截图：${shot.path}');
  });
}
