import 'dart:math';

import '../../models/agent_type_config.dart';
import '../../models/message.dart';
import '../context_estimator.dart';

/// Chooses the interior level-1 seams of a far span (design D5 option A).
///
/// Given the far span (messages to be folded) and the target level-1 segment
/// count [k] (already fixed by the pure/arithmetic skeleton), return the [k]-1
/// 0-based indices into [far] that START each segment after the first; e.g. for
/// far = [...] and k = 3, `[4, 9]` splits far into `[0..4)[4..9)[9..len)`.
///
/// This is the ONLY LLM-assisted bit that may move the boundary seam. It must
/// never change WHICH messages fold, how many segments there are, the budget, or
/// the cover topology — the skeleton fixes those. Return a list that fails
/// safety/strictness/count validation and the pipeline falls back to the
/// arithmetic-safe skeleton (so a misbehaving seam can never split a tool round).
///
/// The chooser is expected to be deterministic: production feeds a memoized LLM
/// result (content-hash keyed) so rebuild/tests are reproducible; hermetic tests
/// inject a fixed chooser.
typedef L1SeamChooser = List<int> Function(List<Message> far, int k);

/// One unit of the compacted conversation: either a segment to be folded into a
/// level-1 summary, or a verbatim (near) segment replayed via _buildApiMessages.
///
/// Segments are always atomic-safe: buildTree only ever cuts between persisted
/// Messages, and a persisted assistant message carrying tool_calls IS a complete
/// tool round (its derived synthetic user(tool_result) is emitted from that same
/// Message by _buildApiMessages), so a segment boundary can never split a
/// tool_use/tool_result pair.
class CompactionSegment {
  final List<Message> messages; // oldest → newest within the segment
  final bool summary; // true → folded to a summary; false → verbatim
  final int level; // 1 = level-1 segment summary, 2 = level-2 summary-of-summaries, 0 = verbatim
  final ClosedSummary? reuse; // non-null → this (closed) segment reuses a cached summary

  /// 这一级的内容是**它自己的原文**（压缩后不比压缩前短，"取小者"取中了压缩前那一侧）。
  ///
  /// 保留原文的区段隔开两侧的 L2 候选。渲染走原文
  /// （`_buildApiMessages`），不许把它拼成一段文本当摘要发 —— `context-compaction`
  /// 的「Compressed output is plain text」明令摘要不带 tool_use / tool_result / thinking
  /// 块，文本化等于把它们换成一段文字。
  final bool verbatimAtLevel;

  const CompactionSegment({
    required this.messages,
    required this.summary,
    this.level = 1,
    this.reuse,
    this.verbatimAtLevel = false,
  });

  bool get isClosed => reuse != null;

  /// True when this segment may be an input to a level-2 roll-up (合成一条更粗的
  /// 摘要). Only level-1 summaries qualify: level 2 and above are frozen — rolling
  /// a level-2 into another level-2 would make it "a summary of a summary plus
  /// more", which this design does not do (two levels only).
  ///
  /// Note this says nothing about whether the segment still COUNTS AS COVERED. It
  /// always does: every loaded node's span is already covered, so the verbatim
  /// (原文) under it is never compressed a second time.
  bool get rollable => summary && level == 1 && !verbatimAtLevel &&
      (reuse?.rollable ?? true);
}

/// A conversation segment already delimited by two cut markers — FIXED history
/// (progressive closure). Its content and summary never change: the reuse-gate
/// MUST always cache-hit it and never re-summarize it. Persisted in
/// `summary_nodes`, keyed by its covered (start_seq, end_seq) span.
///
/// "Never re-summarized" means the ORIGINAL conversation under it is never
/// compressed again. It does NOT mean the summary text is out of play: a level-1
/// summary may still be an input to a level-2 roll-up ([rollable]), and the two
/// kinds differ only in that respect:
///  - [level] == 1 → rollable: may be combined with other level-1 summaries into
///    one coarser level-2 summary (its stored text is reused verbatim; the
///    original messages are still never re-compressed).
///  - [level] >= 2 → frozen: never an input to another roll-up (two levels only).
class ClosedSummary {
  final int level; // 1 = level-1 summary, 2 = level-2 summary (for cache lookup)
  final int coveredMinSeq;
  final int coveredMaxSeq;
  final int tokenCost; // proxy cost of the cached summary token (budget accounting)
  final bool coveredByLevel2;
  const ClosedSummary({
    required this.level,
    required this.coveredMinSeq,
    required this.coveredMaxSeq,
    required this.tokenCost,
    this.coveredByLevel2 = false,
  });

  /// Whether this already-persisted summary may be rolled up into a level-2.
  bool get rollable => level == 1 && !coveredByLevel2;
}

/// The deterministic fold plan (decision/execution separation).
///
/// buildTree is a pure function of (history, budget): it decides WHICH segments
/// fold into summaries and which stay verbatim, plus the projected token count.
/// It does NOT call the model — the model fills the content of the already-chosen
/// summary leaves. This determinism lets tests assert tree shape without wording.
class CompactionPlan {
  /// Segments, oldest → newest. Near (verbatim) segments are at the end.
  final List<CompactionSegment> segments;

