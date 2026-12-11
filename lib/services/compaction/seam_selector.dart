import 'dart:convert';

import '../../core/model_stall_watch.dart';
import '../../models/agent_type_config.dart';
import '../../models/message.dart';
import '../logging.dart';
import '../provider_resolver.dart';
import '../sidecar_bridge.dart';
import 'compaction_plan.dart';
import 'request_budget.dart';

/// Selects the interior level-1 seams of a far span (design D5 option A:
/// "AI picks the topic seam"). This is the ONLY LLM-assisted point that may move
/// a boundary seam; it is memoized (content-hash keyed) so a rebuild reproduces
/// the same selection and tests stay deterministic.
///
/// Split into an async [ensure] (runs the LLM once, populates the memo) and a
/// synchronous [memoizedSeams] (cold read during the pure buildTree pass). The
/// runtime calls [ensure] BEFORE buildTree, then passes
/// `(far, k) => memoizedSeams(far: far, k: k) ?? const []` as the
/// `L1SeamChooser` — a cold/empty memo simply falls back to the arithmetic-safe
/// skeleton inside buildTree (never splits a tool round, never changes the fold
/// count).
abstract class SeamSelector {
  /// Populate the seam memo for `(far, k)`. Runs the LLM on a cache miss; on any
  /// LLM/parse failure it stores an empty list (so buildTree deterministically
  /// falls back to arithmetic seats) rather than re-calling the model every turn.
  Future<void> ensure({
    required List<Message> far,
    required int k,
    required AgentTypeConfig config,
    /// 被压缩会话的上下文句柄（change add-context-handles）：分缝请求也必须落在
    /// 这个会话自己的上下文上。
    String? sessionId,
  });

  /// Synchronously read the memoized seam indices (k-1 interior starts) for
  /// `(far, k)`; null when [ensure] has never run for this exact key.
  List<int>? memoizedSeams({required List<Message> far, required int k});

  /// Count of actual model seam-selection calls made (assert that a rebuild uses
  /// the cache and does NOT re-call the LLM).
  int get llmCallCount;
}

/// The production [SeamSelector]: routes a single seam-selection request through
/// the model gateway on the summary profile (thinking disabled), parsing a
/// `{"seams":[i...]}` JSON list of k-1 safe-candidate indices.
class ModelSeamSelector implements SeamSelector {
  final ISidecar _sidecar;
  final ProviderResolver _resolver;
  final Map<String, List<int>> _memo = {};
  int _llmCalls = 0;

  ModelSeamSelector({
    required ISidecar sidecar,
    required ProviderResolver resolver,
  })  : _sidecar = sidecar,
        _resolver = resolver;

  @override
  int get llmCallCount => _llmCalls;

  /// Content-hash key: the far span's identity (ordinal, role, content) + the
  /// target segment count [k]. Two spans that are textually identical fold to
  /// the same seams.
  static String _key(List<Message> far, int k) {
    final buf = StringBuffer();
    for (var i = 0; i < far.length; i++) {
      final m = far[i];
      buf.write('$i|${m.role}|${m.content.length}:${m.content}|tc=${m.toolCallsJson} ');
    }
    return '${buf.toString().hashCode}|k=$k';
  }

  @override
  List<int>? memoizedSeams({required List<Message> far, required int k}) {
    return _memo[_key(far, k)];
  }

  @override
  Future<void> ensure({
    required List<Message> far,
    required int k,
    required AgentTypeConfig config,
    String? sessionId,
  }) => ensureWithinWindow(
        far: far,
        k: k,
        config: config,
        contextWindow: config.maxContextTokens ?? 0,
        sessionId: sessionId,
      );

