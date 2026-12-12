// 无头 Dart 核心：组合根 + WebSocket/JSON-RPC 通道 + 本机静态服务。
//
// change `web-ui-core-shim` 任务 2.1 / 2.2 / 2.3 / 2.4：
//   - 组合根复刻 Flutter 入口的三段启动逻辑：sqflite ffi 工厂、工具目录播种与
//     条件注册（共享 `tool_bootstrap.dart`）、发送门禁与 summaryStoreOpen 真实谓词；
//   - `HttpServer.bind(loopbackIPv4, 0)` 由 OS 分配端口并回显 URL（D7）；
//   - 同一端口上提供 WebSocket 升级（`/ws`），走 JSON-RPC 2.0（D3）；
//   - `AgentCallbacks` → `agent.event` notification，序列化适配见
//     `event_serialization.dart`（D9）；
//   - serve `web/` 构建产物（默认 `<cwd>/web/dist`），缺产物时显式 503，不假装就绪；
//   - 单实例锁文件（D11）：在任何 DB / spill 操作之前取得。
import '../models/image_generation_target.dart';
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'desktop_attachment.dart';

import 'package:path/path.dart' as p;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

import '../models/agent_type_config.dart';
import '../models/app_config.dart';
import '../models/compaction_status.dart';
import '../models/model_catalog_entry.dart';
import '../models/provider_config.dart';
import '../models/group_member.dart';
import '../models/instance_overrides.dart';
import '../models/session.dart';
import '../models/tool_call_activity.dart';
import '../models/user_profile.dart';
import '../services/agent.dart';
import '../services/agent_runner.dart';
import '../services/agent_config_resolver.dart';
import '../services/agent_factory.dart';
import '../services/agent_registry.dart';
import '../services/agent_session_controller.dart';
import '../services/agent_template_controller.dart';
import '../services/scenario_prompt_service.dart';
import '../services/agent_type_registry.dart';
import '../services/config_service.dart';
import '../services/runtime_paths.dart';
import '../services/external/codex_model_discovery.dart';
import '../services/external/group_react_bridge.dart';
import '../services/external/group_route_bridge.dart';
import '../services/external/mcp_server.dart';
import '../services/group_activity_repository.dart';
import '../services/group_task_store.dart';
import '../services/group_member_repository.dart';
import '../services/group_service.dart';
import '../services/database_service.dart';
import '../services/image_budget.dart';
import '../services/generated_image_store.dart';
import '../services/legacy_codex_images.dart';
import '../models/message.dart' show Message;
import '../services/image_probe.dart';
import '../services/logging.dart';
import '../services/local_resource_response.dart';
import '../services/mcp/mcp_manager.dart';
import '../services/message_page.dart';
import '../services/message_repository.dart';
import '../services/send_receipt.dart';
import '../services/model_discovery_service.dart';
import '../services/provider_resolver.dart';
import '../services/external/codex_locator.dart';
import '../services/session_repository.dart';
import '../services/sidecar_bridge.dart';
import '../services/skills/skill_catalog_service.dart';
import '../services/subagent_runner.dart';
import '../services/summary_node_repository.dart';
import '../services/tool_bootstrap.dart';
import '../services/tool_catalog.dart';
import '../services/workspace.dart';
import 'core_lock.dart';
import 'compact_chat.dart';
import 'core_health.dart';
import 'event_serialization.dart';
import 'json_rpc.dart';
import 'mobile_gateway.dart';
import 'mobile_tunnel.dart';
import 'prompt_library_rpc.dart';
import 'reference_preview.dart';
import 'model_stall_watch.dart';

import 'core_protocol.dart';

export 'core_protocol.dart';

part 'mobile_chat_rpc.dart';

/// 停机期间出现告警时的进程退出码（change `windows-desktop-shell` 2.1 / design D3）。
///
/// 取「与既有 1（启动失败）、2（参数错误）不冲突的最小未用码」；有告警时**不许**
/// 以 0 退出假装成功。
const int kExitCodeShutdownWithWarnings = 3;

/// 停机报告：停机期间发生的异常逐条收在这里（不再被吞成一句 debugPrint）。
///
/// 每条 warning 由 [HeadlessCore.stop] 写进核心日志；[exitCode] 是进程该用的退出码。
class ShutdownReport {
  const ShutdownReport({this.warnings = const <String>[]});

  final List<String> warnings;

  bool get hasWarnings => warnings.isNotEmpty;

  /// 0 = 正常停机；[kExitCodeShutdownWithWarnings] = 停机有告警。
  int get exitCode => hasWarnings ? kExitCodeShutdownWithWarnings : 0;

  @override
  String toString() => 'ShutdownReport(warnings=$warnings, exitCode=$exitCode)';
}

/// 启动失败：带可归因信息，入口直接打印并退出（不假装就绪）。
class HeadlessCoreStartupException implements Exception {
  final String message;

  const HeadlessCoreStartupException(this.message);

  @override
  String toString() => message;
}

/// 运行中核心的 `ProviderResolver` 引用（change `web-management-ui` D1）。
///
/// `AgentFactory` / `initSearchAndTools` 拿到的是**读这个盒子**的闭包，而不是某个
/// 解析器实例：配置写盘后换掉盒子里的值，运行中的核心此后创建的实例就读到新
/// provider 表 —— Flutter 侧对应的动作是 `main.dart._applyProviderConfig` 里那句
/// `resolver = ProviderResolver(next)`。
class ProviderResolverRef {
  ProviderResolverRef(this.current);

  ProviderResolver current;
}

/// 一个已装配好的无头核心。
///
/// 依赖都从构造函数进：生产组合根用 [HeadlessCoreRunner.start]，测试用
/// [buildHeadlessCore] 注入假 sidecar 与临时数据库。
class HeadlessCore {
  HeadlessCore({
    required this.config,
    required this.sidecar,
    required this.sessionRepo,
    required this.messageRepo,
    required this.summaryNodeRepo,
    required this.templates,
    required this.agents,
    required this.factory,
    required this.subagentRunner,
    required this.providerResolverRef,
    required this.sessionController,
    required this.templateController,
    required this.groups,
    required this.configPath,
    required this.attachmentsDir,
    // 文件夹选择对话框省略 `path` 时的起点（返工任务 12.2）。缺省 = 产品主目录；
    // 测试注入临时目录，避免列举用户真实主目录。
    String? homeDir,
    required this.probe,
    required Future<void> ready,
    this.externalMcpServer,
    this.codexDiscoveryEnvironment,
  })  : _ready = ready,
        homeDir = homeDir ?? ConfigService.workspaceDir;

  /// 当前配置（可变：配置写盘后由 [applyConfig] 进程内同步）。
  AppConfig config;

  /// 外部 harness 的 MCP server（`/mcp/<token>`；change `add-external-harness-agent`
  /// 任务 6.1）。null = 不挂这条路由（测试最小核心 / 旧调用方）。
  final ExternalMcpServer? externalMcpServer;
  final CodexDiscoveryEnvironment? codexDiscoveryEnvironment;

  /// 外部成员进程要注入的 MCP 端点根（`http://127.0.0.1:<实际端口>`）。
  ///
  /// 在核心 `start()` 之后才有意义；group 轮只会在那之后发生。
  String get externalMcpUrl => 'http://$kCoreBindHost:$port';
  final ISidecar sidecar;

  /// provider 表的可替换引用（见 [ProviderResolverRef]）。
  final ProviderResolverRef providerResolverRef;

  /// 会话模板切换 / 删除互斥的协调者（design D3）。
  ///
  /// 组合根构造它并在 RPC 层复用（`session.switchTemplate` / `session.delete`）：
  /// 没有它就没有 beginDelete/endDelete 守卫，删除进行中的切换会静默穿过。
  final AgentSessionController sessionController;

  /// 模板编辑 / 删除的协调者（design D9 / D10）。组合根构造，RPC 层复用同一份规则
  /// （`validate` / `save` / 校验错误字段），不另写一套。
  final AgentTemplateController templateController;

  /// 组服务（change `agent-group-chat` §5）：组/成员生命周期、调度、共享工作区。
  final GroupService groups;

  /// 核心读写的配置文件路径（design D14 注入点）。
  ///
  /// 生产 = `--config` 或产品默认 `~/.aliasagent/config.json`；测试 = `$env:TEMP`
  /// 下临时目录里的一份 —— **绝不允许**在测试里落到用户真实配置上。
  final String configPath;

  /// 附件落盘目录（design D12 / D14 注入点）。生产 = `ConfigService.attachmentsDir`。
  final String attachmentsDir;

  /// 文件夹选择对话框的缺省起点（返工任务 12.2）。
  ///
  /// 生产 = `ConfigService.workspaceDir`（与缺省工作区同一口径，不发明第二个「主目录」）；
  /// 测试注入临时目录 —— 用例**不得**去列举用户真实主目录。
  final String homeDir;

  /// 模型目录探测入口（design D7 / D14 注入点）。生产 = 真 HTTP 探测；
  /// 测试注入假 probe（**绝不联网**）。
  final ModelCatalogProbe probe;

  /// 启动期给用户看的提示（design D2：配置文件不存在时以空配置启动，这里说明原因）。
  /// `null` = 正常配置启动，无需提示。
  String? startupNotice;
  final SessionRepository sessionRepo;
  final MessageRepository messageRepo;
  final _groupActivities = GroupActivityRepository();
  final _groupActivityWrites = <Future<void>>{};

  void _trackGroupActivityWrite(Future<void> write) {
    _groupActivityWrites.add(write);
    unawaited(write.whenComplete(() => _groupActivityWrites.remove(write)));
  }
  final SummaryNodeRepository summaryNodeRepo;
  final AgentTypeRegistry templates;
  final AgentRegistry agents;
  final AgentFactory factory;
  final SubagentRunner subagentRunner;

  /// 发送门禁：工具目录播种（含条件注册）完成前不放行 `agent.send`。
  final Future<void> _ready;

  final JsonRpcDispatcher _rpc = JsonRpcDispatcher();
  final Set<WebSocket> _clients = <WebSocket>{};
  final _remoteRpc = JsonRpcDispatcher();
  final _remoteSessions = <WebSocket,String>{};
  final _mobileUploads = <String,({String device, DateTime until})>{};
  static final _mobileDevice = Object();
  MobileGateway? _ownedMobile;
  MobileGateway get _mobile => _ownedMobile!;
  MobileGateway _createMobile(String root, MobileTunnel Function()? tunnel, Future<bool> Function(Uri,String)? verify, DateTime Function()? clock) => MobileGateway(
    Directory(p.join(root, 'mobile-access')),
    allowCpolar: tunnel != null || RuntimePaths.current.profile != RuntimeProfile.test,
    tunnelFactory:tunnel, verify:verify, clock:clock,
    serveAsset: (r) => r.uri.path == '/generated-image'
      ? _serveGeneratedImage(r, remote:true) : _serveStatic(r, remote:true),
    serveSocket: (r,id,key) => _handleWebSocket(r, device:id, session:key),
  );
  final _compactClients = <WebSocket>{};
  static final _setCompactDelivery = Object();

  HttpServer? _server;
  int? _listenPort;
  String? _webRoot;
  DesktopAttachment? _desktopAttachment;
  CoreInstanceLock? _lock;
  bool _stopped = false;
  ShutdownReport? _lastShutdownReport;

  /// 健康输出（心跳 + VM service URI 落盘）。只有**生产入口**会注入根目录；
  /// 测试不传 ⇒ null ⇒ 一个文件都不写（不会碰用户真实 `~/.aliasagent`）。
  CoreHealthServices? _healthServices;

  /// 模型流停滞的周期扫描（D6；周期复用心跳周期）。
  ModelStallScanner? _stallScanner;

  /// 停机信号：`core.shutdown` 的**响应已刷出**、或收到 SIGINT 时完成。
  ///
  /// 「先回包、再停机」的时序落点在这里（design D3）：WS 侧先把响应写出并
  /// `await socket.close()` 排空队列，然后才 complete 它；等待方
  /// [serveUntilShutdown] 收到信号后才执行 [stop]。
  final Completer<void> _shutdownSignal = Completer<void>();

  /// Marks the dispatch that accepted a shutdown request, including a batch.
  static final _requestShutdown = Object();
  final _pipeClients = <CorePipeConnection>{};
  bool _pipeWorker = false;

  /// 实际监听端口（未启动时抛 StateError）。
  int get port {
    final bound = _listenPort;
    if (bound == null) throw StateError('无头核心尚未启动');
    return bound;
  }

  /// 回显给用户的回环 URL（OS 实际分配的端口）。
  Uri get url => Uri(scheme: 'http', host: kCoreBindHost, port: port);

  /// WebSocket 入口（客户端连接用）。
  Uri get websocketUrl =>
      url.replace(scheme: 'ws', path: kCoreWebSocketPath);

  /// 已注册的 RPC 方法（诊断 / 测试用）。
  List<String> get rpcMethods => _rpc.methodNames;

  /// 当前 WS 订阅者数量（测试可观察重连前后的订阅者）。
  int get clientCount => _clients.length;

  /// 组合根配置进程内同步（design D1）。
  ///
  /// 等价物是 Flutter `main.dart._applyProviderConfig`：`config.save` /
  /// `provider.probe` / `template.save` / `template.delete` 成功写盘后调它。
  ///
  /// 同步范围与 Flutter 一致：重建 ProviderResolver + 重注册模板表 + 换掉配置快照。
  /// **已创建**的 Agent 实例不变（实例持有自己冻结的 `ResolvedAgentConfig`，只有
  /// thinkingEffort 走每轮重解析）；此后创建或恢复的实例读新配置。
  void applyConfig(AppConfig next) {
    config = next;
    providerResolverRef.current = ProviderResolver(next);
    templates.clear();
    for (final template in next.agentTypes.values) {
      templates.register(template);
    }
    factory.config = next;
    templateController.replaceConfig(next);
    // MCP 服务器同步（change `add-mcp-client` D8）：按 server diff 原地重连，
    // 不阻塞调用方（`config.save` 的响应不被一个慢服务器拖住）。
    unawaited(McpManager.instance.applyConfig(next.mcp));
    _sendEvent('', 'config.changed', const {});
  }

  /// 绑定回环地址并开始服务。[port] 默认 0 = 由 OS 分配（测试形态）。
  ///
  /// [healthRoot] 非空时起健康输出（心跳 `core.heartbeat` + VM service URI
  /// `core.vmuri`，都在该根目录下）：生产入口传 `ConfigService.configDir`；测试传
  /// 临时目录，或干脆不传（不写任何健康文件）。
  ///
  /// 显式给定的端口绑不上（被占用 / 权限 / 地址不可用）时必须抛**可归因**的
  /// [HeadlessCoreStartupException]（change `windows-desktop-shell` 任务 1.3）：
  /// 消息点名端口号并给出改法（改 `core.port` 或用 `--port`），**不静默换端口** ——
  /// 固定端口的全部价值就是地址稳定。裸 `SocketException` 会让壳只能显示一句
  /// 「启动失败」，用户无从下手。
  Future<void> start({int port = 0, String? webRoot, String? healthRoot,
      bool allowDesktopAttachment = false, bool pipeWorker = false,
      bool manageVmService = false,
      MobileTunnel Function()? mobileTunnel, Future<bool> Function(Uri,String)? verifyMobileEndpoint,
      DateTime Function()? mobileClock}) async {
    if (_listenPort != null) throw StateError('无头核心已经启动');
    _pipeWorker = pipeWorker;
    _ownedMobile=_createMobile(healthRoot ?? File(configPath).parent.path,mobileTunnel,verifyMobileEndpoint,mobileClock);
    _webRoot = webRoot;
    _registerMethods();

    // 模型流停滞扫描（D6）：事件循环活着时它先说话；事件循环死了由壳的双信号接管。
    // 周期复用心跳周期（不另造第二个周期数）。
    _stallScanner = ModelStallScanner(settings: config.coreHealth)..start();

    // 健康输出（心跳 / VM service URI）：只有给了根目录才写。
    if (healthRoot != null) {
      _healthServices = await CoreHealthServices.start(
        rootDir: healthRoot,
        settings: config.coreHealth,
        manageVmService: manageVmService,
        log: (line) => debugPrint(line),
      );
    }

    if (pipeWorker) {
      // Rust owns this address. Do not bind or restore the mobile gateway.
      _listenPort = port;
      return;
    }

    final HttpServer server;
    try {
      server = await HttpServer.bind(InternetAddress.loopbackIPv4, port);
    } on SocketException catch (e) {
      throw HeadlessCoreStartupException(
        '无头核心无法绑定端口 $port：${e.message}\n'
        '端口被占用或不可用。改 core.port（配置文件里的固定端口）或用 --port '
        '指定另一个端口后重新启动；核心不会静默改用其它端口。',
      );
    }
    _listenPort = server.port;
    _listen(server);
    if (allowDesktopAttachment) {
      _desktopAttachment = DesktopAttachment.publish(
          RuntimePaths.current, server.port, configPath, webRoot!);
    }
    await _mobile.restore();
  }

  void _listen(HttpServer server) {
    _server = server;
    server.listen((request) {
      unawaited(_handleHttpRequest(request));
    }, onError: (Object error, StackTrace st) {
      debugPrint('[AliasAgent] 无头核心 HTTP 监听错误：$error\n$st');
    }, onDone: () {
      if (!_stopped && identical(_server, server)) {
        unawaited(_restoreListener(server, port));
      }
    });
  }

  // Closing a listening socket leaves upgraded WebSockets alive. Restore only
  // the listener on its original port, keeping the core and its members intact.
  Future<void> _restoreListener(HttpServer previous, int boundPort) async {
    debugPrint('[AliasAgent] 核心本地监听已结束，尝试恢复端口 $boundPort');
    try {
      await previous.close();
      if (_stopped) return;
      final next = await HttpServer.bind(InternetAddress.loopbackIPv4, boundPort);
      if (_stopped) {
        await next.close(force: true);
        return;
      }
      _listen(next);
      debugPrint('[AliasAgent] 核心本地监听已恢复，端口 $boundPort');
    } on SocketException catch (error) {
      debugPrint('[AliasAgent] 核心本地端口 $boundPort 恢复失败：${error.message}。'
          '请从托盘退出后重新打开应用。');
    }
  }

  /// 停机（可重入）。顺序是**产品语义**，不许调换（design D3 / spec `core.shutdown`）：
  ///
  /// ① 对所有运行中的 Agent 调 `cancel()`（同步：只置取消标志、不等待整轮结束）；
  /// ② **`await` 每个实例的 `waitForRounds()`** —— 在途整轮收尾、事件仍可经 WS 发出，
  ///    这是「收尾事件在通道关闭前到达」的实现前提（少了它只剩「置标志就关通道」）；
  /// ③ 关 WS 客户端 → ④ 关服务器 → ⑤ `disposeAll()`（幂等）→ ⑥ 关数据库 →
  /// ⑦ 释放单实例锁。
  ///
  /// ⑤ / ⑥ 的异常收进 [ShutdownReport.warnings] 并写日志，有告警时调用方用
  /// [kExitCodeShutdownWithWarnings] 退出（不许静默当成功）。
  Future<ShutdownReport> stop() async {
    final previous = _lastShutdownReport;
    if (_stopped) return previous ?? const ShutdownReport();
    _stopped = true;
    final warnings = <String>[];
    try { await _ownedMobile?.shutdown(); } catch (_) {warnings.add('移动访问关闭失败');}

    // ⓪ 先停健康输出：心跳与事件循环的存活是同一件事，停机一开始就让它停更/删文件，
    //    免得壳在「正在停机」的窗口里把它读成假死（壳侧也在发起停机后停止探测）。
    _stallScanner?.stop();
    _stallScanner = null;
    final health = _healthServices;
    _healthServices = null;
    if (health != null) {
      try {
        await health.stop();
      } catch (e) {
        warnings.add('停止健康输出（心跳/VM service URI）失败：$e');
      }
    }

    // ① 取消所有运行中的实例（快照：等待期间注册表可能还有动作）。
    final running = List<AgentRunner>.from(agents.instances);
    for (final agent in running) {
      try {
        agent.cancel();
      } catch (e) {
        warnings.add('取消 Agent ${agent.handle} 失败：$e');
      }
    }
    // ② 等在途整轮收尾（收尾事件还能经 WS 发出去）。
    for (final agent in running) {
      try {
        await agent.waitForRounds();
      } catch (e) {
        warnings.add('等待 Agent ${agent.handle} 收尾失败：$e');
      }
    }

    await Future.wait(_groupActivityWrites.toList());

    // ③ 断开 WS 客户端。
    for (final client in List<WebSocket>.from(_clients)) {
      try {
        await client.close(WebSocketStatus.goingAway, 'core stopping');
      } catch (_) {
        // 已经断开：忽略。
      }
    }
    _clients.clear();
    for (final peer in _pipeClients.toList()) {
      peer.close(WebSocketStatus.goingAway, 'core stopping');
    }
    _pipeClients.clear();
    // ④ 关服务器。
    externalMcpServer?.closeEventStreams();
    final server = _server;
    _server = null;
    _listenPort = null;
    try {
      await server?.close(force: true);
    } catch (e) {
      warnings.add('关闭 HTTP 服务器失败：$e');
    }
    // ⑤ 销毁 Agent（disposeAll 幂等：先 dispose 再清表）。
    try {
      await agents.disposeAll();
    } catch (e) {
      warnings.add('销毁 Agent 失败：$e');
    }
    // ⑥ 关数据库。
    try {
      await DatabaseService.close();
    } catch (e) {
      warnings.add('关闭数据库失败：$e');
    }
    // ⑤.5 回收 MCP 子进程（change `add-mcp-client` D8）：停机不依赖"父进程退出会
    // 带走子进程"这种不成立的假设；stdio 的关闭序列会杀进程树，不留孤儿。
    try {
      await McpManager.instance.closeAll();
    } catch (e) {
      warnings.add('关闭 MCP 服务器失败：$e');
    }
    // Remove discovery while this process still owns the data lock.
    try {
      _desktopAttachment?.file.deleteSync();
    } on FileSystemException catch (e) {
      warnings.add('清理开发版核心连接记录失败：$e');
    }
    _desktopAttachment = null;
    // ⑦ 释放单实例锁。
    final lock = _lock;
    _lock = null;
    try {
      await lock?.release();
    } catch (e) {
      warnings.add('释放单实例锁失败：$e');
    }

    final report = ShutdownReport(warnings: warnings);
    for (final warning in warnings) {
      debugPrint('[AliasAgent] 停机告警：$warning');
    }
    debugPrint('[AliasAgent] 无头核心已停机'
        '（warnings=${warnings.length}，exitCode=${report.exitCode}）');
    _lastShutdownReport = report;
    return report;
  }

