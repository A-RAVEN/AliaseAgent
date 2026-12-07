// Codex App Server 的薄适配器（change `add-external-harness-agent` 任务 3.4 /
// design D2、D4、D6、D9）。
//
// 只做一件事：把我们的"开 thread / 续 thread / 跑一轮 / 中断"翻译成已核实的
// App Server 方法参数。人格是 **thread 级** `developerInstructions`（schema 实测
// `ThreadStartParams` / `ThreadResumeParams` 都有该字段；`TurnStartParams` 没有）；
// 零审批全权限 = `approvalPolicy: "never"` + `sandbox: "danger-full-access"`。
import '../logging.dart';
import 'app_server_client.dart';

/// Codex App Server 适配器（无状态；进程/客户端生命归 process manager + runner）。
class CodexAdapter {
  const CodexAdapter({
    required this.client,
    required this.label,
    this.groupAnnouncement,
    this.memberName,
  });

  final Future<String?> Function()? groupAnnouncement;
  final String? memberName;

  final AppServerConnection client;

  /// 日志标识（成员句柄或会话 id）。
  final String label;

  /// 开一条新 thread；人格经 thread 级 `developerInstructions` 注入。
  Future<String> startThread({
    required String model,
    required String cwd,
    required String developerInstructions,
    Duration? timeout,
  }) async {
    final result = await client.request(
      'thread/start',
      params: {
        if (model.isNotEmpty) 'model': model,
        'cwd': cwd,
        // design D6：零审批全权限。取值已由本机 v2 schema 核实
        // （AskForApproval 含 never；SandboxMode 含 danger-full-access）。
        'approvalPolicy': 'never',
        'sandbox': 'danger-full-access',
        'developerInstructions': developerInstructions,
      },
      timeout: timeout,
    );
    final threadId = _requireThreadId(result, 'thread/start');
    debugPrint('[AliasAgent] external($label) thread 已创建：$threadId'
        '（model=$model，cwd=$cwd）');
    return threadId;
  }

  /// 续一条已有 thread；**重新供给**当前 `developerInstructions`（不让 Codex 沿用旧人格）。
  Future<String> resumeThread({
    required String threadId,
    required String model,
    required String cwd,
    required String developerInstructions,
    Duration? timeout,
  }) async {
    final result = await client.request(
      'thread/resume',
      params: {
        'threadId': threadId,
        if (model.isNotEmpty) 'model': model,
        'cwd': cwd,
        'approvalPolicy': 'never',
        'sandbox': 'danger-full-access',
        'developerInstructions': developerInstructions,
      },
      timeout: timeout,
    );
    final resumed = _requireThreadId(result, 'thread/resume');
    debugPrint('[AliasAgent] external($label) thread 已恢复：$resumed');
    return resumed;
  }

  /// Read the model's thread MCP catalog through its existing connection.
  Future<bool> hasGroupRoleTools({
    required String threadId,
    required String serverName,
    required bool owner,
    required Duration timeout,
  }) async {
    final result = await client.request(
      'mcpServerStatus/list',
      params: {
        'threadId': threadId,
        'serverName': serverName,
        'detail': 'toolsAndAuthOnly',
      },
      timeout: timeout,
    );
    final servers = result['data'];
    if (servers is! List) return false;
    return servers.any((server) {
      if (server is! Map ||
          server['name'] != serverName ||
          server['toolsError'] != null) {
        return false;
      }
      final tools = server['tools'];
      return tools is Map &&
          tools.containsKey('group_react') &&
          tools.containsKey('group_route') == owner;
    });
  }

  /// 在 thread 上跑一轮；[model] / [effort] / [cwd] 给出时逐轮覆盖。
  ///
  /// 文本输入形状 `{type:"text", text:"..."}`（`UserInput` 的 text 分支，schema 已核实）。
  Future<String> startTurn({
    required String threadId,
    required String text,
    String? model,
    String? effort,
    String? cwd,
  }) async {
    final readAnnouncement = groupAnnouncement;
    late Map<String, dynamic> result;
    try {
      final announcement = await readAnnouncement?.call();
      result = await client.request(
        'turn/start',
        params: {
          'threadId': threadId,
          'input': [
            {'type': 'text', 'text': text},
          ],
          if (model != null && model.isNotEmpty) 'model': model,
          if (effort != null && effort.isNotEmpty) 'effort': effort,
          if (cwd != null && cwd.isNotEmpty) 'cwd': cwd,
          if (readAnnouncement != null) 'additionalContext': {
            'aliasagent_group_announcement': {
              'kind': 'application',
              'value': announcement == null || announcement.isEmpty
                  ? '本群当前没有群公告。此前群公告的要求均已撤销。成员自己的角色和私有说明继续有效。'
                  : '这是本群当前的群公告，取代全部旧版群公告。\n$announcement',
            },
          },
        },
      );
    } catch (e) {
      if (readAnnouncement == null) rethrow;
      throw StateError('${memberName ?? label} 无法以当前群公告开始 Codex turn，可在原群重试：$e');
    }
    final turnId = _requireTurnId(result, 'turn/start');
    debugPrint('[AliasAgent] external($label) turn 已开始：$turnId'
        '（thread=$threadId，model=${model ?? '(thread 默认)'}，'
        'effort=${effort ?? '(默认)'}）');
    return turnId;
  }

  /// 请求取消在途 turn（D9 的首选路径；等待 `interrupted` 收尾由调用方负责）。
  ///
  /// [timeout] 给出时中断 RPC 自身也有等待上界（取消路径传 `shutdown_timeout_ms`：
  /// 无响应的中断必须能落到"兜底杀进程"，不能无限等一个不回包的服务端）。
  Future<void> interruptTurn({
    required String threadId,
    required String turnId,
    Duration? timeout,
  }) async {
    await client.request(
      'turn/interrupt',
      params: {'threadId': threadId, 'turnId': turnId},
      timeout: timeout,
    );
    debugPrint('[AliasAgent] external($label) 已请求中断 turn=$turnId');
  }

  static String _requireThreadId(Map<String, dynamic> result, String method) {
    final thread = result['thread'];
    final id = thread is Map ? thread['id'] : result['threadId'];
    if (id is String && id.isNotEmpty) return id;
    throw AppServerException(
        '$method 的响应缺少非空 thread.id：$result');
  }

  static String _requireTurnId(Map<String, dynamic> result, String method) {
    final turn = result['turn'];
    final id = turn is Map ? turn['id'] : result['turnId'];
    if (id is String && id.isNotEmpty) return id;
    throw AppServerException('$method 的响应缺少非空 turn.id：$result');
  }
}
