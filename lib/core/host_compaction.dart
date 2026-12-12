import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart';

import '../models/summary_node.dart';
import '../services/compaction/request_budget.dart';
import '../services/compaction/summary_reference.dart';
import 'host_execution.dart';

/// All decisions go through the generation-bound worker pipe. Once installed,
/// disconnecting the production host cannot select the standalone algorithm.
abstract final class HostCompaction {
  static bool _required = false;
  static void requireHost() => _required = true;
  static bool get active => _required || HostExecution.active != null;
  static HostExecution get _host =>
      HostExecution.active ??
      (throw StateError('compaction_host_disconnected'));
  static const _timeout = Duration(seconds: 15);

  static void _cancel(HostExecutionRun run) {
    try {
      run.cancel();
    } catch (_) {
      // A broken pipe must not replace a transaction failure.
    }
  }

  static Future<Map<String, dynamic>> call(
    String method,
    Map<String, dynamic> args,
  ) async {
    final host = _host;
    final run = host.start('compaction.decide', {
      'method': method,
      'args': args,
    });
    try {
      final event = await run.events.single.timeout(_timeout);
      final result = event['result'];
      if (!identical(host, HostExecution.active) ||
          event['kind'] != 'compactionResult' ||
          result is! Map<String, dynamic>) {
        throw StateError('invalid_compaction_decision');
      }
      return result;
    } catch (_) {
      _cancel(run);
      rethrow;
    }
  }

  static Future<({bool needed, int omitIndex})> recovery({
    required RequestBudget budget,
    required int? rejectedInput,
    required List<int> levels,
  }) async {
    if (!active) {
      final needed =
          !budget.fits ||
          (rejectedInput != null && budget.inputTokens >= rejectedInput);
      return (needed: needed, omitIndex: needed ? levels.indexOf(2) : -1);
    }
    final result = await call('recovery', {
      'window': budget.contextWindow,
      'input': budget.inputTokens,
      'reserve': budget.reservedOutputTokens,
      'rejected': rejectedInput,
      'levels': levels,
    });
    final index = result['omitIndex'] as int;
    if (index != -1 &&
        (index < 0 || index >= levels.length || levels[index] != 2)) {
      throw StateError('invalid_compaction_omission');
    }
    return (needed: result['needed'] as bool, omitIndex: index);
  }

  static Future<bool> summaryWins(int before, int? after) async {
    if (!active) return after != null && after < before;
    final result = await call('shorter', {'before': before, 'after': after});
    return result['wins'] as bool;
  }

  static Future<List<int>> referenceIndexes(
    List<SummaryReference> persisted,
    int oldest,
  ) async {
    if (persisted.isEmpty) return const [];
    if (!active) {
      return selectSummaryReferences(
        persisted: persisted,
        batchOldestSeq: oldest,
      ).map(persisted.indexOf).toList();
    }
    final result = await call('references', {
      'oldest': oldest,
      'nodes': [
        for (final ref in persisted)
          [ref.level, ref.coveredMinSeq, ref.coveredMaxSeq],
      ],
    });
    final indexes = (result['indexes'] as List).cast<int>();
    if (indexes.length > 2 ||
        indexes.toSet().length != indexes.length ||
        indexes.any(
          (i) =>
              i < 0 ||
              i >= persisted.length ||
              persisted[i].coveredMaxSeq >= oldest,
        )) {
      throw StateError('invalid_compaction_references');
    }
    return indexes;
  }

  /// No source text is sent for approval. The existing writer rechecks source
  /// proofs and dependencies in SQLite, and may return a concurrently frozen
  /// winner for exactly the same span. Only the actual committed ID is usable.
  static Future<T> publish<T>({
    required String sessionId,
    required String? memberId,
    required int level,
    required List<int> seqs,
    required List<int> dependencyIds,
    required int tokens,
    required String text,
    required Future<T> Function() commit,
    required int Function(T) nodeId,
    required bool Function() isCurrent,
  }) async {
    if (!active) return commit();
    final host = _host;
    void check() {
      if (!identical(HostExecution.active, host) || !isCurrent()) {
        throw StateError('compaction_superseded');
      }
    }

    check();
    final run = host.start('compaction.publish', {
      'sessionId': sessionId,
      'memberId': memberId,
      'level': level,
      'seqs': seqs,
      'dependencies': dependencyIds,
      'tokens': tokens,
      'digest': sha256.convert(utf8.encode(text)).toString(),
    });
    final reader = StreamIterator(run.events);
    Future<Map<String, dynamic>> next(String kind) async {
      if (!await reader.moveNext().timeout(_timeout) ||
          reader.current['kind'] != kind) {
        throw StateError('invalid_compaction_receipt');
      }
      return reader.current;
    }

    try {
      final approval = await next('compactionPermit');
      final permit = approval['permit'];
      if (permit is! String || permit.isEmpty) {
        throw StateError('invalid_compaction_permit');
      }
      check();
      final stored = await commit();
      final id = nodeId(stored);
      if (id <= 0 ||
          stored is! SummaryNode ||
          id != stored.id ||
          stored.sessionId != sessionId ||
          stored.memberId != memberId ||
          stored.level != level ||
          stored.coveredMinSeq != seqs.first ||
          stored.coveredMaxSeq != seqs.last ||
          stored.summaryJson == null) {
        throw StateError('invalid_compaction_node');
      }
      check();
      run.send('published', {
        'permit': permit,
        'nodeId': id,
        'sessionId': stored.sessionId,
        'memberId': stored.memberId,
        'level': stored.level,
        'lo': stored.coveredMinSeq,
        'hi': stored.coveredMaxSeq,
      });
      final receipt = await next('compactionPublished');
      if (receipt['permit'] != permit ||
          receipt['nodeId'] != id ||
          await reader.moveNext().timeout(_timeout)) {
        throw StateError('invalid_compaction_receipt');
      }
      check();
      return stored;
    } catch (_) {
      _cancel(run);
      rethrow;
    } finally {
      await reader.cancel();
    }
  }
}
