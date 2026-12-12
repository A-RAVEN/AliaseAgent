// 应用工具的**唯一执行入口**（change `add-external-harness-agent` 任务 14.1）。
//
// 内置 `Agent` 与外部 harness 的 MCP 桥共用这一份派发/后处理实现：桥只做
// 「身份 → 工具清单 / 调用」的转发，不复制任何工具执行分支。这样两边的结果文本、
// 截断标记、错误形状不会漂移。
//
// 依赖全部显式注入（sidecar / 句柄 / 超时 / spill 预算 / 图片能力 / 子运行回调），
// 不读界面状态；`load_skill` 的技能目录与 `mcp__*` 工具仍走进程级单例（与内置一致）。
import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'logging.dart';
import 'image_generation_tool.dart';
import 'generated_image_store.dart';
import 'mcp/mcp_manager.dart';
import 'mcp/mcp_tools.dart';
import 'prompt_library_tools.dart';
import 'search_text_assembly.dart';
import 'sidecar_bridge.dart';
import 'skills/skill_catalog_service.dart';
import 'tool_result_text.dart';
import 'workspace_write_lock.dart';

/// `spawn_subagent` 的执行回调（内置传给 Agent 的子运行服务；外部桥传给外部 runner）。
typedef AppToolSpawnSubagent = Future<Map<String, dynamic>> Function(
    Map<String, dynamic> input);

class AppToolExecutor {
  AppToolExecutor({
    required this.sidecar,
    required this.handle,
    required this.commandTimeoutMs,
    required this.commandMaxTimeoutMs,
    required this.spillPreviewChars,
    required this.acceptsImages,
    required this.model,
    this.workspaceWriteLockKey,
    this.promptContext,
    this.imageTool,
    this.imageScope,
    this.resolveImageCapability,
    this.spawnSubagent,
  });

  final (String, String?)? imageScope;
  final Future<bool> Function()? resolveImageCapability;
  final ImageGenerationTool? imageTool;
  final ISidecar sidecar;
  final PromptToolContext? promptContext;
  final String handle;
  final int commandTimeoutMs;
  final int commandMaxTimeoutMs;
  final int spillPreviewChars;
  final bool acceptsImages;
  final String model;

  /// 文件写工具的写锁键（同一工作区跨成员串行）；null = 取不到锁键时不排队。
  final String? Function()? workspaceWriteLockKey;

  /// `spawn_subagent` 的执行回调；null = 未接入子运行服务（显式失败，不假装执行）。
  final AppToolSpawnSubagent? spawnSubagent;

  /// 执行一个工具并返回**给模型看的**结果 Map（含 `content` 等展示字段）。
  ///
  /// [onWorker] 只影响六个同步只读工具的入口（并发段用 worker isolate）；其余工具
  /// 本来就有异步入口。
  Future<Map<String, dynamic>> execute(
    String name,
    Map<String, dynamic> input, {
    required bool onWorker,
    String? callId,
    Future<void>? cancellation,
  }) async {
    if (name == 'read_image') {
      final path = input['path'];
      if (path is! String || path.isEmpty) {
        return {'ok': false, 'error': 'read_image 需要图片路径或 attachment:ID'};
      }
      final enabled = await resolveImageCapability?.call() ?? acceptsImages;
      if (!enabled) {
        return {
          'ok': false,
          'error':
              'cannot read "$path" as an image: model "$model" does not declare image input (input_modalities)',
        };
      }
      if (path.startsWith('attachment:')) {
        final scope = imageScope;
        if (scope == null) return {'ok': false, 'error': '当前实例未启用附件读图'};
        try {
          final image = await GeneratedImageStore.current.readVisible(
            scope.$1,
            scope.$2,
            path.substring('attachment:'.length),
          );
          return {
            'ok': true,
            'content': '已读取图片 $path',
            'readImageBlock': {
              'type': 'image',
              'source': {
                'type': 'base64',
                'media_type': image['mediaType'],
                'data': image['base64'],
              },
            },
          };
        } on FormatException catch (e) {
          return {'ok': false, 'error': e.message};
        } on FileSystemException {
          return {'ok': false, 'error': '图片不存在或不可见'};
        }
      }
    }
    if (name == 'generate_image') {
      return await imageTool?.execute(input,callId) ?? {'ok':false,'error':'当前实例未启用生图工具'};
    }
    if (name == promptLookupTool || name == promptDraftTool) {
      try {
        final context = promptContext;
        if (context == null) throw StateError('当前实例未绑定资料工具上下文');
        final result = await context.call(name, input);
        return {'ok': true, 'content': jsonEncode(result)};
      } catch (e) {
        return {'ok': false, 'error': e.toString()};
      }
    }
    final resultJson = await _dispatch(name, input,
        onWorker: onWorker, cancellation: cancellation);
    return _postProcess(name, input, resultJson);
  }