  /// Projected token count of the compacted projection (summaries + verbatim).
  final int projectedTokens;

  /// True when a fold is required (at least one summary segment).
  final bool shouldCompact;

  const CompactionPlan({
    required this.segments,
    required this.projectedTokens,
    required this.shouldCompact,
  });

  bool get hasSummary => segments.any((s) => s.summary);

  /// Messages kept verbatim (near), oldest → newest (flattened).
  List<Message> get verbatim =>
      segments.where((s) => !s.summary).expand((s) => s.messages).toList();

  /// Messages folded into summaries (far), oldest → newest (flattened).
  List<Message> get folded =>
      segments.where((s) => s.summary).expand((s) => s.messages).toList();
}

/// Pure, deterministic compaction decision logic.
///
/// Two-level recency gradient (design knob B): near messages kept verbatim,
/// medium-distance messages folded into per-segment (level-1) summaries. The
/// gradient is a pure function of segment index + config. Phase 1 reduced to a
/// single root summary; this generalizes to multiple level-1 segments.
class CompactionEngine {
  /// The compaction threshold — the ONLY place it is computed.
  ///
  /// It is always DERIVED from the model's context window and a percentage:
  /// `maxContextTokens × percent ÷ 100` (100 万 token 的窗口、25% ⇒ 25 万 token）。
  /// There is deliberately no absolute token number here: the user pinned "only a
  /// token threshold, and the threshold must be the model window times a
  /// percentage" (see `TODO.md`, the locked original requirement). A missing or
  /// illegal [percent] falls back to
  /// [AgentTypeConfig.kDefaultCompactionThresholdPercent].
  ///
  /// Every consumer of the threshold calls this: where a batch is cut, how much
  /// newest content stays verbatim, and when accumulated summary tokens roll up
  /// into a level-2 summary.
  static int thresholdTokens(int maxContextTokens, int? percent) {
    if (maxContextTokens <= 0) return 0;
    final p = (percent != null && percent > 0 && percent <= 100)
        ? percent
        : AgentTypeConfig.kDefaultCompactionThresholdPercent;
    return (maxContextTokens * p) ~/ 100;
  }

  /// 等待上界：这一轮要不要**为压缩等待**，只看"不压就发"的那一趟投影占模型总上下文
  /// 的多少；超过这个上界才等（用户 2026-10-02 的要求）。
  ///
  /// 与其他阈值同构：`maxContextTokens × percent ÷ 100`，缺省
  /// [AgentTypeConfig.kDefaultCompactionWaitThresholdPercent]（75%）。这里同样
  /// 不允许出现绝对 token 数 —— 换一个窗口，上界必须跟着按比例变。
  static int waitBoundTokens(int maxContextTokens, int? waitPercent) {
    if (maxContextTokens <= 0) return 0;
    final p = (waitPercent != null && waitPercent > 0 && waitPercent <= 100)
        ? waitPercent
        : AgentTypeConfig.kDefaultCompactionWaitThresholdPercent;
    return (maxContextTokens * p) ~/ 100;
  }

  /// 压缩取值：**取小者**（用户 2026-10-05 钉死的规则）。
  ///
  /// 原文⇒一级与一级⇒二级用**同一条**规则：把「压缩前」和「压缩后」的 token 数比一下，
  /// 取较小的那一侧作为**下一级**的内容。没有特殊情况。
  ///
  /// 判据写成**严格小于**：压缩后的实测值必须真的比压缩前小，才采用它。两边相等时取
  /// 压缩前那一侧 —— 压缩一点没变小，就没有理由引入一条摘要。
  ///
  /// 这条规则让"压不短"不再是一个失败态：既没有"折半重试"，也没有"压不短就把内容
  /// 丢掉"这条路（原来那三条丢弃路径随本变更一起删掉）。
  ///
  /// [beforeTokens] 压缩前那一侧的 token 数（原文⇒一级用 [rawTokens] 的估算值；
  /// 一级⇒二级用那几条一级摘要的实测值之和）；[afterTokens] 压缩后的 token 数
  /// （模型回的 `output_tokens` 实测值）。
  static bool summarySideWins(int beforeTokens, int afterTokens) =>
      afterTokens < beforeTokens;

