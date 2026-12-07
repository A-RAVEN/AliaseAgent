import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import '../models/agent_type_config.dart';
import 'config_service.dart';
import 'generated_image_store.dart';
import 'image_budget.dart';
import 'message_repository.dart';

typedef ImageEndpoint = ({String provider, String model, Uri url, String key});

class ImageGenerationTool {
  ImageGenerationTool({
    required this.session,
    required this.owner,
    required this.resolve,
    required this.userRequest,
    required this.store,
    required this.timeout,
    this.requiresRound = false,
  });
  final String session;
  final String? owner;
  final ImageEndpoint Function() resolve;
  final Future<String> Function() userRequest;
  final GeneratedImageStore store;
  final Duration timeout;
  final bool requiresRound;
  String? _boundUser;
  void endRound() {
    _boundUser = null;
  }

  Future<void> beginRound([String? userId]) async {
    final epoch = _epoch;
    final resolved = userId ?? await userRequest();
    if (epoch == _epoch) _boundUser = resolved;
  }

  final _clients = <HttpClient>{};
  int _epoch = 0;
  void cancel() {
    _epoch++;
    endRound();
    for (final client in _clients) {
      client.close(force: true);
    }
  }

  factory ImageGenerationTool.forAgent(
    String session,
    String? owner,
    AgentTypeConfig template,
    MessageRepository messages, {
    String? configPath,
  }) => ImageGenerationTool(
    session: session,
    owner: owner,
    store: GeneratedImageStore.current,
    requiresRound: true,
    timeout: Duration(milliseconds: template.commandMaxTimeoutMs),
    resolve: () {
      final app = ConfigService.load(configPath: configPath).config;
      if (app == null) throw StateError('Provider 配置不可用');
      final target = app.resolveImageTarget(template.imageGenerationModel);
      return (
        provider: target.providerName,
        model: target.model,
        url: Uri.parse('${target.provider.baseUrl}/v1/images/generations'),
        key: target.provider.apiKey,
      );
    },
    userRequest: () async {
      final rows = await messages.queryBySession(session);
      for (final row in rows.reversed) {
        if (row.role == 'user' &&
            row.author == null &&
            row.visibility == 'public') {
          return row.id;
        }
      }
      return '';
    },
  );

  // Capture selection before waiting for a previous image. A persisted replay
  // can still return its saved result even if the old provider was removed.
  ImageEndpoint Function() _freezeSelection() {
    try {
      final selected = resolve();
      return () => selected;
    } on StateError catch (error) {
      return () => throw error;
    }
  }

  Future<Map<String, dynamic>> execute(
    Map<String, dynamic> args,
    String? call,
  ) async {
    final prompt = args['prompt'];
    if (prompt is! String ||
        prompt.trim().isEmpty ||
        args.length != 1 ||
        call == null ||
        call.isEmpty) {
      return {'ok': false, 'error': '生图需要有效调用 ID 和非空 prompt'};
    }
    final epoch = _epoch;
    try {
      final frozen = _freezeSelection();
      final request = _boundUser ?? (requiresRound ? '' : await userRequest());
      if (request.isEmpty) throw StateError('生图需要所属用户消息');
      if (epoch != _epoch) return {'ok': false, 'error': '生图已取消'};
      late final target = frozen();
      return await store.submit(
        session: session,
        owner: owner,
        request: request,
        call: call,
        target: () {
          if (epoch != _epoch) throw StateError('生图已取消');
          return {'provider': target.provider, 'model': target.model};
        },
        generate: (attachmentId) async {
          final client = HttpClient()..connectionTimeout = timeout;
          _clients.add(client);
          try {
            return await _generate(
              client,
              target,
              prompt,
              attachmentId,
            ).timeout(timeout);
          } on FormatException catch (e) {
            return {
              'ok': false,
              'error':
                  '${target.provider}/${target.model}：${e.message}；网关已响应，可能已计费，请勿自动重新生成。',
            };
          } on _ImageStageError catch (e) {
            return {
              'ok': false,
              'error': '${target.provider}/${target.model}：${e.message}',
            };
          } catch (_) {
            return {
              ...GeneratedImageStore.unknownResult,
              'error':
                  '${target.provider}/${target.model}：${GeneratedImageStore.unknownResult["error"]}',
            };
          } finally {
            client.close(force: true);
            _clients.remove(client);
          }
        },
      );
    } on FileSystemException {
      return {'ok': false, 'error': '无法保存生图调用状态，请检查数据目录'};
    } on StateError catch (e) {
      return {'ok': false, 'error': e.message};
    }
  }

