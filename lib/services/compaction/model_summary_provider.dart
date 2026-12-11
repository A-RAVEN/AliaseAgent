import 'dart:convert';

import '../../core/model_stall_watch.dart';
import '../context_estimator.dart';
import '../logging.dart';
import '../provider_resolver.dart';
import '../sidecar_bridge.dart';
import '../../models/agent_type_config.dart';
import '../../models/message.dart';
import 'compaction_plan.dart';
import 'request_budget.dart';
import 'summary_provider.dart';
import 'summary_reference.dart';

/// Summary instruction appended as the final user message of a summarization
/// request. Ask for a structured, lossless-enough summary: keep the decision
/// chain, tool inputs (re-execution keys / absolute paths), and outcomes; no
/// fabricated thinking/tool_use blocks (the model only writes text).
const String kSummarizeInstruction =
    '请把上面的对话总结成一段供未来模型轮次使用的摘要。必须保留：'
    '(1) 用户的总体目标与约束；(2) 每个决定及其推理；(3) 每次工具调用的名称与输入'
    '（包括绝对文件路径——这些是再执行钥匙）；(4) 每个工具结果的成功/失败结论；'
    '(5) 创建或修改过的工作区/文件；(6) 任何「不要动 X」类的硬性不变量。'
    '务必一字不差地保留每一个绝对路径/再执行钥匙——无论它出现在工具调用的 input 里，'
    '还是对话正文里，都要原样写下，绝不改写、概括或丢弃路径。'
    '请用与对话正文相同的语言输出摘要（对话主要是中文就用中文，主要是英文就用英文）。'
    '只输出纯文本：不要 thinking 块、不要 tool_use 块、不要 tool_result 块。精简但完整。';

/// 参考上下文的抬头：这一段只用来解析指代与判断"什么已经说过了"，不许被总结。
const String kReferenceContextHeader = '【参考上下文 · 不要总结】';

/// 待压缩原文的抬头（只在这次带了参考上下文时才出现）。
const String kSummarizeTextHeader = '【待压缩原文 · 只总结这一段】';

/// 没有参考上下文时用的 system —— **与过去逐字相同**。
const String kSummarySystemPrompt =
    '你是 AliasAgent 的对话摘要器。请忠实、精简地用纯文本总结此前的对话。'
    '请用与对话正文相同的语言输出摘要。';

/// 带了参考上下文时追加到 system 后面的禁令句（追加，不替换 —— 上面那两句必须留着）。
const String kReferenceOnlyProhibition =
    '用户消息里会给你一段【参考上下文】和一段【待压缩原文】：参考上下文只用来解析指代、'
    '判断什么已经说过了，严禁把它的内容写进摘要；摘要只写【待压缩原文】里的信息。';

/// 摘要正文偶尔会把渲染用的角色前缀抄进开头（2026-10-03 实测：5 条一级摘要里 3 条以
/// `ASSISTANT` / `ASSISTANT:` 开头）。这里只削掉这一种形态，不动正文本身：
///   `ASSISTANT: 用户目标…` → `用户目标…`；`ASSISTANT本次…` → `本次…`
/// 两种会被保留的情形：英文正文以 `ASSISTANT ` 开头（后面是空格 + 英文，属于正常措辞）、
/// 以及标签出现在正文中间（只削开头）。
String stripLeadingRoleLabel(String text) {
  final withColon = RegExp(r'^\s*(?:USER|ASSISTANT|SYSTEM)\s*[:：]\s*').firstMatch(text);
  if (withColon != null) return text.substring(withColon.end);
  final glued = RegExp(r'^\s*(?:USER|ASSISTANT|SYSTEM)(?=[\u4e00-\u9fff])').firstMatch(text);
  if (glued != null) return text.substring(glued.end);
  return text;
}

/// The production [SummaryProvider]: routes a summarization request through the
/// model gateway on the summary profile (thinking disabled; the request carries NO
/// max_tokens — the output length is the model/endpoint default; see the "summary"
/// mode in model_gateway.cpp), collecting the output text.
class ModelSummaryProvider implements SummaryProvider {
  final ISidecar _sidecar;
  final ProviderResolver _resolver;

