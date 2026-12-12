import '../../core/host_compaction.dart';
import '../../models/message.dart';
import '../../models/summary_node.dart';
import '../context_estimator.dart';
import 'compaction_plan.dart';

typedef L2Candidate = ({
  CompactionSegment segment,
  int tokens,
  ({int oldest, int newest})? span,
  bool attempted,
});

typedef ClosedProjection = ({
  List<ClosedSummary> projected,
  int coveredThrough,
  Set<int> rebuildSeqs,
});

/// The database owner renders authorized rows. The worker receives their
/// dimensions and returns indices into this exact projection. Never recover a
/// failed host decision by running the standalone baseline.
abstract final class HostPlan {
  static List<Map<String, dynamic>> _rows(
    List<Message> history, {
    bool costs = true,
  }) => [
    for (final m in history)
      {
        'seq': m.seq,
        'raw': costs ? ContextEstimator.estimateMessage(m) : 0,
        'role': m.role,
        'tools': m.toolCallsJson?.isNotEmpty ?? false,
      },
  ];

  static Future<List<int>> safeBoundariesAsync(List<Message> messages) async {
    if (!HostCompaction.active) {
      return [
        for (var i = 1; i < messages.length; i++)
          if (CompactionEngine.isSafeBoundary(messages[i])) i,
      ];
    }
    final result = await HostCompaction.call('plan.safe', {
      'history': _rows(messages, costs: false),
    });
    final indexes = (result['indexes'] as List).cast<int>();
    var last = 0;
    for (final index in indexes) {
      if (index <= last || index >= messages.length) {
        throw StateError('invalid_compaction_boundary');
      }
      last = index;
    }
    return indexes;
  }

  static Future<bool> exceedsWaitBound({
    required int projectedTokens,
    required int maxContextTokens,
    int? waitPercent,
  }) async {
    if (!HostCompaction.active) {
      return CompactionEngine.exceedsWaitBound(
        projectedTokens: projectedTokens,
        maxContextTokens: maxContextTokens,
        waitPercent: waitPercent,
      );
    }
    final result = await HostCompaction.call('plan.wait', {
      'window': maxContextTokens,
      'projected': projectedTokens,
      'percent': waitPercent,
    });
    return result['wait'] as bool;
  }

  static Future<({int threshold, List<bool> level1, List<bool> level2})> bands(
    List<Message> history,
    int maxContextTokens,
    int? thresholdPercent,
  ) async {
    if (!HostCompaction.active) {
      final t = CompactionEngine.thresholdTokens(
        maxContextTokens,
        thresholdPercent,
      );
      final distances = CompactionEngine.distancesFromNewest(history);
      List<bool> band(int level) => [
        for (final d in distances)
          CompactionEngine.substitutesSpan(
            distanceAtOldest: d,
            distanceAtNewest: d,
            level: level,
            t: t,
          ),
      ];
      return (threshold: t, level1: band(1), level2: band(2));
    }
    final result = await HostCompaction.call('plan.bands', {
      'history': _rows(history),
      'window': maxContextTokens,
      'percent': thresholdPercent,
    });
    final l1 = (result['level1'] as List).cast<bool>();
    final l2 = (result['level2'] as List).cast<bool>();
    if (l1.length != history.length || l2.length != history.length) {
      throw StateError('invalid_compaction_bands');
    }
    return (threshold: result['threshold'] as int, level1: l1, level2: l2);
  }

  static Future<({int start, int count})?> l2Group(
    List<L2Candidate> entries,
    int threshold,
  ) async {
    if (!HostCompaction.active) {
      bool eligible(L2Candidate e) => e.segment.rollable && !e.attempted;
      var i = 0;
      while (i < entries.length) {
        if (!eligible(entries[i])) {
          i++;
          continue;
        }
        final start = i++;
        while (i < entries.length && eligible(entries[i])) {
          final prev = entries[i - 1].span;
          final next = entries[i].span;
          if (prev == null || next == null || prev.newest + 1 != next.oldest) {
            break;
          }
          i++;
        }
        final count = CompactionEngine.l2GroupCount([
          for (var j = start; j < i; j++) entries[j].tokens,
        ], threshold);
        if (count > 0) return (start: start, count: count);
      }
      return null;
    }
    final result = await HostCompaction.call('plan.l2', {
      'threshold': threshold,
      'entries': [
        for (final e in entries)
          {
            'level': e.segment.level,
            'summary': e.segment.summary,
            'verbatim': e.segment.verbatimAtLevel,
            'covered': e.segment.reuse?.coveredByLevel2 ?? false,
            'attempted': e.attempted,
            'oldest': e.span?.oldest,
            'newest': e.span?.newest,
            'tokens': e.tokens,
          },
      ],
    });
    final group = result['group'] as Map<String, dynamic>?;
    if (group == null) return null;
    final start = group['start'] as int;
    final count = group['count'] as int;
    if (start < 0 || count <= 0 || count > entries.length - start) {
      throw StateError('invalid_compaction_group');
    }
    int? previous;
    for (final e in entries.getRange(start, start + count)) {
      final span = e.span;
      if (span == null ||
          !e.segment.rollable ||
          e.attempted ||
          (previous != null && previous + 1 != span.oldest)) {
        throw StateError('invalid_compaction_children');
      }
      previous = span.newest;
    }
    return (start: start, count: count);
  }