  /// 因为容量不够而从这次请求里拿掉一条内容时，允许被拿掉的是哪一种。
  ///
  /// 用户 2026-10-05 的话：「我允许静默丢弃的应该只有超过上下文上限的L2级摘要，
  /// 不应该有其它东西允许静默丢弃」，以及「最旧的二级摘要 …… 丢弃的意思是不再发给
  /// 模型，不是说从数据库历史中丢弃」。
  ///
  /// 所以只有**二级及以上、且这一趟确实以摘要形式发出去的**条目可以因为容量被拿掉；
  /// 一级摘要与原文一条都不许拿（它们不是最粗的那一层）。判据收窄之前是
  /// `(level == 1 || !isClosed) && sentAsSummary`，它把一级摘要与这一趟新产出的段
  /// 也放行了。
  ///
  /// [level] 这一段的摘要层级（`CompactionSegment.level`）；[sentAsSummary] 这一趟
  /// 是不是真的以摘要形式发它（`false` 表示按原文发，那就不该拿 —— 拿掉它等于直接
  /// 丢内容，而不是换一种更粗的表示）。
  static bool mayBeLeftOut({required int level, required bool sentAsSummary}) =>
      level >= 2 && sentAsSummary;

  /// 这一趟该不该等：**严格大于**上界才算超 —— 正好等于上界不算（边界口径写死在这里，
  /// 免得各处自己判）。
  static bool exceedsWaitBound({
    required int projectedTokens,
    required int maxContextTokens,
    int? waitPercent,
  }) {
    if (maxContextTokens <= 0) return false;
    return projectedTokens > waitBoundTokens(maxContextTokens, waitPercent);
  }

  /// "不压就发"的那一趟估算总量：会以摘要形式发出去的，按它**落盘时的实测 token**
  /// 计（[summaryMeasuredTokens]）；其余照原文发的，按原文估算计（[rawTokens]）。
  ///
  /// 这两个量必须分开：摘要不许按原文估，原文也不许按摘要的实测值算 —— 判据本身的
  /// 口径就是这条。
  static int estimatedProjectionTokens({
    required Iterable<int> summaryMeasuredTokens,
    required List<Message> rawTail,
  }) =>
      summaryMeasuredTokens.fold(0, (a, b) => a + b) + rawTokens(rawTail);

  /// 占比不到等待上界时用：把"这一趟还没落盘的摘要段"降级成**原文段**，于是这一轮
  /// 只取已经落盘的摘要拼投影，攒过阈值但还没压过的内容照原文发（用户 2026-10-02
  /// 的要求：这一轮不等，压缩交给空闲时的后台折叠）。
  ///
  /// 只动"要新压的段"（`summary && reuse == null`）：已经落盘的段原样保留，它们的
  /// 级/区间/文本都从库里取。降级之后这些段 `rollable` 为假，收拢循环也不会再对它们
  /// 发起合成请求。
  static CompactionPlan projectionWithoutNewSummaries(CompactionPlan plan) {
    final segments = <CompactionSegment>[
      for (final s in plan.segments)
        if (s.summary && s.reuse == null && s.messages.isNotEmpty)
          CompactionSegment(messages: s.messages, summary: false)
        else
          s,
    ];
    return CompactionPlan(
      segments: segments,
      projectedTokens: plan.projectedTokens,
      shouldCompact: segments.any((s) => s.summary),
    );
  }

  /// 一段内容「离现在多远」：按 [history] 的列表顺序（也就是持久化顺序），每条消息的
  /// 距离 = **比它更新的**所有原文的估算 token 之和。返回的读数与 [history] 下标一一
  /// 对应（按 seq 区间查一段的两端用 [spanIndices]）。
  ///
  /// 纯函数：只看原文，**不看摘要的实测大小**。规范的《Deterministic fold plan》要求
  /// 档结构是 history + config + 已闭合分割的纯函数，把摘要实测大小折进来就会破坏它；
  /// 用本地估算也保证同一个历史永远给出同一套档。
  static List<int> distancesFromNewest(List<Message> history) {
    final out = List<int>.filled(history.length, 0);
    var newer = 0;
    for (var i = history.length - 1; i >= 0; i--) {
      out[i] = newer;
      newer += ContextEstimator.estimateMessage(history[i]);
    }
    return out;
  }

  /// [distancesFromNewest] 的读数里，覆盖 seq `[minSeq..maxSeq]` 的那一段两端各在哪个
  /// 下标；这段不在当前历史里时返回 null。
  static ({int oldest, int newest})? spanIndices(
      List<Message> history, int minSeq, int maxSeq) {
    var oldest = -1;
    var newest = -1;
    for (var i = 0; i < history.length; i++) {
      final seq = history[i].seq;
      if (seq == null || seq < minSeq || seq > maxSeq) continue;
      if (oldest < 0) oldest = i;
      newest = i;
    }
    if (oldest < 0 || newest < 0) return null;
    return (oldest: oldest, newest: newest);
  }

  /// 某一档的下界：中距档（用 1 级摘要表示）从 `T` 起，最远档（用 2 级摘要表示）从
  /// `2T` 起。两个数都由同一个阈值 [t] 推出来 —— 这里不引入任何写死的绝对 token
  /// 数，换一个大窗口的模型时两条边界一起变大。
  static int bandFloorTokens(int level, int t) => level >= 2 ? 2 * t : t;