  /// 停机信号已就绪（`core.shutdown` 的响应**已刷出**）。由 WS 层在刷出后调用。
  void markShutdownResponseFlushed() {
    if (!_shutdownSignal.isCompleted) _shutdownSignal.complete();
  }

  /// 入口与测试**共用**的停机等待点（design D3 / spec `core.shutdown`）。
  ///
  /// 等「`core.shutdown` 的响应已刷出」或 SIGINT，然后执行 [stop] 并返回停机报告。
  /// 测试不许自己拼一套停机序列 —— 否则验的是测试自己。
  Future<ShutdownReport> serveUntilShutdown() async {
    StreamSubscription<ProcessSignal>? sigint;
    try {
      sigint = ProcessSignal.sigint.watch().listen((_) {
        if (!_shutdownSignal.isCompleted) _shutdownSignal.complete();
      });
    } catch (_) {
      // 某些平台不支持 signal watch：进程仍可由外部终止。
    }
    try {
      await _shutdownSignal.future;
    } finally {
      await sigint?.cancel();
    }
    return stop();
  }

  // ---------------------------------------------------------------------------
  // HTTP / WebSocket
  // ---------------------------------------------------------------------------

  Future<void> _handleHttpRequest(HttpRequest request) async {
    try {
      if (request.uri.path.startsWith('/mobile-control/')) {
        await _mobile.control(request);
        return;
      }
      if (request.uri.path == kCoreWebSocketPath) {
        await _handleWebSocket(request);
        return;
      }
      if (request.uri.path == '/generated-image') {
        await _serveGeneratedImage(request);
        return;
      }
      // 外部 harness 的 Streamable HTTP MCP server（change 6.1）：复用同一个 loopback
      // 监听器，路径 `/mcp/<token>`；不是这条路径就交回静态服务。
      final mcp = externalMcpServer;
      if (mcp != null && await mcp.handle(request)) return;
      await _serveStatic(request);
    } catch (e, st) {
      debugPrint('[AliasAgent] 无头核心处理请求失败：$e\n$st');
      try {
        _writeText(request.response, HttpStatus.internalServerError,
            'core request failed: $e');
      } catch (_) {
        // 响应已经关闭：忽略。
      }
    }
  }

  Future<void> _handleWebSocket(HttpRequest request, {String? device,String? session}) async {
    if (!WebSocketTransformer.isUpgradeRequest(request)) {
      _writeText(request.response, HttpStatus.badRequest,
          'WebSocket upgrade required at $kCoreWebSocketPath');
      return;
    }
    final socket = await WebSocketTransformer.upgrade(request);
    if (device != null) {
      final auth = (device: device, session: session!, epoch: _mobile.epoch);
      if (!_mobile.track(socket, auth, (code, reason) {
        unawaited(socket.close(code, reason));
      })) {
        return;
      }
      _remoteSessions[socket]=session;
      _compactClients.add(socket);
    }
    _clients.add(socket);
    if (request.uri.queryParameters['chat'] == 'compact') _compactClients.add(socket);
    socket.listen((data) async {
      if (session != null && !_mobile.validSession(session)) {
        await socket.close(4001,'renew'); return;
      }
      final result = await _dispatchTransportRequest(
        data is String ? data : null,
        device: device,
        setCompact: (compact) {
          if (compact) {
            _compactClients.add(socket);
          } else {
            _compactClients.remove(socket);
          }
        },
      );
      if (result.response case final response? when
          socket.readyState == WebSocket.open &&
          (session == null || _mobile.validSession(session))) {
        socket.add(response);
      }
      if (result.shutdown) {
        try {
          await socket.close(
              WebSocketStatus.normalClosure, 'core shutting down')
              .timeout(const Duration(seconds: 5));
        } catch (_) {
          // A disconnected or slow peer cannot prevent shutdown.
        }
        _clients.remove(socket);
        markShutdownResponseFlushed();
      }
    }, onDone: () {
      _mobile.untrack(socket); _remoteSessions.remove(socket);
      _clients.remove(socket);
      _compactClients.remove(socket);
    }, onError: (Object _, StackTrace _) {
      _mobile.untrack(socket); _remoteSessions.remove(socket);
      _clients.remove(socket);
      _compactClients.remove(socket);
    });
  }

  Future<({String? response, bool shutdown})> _dispatchTransportRequest(
    String? data, {
    String? device,
    required void Function(bool) setCompact,
  }) async {
    if (data == null) {
      return (response: jsonEncode({
        'jsonrpc': '2.0',
        'id': null,
        'error': {
          'code': JsonRpcErrorCode.invalidRequest,
          'message': 'Invalid Request: 通道只接受 JSON 文本帧',
        },
      }), shutdown: false);
    }
    var shutdown = false;
    final response = await runZoned(
      () => (device == null ? _rpc : _remoteRpc).handleRawText(data),
      zoneValues: {
        _mobileDevice: device,
        _setCompactDelivery: setCompact,
        _requestShutdown: () { shutdown = true; },
      },
    );
    return (response: response, shutdown: device == null && shutdown);
  }

  MobileGateway get pipeMobileGateway {
    if (!_pipeWorker) throw StateError('移动管道未启用');
    return _mobile;
  }

  CorePipeConnection? openPipeConnection({
    required bool compact,
    required void Function(String) send,
    required void Function(int, String) close,
    MobileAuthorization? mobileAuth,
  }) {
    if (!_pipeWorker || _stopped) return null;
    final client = CorePipeConnection._(this, compact || mobileAuth != null, send, close, mobileAuth);
    if (mobileAuth != null && !_mobile.track(client, mobileAuth, client.close)) return null;
    _pipeClients.add(client);
    return client;
  }

  /// 静态服务：生产 serve `web/` 构建产物；缺产物时 503 + 可归因提示。
  Future<void> _serveStatic(HttpRequest request, {bool remote=false}) async {
    final response = request.response;
    if (request.method != 'GET' && request.method != 'HEAD') {
      _writeText(response, HttpStatus.methodNotAllowed,
          '只支持 GET/HEAD 静态请求（WebSocket 走 $kCoreWebSocketPath）');
      return;
    }
    final root = _webRoot;
    if (root == null || !Directory(root).existsSync()) {
      _writeText(
        response,
        HttpStatus.serviceUnavailable,
        'web 客户端产物不存在：${root ?? '(未配置 --web-root)'}\n'
        '先构建：cd web && npm install && npm run build',
      );
      return;
    }

    final rootAbs = p.normalize(p.absolute(root));
    var relative = request.uri.pathSegments.join('/');
    if (relative.isEmpty) relative = 'index.html';
    var file = File(p.normalize(p.join(rootAbs, relative)));
    if (!p.isWithin(rootAbs, file.path)) {
      _writeText(response, HttpStatus.forbidden, '拒绝访问 web 根之外的文件');
      return;
    }
    if (!file.existsSync()) {
      // 单页应用回退：没有扩展名的路径回 index.html；资源路径仍 404（不拿 HTML
      // 冒充 JS，否则客户端只看到 MIME 错误）。
      final index = File(p.join(rootAbs, 'index.html'));
      if (p.extension(relative).isEmpty && index.existsSync()) {
        file = index;
      } else {
        _writeText(response, HttpStatus.notFound, '静态文件不存在：$relative');
        return;
      }
    }
    response.statusCode = HttpStatus.ok;
    response.headers.contentType = _contentTypeFor(file.path);
    response.headers.set(HttpHeaders.cacheControlHeader, 'no-store');
    if (remote && file.path == p.join(rootAbs, 'index.html')) {
      final page = (await file.readAsString()).replaceFirst(
        '<head>',
        '<head><meta name="aliasagent-mobile-access" content="paired">',
      );
      final bytes = utf8.encode(page);
      response.contentLength = bytes.length;
      if (request.method == 'GET') response.add(bytes);
    } else if (request.method == 'GET') {
      await response.addStream(file.openRead());
    }
    await response.close();
  }

  void _writeText(HttpResponse response, int status, String body) {
    response.statusCode = status;
    response.headers.contentType =
        ContentType('text', 'plain', charset: 'utf-8');
    response.write(body);
    unawaited(response.close());
  }

  ContentType _contentTypeFor(String path) {
    switch (p.extension(path).toLowerCase()) {
      case '.html':
        return ContentType('text', 'html', charset: 'utf-8');
      case '.js':
      case '.mjs':
        return ContentType('text', 'javascript', charset: 'utf-8');
      case '.css':
        return ContentType('text', 'css', charset: 'utf-8');
      case '.json':
        return ContentType('application', 'json', charset: 'utf-8');
      case '.svg':
        return ContentType('image', 'svg+xml');
      case '.png':
        return ContentType('image', 'png');
      case '.jpg':
      case '.jpeg':
        return ContentType('image', 'jpeg');
      case '.webp':
        return ContentType('image', 'webp');
      case '.woff2':
        return ContentType('font', 'woff2');
      case '.map':
        return ContentType('application', 'json', charset: 'utf-8');
      default:
        return ContentType('application', 'octet-stream');
    }
  }

  // ---------------------------------------------------------------------------
  // JSON-RPC 方法
  // ---------------------------------------------------------------------------

  void _registerMethods() {
    final prompts = PromptLibraryRpc();
    final handlers = <String, JsonRpcMethod>{
      'scene.list': prompts.listScenes,
      'scene.create': prompts.createScene,
      'prompt.search': prompts.search,
      'prompt.read': prompts.read,
      'prompt.save': prompts.save,
      'prompt.archive': prompts.archive,
      'prompt.publish': prompts.publish,
      'prompt.preview': prompts.preview,
      'prompt.snapshot': prompts.snapshot,
      'core.ping': _handlePing,
      'core.shutdown': _handleCoreShutdown,
      'debug.stall': _handleDebugStall,
      'session.list': _handleSessionList,
      'session.imageCapability': _handleSessionImageCapability,
      'session.create': _handleSessionCreate,
      'session.delete': _handleSessionDelete,
      'session.rename': _handleSessionRename,
      'session.switchTemplate': _handleSessionSwitchTemplate,
      'session.setWorkspace': _handleSessionSetWorkspace,
      'workspace.show': _handleWorkspaceShow,
      'workspace.listDirs': _handleWorkspaceListDirs,
      'message.query': _handleMessageQuery,
      'tool.detail': _handleToolDetail,
      'context.detail': _handleContextDetail,
      'agent.send': _handleAgentSend,
      'send.status': _handleSendStatus,
      'agent.cancel': _handleAgentCancel,
      'imageGeneration.setDefault': _handleImageGenerationDefault,
      'config.get': _handleConfigGet,
      'config.save': _handleConfigSave,
      'profile.save': _handleProfileSave,
      'provider.probe': _handleProviderProbe,
      'provider.probeFetch': _handleProviderProbeFetch,
      'template.list': _handleTemplateList,
      'template.save': _handleTemplateSave,
      'template.patch': (params) =>
          _handleTemplateChanges(params, derive: false),
      'template.derive': (params) =>
          _handleTemplateChanges(params, derive: true),
      'template.delete': _handleTemplateDelete,
      'attachment.upload': _handleAttachmentUpload,
      'attachment.read': _handleAttachmentRead,
      'generatedImage.read': _handleGeneratedImageRead,
      'reference.preview': _handleReferencePreview,
      'group.create': _handleGroupCreate,
      'group.update': _handleGroupUpdate,
      'group.chain': _handleGroupChain,
      'group.task.get': _handleGroupTask,
      'group.step.retry': (params) => _handleGroupStep(params, retry: true),
      'group.step.end': (params) => _handleGroupStep(params, retry: false),
      'group.list': _handleGroupList,
      'group.delete': _handleGroupDelete,
      'group.member.add': _handleGroupMemberAdd,
      'group.member.remove': _handleGroupMemberRemove,
      'group.member.update': _handleGroupMemberUpdate,
      'group.send': _handleGroupSend,
      'group.view': _handleGroupView,
      'group.setWorkspace': _handleGroupSetWorkspace,
      'mcp.status': _handleMcpStatus,
      // change `browser-headless-panel`：按需截图（请求-响应；浮窗轮询它）。
      'browser.screenshot': _handleBrowserScreenshot,
    };
    for (final name in kCoreRpcMethodNames) {
      final handler = handlers[name];
      if (handler == null) {
        throw StateError('RPC 方法清单 $name 没有实现（注册表与常量不同步）');
      }
      _rpc.register(name, handler);
    }
    _registerMobileMethods(handlers);
  }

  Map<String, dynamic> _handlePing(Map<String, dynamic> params) {
    final compact = params['compactEvents'];
    if (compact is bool) {
      final update = Zone.current[_setCompactDelivery] as void Function(bool)?;
      update?.call(compact);
    }
    return {
        'ok': true,
        'service': kCoreService,
        'profile': RuntimePaths.current.profile.name,
        'dataRoot': RuntimePaths.current.dataRoot,
        'protocolVersion': kCoreProtocolVersion,
        'sessionListEvents': true,
        'pid': pid,
        if (_desktopAttachment?.prove(params['desktopChallenge']) case final String proof)
          'desktopProof': proof,
        if (RuntimePaths.current.launchId != null)
          'launchId': RuntimePaths.current.launchId,
      };
  }

  /// `mcp.status`（change `add-mcp-client`）：只读快照，按名字排序。
  ///
  /// **不许**在这里触发连接 / 重连 / 进程动作（spec「只读不动连接」）。未配置时
  /// 返回 `{servers: []}` 而不是错误码。
  Map<String, dynamic> _handleMcpStatus(Map<String, dynamic> params) {
    final servers = McpManager.instance.statuses;
    return <String, dynamic>{
      'servers': <Map<String, dynamic>>[
        for (final status in servers) status.toJson(),
      ],
    };
  }

  /// `core.shutdown`：**只回包、不在这里停机**（change `windows-desktop-shell` 2.2）。
  ///
  /// 时序（design D3）：① handler 返回 `{ok: true}` 并登记「响应刷出后」要做的事；
  /// ② WS 侧先把响应写进发送队列、`await socket.close()` 排空，然后 complete 停机
  /// 信号；③ 等待方 [serveUntilShutdown] 收到信号后才调 [stop]。
  ///
  /// 反过来（handler 里先 stop）会把客户端以 going-away 关掉，而响应还在队列里 ——
  /// 调用方看到的是「调了但没回」。所以这里 MUST NOT 调 stop。
  Map<String, dynamic> _handleCoreShutdown(Map<String, dynamic> params) {
    (Zone.current[_requestShutdown] as void Function()?)?.call();
    debugPrint('[AliasAgent] 收到 core.shutdown：先回包，响应刷出后停机');
    return {'ok': true};
  }