  static Future<ClosedProjection> closed({
    required List<Message> history,
    required List<SummaryNode> candidates,
    required List<SummaryNode> stale,
    required int maxContextTokens,
    int? thresholdPercent,
  }) async {
    if (!HostCompaction.active) {
      return _baselineClosed(
        history,
        candidates,
        stale,
        maxContextTokens,
        thresholdPercent,
      );
    }
    final result = await HostCompaction.call('plan.closed', {
      'history': _rows(history),
      'window': maxContextTokens,
      'percent': thresholdPercent,
      'closed': [
        for (final n in candidates)
          {
            'lo': n.coveredMinSeq,
            'hi': n.coveredMaxSeq,
            'cost': n.tokenCost ?? 0,
            'level': n.level,
          },
      ],
      'stale': [
        for (final n in stale) [n.coveredMinSeq, n.coveredMaxSeq],
      ],
    });
    final projected = <ClosedSummary>[];
    for (final pick in result['picked'] as List) {
      final n = candidates[pick['index'] as int];
      if (projected.isNotEmpty &&
          n.coveredMinSeq <= projected.last.coveredMaxSeq) {
        throw StateError('invalid_compaction_overlap');
      }
      projected.add(_closedSummary(n, pick['covered'] as bool));
    }
    return (
      projected: projected,
      coveredThrough: result['coveredThrough'] as int,
      rebuildSeqs: (result['rebuild'] as List).cast<int>().toSet(),
    );
  }

  static ClosedSummary _closedSummary(SummaryNode n, bool covered) =>
      ClosedSummary(
        level: n.level,
        coveredMinSeq: n.coveredMinSeq,
        coveredMaxSeq: n.coveredMaxSeq,
        tokenCost: n.tokenCost ?? 0,
        coveredByLevel2: covered,
      );

  // The previous repository selection is retained only for standalone tests.
  static ClosedProjection _baselineClosed(
    List<Message> history,
    List<SummaryNode> candidates,
    List<SummaryNode> stale,
    int maxContextTokens,
    int? thresholdPercent,
  ) {
    final through = candidates.fold(
      -1,
      (int a, n) => a > n.coveredMaxSeq ? a : n.coveredMaxSeq,
    );
    final t = CompactionEngine.thresholdTokens(
      maxContextTokens,
      thresholdPercent,
    );
    final distances = CompactionEngine.distancesFromNewest(history);
    final sorted = List.of(candidates)
      ..sort((a, b) {
        final c = a.coveredMinSeq.compareTo(b.coveredMinSeq);
        if (c != 0) return c;
        final d = b.coveredMaxSeq.compareTo(a.coveredMaxSeq);
        return d != 0 ? d : b.level.compareTo(a.level);
      });
    final rebuild = <int>{};
    final projected = <int>{};
    var coveredByLevel2Through = -1;
    final picked = <ClosedSummary>[];
    var lastMax = 0;
    for (final n in sorted) {
      if (n.coveredMinSeq <= lastMax) continue;
      final span = CompactionEngine.spanIndices(
        history,
        n.coveredMinSeq,
        n.coveredMaxSeq,
      );
      if (span == null) continue;
      if (n.level == 2) coveredByLevel2Through = n.coveredMaxSeq;
      if (n.level >= 2 &&
          !CompactionEngine.substitutesSpan(
            distanceAtOldest: distances[span.oldest],
            distanceAtNewest: distances[span.newest],
            level: n.level,
            t: t,
          )) {
        continue;
      }
      for (var i = span.oldest; i <= span.newest; i++) {
        if (history[i].seq case final int seq) projected.add(seq);
      }
      picked.add(_closedSummary(n, n.coveredMaxSeq <= coveredByLevel2Through));
      lastMax = n.coveredMaxSeq;
    }
    for (final n in stale) {
      if (n.coveredMinSeq > through) continue;
      final span = CompactionEngine.spanIndices(
        history,
        n.coveredMinSeq,
        n.coveredMaxSeq,
      );
      if (span == null) continue;
      for (var i = span.oldest; i <= span.newest; i++) {
        if (history[i].seq case final int seq when !projected.contains(seq)) {
          rebuild.add(seq);
        }
      }
    }
    return (projected: picked, coveredThrough: through, rebuildSeqs: rebuild);
  }

