import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../services/local_resource_response.dart';
import 'core_pipe_mobile.dart';
import 'headless_core.dart';
import 'mobile_gateway.dart';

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
  CorePipeResources(
    this.core, {
    required this.send,
    required this.discard,
    required this.mobile,
  });

  final HeadlessCore core;
  final CorePipeMobile mobile;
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
      case 'resource.delivered':
        final delivery = request.delivery;
        if (frame['epoch'] == request.metadata['epoch'] &&
            frame['delivered'] is bool &&
            delivery != null &&
            !delivery.isCompleted) {
          delivery.complete(frame['delivered'] as bool);
        }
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
            route == 'mcp' && metadata['token'] is String ||
            _validMobileMetadata(route, metadata))) {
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

  bool _validMobileMetadata(Object? route, Map metadata) {
    if (route != 'desktopControl' && route != 'mobile' && route != 'mobileWs') {
      return false;
    }
    final path = metadata['path'];
    final headers = metadata['headers'];
    final localPort = metadata['localPort'];
    final epoch = metadata['epoch'];
    if (path is! String ||
        !path.startsWith('/') ||
        metadata['query'] is! String ||
        headers is! List ||
        localPort is! int ||
        localPort < 1 ||
        localPort > 65535 ||
        (route == 'desktopControl'
            ? epoch != null
            : epoch is! int || epoch <= 0)) {
      return false;
    }
    if (route == 'desktopControl' && !path.startsWith('/mobile-control/')) {
      return false;
    }
    if (route == 'mobileWs' &&
        (path != '/ws' ||
            metadata['connId'] is! int ||
            (metadata['connId'] as int) <= 0)) {
      return false;
    }
    if (route == 'mobile' && path == '/ws') return false;
    const names = {'host', 'origin', 'cookie', 'user-agent', 'sec-fetch-site'};
    return headers.every(
      (entry) =>
          entry is List &&
          entry.length == 2 &&
          entry[0] is String &&
          names.contains((entry[0] as String).toLowerCase()) &&
          entry[1] is String,
    );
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
    final limit = request.isMobile ? 4096 : _maxUploadBytes;
    if (request.body.length + bytes.length > limit) {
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
    try {
      if (request.isMobile) {
        await _serveMobile(request, bytes);
      } else if (request.route == 'generatedImage') {
        final response = await core.readGeneratedImageResource(
          request.method,
          host: request.metadata['host'] as String,
          fetchSite: request.metadata['fetchSite'] as String?,
          query: request.metadata['query'] as String,
        );
        await _sendResponse(request, response);
      } else {
        final String body;
        try {
          body = utf8.decode(bytes);
        } on FormatException {
          _reject(request, 'badRequest');
          return;
        }
        final response = await core.externalMcpServer?.handleLocalResource(
          request.method,
          request.metadata['token'] as String,
          body,
        );
        if (response == null) {
          _reject(request, 'unavailable');
          return;
        }
        await _sendResponse(request, response);
      }
    } on TimeoutException {
      _reject(request, 'unavailable');
    } catch (_) {
      // Details can carry private cookies, the MCP token or request data.
      _reject(request, 'unavailable');
    } finally {
      _remove(request);
    }
  }

  Future<void> _serveMobile(_Request request, Uint8List bytes) async {
    final metadata = request.metadata;
    final port = metadata['localPort'] as int;
    final gateway = mobile.gateway;
    final local = request.route == 'desktopControl';
    if (port != (local ? core.port : gateway.port) ||
        request.route == 'mobileWs' && request.method != 'GET') {
      await _sendResponse(request, const LocalResourceResponse(403, {}));
      return;
    }
    final incoming = MobileRequest(
      method: request.method,
      path: metadata['path'] as String,
      query: metadata['query'] as String,
      localPort: port,
      headers: [
        for (final item in metadata['headers'] as List)
          (item[0] as String, item[1] as String),
      ],
      body: () async => utf8.decode(bytes),
    );
    var responded = false;
    Future<bool> respond(MobileReply reply) async {
      if (request.canceled || responded) return false;
      responded = true;
      if (reply.authorization case final auth?) {
        final permit = request.route == 'mobileWs'
            ? mobile.issue(metadata['connId'] as int, auth)
            : null;
        return _sendResponse(
          request,
          LocalResourceResponse(
            permit == null ? 401 : 200,
            {
              ...reply.headers,
              'content-type': 'application/json; charset=utf-8',
            },
            bytes: permit == null
                ? const []
                : utf8.encode(jsonEncode({'permit': permit})),
          ),
        );
      }
      if (reply.asset == 'generatedImage') {
        final image = await core.readGeneratedImageResource(
          incoming.method,
          host: '',
          fetchSite: incoming.header('sec-fetch-site'),
          query: incoming.query,
          remote: true,
        );
        return _sendResponse(
          request,
          LocalResourceResponse(image.status, {
            ...reply.headers,
            ...image.headers,
          }, bytes: image.bytes),
        );
      }

      if (reply.afterDelivery) request.delivery = Completer<bool>();
      final written = await _sendResponse(
        request,
        LocalResourceResponse(
          reply.status,
          reply.headers,
          bytes: utf8.encode(reply.body),
        ),
        extra: {
          if (reply.cookies.isNotEmpty) 'cookieHeaders': reply.cookies,
          'asset': ?reply.asset,
          if (reply.afterDelivery) 'afterDelivery': true,
        },
      );
      if (!written) return false;
      final delivery = request.delivery;
      if (delivery == null) return true;
      try {
        return await delivery.future.timeout(_creditTimeout);
      } on TimeoutException {
        return false;
      }
    }

    if (local) {
      await gateway.controlRequest(incoming, respond);
    } else {
      await gateway.mobileRequest(
        incoming,
        respond,
        listenerEpoch: metadata['epoch'] as int,
      );
    }
  }

  Future<bool> _sendResponse(
    _Request request,
    LocalResourceResponse response, {
    Map<String, Object> extra = const {},
  }) async {
    if (request.canceled) return false;
    final length = response.bytes.length;
    if (length > _maxDownloadBytes) {
      _reject(request, 'tooLarge');
      return false;
    }
    if (_outputBytes + length > 2 * _maxDownloadBytes) {
      _reject(request, 'unavailable');
      return false;
    }
    _outputBytes += length;
    try {
      final headers = {
        ...response.headers,
        if (!response.sse) 'content-length': '$length',
      };
      if (!await send({
        'kind': 'resource.head',
        'rid': request.id,
        'status': response.status,
        'headers': headers,
        'mode': response.sse ? 'sse' : 'body',
        ...extra,
      })) {
        return false;
      }
      for (var offset = 0; offset < length;) {
        if (request.downloadCredit == 0 && !request.canceled) {
          request.available = Completer<void>();
          await request.available!.future.timeout(_creditTimeout);
        }
        if (request.canceled) return false;
        request.downloadCredit--;
        final end = (offset + _maxChunkBytes).clamp(0, length);
        final data = base64Encode(response.bytes.sublist(offset, end));
        if (!await send({
          'kind': 'resource.responseChunk',
          'rid': request.id,
          'data': data,
        })) {
          return false;
        }
        offset = end;
      }
      return !request.canceled &&
          await send({'kind': 'resource.end', 'rid': request.id});
    } finally {
      _outputBytes -= length;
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
    final delivery = request.delivery;
    if (delivery != null && !delivery.isCompleted) delivery.complete(false);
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
  Completer<bool>? delivery;

  bool get isMobile =>
      route == 'desktopControl' || route == 'mobile' || route == 'mobileWs';

  bool get acceptsUpload {
    if (method != 'POST') return false;
    if (route == 'mcp' || route == 'desktopControl') return true;
    final path = metadata['path'];
    return route == 'mobile' &&
        path is String &&
        (path.startsWith('/mobile-control/') ||
            path == '/pair/exchange' ||
            path == '/pair/renew');
  }
}
