import 'dart:async';
import 'dart:convert';
import '../services/tool_group_planner.dart';

/// Execution messages are exchanged only through the worker's inherited pipe.
/// The public RPC server does not register any of these operations.
class HostExecution {
  HostExecution(this.generation, this._write);

  static HostExecution? active;
  final String generation;
  final void Function(Map<String, Object> frame) _write;
  final _runs = <String, HostExecutionRun>{};
  int _nextId = 0;
  bool _closed = false;

  HostExecutionRun start(String operation, Map<String, dynamic> payload) {
    if (_closed) throw StateError('Execution host disconnected');
    if (_runs.length >= 16) throw StateError('Execution host busy');
    final run = HostExecutionRun._(this, (++_nextId).toString());
    _runs[run.id] = run;
    try {
      run.send('start', {'operation': operation, 'arguments': payload});
    } catch (_) {
      _runs.remove(run.id);
      rethrow;
    }
    return run;
  }

  void receive(Map<dynamic, dynamic> frame) {
    if (frame['generation'] != generation) {
      return;
    }
    final run = _runs[frame['run']];
    if (run == null) return;
    final event = frame['event'];
    if (frame['sequence'] != run._sequence++ ||
        event is! Map<String, dynamic> ||
        event['kind'] is! String) {
      run.cancel();
      run._fail('Invalid host execution event');
      return;
    }
    if (event['kind'] == 'complete' || event['kind'] == 'error') {
      _runs.remove(run.id);
      if (event['kind'] == 'error') {
        final code = event['code'];
        run._events.addError(
          StateError(code is String ? code : 'execution_failed'),
        );
      }
      unawaited(run._events.close());
      return;
    }
    run._events.add((sequence: frame['sequence'] as int, event: event));
  }

  void disconnect() {
    _closed = true;
    for (final run in _runs.values.toList()) {
      run._fail('Execution host disconnected');
    }
    if (identical(active, this)) active = null;
  }
}

class HostExecutionRun {
  HostExecutionRun._(this._host, this.id);

  final String id;
  final HostExecution _host;
  int _sequence = 1;
  bool _cancelled = false;
  final _events =
      StreamController<({int sequence, Map<String, dynamic> event})>();
  Stream<Map<String, dynamic>> get events async* {
    await for (final item in _events.stream) {
      yield item.event;
      if (!_cancelled && _host._runs[id] == this) {
        send('ack', {'sequence': item.sequence});
      }
    }
  }

  void send(String action, Map<String, dynamic> payload) {
    if (_host._runs[id] != this || _cancelled) {
      throw StateError('Execution ended');
    }
    _host._write({
      'kind': 'execution.command',
      'generation': _host.generation,
      'run': id,
      'action': action,
      'payload': payload,
    });
  }

  void cancel() {
    if (_cancelled || _host._runs[id] != this || _host._closed) return;
    send('cancel', const {});
    _cancelled = true;
  }

  void _fail(String reason) {
    _host._runs.remove(id);
    if (!_events.isClosed) {
      _events.addError(StateError(reason));
      unawaited(_events.close());
    }
  }
}

/// A model request may end before the Rust turn ends: tool results and updated
/// context are projected by the normal data owner before the next request.
class HostGatewayTurn {
  HostGatewayTurn(this.host, this.parallelMax);
  final HostExecution host;
  final int parallelMax;
  int _toolRound = 0;
  int _nextTool = 0;
  bool _projectionRequested = false;
  HostExecutionRun? _run;
  StreamIterator<Map<String, dynamic>>? _reader;
  bool _expectsTools = false;