  Future<String> _dispatch(
    String name,
    Map<String, dynamic> input, {
    required bool onWorker,
    Future<void>? cancellation,
  }) async {
    // MCP 工具（change `add-mcp-client` design D4/D9）：命中 `mcp__` 前缀就交给
    // manager，**在 switch 之前**分流。未连上 / 不存在 / 已移除都由 manager 给出
    // 可归因失败文案，绝不落到下面 `default` 的通用 `Unknown tool`。
    if (name.startsWith(kMcpToolNamePrefix)) {
      return jsonEncode(await McpManager.instance.callTool(name, input));
    }

    final path = (input['path'] as String?) ?? '';

    String resultJson;
    switch (name) {
      case 'read_file':
        final readReq = <String, dynamic>{'path': path};
        final offset = input['offset'];
        final limit = input['limit'];
        if (offset is int) readReq['offset'] = offset;
        if (limit is int) readReq['limit'] = limit;
        final requestJson = jsonEncode(readReq);
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('read_file', handle, requestJson)
            : sidecar.readFile(handle, requestJson);
      case 'write_file':
        // D6：同一工作区跨成员的文件写经写锁串行（读不取锁；run_command 不取锁）。
        resultJson = await _writeOnWorker(name,
            {'path': path, 'content': input['content'] ?? ''}, cancellation);
      case 'edit_file':
        final edits = input['edits'];
        if (edits is! List || edits.isEmpty) {
          resultJson =
              '{"ok":false,"error":"edits must contain at least one replacement"}';
        } else {
          resultJson = await _writeOnWorker(name,
              {'path': path, 'edits': edits}, cancellation);
        }
      case 'list_dir':
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('list_dir', handle, path)
            : sidecar.listDir(handle, path);
      case 'glob_file':
        final requestJson = jsonEncode({
          'pattern': input['pattern'] ?? '',
          'max_results': input['max_results'] ?? 200,
        });
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('glob_file', handle, requestJson)
            : sidecar.globFile(handle, requestJson);
      case 'grep_file':
        final requestJson = jsonEncode({
          'pattern': input['pattern'] ?? '',
          'glob': input['glob'] ?? '',
          'ignore_case': input['ignore_case'] ?? false,
          'max_results': input['max_results'] ?? 100,
        });
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('grep_file', handle, requestJson)
            : sidecar.grepFile(handle, requestJson);
      case 'web_search':
        final request = jsonEncode({
          'query': input['query'] ?? '',
          'providers': input['providers'] ?? <String>[],
          'depth': input['depth'] ?? 'basic',
          'max_results': input['max_results'] ?? 5,
        });
        resultJson = await sidecar.webSearch(handle, request);
      case 'web_fetch':
        // `preview_chars` 与 `run_command` 同形态随请求传下去（C++ 侧按它决定
        // 头尾各留多少字符；缺省回落是 `spill::kDefaultPreviewChars`）。
        final request = jsonEncode({
          'url': input['url'] ?? '',
          'preview_chars': spillPreviewChars,
        });
        resultJson = await sidecar.webFetch(handle, request);
      case 'browser_navigate':
        resultJson = await sidecar.browserNavigate(
            handle, jsonEncode({'url': input['url'] ?? ''}));
      case 'browser_click':
        resultJson = await sidecar.browserClick(
            handle, jsonEncode({'selector': input['selector'] ?? ''}));
      case 'browser_type':
        resultJson = await sidecar.browserType(handle, jsonEncode({
          'selector': input['selector'] ?? '',
          'text': input['text'] ?? '',
        }));
      case 'browser_snapshot':
        resultJson = await sidecar.browserSnapshot(handle, jsonEncode({}));
      case 'run_command':
        final request = <String, dynamic>{
          'command': input['command'] ?? '',
        };
        if (input['workdir'] is String &&
            (input['workdir'] as String).isNotEmpty) {
          request['workdir'] = input['workdir'];
        }
        request['timeout_ms'] = (input['timeout_ms'] as int?) ?? commandTimeoutMs;
        request['max_timeout_ms'] = commandMaxTimeoutMs;
        request['preview_chars'] = spillPreviewChars;
        resultJson = await sidecar.runCommand(handle, jsonEncode(request));
      case 'read_spill':
        final requestJson = jsonEncode({
          'ref': input['ref'] ?? '',
          if (input['offset'] is int) 'offset': input['offset'],
          if (input['limit'] is int) 'limit': input['limit'],
          'preview_chars': spillPreviewChars,
        });
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('read_spill', handle, requestJson)
            : sidecar.readSpill(handle, requestJson);
      case 'load_skill':
        // 第一道闸（change `add-skill-mechanism` design D6）：技能名必须在本进程的
        // **生效技能集合**里。目录存在但校验失败的技能也在这里被挡下 —— 它的正文
        // 不许交给模型。不在集合时不触 FFI，直接给带原因的 `ok:false`。
        final skillName = (input['skill'] as String?) ?? '';
        final skillService = SkillCatalogService.instance;
        if (!skillService.isActive(skillName)) {
          final failureReason = skillService.failureReasonFor(skillName);
          final reason = failureReason != null
              ? '校验失败：$failureReason'
              : '不在技能目录的生效集合里（当前生效技能：'
                  '${skillService.activeSkillNames.isEmpty ? '无' : skillService.activeSkillNames.join('、')}）';
          resultJson = jsonEncode(<String, dynamic>{
            'ok': false,
            'error': '技能 "$skillName" 未生效：$reason',
          });
        } else {
          final request = <String, dynamic>{'skill': skillName};
          final file = input['file'];
          if (file is String && file.isNotEmpty) request['file'] = file;
          // `preview_chars` 与 `web_fetch` 同形透传（C++ 侧缺省回落
          // `spill::kDefaultPreviewChars`；执行侧不读配置文件）。
          request['preview_chars'] = spillPreviewChars;
          resultJson = await sidecar.loadSkill(handle, jsonEncode(request));
        }
      case 'get_current_time':
        final now = DateTime.now();
        final dt = now.toIso8601String();
        final date =
            '${now.year}-${now.month.toString().padLeft(2, '0')}-${now.day.toString().padLeft(2, '0')}';
        final time =
            '${now.hour.toString().padLeft(2, '0')}:${now.minute.toString().padLeft(2, '0')}:${now.second.toString().padLeft(2, '0')}';
        final tz = now.timeZoneOffset;
        final tzStr =
            '${tz.isNegative ? '-' : '+'}${tz.inHours.abs().toString().padLeft(2, '0')}:${tz.inMinutes.abs().remainder(60).toString().padLeft(2, '0')}';
        resultJson = jsonEncode({
          'ok': true,
          'datetime': dt,
          'date': date,
          'time': time,
          'timezone': tzStr,
          'content': 'Current time: $date $time $tzStr',
        });
      case 'read_image':
        final requestJson = jsonEncode({'path': path});
        resultJson = onWorker
            ? await sidecar.callToolOnWorker('read_image', handle, requestJson)
            : sidecar.readImage(handle, requestJson);
      case 'spawn_subagent':
        final runner = spawnSubagent;
        if (runner == null) {
          resultJson = jsonEncode({
            'ok': false,
            'error': 'spawn_subagent 未接入子运行服务：拒绝假装执行',
          });
        } else {
          final subResult = await runner(input);
          resultJson = jsonEncode(subResult);
        }
      default:
        resultJson = '{"ok":false,"error":"Unknown tool: $name"}';
    }
    return resultJson;
  }

