import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../services/local_resource_response.dart';
import 'headless_core.dart';

const _maxChunkBytes = 64 * 1024;
const _maxChunkBase64 = ((_maxChunkBytes + 2) ~/ 3) * 4;
const _maxMetadataBytes = 16 * 1024;
const _maxUploadBytes = 32 * 1024 * 1024;
const _maxInputBytes = 2 * _maxUploadBytes;
const _maxDownloadBytes = 64 * 1024 * 1024;
const _maxResources = 16;
const _chunkWindow = 2;
const _creditTimeout = Duration(seconds: 5);

typedef ResourceFrameSender =
    Future<bool> Function(
      Map<String, Object> frame, {
      void Function()? beforeWrite,
    });

/// Private resource routing on the inherited core pipe. IDs are unrelated to WS.
class CorePipeResources {
  CorePipeResources(this.core, {required this.send, required this.discard});

  final HeadlessCore core;
  final ResourceFrameSender send;
  final void Function(int) discard;
  final _requests = <int, _Request>{};
  int _lastId = 0;
  int _inputBytes = 0;
  int _executing = 0;
  int _outputBytes = 0;

  void receive(Map frame, String line) {
    final id = frame['rid'];
    if (id is! int || id <= 0) {
      throw const FormatException('Invalid core pipe resource ID');
    }
    if (frame['kind'] == 'resource.open') {
      if (id <= _lastId || utf8.encode(line).length > _maxMetadataBytes) {
        throw const FormatException('Invalid core pipe resource open');
      }
      _lastId = id;
      _open(id, frame);
      return;
    }
    final request = _requests[id];
    if (request == null) {
      // A control or data frame may cross cancellation.
      if (id <= _lastId) return;
      throw const FormatException('Unknown core pipe resource ID');
    }
    switch (frame['kind']) {
      case 'resource.requestChunk':
        _chunk(request, frame['data']);
      case 'resource.requestEnd':
        if (request.ended) {
          _reject(request, 'badRequest');
          return;
        }
        request.ended = true;
        final bytes = request.body.takeBytes();
        _executing++;
        unawaited(
          _serve(request, bytes).whenComplete(() {
            _executing--;
            _inputBytes -= bytes.length;
          }),
        );
      case 'resource.credit':
        final chunks = frame['chunks'];
        if (!request.ended ||
            chunks is! int ||
            chunks <= 0 ||
            request.downloadCredit + chunks > _chunkWindow) {
          _reject(request, 'badRequest');
          return;
        }
        request.downloadCredit += chunks;
        request.available?.complete();
        request.available = null;
      case 'resource.cancel':
        _remove(request);
      default:
        throw const FormatException('Unknown core pipe resource frame kind');
    }
  }

  void _open(int id, Map frame) {
    final route = frame['route'];
    final method = frame['method'];
    final metadata = frame['metadata'];
    if (method is! String ||
        method.isEmpty ||
        metadata is! Map ||
        !(route == 'generatedImage' &&
                metadata['host'] is String &&
                metadata['query'] is String &&
                (metadata['fetchSite'] == null ||
                    metadata['fetchSite'] is String) ||
            route == 'mcp' && metadata['token'] is String)) {
      unawaited(_error(id, 'badRequest'));
      return;
    }
    if (_requests.values.where((request) => !request.ended).length +
            _executing >=
        _maxResources) {
      unawaited(_error(id, 'unavailable'));
      return;
    }
    final request = _Request(id, route as String, method, metadata);
    _requests[id] = request;
    if (request.acceptsUpload) _grant(request, _chunkWindow);
  }

  void _chunk(_Request request, Object? data) {
    if (!request.acceptsUpload ||
        request.ended ||
        request.uploadCredit < 1 ||
        data is! String ||
        data.isEmpty ||
        data.length > _maxChunkBase64) {
      _reject(request, 'badRequest');
      return;
    }
    final List<int> bytes;
    try {
      bytes = base64Decode(data);
    } on FormatException {
      _reject(request, 'badRequest');
      return;
    }
    if (bytes.isEmpty ||
        bytes.length > _maxChunkBytes ||
        base64Encode(bytes) != data) {
      _reject(request, 'badRequest');
      return;
    }
    if (request.body.length + bytes.length > _maxUploadBytes) {
      _reject(request, 'tooLarge');
      return;
    }
    if (_inputBytes + bytes.length > _maxInputBytes) {
      _reject(request, 'unavailable');
      return;
    }
    request.uploadCredit--;
    request.body.add(bytes);
    _inputBytes += bytes.length;
    _grant(request, 1);
  }

