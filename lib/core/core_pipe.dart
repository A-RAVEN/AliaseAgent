import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'core_pipe_mobile.dart';
import 'core_pipe_resources.dart';
import 'host_execution.dart';
import 'host_compaction.dart';
import 'headless_core.dart';

// The largest supported raw attachment needs 42.67 MiB as Base64, plus JSON.
const _maxTextBytes = 48 * 1024 * 1024;
const _maxLineBytes = 256 * 1024 * 1024;
const _maxClients = 128;
const _maxRequestsPerClient = 64;
const _maxQueuedFrames = 64;
const _outputTimeout = Duration(seconds: 5);

Future<ShutdownReport> serveCorePipe(
  HeadlessCore core,
  Stream<List<int>> input,
  IOSink output, {
  int maxQueuedTextBytes = _maxLineBytes,
}) async {
  final pipe = _CorePipe(core, output, maxQueuedTextBytes);
  final generation = Platform.environment['ALIASAGENT_LAUNCH_ID'];
  if (Platform.environment['ALIASAGENT_EXECUTION_VERSION'] == '1' &&
      generation != null && generation.isNotEmpty) {
    pipe.executions = HostExecution(generation, pipe.sendExecution);
    HostExecution.active = pipe.executions;
    HostCompaction.requireHost();
  }
  unawaited(output.done.then<void>((_) {}, onError: pipe.fail));
  final subscription = input.listen(
    pipe.receiveChunk,
    onDone: pipe.inputEnded,
    onError: pipe.fail,
  );
  try {
      pipe.send({'kind': 'ready', if (pipe.executions != null) 'execution': {
        'version': 1, 'generation': generation!, 'profile': Platform.environment['ALIASAGENT_PROFILE'] ?? '',
      }});
    pipe.startMobile();
    return await core.serveUntilShutdown();
  } finally {
    await subscription.cancel();
    await pipe.finish();
  }
}

class _CorePipe {
  _CorePipe(this.core, this.output, this.maxQueuedTextBytes);

  final HeadlessCore core;
  HostExecution? executions;
  final IOSink output;
  final peers = <int, _PipePeer>{};
  final queue = Queue<({int? id, List<int> bytes})>();
  final _resourceQueue =
      Queue<
        ({
          int id,
          List<int> bytes,
          Completer<bool> flushed,
          void Function()? beforeWrite,
        })
      >();
  late final _mobile = CorePipeMobile(core, send);

  void startMobile() => _mobile.start();

  late final _resources = CorePipeResources(
    core,
    mobile: _mobile,
    send: _sendResource,
    discard: _discardResource,
  );
  int _consecutiveWsFrames = 0;
  final int maxQueuedTextBytes;
  int queuedTextBytes = 0;
  int queuedControls = 0;
  int queuedExecutionBytes = 0;
  int activeBytes = 0;
  Future<void>? writer;
  Object? error;
  bool ended = false;

  final _line = BytesBuilder(copy: false);

  void receiveChunk(List<int> chunk) {
    if (ended) return;
    try {
      var start = 0;
      for (var index = 0; index < chunk.length; index++) {
        if (chunk[index] != 10) continue;
        _appendLine(chunk, start, index);
        receive(utf8.decode(_line.takeBytes()));
        if (ended) return;
        start = index + 1;
      }
      _appendLine(chunk, start, chunk.length);
    } catch (error, stack) {
      fail(error, stack);
    }
  }

  void _appendLine(List<int> chunk, int start, int end) {
    if (_line.length + end - start > _maxLineBytes) {
      throw const FormatException('Core pipe line exceeds the byte limit');
    }
    if (start < end) _line.add(chunk.sublist(start, end));
  }

  void inputEnded() {
    if (_line.isNotEmpty && !ended) {
      fail(
        const FormatException('Truncated core pipe frame'),
        StackTrace.current,
      );
    } else {
      end();
    }
  }

