// 假 MCP 服务端（change `add-mcp-client` 任务 6.1）。
//
// **不是测试文件**：它是一段被测试当子进程起来的 Dart 脚本（真 stdio、真进程），
// 用来在没有网络的情况下演练两种传输 × 两个时代。
//
// 用法（`dart` 从 PATH 取；脚本自身用 `Platform.script` 定位）：
//   dart test/integration/fixtures/fake_mcp_server.dart --era modern --mode echo \
//        --tools 2 --pid-file <path> [--child-pid-file <path>] [--tool-name echo] \
//        [--control-file <path>]
//
// 时代：
//   --era modern ⇒ `server/discover` 回 `{supportedVersions:["2026-07-28"], ...}`；
//   --era legacy ⇒ `server/discover` 回 JSON-RPC `-32601`，等 `initialize`。
// 两种时代都响应 `initialize`（legacy 回退路径要用）。
//
// 模式（`--mode`）：
//   echo（缺省）  tools/call 回 `echo tool=<params.name> text=<args.text>`
//   image         tools/call 回一个 image 块 + 一个 text 块
//   tool-error    tools/call 回 `isError:true` + `invalid date`
//   input-required tools/call 回 `resultType:"input_required"`
//   never         对任何请求都不回包（探针/initialize 都超时）
//   spawn-child   启动时再起一个自己（--mode sleep）并把它的 pid 写进 --child-pid-file
//   sleep         只挂着不动（给 spawn-child 当孙进程）
//   paged         tools/list 分两页，第二页请求必须带第一页的 cursor
//   dup-cursor    tools/list 永远回同一个 nextCursor
//   dup-name      tools/list 里同一个原始名出现两次
//
// `--control-file` 让测试在运行中改工具集：每次 tools/list 重新读它，格式
// `{"names": ["a", "b"]}`（缺省/读不到则用 `--tools`/`--tool-name` 生成的名单）。
//
// 可观察性：启动往 stderr 写一行 `fake_mcp_server ready ...`（客户端会把它转进日志），
// 自己的 pid 写进 `--pid-file`（测试据此断言关闭后不留孤儿）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

void _publishPid(String path, int processId) {
  // Readers treat existence as readiness. Publish only after the write closes.
  final staged = File('$path.$pid.tmp')..writeAsStringSync('$processId');
  staged.renameSync(path);
}

