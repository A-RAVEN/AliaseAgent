import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import '../../core/host_execution.dart';

/// The private Rust transport owns the OS process and its entire cancellation domain.
class RustCodexProcess {
  RustCodexProcess(this._run) {
    unawaited(started.then<void>((_) {}, onError: (Object _) {}));
    _subscription = _run.events.listen(
      _onEvent,
      onDone: () => _finish(-1, 'codex_transport_closed'),
      onError: (Object error) {
        final message = error is StateError ? error.message : null;
        final code =
            message is String && RegExp(r'^codex_[a-z_]+$').hasMatch(message)
            ? message
            : message == 'cancelled'
            ? 'codex_cancelled'
            : 'codex_transport_failed';
        if (!_exited.isCompleted) _diagnostics.add(code);
        _finish(-1, code);
      },
    );
  }

  final HostExecutionRun _run;
  final _started = Completer<int>();
  final _exited = Completer<int>();
  final _messages = StreamController<String>(sync: true);
  final _diagnostics = StreamController<String>(sync: true);
  static const _messageLimit = 48 * 1024 * 1024;
  static const _poolLimit = 96 * 1024 * 1024;
  static const _chunkLimit = 256 * 1024;
  static var _fragmentBytes = 0;
  final _fragments = BytesBuilder(copy: false);
  late final StreamSubscription<Map<String, dynamic>> _subscription;

  int pid = 0;
  bool _inputClosed = false;
  String? _rejected;

  Future<int> get started => _started.future;
  Future<int> get exitCode => _exited.future;
  Stream<String> get stdout => _messages.stream;
  Stream<String> get stderr => _diagnostics.stream;

  void write(Map<String, dynamic> message) {
    if (_exited.isCompleted || _inputClosed || _rejected != null) {
      throw StateError('Codex App Server input is closed');
    }
    _run.send('write', {'message': message});
  }

  Future<void> closeInput() async {
    if (_exited.isCompleted || _inputClosed || _rejected != null) return;
    _inputClosed = true;
    _run.send('closeInput', const {});
  }

  void cancel() {
    if (!_exited.isCompleted) _run.cancel();
  }

  void _onEvent(Map<String, dynamic> event) {
    if (_exited.isCompleted || (_rejected != null && event['kind'] != 'exit')) {
      return;
    }
    switch (event['kind']) {
      case 'started':
        final value = event['pid'];
        if (value is! int || value <= 0 || _started.isCompleted) {
          _reject('codex_invalid_start');
          return;
        }
        pid = value;
        _started.complete(value);
      case 'message':
        final value = event['message'];
        if (value is Map<String, dynamic>) _messages.add(jsonEncode(value));
      case 'messageChunk':
        _readFragment(event);
      case 'diagnostic':
        if (event['code'] == 'codex_non_json_stdout') {
          _diagnostics.add('Codex App Server emitted a non-JSON line');
        }
      case 'exit':
        final code = event['exitCode'];
        _finish(code is int ? code : -1, 'codex_exited');
    }
  }

  void _readFragment(Map<String, dynamic> event) {
    final data = event['data'];
    final last = event['last'];
    try {
      if (data is! String ||
          last is! bool ||
          data.length > ((_chunkLimit + 2) ~/ 3) * 4) {
        throw const FormatException('Codex message fragment invalid');
      }
      final decoded = base64Decode(data);
      if (_fragments.length + decoded.length > _messageLimit ||
          _fragmentBytes + decoded.length > _poolLimit) {
        throw const FormatException('Codex message capacity exceeded');
      }
      _fragmentBytes += decoded.length;
      _fragments.add(decoded);
      if (!last) return;
      _fragmentBytes -= _fragments.length;
      final message = utf8.decode(_fragments.takeBytes());
      final value = jsonDecode(message);
      if (value is Map<String, dynamic> &&
          (value['method'] is String ||
              (value.containsKey('id') &&
                  (value.containsKey('result') ||
                      value.containsKey('error'))))) {
        _messages.add(message);
      }
    } on FormatException {
      _reject('codex_invalid_message_fragment');
    }
  }

  void _reject(String category) {
    _rejected = category;
    _diagnostics.add(category);
    _clearFragments();
    _run.cancel();
  }

  void _clearFragments() {
    _fragmentBytes -= _fragments.length;
    _fragments.clear();
  }

  void _finish(int code, String category) {
    if (_exited.isCompleted) return;
    if (!_started.isCompleted)
      _started.completeError(StateError(_rejected ?? category));
    _clearFragments();
    unawaited(_messages.close());
    unawaited(_diagnostics.close());
    _exited.complete(code);
    unawaited(_subscription.cancel());
  }
}