  /// `debug.stall {seconds}`（change `core-health-watchdog` D7 / 任务 5.1）。
  ///
  /// 门控在实现里而不是注册表里：未开 `core.debug_hooks` 时方法**照样注册**（清单与
  /// 实现一一对应，注册一致性守卫不为它开特例），调用则返回可归因错误并点名要开的键。
  ///
  /// 开了钩子时用 `sleep()` 同步阻塞**主 isolate**：Dart 层的同步阻塞对事件循环的效果
  /// 与同步 FFI 等锁等价（心跳停更、`core.ping` 不应答）—— 这正是 FI-B1 要复现的现场。
  /// 响应会在阻塞结束后才发出去（客户端按超时处理）。
  Map<String, dynamic> _handleDebugStall(Map<String, dynamic> params) {
    if (!config.debugHooks) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'debug.stall 被拒绝：这个故障注入钩子需要配置键 core.debug_hooks=true '
        '（默认 false，生产环境不要打开）。',
      );
    }

    final raw = params['seconds'];
    if (raw is! int || raw <= 0) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'Invalid params: debug.stall 需要 seconds = 正整数（秒）',
      );
    }

    debugPrint('[AliasAgent][WARN] debug.stall：主 isolate 同步阻塞 $raw 秒（故障注入，'
        '心跳会停更、core.ping 不应答）');
    sleep(Duration(seconds: raw));
    debugPrint('[AliasAgent] debug.stall 结束：主 isolate 已恢复');
    return {'ok': true, 'stalledSeconds': raw};
  }

  Future<Map<String, dynamic>> _handleSessionList(
      Map<String, dynamic> params) async {
    final sessions = await sessionRepo.list();
    return {
      'sessions': [for (final session in sessions) serializeSession(session)],
    };
  }

  // ---------------------------------------------------------------------------
  // 会话管理（change `web-management-ui` 任务 1.1 / design D4）
  // ---------------------------------------------------------------------------

  /// `session.create`：建一条顶层会话（默认 `general`），返回完整会话行。
  Map<String, dynamic>? _readRuntimeComposition(Map<String, dynamic> params) {
    final value = params['promptComposition'];
    if (value == null) return null;
    if (value is Map<String, dynamic>) return value;
    throw const JsonRpcException(
      JsonRpcErrorCode.invalidParams, 'promptComposition 必须是对象或 null',
    );
  }

  String? _readRuntimeNotes(Map<String, dynamic> params, String field) {
    final value = params[field];
    if (value == null) return null;
    if (value is String) return value.trim().isEmpty ? null : value;
    throw JsonRpcException(
      JsonRpcErrorCode.invalidParams, field + ' 必须是字符串',
    );
  }

  Future<Map<String, dynamic>> _handleSessionCreate(
      Map<String, dynamic> params) async {
    final rawTitle = params['title'];
    if (rawTitle != null && rawTitle is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: title 必须是字符串或省略');
    }
    final title = (rawTitle as String?)?.trim();
    final rawAgentType = params['agentType'];
    String? agentType;
    if (rawAgentType != null) {
      if (rawAgentType is! String || rawAgentType.isEmpty) {
        throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
            'Invalid params: agentType 必须是非空字符串或省略');
      }
      // 建一个引用不存在模板的会话 = 造一条永远建不出实例的记录：入口就拒绝。
      if (!templates.contains(rawAgentType)) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'Agent 模板 "$rawAgentType" 不存在：拒绝新建会话（不会退回 general）');
      }
      agentType = rawAgentType;
    }
    // 工作路径（change `custom-workspace` D4 / D6）：有值先校验再插行；非法 ⇒ -32602
    // 且**不创建会话行**。只有空白字符 = 省略（写 NULL、用缺省）。
    final rawWorkspace = params['workspace'];
    if (rawWorkspace != null && rawWorkspace is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: workspace 必须是字符串或省略');
    }
    final workspaceSetting =
        stripWorkspaceInput((rawWorkspace as String?) ?? '');
    if (workspaceSetting.isNotEmpty) {
      final problem = workspaceProblem(workspaceSetting);
      if (problem != null) {
        throw JsonRpcException(
            JsonRpcErrorCode.invalidParams,
            '工作路径被拒绝：$problem（收到 "$workspaceSetting"）');
      }
    }
    const library = ScenarioPromptService();
    final template = templates.lookup(agentType ?? 'general');
    final composition = params.containsKey('promptComposition')
        ? _readRuntimeComposition(params)
        : template?.promptComposition;
    final commonNotes = _readRuntimeNotes(params, 'commonNotes');
    final privateNotes = _readRuntimeNotes(params, 'privateNotes');
    final overrides = _optionalOverrides(params, 'overrides');
    Map<String, dynamic>? snapshot;
    try {
      if (overrides != null && template != null) {
        overrides.validateForSave(
          template: template, knownTools: ToolCatalog.instance.names.toSet(),
          skipEffortValidation: factory.templateUsesExternalProvider(template.name),
        );
      }
      if (composition != null || commonNotes != null || privateNotes != null) {
        snapshot = await library.preview({
          'promptComposition': composition,
          'commonNotes': commonNotes,
          'privateNotes': privateNotes,
          'systemPrompt': template?.systemPrompt ?? '',
          'tools': overrides?.effectiveTools(template?.tools ?? const []) ??
              template?.tools ?? const <String>[],
          'systemPromptAppend': overrides?.systemPromptAppend,
        });
      }
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    } on AgentOverridesException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    }
    final boundSnapshot = snapshot;
    try {
      final session = await sessionRepo.create(
        overridesJson: overrides?.toJsonString(),
        onInsert: boundSnapshot == null ? null : (txn, session) async {
          if (commonNotes != null) {
            await library.writeCommonNotes(txn, session.id, commonNotes);
          }
          await library.writeSnapshot(txn, sessionId: session.id, snapshot: boundSnapshot);
        },
        title: (title == null || title.isEmpty) ? null : title,
        agentType: agentType,
        workspace: workspaceSetting.isEmpty ? null : workspaceSetting,
      );
      _sendEvent(session.id, 'session.list.changed', const {});
      return {'session': serializeSession(session)};
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.internalError, e.message);
    }
  }

  Future<Map<String, dynamic>> _handleWorkspaceShow(
      Map<String, dynamic> params) async {
    final target = _requireString(params, 'target');
    switch (target) {
      case 'mobileAccess':
        if (params.length != 1) {
          throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
              'mobileAccess 只接受 target');
        }
        _broadcast('workspace.show', {'target': target});
      case 'session':
      case 'group':
        final id = _requireString(params, 'id');
        if (params.length != 2) {
          throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
              'session 和 group 只接受 target 与 id');
        }
        final session = await sessionRepo.get(id);
        if (session == null ||
            session.parentSessionId != null ||
            session.isGroup != (target == 'group')) {
          throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
              '指定的顶层会话或群不存在，或类型与 target 不符');
        }
        _broadcast('workspace.show', {'target': target, 'id': id});
      default:
        throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
            'target 必须是 mobileAccess、session 或 group');
    }
    return {'requested': true};
  }

  /// `session.rename`：**自查存在性**（`SessionRepository.updateTitle` 对不存在的 id
  /// 静默 no-op，RPC 层必须自己拒绝，否则界面会以为改成功了）。
  Future<Map<String, dynamic>> _handleSessionRename(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final rawTitle = params['title'];
    if (rawTitle is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: title 必填且必须是字符串');
    }
    final title = rawTitle.trim();
    if (title.isEmpty) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, '标题不能为空：重命名被拒绝');
    }
    final existing = await sessionRepo.get(sessionId);
    if (existing == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 不存在：重命名被拒绝（不静默 no-op）');
    }
    await sessionRepo.updateTitle(sessionId, title);
    final reread = await sessionRepo.get(sessionId);
    if (reread == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 在重命名过程中被删除：未能确认新标题落库');
    }
    _sendEvent(sessionId, 'session.title', {'title': reread.title});
    return {'session': serializeSession(reread)};
  }

  /// `session.delete`：复刻 Flutter `main.dart._deleteSession` 序列（design D4）：
  /// beginDelete（登记删除 + 等在途切换 + 重读行）→ cancel → disposeAndRemove
  /// （底层没证明排空就**放弃删除**，数据库保持不变）→ 最后才删数据库行 → endDelete。
  Future<Map<String, dynamic>> _handleSessionDelete(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final existing = await sessionRepo.get(sessionId);
    if (existing == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 不存在：删除被拒绝（不静默 no-op）');
    }
    try {
      final fresh = await sessionController.beginDelete(sessionId);
      if (fresh == null) {
        debugPrint('[AliasAgent] 删除会话 $sessionId：数据库行已不存在，'
            '继续清理内存状态与运行实例');
      }
      // 切换可能刚换过实例：按 id 重新查一次再 cancel / dispose。
      agents.lookup(sessionId)?.cancel();
      try {
        await agents.disposeAndRemove(sessionId);
      } catch (e) {
        // 底层没能证明排空（例如毒化上下文）：资源仍被保留，**不许假装删成功**。
        throw JsonRpcException(JsonRpcErrorCode.internalError,
            '删除会话 "$sessionId" 失败：上下文没能证明排空（$e）；'
            '已放弃删除，数据库记录保持不变');
      }
      // 最后才删数据库行：数据库删除晚于所有写入。
      await sessionRepo.delete(sessionId);
      _sendEvent(sessionId, 'session.list.changed', {'deleted': true});
      return {'sessionId': sessionId, 'deleted': true};
    } finally {
      sessionController.endDelete(sessionId);
    }
  }

  /// `session.switchTemplate`：复用 [AgentSessionController.switchTemplate]，
  /// 失败时把**阶段 + 候选名**放进错误消息（只说"切换失败"无法归因）。
  Future<Map<String, dynamic>> _handleSessionSwitchTemplate(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final templateName = _requireString(params, 'templateName');
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 不存在：切换模板被拒绝');
    }
    if (session.isGroup) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '会话 "$sessionId" 是组会话（kind=group）：组会话没有自己的模板，'
            '切换模板被拒绝（每个成员的模板来自成员行）',
      );
    }
    try {
      final snapshot = DatabaseService.isOpen
          ? await const ScenarioPromptService().readSnapshot(sessionId)
          : null;
      final agent = await sessionController.switchTemplate(
        session,
        templateName,
        callbacks: callbacksFor(sessionId),
      );
      _sendEvent(sessionId, 'session.list.changed', const {});
      return {
        'sessionId': sessionId,
        'agentType': agent.agentTypeName,
        'templateName': templateName,
        if (snapshot != null) 'promptSnapshotRetained': true,
      };
    } on AgentSwitchException catch (e) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '模板切换失败（阶段：${e.stage.name} / ${e.stage.label}，'
        '候选 "${e.candidateName}"）：${e.message}',
      );
    } on WorkspaceUnavailableException catch (e) {
      // 兜底：切换创建实例时工作路径不可用（正常路径会被包成 AgentSwitchException，
      // 它的 message 已含路径与出路）。仍然映射为 -32602，不变成内部错误。
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '模板切换失败：$e');
    } on JsonRpcException {
      rethrow;
    } catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.internalError, '模板切换失败（候选 "$templateName"）：$e');
    }
  }

  /// `session.setWorkspace`：单聊原地切换工作路径（change `custom-workspace` D6）。
  ///
  /// 顺序钉死：kind 守卫 → 校验路径（非法 ⇒ -32602，**不改任何东西**）→ busy
  /// （实例流式 / 模板切换中 / 删除中，不排队、不改值）→ 有在册实例则 `Agent.setWorkspace`
  /// → 落库（核对**恰好一行**）→ 重读返回 `{session}`。
  Future<Map<String, dynamic>> _handleSessionSetWorkspace(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final rawWorkspace = params['workspace'];
    if (rawWorkspace is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: workspace 必填且必须是字符串（要回主目录请显式传主目录路径）');
    }
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 不存在：切换工作路径被拒绝（不静默 no-op）');
    }
    if (session.isGroup) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '会话 "$sessionId" 是组会话（kind=group）：组的工作路径请用 group.setWorkspace'
            '（它会把新路径传播到所有在册成员实例）',
      );
    }
    final setting = stripWorkspaceInput(rawWorkspace);
    final problem = workspaceProblem(setting);
    if (problem != null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '工作路径被拒绝：$problem（收到 "$setting"）');
    }
    if (sessionController.isSwitching(sessionId)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 正在切换模板：busy，工作路径未改动（不排队）');
    }
    if (sessionController.isDeleting(sessionId)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 正在删除：busy，工作路径未改动（不排队）');
    }
    final agent = agents.lookup(sessionId);
    if (agent != null) {
      if (agent.isStreaming) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            '会话 "$sessionId" 正在生成：busy，工作路径未改动（不排队、不中途换根）');
      }
      try {
        await agent.setWorkspace(setting);
      } on WorkspaceUnavailableException catch (e) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams, '$e');
      } on StateError catch (e) {
        // Agent.setWorkspace 的并发兜底（例如竞态下刚开始生成）。
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            '会话 "$sessionId" 切换工作路径失败：$e');
      }
    }
    final updated = await sessionRepo.updateWorkspace(sessionId, setting);
    if (updated != 1) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '上下文已切换到「$setting」，但没有更新到唯一既有行'
            '（实际更新 $updated 行，期望 1 行）：数据库里的工作路径未持久化（不假装成功）',
      );
    }
    final reread = await sessionRepo.get(sessionId);
    if (reread == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '会话 "$sessionId" 在切换工作路径过程中被删除：未能确认落库');
    }
    return {'session': serializeSession(reread)};
  }

  /// `workspace.listDirs`：文件夹选择对话框的一层子目录（返工任务 12.2 / 12.11）。
  ///
  /// 入参 `path` 可选：省略 / 只有空白 ⇒ 起点是 [homeDir]（生产 = 应用主目录）；
  /// `path == kWorkspaceDrivesRoot`（`@drives`）⇒ 「此电脑」虚拟根，列本机逻辑盘
  /// （仅 Windows；`isDirectory=false`，不能被选成工作路径）。
  /// 只列**子目录**（用户选的是工作目录，不是文件），回包
  /// `{path, parent, directories:[{name, path}], exists, isDirectory}`。
  ///
  /// 路径不存在 / 不是目录 / 读不到 ⇒ `-32602`（消息含路径与原因），
  /// **不静默返回空列表** —— 界面要能说明为什么打不开这个目录。
  Future<Map<String, dynamic>> _handleWorkspaceListDirs(
      Map<String, dynamic> params) async {
    final rawPath = params['path'];
    if (rawPath != null && rawPath is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: path 必须是字符串或省略（省略 = 从应用主目录开始）');
    }
    try {
      final listing = listWorkspaceDirectories(
        rawPath as String?,
        defaultDir: homeDir,
      );
      return listing.toJson();
    } on WorkspaceUnavailableException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, '无法列举目录：$e');
    }
  }

  Future<Map<String, dynamic>> _handleMessageQuery(
      Map<String, dynamic> params) async {    final sessionId = _requireString(params, 'sessionId');
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '会话 "$sessionId" 不存在');
    }
    final pageSize = params['pageSize'];
    if (pageSize is! int || pageSize <= 0) {
      // 不发明默认页大小（D10）：缺参/非法参数都是可区分的 -32602。
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          'Invalid params: pageSize 必填且必须是正整数'
              '（核心不提供默认页大小，也不发明上限）');
    }
    // 游标方向（change `web-chat-screen` 任务 1.2 / design D10 additive 扩展）：
    //   - 只传 cursor（= afterSeq）：前向分页，语义与扩展前完全一致；
    //   - 只传 before：反向分页，取 seq < before 的更早一页；
    //   - 都不传：anchor=tail（缺省）取最新一页；anchor=head 取最旧页（兼容旧调用）；
    //   - 两者同时出现是歧义请求，显式 -32602，不猜优先级。
    final cursor = params['cursor'];
    if (cursor != null && cursor is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: cursor 必须是整数（上一页的 nextCursor）或省略');
    }
    final before = params['before'];
    if (before != null && before is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: before 必须是整数（上一页的 prevCursor）或省略');
    }
    if (cursor != null && before != null) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: cursor 与 before 不能同时出现（前向/反向游标只能选一个）');
    }
    final anchorRaw = params['anchor'] ?? 'tail';
    if (anchorRaw is! String || !const {'tail', 'head'}.contains(anchorRaw)) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: anchor 只能是 "tail"（最新页，缺省）或 "head"（最旧页）');
    }
    final MessagePage page;
    if (before != null) {
      page = await messageRepo.queryPageBeforeSeq(
        sessionId,
        pageSize: pageSize,
        beforeSeq: before,
      );
    } else if (cursor != null) {
      page = await messageRepo.queryPageBySession(
        sessionId,
        pageSize: pageSize,
        afterSeq: cursor,
      );
    } else if (anchorRaw == 'head') {
      page = await messageRepo.queryPageBySession(
        sessionId,
        pageSize: pageSize,
      );
    } else {
      page = await messageRepo.queryLatestPageBySession(
        sessionId,
        pageSize: pageSize,
      );
    }
    final messages = [
      for (final message in page.messages)
        serializeMessage(session.isGroup
            ? await restoreNativeImageLinks(message, session.workspace)
            : message),
    ];
    if (session.kind == Session.kindGroup) {
      await _addPrivateToolAnchors(sessionId, messages);
    }

    return {
      'sessionId': sessionId,
      'pageSize': pageSize,
      'messages': params['compact'] == true ? messages.map(compactMessage).toList() : messages,
      'nextCursor': page.nextCursor,
      'prevCursor': page.prevCursor,
      if (session.kind == Session.kindGroup)
        'groupActivities': await _groupActivities.page(
          sessionId,
          lower: cursor ?? page.prevCursor,
          upper: before ??
              ((cursor != null || anchorRaw == 'head') && page.nextCursor != null
                  ? page.nextCursor! + 1
                  : null),
        ),
    };
  }

  Future<void> _addPrivateToolAnchors(
      String groupId, List<Map<String, dynamic>> messages) async {
    final tools = <({GroupActivityKey key, Map<String, dynamic> call})>[];
    for (final message in messages) {
      if (message['visibility'] != 'private-to-author' ||
          message['author'] is! String ||
          message['toolCalls'] is! List) {
        continue;
      }
      final memberId = message['author'] as String;
      for (final call in message['toolCalls'] as List) {
        if (call is Map<String, dynamic> &&
            call['runId'] is String &&
            call['id'] is String) {
          tools.add((
            key: (
              memberId: memberId,
              runId: call['runId'] as String,
              callId: call['id'] as String,
            ),
            call: call,
          ));
        }
      }
    }
    final anchors =
        await _groupActivities.privateAnchors(groupId, {
          for (final tool in tools) tool.key.runId,
        });
    for (final tool in tools) {
      final anchor = anchors[tool.key];
      if (anchor != null) tool.call.addAll(anchor);
    }
  }

  Future<Map<String, dynamic>> _handleSessionImageCapability(
      Map<String, dynamic> params) async {
    await _ready;
    final sessionId = _requireString(params, 'sessionId');
    final session = await sessionRepo.get(sessionId);
    if (session == null || session.isGroup) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, '单聊会话不存在');
    }
    final existing = agents.lookup(sessionId);
    final bool imagesSupported;
    if (existing != null) {
      imagesSupported = existing.acceptsImages;
    } else {
      final candidate = factory.resolveCandidate(
        session.agentType,
        overrides: session.overrides,
      );
      imagesSupported =
          candidate is AgentCandidate && candidate.resolved.acceptsImages;
    }
    return {
      'templateName': session.agentType,
      'imagesSupported': imagesSupported,
    };
  }

  Future<Map<String, dynamic>> _handleAgentSend(
      Map<String, dynamic> params) async {
    // 发送门禁：工具目录（含条件注册）没播完之前不放行。
    await _ready;
    final sessionId = _requireString(params, 'sessionId');
    final text = params['text'];
    if (text is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: 缺字符串 text');
    }
    final attachments = _optionalStringList(params, 'attachments');
    final expectImagesSupported = params['expectImagesSupported'];
    if (params.containsKey('expectImagesSupported') &&
        (expectImagesSupported is! bool || attachments.isEmpty)) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'expectImagesSupported 需要布尔值和至少一个附件');
    }
    final receipt = _optionalSendReceipt(params, sessionId, 'agent', [
      text,
      attachments,
      if (expectImagesSupported != null) expectImagesSupported,
    ]);
    return _trackSend(
      receipt,
      () => _sendAgent(
          sessionId, text, attachments, receipt, expectImagesSupported as bool?),
    );
  }

  Future<Map<String, dynamic>> _sendAgent(String sessionId, String text,
      List<String> attachments, SendReceipt? receipt,
      bool? expectImagesSupported) async {
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '会话 "$sessionId" 不存在');
    }
    // kind 守卫（agent-group-chat D16）：组会话不建/不复用单 Agent 实例 —— 否则
    // `restore()` 会把整份原文（含他人 private 行）直接喂给模型，等于在投影之外
    // 开了第二条出口。
    if (session.isGroup) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '会话 "$sessionId" 是组会话（kind=group）：单 Agent 的 agent.send 被拒绝，'
            '请走群聊 RPC（group.send，带 speaker）',
      );
    }

    final callbacks = callbacksFor(sessionId);
    final AgentRunner agent;
    try {
      agent = await factory.ensure(session, callbacks: callbacks);
    } on WorkspaceUnavailableException catch (e) {
      // change `custom-workspace` D6：持久化工作路径不可用（重启后目录被删 / 不是目录）
      // ⇒ 可归因 -32602（含路径与出路）；不静默回落缺省目录、不在空工作区里发请求。
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'agent.send 无法开始：$e');
    }
    if (expectImagesSupported != null &&
        expectImagesSupported != agent.acceptsImages) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          '当前模板的图片输入能力已变化，请重新查询后发送');
    }
    // T5：ensure 复用已存在实例时不会重赋 callbacks —— 这里必须把回调指向当前
    // WS 订阅者（广播到所有当前连接），否则重连后事件发往旧回调。
    agent.callbacks = callbacks;
    try {
      final result = await agent.send(text, attachments: attachments, receipt: receipt);
      if (result.isFailed) {
        _sendEvent(sessionId, 'turn.failed', {
          'error': result.error ?? '(整轮失败但没有错误文本)',
          'metering': result.metering.toJson(),
        });
      }
      return {
        'sessionId': sessionId,
        'status': result.status.name,
        'finalText': result.finalText,
        'error': result.error,
        'metering': result.metering.toJson(),
      };
    } catch (e) {
      _sendEvent(sessionId, 'turn.failed', {'error': '$e'});
      throw JsonRpcException(
          JsonRpcErrorCode.internalError, 'agent.send 失败：$e');
    }
  }

  final _pendingSends = <(String, String),
      (SendReceipt, Future<Map<String, dynamic>>)>{};

  SendReceipt? _optionalSendReceipt(Map<String, dynamic> params,
      String sessionId, String kind, List<Object?> payload) {
    if (!params.containsKey('clientSendId')) return null;
    return SendReceipt(
        sessionId, _requireString(params, 'clientSendId'), kind, payload);
  }

  Future<Map<String, dynamic>> _handleSendStatus(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final clientSendId = _requireString(params, 'clientSendId');
    return SendReceipt.describe(sessionId, clientSendId,
        await SendReceipt.read(sessionId, clientSendId));
  }

  void _checkSendFingerprint(
      SendReceipt receipt, Object? kind, Object? fingerprint) {
    if (receipt.kind != kind || receipt.fingerprint != fingerprint) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'clientSendId 已用于不同的发送载荷');
    }
  }

  Future<Map<String, dynamic>> _trackSend(SendReceipt? receipt,
      Future<Map<String, dynamic>> Function() dispatch) async {
    if (receipt == null) return dispatch();
    final key = (receipt.sessionId, receipt.clientSendId);
    final pending = _pendingSends[key];
    if (pending != null) {
      _checkSendFingerprint(receipt, pending.$1.kind, pending.$1.fingerprint);
      return pending.$2;
    }
    final future = _dispatchTrackedSend(receipt, dispatch);
    _pendingSends[key] = (receipt, future);
    try {
      return await future;
    } finally {
      _pendingSends.remove(key);
    }
  }

  Future<Map<String, dynamic>> _dispatchTrackedSend(SendReceipt receipt,
      Future<Map<String, dynamic>> Function() dispatch) async {
    final row = await SendReceipt.read(receipt.sessionId, receipt.clientSendId);
    if (row != null) {
      _checkSendFingerprint(receipt, row['kind'], row['fingerprint']);
      final status =
          SendReceipt.describe(receipt.sessionId, receipt.clientSendId, row);
      return {
        if (receipt.kind == 'group') ...{
          'groupId': receipt.sessionId,
          'sessionId': receipt.sessionId,
          'status': 'started',
          'triggerSeq': status['userSeq'],
        } else if (status['result'] case Map<String, dynamic> result)
          ...result
        else ...{
          'sessionId': receipt.sessionId,
          'status': 'failed',
          'finalText': null,
          'error': '核心重启中断了原发送',
          'metering': AgentMeteringSnapshot.of(AgentMetering()).toJson(),
        },
        'receipt': status,
      };
    }
    final Map<String, dynamic> result;
    try {
      result = await dispatch();
    } catch (error) {
      await receipt.finish('failed', {
        'sessionId': receipt.sessionId,
        'status': 'failed',
        'finalText': null,
        'error': '$error',
        'metering': AgentMeteringSnapshot.of(AgentMetering()).toJson(),
      });
      rethrow;
    }
    if (receipt.kind == 'agent') {
      if (result['status'] == 'busy') return result;
      await receipt.finish(
          result['status'] == 'failed' ? 'failed' : 'completed', result);
    }
    final status = await receipt.status();
    return {
      ...result,
      if (status['status'] != 'unknown') 'receipt': status,
    };
  }

  Future<Map<String, dynamic>> _handleAgentCancel(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final rawMemberId = params['memberId'];
    if (rawMemberId != null && rawMemberId is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: memberId 必须是字符串或省略');
    }
    final session = await sessionRepo.get(sessionId);
    // 组会话的 sessionId 不是任何成员实例的键：按组路由，不许返回"查不到实例"这种
    // 假原因（agent-group-chat D18）。
    if (session != null && session.isGroup) {
      try {
        final outcome =
            await groups.cancel(sessionId, memberId: rawMemberId as String?);
        return {
          'sessionId': sessionId,
          'groupId': sessionId,
          ...outcome.toJson(),
        };
      } on GroupException catch (e) {
        throw _groupError(e);
      }
    }
    final agent = agents.lookup(sessionId);
    if (agent == null) {
      return {'sessionId': sessionId, 'cancelled': false,
        'reason': '该会话没有运行中的 Agent 实例'};
    }
    agent.cancel();
    return {'sessionId': sessionId, 'cancelled': true};
  }

  // ---------------------------------------------------------------------------
  // 配置与 provider（change `web-management-ui` 任务 3.1 / design D6 / D7）
  // ---------------------------------------------------------------------------

  /// 从盘上重读最新配置（D1：不要拿内存里的旧快照盖掉用户刚写进去的编辑）。
  ///
  /// 文件不存在 ⇒ 内存里的配置（空配置启动/首启时就是空表）；malformed ⇒ 可归因失败
  /// （**不**静默当成空配置，那会在用户不知情时抹掉他的文件）。
  AppConfig _readLatestConfig() {
    final result = ConfigService.load(configPath: configPath);
    switch (result.status) {
      case ConfigStatus.ok:
        return result.config!;
      case ConfigStatus.notFound:
        return config;
      case ConfigStatus.malformed:
        throw JsonRpcException(JsonRpcErrorCode.internalError,
            '配置文件无法解析：${result.error}');
    }
  }

  /// 对外配置视图：**api_key 脱敏**（只报 hasApiKey，不回显任何片段）。
  Map<String, dynamic> _redactedConfig(AppConfig source) => {
        'image_generation_default': source.imageGenerationDefault?.toJson(),
        'missing': !File(configPath).existsSync(),
        'configPath': configPath,
        'providers': {
          for (final entry in source.providers.entries)
            entry.key: {
              // change `add-external-harness-agent` 任务 1.4 / D1：类型与 Codex 专属
              // 配置进视图（密钥仍然只报 hasApiKey，不回显任何片段）。
              if (entry.value.kind != null) 'kind': entry.value.kind,
              'baseUrl': entry.value.baseUrl,
              if (!entry.value.isExternal) ...entry.value.imageCatalogJson,
              'hasApiKey': entry.value.apiKey.isNotEmpty,
              if (entry.value.isExternal) 'command': entry.value.command,
              if (entry.value.isExternal)
                'startupTimeoutMs': entry.value.startupTimeoutMs,
              if (entry.value.isExternal)
                'shutdownTimeoutMs': entry.value.shutdownTimeoutMs,
              'models': [for (final model in entry.value.models) model.toJson()],
              'discoveredAt': entry.value.discoveredAt,
            },
        },
        'agentTypes': {
          for (final entry in source.agentTypes.entries)
            entry.key: {...entry.value.toJson(), 'name': entry.key},
        },
        'tools': (ToolCatalog.instance.names.toList()..sort()),
        // 用户资料（change `chat-bubbles-avatars` D2）：路径无密钥风险，原样回显；
        // `identitySeed` 是读取期派生值（userId ?? kDefaultUserSeed），不写回配置。
        'profile': _profilePayload(source.profile),
        // 浏览器截图配置（change `browser-headless-panel`）：应用内浮窗据此拿轮询
        // 间隔与质量/宽上限。只读；写路径是 config.json 本体（没有管理界面）。
        'browser': {
          'screenshot': {
            'quality': source.browserScreenshotQuality,
            'maxWidth': source.browserScreenshotMaxWidth,
            'intervalMs': source.browserScreenshotIntervalMs,
          },
        },
      };

  /// `profile` 块的对外载荷（`config.get` / `profile.save` 共用同一形状）。
  Map<String, dynamic> _profilePayload(UserProfile? profile) => {
        'avatarPath': profile?.avatarPath,
        'userId': profile?.userId,
        'identitySeed': profile?.identitySeed ?? UserProfile.kDefaultUserSeed,
      };

  /// 头像路径校验（change `chat-bubbles-avatars` D3）：必须在注入的附件目录内、且
  /// **确实是一个存在的文件**。判定复用 `_handleAttachmentRead` 的同一写法
  /// （`p.normalize` + `p.isWithin`）；**禁字符串前缀比较**（`…\att` 会误容 `…\attacker`）。
  String _requireAvatarPath(String rawPath) {
    final dirAbs = p.normalize(p.absolute(attachmentsDir));
    final fileAbs = p.normalize(p.absolute(rawPath));
    if (fileAbs != dirAbs && !p.isWithin(dirAbs, fileAbs)) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '头像路径必须位于附件目录（$dirAbs）内：拒绝 "$rawPath"',
      );
    }
    // 「是文件而不是目录」的判定：`FileSystemEntity.isFileSync` 对目录返回 false。
    if (!FileSystemEntity.isFileSync(fileAbs)) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '头像路径不是一个存在的文件（$fileAbs）：拒绝 "$rawPath"',
      );
    }
    return fileAbs;
  }

  /// `config.get`：读盘 + 脱敏。文件不存在时 `missing: true`（web 端据此开首启向导）。
  Future<Map<String, dynamic>> _handleConfigGet(
      Map<String, dynamic> params) async {
    return _redactedConfig(_readLatestConfig());
  }

  /// `config.save`：**整份 provider 表**提交（缺省不传的现存 provider = 删除）。
  ///
  /// 校验规则复用 Flutter Providers 页同一套（D6 / D8）：
  ///   - 名字非空、网关地址必须是绝对 http(s)、新增 provider 必须给密钥；
  ///   - 已有 provider 传空密钥 = 沿用原密钥（不静默丢密钥）；
  ///   - `rename_from` 在同一保存动作里级联改写引用模板；
  ///   - 删除被模板引用的 provider ⇒ 拒绝并点名引用名单。
  /// 校验全部通过才写盘，然后 [applyConfig] 进程内同步。
  Future<Map<String, dynamic>> _handleConfigSave(
      Map<String, dynamic> params) async {
    final rawProviders = params['providers'];
    if (rawProviders is! Map) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: providers 必须是对象（键 = provider 名，'
          '值 = {base_url, api_key?, rename_from?}；缺省的现存 provider 视为删除）');
    }
    final current = _readLatestConfig();
    final nextProviders = <String, ProviderConfig>{};
    final savedChatCatalogs = <String, ModelCatalogProbeResult>{};
    final renames = <String, String>{};
    for (final entry in rawProviders.entries) {
      final rawName = entry.key;
      if (rawName is! String || rawName.trim().isEmpty) {
        throw const JsonRpcException(
            JsonRpcErrorCode.invalidParams, 'provider 名不能为空');
      }
      final name = rawName.trim();
      if (name == localCodexTarget && !current.providers.containsKey(name)) {
        throw const JsonRpcException(JsonRpcErrorCode.invalidParams, '该名称已用于内置的本地 Codex');
      }
      final spec = entry.value;
      if (spec is! Map) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'provider "$name" 的配置必须是对象');
      }
      // change `add-external-harness-agent` D1：`kind` 是可选判别字段。
      // 缺席 / 空串 = HTTP（既有路径）；`codex` = 外部 harness；其它非空值可归因拒绝。
      final rawKind = spec['kind'];
      if (rawKind != null && rawKind is! String) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'provider "$name" 的 kind 必须是字符串或省略');
      }
      final kindText = (rawKind as String?)?.trim() ?? '';
      if (kindText.isNotEmpty && !kExternalProviderKinds.contains(kindText)) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          'provider "$name" 的 kind "$kindText" 不受支持：'
          '当前支持 HTTP（省略 kind）与 ${kExternalProviderKinds.join(" / ")}',
        );
      }
      final isCodex = kindText == kProviderKindCodex;

      String baseUrl = '';
      if (!isCodex) {
        final rawBaseUrl = spec['base_url'];
        if (rawBaseUrl is! String || rawBaseUrl.trim().isEmpty) {
          throw JsonRpcException(JsonRpcErrorCode.invalidParams,
              'provider "$name" 缺 base_url');
        }
        baseUrl = rawBaseUrl.trim();
        final uri = Uri.tryParse(baseUrl);
        if (uri == null ||
            !uri.hasScheme ||
            (uri.scheme != 'http' && uri.scheme != 'https') ||
            uri.host.isEmpty) {
          throw JsonRpcException(
            JsonRpcErrorCode.invalidParams,
            '网关地址必须是以 http:// 或 https:// 开头的绝对地址'
            '（provider "$name" 收到 "$baseUrl"）',
          );
        }
      } else if (spec.containsKey('base_url') || spec.containsKey('api_key')) {
        // Codex provider 没有网关/密钥：收到也不写回，但不静默吞掉。
        debugPrint('[AliasAgent] provider "$name" 是 Codex provider：'
            'api_key / base_url 不适用，已忽略（不写回）');
      }
      final rawApiKey = spec['api_key'];
      if (!isCodex && rawApiKey != null && rawApiKey is! String) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'provider "$name" 的 api_key 必须是字符串或省略');
      }
      final rawRename = spec['rename_from'];
      if (rawRename != null && rawRename is! String) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'provider "$name" 的 rename_from 必须是字符串或省略');
      }
      final renameFrom = (rawRename as String?)?.trim();

      ProviderConfig? before;
      if (renameFrom != null && renameFrom.isNotEmpty && renameFrom != name) {
        before = current.providers[renameFrom];
        if (before == null) {
          throw JsonRpcException(JsonRpcErrorCode.invalidParams,
              '被改名的 provider "$renameFrom" 不存在：保存被拒绝');
        }
        if (current.providers.containsKey(name)) {
          throw JsonRpcException(JsonRpcErrorCode.invalidParams,
              'Provider "$name" 已存在：改名目标被占用，保存被拒绝');
        }
        renames[renameFrom] = name;
      } else {
        before = current.providers[name];
      }

      final typedKey = ((rawApiKey as String?) ?? '').trim();
      // Codex provider 不需要密钥；HTTP provider 保持既有"新增必须给、留空沿用"口径。
      final apiKey =
          isCodex ? '' : (typedKey.isEmpty ? (before?.apiKey ?? '') : typedKey);
      if (!isCodex && apiKey.isEmpty) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            '请填写 API Key（provider "$name" 是新增的，没有可沿用的旧密钥）');
      }
      // 向导用：把 probeFetch 探测到的目录随同一次保存写盘（不再联网探测第二次），
      // 可选；不传 = 保留既有目录与 discovered_at（编辑 provider 不丢目录）。
      final rawModels = spec['models'];
      List<ModelCatalogEntry> models = before?.models ?? const [];
      String? discoveredAt = before?.discoveredAt;
      if (rawModels != null) {
        if (rawModels is! List) {
          throw JsonRpcException(JsonRpcErrorCode.invalidParams,
              'provider "$name" 的 models 必须是数组或省略');
        }
        final parsed = <ModelCatalogEntry>[];
        for (var index = 0; index < rawModels.length; index++) {
          final entry = ModelCatalogEntry.fromJson(rawModels[index]);
          if (entry == null) {
            throw JsonRpcException(
              JsonRpcErrorCode.invalidParams,
              'provider "$name" 的 models[$index] 缺字符串 id：目录条目被拒绝'
              '（不静默丢弃，也不写半份目录）',
            );
          }
          parsed.add(entry);
        }
        models = List<ModelCatalogEntry>.unmodifiable(parsed);
        if (!isCodex && probe is HttpModelCatalogProbe) savedChatCatalogs[name] = ModelCatalogProbeResult.success(models, 0);
        final rawDiscoveredAt = spec['discovered_at'];
        if (rawDiscoveredAt != null && rawDiscoveredAt is! String) {
          throw JsonRpcException(JsonRpcErrorCode.invalidParams,
              'provider "$name" 的 discovered_at 必须是字符串或省略');
        }
        final typedDiscoveredAt = (rawDiscoveredAt as String?)?.trim();
        discoveredAt = (typedDiscoveredAt != null && typedDiscoveredAt.isNotEmpty)
            ? typedDiscoveredAt
            : DateTime.now().toUtc().toIso8601String();
      }
      if (isCodex) {
        // 复用读取侧的解析（command 的缺省 / 非法值回落 + 逐键日志与读取完全同源），
        // 再补上共享的模型目录字段。
        var parsed = ProviderConfig.fromJson({
          'kind': kProviderKindCodex,
          if (spec.containsKey('command')) 'command': spec['command'],
          if (spec.containsKey('startup_timeout_ms'))
            'startup_timeout_ms': spec['startup_timeout_ms'],
          if (spec.containsKey('shutdown_timeout_ms'))
            'shutdown_timeout_ms': spec['shutdown_timeout_ms'],
        }, name: name);
        final command = parsed.command;
        if (Zone.current[_mobileDevice] != null &&
            command != null &&
            command.isNotEmpty &&
            command != 'codex' &&
            command != before?.command) {
          CodexExecutable? discovered;
          if (p.isAbsolute(command)) {
            try {
              discovered = await CodexLocator(
                providerName: name,
                environment: codexDiscoveryEnvironment,
              ).locate(installedPath: command);
            } on CodexLocatorException {
              // The requested command is never probed outside discovery paths.
            }
          }
          if (discovered == null) {
            throw const JsonRpcException(
              JsonRpcErrorCode.invalidParams,
              '远程设置的 Codex 路径必须与电脑自动发现的 Codex 安装一致',
            );
          }
          parsed = parsed.copyWith(command: discovered.path);
          if (jsonEncode(_readLatestConfig().toJson()) !=
              jsonEncode(current.toJson())) {
            throw const JsonRpcException(
              JsonRpcErrorCode.invalidParams,
              '配置已更新，请重新读取 Provider 再保存',
            );
          }
        }
        nextProviders[name] =
            parsed.copyWith(models: models, discoveredAt: discoveredAt);
      } else {
        nextProviders[name] = ProviderConfig.savedHttp(
          previous: before,
          apiKey: apiKey,
          baseUrl: baseUrl,
          models: models,
          discoveredAt: discoveredAt,
        );
      }
    }

    // 改名：同一保存动作里级联改写引用旧名的模板。
    final types = Map<String, AgentTypeConfig>.from(current.agentTypes);
    for (final rename in renames.entries) {
      for (final template in types.entries.toList()) {
        if (template.value.provider == rename.key) {
          types[template.key] = AgentTypeConfig.fromJson(template.key, {
            ...template.value.toJson(),
            'provider': rename.value,
          });
        }
      }
    }

    // 删除：现存但没提交、也不是被改名旧名。被模板引用 ⇒ 拒绝并点名引用名单。
    final removed = <String>[
      for (final name in current.providers.keys)
        if ((!nextProviders.containsKey(name) && !renames.containsKey(name)) ||
            (current.providers[name]?.providerId != null && nextProviders[name]?.isExternal == true)) name,
    ];
    for (final name in removed) {
      final refs = <String>[
        for (final template in types.entries)
          if (!nextProviders.containsKey(name) && template.value.provider == name) template.key,
      ];
      final providerId = current.providers[name]?.providerId;
      if (providerId != null) {
        if (current.imageGenerationDefault?.providerId == providerId) refs.add('全局生图默认');
        refs.addAll(types.entries.where((e) => e.value.imageGenerationModel?.providerId == providerId).map((e) => e.key));
      }
      if (refs.isNotEmpty) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          'provider "$name" 被 ${refs.join("、")} 引用，不能删除'
          '（删掉会留下悬空的模板引用）',
        );
      }
    }

    final next = current.copyWith(providers: nextProviders, agentTypes: types);
    ConfigService.save(next, configPath: configPath);
    applyConfig(next);
    for (final entry in savedChatCatalogs.entries) {
      final discovery = ModelDiscoveryService(probe: probe, configPath: configPath);
      await discovery.discover(_readLatestConfig(), entry.key, savedChatCatalog: entry.value);
    }
    final committed = savedChatCatalogs.isEmpty ? next : _readLatestConfig();
    if (savedChatCatalogs.isNotEmpty) applyConfig(committed);
    return {'config': _redactedConfig(committed)};
  }

  /// `profile.save{avatarPath}`：写用户资料块（change `chat-bubbles-avatars` D3）。
  ///
  /// `avatarPath` **必填字符串**：`''` = 清除、非空 = 设为该路径；省略 / null / 其它
  /// 类型 ⇒ `-32602`（它是一次写操作，不允许"什么都没写"却返回成功）。
  ///
  /// **先 `_readLatestConfig()` 再 `copyWith(profile: …)` 最后整份写回**：即使内存里
  /// 有一份旧快照，也不能盖掉别人刚写进磁盘的 provider / 模板。它**不调** `applyConfig`
  /// —— 用户资料不参与 resolver / 模板注册，运行中的核心不读它（不变量判据见
  /// `test/integration/web_management_rpc_test.dart` 的「读盘不变量」）。
  Future<Map<String, dynamic>> _handleProfileSave(
      Map<String, dynamic> params) async {
    if (!params.containsKey('avatarPath')) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'Invalid params: avatarPath 必填字符串（"" = 清除用户头像；省略/null 都不允许）',
      );
    }
    final rawAvatar = params['avatarPath'];
    if (rawAvatar is! String) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'Invalid params: avatarPath 必须是字符串（"" = 清除用户头像）',
      );
    }
    final typed = rawAvatar.trim();
    final avatarPath = typed.isEmpty ? null : _requireAvatarPath(typed);
    final current = _readLatestConfig();
    final nextProfile = UserProfile(
      avatarPath: avatarPath,
      userId: current.profile?.userId,
    );
    final next = current.copyWith(
      profile: nextProfile,
      // 两项都没有值时整块不写出（旧配置不因清除头像产生空块）。
      clearProfile: nextProfile.isEmpty,
    );
    ConfigService.save(next, configPath: configPath);
    return {'profile': _profilePayload(next.profile)};
  }

  /// `provider.probe`：= `ModelDiscoveryService.discover`（要求 provider 已存在，
  /// 成功写回 catalog + discovered_at）。用**盘上最新配置**探测，避免内存旧快照
  /// 盖掉刚写的编辑（D1）。
  Future<Map<String, dynamic>> _handleProviderProbe(
      Map<String, dynamic> params) async {
    final providerName = _requireString(params, 'providerName');
    final latest = _readLatestConfig();
    final provider = ProviderResolver(latest).resolve(providerName);
    if (provider == null) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          'provider "$providerName" 不存在：探测被拒绝（先保存 provider）');
    }
    // change `add-external-harness-agent` 任务 3.6：Codex provider 的「探测」走
    // `model/list` → `models_cache.json` 回退，不向 base_url 发 GET /v1/models。
    if (provider.isCodex) {
      final codexDiscovery = CodexModelDiscovery(configPath: configPath);
      final report = await codexDiscovery.discover(latest, providerName);
      if (report.success && !identical(provider, localCodexRuntime)) applyConfig(report.config);
      return {
        'ok': report.success,
        'providerName': report.providerName,
        'entries': [for (final model in report.entries) model.toJson()],
        'added': report.added,
        'updated': report.updated,
        'removed': report.removed,
        'dropped': report.dropped,
        'discoveredAt': report.discoveredAt,
        'source': report.source,
        'error': report.error,
        'preview': report.preview,
        'totalChars': report.totalChars,
        'omittedChars': report.omittedChars,
        'errorFilePath': report.errorFilePath,
      };
    }
    final discovery =
        ModelDiscoveryService(probe: probe, configPath: configPath);
    final report = await discovery.discover(latest, providerName);
    applyConfig(report.config);
    return {
      ...?report.config.providers[providerName]?.imageCatalogJson,
      'ok': report.success,
      'providerName': report.providerName,
      'entries': [for (final model in report.entries) model.toJson()],
      'added': report.added,
      'updated': report.updated,
      'removed': report.removed,
      'dropped': report.dropped,
      'discoveredAt': report.discoveredAt,
      'source': report.source,
      'error': report.error,
      'preview': report.preview,
      'totalChars': report.totalChars,
      'omittedChars': report.omittedChars,
      'errorFilePath': report.errorFilePath,
    };
  }

  /// `provider.probeFetch`：= `ModelCatalogProbe.fetch`，**只探测不写盘**（向导用，
  /// design D7 / D11）。Start 之前失败或放弃都不留半份配置。
  Future<Map<String, dynamic>> _handleProviderProbeFetch(
      Map<String, dynamic> params) async {
    final baseUrl = _requireString(params, 'baseUrl');
    final apiKey = _requireString(params, 'apiKey');
    final uri = Uri.tryParse(baseUrl.trim());
    if (uri == null ||
        !uri.hasScheme ||
        (uri.scheme != 'http' && uri.scheme != 'https') ||
        uri.host.isEmpty) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '网关地址必须是以 http:// 或 https:// 开头的绝对地址（收到 "$baseUrl"）',
      );
    }
    final result = await probe.fetch(
      baseUrl: baseUrl.trim(),
      apiKey: apiKey.trim(),
      // 预览长度取产品既有配置（spill.preview_chars），不发明第二个数字。
      previewChars: config.spillPreviewChars,
    );
    return {
      'ok': result.ok,
      'providerName': params['providerName'] is String
          ? params['providerName'] as String
          : null,
      'entries': [for (final model in result.entries) model.toJson()],
      'dropped': result.dropped,
      'error': result.error,
      'preview': result.preview,
      'totalChars': result.totalChars,
      'omittedChars': result.omittedChars,
      'errorFilePath': result.errorFilePath,
    };
  }

  // ---------------------------------------------------------------------------
  // 模板（change `web-management-ui` 任务 3.2 / design D9 / D10）
  // ---------------------------------------------------------------------------

  ImageGenerationTarget? _imageTarget(Object? raw, AppConfig latest) {
    try {
      final target = ImageGenerationTarget.parse(raw);
      if (target != null) latest.resolveImageTarget(target);
      return target;
    } on FormatException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    } on StateError catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    }
  }

  Future<Map<String, dynamic>> _handleImageGenerationDefault(Map<String, dynamic> params) async {
    if (!params.containsKey('target')) throw const JsonRpcException(JsonRpcErrorCode.invalidParams, '缺 target 字段');
    final latest = _readLatestConfig();
    final target = _imageTarget(params['target'], latest);
    final next = latest.copyWith(imageGenerationDefault: target, clearImageGenerationDefault: target == null);
    ConfigService.save(next, configPath: configPath);
    applyConfig(next);
    return {'target': target?.toJson()};
  }

  static const _templateFields = {
    'provider': '执行目标名称',
    'model': '模型名称，本机 Codex 可留空以沿用其默认模型',
    'systemPrompt': '系统提示词，保留换行',
    'imageGenerationModel': '固定的生图目标，null 跟随全局',
    'promptComposition': '场景及角色卡和片段版本引用，null 清除',
    'tools': 'AliasAgent 工具名称数组，[] 清空；Codex 通过 MCP 接收这些工具，其自带能力独立提供',
    'thinkingEffort': '推理强度，空串关闭',
    'maxContextTokens': '正整数或数字字符串，空串清除覆盖值',
    'inputModalities': '输入模态数组，[] 恢复默认输入模态',
    'compactionThresholdPercent': '压缩阈值百分比，1 到 100 的整数',
    'compactionWaitThresholdPercent': '等待阈值百分比，1 到 100 的整数',
    'avatarPath': '已上传的头像绝对路径，空串清除',
  };

  /// `template.list`：模板表 + 工具目录 + provider 名 + 生效时机说明（同一句常量）。
  Future<Map<String, dynamic>> _handleTemplateList(
      Map<String, dynamic> params) async {
    final latest = _readLatestConfig();
    String? localTarget;
    var localAvailable = false;
    if (params['includeLocalCodex'] == true && !latest.providers.containsKey(localCodexTarget)) {
      try {
        await CodexLocator(
          providerName: localCodexTarget,
          environment: codexDiscoveryEnvironment,
        ).locate();
        localTarget = localCodexTarget;
        localAvailable = true;
      } on CodexLocatorException {
        if (latest.agentTypes.values.any((t) => t.provider == localCodexTarget)) {
          localTarget = localCodexTarget;
        }
      }
    }
    final catalog = ToolCatalog.instance;
    return {
      'localCodex': ?localTarget,
      'executionTargets': [
        for (final entry in latest.providers.entries)
          if (entry.value.kindValidationError == null)
            {
              'provider': entry.key,
              'kind': entry.value.isCodex ? 'codex' : 'gateway',
              'models': [for (final model in entry.value.models) model.toJson()],
              'modelRequired': true,
              'recommendedTools':
                  catalog.recommendedTools(isCodex: entry.value.isCodex),
            },
        if (localAvailable)
          {
            'provider': localCodexTarget,
            'kind': 'localCodex',
            'models': [],
            'modelRequired': false,
            'recommendedTools': catalog.recommendedTools(isCodex: true),
          },
      ],
      'fields': _templateFields,

      'templates': [
        for (final entry in latest.agentTypes.entries)
          {
            ...entry.value.toJson(),
            'name': entry.key,
            if (entry.value.promptComposition != null)
              'promptComposition': entry.value.promptComposition,
          },
      ],
      'tools': (catalog.names.toList()..sort()),
      'toolGroups': catalog.toolGroups,
      'providers': latest.providers.keys.toList(),
      // 新模板/向导要用的默认工具清单（产品数据，来源唯一：ToolCatalog）。
      'defaultTools': ToolCatalog.kBaseToolNames,
      // 编辑器下拉的选项来源（产品数据，来源唯一：执行层合法集合 / 模态白名单）。
      // 都是 Set ⇒ 显式转 List（JSON 编码不了 Set，会让整个响应编码失败）。
      'thinkingEfforts': AgentConfigResolver.kThinkingEfforts.toList(),
      'allowedModalities': AgentTypeConfig.kAllowedInputModalities.toList(),
      'effectiveNote': kAgentTemplateEffectiveNote,
    };
  }

  /// `template.save`：走 [AgentTemplateController.save]（同一套校验 + 完整配置写回）。
  ///
  /// 字段（design D9）：provider / model / tools / systemPrompt / thinkingEffort /
  /// maxContextTokens / inputModalities / 压缩与等待阈值；模板名创建后不可改。
  Future<Map<String, dynamic>> _handleTemplateSave(
      Map<String, dynamic> params) async {
    return _saveTemplate(params, _readLatestConfig());
  }

  Future<Map<String, dynamic>> _handleTemplateChanges(
    Map<String, dynamic> params, {
    required bool derive,
  }) async {
    final name = _requireString(params, 'name').trim();
    final source = derive ? _requireString(params, 'source').trim() : name;
    final changes = params['changes'];
    if (changes is! Map<String, dynamic>) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: changes 必须是 JSON 对象');
    }
    for (final field in changes.keys) {
      if (!_templateFields.containsKey(field)) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'Invalid params: changes.$field 不是可编辑的模板字段');
      }
    }
    final latest = _readLatestConfig();
    final base = latest.agentTypes[source];
    if (base == null) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '模板 "$source" 不存在');
    }
    return _saveTemplate({
      'name': name,
      if (!derive) 'originalName': name,
      'provider': base.provider,
      'model': base.model,
      'thinkingEffort': base.thinkingEffort,
      'systemPrompt': base.systemPrompt,
      'tools': base.tools,
      'maxContextTokens': base.maxContextTokens,
      for (final entry in changes.entries)
        if (entry.value != null || entry.key == 'promptComposition' || entry.key == 'imageGenerationModel')
          entry.key: entry.value,
    }, latest, source: derive ? base : null);
  }

  Future<Map<String, dynamic>> _saveTemplate(
    Map<String, dynamic> params,
    AppConfig latest, {
    AgentTypeConfig? source,
  }) async {
    // change `add-external-harness-agent` D1：模板侧**零新字段**。类型入口是 provider
    // 的 `kind`，模板不再有 kind；显式传它说明调用方还按旧草案写，宁可可归因拒绝，
    // 也不静默忽略成"保存成功"。
    if (params.containsKey('kind')) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'Invalid params: template.save 不接受模板级 kind'
        '（模板侧零新字段：类型由 provider 的 kind 决定）',
      );
    }
    final name = _requireString(params, 'name');
    final rawOriginal = params['originalName'];
    if (rawOriginal != null && rawOriginal is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: originalName 必须是字符串或省略（省略 = 新增）');
    }
    final rawWindow = params['maxContextTokens'];
    String windowText;
    if (rawWindow == null) {
      windowText = '';
    } else if (rawWindow is int) {
      windowText = '$rawWindow';
    } else if (rawWindow is String) {
      windowText = rawWindow;
    } else {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: maxContextTokens 必须是整数或字符串（留空 = 用目录窗口）');
    }
    final tools = _optionalStringList(params, 'tools');
    final rawModalities = params['inputModalities'];
    List<String>? modalities;
    if (rawModalities != null) {
      if (rawModalities is! List ||
          rawModalities.any((item) => item is! String)) {
        throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
            'Invalid params: inputModalities 必须是字符串数组');
      }
      modalities = rawModalities.cast<String>();
    }
    final rawCompaction = params['compactionThresholdPercent'];
    if (rawCompaction != null && rawCompaction is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: compactionThresholdPercent 必须是整数');
    }
    final rawWait = params['compactionWaitThresholdPercent'];
    if (rawWait != null && rawWait is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: compactionWaitThresholdPercent 必须是整数');
    }
    // 头像三态（change `chat-bubbles-avatars` D3）：省略 / 显式 null ⇒ 不改；'' ⇒ 清除；
    // 非空 ⇒ 设为该路径（必须在附件目录内且是存在的文件）；其它类型 ⇒ -32602。
    // 注意它与「配置读取侧」口径不同：读取侧的空串是手误、读作"没有覆盖"，不是清除。
    final rawAvatar = params['avatarPath'];
    String? avatarPathDraft;
    if (!params.containsKey('avatarPath') || rawAvatar == null) {
      avatarPathDraft = null;
    } else if (rawAvatar is! String) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        'Invalid params: avatarPath 必须是字符串或省略/null'
        '（省略/null = 不改，"" = 清除头像）',
      );
    } else {
      final typedAvatar = rawAvatar.trim();
      avatarPathDraft =
          typedAvatar.isEmpty ? '' : _requireAvatarPath(typedAvatar);
    }

    // 从盘上重读最新配置：不要拿内存旧快照盖掉用户刚写进去的 providers。
    templateController.replaceConfig(latest);
    for (final field in ['provider', 'model', 'thinkingEffort', 'systemPrompt']) {
      if (params[field] != null && params[field] is! String) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams,
            'Invalid params: $field 必须是字符串');
      }
    }
    final replaceComposition = params.containsKey('promptComposition');
    final composition = replaceComposition
        ? _readRuntimeComposition(params)
        : (source ?? latest.agentTypes[rawOriginal])?.promptComposition;
    final draft = AgentTemplateDraft(
      promptComposition: composition,
      replacePromptComposition: replaceComposition,
      replaceImageGenerationModel: params.containsKey('imageGenerationModel'),
      imageGenerationModel: _imageTarget(params['imageGenerationModel'], latest),
      originalName: rawOriginal as String?,
      name: name,
      provider: (params['provider'] as String?) ?? '',
      model: (params['model'] as String?) ?? '',
      thinkingEffort: (params['thinkingEffort'] as String?) ?? '',
      systemPrompt: (params['systemPrompt'] as String?) ?? '',
      tools: tools,
      maxContextTokensText: windowText,
      inputModalities: modalities,
      compactionThresholdPercent: rawCompaction as int?,
      compactionWaitThresholdPercent: rawWait as int?,
      avatarPath: avatarPathDraft,
    );
    try {
      if (composition != null) {
        await const ScenarioPromptService().validateComposition(composition);
        if (jsonEncode(_readLatestConfig().toJson()) != jsonEncode(latest.toJson())) {
          throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
              '配置已更新，请重新读取模板再保存');
        }
      }
      final result = templateController.save(draft, source: source);
      applyConfig(result.config);
      return {
        'template': {
          ...result.template.toJson(),
          'name': result.template.name,
          if (result.template.promptComposition != null)
            'promptComposition': result.template.promptComposition,
        },
        'created': result.created,
      };
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.message);
    } on AgentTemplateValidationException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '模板校验失败（${e.field}）：${e.message}');
    } on DuplicateAgentTypeException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, '$e');
    } on MissingAgentTypeException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, '$e');
    }
  }

  /// `template.delete`（design D10）：general 不可删；**被会话引用拒删并显示名单**；
  /// 成功则写回配置 + 组合根同步。
  Future<Map<String, dynamic>> _handleTemplateDelete(
      Map<String, dynamic> params) async {
    final name = _requireString(params, 'templateName');
    if (name == 'general') {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'general 模板不可删：SessionRepository.create 默认用它，删掉会让新会话失去模板');
    }
    final latest = _readLatestConfig();
    if (!latest.agentTypes.containsKey(name)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '模板 "$name" 不存在：删除被拒绝（不静默 no-op）');
    }
    // 引用守卫：防 `sessions.agent_type` 悬空（删掉后那些会话再也建不出实例）。
    final sessions = await sessionRepo.list();
    final refs = <String>[
      for (final session in sessions)
        if (session.agentType == name) '${session.title}（${session.id}）',
    ];
    if (refs.isNotEmpty) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '模板 "$name" 被 ${refs.join("、")} 引用，不能删除'
        '（先删除这些会话，或把它们切换到别的模板）',
      );
    }
    final types = Map<String, AgentTypeConfig>.from(latest.agentTypes)
      ..remove(name);
    final next = latest.copyWith(agentTypes: types);
    ConfigService.save(next, configPath: configPath);
    applyConfig(next);
    return {'templateName': name, 'deleted': true};
  }

  // ---------------------------------------------------------------------------
  // 附件（change `web-management-ui` 任务 2.1 / design D12）
  // ---------------------------------------------------------------------------

  Future<Map<String, dynamic>> _handleReferencePreview(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final target = _requireString(params, 'target');
    final seq = params['seq'];
    final member = params['memberId'];
    final session = await sessionRepo.get(sessionId);
    if (session == null ||
        seq is! int ||
        seq < 1 ||
        (member != null && (member is! String || !session.isGroup))) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, '找不到当前视图中的文件引用');
    }
    if (member is String) {
      try {
        await groups.requireMember(sessionId, member);
      } on GroupException catch (error) {
        throw _groupError(error);
      }
    }
    final rows = await messageRepo.queryRawInRange(sessionId, seq, seq);
    final message = rows.map(Message.fromRow).where((m) {
      if (m.seq != seq || (m.role != 'assistant' && m.role != 'user')) {
        return false;
      }
      return member == null
          ? !m.isPrivate
          : m.role == 'assistant' && m.author == member;
    }).firstOrNull;
    if (message == null || !messageReferencesFile(message, target)) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, '文件引用不属于当前消息');
    }
    final workspace = await _effectiveWorkspaceSetting(session) ??
        ConfigService.workspaceDir;
    return readReferenceFile(
        target, workspace, attachmentsDir, message.attachments);
  }

  Future<(String, String?, String)> _resolveGeneratedImageScope(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final id = _requireString(params, 'attachmentId');
    final session = await sessionRepo.get(sessionId);
    final scope = params['memberId'];
    final seq = params['publicSeq'];
    const denied = '图片不存在或不属于当前视图';
    if (session == null || (scope != null && scope is! String) ||
        (seq != null && seq is! int) || (seq != null && scope != null)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, denied);
    }
    String? author = scope as String?;
    if (seq is int) {
      final rows = await messageRepo.queryRawInRange(sessionId, seq, seq);
      final message = rows.map(Message.fromRow).where((m) =>
          m.visibility == Message.visibilityPublic && m.role == 'assistant' &&
          m.author != null && m.attachmentIds.contains(id)).firstOrNull;
      if (!session.isGroup || message == null) {
        throw JsonRpcException(JsonRpcErrorCode.invalidParams, denied);
      }
      author = message.author;
    } else if (session.isGroup != (author != null)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, denied);
    }
    return (sessionId, author, id);
  }

  Future<Map<String, dynamic>> _handleGeneratedImageRead(
      Map<String, dynamic> params) async {
    final (sessionId, author, id) = await _resolveGeneratedImageScope(params);
    const denied = '图片不存在或不属于当前视图';
    try {
      return await GeneratedImageStore.current.read(sessionId, author, id);
    } on FormatException {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, denied);
    } on FileSystemException {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, denied);
    }
  }

  Future<void> _serveGeneratedImage(HttpRequest request, {bool remote=false}) async {
    final result = await readGeneratedImageResource(
      request.method,
      host: request.requestedUri.host,
      fetchSite: request.headers.value('sec-fetch-site'),
      query: request.uri.query,
      remote: remote,
    );
    await result.writeHttp(request.response);
  }

  Future<LocalResourceResponse> readGeneratedImageResource(
    String method, {
    required String host,
    required String? fetchSite,
    required String query,
    bool remote = false,
  }) async {
    const headers = {
      'cross-origin-resource-policy': 'same-origin',
      'x-content-type-options': 'nosniff',
      'cache-control': 'private, no-store',
    };
    if (method != 'GET' ||
        (!remote && !{'127.0.0.1', 'localhost', '::1'}.contains(host)) ||
        (fetchSite != null && fetchSite != 'same-origin')) {
      return LocalResourceResponse.text(403, '图片读取被拒绝', headers: headers);
    }
    try {
      final params = <String, dynamic>{...Uri.splitQueryString(query)};
      if (params.containsKey('publicSeq')) {
        params['publicSeq'] = int.parse(params['publicSeq'] as String);
      }
      final (session, author, id) = await _resolveGeneratedImageScope(params);
      final (info, bytes) = await GeneratedImageStore.current.readBytes(session, author, id);
      return LocalResourceResponse(200, {
        ...headers,
        'content-type': info.mediaType,
        'content-length': '${bytes.length}',
      }, bytes: bytes);
    } on JsonRpcException {
      return LocalResourceResponse.text(404, '图片不存在或不属于当前视图', headers: headers);
    } on FormatException {
      return LocalResourceResponse.text(404, '图片不存在或不属于当前视图', headers: headers);
    } on FileSystemException {
      return LocalResourceResponse.text(404, '图片不存在或不属于当前视图', headers: headers);
    }
  }

  /// `attachment.upload{filename, base64}`：把一张图片写进注入的 `attachmentsDir`。
  ///
  /// 两道门都复用产品既有实现，不发明新口径：
  ///   - 大小上限 [kMaxImageBytes]（32 MiB，出处 `Docs/DeepSeekAPIDoc.md` §6.4.3）；
  ///   - 类型判定 [probeImageBytes]（**文件头魔数**，扩展名与 MIME 不作数）。
  /// 超限 / 非图片都**可归因拒绝且不落盘**（不静默截断、不写成坏文件）。
  Future<Map<String, dynamic>> _handleAttachmentUpload(
      Map<String, dynamic> params) async {
    final filename = _requireString(params, 'filename');
    final base64Text = _requireString(params, 'base64');
    List<int> decoded;
    try {
      decoded = base64Decode(base64Text);
    } on FormatException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: base64 解码失败（$e）；上传已拒绝，未落盘');
    }
    if (decoded.length > kMaxImageBytes) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '图片 ${decoded.length} 字节超过单张上限 $kMaxImageBytes 字节（32 MiB，'
        '出处 Docs/DeepSeekAPIDoc.md §6.4.3）：上传已拒绝，不落盘、不截断',
      );
    }
    final bytes = Uint8List.fromList(decoded);
    final info = probeImageBytes(bytes);
    if (info.format == ImageFormat.unknown) {
      throw const JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '不是支持的图片格式：只认文件头魔数 PNG / JPEG / GIF / WebP，'
        '扩展名与声明的 MIME 不作数；上传已拒绝，未落盘',
      );
    }

    final dir = Directory(attachmentsDir);
    if (!dir.existsSync()) dir.createSync(recursive: true);
    // 只保留文件名部分（防目录穿越），再把不安全字符换掉。
    final rawBase = p.basename(filename);
    final safeBase = rawBase.replaceAll(RegExp(r'[^A-Za-z0-9._-]'), '_');
    final unique = '${DateTime.now().microsecondsSinceEpoch}_'
        '${safeBase.isEmpty || safeBase == '.' ? 'image' : safeBase}';
    final file = File(p.join(dir.path, unique));
    file.writeAsBytesSync(bytes, flush: true);
    return {
      'path': file.path,
      'bytes': bytes.length,
      'format': info.format.name,
      'mediaType': info.mediaType,
      'width': info.width,
      'height': info.height,
    };
  }

  /// `attachment.read`：把图片字节读成 base64 给浏览器。
  ///
  /// 两种**互斥**入参（change `improve-chat-tool-experience` 3.3）：
  ///   - `{path}`：附件字节。只允许读**注入的 attachmentsDir 内**的文件；
  ///   - `{sessionId, toolCallId, memberId?}`：工具结果图片。路径不来自页面，而是
  ///     从该会话已保存的工具活动 `image.path` 里取；群成员再核对消息 author。
  ///     这是“受控图片路由”——页面无法借消息路径读取任意本地文件。
  ///
  /// 为什么不走静态服务：`_serveStatic` 明确拒绝 web 根之外的文件，而附件与工具
  /// 图片都在 web 根之外。
  Future<Map<String, dynamic>> _handleAttachmentRead(
      Map<String, dynamic> params) async {
    final rawToolCallId = params['toolCallId'];
    final rawSessionId = params['sessionId'];
    if (rawToolCallId != null || rawSessionId != null) {
      if (params['path'] != null) {
        throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          'Invalid params: path 与 sessionId/toolCallId 互斥；'
          '工具结果图片只能按会话 + 工具活动读取，不接受页面指定路径',
        );
      }
      final sessionId = _requireString(params, 'sessionId');
      final toolCallId = _requireString(params, 'toolCallId');
      final rawMemberId = params['memberId'];
      if (rawMemberId != null && rawMemberId is! String) {
        throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          'Invalid params: memberId 必须是字符串或省略',
        );
      }
      return _readToolImage(
        sessionId: sessionId,
        toolCallId: toolCallId,
        memberId: rawMemberId as String?,
      );
    }
    final path = _requireString(params, 'path');
    final dirAbs = p.normalize(p.absolute(attachmentsDir));
    final fileAbs = p.normalize(p.absolute(path));
    if (fileAbs != dirAbs && !p.isWithin(dirAbs, fileAbs)) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '只允许读取附件目录（$dirAbs）内的文件：拒绝 "$path"',
      );
    }
    final file = File(fileAbs);
    if (!file.existsSync()) {
      // 可见提示（design D12）：历史消息还引用着路径，但文件已经不在了。
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          '图片已丢失：附件文件不存在（$fileAbs）');
    }
    final bytes = file.readAsBytesSync();
    final info = probeImageBytes(bytes);
    return {
      'path': fileAbs,
      'bytes': bytes.length,
      'base64': base64Encode(bytes),
      'mediaType': info.format == ImageFormat.unknown
          ? 'application/octet-stream'
          : info.mediaType,
    };
  }

  /// 工具结果图片：按**会话 + 工具活动 id**（群聊再按成员）在已保存的消息里找
  /// `read_image` 产出的 `image.path`。
  ///
  /// 可信边界（design D4 / 任务 3.3）：
  ///   - 只读 `sessionId` 这个会话自己的消息行（`queryBySession`），不会跨会话；
  ///   - 活动必须由 `read_image` 产出：`image` 只有该工具会写；`name` / `toolName`
  ///     只要存在就必须是 `read_image`，其它工具即便带着 `image` 记录也拒绝；
  ///   - 群会话必须带 `memberId`；成员活动只认 `author == memberId` 的私有行 ——
  ///     `author` 是**稳定成员 id**（显示名不落库），不带 / 带错都拒绝，防止拿
  ///     已知的 toolCallId 读别的成员的图片；
  ///   - 路径先规范化并解析符号链接，只允许落在该会话工作区（未设置 = 产品缺省
  ///     主目录）或受控附件目录内，`..` 与链接逃逸都按真实目标判定；
  ///   - 读取前先验文件大小，再按上限读取（不把超大文件整个读进内存）。
  Future<Map<String, dynamic>> _readToolImage({
    required String sessionId,
    required String toolCallId,
    String? memberId,
  }) async {
    final session = await sessionRepo.get(sessionId);
    if (session == null) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '会话 "$sessionId" 不存在：工具结果图片只能按已保存的会话读取',
      );
    }
    if (session.isGroup && memberId == null) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '群会话 "$sessionId" 必须带 memberId 才能读取成员的工具图片：'
        '拒绝按 toolCallId 读取群内未归属的图片',
      );
    }

    final messages = await messageRepo.queryBySession(sessionId);
    String? imagePath;
    var idMatched = false;
    var memberMatched = false;
    var memberMismatch = false;
    var wrongTool = false;
    for (final message in messages) {
      // 工具活动只由 assistant 行承载；user 行上的同名记录不是可信来源。
      if (message.role != 'assistant') continue;
      final raw = message.toolCallsJson;
      if (raw == null || raw.isEmpty) continue;
      Object? decoded;
      try {
        decoded = jsonDecode(raw);
      } on FormatException {
        continue; // 坏记录不阻断其它消息（旧数据容错）。
      }
      if (decoded is! List) continue;
      for (final entry in decoded) {
        if (entry is! Map) continue;
        if (entry['id'] != toolCallId) continue;
        idMatched = true;
        // 归属判定：有作者的行（成员的公开 / 私有行）必须与 memberId 相等；
        // 请求带了 memberId 时，用户行（author == null）也不能冒充成员活动。
        if (message.author != null || memberId != null) {
          if (memberId == null || message.author != memberId) {
            memberMismatch = true;
            continue;
          }
          memberMatched = true;
        }
        final image = entry['image'];
        if (image is! Map) continue;
        final path = image['path'];
        if (path is! String || path.isEmpty) continue;
        if (!_isReadImageActivity(entry)) {
          wrongTool = true;
          continue;
        }
        imagePath = path;
        break;
      }
      if (imagePath != null) break;
    }

    if (imagePath == null) {
      if (memberMismatch && !memberMatched) {
        final reason = memberId == null
            ? '工具活动 "$toolCallId" 属于某个成员，但请求没有带 memberId：'
                '拒绝读取未归属的成员图片'
            : '工具活动 "$toolCallId" 不属于群成员 "$memberId"：'
                '拒绝读取该成员之外的图片';
        throw JsonRpcException(JsonRpcErrorCode.invalidParams, reason);
      }
      if (idMatched && wrongTool) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '工具活动 "$toolCallId" 不是 read_image：'
          '只有 read_image 的受控图片可以预览',
        );
      }
      if (idMatched) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '工具活动 "$toolCallId" 没有保存图片结果（会话 "$sessionId"）：'
          '只有 read_image 的受控图片可以预览',
        );
      }
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '找不到工具活动 "$toolCallId"（会话 "$sessionId"）：'
        '图片只能按已保存的工具结果读取',
      );
    }

    // 子 Agent 的运行记录不持久化工作区（它继承父上下文），沿 parentSessionId 找到
    // 实际工作区；找不到才是产品缺省主目录。
    final workspace = await _effectiveWorkspaceSetting(session) ??
        ConfigService.workspaceDir;
    final fileAbs = _resolveToolImagePath(imagePath, workspace: workspace);
    final bytes = _readToolImageBytes(fileAbs);
    final info = probeImageBytes(bytes);
    if (info.format == ImageFormat.unknown) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '工具结果引用的文件不是支持的图片格式（只认文件头魔数 '
        'PNG / JPEG / GIF / WebP）：拒绝 "$fileAbs"',
      );
    }
    // 成功载荷只回原图字节与元数据，**不回磁盘路径**：base64 就是文件本身的字节，
    // 没有带路径的包装；页面也拿不到可再次请求的绝对路径。
    return <String, dynamic>{
      'sessionId': sessionId,
      'toolCallId': toolCallId,
      'bytes': bytes.length,
      'base64': base64Encode(bytes),
      'mediaType': info.mediaType,
      'width': info.width,
      'height': info.height,
    };
  }

  /// 活动名是否可信为 `read_image`：`name`（模型调用）与 `toolName`（活动结果）
  /// 只要存在就必须等于它；两者都缺（无法证明来源）按不可信处理。
  bool _isReadImageActivity(Map entry) {
    var sawName = false;
    for (final key in const ['name', 'toolName']) {
      final value = entry[key];
      if (value == null) continue;
      sawName = true;
      if (value != 'read_image') return false;
    }
    return sawName;
  }

  /// 会话实际生效的工作区设置值；子 Agent 运行记录没有自己的值，沿父会话找。
  ///
  /// 返回 `null` = 整条链都没有设置（由调用方回落到产品缺省主目录）。用
  /// [seen] 防父链成环；不发明深度上限。
  Future<String?> _effectiveWorkspaceSetting(Session session) async {
    final seen = <String>{};
    Session current = session;
    while (seen.add(current.id)) {
      final setting = (current.workspace ?? '').trim();
      if (setting.isNotEmpty) return setting;
      final parentId = current.parentSessionId;
      if (parentId == null || parentId.isEmpty) return null;
      final parent = await sessionRepo.get(parentId);
      if (parent == null) return null;
      current = parent;
    }
    return null;
  }

  /// 解析工具图片路径：跟随符号链接后必须落在会话工作区或附件目录内。
  String _resolveToolImagePath(String rawPath, {required String workspace}) {
    final absolute = p.normalize(p.absolute(rawPath));
    final type = FileSystemEntity.typeSync(absolute);
    if (type == FileSystemEntityType.notFound) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '图片已丢失：工具结果引用的文件不存在（$absolute）',
      );
    }
    if (type != FileSystemEntityType.file) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '工具结果引用的路径不是文件（$absolute）：拒绝按图片读取',
      );
    }
    String resolved;
    try {
      resolved = _stripWindowsLongPathPrefix(
          p.normalize(File(absolute).resolveSymbolicLinksSync()));
    } on FileSystemException catch (e) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '图片已丢失：无法解析工具结果引用的文件（$absolute）：$e',
      );
    }
    final roots = _toolImageAllowedRoots(workspace);
    final allowed = roots.any(
      (root) => p.equals(root, resolved) || p.isWithin(root, resolved),
    );
    if (!allowed) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '工具结果图片不在会话工作区或受控附件目录内：拒绝 "$resolved"'
        '（允许的根：${roots.isEmpty ? '无' : roots.join('；')}）',
      );
    }
    return resolved;
  }

  /// 工具图片允许的根：该会话的工作区与附件目录。
  ///
  /// 两者都先解析符号链接再比较；不存在的路径 / 不是目录的路径不构成允许的根
  /// （一个失效的工作区不能把该路径上的任意文件放进来）。
  List<String> _toolImageAllowedRoots(String workspace) {
    final roots = <String>[];
    for (final raw in <String>[workspace, attachmentsDir]) {
      if (raw.trim().isEmpty) continue;
      if (!p.isAbsolute(raw)) continue;
      final normalized = p.normalize(raw);
      if (FileSystemEntity.typeSync(normalized) !=
          FileSystemEntityType.directory) {
        continue;
      }
      try {
        roots.add(_stripWindowsLongPathPrefix(
            p.normalize(Directory(normalized).resolveSymbolicLinksSync())));
      } on FileSystemException {
        roots.add(normalized);
      }
    }
    return roots;
  }

  /// `resolveSymbolicLinksSync` 在 Windows 上可能带回 `\\?\` / `\\?\UNC\` 前缀；
  /// 去掉它才能与用户配置的普通绝对路径比较。
  String _stripWindowsLongPathPrefix(String path) {
    if (!Platform.isWindows) return path;
    if (path.startsWith(r'\\?\UNC\')) {
      return '\\\\${path.substring(8)}';
    }
    if (path.startsWith(r'\\?\')) return path.substring(4);
    return path;
  }

  /// 读取工具图片：先验大小，再按上限读取（最多读 `kMaxImageBytes + 1` 字节）。
  ///
  /// 多读 1 字节用于发现"验完大小后文件又变长"；变化时拒绝返回不完整的内容，
  /// 而不是静默截断后冒充原图。
  Uint8List _readToolImageBytes(String path) {
    RandomAccessFile? raf;
    try {
      final file = File(path).openSync(mode: FileMode.read);
      raf = file;
      final length = file.lengthSync();
      if (length > kMaxImageBytes) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '工具结果图片 $length 字节超过单张上限 $kMaxImageBytes 字节：'
          '拒绝内联（不截断后冒充原图）',
        );
      }
      final bytes = file.readSync(length + 1);
      if (bytes.length > kMaxImageBytes) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '工具结果图片 ${bytes.length} 字节超过单张上限 $kMaxImageBytes 字节：'
          '拒绝内联（不截断后冒充原图）',
        );
      }
      if (bytes.length != length) {
        throw JsonRpcException(
          JsonRpcErrorCode.invalidParams,
          '工具结果图片在读取期间大小发生变化（$length → ${bytes.length} 字节）：'
          '拒绝返回不完整的内容',
        );
      }
      return bytes;
    } on JsonRpcException {
      rethrow;
    } on FileSystemException catch (e) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '无法读取工具结果图片（$path）：$e',
      );
    } finally {
      try {
        raf?.closeSync();
      } on FileSystemException {
        // 关闭失败不覆盖真正的读取结果。
      }
    }
  }

  // ---------------------------------------------------------------------------
  // 群聊（change `agent-group-chat` §7 / design D10、D16、D18）
  // ---------------------------------------------------------------------------

  /// 把组服务抛出的可归因错误转成 JSON-RPC 错误（带 code 与对象 id）。
  JsonRpcException _groupError(GroupException e) => JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '群聊请求失败（${e.code}）：${e.message}',
      );

  Future<Map<String, dynamic>> _handleGroupCreate(
      Map<String, dynamic> params) async {
    final rawTitle = params['title'];
    if (rawTitle != null && rawTitle is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: title 必须是字符串或省略');
    }
    final rawWorkspace = params['workspace'];
    if (rawWorkspace != null && rawWorkspace is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: workspace 必须是字符串或省略');
    }
    // 组的自发反应开关（change `group-reactive-mode` D9）：布尔，省略 = 新建组默认
    // 开启（`true` 由 `GroupService.createGroup` 的缺省给出，不在 RPC 层写第二份）。
    final rawReactions = params['reactionsEnabled'];
    if (rawReactions != null && rawReactions is! bool) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: reactionsEnabled 必须是布尔或省略');
    }
    // 组的并行反应开关（change `group-parallel-reactions` D1）：布尔，省略 = 新建组
    // 默认开启（`true` 由 `GroupService.createGroup` 的缺省给出，不在 RPC 层写第二份）。
    final rawParallel = params['parallelEnabled'];
    if (rawParallel != null && rawParallel is! bool) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: parallelEnabled 必须是布尔或省略');
    }
    // 组的反应轮数上限（R.3 / D13）：整数 1..50 或省略 / null（= 产品默认）。
    final rawMaxRounds = params['maxRounds'];
    if (rawMaxRounds != null && rawMaxRounds is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: maxRounds 必须是整数或省略（null = 用产品默认）');
    }
    final maxRounds = rawMaxRounds as int?;
    if (!isValidMaxReactionRounds(maxRounds)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: maxRounds 必须是 $kMinMaxReactionRounds..$kMaxMaxReactionRounds '
              '的整数或省略（收到 $maxRounds）');
    }
    try {
      final session = await groups.createGroup(
        title: rawTitle as String?,
        workspace: rawWorkspace as String?,
        reactionsEnabled: rawReactions as bool?,
        maxRounds: maxRounds,
        parallelEnabled: rawParallel as bool?,
        commonNotes: _readRuntimeNotes(params, 'commonNotes'),
      );
      _sendEvent(session.id, 'session.list.changed', const {});
      return {'group': {
        ...serializeSession(session),
        'commonNotes': _readRuntimeNotes(params, 'commonNotes'),
      }};
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.internalError, e.message);
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  /// `group.update`：改组的四个运行设置（自发反应开关 / 反应轮数上限 / 并行开关 / 群主）
  /// 并返回更新后的会话（change `group-reactive-mode` D1 / R.3；change
  /// `group-parallel-reactions` D1；change `group-smart-routing` D1）。
  ///
  /// 至少给一个字段；`reactionsEnabled` / `parallelEnabled` 必须布尔；`maxRounds` 必须是
  /// 1..50 的整数或**显式 null**（恢复默认；与字段缺席不同：缺席 = 不改）；`ownerMemberId`
  /// 必须是该组未移除成员的 id（字符串）或**显式 null**（取消群主；缺席 = 不改）。
  /// 类型不对 / 越界 / 空对象 ⇒ `-32602`；组不存在 / 链运行中 busy / 目标成员已被移除
  /// ⇒ 可归因错误。
  Future<Map<String, dynamic>> _handleGroupUpdate(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final hasReactions = params.containsKey('reactionsEnabled');
    final rawReactions = params['reactionsEnabled'];
    if (hasReactions && rawReactions is! bool) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: reactionsEnabled 必须是布尔');
    }
    final hasParallel = params.containsKey('parallelEnabled');
    final rawParallel = params['parallelEnabled'];
    if (hasParallel && rawParallel is! bool) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: parallelEnabled 必须是布尔');
    }
    final hasMaxRounds = params.containsKey('maxRounds');
    final rawMaxRounds = params['maxRounds'];
    if (hasMaxRounds && rawMaxRounds != null && rawMaxRounds is! int) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: maxRounds 必须是整数或显式 null（恢复默认）');
    }
    // 群主（change `group-smart-routing` D1）：字符串或显式 null（= 取消群主）。
    // 空串不是「取消」——取消必须用 null，空串是参数错误（不静默当成取消）。
    final hasOwner = params.containsKey('ownerMemberId');
    final rawOwner = params['ownerMemberId'];
    if (hasOwner && rawOwner != null && rawOwner is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: ownerMemberId 必须是成员 id 字符串或显式 null（取消群主）');
    }
    if (hasOwner && rawOwner is String && rawOwner.trim().isEmpty) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: ownerMemberId 不能是空串（取消群主请用显式 null）');
    }
    final hasNotes = params.containsKey('commonNotes');
    final notes = params['commonNotes'];
    if (hasNotes && notes is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams, 'commonNotes 必须是字符串，清空请传空串');
    }
    if (!hasNotes && !hasReactions && !hasMaxRounds && !hasParallel && !hasOwner) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: group.update 至少要给一个字段（reactionsEnabled / maxRounds / parallelEnabled / ownerMemberId / commonNotes）');
    }
    try {
      final session = await groups.updateGroupSettings(
        groupId,
        reactionsEnabled: rawReactions as bool?,
        maxRounds: rawMaxRounds as int?,
        setMaxRounds: hasMaxRounds,
        parallelEnabled: rawParallel as bool?,
        setParallelEnabled: hasParallel,
        ownerMemberId: (rawOwner as String?)?.trim(),
        setOwnerMemberId: hasOwner,
        commonNotes: notes as String?,
      );
      _sendEvent(groupId, 'group.settings.changed', const {}, groupId: groupId);
      return {'group': {
        ...serializeSession(session),
        'commonNotes': await const ScenarioPromptService().readCommonNotes(groupId),
      }};
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.internalError, e.message);
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleGroupTask(Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final sendId = _requireString(params, 'clientSendId');
    final cursor = params['cursor'] ?? 0;
    final size = params['pageSize'] ?? 50;
    if (cursor is! int || cursor < 0 || size is! int || size < 1 || size > 100) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'cursor must be a non-negative integer and pageSize must be 1..100');
    }
    return GroupTaskStore(groupId, sendId).get(
      cursor: cursor, pageSize: size, activities: _groupActivities);
  }

  /// `group.chain`：返回当前 / 最近一条链的只读状态（change `group-reactive-mode`
  /// R.3 / D9）。核心重启后为 `idle`（本进程内语义）。
  Future<Map<String, dynamic>> _handleGroupChain(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    try {
      await groups.requireGroup(groupId);
      return groups.chainOf(groupId).toJson();
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleGroupStep(
    Map<String, dynamic> params, {
    required bool retry,
  }) async {
    try {
      final snapshot = await groups.resolveStep(
        _requireString(params, 'groupId'),
        _requireString(params, 'stepId'),
        _requireString(params, 'attemptId'),
        retry: retry,
      );
      return snapshot.toJson();
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleGroupList(
      Map<String, dynamic> params) async {
    final entries = await groups.listGroups();
    final out = <Map<String, dynamic>>[];
    for (final entry in entries) {
      out.add({
        ...serializeSession(entry.session),
        'commonNotes': await const ScenarioPromptService().readCommonNotes(entry.session.id),
        'members': await groups.describeMembers(entry.session.id),
        // 只读忙碌状态（change `group-reactive-mode` D7 / D9）：断线重连后的 web 靠
        // 它判断"链在跑/谁在跑"，从而启用取消按钮（不依赖本地 sending 状态）。
        'busy': groups.isGroupBusy(entry.session.id),
        // 复数运行成员（change `group-parallel-reactions` D7）：并行组可同时多名在跑；
        // runningMemberId 保留 = 首元素或 null（既有客户端兼容）。
        'runningMemberId': groups.runningMemberIdOf(entry.session.id),
        'runningMemberIds': groups.runningMemberIdsOf(entry.session.id),
      });
    }
    return {'groups': out};
  }

  Future<Map<String, dynamic>> _handleGroupDelete(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    try {
      await groups.deleteGroup(groupId);
      _sendEvent(groupId, 'session.list.changed', {'deleted': true});
      return {'groupId': groupId, 'deleted': true};
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  /// 解析 `overrides` 参数（对象 / 省略）；显式 `null` 当作"没有覆盖"。
  AgentInstanceOverrides? _optionalOverrides(
      Map<String, dynamic> params, String key) {
    final raw = params[key];
    if (raw == null) return null;
    if (raw is! Map) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: $key 必须是对象或省略');
    }
    try {
      return AgentInstanceOverrides.fromJson(
          Map<String, dynamic>.from(raw));
    } on AgentOverridesException catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '覆盖层被拒绝：${e.message}');
    }
  }

  Future<Map<String, dynamic>> _describeSingleMember(
      String groupId, String memberId) async {
    final members = await groups.describeMembers(groupId);
    for (final member in members) {
      if (member['id'] == memberId) return member;
    }
    throw JsonRpcException(JsonRpcErrorCode.internalError,
        '成员 "$memberId" 写入了但读不回来（组 "$groupId"）');
  }

  Future<Map<String, dynamic>> _handleGroupMemberAdd(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final name = _requireString(params, 'name');
    final templateName = _requireString(params, 'templateName');
    final overrides = _optionalOverrides(params, 'overrides');
    try {
      final member = await groups.addMember(
        promptComposition: _readRuntimeComposition(params),
        replacePromptComposition: params.containsKey('promptComposition'),
        commonNotes: _readRuntimeNotes(params, 'commonNotes'),
        privateNotes: _readRuntimeNotes(params, 'privateNotes'),
        groupId: groupId,
        name: name,
        templateName: templateName,
        overrides: overrides,
      );
      _sendEvent(groupId, 'group.settings.changed', const {}, groupId: groupId);
      return {
        'groupId': groupId,
        'member': await _describeSingleMember(groupId, member.id),
      };
    } on GroupMemberNameConflictException catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '加入成员被拒绝：$e');
    } on GroupException catch (e) {
      throw _groupError(e);
    } on PromptLibraryException catch (e) {
      throw JsonRpcException(
        e.code == 'storage'
            ? JsonRpcErrorCode.internalError
            : JsonRpcErrorCode.invalidParams,
        e.message,
      );
    } on AgentConfigException catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '成员实例创建失败：$e');
    } on UnknownToolsException catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '成员实例创建失败：$e');
    }
  }

  Future<Map<String, dynamic>> _handleGroupMemberRemove(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final memberId = _requireString(params, 'memberId');
    try {
      await groups.removeMember(groupId, memberId);
      _sendEvent(groupId, 'group.settings.changed', const {}, groupId: groupId);
      return {'groupId': groupId, 'memberId': memberId, 'removed': true};
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleGroupMemberUpdate(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final memberId = _requireString(params, 'memberId');
    final rawName = params['name'];
    if (rawName != null && rawName is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: name 必须是字符串或省略');
    }
    final rawTemplate = params['templateName'];
    if (rawTemplate != null && rawTemplate is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: templateName 必须是字符串或省略');
    }
    final expectedRevision = params['expectedRevision'];
    if (expectedRevision != null && expectedRevision is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: expectedRevision 必须是字符串或省略');
    }
    final rawClear = params['clearOverrides'];
    if (rawClear != null && rawClear is! bool) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: clearOverrides 必须是布尔或省略');
    }
    final overrides = _optionalOverrides(params, 'overrides');
    try {
      final member = await groups.updateMember(
        groupId: groupId,
        memberId: memberId,
        name: rawName as String?,
        templateName: rawTemplate as String?,
        overrides: overrides,
        clearOverrides: rawClear == true,
        expectedRevision: expectedRevision as String?,
      );
      _sendEvent(groupId, 'group.settings.changed', const {}, groupId: groupId);
      final snapshot = await const ScenarioPromptService()
          .readSnapshot(groupId, memberId: member.id);
      return {
        'groupId': groupId,
        if (snapshot != null) 'promptSnapshotRetained': true,
        'configRevision': member.configRevision,
        'member': await _describeSingleMember(groupId, member.id),
      };
    } on GroupMemberChangedException catch (e) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams, e.toString());
    } on GroupMemberNameConflictException catch (e) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, '修改成员被拒绝：$e');
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleGroupSend(
      Map<String, dynamic> params) async {
    await _ready;
    final groupId = _requireString(params, 'groupId');
    // `speaker` **可选**（change `group-reactive-mode` D9）：出现时必须是非空字符串
    // （类型/空串不对 ⇒ -32602）；省略 = 由组服务按 reactionsEnabled 与 @mention
    // 决定响应者。模式相关的校验（no_speaker / no_trigger）交给组服务 ——
    // 那是它的语义，RPC 层不复制；`group.send` 永不 busy。
    final rawSpeaker = params['speaker'];
    if (rawSpeaker != null && rawSpeaker is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: speaker 必须是字符串或省略');
    }
    final speaker = rawSpeaker as String?;
    if (speaker != null && speaker.trim().isEmpty) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: speaker 出现时必须是非空字符串（要"不点名"请省略该字段）');
    }
    final rawText = params['text'];
    if (rawText != null && rawText is! String) {
      throw const JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: text 必须是字符串或省略');
    }
    final text = (rawText as String?) ?? '';
    final receipt = _optionalSendReceipt(
        params, groupId, 'group', [speaker, text.trim().isEmpty ? '' : text]);
    return _trackSend(receipt, () => _sendGroup(groupId, speaker, text, receipt));
  }

  Future<Map<String, dynamic>> _sendGroup(
      String groupId, String? speaker, String text, SendReceipt? receipt) async {
    try {
      final outcome = await groups.send(
        groupId: groupId,
        memberId: speaker,
        text: text,
        receipt: receipt,
      );
      // 异步契约（change `group-reactive-mode` R.3/R.8 / D9）：只返回
      // `{groupId, sessionId, status: started, triggerSeq}`（永不 busy）；步骤、轮数、
      // 终态从 `group.chain` 与 `group.chain.completed` 读。`turn.failed` 由组服务在
      // 后台按**真实失败**的步骤发（`onTurnFailed`），这里不再看 outcome。
      return {
        'groupId': groupId,
        'sessionId': groupId,
        ...outcome.toJson(),
      };
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  /// `group.setWorkspace`：切换组的共享工作路径（change `custom-workspace` D6 / D7）。
  ///
  /// 走组服务的唯一实现（校验 → 组上下文生效 → 落库 → 传播到成员 → 重读）；可归因
  /// `GroupException`（含 busy / invalid_workspace / workspace_propagation_failed）统一经
  /// [_groupError] 变成 `-32602`。kind 不符在这里显式指向 `session.setWorkspace`。
  Future<Map<String, dynamic>> _handleGroupSetWorkspace(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final rawWorkspace = params['workspace'];
    if (rawWorkspace is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: workspace 必填且必须是字符串（要回主目录请显式传主目录路径）');
    }
    final existing = await sessionRepo.get(groupId);
    if (existing != null && !existing.isGroup) {
      throw JsonRpcException(
        JsonRpcErrorCode.invalidParams,
        '会话 "$groupId" 是单聊会话（kind=${existing.kind}）：'
            '单聊的工作路径请用 session.setWorkspace（组才会传播到成员）',
      );
    }
    try {
      final session = await groups.setWorkspace(groupId, rawWorkspace);
      _sendEvent(groupId, 'group.settings.changed', const {}, groupId: groupId);
      return {'group': serializeSession(session)};
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  Future<Map<String, dynamic>> _handleToolDetail(Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final session = await sessionRepo.get(sessionId);
    final member = params['memberId'];
    if (session == null || (session.isGroup ? member is! String : member != null)) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams, '请从原会话或成员视图读取工具结果');
    }
    return readToolDetail(sessionId: sessionId, callId: _requireString(params, 'toolCallId'),
        ref: _requireString(params, 'detailRef'), memberId: member as String?,
        messageId: params['messageId'] == null ? null : _requireString(params, 'messageId'));
  }

  Future<Map<String, dynamic>> _handleContextDetail(Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final memberId = params['memberId'];
    final session = await sessionRepo.get(sessionId);
    if (session == null || (session.isGroup ? memberId is! String : memberId != null)) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams, '会话与快照归属不匹配');
    }
    final member = memberId is String ? await groups.requireMember(sessionId, memberId) : null;
    final active = agents.lookup(member?.handle ?? sessionId)?.contextSnapshot;
    final retained = member == null ? null : groups.snapshotOf(member.id);
    final capturedAt = _requireString(params, 'capturedAt');
    for (final snapshot in [active, retained]) {
      if (snapshot != null && snapshot.capturedAt.toIso8601String() == capturedAt) {
        return snapshot.toRawJson();
      }
    }
    throw const JsonRpcException(JsonRpcErrorCode.invalidParams, '此快照已更新，请打开最新快照');
  }

  Future<Map<String, dynamic>> _handleGroupView(
      Map<String, dynamic> params) async {
    final groupId = _requireString(params, 'groupId');
    final memberId = _requireString(params, 'memberId');
    try {
      await groups.requireGroup(groupId);
      await groups.requireMember(groupId, memberId);
      // 外部成员（change 任务 8.4）：不返回用历史拼的假快照，也不复用「本次运行内
      // 没发过言」的文案 —— 返回明确的外部占位。
      if (await groups.isExternalMember(groupId, memberId)) {
        return {
          'groupId': groupId,
          'memberId': memberId,
          'snapshot': null,
          'external': true,
          'note': kExternalMemberViewNote,
        };
      }
      final snapshot = groups.snapshotOf(memberId);
      return {
        'groupId': groupId,
        'memberId': memberId,
        // 本次运行内没发过言（或已重启）⇒ null：界面显示占位，绝不用历史拼一份
        // "没发过的上下文"。
        'snapshot': snapshot == null ? null : params['compact'] == true
            ? compactSnapshot(serializeContextSnapshot(snapshot), groupId, memberId)
            : serializeContextSnapshot(snapshot),
      };
    } on GroupException catch (e) {
      throw _groupError(e);
    }
  }

  // ---------------------------------------------------------------------------
  // 浏览器按需截图（change `browser-headless-panel`）
  // ---------------------------------------------------------------------------

  /// `browser.screenshot`：截该 handle 对应 context 的活跃页，回内联 base64 JPEG。
  ///
  /// 请求-响应形状（不新开推送通道）。**核心构造 handle**（design D2）：
  /// `groupId`+`memberId` 齐全 ⇒ `GroupMember.memberHandle(...)`；否则 handle =
  /// `sessionId`（单聊 handle == sessionId）。MUST NOT 把组 id 当成员 context 名。
  ///
  /// 截图**不隐式开会话**：没有存活浏览器会话时 sidecar 回 `no_session`，这里转成
  /// 可归因的 JSON-RPC 错误（含 handle/sessionId/原因），不返回空图、不假装截了图。
  Future<Map<String, dynamic>> _handleBrowserScreenshot(
      Map<String, dynamic> params) async {
    final sessionId = _requireString(params, 'sessionId');
    final rawGroupId = params['groupId'];
    if (rawGroupId != null && rawGroupId is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: groupId 必须是字符串或省略');
    }
    final rawMemberId = params['memberId'];
    if (rawMemberId != null && rawMemberId is! String) {
      throw const JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: memberId 必须是字符串或省略');
    }
    final handle = browserScreenshotHandle(
      sessionId: sessionId,
      groupId: rawGroupId as String?,
      memberId: rawMemberId as String?,
    );
    final quality = _screenshotIntParam(
      params,
      'quality',
      min: AppConfig.kMinBrowserScreenshotQuality,
      max: AppConfig.kMaxBrowserScreenshotQuality,
      fallback: config.browserScreenshotQuality,
    );
    final maxWidth = _screenshotIntParam(
      params,
      'maxWidth',
      min: AppConfig.kMinBrowserScreenshotMaxWidth,
      fallback: config.browserScreenshotMaxWidth,
    );
    final requestJson = jsonEncode({'quality': quality, 'maxWidth': maxWidth});
    final raw = await sidecar.browserScreenshot(handle, requestJson);
    Map<String, dynamic> parsed;
    try {
      final decoded = jsonDecode(raw);
      if (decoded is! Map<String, dynamic>) {
        throw const FormatException('顶层不是对象');
      }
      parsed = decoded;
    } catch (e) {
      final snippet = raw.length > 300 ? '${raw.substring(0, 300)}…' : raw;
      throw JsonRpcException(
          JsonRpcErrorCode.internalError,
          'browser.screenshot 返回了无法解析的响应（handle "$handle"，'
          'sessionId "$sessionId"）：$e；原始响应：$snippet');
    }
    if (parsed['ok'] != true) {
      final error = parsed['error'];
      final code = parsed['code'];
      throw JsonRpcException(
        JsonRpcErrorCode.internalError,
        'browser.screenshot 失败（handle "$handle"，sessionId "$sessionId"'
        '${code is String && code.isNotEmpty ? '，code $code' : ''}）：'
        '${error is String && error.isNotEmpty ? error : 'sidecar 没有给出原因'}',
      );
    }
    final image = parsed['image'];
    if (image is! String || image.isEmpty) {
      throw JsonRpcException(
        JsonRpcErrorCode.internalError,
        'browser.screenshot 声称成功却没有图像（handle "$handle"，'
        'sessionId "$sessionId"）：拒绝返回空图',
      );
    }
    // 成功响应严格是 web-core-shim delta 的八项（不多带内部字段）。
    return <String, dynamic>{
      'ok': true,
      'image': image,
      'mime': parsed['mime'] is String && (parsed['mime'] as String).isNotEmpty
          ? parsed['mime']
          : 'image/jpeg',
      'width': parsed['width'] is int ? parsed['width'] : 0,
      'height': parsed['height'] is int ? parsed['height'] : 0,
      'byteLength': parsed['byteLength'] is int ? parsed['byteLength'] : 0,
      'url': parsed['url'] is String ? parsed['url'] : '',
      'title': parsed['title'] is String ? parsed['title'] : '',
    };
  }

  /// 截图的整数参数：省略 / 非整数 / 超出合法范围一律回落**配置缺省**
  /// （spec 明文「超范围回落缺省」，所以这里不抛 -32602）。
  int _screenshotIntParam(
    Map<String, dynamic> params,
    String key, {
    required int min,
    int? max,
    required int fallback,
  }) {
    final raw = params[key];
    if (raw is int && raw >= min && (max == null || raw <= max)) return raw;
    return fallback;
  }

  String _requireString(Map<String, dynamic> params, String key) {    final value = params[key];
    if (value is! String || value.isEmpty) {
      throw JsonRpcException(
          JsonRpcErrorCode.invalidParams, 'Invalid params: 缺字符串 $key');
    }
    return value;
  }

  List<String> _optionalStringList(Map<String, dynamic> params, String key) {
    final value = params[key];
    if (value == null) return const [];
    if (value is! List || value.any((item) => item is! String)) {
      throw JsonRpcException(JsonRpcErrorCode.invalidParams,
          'Invalid params: $key 必须是字符串数组');
    }
    return value.cast<String>();
  }

  // ---------------------------------------------------------------------------
  // AgentCallbacks → agent.event
  // ---------------------------------------------------------------------------

  /// 该会话的界面回调：把 `AgentCallbacks` 映射成 `agent.event` 通知（D9）。
  ///
  /// 公开（而不是私有）：`session.switchTemplate` / `session.delete` 必须把**当前**
  /// 回调交给新实例，组合根之外（测试）也要能核对"事件到底发往谁"。
  AgentCallbacks callbacksFor(String sessionId) =>
      _eventCallbacks(sessionId, sessionId, null, null);

  /// 成员事件回调：事件在既有 `sessionId` 之外带 `groupId` + `memberId`
  /// （spec「成员事件带身份」；事件类型与语义不新造）。
  AgentCallbacks callbacksForMember(GroupMember member) => _eventCallbacks(
        member.groupSessionId,
        member.handle,
        member.groupSessionId,
        member.id,
      );

  AgentCallbacks _eventCallbacks(
      String sessionId, String handle, String? groupId, String? memberId) {
    void event(String type, Map<String, dynamic> data) => _sendEvent(
          sessionId,
          type,
          data,
          groupId: groupId,
          memberId: memberId,
        );
    String? groupRunId;
    void toolEvent(String type, ToolCallActivity activity) {
      if (groupId == null || memberId == null) {
        event(type, activity.toJson());
        return;
      }
      final runId = groupRunId ??= GroupActivityRepository.newRunId();
      final privateData = {...activity.toJson(), 'runId': runId};
      final task = GroupTaskStore.current ?? groups.taskForMember(groupId, memberId);
      _trackGroupActivityWrite(_groupActivities.record(
        task: task,
        groupId: groupId,
        memberId: memberId,
        runId: runId,
        callId: activity.id,
        toolName: activity.toolName,
        isStart: type == 'tool.call',
        status: activity.cancelled ? 'cancelled' : activity.status.name,
      ).then<void>((update) {
        event(type, {...privateData, ...update.anchor});
        final summary = update.summary;
        if (summary != null) event('group.activity', summary);
      }, onError: (Object error, StackTrace stack) {
        event(type, privateData);
        debugPrint('[AliasAgent] group activity persistence failed: $error');
      }));
    }

    return AgentCallbacks(
      onDisplayPart: (type, data, part) =>
          event(type, {...data, 'displayPart': part}),
      onUserMessage: (message) =>
          event('user.message', serializeMessage(message)),
      onAssistantMessage: (message, isFinal) => event('assistant.message', {
        ...serializeMessage(message),
        'isFinal': isFinal,
      }),
      onChunk: (text) => event('assistant.chunk', {'text': text}),
      onThinkingDelta: (index, delta) =>
          event('thinking.delta', {'index': index, 'delta': delta}),
      onThinkingBlock: (index, thinking, signature) => event('thinking.block', {
        'index': index,
        'thinking': thinking,
        'signature': signature,
      }),
      groupActivityRunId: groupId == null ? null : () => groupRunId,
      onGroupActivityRunCompleted: groupId == null || memberId == null
          ? null
          : (cancelled) async {
              final runId = groupRunId;
              groupRunId = null;
              if (runId == null) return;
              try {
                final summaries = await _groupActivities.finish(
                  groupId,
                  memberId,
                  runId,
                  cancelled: cancelled,
                );
                for (final summary in summaries) {
                  event('group.activity', summary);
                }
              } catch (error) {
                debugPrint('[AliasAgent] group activity settlement failed: $error');
              }
            },
      onToolCall: (activity) => toolEvent('tool.call', activity),
      onToolResult: (activity) => toolEvent('tool.result', activity),
      onStreamingChanged: (streaming) {
        if (streaming && groupId != null) {
          groupRunId ??= GroupActivityRepository.newRunId();
        }
        event('agent.streaming', {'streaming': streaming});
      },
      onTurnCompleted: () => event('turn.completed', const {}),
      onSnapshot: (snapshot) {
        // 技能失败明细必须随快照推送（逐条名+原因），不能只剩计数（design D9 / M8）。
        final skills = SkillCatalogService.instance;
        event('context.snapshot', {
          ...serializeContextSnapshot(snapshot),
          'skillFailures': skills.noticeLines,
          'skillFailureNotice': skills.failureNotice,
        });
      },
      onCompactionStatusChanged: () {
        // 回调无参：回读当前 agent 的 getter（D9）。
        final status =
            agents.lookup(handle)?.compactionStatus ?? CompactionStatus.idle;
        event('compaction.status', serializeCompactionStatus(status));
      },
      onTitleChanged: (title) => event('session.title', {'title': title}),
      onMeteringChanged: () {
        final metering = agents.lookup(handle)?.metering;
        event('agent.metering', metering?.toJson() ?? const {});
      },
    );
  }

  void _sendEvent(
      String sessionId, String type, Map<String, dynamic> data,
      {String? groupId, String? memberId}) {
    _broadcast('agent.event', {
      // `sessionId` 保留（既有消费者不受影响）；组事件另带 groupId/memberId。
      'sessionId': sessionId,
      'groupId': ?groupId,
      'memberId': ?memberId,
      'type': type,
      'data': data,
    });
  }

  void _broadcast(String method, Map<String, dynamic> params) {
    if (_clients.isEmpty && _pipeClients.isEmpty) return;
    String encode(Map<String, dynamic> body) => jsonEncode({
      'jsonrpc': '2.0',
      'method': method,
      'params': body,
    });
    String? full;
    String? compact;
    for (final client in _clients) {
      if (client.readyState != WebSocket.open) continue;
      final session=_remoteSessions[client];
      if(session!=null && (method!='agent.event' || !_mobile.validSession(session))) continue;
      if (method == 'agent.event' && _compactClients.contains(client)) {
        client.add(compact ??= encode(compactEvent(params)));
      } else {
        client.add(full ??= encode(params));
      }
    }
    for (final client in _pipeClients.toList()) {
      if (client.mobileAuth case final auth? when
          method != 'agent.event' || !_mobile.validAuthorization(auth)) {
        continue;
      }
      if (method == 'agent.event' && client.compact) {
        client.send(compact ??= encode(compactEvent(params)));
      } else {
        client.send(full ??= encode(params));
      }
    }
  }
}