  void receive(String line) {
    if (ended) return;
    try {
      final frame = jsonDecode(line);
      if (frame is Map && frame['kind'] == 'execution.event') {
        final host = executions;
        if (host == null) throw const FormatException('Host execution was not negotiated');
        host.receive(frame);
        return;
      }
      if (frame is Map &&
          frame['kind'] is String &&
          (frame['kind'] as String).startsWith('resource.')) {
        _resources.receive(frame, line);
        return;
      }
      if (frame is Map &&
          frame['kind'] is String &&
          (frame['kind'] as String).startsWith('mobile.')) {
        _mobile.receive(frame);
        return;
      }
      if (frame is! Map || frame['id'] is! int || (frame['id'] as int) <= 0) {
        throw const FormatException('Invalid core pipe connection ID');
      }
      final id = frame['id'] as int;
      switch (frame['kind']) {
        case 'open':
          final compact = frame['compact'];
          if (compact is! bool || peers.containsKey(id)) {
            throw const FormatException('Invalid core pipe open');
          }
          if (peers.length >= _maxClients) {
            close(id, 1013, 'Too many clients');
            return;
          }
          final permit = frame['mobilePermit'];
          if (permit != null && permit is! String) {
            throw const FormatException('Invalid mobile WebSocket permit');
          }
          final auth = permit == null
              ? null
              : _mobile.consume(id, permit as String);
          if (permit != null && auth == null) {
            close(id, 4001, 'renew');
            return;
          }
          final connection = core.openPipeConnection(
            compact: compact,
            mobileAuth: auth,
            send: (text) => sendText(id, text),
            close: (code, reason) => close(
              id,
              code,
              reason,
              discardPending: code == 4001 || code == 4003,
            ),
          );
          if (connection == null) {
            close(id, 1001, 'Core stopping');
            return;
          }
          peers[id] = _PipePeer(connection);
        case 'text':
          final text = frame['text'];
          if (text is! String) {
            throw const FormatException('Invalid core pipe text');
          }
          dispatch(id, text);
        case 'binary':
          dispatch(id, null);
        case 'close':
          peers.remove(id)?.connection.disconnect();
          discardText(id);
        default:
          throw const FormatException('Unknown core pipe frame kind');
      }
    } catch (error, stack) {
      fail(error, stack);
    }
  }

  void dispatch(int id, String? text) {
    final peer = peers[id];
    if (peer == null) return; // A close may cross a frame already in flight.
    final bytes = text == null ? 0 : utf8.encode(text).length;
    if (bytes > _maxTextBytes) {
      throw const FormatException('Core pipe text exceeds the byte limit');
    }
    if (peer.requests >= _maxRequestsPerClient ||
        peer.activeBytes + bytes > _maxTextBytes ||
        activeBytes + bytes > _maxLineBytes) {
      close(id, 1013, 'Too many in-flight requests', discardPending: true);
      return;
    }
    peer.requests++;
    peer.activeBytes += bytes;
    activeBytes += bytes;
    unawaited(
      peer.connection.receive(text).catchError(fail).whenComplete(() {
        peer.requests--;
        peer.activeBytes -= bytes;
        activeBytes -= bytes;
      }),
    );
  }

  void sendText(int id, String text) {
    final peer = peers[id];
    if (peer == null || ended) return;
    if (utf8.encode(text).length > _maxTextBytes) {
      close(id, 1009, 'Core response too large', discardPending: true);
      return;
    }
    final bytes = encode({'kind': 'text', 'id': id, 'text': text});
    if (peer.frames >= _maxQueuedFrames ||
        peer.bytes + bytes.length > maxQueuedTextBytes) {
      close(id, 1013, 'Core output queue full', discardPending: true);
      return;
    }

    // Reclaim the largest pending backlog first. A healthy peer with a small
    // reply should not lose its connection because another peer filled the pipe.
    // The frame the writer has already started is immutable.
    while (queuedTextBytes + bytes.length > maxQueuedTextBytes) {
      final backlogs = <int, int>{};
      for (final item in queue) {
        if (item.id case final queuedId? when peers.containsKey(queuedId)) {
          backlogs.update(
            queuedId,
            (size) => size + item.bytes.length,
            ifAbsent: () => item.bytes.length,
          );
        }
      }
      final largest = backlogs.entries.fold<MapEntry<int, int>?>(
        null,
        (largest, current) => largest == null || current.value > largest.value
            ? current
            : largest,
      );
      if (largest == null || largest.key == id) {
        close(id, 1013, 'Core output queue full', discardPending: true);
        return;
      }
      close(largest.key, 1013, 'Core output queue full', discardPending: true);
      if (ended) return;
    }

    peer.frames++;
    peer.bytes += bytes.length;
    queuedTextBytes += bytes.length;
    queue.add((id: id, bytes: bytes));
    writer ??= _write();
  }

  void discardText(int id) {
    queue.removeWhere((item) {
      if (item.id != id) return false;
      queuedTextBytes -= item.bytes.length;
      return true;
    });
  }