  /// 在**工作区写锁**内执行一个文件写工具（D6：读并行、写串行）。
  ///
  /// 只有 `write_file` / `edit_file` 走这里；`run_command` 不取锁（已知限制）。
  Future<String> _writeOnWorker(String tool, Map<String, dynamic> input,
      Future<void>? cancellation) async {
    final bridge = sidecar;
    if (bridge is SidecarBridge) {
      return bridge.callFileWriteOnWorker(tool, handle, input,
          cancellation: cancellation);
    }
    final key = workspaceWriteLockKey?.call();
    Future<String> action() async => tool == 'edit_file'
        ? bridge.editFile(handle, jsonEncode(input))
        : bridge.writeFile(handle, jsonEncode(input));
    return key == null ? action() : WorkspaceWriteLock.run(key, action);
  }

  /// 结果后处理：解析 sidecar 返回的 JSON，并按工具补上给模型看的展示文本。
  ///
  /// 解析失败时错误文本必须带工具名与实际异常（design D5：不得用不含原因的通用
  /// 文案顶替）。
  Map<String, dynamic> _postProcess(
    String? name,
    Map<String, dynamic> input,
    String resultJson,
  ) {
    final path = (input['path'] as String?) ?? '';
    try {
      final parsed = jsonDecode(resultJson) as Map<String, dynamic>;
      if (name == 'web_search') {
        parsed['content'] = _formatSearchResultForDisplay(name!, parsed);
      } else if (name == 'web_fetch') {
        // 正文由 C++ 侧 spill 形状决定，这里只负责外壳拼装（标题 / 网址 / 引用行）。
        parsed['content'] = _composeWebFetchResultText(parsed);
      } else if (name == 'browser_navigate' ||
          name == 'browser_click' ||
          name == 'browser_type' ||
          name == 'browser_snapshot') {
        final snap = (parsed['snapshot'] as String?) ?? '';
        final url = (parsed['url'] as String?) ?? '';
        final title = (parsed['title'] as String?) ?? '';
        // 用户接管 divergence 已随 change browser-headless-panel 退役（headless 无窗口、
        // 用户不上手）：worker 不再发 `divergent`/`note`，这里也不再读那两个字段。
        final sb = StringBuffer();
        if (title.isNotEmpty) sb.writeln(title);
        if (url.isNotEmpty) sb.writeln(url);
        sb.write(snap);
        parsed['content'] = sb.toString().trim().isEmpty
            ? '(no page text captured)'
            : sb.toString().trim();
      } else if (name == 'run_command') {
        parsed['content'] = composeCommandResultText(parsed);
      } else if (name == 'write_file') {
        final bytes = parsed['bytes_written'] as int? ?? 0;
        final created = parsed['created'] as bool? ?? false;
        final p = (parsed['path'] as String?) ?? path;
        parsed['content'] =
            created ? 'Created $p ($bytes bytes)' : 'Wrote $p ($bytes bytes)';
      } else if (name == 'edit_file') {
        final reps = parsed['replacements'] as int? ?? 0;
        final matchedWith = parsed['matched_with'] as String?;
        var content = 'Edited $path ($reps replacement${reps == 1 ? '' : 's'})';
        if (matchedWith != null) content += ' — matched with $matchedWith';
        final hunks = parsed['hunks'];
        if (parsed['ok'] == true && hunks is List) {
          content += editLineSuffix(hunks);
        }
        parsed['content'] = content;
      } else if (name == 'glob_file') {
        final maxResults = (input['max_results'] as int?) ?? 200;
        final paths = parsed['paths'] as List? ?? [];
        final truncated = parsed['truncated'] == true;
        final sb = StringBuffer();
        for (final p in paths.take(maxResults)) {
          sb.writeln(p);
        }
        if (truncated) {
          sb.writeln('... (truncated: only the first $maxResults entries are shown; '
              'to get more, call glob_file again with max_results=${maxResults * 2})');
        }
        parsed['content'] = sb.toString().trim().isEmpty
            ? '(no files matched)'
            : sb.toString().trim();
      } else if (name == 'grep_file') {
        final maxResults = (input['max_results'] as int?) ?? 100;
        final matches = parsed['matches'] as List? ?? [];
        final truncated = parsed['truncated'] == true;
        final sb = StringBuffer();
        for (final m in matches.take(maxResults)) {
          final mm = m is Map<String, dynamic> ? m : <String, dynamic>{};
          final p = mm['path'] ?? '?';
          final l = mm['line'];
          final t = (mm['text'] ?? '').toString().trimRight();
          sb.writeln('$p:${l ?? '?'}: $t');
        }
        if (truncated) {
          sb.writeln('... (truncated: only the first $maxResults matches are shown; '
              'to get more, call grep_file again with max_results=${maxResults * 2}, '
              'or narrow the pattern/glob)');
        }
        parsed['content'] = sb.toString().trim().isEmpty
            ? '(no matches)'
            : sb.toString().trim();
      } else if (name == 'read_spill') {
        parsed['content'] = (parsed['text'] as String?) ?? '';
      } else if (name == 'load_skill' && parsed['ok'] == true) {
        parsed['content'] = _composeSkillResultText(parsed, input);
      }
      return parsed;
    } catch (e) {
      debugPrint('[AliasAgent] _executeTool parse error: $e');
      return {
        'ok': false,
        'error': '${name ?? 'unknown'}: 工具结果解析失败：$e',
      };
    }
  }