  void _grant(_Request request, int chunks) {
    unawaited(
      send(
        {'kind': 'resource.credit', 'rid': request.id, 'chunks': chunks},
        beforeWrite: () {
          request.uploadCredit += chunks;
        },
      ).then((ok) {
        if (!ok) _remove(request);
      }),
    );
  }

  Future<void> _serve(_Request request, Uint8List bytes) async {
    var chargedBytes = 0;
    try {
      final LocalResourceResponse? response;
      if (request.route == 'generatedImage') {
        response = await core.readGeneratedImageResource(
          request.method,
          host: request.metadata['host'] as String,
          fetchSite: request.metadata['fetchSite'] as String?,
          query: request.metadata['query'] as String,
        );
      } else {
        final String body;
        try {
          body = utf8.decode(bytes);
        } on FormatException {
          _reject(request, 'badRequest');
          return;
        }
        response = await core.externalMcpServer?.handleLocalResource(
          request.method,
          request.metadata['token'] as String,
          body,
        );
      }
      if (request.canceled) return;
      if (response == null) {
        _reject(request, 'unavailable');
        return;
      }
      if (response.bytes.length > _maxDownloadBytes) {
        _reject(request, 'tooLarge');
        return;
      }
      if (_outputBytes + response.bytes.length > 2 * _maxDownloadBytes) {
        _reject(request, 'unavailable');
        return;
      }
      chargedBytes = response.bytes.length;
      _outputBytes += chargedBytes;
      final headers = {
        ...response.headers,
        if (!response.sse) 'content-length': '${response.bytes.length}',
      };
      if (!await send({
        'kind': 'resource.head',
        'rid': request.id,
        'status': response.status,
        'headers': headers,
        'mode': response.sse ? 'sse' : 'body',
      })) {
        return;
      }
      for (var offset = 0; offset < response.bytes.length;) {
        if (request.downloadCredit == 0 && !request.canceled) {
          request.available = Completer<void>();
          await request.available!.future.timeout(_creditTimeout);
        }
        if (request.canceled) return;
        request.downloadCredit--;
        final end = (offset + _maxChunkBytes).clamp(0, response.bytes.length);
        final data = base64Encode(response.bytes.sublist(offset, end));
        if (!await send({
          'kind': 'resource.responseChunk',
          'rid': request.id,
          'data': data,
        })) {
          return;
        }
        offset = end;
      }
      if (!request.canceled) {
        await send({'kind': 'resource.end', 'rid': request.id});
      }
    } on TimeoutException {
      _reject(request, 'unavailable');
    } catch (_) {
      // Error details may carry the private MCP token or request data.
      _reject(request, 'unavailable');
    } finally {
      _outputBytes -= chargedBytes;
      _remove(request);
    }
  }

  void _reject(_Request request, String category) {
    if (request.canceled) return;
    _remove(request);
    unawaited(_error(request.id, category));
  }

  Future<bool> _error(int id, String category) =>
      send({'kind': 'resource.error', 'rid': id, 'category': category});

  void _remove(_Request request) {
    if (request.canceled) return;
    request.canceled = true;
    _requests.remove(request.id);
    _inputBytes -= request.body.length;
    request.body.clear();
    request.available?.complete();
    request.available = null;
    discard(request.id);
  }

  void stop() {
    for (final request in _requests.values.toList()) {
      _remove(request);
    }
  }
}

class _Request {
  _Request(this.id, this.route, this.method, this.metadata);

  final int id;
  final String route;
  final String method;
  final Map metadata;
  final body = BytesBuilder(copy: false);
  int uploadCredit = 0;
  int downloadCredit = 0;
  bool ended = false;
  bool canceled = false;
  Completer<void>? available;

  bool get acceptsUpload => route == 'mcp' && method == 'POST';
}