/// One local RPC connection represented by a peer on the private core pipe.
class CorePipeConnection {
  CorePipeConnection._(this._core, this.compact, this._send, this._close, this.mobileAuth);

  final HeadlessCore _core;
  final void Function(String) _send;
  final void Function(int, String) _close;
  final MobileAuthorization? mobileAuth;
  bool compact;
  bool _closed = false;

  void send(String text) {
    if (!_closed) _send(text);
  }

  void disconnect() {
    _closed = true;
    _core._pipeClients.remove(this);
    if (mobileAuth != null) _core._mobile.untrack(this);
  }

  void close(int code, String reason) {
    if (_closed) return;
    disconnect();
    _close(code, reason);
  }

  Future<void> receive(String? text) async {
    if (_closed) return;
    final auth = mobileAuth;
    if (auth != null && !_core._mobile.validAuthorization(auth)) {
      close(4001, 'renew');
      return;
    }
    final result = await _core._dispatchTransportRequest(
      text, device: auth?.device, setCompact: (value) => compact = value,
    );
    if (auth != null && !_core._mobile.validAuthorization(auth)) return;
    if (result.response case final response?) send(response);
    if (result.shutdown) {
      close(WebSocketStatus.normalClosure, 'core shutting down');
      _core.markShutdownResponseFlushed();
    }
  }
}