  String _formatSearchResultForDisplay(
      String toolName, Map<String, dynamic> result) {
    if (result['ok'] != true) {
      final error = (result['error'] as String?) ?? 'Unknown error';
      return error.length > 200 ? '${error.substring(0, 200)}...' : error;
    }
    if (toolName == 'web_search') {
      return assembleSearchText(result, budget: kToolResultElisionThreshold);
    }
    return '';
  }

  /// `web_fetch` 的**模型可见正文**：第一行标题（为空用网址）、第二行网址、正文
  /// （C++ 侧 spill 形状后的内联文本），落了盘时最后一行是 spill 引用行。
  String _composeWebFetchResultText(Map<String, dynamic> result) {
    final body = (result['content'] as String?) ?? '';
    final title = (result['title'] as String?) ?? '';
    final url = (result['url'] as String?) ?? '';

    final sb = StringBuffer();
    final firstLine = title.isNotEmpty ? title : url;
    if (firstLine.isNotEmpty) sb.writeln(firstLine);
    if (url.isNotEmpty) sb.writeln(url);
    if (body.isEmpty) {
      sb.write('(fetched empty page)');
      return sb.toString().trimRight();
    }
    sb.write(body);

    final spill = result['spill'];
    if (spill is Map) {
      final env = spill['content'];
      if (env is Map) {
        final ref = (env['ref'] as String?) ?? '';
        if (ref.isNotEmpty) {
          final total = env['total_bytes'] ?? 0;
          final omitted = env['omitted_bytes'] ?? 0;
          sb.writeln();
          sb.write('$kSpillRefsMarker content=$ref ($total bytes, $omitted omitted) — '
              'read any byte range back with read_spill(ref, offset, limit)]');
        }
      }
    }
    return sb.toString().trimRight();
  }

  /// `load_skill` 的**模型可见正文**：首行 `skill "<name>"`，正文是 spill 形状后的
  /// 文本，落了盘时最后一行是 spill 引用说明。
  String _composeSkillResultText(
      Map<String, dynamic> result, Map<String, dynamic> input) {
    final skill = (input['skill'] as String?) ?? '';
    final file = (input['file'] as String?) ?? '';
    final sb = StringBuffer();
    sb.write(file.isEmpty
        ? 'skill "$skill"'
        : 'skill "$skill" (file: $file)');
    final body = (result['content'] as String?) ?? '';
    if (body.isNotEmpty) {
      sb.write('\n');
      sb.write(body);
    }

    final spill = result['spill'];
    if (spill is Map) {
      final env = spill['skill'];
      if (env is Map) {
        final ref = (env['ref'] as String?) ?? '';
        if (ref.isNotEmpty) {
          final total = env['total_bytes'] ?? 0;
          final omitted = env['omitted_bytes'] ?? 0;
          sb.write('\n');
          sb.write('$kSpillRefsMarker skill=$ref ($total bytes, $omitted omitted) — '
              'read any byte range back with read_spill(ref, offset, limit)]');
        }
      }
    }
    return sb.toString().trimRight();
  }
}