  /// 一条摘要能不能在这次投影里顶替它盖住的那一段。
  ///
  /// 判据按层级分（规范《Recency-gradient hierarchical compaction》）：
  ///  - **1 级**：那一段的起点（最旧那条消息）已经离开最近的原文窗口 —— 它的距离超过
  ///    `T` —— 就用 1 级摘要表示它。一段内容的档按它**最旧那条消息**算，这是规范钉死的
  ///    距离口径。
  ///  - **2 级**：那一段**整段**都要落到最远档（最旧端与最新端都超过 `2T`）才用它顶替。
  ///    这正是用户 2026-09-26 要的那条：刚合成出来的 2 级不许立刻把被它盖住的 1 级挤掉，
  ///    只有位置足够靠后时才对模型换成摘要。
  ///
  /// 距离随消息变新而单调变小，所以 2 级的两个端点里真正卡住的是最新端；两端都写出来是
  /// 为了让边界条件在代码里看得见。
  static bool substitutesSpan({
    required int distanceAtOldest,
    required int distanceAtNewest,
    required int level,
    required int t,
  }) {
    final floor = bandFloorTokens(level, t);
    if (distanceAtOldest <= floor) return false;
    if (level >= 2 && distanceAtNewest <= floor) return false;
    return true;
  }

  /// Build the fold plan for a conversation.
  ///
  /// Progressive closure (D8): the passed-in [closed] segments are FROZEN fixed
  /// history — their summaries are reused verbatim, never re-folded or re-shaped.
  /// Only the unclosed TAIL (messages newer than the newest closed segment) is a
  /// candidate for new folding. So this is a pure function of
  /// (history, budget, closed-segmentation): deterministic given those inputs.
  ///
  /// [coverageFloorSeq] is the newest seq **any** persisted summary covers — which
  /// is not the same thing as the newest seq the *projected* summaries cover: a
  /// summary that is not far enough back yet stays out of the projection (see
  /// [substitutesWholeSpan]) while the raw content under it has still already been
  /// summarized once and must never be folded a second time. Everything up to that
  /// floor that no projected summary covers is emitted as RAW segments, in time
  /// order, so no message ever ends up with no representation at all.
  static CompactionPlan buildTree({
    required List<Message> history,
    required int maxContextTokens,
    List<ClosedSummary> closed = const [],
    int? coverageFloorSeq,
    Set<int> rebuildSeqs = const {},
    L1SeamChooser? seamChooser,
    int? thresholdPercent,
  }) {
    final t = _tailOf(history, closed, maxContextTokens,
        coverageFloorSeq: coverageFloorSeq);
    final frozenCost = closed.fold(0, (m, c) => m + c.tokenCost);

    final closedSegments = <CompactionSegment>[
      for (final c in closed)
        CompactionSegment(
          messages: _spanMessages(history, c.coveredMinSeq, c.coveredMaxSeq),
          summary: true,
          level: c.level, // preserve the closed segment's level (L1 or L2)
          reuse: c,
        ),
    ];
    // 已闭合区间里，没有被选中的摘要盖住的那部分按原文发（见 [_coveredRegionInOrder]）。
    final coveredRegion = history.sublist(0, history.length - t.tail.length);
    final threshold = thresholdTokens(maxContextTokens, thresholdPercent);
    final coveredSegments = <CompactionSegment>[];
    for (final segment in _coveredRegionInOrder(coveredRegion, closedSegments)) {
      if (segment.isClosed || rebuildSeqs.isEmpty) {
        coveredSegments.add(segment);
        continue;
      }
      // Rebuild eligible holes independently of already verified later nodes.
      final rows = segment.messages;
      var start = 0;
      while (start < rows.length) {
        final rebuild = rebuildSeqs.contains(rows[start].seq);
        var end = start + 1;
        while (end < rows.length && rebuildSeqs.contains(rows[end].seq) == rebuild) {
          end++;
        }
        final run = rows.sublist(start, end);
        if (rebuild) {
          coveredSegments.addAll(_foldTail(run, maxContextTokens, threshold, seamChooser).segments);
        } else {
          coveredSegments.add(CompactionSegment(messages: run, summary: false));
        }
        start = end;
      }
    }
    final gapRaw = coveredSegments
        .where((s) => !s.isClosed)
        .fold(0, (m, s) => m + rawTokens(s.messages));
    final tailPlan = _foldTail(
        t.tail,
        t.budget,
        threshold,
        seamChooser);
    return CompactionPlan(
      segments: [
        ...coveredSegments,
        ...tailPlan.segments,
      ],
      projectedTokens: frozenCost + gapRaw + tailPlan.projectedTokens,
      shouldCompact: closedSegments.isNotEmpty || tailPlan.shouldCompact,
    );
  }