/// `browser.screenshot` 的 handle 构造（change `browser-headless-panel` design D2）。
///
/// 群成员：`groupId` 与 `memberId` 都非空 ⇒
/// `GroupMember.memberHandle(groupId, memberId)`（即 `'$groupId::$memberId'`，复用
/// 既有函数，不发明新映射）；否则 handle = `sessionId`（单聊 handle == sessionId）。
///
/// **MUST NOT 把组 id 当成员 context 名**：群成员的 `sessionId` 就是组 id，组 ctx
/// 正常流程从不跑浏览器操作；按它路由会命中组 ctx 并截到空白页。
String browserScreenshotHandle({
  required String sessionId,
  String? groupId,
  String? memberId,
}) {
  final g = groupId ?? '';
  final m = memberId ?? '';
  if (g.isNotEmpty && m.isNotEmpty) return GroupMember.memberHandle(g, m);
  return sessionId;
}

/// 会话的对外 JSON（顶层列表契约）。
Map<String, dynamic> serializeSession(Session session) => {
      'id': session.id,
      'title': session.title,
      'agentType': session.agentType,
      'parentSessionId': session.parentSessionId,
      'createdAt': session.createdAt,
      'updatedAt': session.updatedAt,
      // 客户端据此分流：组会话 → 组视图，单会话 → 聊天屏（agent-group-chat D16）。
      'kind': session.kind,
      // 组的自发反应开关（change `group-reactive-mode` D9）：组与单会话都写，客户端
      // 只对组使用（单会话的值无行为意义）。
      'reactionsEnabled': session.reactionsEnabled,
      // 反应轮数上限（R.3 / D13）：整数或 null（null = 用产品默认 8，客户端以默认值
      // 占位显示）。它是 `sessions` 列，不是 config.json 键。
      'maxRounds': session.maxRounds,
      // 组的并行反应开关（change `group-parallel-reactions` D1）：新建组默认 true、
      // v12→v13 迁移把既有行回填 false。单会话也写该字段，客户端只对组使用。
      'parallelEnabled': session.parallelEnabled,
      // 会话级覆盖层：可空字段如实写出（没有覆盖时是 null，不是 {}）。
      'overrides': session.overrides?.toJson(),
      // 工作路径设置值（change `custom-workspace` D6）：null = 未设置（用缺省主目录）。
      // 每次序列化都写该键，客户端据此显示「缺省（应用主目录）」或实际路径。
      'workspace': session.workspace,
      // 组的群主成员 id（change `group-smart-routing` D1 / D7）：null = 无群主 = 无发言
      // 路由。每次序列化都写该键（客户端据此显示群主徽标与「设为/取消群主」状态）。
      'ownerMemberId': session.ownerMemberId,
    };