  ModelSummaryProvider({
    required ISidecar sidecar,
    required ProviderResolver resolver,
  })  : _sidecar = sidecar,
        _resolver = resolver;

  @override
  Future<SummaryResult> summarize({
    required List<Message> folded,
    required AgentTypeConfig config,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) => summarizeWithinWindow(
        folded: folded,
        config: config,
        reference: reference,
        sessionId: sessionId,
        systemPromptSuffix: systemPromptSuffix,
        contextWindow: config.maxContextTokens ?? 0,
      );

  Future<SummaryResult> summarizeWithinWindow({
    required List<Message> folded,
    required AgentTypeConfig config,
    required int contextWindow,
    bool Function()? isAborted,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) async {
    _SummaryInput inputFor(List<Message> messages, List<SummaryReference> refs) =>
        _SummaryInput(
          'L1',
          contextWindow,
          [
            refs.isEmpty
                ? kSummarySystemPrompt
                : kSummarySystemPrompt + kReferenceOnlyProhibition,
            if (systemPromptSuffix != null && systemPromptSuffix.isNotEmpty)
              systemPromptSuffix,
          ].join('\n'),
          _summaryMessages(messages, refs),
        );

    var usedReferences = reference;
    var input = inputFor(folded, usedReferences);
    if (!input.budget.fits && reference.isNotEmpty) {
      for (final refs in [
        if (reference.length > 1)
          for (final ref in reference.reversed) [ref],
        const <SummaryReference>[],
      ]) {
        input.report();
        usedReferences = refs;
        input = inputFor(folded, refs);
        if (input.budget.fits) break;
      }
    }
    final inputs = input.budget.fits
        ? [input]
        : _batchInputs(
            input,
            [
              for (var i = 1; i < folded.length; i++)
                if (CompactionEngine.isSafeBoundary(folded[i])) i,
              folded.length,
            ],
            (start, end) => inputFor(folded.sublist(start, end), const []),
          );
    final foldedImages = _countImages(folded);
    return _summarizeInputs(
      inputs,
      config,
      sessionId,
      level: 1,
      isAborted: isAborted,
      usedReferences: List.unmodifiable(usedReferences),
      suffix: summaryImageOmissionNote(foldedImages),
    );
  }

  static List<Map<String, dynamic>> _summaryMessages(
      List<Message> folded, List<SummaryReference> reference) {
    // Build the conversation to summarize: folded messages (oldest → newest) as
    // plain role-qualified transcript + the summarize instruction. Tool rounds
    // are represented inline (assistant tool_use + derived user tool_result) so
    // the model sees a coherent alternation and the re-execution keys.
    //
    // With a reference context (design D2) the request gets TWO extra pieces, and
    // both are load-bearing: the reference travels as its own message with its own
    // header (so the model can tell "background" from "what to summarize"), and the
    // text-to-summarize gets a header too. Without a reference the request is
    // exactly what it always was — same system, same messages, no headers.
    final summaryMessages = <Map<String, dynamic>>[];
    if (reference.isEmpty) {
      for (final m in folded) {
        summaryMessages.add({'role': m.role, 'content': _messageText(m)});
        if (m.role == 'assistant' && m.toolCallsJson != null && m.toolCallsJson!.isNotEmpty) {
          // Synthetic user(tool_result) round, inlined: tool name + input + result.
          summaryMessages.add({'role': 'user', 'content': _toolRoundText(m)});
        }
      }
    } else {
      summaryMessages.add({'role': 'user', 'content': _referenceBlock(reference)});
      final buf = StringBuffer()..writeln(kSummarizeTextHeader);
      for (final m in folded) {
        buf.writeln(_messageText(m));
        if (m.role == 'assistant' && m.toolCallsJson != null && m.toolCallsJson!.isNotEmpty) {
          buf.writeln(_toolRoundText(m));
        }
      }
      summaryMessages.add({'role': 'user', 'content': buf.toString().trimRight()});
    }
    summaryMessages.add({'role': 'user', 'content': kSummarizeInstruction});

    return summaryMessages;
  }

  /// 数一批被折叠消息里有多少张图：用户消息的 `attachments` 加上工具轮里的 `image`。
  static int _countImages(List<Message> folded) {
    var count = 0;
    for (final m in folded) {
      count += m.attachments.length + m.attachmentIds.toSet().length;
      final toolCalls = m.toolCallsJson;
      if (toolCalls != null && toolCalls.contains('"image"')) {
        try {
          final decoded = jsonDecode(toolCalls);
          if (decoded is List) {
            for (final entry in decoded) {
              if (entry is Map && entry['image'] != null) count++;
            }
          }
        } catch (_) {
          // 解不动就当没有图：这里只影响一句提示文字，不该让摘要失败
        }
      }
    }
    return count;
  }

  @override
  Future<SummaryResult> summarizeText({
    required String text,
    required AgentTypeConfig config,
    String? sessionId,
  }) => summarizeTextBatches(
        parts: [text],
        config: config,
        sessionId: sessionId,
        contextWindow: config.maxContextTokens ?? 0,
      );

  Future<SummaryResult> summarizeTextBatches({
    required List<String> parts,
    required AgentTypeConfig config,
    required int contextWindow,
    bool Function()? isAborted,
    String? sessionId,
  }) async {
    _SummaryInput inputFor(int start, int end) {
      final joined = parts.sublist(start, end).join('\n\n');
      return _SummaryInput(
        'L2',
        contextWindow,
        '你是 AliasAgent 的对话摘要器。请忠实、精简地用纯文本总结提供的这些摘要。'
        '请用与对话正文相同的语言输出摘要。',
        [
          {'role': 'user', 'content': '$joined\n\n$kSummarizeInstruction'},
        ],
      );
    }

    final input = inputFor(0, parts.length);
    final inputs = input.budget.fits
        ? [input]
        : _batchInputs(input, [for (var i = 1; i <= parts.length; i++) i], inputFor);
    return _summarizeInputs(
      inputs, config, sessionId, level: 2, isAborted: isAborted,
    );
  }

  // Plan every batch before dispatch so an oversized indivisible unit leaves
  // the whole source span untouched and costs no partial model calls.
  static List<_SummaryInput> _batchInputs(
    _SummaryInput full,
    List<int> ends,
    _SummaryInput Function(int start, int end) inputFor,
  ) {
    full.report();
    final chunks = <_SummaryInput>[];
    var start = 0;
    var firstEnd = 0;
    while (firstEnd < ends.length) {
      var best = inputFor(start, ends[firstEnd]);
      if (!best.budget.fits) {
        best.report();
        throw StateError('Summary capacity exceeded (${best.budget.diagnostic})');
      }
      // For fixed instructions each added whole source unit increases input
      // cost. Find the longest legal prefix without rendering every prefix.
      var bestEnd = firstEnd;
      var low = firstEnd + 1;
      var high = ends.length - 1;
      while (low <= high) {
        final middle = (low + high) ~/ 2;
        final candidate = inputFor(start, ends[middle]);
        if (candidate.budget.fits) {
          bestEnd = middle;
          best = candidate;
          low = middle + 1;
        } else {
          high = middle - 1;
        }
      }
      chunks.add(best);
      start = ends[bestEnd];
      firstEnd = bestEnd + 1;
    }
    return chunks;
  }

  Future<SummaryResult> _summarizeInputs(
    List<_SummaryInput> inputs,
    AgentTypeConfig config,
    String? sessionId, {
    required int level,
    bool Function()? isAborted,
    List<SummaryReference>? usedReferences,
    String suffix = '',
  }) async {
    final provider = _resolver.resolve(config.provider);
    if (provider == null) {
      throw StateError('provider "${config.provider}" not found — cannot summarize');
    }
    final parts = <String>[];
    var totalOutput = 0;
    var measured = false;
    var totalInput = 0;
    for (final input in inputs) {
      if (isAborted?.call() ?? false) {
        throw StateError('Summary cancelled');
      }
      input.report();
      final out = StringBuffer();
      int? doneCode;
      String? stopReason;
      String doneErr = '';
      int outTokens = 0;
      int inTokens = 0;
      final stallTicket = ModelStallWatch.instance.begin(
        provider: config.provider,
        model: config.model,
        purpose: kModelStallPurposeSummary,
      );
      try {
        await _sidecar.sendMessage(
          handle: sessionId ?? '',
          apiKey: provider.apiKey,
          baseUrl: provider.baseUrl,
          model: config.model,
          systemPrompt: input.systemPrompt,
          messagesJson: jsonEncode(input.messages),
          toolsJson: '[]',
          thinkingMode: 'summary',
          thinkingEffort: '',
          onChunk: (t) {
            stallTicket.noteBytes(t.length);
            out.write(t);
          },
          onToolCall: (_) {},
          onDone: (code, err, stop, inTok, outTok) {
            stallTicket.end();
            doneCode = code;
            stopReason = stop;
            doneErr = err ?? '';
            outTokens = outTok ?? 0;
            inTokens = inTok ?? 0;
          },
        );
      } finally {
        stallTicket.end();
      }
      debugPrint('[OBS] summary in=$inTokens/out=$outTokens (level-$level)');
      final content = _completedText(level, out, doneCode, doneErr, stopReason);
      parts.add(content);
      totalInput += inTokens;
      measured |= outTokens > 0;
      totalOutput += outTokens > 0 ? outTokens : ContextEstimator.estimateTokens(content);
    }
    final text = parts.join('\n\n') + suffix;
    return SummaryResult(
      text: text,
      tokens: measured
          ? totalOutput + parts.length - 1 +
                (suffix.isEmpty ? 0 : ContextEstimator.estimateTokens(suffix))
          : ContextEstimator.estimateTokens(text),
      inputTokens: totalInput,
      usedReferences: usedReferences,
    );
  }

  static String _completedText(
      int level, StringBuffer output, int? code, String error, String? reason) {
    if (code != 0 || reason != 'end_turn') {
      throw StateError('L$level summarization incomplete '
          '(code=$code, stop_reason=$reason): $error');
    }
    final content = stripLeadingRoleLabel(output.toString().trim()).trim();
    if (content.isEmpty) {
      throw StateError('L$level summarization returned empty content');
    }
    return content;
  }

  /// Render the reference context as its own message body: header + one block per
  /// carried summary, each block labelled with the sequence range it covers (so the
  /// model can judge whether that reference is really "before" the batch).
  static String _referenceBlock(List<SummaryReference> reference) {
    final buf = StringBuffer()..writeln(kReferenceContextHeader);
    for (final r in reference) {
      buf.writeln('[第 ${r.coveredMinSeq}..${r.coveredMaxSeq} 段摘要（层级 ${r.level}）]');
      buf.writeln(r.text);
    }
    return buf.toString().trimRight();
  }

  /// Render a message's content for the summarizer (plain text transcript).
  static String _messageText(Message m) {
    final buf = StringBuffer();
    buf.write('${m.role.toUpperCase()}: ${m.content}');
    if (m.thinkingJson != null && m.thinkingJson!.isNotEmpty) {
      buf.write('\n[thinking]\n${m.thinkingJson}');
    }
    return buf.toString();
  }

  /// Render an assistant tool round (its tool_use + result payload) inline.
  static String _toolRoundText(Message m) {
    final buf = StringBuffer();
    buf.write('[tool round]\n');
    try {
      final calls = jsonDecode(m.toolCallsJson!) as List<dynamic>;
      for (final c in calls) {
        final tc = c as Map<String, dynamic>;
        final name = tc['toolName'] ?? tc['name'] ?? '?';
        final input = tc['input'] ?? {};
        final result = tc['result'] ?? tc['resultPreview'] ?? '';
        buf.write('- $name<input=${jsonEncode(input)}> -> $result\n');
      }
    } catch (e) {
      buf.write('[unparseable tool_calls json]\n');
    }
    return buf.toString();
  }
}

class _SummaryInput {
  final String phase;
  final String systemPrompt;
  final List<Map<String, dynamic>> messages;
  final RequestBudget budget;

  _SummaryInput(this.phase, int contextWindow, this.systemPrompt, this.messages)
      : budget = RequestBudget.estimate(
          contextWindow: contextWindow,
          thinkingMode: 'summary',
          systemPrompt: systemPrompt,
          toolsJson: '[]',
          messages: messages,
        );

  void report() => debugPrint('[OBS] $phase summary budget ${budget.diagnostic}');
}

extension BudgetedSummaryProvider on SummaryProvider {
  Future<SummaryResult> summarizeWithinWindow({
    required List<Message> folded,
    required AgentTypeConfig config,
    required int contextWindow,
    bool Function()? isAborted,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) {
    final provider = this;
    if (provider is ModelSummaryProvider) {
      return provider.summarizeWithinWindow(
        folded: folded,
        config: config,
        contextWindow: contextWindow,
        isAborted: isAborted,
        reference: reference,
        sessionId: sessionId,
        systemPromptSuffix: systemPromptSuffix,
      );
    }
    return summarize(
      folded: folded,
      config: config,
      reference: reference,
      sessionId: sessionId,
      systemPromptSuffix: systemPromptSuffix,
    );
  }

  Future<SummaryResult> summarizeTextBatches({
    required List<String> parts,
    required AgentTypeConfig config,
    required int contextWindow,
    bool Function()? isAborted,
    String? sessionId,
  }) {
    final provider = this;
    if (provider is ModelSummaryProvider) {
      return provider.summarizeTextBatches(
        parts: parts,
        config: config,
        contextWindow: contextWindow,
        isAborted: isAborted,
        sessionId: sessionId,
      );
    }
    return summarizeText(
      text: parts.join('\n\n'),
      config: config,
      sessionId: sessionId,
    );
  }
}

/// A deterministic fake for tests: returns a fixed summary without any I/O so
/// the fold plan/projection can be asserted without a live model.
class FakeSummaryProvider implements SummaryProvider {
  String text;

  /// Records the folded span passed in (for assertions).
  List<Message>? lastFolded;

  /// 记录**每一次** summarize 收到的参考上下文（按调用顺序），用来断言"参考真的
  /// 从 main.dart 一路传到了 provider"—— 只测挑选函数是测不到接线的。
  final List<List<SummaryReference>> referencesPerCall = [];

  /// 最近一次 summarize 收到的参考。
  List<SummaryReference> get lastReference =>
      referencesPerCall.isEmpty ? const [] : referencesPerCall.last;

  /// 每次 summarize 收到的系统文本追加段（组摘要的归属纪律）。
  final List<String?> systemPromptSuffixes = [];

  /// Records the joined level-1 texts passed into the 2-pass summarizeText.
  String? lastSummarizeText;

  /// Count of summarizeText (2-pass) calls made.
  int summarizeTextCalls = 0;

  FakeSummaryProvider({this.text = '前文摘要:用户要求读取文件并完成分析。'});

  @override
  Future<SummaryResult> summarize({
    required List<Message> folded,
    required AgentTypeConfig config,
    List<SummaryReference> reference = const [],
    String? sessionId,
    String? systemPromptSuffix,
  }) async {
    lastFolded = List.of(folded);
    referencesPerCall.add(List.of(reference));
    systemPromptSuffixes.add(systemPromptSuffix);
    return SummaryResult(text: text, tokens: ContextEstimator.estimateTokens(text));
  }

  @override
  Future<SummaryResult> summarizeText({
    required String text,
    required AgentTypeConfig config,
    String? sessionId,
  }) async {
    summarizeTextCalls++;
    lastSummarizeText = text;
    return SummaryResult(text: text, tokens: ContextEstimator.estimateTokens(text));
  }
}