  /// 已闭合区间里"按时间排好的表示"：选中的摘要段发它自己，没有摘要盖住的那部分一律
  /// 发原文 —— 每一段内容都必须有一种表示，不许出现谁也不管的空档。
  ///
  /// [closedSegments] 互不重叠、从旧到新（调用方保证）。返回的段同样按时间排好，摘要段
  /// 与原文段交错出现。
  static List<CompactionSegment> _coveredRegionInOrder(
      List<Message> covered, List<CompactionSegment> closedSegments) {
    final out = <CompactionSegment>[];
    var cursor = 0; // covered 里下一个还没安排的消息下标
    for (final seg in closedSegments) {
      if (seg.messages.isEmpty) continue;
      final lo = seg.messages.first.seq ?? 0;
      final hi = seg.messages.last.seq ?? 0;
      var first = -1;
      var last = -1;
      for (var i = cursor; i < covered.length; i++) {
        final s = covered[i].seq ?? 0;
        if (s < lo) continue;
        if (s > hi) break;
        if (first < 0) first = i;
        last = i;
      }
      if (first < 0) continue; // 这一段的消息不在当前历史里
      if (first > cursor) {
        out.add(CompactionSegment(
            messages: covered.sublist(cursor, first), summary: false));
      }
      out.add(seg);
      cursor = last + 1;
    }
    if (cursor < covered.length) {
      out.add(CompactionSegment(
          messages: covered.sublist(cursor), summary: false));
    }
    return out;
  }

  /// The (far, k) seam inputs the runtime needs to PREFETCH/MEMOIZE the LLM
  /// level-1 seams (design D5 option A) BEFORE building the final plan.
  ///
  /// Mirrors the pure decision inside [_foldTail] (closed floor → tail → foldEnd
  /// → far → k) so the seam memo key computed here equals the far span + k that
  /// `_batchL1(far, T, seamChooser)` will re-derive internally. Both go through
  /// [_foldEndFor], so they cannot drift apart.
  /// Still a pure function — it only exposes the seam inputs so the LLM seam can
  /// be computed once (memoized), then replayed deterministically. Returns null
  /// when there is nothing to fold (empty tail / below the threshold and within
  /// the budget).
  static ({List<Message> far, int k})? resolveFoldSeamInputs({
    required List<Message> history,
    required int maxContextTokens,
    List<ClosedSummary> closed = const [],
    int? coverageFloorSeq,
    int? thresholdPercent,
  }) {
    final t = _tailOf(history, closed, maxContextTokens,
        coverageFloorSeq: coverageFloorSeq);
    if (t.tail.isEmpty) return null;
    final T = thresholdTokens(maxContextTokens, thresholdPercent);
    final foldEnd = _foldEndFor(t.tail, t.budget, T);
    if (foldEnd <= 0) return null;
    final far = t.tail.sublist(0, foldEnd);
    if (far.isEmpty) return null;
    final k = _countL1Batches(far, T);
    return (far: far, k: k);
  }

  /// The unclosed tail + its budget, shared by [buildTree] and
  /// [resolveFoldSeamInputs] (single source of truth for progressive closure).
  ///
  /// [coverageFloorSeq] overrides how far the CLOSED region reaches; it defaults
  /// to the highest seq the passed-in [closed] segments cover. The override exists
  /// because a persisted summary that is still too near to be projected is not in
  /// [closed] any more, yet the raw content under it is still already summarized
  /// and must not be folded again.
  static ({List<Message> tail, int budget}) _tailOf(
      List<Message> history, List<ClosedSummary> closed, int maxContextTokens,
      {int? coverageFloorSeq}) {
    final closedFloor = coverageFloorSeq ??
        (closed.isEmpty
            ? -1
            : closed.map((c) => c.coveredMaxSeq).reduce((a, b) => a > b ? a : b));
    final frozenCost = closed.fold(0, (m, c) => m + c.tokenCost);
    var tailStart = 0;
    while (tailStart < history.length &&
        (history[tailStart].seq ?? 0) <= closedFloor) {
      tailStart++;
    }
    final tailBudget = (maxContextTokens - frozenCost) < 0
        ? 0
        : maxContextTokens - frozenCost;
    return (tail: history.sublist(tailStart), budget: tailBudget);
  }

  /// Messages of [history] whose seq lies in [minSeq..maxSeq] (oldest → newest).
  static List<Message> _spanMessages(List<Message> history, int minSeq, int maxSeq) {
    return history.where((m) {
      final s = m.seq ?? 0;
      return s >= minSeq && s <= maxSeq;
    }).toList();
  }