// -----------------------------------------------------------------------------
// 组合根
// -----------------------------------------------------------------------------

/// 装配无头核心（依赖注入版；生产与测试共用）。
///
/// 三段启动逻辑在这里闭环：
///   ① [openDatabase] 由调用方在打开数据库前 `sqfliteFfiInit()` +
///      `databaseFactory = databaseFactoryFfi`（生产见 [HeadlessCoreRunner.start]）；
///   ② 工具目录播种与条件注册走共享的 `initSearchAndTools`；
///   ③ 发送门禁用 [initSearchAndTools] 完成时 complete 的 Completer；
///      `summaryStoreOpen` 用真实谓词 `DatabaseService.isOpen`，不用 `_neverOpen`。
Future<HeadlessCore> buildHeadlessCore({
  required AppConfig config,
  required ISidecar sidecar,
  Future<void> Function()? openDatabase,
  Future<ToolBootstrapResult> Function()? bootstrapTools,
  bool deferToolBootstrap = false,
  MessageRepository? messageRepository,
  SessionRepository? sessionRepository,
  bool backgroundFoldEnabled = true,
  String? configPath,
  String? attachmentsDir,
  // 文件夹选择对话框的缺省起点（返工任务 12.2）：省略 = `ConfigService.workspaceDir`。
  String? homeDir,
  ModelCatalogProbe? probe,
  ExternalMcpServer? externalMcpServer,
  CodexDiscoveryEnvironment? codexDiscoveryEnvironment,
}) async {
  if (openDatabase != null) await openDatabase();

  final templates = AgentTypeRegistry();
  for (final template in config.agentTypes.values) {
    templates.register(template);
  }
  final providers = ProviderResolverRef(ProviderResolver(config));
  final sessionRepo = sessionRepository ?? SessionRepository();
  final messageRepo = messageRepository ?? MessageRepository();
  final summaryNodeRepo = SummaryNodeRepository();
  final agents = AgentRegistry();

  final toolsReady = Completer<void>();
  Future<void> seedTools() async {
    try {
      final result = await (bootstrapTools ??
          () => initSearchAndTools(
                config: config,
                sidecar: sidecar,
                templates: templates,
                providerResolver: () => providers.current,
              ))();
      for (final line in result.skillNoticeLines) {
        debugPrint('[AliasAgent] $line');
      }
      if (result.skillFailureNotice != null) {
        debugPrint('[AliasAgent] 技能目录提示：${result.skillFailureNotice}');
      }
    } finally {
      toolsReady.complete();
    }
  }
  if (deferToolBootstrap) {
    // The listener can answer readiness and shutdown while optional runtimes
    // are probed. Agent sends still wait for the tool catalog.
    unawaited(seedTools().catchError((Object error) {
      debugPrint('[AliasAgent] 工具目录初始化失败：$error');
    }));
  } else {
    await seedTools();
  }

  // MCP 连接与发现**不进门禁**（change `add-mcp-client` D8 / `startup-tool-readiness`）：
  // 与启动流程并发进行，第一轮请求可以没有 `mcp__*` 工具。`unawaited` 是刻意的 ——
  // 一个慢/坏的服务器不许延迟发送。
  unawaited(McpManager.instance.applyConfig(config.mcp));

  late final AgentFactory factory;
  final memberRepo = GroupMemberRepository();
  // 外部 harness 的 MCP 桥（change 任务 6/7/8/14）：令牌表 + 交卷 bridge + 应用工具面
  // 都挂在无头核心的同一个 loopback 监听器上（`/mcp/<token>`）。
  final bridgeRegistry = GroupReactBridgeRegistry();
  final routeBridgeRegistry = GroupRouteBridgeRegistry();
  final toolBridgeRegistry = ExternalMcpToolRegistry();
  final roundRegistry = ExternalMcpRoundRegistry();
  final mcpServer = externalMcpServer ??
      ExternalMcpServer(
        tokens: ExternalMcpTokenRegistry(),
        handler: bridgeRegistry.handle,
        routeHandler: routeBridgeRegistry.handle,
        appTools: toolBridgeRegistry,
        rounds: roundRegistry,
      );
  mcpServer.handler ??= bridgeRegistry.handle;
  mcpServer.routeHandler ??= routeBridgeRegistry.handle;
  mcpServer.appTools ??= toolBridgeRegistry;
  mcpServer.rounds ??= roundRegistry;
  // `tools/list` 是否挂 `group_route`：按库里的群主行现查（群主变更下一轮可见）。
  mcpServer.isGroupOwner ??= (identity) async {
    final groupId = identity.groupId;
    final memberId = identity.memberId;
    if (groupId == null || memberId == null) return false;
    final session = await sessionRepo.get(groupId);
    return session?.ownerMemberId == memberId;
  };
  late final HeadlessCore core;
  final subagentRunner =
      SubagentRunner(factory: () => factory, sidecar: sidecar);
  factory = AgentFactory(
    configPath:configPath,
    templates: templates,
    providerResolver: () => providers.current,
    config: config,
    sidecar: sidecar,
    sessionRepo: sessionRepo,
    messageRepo: messageRepo,
    summaryNodeRepo: summaryNodeRepo,
    registry: agents,
    backgroundFoldEnabled: backgroundFoldEnabled,
    // 真实谓词：数据库已打开（本函数要求 openDatabase 已完成）⇒ true。
    summaryStoreOpen: () => DatabaseService.isOpen,
    subagentRunner: subagentRunner,
    // change `add-external-harness-agent` 任务 7.3 / 14.x：外部 runner 的协作对象。
    memberRepo: memberRepo,
    mcpTokens: mcpServer.tokens,
    groupReactBridges: bridgeRegistry,
    groupRouteBridges: routeBridgeRegistry,
    mcpToolBridges: toolBridgeRegistry,
    mcpRounds: roundRegistry,
    mcpBaseUrlProvider: () => core.externalMcpUrl,
  );

  // 会话模板切换 / 删除互斥的协调者（design D3）。组合根构造一次，RPC 层复用；
  // 注入 factory + sessionRepo，退役动作走 Agent.retire 的产品默认值。
  final sessionController = AgentSessionController(
    factory: factory,
    sessionRepo: sessionRepo,
  );

  // 模板编辑 / 删除的协调者（design D9 / D10）：写盘路径与校验规则与 Flutter 侧同一份。
  final templateController = AgentTemplateController(
    registry: templates,
    config: config,
    knownTools: () => ToolCatalog.instance.nameSet,
    configPath: configPath,
  );

  // 组服务（change `agent-group-chat` §5）。回调晚绑定到 core：成员事件的
  // groupId/memberId 由 core 的 `callbacksForMember` 组装。
  final groups = GroupService(
    sidecar: sidecar,
    sessionRepo: sessionRepo,
    memberRepo: memberRepo,
    messageRepo: messageRepo,
    summaryNodeRepo: summaryNodeRepo,
    agents: agents,
    factory: factory,
    templates: templates,
    callbacksForMember: (member) => core.callbacksForMember(member),
    // 组服务自己写入的用户消息**不带 memberId**（这条消息没有成员作者），标题变化
    // 同理由组服务发 `session.title`（change `group-reactive-mode` D9）。
    onUserMessage: (groupId, message) => core._sendEvent(
      groupId,
      'user.message',
      serializeMessage(message),
      groupId: groupId,
    ),
    onTitleChanged: (groupId, title) => core._sendEvent(
      groupId,
      'session.title',
      {'title': title},
      groupId: groupId,
    ),
    // 链进入终态 ⇒ 唯一新增的事件类型 `group.chain.completed`（payload 带
    // groupId/sessionId/status/stopReason/rounds/triggerSeq；**steps 不进事件**，
    // 需要时查 `group.chain`）。change `group-reactive-mode` R.2 / R.3 / D7。
    onStepChanged: (groupId) =>
        core._sendEvent(groupId, 'group.step.changed', const {}, groupId: groupId),
    onChainCompleted: (chain) => core._sendEvent(
      chain.groupId,
      'group.chain.completed',
      {
        'status': chain.status,
        'stopReason': chain.stopReason,
        'rounds': chain.rounds,
        'triggerSeq': chain.triggerSeq,
      },
      groupId: chain.groupId,
    ),
    // `turn.failed` 只按**真实失败**步骤发（forced_pass / forced_empty 不是整轮失败，
    // 只在链状态的 steps 里可观察）。
    onTurnFailed: (groupId, step) => core._sendEvent(
      groupId,
      'turn.failed',
      {
        'error': step.error ?? '(整轮失败但没有错误文本)',
        'source': step.source,
        'status': step.status,
      },
      groupId: groupId,
      memberId: step.memberId,
    ),
  );

  core = HeadlessCore(
    config: config,
    sidecar: sidecar,
    sessionRepo: sessionRepo,
    messageRepo: messageRepo,
    summaryNodeRepo: summaryNodeRepo,
    templates: templates,
    agents: agents,
    factory: factory,
    subagentRunner: subagentRunner,
    providerResolverRef: providers,
    sessionController: sessionController,
    templateController: templateController,
    groups: groups,
    configPath: configPath ?? ConfigService.configPath,
    attachmentsDir: attachmentsDir ?? ConfigService.attachmentsDir,
    homeDir: homeDir,
    probe: probe ?? HttpModelCatalogProbe(),
    codexDiscoveryEnvironment: codexDiscoveryEnvironment,
    ready: toolsReady.future,
    externalMcpServer: mcpServer,
  );
  return core;
}