  Future<void> sendMessage({
    required String handle,
    required String apiKey,
    required String baseUrl,
    required String model,
    required String systemPrompt,
    required String messagesJson,
    required String toolsJson,
    required String thinkingMode,
    required String thinkingEffort,
    required void Function(String) onChunk,
    required void Function(String) onToolCall,
    void Function(String)? onThinking,
    required void Function(int, String?, String?, int?, int?) onDone,
  }) async {
    final input = {
      'apiKey': apiKey,
      'baseUrl': baseUrl,
      'model': model,
      'systemPrompt': systemPrompt,
      'messagesJson': messagesJson,
      'toolsJson': toolsJson,
      'thinkingMode': thinkingMode,
      'thinkingEffort': thinkingEffort,
    };
    if (_run == null) {
      _toolRound = 0;
      _projectionRequested = false;
      _run = host.start('gateway.turn', {
        ...input,
        'parallelMax': parallelMax,
        'readOnlyTools': kReadOnlyToolNames.toList(),
      });
      _reader = StreamIterator(_run!.events);
    } else {
      if (!_projectionRequested) {
        throw StateError('Host has not requested a model projection');
      }
      _projectionRequested = false;
      _run!.send('projection', input);
      _toolRound++;
    }
    final reader = _reader!;
    _expectsTools = false;
    _nextTool = 0;
    while (await reader.moveNext()) {
      final event = reader.current;
      switch (event['kind']) {
        case 'chunk':
          onChunk(event['text'] as String);
        case 'thinking':
          onThinking?.call(event['json'] as String);
        case 'toolCall':
          _expectsTools = true;
          onToolCall(event['json'] as String);
        case 'done':
          final code = event['code'] as int;
          if (code != 0 || !_expectsTools) {
            // The runtime sends a terminal envelope immediately after this event.
            if (await reader.moveNext()) {
              throw StateError('Unexpected model event after done');
            }
            _reader = null;
            _run = null;
          }
          final error = event['error'] as String?;
          final reason = event['stopReason'] as String?;
          onDone(
            code,
            error == null || error.isEmpty ? null : error,
            reason == null || reason.isEmpty ? null : reason,
            event['inputTokens'] as int?,
            event['outputTokens'] as int?,
          );
          return;
        default:
          throw FormatException(
            'Unexpected model event',
            jsonEncode(event['kind']),
          );
      }
    }
    throw StateError('Model execution ended before its result');
  }

  void cancel() => _run?.cancel();

  Future<ToolGroupPlan?> nextToolGroup(List<Map<String, dynamic>> calls) async {
    final event = await _readToolEvent();
    if (event['kind'] == 'persistTools' && _nextTool == calls.length) {
      return null;
    }
    final ids = event['ids'];
    if (event['kind'] != 'dispatchTools' ||
        event['start'] != _nextTool ||
        ids is! List ||
        ids.isEmpty ||
        ids.length > calls.length - _nextTool) {
      throw StateError('Invalid host tool dispatch');
    }
    final start = _nextTool;
    for (var i = 0; i < ids.length; i++) {
      if (ids[i] is! String || ids[i] != calls[start + i]['id']) {
        throw StateError('Invalid host tool dispatch identity');
      }
    }
    _nextTool += ids.length;
    return ToolGroupPlan(
      start: start,
      end: _nextTool,
      concurrent: ids.length > 1,
    );
  }

  void confirmToolGroup(ToolGroupPlan group, List<Map<String, dynamic>> calls) {
    _run!.send('toolResults', {
      'round': _toolRound,
      'ids': [
        for (final call in calls.getRange(group.start, group.end)) call['id'],
      ],
    });
  }

  Future<void> toolsPersisted({required bool budgetRemaining}) async {
    _run!.send('toolsPersisted', {
      'round': _toolRound,
      'budgetRemaining': budgetRemaining,
    });
    final event = await _readToolEvent();
    final expected = budgetRemaining ? 'nextProjection' : 'toolBudgetReached';
    if (event['kind'] != expected) {
      throw StateError('Invalid host tool commit response');
    }
    if (budgetRemaining) {
      _projectionRequested = true;
    } else {
      if (await _reader!.moveNext()) {
        throw StateError('Unexpected execution after tool budget');
      }
      _reader = null;
      _run = null;
    }
  }

  Future<Map<String, dynamic>> _readToolEvent() async {
    final reader = _reader!;
    if (!await reader.moveNext() || reader.current['round'] != _toolRound) {
      throw StateError('Invalid host tool round');
    }
    return reader.current;
  }

  Future<void> close() async {
    _run?.cancel();
    await _reader?.cancel();
    _reader = null;
    _run = null;
  }
}