  /// Fold plan for the not-yet-closed tail: far span batched into level-1
  /// summary segments, near span kept verbatim (newest).
  ///
  /// TRIGGER (design D4, the user's pinned rule): folding starts as soon as
  /// accumulated RAW content passes the threshold [T] — it does NOT wait for the
  /// window to fill up. The model capacity ([budget]) is only the STOP/OMIT
  /// bound: if the projection still does not fit after folding and rolling up,
  /// the oldest part is left out of THIS request (data stays on disk).
  ///
  /// Pure/deterministic STRUCTURE only (design D4): it fixes the batch
  /// boundaries (accumulated RAW token > T, oldest-first) and which newest
  /// content stays verbatim. It does NOT estimate any summary's size (no `/4`),
  /// so [projectedTokens] is the RAW trigger size — the real post-compaction
  /// budget fit is measured at runtime by the measure→adjust loop, which
  /// performs the level-2 coarsening and oldest-omit.
  static CompactionPlan _foldTail(
      List<Message> messages, int budget, int T, L1SeamChooser? seamChooser) {
    if (messages.isEmpty) {
      return const CompactionPlan(
          segments: [], projectedTokens: 0, shouldCompact: false);
    }
    final totalProxy = ContextEstimator.estimateConversation(messages);
    final foldEnd = _foldEndFor(messages, budget, T);
    if (foldEnd <= 0) {
      // Nothing accumulated past the threshold AND the tail fits the budget:
      // send it verbatim, no compaction.
      return CompactionPlan(
        segments: [CompactionSegment(messages: List.of(messages), summary: false)],
        projectedTokens: totalProxy,
        shouldCompact: false,
      );
    }

    // far[0] (the fold's first message) is EXEMPT from "never begin a summary on an
    // assistant carrying tool_calls": it is the fold's FIRST message, so there is no
    // foldable message before it to split a tool round WITH — its synthetic
    // user(tool_result) is emitted from the same assistant Message by
    // _buildApiMessages. (The whole-conversation index 0 is likewise exempt; the
    // exemption carries to a progressive-closure tail that begins on a tool round.)
    // Interior batch boundaries remain safe-snapped in _batchL1.
    final far = messages.sublist(0, foldEnd);
    final near = messages.sublist(foldEnd);

    final segments = <CompactionSegment>[
      ..._batchL1(far, T, seamChooser),
      if (near.isNotEmpty) CompactionSegment(messages: near, summary: false),
    ];
    return CompactionPlan(
      segments: segments,
      // Nominal trigger size (raw) — real post-compaction size is measured at
      // runtime (⑪.3). Kept as the uncompressed projection for observability.
      projectedTokens: totalProxy,
      shouldCompact: segments.any((s) => s.summary),
    );
  }

  /// Where the foldable (far) span ends — the SINGLE definition shared by
  /// [_foldTail] and [resolveFoldSeamInputs] so the plan and the seam inputs can
  /// never disagree. Returns 0 when there is nothing to fold.
  ///
  /// Normal rule (design D4): cut every batch whose accumulated RAW passes the
  /// threshold [T], oldest-first; what is left after the last complete batch is
  /// the verbatim tail. Returns 0 when not even the oldest content reaches [T] —
  /// i.e. the threshold has not been crossed and there is nothing to fold.
  ///
  /// Fallback (capacity as the stop/omit bound): when the threshold is NOT
  /// reached but the tail still does not fit [budget] (frozen closed summaries
  /// already consumed most of the window), fold the OLDER content and keep a
  /// bounded NEWEST-verbatim tail (grow verbatim from the newest while its raw
  /// stays within [budget], then safe-align). A single newest message larger than
  /// [budget] is folded anyway (the documented pathological case), never dropped.
  static int _foldEndFor(List<Message> messages, int budget, int T) {
    var foldEnd = _nominalFoldEnd(messages, T);
    if (foldEnd > 0) return foldEnd;
    if (ContextEstimator.estimateConversation(messages) <= budget) return 0;
    foldEnd = messages.length;
    var acc = 0;
    for (var i = messages.length - 1; i >= 0; i--) {
      final mCost = ContextEstimator.estimateMessage(messages[i]);
      if (acc + mCost <= budget) {
        acc += mCost;
        foldEnd = i;
      } else {
        break;
      }
    }
    return _alignToSafeBoundary(messages, foldEnd);
  }

  /// Nominal verbatim (near) split under the threshold rule: cut [messages] into
  /// batches from the OLDEST, starting a new batch whenever the accumulated RAW
  /// total passes [T]; the START index of the LAST (incomplete, sub-threshold)
  /// chunk is the returned fold end — everything before it folds, that trailing
  /// chunk stays verbatim. Returns 0 when no batch ever passes [T] (nothing to
  /// fold). Safe-boundary aligned (the verbatim tail never starts mid-tool round).
  /// Shared by [_foldTail] and [resolveFoldSeamInputs].
  static int _nominalFoldEnd(List<Message> messages, int T) {
    var foldEnd = 0;
    var acc = 0;
    var chunkStart = 0;
    for (var i = 0; i < messages.length; i++) {
      acc += ContextEstimator.estimateMessage(messages[i]);
      if (acc > T) {
        chunkStart = i + 1;
        acc = 0;
      }
    }
    foldEnd = chunkStart;
    if (foldEnd <= 0) return 0;
    return _alignToSafeBoundary(messages, foldEnd);
  }