  static Map<String, dynamic> _treeInput(
    List<Message> history,
    int window,
    int? percent,
    List<ClosedSummary> closed,
    int? floor,
  ) => {
    'history': _rows(history),
    'window': window,
    'percent': percent,
    'floor': floor,
    'closed': [
      for (final n in closed)
        {
          'lo': n.coveredMinSeq,
          'hi': n.coveredMaxSeq,
          'cost': n.tokenCost,
          'level': n.level,
        },
    ],
  };

  static Future<({List<Message> far, int k})?> resolveFoldSeamInputs({
    required List<Message> history,
    required int maxContextTokens,
    List<ClosedSummary> closed = const [],
    int? coverageFloorSeq,
    int? thresholdPercent,
  }) async {
    if (!HostCompaction.active) {
      return CompactionEngine.resolveFoldSeamInputs(
        history: history,
        maxContextTokens: maxContextTokens,
        closed: closed,
        coverageFloorSeq: coverageFloorSeq,
        thresholdPercent: thresholdPercent,
      );
    }
    final result = await HostCompaction.call(
      'plan.seam',
      _treeInput(
        history,
        maxContextTokens,
        thresholdPercent,
        closed,
        coverageFloorSeq,
      ),
    );
    final far = result['far'] as Map<String, dynamic>?;
    if (far == null) return null;
    return (
      far: history.sublist(far['start'] as int, far['end'] as int),
      k: far['k'] as int,
    );
  }

  static Future<CompactionPlan> buildTree({
    required List<Message> history,
    required int maxContextTokens,
    List<ClosedSummary> closed = const [],
    int? coverageFloorSeq,
    Set<int> rebuildSeqs = const {},
    L1SeamChooser? seamChooser,
    int? thresholdPercent,
    bool generate = true,
  }) async {
    if (!HostCompaction.active) {
      final plan = CompactionEngine.buildTree(
        history: history,
        maxContextTokens: maxContextTokens,
        closed: closed,
        coverageFloorSeq: coverageFloorSeq,
        rebuildSeqs: rebuildSeqs,
        seamChooser: seamChooser,
        thresholdPercent: thresholdPercent,
      );
      return generate
          ? plan
          : CompactionEngine.projectionWithoutNewSummaries(plan);
    }
    final args =
        _treeInput(
            history,
            maxContextTokens,
            thresholdPercent,
            closed,
            coverageFloorSeq,
          )
          ..['generate'] = generate
          ..['rebuild'] = rebuildSeqs.toList();
    var result = await HostCompaction.call('plan.tree', args);
    // Replay only memoized choices for the exact worker-selected span. The
    // worker validates every suggestion against the original skeleton.
    if (seamChooser != null && generate) {
      final proposals = <Map<String, dynamic>>[];
      for (final choice in result['choices'] as List) {
        final start = choice['start'] as int;
        final far = history.sublist(start, choice['end'] as int);
        final cuts = seamChooser(far, choice['k'] as int);
        if (cuts.isNotEmpty) proposals.add({'start': start, 'cuts': cuts});
      }
      if (proposals.isNotEmpty) {
        result = await HostCompaction.call('plan.tree', {
          ...args,
          'proposals': proposals,
        });
      }
    }
    final segments = <CompactionSegment>[];
    var cursor = 0;
    for (final segment in result['segments'] as List) {
      final start = segment['start'] as int;
      final end = segment['end'] as int;
      final index = segment['reuse'] as int?;
      final reuse = index == null ? null : closed[index];
      final summary = segment['summary'] as bool;
      if (start != cursor ||
          end <= start ||
          end > history.length ||
          (reuse != null && !summary) ||
          (!generate && summary && reuse == null)) {
        throw StateError('invalid_compaction_range');
      }
      final messages = history.sublist(start, end);
      if (reuse != null &&
          ((messages.first.seq ?? 0) < reuse.coveredMinSeq ||
              (messages.last.seq ?? 0) > reuse.coveredMaxSeq)) {
        throw StateError('invalid_compaction_reuse');
      }
      segments.add(
        CompactionSegment(
          messages: messages,
          summary: summary,
          level: reuse?.level ?? 1,
          reuse: reuse,
        ),
      );
      cursor = end;
    }
    if (cursor != history.length) {
      throw StateError('incomplete_compaction_plan');
    }
    return CompactionPlan(
      segments: segments,
      projectedTokens: result['projectedTokens'] as int,
      shouldCompact: result['shouldCompact'] as bool,
    );
  }
}