  Future<Map<String, dynamic>> _generate(
    HttpClient client,
    ImageEndpoint target,
    String prompt,
    String attachmentId,
  ) async {
    final req = await client.postUrl(target.url);
    req.followRedirects = false;
    req.headers.contentType = ContentType.json;
    if (target.key.isNotEmpty) {
      req.headers.set(HttpHeaders.authorizationHeader, 'Bearer ${target.key}');
    }
    req.write(jsonEncode({'model': target.model, 'prompt': prompt, 'n': 1}));
    final response = await req.close();
    if (response.statusCode >= 500 || response.statusCode == 408) {
      return GeneratedImageStore.unknownResult;
    }
    if (response.statusCode < 200 || response.statusCode >= 300) {
      throw _ImageStageError('生图请求被拒绝（HTTP ${response.statusCode}）');
    }
    // Bound the whole JSON response before allocating the decoded image.
    final raw = await _read(response, kMaxImageBytes * 2);
    dynamic payload;
    try {
      payload = jsonDecode(utf8.decode(raw));
    } on FormatException {
      throw const FormatException('生图响应不是有效 JSON');
    }
    final data = payload is Map ? payload['data'] : null;
    if (data is! List || data.isEmpty || data.first is! Map) {
      throw const FormatException('生图响应缺少图片');
    }
    final item = data.first as Map;
    final Uint8List bytes;
    if (item['b64_json'] is String) {
      try {
        bytes = base64Decode(item['b64_json'] as String);
      } on FormatException {
        throw const FormatException('图片编码损坏');
      }
    } else if (item['url'] is String) {
      try {
        bytes = await _download(client, target.url, item['url'] as String);
      } on FormatException {
        throw const FormatException('图片地址或内容无效');
      } on IOException {
        throw _ImageStageError('图片下载失败；网关已响应，可能已计费，请勿自动重新生成。');
      }
    } else {
      throw const FormatException('生图响应缺少图片内容');
    }
    try {
      final result = {
        ...store.save(session, owner, bytes, reservedId: attachmentId),
        'provider': target.provider,
        'model': target.model,
      };
      return {'ok': true, ...result, 'content': jsonEncode(result)};
    } on FileSystemException {
      throw _ImageStageError('图片保存失败；网关已响应，可能已计费，请勿自动重新生成。');
    }
  }

  Future<Uint8List> _download(HttpClient client, Uri origin, String url) async {
    var uri = origin.resolve(url);
    final seen = <Uri>{};
    while (seen.add(uri)) {
      if (uri.userInfo.isNotEmpty ||
          uri.host.isEmpty ||
          (uri.scheme != 'https' &&
              !(uri.scheme == 'http' && uri.origin == origin.origin))) {
        throw const FormatException('不允许的图片地址');
      }
      final req = await client.getUrl(uri);
      req.followRedirects = false;
      if (seen.length > req.maxRedirects + 1) {
        throw const FormatException('图片重定向过多');
      }
      final response = await req.close();
      if (response.isRedirect) {
        final location = response.headers.value(HttpHeaders.locationHeader);
        if (location == null) throw const FormatException('图片重定向无目标');
        uri = uri.resolve(location);
        continue;
      }
      if (response.statusCode != 200) {
        throw _ImageStageError(
          '图片下载失败（HTTP ${response.statusCode}）；网关已响应，可能已计费，请勿自动重新生成。',
        );
      }
      return _read(response, kMaxImageBytes);
    }
    throw const FormatException('图片重定向循环');
  }

  Future<Uint8List> _read(HttpClientResponse response, int limit) async {
    final buffer = BytesBuilder(copy: false);
    if (response.contentLength > limit) throw const FormatException('图片响应过大');
    await for (final chunk in response) {
      if (buffer.length + chunk.length > limit) {
        throw const FormatException('图片响应过大');
      }
      buffer.add(chunk);
    }
    return buffer.takeBytes();
  }
}

class _ImageStageError implements Exception {
  _ImageStageError(this.message);
  final String message;
}