  /// Interior L1 batch boundaries (each = start index of a batch after the first)
  /// computed by RAW-token accumulation: cut a batch when the accumulated proxy
  /// token total strictly exceeds [T] (design D3/D4, oldest-first). Pure +
  /// deterministic. Each boundary is snapped FORWARD to the next SAFE cut point
  /// so a summary batch never begins on an assistant carrying tool_calls (unsafe
  /// messages absorbed into the preceding batch — coarser, never splits a tool
  /// round). [far.length] is the implicit end (no trailing boundary returned).
  static List<int> _rawBatchBoundaries(List<Message> far, int T) {
    final boundaries = <int>[];
    var acc = 0;
    for (var i = 0; i < far.length; i++) {
      acc += ContextEstimator.estimateMessage(far[i]);
      if (acc > T) {
        // Cut the batch ending at [i]; the next batch starts at i+1 (valid only
        // if that is not the empty end).
        if (i + 1 < far.length) boundaries.add(i + 1);
        acc = 0;
      }
    }
    final snapped = <int>[];
    for (var s in boundaries) {
      while (s < far.length && !_isSafeBoundary(far[s])) {
        s++;
      }
      if (s < far.length && (snapped.isEmpty || s > snapped.last)) {
        snapped.add(s);
      }
    }
    return snapped;
  }

  /// Number of L1 batches for [far] under raw-token threshold [T] (the `k` seam
  /// input). Mirrors the arithmetic inside [_batchL1] so [resolveFoldSeamInputs]
  /// exposes the SAME k that buildTree re-derives internally.
  static int _countL1Batches(List<Message> far, int T) {
    if (far.isEmpty) return 0;
    return _rawBatchBoundaries(far, T).length + 1;
  }

  /// Batch [far] into level-1 summary segments by RAW-token threshold [T]
  /// (oldest-first, deterministic).
  ///
  /// WHEN a valid [seamChooser] is provided (design D5 option A: "AI micro-adjusts
  /// the batch boundary to the nearest safe topic seam"), its k-1 seams REPLACE
  /// the raw-token interior boundaries IF they validate (safe, strictly
  /// increasing, exactly k-1, inside the span) AND pass the D5 dual guard
  /// ([_seamSizeGuardAccepts] + [_seamAnchorGuardAccepts]); otherwise the whole
  /// deterministic arithmetic raw-token skeleton is used. A misbehaving seam can
  /// never split a tool round, change the batch count, split a batch into a tiny
  /// (< the compressibility floor) independently-compressed piece, or wholesale
  /// re-order the batch structure — it can only micro-adjust a boundary.
  static List<CompactionSegment> _batchL1(
      List<Message> far, int T, L1SeamChooser? seamChooser) {
    if (far.isEmpty) return [];
    final boundaries = _rawBatchBoundaries(far, T);
    final k = boundaries.length + 1;
    if (seamChooser != null && k > 1) {
      final seams = _normalizeSeams(seamChooser(far, k), far, k);
      if (seams != null &&
          _seamSizeGuardAccepts(far, seams, T) &&
          _seamAnchorGuardAccepts(seams, boundaries, far.length, k)) {
        return _segmentsFromSeams(far, seams);
      }
    }
    final segments = <CompactionSegment>[];
    var start = 0;
    for (final boundary in boundaries) {
      if (boundary > start) {
        segments.add(
            CompactionSegment(messages: far.sublist(start, boundary), summary: true));
        start = boundary;
      }
    }
    if (start < far.length) {
      segments.add(CompactionSegment(messages: far.sublist(start), summary: true));
    }
    return segments;
  }

  /// Validate an AI-chosen seam list against [far] and the target count [k]: it
  /// must contain exactly k-1 interior boundaries, each strictly inside the span,
  /// strictly increasing, and each on a SAFE boundary (real user text / terminal
  /// assistant with no tool_calls — never an assistant carrying tool_calls). Any
  /// violation → null (caller falls back to the arithmetic-safe skeleton).
  static List<int>? _normalizeSeams(List<int>? seams, List<Message> far, int k) {
    if (seams == null || far.length < 2) return null;
    if (seams.length != k - 1) return null;
    var prev = 0;
    for (final s in seams) {
      if (s <= prev || s >= far.length) return null;
      if (!_isSafeBoundary(far[s])) return null;
      prev = s;
    }
    return List<int>.of(seams);
  }

  /// The minimum RAW proxy-token size a seam-cut batch must have for the seam to
  /// be accepted (design D5 size guard): half the threshold. It is DERIVED, and
  /// deliberately carries no absolute token number — a hardcoded floor (this used
  /// to be `max(T ~/ 2, 1025)`, where 1025 was the old hardcoded summary length
  /// plus one) silently disabled seam selection for every window whose threshold
  /// fell below 2050, and it contradicted the rule that the only threshold knob is
  /// the model window times a percentage (see the locked requirement in TODO.md).
  /// A batch smaller than this CANNOT compress (the summary would be at least as
  /// large as the batch), so `_resolveOpenLevel1`'s split-if-invalid would
  /// bloat-omit it — dropping a re-execution key.
  static int _minBatchRaw(int T) => max(1, T ~/ 2);