  void close(int id, int code, String reason, {bool discardPending = false}) {
    peers.remove(id)?.connection.disconnect();
    if (discardPending) discardText(id);
    send({'kind': 'close', 'id': id, 'code': code, 'reason': reason});
  }

  List<int> encode(Map<String, Object> frame) =>
      utf8.encode('${jsonEncode(frame)}\n');

  void send(Map<String, Object> frame) {
    if (ended) return;
    // Reserve space for control frames even when business frames fill their
    // budget. Exhausting this reserve means the pipe itself is not draining.
    if (queuedControls >= _maxClients * 2) {
      fail(StateError('Core pipe control queue full'), StackTrace.current);
      return;
    }
    queuedControls++;
    queue.add((id: null, bytes: encode(frame)));
    writer ??= _write();
  }

  void sendExecution(Map<String, Object> frame) {
    if (ended) throw StateError('Execution pipe closed');
    final bytes = encode(frame);
    const limit = 64 * 1024 * 1024;
    // Reserve room for acknowledgements and cancellation across all live runs.
    final control = const {'ack', 'cancel', 'finish'}.contains(frame['action']);
    final queueLimit = control ? limit + 64 * 1024 : limit;
    if (bytes.length > limit || queuedExecutionBytes + bytes.length > queueLimit) {
      throw StateError('Execution pipe queue full');
    }
    // Negative ids belong exclusively to private execution commands. These
    // retain FIFO ordering with an immediately following cancellation.
    queuedExecutionBytes += bytes.length;
    queue.add((id: -1, bytes: bytes));
    writer ??= _write();
  }

  Future<bool> _sendResource(
    Map<String, Object> frame, {
    void Function()? beforeWrite,
  }) {
    if (ended || _resourceQueue.length >= 128) return Future.value(false);
    final complete = Completer<bool>();
    _resourceQueue.add((
      id: frame['rid'] as int,
      bytes: encode(frame),
      flushed: complete,
      beforeWrite: beforeWrite,
    ));
    writer ??= _write();
    return complete.future;
  }

  void _discardResource(int id) {
    _resourceQueue.removeWhere((frame) {
      if (frame.id != id) return false;
      frame.flushed.complete(false);
      return true;
    });
  }

  Future<void> _write() async {
    try {
      while ((queue.isNotEmpty || _resourceQueue.isNotEmpty) && !ended) {
        if (_resourceQueue.isNotEmpty &&
            (queue.isEmpty || _consecutiveWsFrames >= 8)) {
          final frame = _resourceQueue.removeFirst();
          _consecutiveWsFrames = 0;
          try {
            frame.beforeWrite?.call();
            output.add(frame.bytes);
            await output.flush().timeout(_outputTimeout);
            frame.flushed.complete(true);
          } catch (_) {
            frame.flushed.complete(false);
            rethrow;
          }
          continue;
        }
        _consecutiveWsFrames++;
        final frame = queue.removeFirst();
        output.add(frame.bytes);
        await output.flush().timeout(_outputTimeout);
        if (frame.id == null) {
          queuedControls--;
        } else if (frame.id == -1) {
          queuedExecutionBytes -= frame.bytes.length;
        } else {
          queuedTextBytes -= frame.bytes.length;
          final peer = peers[frame.id];
          if (peer != null) {
            peer.frames--;
            peer.bytes -= frame.bytes.length;
          }
        }
      }
    } catch (error, stack) {
      fail(error, stack);
    } finally {
      writer = null;
    }
  }

  void end() {
    if (ended) return;
    ended = true;
    executions?.disconnect();
    _mobile.close();
    _resources.stop();
    while (_resourceQueue.isNotEmpty) {
      _resourceQueue.removeFirst().flushed.complete(false);
    }
    for (final peer in peers.values) {
      peer.connection.disconnect();
    }
    peers.clear();
    core.markShutdownResponseFlushed();
  }

  void fail(Object failure, StackTrace stack) {
    error ??= failure;
    end();
  }

  Future<void> finish() async {
    _resources.stop();
    await writer;
    end();
    if (error case FormatException(:final offset)) {
      throw StateError(
        offset == null
            ? 'Invalid core pipe frame'
            : 'Invalid core pipe frame at character ${offset + 1}',
      );
    }
    if (error != null) throw StateError('Core pipe failed to exchange frames');
  }
}

class _PipePeer {
  _PipePeer(this.connection);

  final CorePipeConnection connection;
  int requests = 0;
  int activeBytes = 0;
  int frames = 0;
  int bytes = 0;
}