  Future<void> ensureWithinWindow({
    required List<Message> far,
    required int k,
    required AgentTypeConfig config,
    required int contextWindow,
    String? sessionId,
  }) async {
    final key = _key(far, k);
    // Warm memo → no LLM call.
    if (_memo.containsKey(key)) return;

    final provider = _resolver.resolve(config.provider);
    if (provider == null || far.length < 2 || k < 2) {
      _memo[key] = const [];
      return;
    }

    // Safe candidate seams: interior indices (1..far.length-1) at a safe
    // boundary (real user text / terminal assistant with no tool_use — never an
    // assistant carrying tool_calls). The model picks k-1 of these.
    final candidates = <int>[
      for (var i = 1; i < far.length; i++)
        if (CompactionEngine.isSafeBoundary(far[i])) i,
    ];
    if (candidates.length < k - 1) {
      // Not enough safe seams to split into k segments → stay on the skeleton.
      _memo[key] = const [];
      return;
    }

    final count = k - 1;
    final prompt = StringBuffer()
      ..writeln('请为对话摘要选择话题分缝的边界。')
      ..writeln('下面这段对话将被压缩成 $k 段，因此请从中选出恰好 $count 个内部边界位置'
          '（区间内的消息下标），把它切成 $k 个话题连贯的片段。')
      ..writeln('只有下面这些下标是安全边界；请从这些下标中按递增顺序选出恰好 '
          '$count 个不同下标：')
      ..writeln('$candidates')
      ..writeln('不要重排、不要选列表之外的下标、不要编造下标。')
      ..writeln('只输出 JSON，例如 {"seams":[2,7]}。')
      ..writeln('--- 对话区间 ---');
    for (var i = 0; i < far.length; i++) {
      prompt.writeln('[$i] ${far[i].role.toUpperCase()}: ${far[i].content}');
    }

    const systemPrompt =
        '你是 AliasAgent 的对话分缝器。给定一段消息区间和一组安全边界下标，请挑选话题分缝。';
    final messages = <Map<String, dynamic>>[
      {'role': 'user', 'content': prompt.toString()},
    ];
    final budget = RequestBudget.estimate(
      contextWindow: contextWindow,
      thinkingMode: 'summary',
      systemPrompt: systemPrompt,
      toolsJson: '[]',
      messages: messages,
    );
    debugPrint('[OBS] seam budget ${budget.diagnostic}');
    if (!budget.fits) {
      _memo[key] = const [];
      return;
    }

    var text = StringBuffer();
    int? doneCode;
    // 分缝请求也是一种「在途模型请求」（用途归到「摘要」这一族）：上游无声不断连时
    // 这行 WARN 要能点名它，而不是只看到「压缩很慢」（change `core-health-watchdog` 4.1）。
    final stallTicket = ModelStallWatch.instance.begin(
      provider: config.provider,
      model: config.model,
      purpose: kModelStallPurposeSummary,
    );
    try {
      _llmCalls++;
      await _sidecar.sendMessage(
        handle: sessionId ?? '',
        apiKey: provider.apiKey,
        baseUrl: provider.baseUrl,
        model: config.model,
        systemPrompt: systemPrompt,
        messagesJson: jsonEncode(messages),
        toolsJson: '[]',
        thinkingMode: 'summary', // summary profile: thinking disabled, no max_tokens sent
        thinkingEffort: '',
        onChunk: (t) {
          stallTicket.noteBytes(t.length);
          text.write(t);
        },
        onToolCall: (_) {},
        onDone: (code, err, stop, inTok, outTok) {
          stallTicket.end();
          doneCode = code;
          debugPrint('[OBS] seam in=$inTok/out=$outTok');
        },
      );
    } catch (_) {
      _memo[key] = const [];
      return;
    } finally {
      stallTicket.end();
    }

    if (doneCode != 0) {
      _memo[key] = const []; // LLM failed → deterministic fallback, cache it
      return;
    }

    final seams = _parseSeams(text.toString());
    if (seams == null || seams.length != count || !_isValid(seams, far)) {
      _memo[key] = const []; // unparseable/wrong-count/invalid → fallback skeleton, cache it
      return;
    }
    _memo[key] = seams;
  }

  /// Extract a `{"seams":[...]}` JSON list: the chosen interior seam indices.
  static List<int>? _parseSeams(String text) {
    final start = text.indexOf('{');
    if (start < 0) return null;
    final end = text.indexOf('}', start);
    if (end < 0) return null;
    try {
      final obj = jsonDecode(text.substring(start, end + 1));
      final raw = (obj as Map<String, dynamic>)['seams'];
      if (raw is! List) return null;
      return raw.map((e) => e is num ? e.toInt() : null).whereType<int>().toList();
    } catch (_) {
      return null;
    }
  }

  /// Seam must be strictly increasing, interior, and every chosen index must be a
  /// SAFE boundary (mirrors CompactionEngine._normalizeSeams).
  static bool _isValid(List<int> seams, List<Message> far) {
    var prev = 0;
    for (final s in seams) {
      if (s <= prev || s >= far.length) return false;
      if (!CompactionEngine.isSafeBoundary(far[s])) return false;
      prev = s;
    }
    return true;
  }
}

extension BudgetedSeamSelector on SeamSelector {
  Future<void> ensureWithinWindow({
    required List<Message> far,
    required int k,
    required AgentTypeConfig config,
    required int contextWindow,
    String? sessionId,
  }) {
    final selector = this;
    if (selector is ModelSeamSelector) {
      return selector.ensureWithinWindow(
        far: far,
        k: k,
        config: config,
        contextWindow: contextWindow,
        sessionId: sessionId,
      );
    }
    return ensure(far: far, k: k, config: config, sessionId: sessionId);
  }
}

/// A deterministic [SeamSelector] for hermetic tests: returns a fixed seam list
/// without any I/O, and counts [ensure] calls (for the memo-rebuild test).
class FakeSeamSelector implements SeamSelector {
  final Map<String, List<int>> _memo = {};
  int _ensures = 0;

  /// The seams returned/recorded for every key, when non-null.
  final List<int>? fixedSeams;

  FakeSeamSelector({this.fixedSeams});

  @override
  int get llmCallCount => _ensures;

  @override
  Future<void> ensure({
    required List<Message> far,
    required int k,
    required AgentTypeConfig config,
    String? sessionId,
  }) async {
    final key = ModelSeamSelector._key(far, k);
    // Short-circuit a warm memo so llmCallCount counts CACHE-MISS builds only
    // (interface contract), mirroring ModelSeamSelector.
    if (_memo.containsKey(key)) return;
    _ensures++;
    _memo[key] = fixedSeams ?? const [];
  }

  @override
  List<int>? memoizedSeams({required List<Message> far, required int k}) {
    return _memo[ModelSeamSelector._key(far, k)];
  }
}