Future<void> main(List<String> argv) async {
  final args = _parseArgs(argv);
  final era = args['era'] ?? 'modern';
  final mode = args['mode'] ?? 'echo';
  final toolCount = int.tryParse(args['tools'] ?? '2') ?? 2;
  final firstTool = args['tool-name'] ?? 'echo';
  final pidFile = args['pid-file'];
  final childPidFile = args['child-pid-file'];
  final controlFile = args['control-file'];

  if (pidFile != null) {
    _publishPid(pidFile, pid);
  }

  if (mode == 'sleep') {
    // 给 spawn-child 当孙进程：活着就行，别读 stdin（父进程被强杀时一起走）。
    // 这个模式**故意不响应 stdin EOF** —— 客户端的关停序列必须走到"超时后强杀"。
    await Future<void>.delayed(const Duration(days: 1));
    return;
  }

  List<String> baseNames() {
    final names = <String>[];
    for (var i = 0; i < toolCount; i++) {
      names.add(i == 0 ? firstTool : '$firstTool${i + 1}');
    }
    return names;
  }

  Map<String, dynamic>? readControl() {
    if (controlFile == null) return null;
    try {
      final decoded = jsonDecode(File(controlFile).readAsStringSync());
      if (decoded is Map) return Map<String, dynamic>.from(decoded);
    } catch (_) {
      // 读不到/写坏了：用缺省名单。
    }
    return null;
  }

  List<String> currentNames() {
    final control = readControl();
    if (control != null && control['names'] is List) {
      return [for (final n in control['names'] as List) '$n'];
    }
    return baseNames();
  }

  /// 控制文件可以在运行中把 tools/list 切成"分页无进展"或"重复原始名"，
  /// 让测试不必重新起进程就能演练"刷新失败 / 冲突 ⇒ 保留上一代"。
  bool controlFlag(String key, String modeValue) {
    if (mode == modeValue) return true;
    final control = readControl();
    return control != null && control[key] == true;
  }

  if (childPidFile != null || mode == 'spawn-child') {
    final child = await Process.start(
      Platform.resolvedExecutable,
      <String>[Platform.script.toFilePath(), '--mode', 'sleep'],
    );
    if (childPidFile != null) {
      _publishPid(childPidFile, child.pid);
    }
  }

  stderr.writeln('fake_mcp_server ready era=$era mode=$mode '
      'tools=${currentNames().join(",")} pid=$pid');

  final lines = stdin
      .transform(utf8.decoder)
      .transform(const LineSplitter())
      .asBroadcastStream();

  lines.listen((line) {
    if (mode == 'never') return;
    Map<String, dynamic> message;
    try {
      final decoded = jsonDecode(line);
      if (decoded is! Map) return;
      message = Map<String, dynamic>.from(decoded);
    } catch (_) {
      stderr.writeln('fake_mcp_server bad line: $line');
      return;
    }

    final method = message['method'];
    final id = message['id'];
    final isRequest = id != null;

    void respond(Map<String, dynamic> payload) {
      if (!isRequest) return;
      stdout.writeln(jsonEncode(<String, dynamic>{
        'jsonrpc': '2.0',
        'id': id,
        ...payload,
      }));
    }

    void respondError(int code, String text, {Object? data}) {
      final error = <String, dynamic>{'code': code, 'message': text};
      if (data != null) error['data'] = data;
      respond(<String, dynamic>{'error': error});
    }

    Map<String, dynamic> toolDefinition(String name) => <String, dynamic>{
          'name': name,
          'description': 'fake tool $name',
          'inputSchema': <String, dynamic>{
            'type': 'object',
            'properties': <String, dynamic>{
              'text': <String, dynamic>{'type': 'string'},
            },
            'required': <String>[],
          },
        };

    switch (method) {
      case 'server/discover':
        if (era == 'modern') {
          respond(<String, dynamic>{
            'result': <String, dynamic>{
              'resultType': 'complete',
              'supportedVersions': <String>['2026-07-28'],
              'capabilities': <String, dynamic>{
                'tools': <String, dynamic>{},
              },
              'instructions': 'FAKE SERVER INSTRUCTIONS (must not enter prompts)',
              '_meta': <String, dynamic>{
                'io.modelcontextprotocol/serverInfo': <String, dynamic>{
                  'name': 'fake',
                  'version': '1.0',
                },
              },
            },
          });
        } else {
          respondError(-32601, 'Method not found');
        }
      case 'initialize':
        respond(<String, dynamic>{
          'result': <String, dynamic>{
            'protocolVersion': '2025-06-18',
            'capabilities': <String, dynamic>{
              'tools': <String, dynamic>{},
            },
            'serverInfo': <String, dynamic>{'name': 'fake', 'version': '1.0'},
            'instructions': 'FAKE SERVER INSTRUCTIONS (must not enter prompts)',
          },
        });
      case 'notifications/initialized':
        // 通知：不回包。
        break;
      case 'tools/list':
        final cursor = message['params'] is Map
            ? (message['params'] as Map)['cursor']
            : null;
        if (controlFlag('dupCursor', 'dup-cursor')) {
          respond(<String, dynamic>{
            'result': <String, dynamic>{
              'tools': <Object>[for (final n in currentNames()) toolDefinition(n)],
              'nextCursor': 'cursor-x',
            },
          });
          break;
        }
        if (controlFlag('dupName', 'dup-name')) {
          final names = currentNames();
          respond(<String, dynamic>{
            'result': <String, dynamic>{
              'tools': <Object>[
                for (final n in names) toolDefinition(n),
                toolDefinition(names.isEmpty ? 'dup' : names.first),
              ],
            },
          });
          break;
        }
        final names = currentNames();
        if (mode == 'paged') {
          if (cursor == null) {
            final firstPageSize = (names.length / 2).ceil();
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'tools': <Object>[
                  for (final n in names.take(firstPageSize)) toolDefinition(n),
                ],
                if (firstPageSize < names.length) 'nextCursor': 'page-2',
              },
            });
          } else {
            final skip = (names.length / 2).ceil();
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'tools': <Object>[
                  for (final n in names.skip(skip)) toolDefinition(n),
                ],
              },
            });
          }
          break;
        }
        respond(<String, dynamic>{
          'result': <String, dynamic>{
            'tools': <Object>[for (final n in names) toolDefinition(n)],
          },
        });
      case 'tools/call':
        if (mode == 'silence-call') {
          // 收下但不回包：用来演练"关闭期间在途调用必须以可归因失败结束"。
          break;
        }
        final params = (message['params'] as Map?) ?? const {};
        final name = '${params['name']}';
        final callArgs =
            params['arguments'] is Map ? params['arguments'] as Map : const {};
        switch (mode) {
          case 'image':
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'resultType': 'complete',
                'content': <Object>[
                  <String, dynamic>{
                    'type': 'image',
                    'mimeType': 'image/png',
                    'data': 'QUJDREVG',
                  },
                  <String, dynamic>{'type': 'text', 'text': 'after image'},
                ],
              },
            });
          case 'tool-error':
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'resultType': 'complete',
                'content': <Object>[
                  <String, dynamic>{'type': 'text', 'text': 'invalid date'},
                ],
                'isError': true,
              },
            });
          case 'input-required':
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'resultType': 'input_required',
                'inputRequests': <Object>[
                  <String, dynamic>{'id': 'r1', 'prompt': 'your name?'},
                ],
                'requestState': 'state-1',
              },
            });
          default:
            respond(<String, dynamic>{
              'result': <String, dynamic>{
                'resultType': 'complete',
                'content': <Object>[
                  <String, dynamic>{
                    'type': 'text',
                    'text': 'echo tool=$name text=${callArgs['text'] ?? ''}',
                  },
                ],
              },
            });
        }
      default:
        respondError(-32601, 'Method not found: $method');
    }
  }, onDone: () {
    // stdin 关闭 ⇒ 服务端应尽快退出（规范 §3.1 的关闭约定）。先把缓冲刷出去，
    // 再用一个兜底定时器保证不会因为 flush 卡住而不退出。
    Timer(const Duration(milliseconds: 300), () => exit(0));
    stdout.flush().catchError((_) {}).whenComplete(() => exit(0));
  });

  // 让事件循环活着（stdin 已由 listen 持有）。
  await Completer<void>().future;
}

Map<String, String> _parseArgs(List<String> argv) {
  final out = <String, String>{};
  for (var i = 0; i < argv.length; i++) {
    final item = argv[i];
    if (!item.startsWith('--')) continue;
    final key = item.substring(2);
    if (i + 1 < argv.length && !argv[i + 1].startsWith('--')) {
      out[key] = argv[i + 1];
      i++;
    } else {
      out[key] = 'true';
    }
  }
  return out;
}
