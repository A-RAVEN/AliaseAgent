/// 通道协议版本（不是产品版本）：客户端可用 `core.ping` 核对。
const int kCoreProtocolVersion = 1;

/// 只绑回环地址（本机信任边界，无鉴权；见用户文档的已知限制）。
const String kCoreBindHost = '127.0.0.1';

/// 启动回显的 URL 形状（`<port>` 是**实际监听端口**的占位；端口来自 `--port` >
/// `core.port` > 具名默认，见 `lib/core/core_cli.dart`。文档守卫读它）。
const String kCoreUrlTemplate = 'http://$kCoreBindHost:<port>';

/// 启动命令（用户文档与 `--help` 同源，文档守卫读它）。
const String kCoreEntryCommand = 'dart run bin/alias_agent_core.dart';

/// 暴露的 JSON-RPC 方法名（注册表与文档守卫共用这一份清单）。
///
/// change `web-management-ui`：`_registerMethods` 里少一个实现就抛 `StateError`
/// （清单与实现必须一致）；文档守卫要求每个名字都出现在用户文档的 RPC 表里。
const List<String> kCoreRpcMethodNames = <String>[
  'core.ping',
  // 优雅停机（change `windows-desktop-shell` 2.2）：先回 `{ok:true}` 刷出，再停机。
  'core.shutdown',
  // 故障注入（change `core-health-watchdog` D7 / 5.1）：`core.debug_hooks=true` 时才
  // 真的阻塞主 isolate；默认关闭时返回可归因错误。门控在实现里（`_handleDebugStall`），
  // 所以本清单与 `_registerMethods` 始终一一对应（注册一致性守卫不为它开特例）。
  'debug.stall',
  'session.list',
  'session.imageCapability',
  'session.create',
  'session.delete',
  'session.rename',
  'session.switchTemplate',
  // 工作路径（change `custom-workspace`）：单聊原地切换（组用 `group.setWorkspace`）。
  'session.setWorkspace',
  'workspace.show',
  // 文件夹选择对话框的列目录（change `custom-workspace` 返工任务 12.2）：只列子目录，
  // 省略 `path` 时起点是应用主目录。单聊 / 群共用同一份浏览数据源。
  'workspace.listDirs',
  'message.query',
  'tool.detail',
  'context.detail',
  'agent.send',
  'send.status',
  'agent.cancel',
  'config.get',
  'config.save',
  // 用户资料（change `chat-bubbles-avatars`）：只写 `profile` 块，不进模型请求。
  'profile.save',
  'imageGeneration.setDefault',
  'provider.probe',
  'provider.probeFetch',
  'template.list',
  'scene.list',
  'scene.create',
  'prompt.search',
  'prompt.read',
  'prompt.save',
  'prompt.archive',
  'prompt.publish',
  'prompt.preview',
  'prompt.snapshot',
  'template.save',
  'template.patch',
  'template.derive',
  'template.delete',
  'attachment.upload',
  'attachment.read',
  'generatedImage.read',
  'reference.preview',
  // 群聊（change `agent-group-chat` §7；change `group-reactive-mode` 加 `group.update`
  // 与 `group.chain`；change `custom-workspace` 加 `group.setWorkspace`）：
  // 十一个方法，实现与清单必须一致。
  'group.create',
  'group.update',
  'group.chain',
  'group.task.get',
  'group.step.retry',
  'group.step.end',
  'group.list',
  'group.delete',
  'group.member.add',
  'group.member.remove',
  'group.member.update',
  'group.send',
  'group.view',
  'group.setWorkspace',
  // 外部 MCP 服务器状态（change `add-mcp-client`）：只读，未配置时返回空表。
  'mcp.status',
  // 浏览器按需截图（change `browser-headless-panel`）：请求-响应，应用内浮窗轮询。
  'browser.screenshot',
];

/// WebSocket 路径（与 web 客户端一致）。
const String kCoreWebSocketPath = '/ws';

const String kCoreService = 'alias-agent-headless-core';