  /// Design D5 size guard: EVERY seam-cut batch must be ≥ [_minBatchRaw]. A seam
  /// that isolates a tiny batch (e.g. the AI carving out a small, distinct topic
  /// as its own batch — the observed config-topic seq1-5, ~150 raw tokens) is
  /// REJECTED, so that topic stays folded into a large, compressible arithmetic
  /// batch (the re-execution keys are preserved instead of bloat-omitted). This is
  /// the guard that restores "accumulate > T → compress the whole batch once" —
  /// the seam must never split a batch into independently-compressed tiny pieces.
  static bool _seamSizeGuardAccepts(List<Message> far, List<int> seams, int T) {
    final floor = _minBatchRaw(T);
    var start = 0;
    for (final s in seams) {
      if (ContextEstimator.estimateConversation(far.sublist(start, s)) < floor) {
        return false;
      }
      start = s;
    }
    return ContextEstimator.estimateConversation(far.sublist(start)) >= floor;
  }

  /// Design D5 anchor guard: each seam may only MICRO-ADJUST its corresponding
  /// arithmetic batch boundary, never relocate it wholesale. seam[i] must lie
  /// within `max(1, far.length ~/ (2*k))` indices of `boundaries[i]` — half the
  /// average batch span ("± 该批的一部分"). A seam that stays within this window
  /// merely snaps a boundary to the nearest safe topic seam (a genuine micro-
  /// adjust); one that leaps farther re-opens the batch structure (each seam-cut
  /// segment compressed separately again — the deviation this rework removes) and
  /// is rejected. Together the two guards make the seam a touch-up, not a plan.
  static bool _seamAnchorGuardAccepts(
      List<int> seams, List<int> boundaries, int farLen, int k) {
    final w = max(1, farLen ~/ (2 * k));
    for (var i = 0; i < seams.length; i++) {
      if ((seams[i] - boundaries[i]).abs() > w) return false;
    }
    return true;
  }

  /// Build L1 segments by cutting [far] at the validated [seams] (each the start
  /// index of a segment after the first). Cover is dense + complete: the union of
  /// segment messages equals [far], with no duplicates and no gaps.
  static List<CompactionSegment> _segmentsFromSeams(
      List<Message> far, List<int> seams) {
    final segments = <CompactionSegment>[];
    var start = 0;
    for (final boundary in seams) {
      if (boundary > start) {
        segments.add(CompactionSegment(messages: far.sublist(start, boundary), summary: true));
        start = boundary;
      }
    }
    if (start < far.length) {
      segments.add(CompactionSegment(messages: far.sublist(start), summary: true));
    }
    return segments;
  }

  /// Advance [foldEnd] to a SAFE segment boundary (spec "Safe segment boundary
  /// choice"): a real user text message, or a terminal assistant message with no
  /// tool_use — never on an assistant message carrying tool_calls. Clamped so the
  /// newest message is never dropped (foldEnd never exceeds length-1).
  static int _alignToSafeBoundary(List<Message> history, int foldEnd) {
    while (foldEnd < history.length - 1 && !_isSafeBoundary(history[foldEnd])) {
      foldEnd++;
    }
    if (foldEnd > history.length) foldEnd = history.length;
    return foldEnd;
  }

  /// True when the message at [m] is a legal segment boundary: real user text, or
  /// a terminal assistant with no tool_use. Never an assistant carrying tool_calls.
  static bool _isSafeBoundary(Message m) {
    if (m.role == 'user') return true;
    if (m.role == 'assistant') {
      return m.toolCallsJson == null || m.toolCallsJson!.isEmpty;
    }
    return false;
  }

  /// Public safety check (spec "Safe segment boundary choice"): lets the runtime
  /// seam selector build the safe-candidate list and lets tests assert the rule.
  /// Mirrors [_isSafeBoundary].
  static bool isSafeBoundary(Message m) => _isSafeBoundary(m);

  /// Raw proxy token total of a verbatim span (deterministic, known pre-send).
  /// The runtime measure→adjust loop uses this as the verbatim cost; summaries'
  /// sizes are only known after the summarization call (⑪.1 real output_tokens).
  static int rawTokens(List<Message> msgs) => ContextEstimator.estimateConversation(msgs);

  /// How many of the OLDEST summary entries roll into ONE level-2 "summary of
  /// summaries" group (design D2/D3/D4): accumulate the oldest entries' MEASURED
  /// [tokens] from the start and cut at the first running sum that EXCEEDS the
  /// threshold [T]. Returns 0 when the whole input never exceeds [T] — the
  /// threshold is the only criterion, so "not enough yet" must be distinguishable
  /// from "enough to roll up" (a count of entries is NOT a criterion). A single
  /// entry already exceeding T yields a group of 1. Pure + deterministic given
  /// measured sizes.
  static int l2GroupCount(List<int> tokens, int T) {
    if (tokens.isEmpty) return 0;
    var acc = 0;
    for (var i = 0; i < tokens.length; i++) {
      acc += tokens[i];
      if (acc > T) return i + 1;
    }
    return 0;
  }

}
