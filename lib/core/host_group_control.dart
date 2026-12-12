import 'dart:async';
import 'dart:collection';

import 'host_execution.dart';

class _GroupCommand {
  _GroupCommand(this.id, this.method, this.params);
  final int id;
  final String method;
  final Map<String, dynamic> params;
  final reply = Completer<Map<String, dynamic>>();
}

/// A group chain owns one private host run. Keep only one command in the pipe
/// so concurrent member completions cannot exhaust its bounded command queue.
class HostGroupControl {
  HostGroupControl._(this._run) {
    _run.events.listen(
      _receive,
      onError: (Object e) => _stop(e),
      onDone: () {
        if (_finishSent && _current == null) {
          _timer?.cancel();
          if (!_ended.isCompleted) _ended.complete();
        } else {
          _stop(StateError('group_host_ended'));
        }
      },
    );
  }

  static HostGroupControl? open(
    String groupId,
    String epoch, {
    bool resume = false,
  }) {
    final host = HostExecution.active;
    if (host == null) return null;
    return HostGroupControl._(
      host.start('group.chain', {
        'groupId': groupId,
        'chainEpoch': epoch,
        if (resume) 'resume': true,
      }),
    );
  }

  final HostExecutionRun _run;
  final _pending = Queue<_GroupCommand>();
  final _ended = Completer<void>();
  _GroupCommand? _current;
  int _nextId = 0;
  bool _closing = false;
  bool _finishSent = false;
  Object? _terminalError;
  Timer? _timer;

  Future<Map<String, dynamic>> call(
    String method,
    Map<String, dynamic> params,
  ) {
    if (_closing || _ended.isCompleted) {
      return Future.error(_terminalError ?? StateError('group_host_ended'));
    }
    if (_pending.length >= 512) {
      return Future.error(StateError('group_host_busy'));
    }
    final command = _GroupCommand(++_nextId, method, params);
    _pending.addLast(command);
    _pump();
    return command.reply.future;
  }

  void _pump() {
    if (_current != null || _ended.isCompleted || _finishSent) return;
    try {
      if (_pending.isNotEmpty) {
        final command = _current = _pending.removeFirst();
        if (command.method == 'park') _finishSent = true;
        _run.send('group', {
          'id': command.id,
          'method': command.method,
          'params': command.params,
        });
      } else if (_closing) {
        _finishSent = true;
        _run.send('finish', {});
      } else {
        return;
      }
      _timer = Timer(
        const Duration(seconds: 15),
        () => _abort(StateError('group_host_timeout')),
      );
    } catch (e) {
      _abort(e);
    }
  }

  void _receive(Map<String, dynamic> event) {
    if (_ended.isCompleted) return;
    final command = _current;
    if (event['kind'] != 'groupReply' ||
        command == null ||
        event['id'] != command.id) {
      _abort(StateError('invalid_group_host_reply'));
      return;
    }
    final error = event['error'];
    final result = event['result'];
    if (error is String && result == null) {
      if (command.method == 'park') {
        _abort(StateError(error));
        return;
      }
      command.reply.completeError(StateError(error));
    } else if (error == null && result is Map<String, dynamic>) {
      command.reply.complete(result);
    } else {
      _abort(StateError('invalid_group_host_reply'));
      return;
    }
    if (command.method != 'park') _timer?.cancel();
    _current = null;
    _pump();
  }

  Future<void> park() async {
    final parked = call('park', {});
    _closing = true;
    await parked;
    await _waitForTerminal();
  }

  Future<void> close() {
    _closing = true;
    _pump();
    return _waitForTerminal();
  }

  Future<void> _waitForTerminal() async {
    await _ended.future;
    if (_terminalError case final error?) throw error;
  }

  void cancelTransport() => _abort(StateError('group_host_cancelled'));

  void _abort(Object error) {
    if (_ended.isCompleted) return;
    try {
      _run.cancel();
    } catch (_) {
      // The transport may already be closed. Deliver the original failure to
      // every waiter, including callers queued behind the failed command.
    } finally {
      _stop(error);
    }
  }

  void _stop(Object error) {
    if (_ended.isCompleted) return;
    _timer?.cancel();
    _terminalError = error;
    _closing = true;
    _current?.reply.completeError(error);
    _current = null;
    while (_pending.isNotEmpty) {
      _pending.removeFirst().reply.completeError(error);
    }
    _ended.complete();
  }
}