/// 生产组合根：单实例锁 → 配置 → sqflite ffi 工厂 + 开库 → sidecar →
/// 依赖图/工具播种 → 绑定 OS 分配端口的回环 HTTP+WS。
///
/// 失败（锁被占用 / 配置缺失 / sidecar 加载失败）都抛
/// [HeadlessCoreStartupException]，带可归因信息；入口打印后以非零码退出。
class HeadlessCoreRunner {
  static Future<HeadlessCore> start({
    String? configPath,
    String? lockPath,
    bool enforceDataLock = false,
    String? webRoot,
    int port = 0,
    AppConfig? configOverride,
    ISidecar Function()? sidecarLoader,
    Future<void> Function()? openDatabaseOverride,
    bool backgroundFoldEnabled = true,
    String? attachmentsDir,
    ModelCatalogProbe? probe,
    // 健康输出根目录（`~/.aliasagent` 的等价物）：生产入口传
    // `ConfigService.configDir`；测试传临时目录或不传（不写健康文件）。
    String? healthRoot,
    bool pipeWorker = false,
    bool manageVmService = false,
    MobileTunnel Function()? mobileTunnel,
    Future<bool> Function(Uri, String)? verifyMobileEndpoint,
    DateTime Function()? mobileClock,
  }) async {
    // ① 单实例守卫必须在任何 DB / spill 操作之前。
    final lock = CoreInstanceLock(
      enforceDataLock ? defaultCoreLockPath : lockPath ?? defaultCoreLockPath,
      additionalPath: enforceDataLock && lockPath != null &&
              !p.equals(lockPath, defaultCoreLockPath)
          ? lockPath
          : null,
    );
    final lockError = await lock.acquire();
    if (lockError != null) {
      throw HeadlessCoreStartupException(lockError);
    }

    HeadlessCore? core;
    try {
      final AppConfig config;
      String? startupNotice;
      if (configOverride != null) {
        config = configOverride;
      } else {
        final result = ConfigService.load(configPath: configPath);
        switch (result.status) {
          case ConfigStatus.ok:
            config = result.config!;
          case ConfigStatus.notFound:
            // design D2（change `web-management-ui`）：配置文件不存在时以**空配置**
            // 启动并 serve 首启向导，而不是拒启动。原「先运行一次 Flutter 应用完成
            // 首启配置」的门把 web 独立首启挡死了。
            config = AppConfig(version: 1, corePort: RuntimePaths.current.defaultPort);
            startupNotice = '配置文件不存在：${configPath ?? ConfigService.configPath}\n'
                '以空配置启动：web 端会显示首启向导（填 provider 三要素 → 探测 → '
                '建 general 模板）。配置写回后运行中的核心会进程内同步。';
          case ConfigStatus.malformed:
            // 坏配置不静默当成空配置：那样会在用户不知情时用空表覆盖他的文件。
            throw HeadlessCoreStartupException(
                '配置文件无法解析：${result.error}\n'
                '（配置文件损坏不会静默当成空配置；先备份并修正它，或把它移走后'
                '重新启动以走首启向导。）');
        }
      }

      if (openDatabaseOverride != null) {
        await openDatabaseOverride();
      } else {
        // ② sqflite ffi 工厂（纯 Dart 下 openDatabase 必须靠它）。
        sqfliteFfiInit();
        databaseFactory = databaseFactoryFfi;
        await DatabaseService.database;
      }

      final ISidecar sidecar;
      try {
        sidecar = (sidecarLoader ?? () => SidecarBridge.instance)();
      } catch (e) {
        throw HeadlessCoreStartupException(
            'sidecar 加载失败：$e\n'
            '检查发布目录或源码目录下已构建的 sidecar 动态库。');
      }

      // ③ 依赖图 + 工具播种 + 发送门禁 + summaryStoreOpen 真实谓词。
      core = await buildHeadlessCore(
        config: config,
        sidecar: sidecar,
        deferToolBootstrap: enforceDataLock,
        backgroundFoldEnabled: backgroundFoldEnabled,
        configPath: configPath,
        attachmentsDir: attachmentsDir,
        probe: probe,
      );
      core._lock = lock;
      core.startupNotice = startupNotice;
      if (enforceDataLock && sidecar is SidecarBridge) {
        (pipeWorker ? stderr : stdout).writeln('Sidecar DLL: ${sidecar.libraryPath}');
      }
      final runtime = RuntimePaths.current;
      await core.start(
        port: port,
        webRoot: webRoot ?? p.join(RuntimePaths.current.programRoot ?? Directory.current.path, 'web', 'dist'),
        healthRoot: healthRoot,
        pipeWorker: pipeWorker,
        manageVmService: manageVmService,
        mobileTunnel: mobileTunnel,
        verifyMobileEndpoint: verifyMobileEndpoint,
        mobileClock: mobileClock,
        allowDesktopAttachment: enforceDataLock && runtime.profile == RuntimeProfile.dev &&
            runtime.launchId == null && healthRoot == runtime.dataRoot,
      );
      return core;
    } catch (_) {
      if (core != null) {
        await core.stop();
      } else {
        try {
          if (openDatabaseOverride == null) await DatabaseService.close();
        } finally {
          await lock.release();
        }
      }
      rethrow;
    }
  }
}
