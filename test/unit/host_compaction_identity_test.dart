import 'dart:convert';

import 'package:alias_agent/core/host_execution.dart';
import 'package:alias_agent/core/model_stall_watch.dart';
import 'package:alias_agent/models/agent_type_config.dart';
import 'package:alias_agent/models/app_config.dart';
import 'package:alias_agent/models/message.dart';
import 'package:alias_agent/models/provider_config.dart';
import 'package:alias_agent/services/compaction/model_summary_provider.dart';
import 'package:alias_agent/services/compaction/seam_selector.dart';
import 'package:alias_agent/services/compaction/summary_perspective.dart';
import 'package:alias_agent/services/provider_resolver.dart';
import 'package:flutter_test/flutter_test.dart';

import '../integration/helpers/fake_sidecar.dart';

void main() {
  const provider = ProviderConfig(apiKey: 'dummy', baseUrl: '');
  final resolver = ProviderResolver(
    const AppConfig(version: 1, providers: {'fake': provider}),
  );
  final config = AgentTypeConfig(
    name: 'general',
    provider: 'fake',
    model: 'test-model',
    systemPrompt: '',
    maxContextTokens: 2048,
  );
  late HostExecution host;
  late FakeSidecar sidecar;
  late List<Map<String, Object>> frames;

  void emit(
    String run,
    int sequence,
    String kind, [
    Map<String, dynamic> data = const {},
  ]) {
    host.receive({
      'generation': host.generation,
      'run': run,
      'sequence': sequence,
      'event': {'kind': kind, ...data},
    });
  }

  void reply(String run, String text) {
    emit(run, 1, 'chunk', {'text': text});
    emit(run, 2, 'done', {
      'code': 0,
      'stopReason': 'end_turn',
      'inputTokens': 71,
      'outputTokens': 11,
    });
    emit(run, 3, 'complete');
  }

  setUp(() {
    frames = [];
    sidecar = FakeSidecar();
  });

  tearDown(() {
    host.disconnect();
    expect(sidecar.sendRequests, isEmpty);
    expect(ModelStallWatch.instance.inFlightCount, 0);
  });

  test(
    'seam and structured summary use hosted budget, gateway and evidence',
    () async {
      // Shared with Rust's v1_snapshot_round_trips_non_bmp_offsets_and_quoted_markers.
      final legacy = SummaryPerspective.fromParts(
        memberId: 'one',
        name: '小林',
        parts: [
          '🐞 你[小林]。',
          {'self': '你'},
          '答应。',
          {'self': 'You'},
        ],
      );
      expect(
        legacy.toJson()['digest'],
        '475a11be967871ea452738c7f7a31ee29461ca77df12a003999a06b5bd92a3db',
      );
      final methods = <String>[];
      final gateways = <Map<String, dynamic>>[];
      HostExecution.active = host = HostExecution('epoch', (frame) {
        if (frame['action'] != 'start') return;
        final run = frame['run'] as String;
        final payload = frame['payload'] as Map;
        final arguments = payload['arguments'] as Map<String, dynamic>;
        if (payload['operation'] == 'gateway.turn') {
          gateways.add(arguments);
          reply(
            run,
            gateways.length == 1
                ? '{"seams":[1]}'
                : jsonEncode(legacy.typedParts),
          );
          return;
        }
        final method = arguments['method'] as String;
        methods.add(method);
        final args = arguments['args'] as Map;
        final Map<String, dynamic> response;
        switch (method) {
          case 'plan.safe':
            response = {
              'indexes': [1],
            };
          case 'plan.budget':
            response = {
              'systemTokens': 10,
              'toolTokens': 1,
              'messageTokens': 60,
              'imageCount': 0,
              'imageTokens': 0,
              'reservedOutputTokens': 103,
              'outputSource': 'estimatedDefault',
              'inputTokens': 71,
              'excessTokens': 0,
              'fits': true,
            };
          case 'identity.generate':
          case 'identity.restore':
            if (method == 'identity.generate') {
              expect(args['authors'], [null, 'one']);
              expect(args['parts'], legacy.typedParts);
            } else {
              expect(args['metadata'], legacy.toJson());
            }
            response = {
              'metadata': legacy.toJson(),
              'text': legacy.text,
              'actionText': legacy.actionText,
              'parts': legacy.typedParts,
            };
          default:
            throw StateError('unexpected host operation $method');
        }
        emit(run, 1, 'compactionResult', {'result': response});
        emit(run, 2, 'complete');
      });
      const history = [
        Message(
          id: '1',
          sessionId: 's',
          role: 'user',
          content: 'request',
          createdAt: 0,
        ),
        Message(
          id: '2',
          sessionId: 's',
          role: 'assistant',
          author: 'one',
          content: '答应。',
          createdAt: 1,
        ),
      ];
      final seams = ModelSeamSelector(sidecar: sidecar, resolver: resolver);
      await seams.ensure(far: history, k: 2, config: config);
      expect(seams.memoizedSeams(far: history, k: 2), [1]);
      final result =
          await ModelSummaryProvider(
            sidecar: sidecar,
            resolver: resolver,
          ).summarizeWithinWindow(
            config: config,
            contextWindow: 2048,
            folded: history,
            perspectiveMemberId: 'one',
            perspectiveName: '小林',
          );
      expect(result.tokens, 11);
      expect(result.inputTokens, 71);
      expect(result.text, legacy.text);
      final restored = await SummaryPerspective.restoreAsync(
        result.text,
        'one',
        result.perspective!.toJson(),
      );
      expect(await restored!.actionTextAsync(), '🐞 你[小林]。你答应。You');
      expect(await restored.typedPartsAsync(), legacy.typedParts);
      expect(methods, [
        'plan.safe',
        'plan.budget',
        'plan.budget',
        'identity.generate',
        'identity.restore',
      ]);
      expect(gateways, hasLength(2));
      for (final request in gateways) {
        expect(request['thinkingMode'], 'summary');
        expect(request['toolsJson'], '[]');
      }
    },
  );

  test('cancelling one handle leaves other hosted work intact', () async {
    HostExecution.active = host = HostExecution('epoch', frames.add);
    Future<String> start(String handle) async {
      final result = await CompactionModelRequest.run(
        sidecar: sidecar,
        handle: handle,
        provider: provider,
        config: config,
        systemPrompt: '',
        messages: const [],
      );
      return result.text;
    }

    final cancelled = expectLater(start('first'), throwsStateError);
    final other = start('second');
    expect(ModelStallWatch.instance.inFlightCount, 2);
    CompactionModelRequest.cancel('first');
    expect(frames.where((f) => f['action'] == 'cancel').single['run'], '1');
    emit('1', 1, 'error', {'code': 'cancelled'});
    reply('2', 'completed');
    await cancelled;
    expect(await other, 'completed');
    CompactionModelRequest.cancel('second');
    expect(frames.where((f) => f['action'] == 'cancel'), hasLength(1));
  });
}
