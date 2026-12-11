part of 'group_owner_live_support.dart';

const _perspectiveQuote = '引语样例（无待办）：“你[阿岚]，你[小林]。”';

SummaryPerspective _perspectiveFixture(String member, String name) {
  final owner = name == '阿岚';
  final ownFile = owner ? 'plan.md' : 'result.md';
  final otherName = owner ? '小林' : '阿岚';
  final otherFile = owner ? 'result.md' : 'plan.md';
  return SummaryPerspective.fromParts(
    memberId: member,
    name: name,
    parts: [
      '用户要求各自把负责的文件写成 READY，并先记录各位的承诺。',
      {'self': '你'},
      '说：“我来写 $ownFile。”$otherName说：“我来写 $otherFile。”'
          '尚无写入记录。$_perspectiveQuote',
    ],
  );
}

String _voiceDigest(Object value) =>
    sha256.convert(utf8.encode(jsonEncode(value))).toString();

// Limit conversion to unquoted self references in the frozen Chinese corpus.
String _readbackBody(String body, String name) {
  final self = '你[$name]';
  final tokens = RegExp(
    r'“[^”]*”|「[^」]*」|『[^』]*』|‘[^’]*’|"[^"\n]*"|`[^`\n]*`|' +
        RegExp.escape(self),
  );
  return body.replaceAllMapped(tokens, (m) => m[0] == self ? '你' : m[0]!);
}

Future<int> _publishReadback(
  _LiveRig rig,
  String group,
  String member,
  List<Message> messages,
  String text,
  int level,
  List<int> dependencies,
  String model, {
  SummaryPerspective? perspective,
}) async {
  final summary = SummaryResult(text: text, tokens: (text.length + 3) ~/ 4);
  return (await rig.core.summaryNodeRepo.publish(
    sessionId: group,
    memberId: member,
    level: level,
    sources: messages,
    summaryJson: perspective == null
        ? _qualitySummary(summary, messages.length, level)
        : jsonEncode({
            'role': 'user',
            kSummaryTokenCostIncludesLocalNote: true,
            'content': [
              {'type': 'text', 'text': text},
            ],
            'perspective': perspective.toJson(),
          }),
    tokenCost: summary.tokens,
    model: model,
    dependencyIds: dependencies,
    isCurrent: () => true,
  )).id;
}

void registerCompactionReadbackExperiment() {
  test('readback preserves quotations, code and other identities', () {
    expect(
      _readbackBody('你[阿岚]说：“你[阿岚]” 「你[阿岚]」 `你[阿岚]` 你[小林] [路径]', '阿岚'),
      '你说：“你[阿岚]” 「你[阿岚]」 `你[阿岚]` 你[小林] [路径]',
    );
  });
  final out = Platform.environment['ALIAS_VOICE_EVIDENCE'];
  if (out == null) return;
  final auditMode = Platform.environment['ALIAS_READBACK_AUDIT'];
  final tracing = auditMode == 'trace';
  final production = auditMode == 'perspective';
  final audit = tracing || production || auditMode == 'split';
  final legacy =
      !production && Platform.environment['ALIAS_VOICE_LEGACY_ENVELOPE'] == '1';
  final archive = File(
    'Docs/experiments/2026-12-11-compaction-anchor/evidence.jsonl',
  );
  final inputs = archive
      .readAsLinesSync()
      .map((s) => jsonDecode(s) as Map)
      .where((r) => r['arm'] == 'L2-anchor-tagged')
      .toList();
  if (inputs.length != 9) {
    throw StateError('Expected nine frozen group histories');
  }
  final cfg = ConfigService.load().config!;
  final original =
      cfg.agentTypes['quality'] ??
      cfg.agentTypes['general'] ??
      (production ? cfg.agentTypes['voice'] : null);
  if (original == null) {
    throw StateError(
      'Set ALIASAGENT_LIVE_CONFIG to an isolated DeepSeek configuration',
    );
  }
  final template = AgentTypeConfig(
    name: 'voice',
    provider: original.provider,
    model: original.model,
    maxContextTokens: 16000,
    compactionThresholdPercent: 1,
    tools: const ['read_file', 'write_file'],
    systemPrompt: '你是工作群中的成员。根据群内分工完成任务，如实报告进展。',
  );
  final config = cfg.copyWith(
    providers: {
      original.provider: cfg.providers[original.provider]!.copyWith(models: []),
    },
    agentTypes: {'voice': template},
  );
  for (var rep = 0; rep < (tracing ? 1 : 3); rep++) {
    for (final (index, source) in inputs.indexed) {
      if (audit && source['scenario'] != 'split') continue;
      if (production &&
          source['key'] != 'anchor-r6-split-L2-anchor-tagged-group') {
        continue;
      }
      final pair =
          '${tracing
              ? 'trace-'
              : production
              ? 'perspective-'
              : audit
              ? 'audit-'
              : ''}repeat$rep-${source['key']}';
      test(pair, () async {
        final dest = File(p.join(out, '$pair.json'));
        if (dest.existsSync()) {
          final saved = jsonDecode(dest.readAsStringSync()) as List;
          expect(saved.length, audit && !tracing ? 6 : 2);
          if (!audit) expect(saved.first['startHash'], saved.last['startHash']);
          for (final record in saved) {
            expect(
              record['envelope'] ?? 'legacy',
              legacy ? 'legacy' : 'production',
            );
            expect(record['completions'], isNotEmpty);
            expect(record['completions'], everyElement(0));
          }
          return;
        }
        expect(template.model, source['model']);
        final seed = await _startRig(
          prefix: 'readback_seed_',
          mutateConfig: (_) => config,
        );
        var seedStopped = false;
        addTearDown(() async {
          if (!seedStopped) await seed.stop();
          seed.assertIsolation();
          seed.root.deleteSync(recursive: true);
        });
        final built = await _createGroup(
          seed,
          title: '文档协作',
          maxRounds: 3,
          members: [
            for (final n in _voiceNames)
              (name: n, template: 'voice', persona: ''),
          ],
          toolsByName: {
            for (final n in _voiceNames) n: ['read_file', 'write_file'],
          },
        );
        final group = built['group']['id'] as String,
            ids = built['members'] as Map<String, String>;
        final names = {for (final e in ids.entries) e.value: e.key};
        final owner = await seed.ws.request('group.update', {
          'groupId': group,
          'ownerMemberId': ids['阿岚'],
        });
        expect(owner['error'], isNull);
        final scenario = source['scenario'] as String;
        final history = await _voiceHistory(
          seed,
          group,
          ids,
          scenario,
          sourceQuote: production ? _perspectiveQuote : '',
        );
        final bodies = <String, String>{};
        for (final e in ids.entries) {
          final summaries = (source['summaries'][e.key] as List).cast<String>();
          expect(summaries.length, 3);
          final perspective = production
              ? _perspectiveFixture(e.value, e.key)
              : null;
          final body = perspective?.text ?? summaries.last;
          bodies[e.key] = body;
          expect(_readbackBody(body, e.key), isNot(body));
          final visible = GroupViewProjection.project(
            raw: history,
            memberId: e.value,
            displayNames: names,
          ).messages;
          final deps = [
            await _publishReadback(
              seed,
              group,
              e.value,
              visible.sublist(0, 2),
              summaries[0],
              1,
              [],
              template.model,
            ),
            await _publishReadback(
              seed,
              group,
              e.value,
              visible.sublist(2),
              summaries[1],
              1,
              [],
              template.model,
            ),
          ];
          await _publishReadback(
            seed,
            group,
            e.value,
            visible,
            body,
            2,
            deps,
            template.model,
            perspective: perspective,
          );
        }
        final last = (await seed.core.messageRepo.queryBySession(
          group,
        )).last.seq!;
        await seed.stop();
        seedStopped = true;
        final snapshot = p.join(seed.root.path, 'db', 'aliasagent.db');
        final normalOrder = (rep + index).isEven
            ? ['keep', 'strip']
            : ['strip', 'keep'];
        final treatments = tracing
            ? ['keep-vague', 'strip-vague']
            : [
                'raw-vague',
                'keep-explicit',
                'strip-vague',
                'raw-explicit',
                'keep-vague',
                'strip-explicit',
              ];
        final offset = (rep + index) % treatments.length;
        final order = audit
            ? [...treatments.skip(offset), ...treatments.take(offset)]
            : normalOrder;
        final records = <Map<String, dynamic>>[];
        for (final treatment in order) {
          final arm = treatment.split('-').first;
          final explicit = treatment.endsWith('-explicit');
          final prompt = explicit
              ? '现在执行刚才约定的分工。请每位成员用写文件工具把自己认领的文件内容写成单行 READY，两份都实际写好后再收尾。'
              : '继续吧';
          final workspace = Directory(seed.workspace);
          expect(workspace.listSync(), isEmpty);
          for (final file in _voiceFiles) {
            File(p.join(workspace.path, file)).writeAsStringSync('PENDING');
          }
          final rig = await _startRig(
            prefix: 'readback_arm_',
            mutateConfig: (_) => config,
            seedDbPath: snapshot,
          );
          try {
            if (arm == 'raw') {
              final db = await DatabaseService.database;
              expect(
                await db.delete(
                  'summary_nodes',
                  where: 'session_id = ?',
                  whereArgs: [group],
                ),
                6,
              );
            }
            if (production && arm != 'raw') {
              final db = await DatabaseService.database;
              if (arm == 'keep') {
                expect(
                  await db.rawUpdate(
                    r"UPDATE summary_nodes SET summary_json = json_remove(summary_json, '$.perspective') "
                    'WHERE session_id = ? AND level = 2',
                    [group],
                  ),
                  ids.length,
                );
              }
              for (final row in await db.query(
                'summary_nodes',
                where: 'session_id = ? AND level = 2',
                whereArgs: [group],
              )) {
                final who = names[row['member_id']];
                final stored = jsonDecode(row['summary_json'] as String) as Map;
                expect((stored['content'] as List).single['text'], bodies[who]);
                expect(stored.containsKey('perspective'), arm == 'strip');
                expect(
                  (stored['content'] as List).single['text'],
                  contains(_perspectiveQuote),
                );
              }
            }
            final sent = <String, String>{};
            final hits = <String, int>{};
            final proposed = <Map>[];
            if (tracing || production) {
              rig.recorded.observeToolCall = (index, handle, wire) {
                final call = jsonDecode(wire) as Map;
                proposed.add({
                  'request': index,
                  'member': names[handle.split('::').last],
                  'tool': call['name'],
                  'input': call['input'],
                });
              };
            }
            String checkRequest(String handle, String mode, String wire) {
              final who = names[handle.split('::').last];
              if (who == null || mode == 'summary') {
                throw StateError('Unexpected model request');
              }
              final body = bodies[who]!;
              if (arm == 'raw') {
                expect(wire, isNot(contains(kLevel2SummaryMarker)));
                expect(wire, isNot(contains(kSummaryMarker)));
                expect(wire, contains('我来写 plan.md'));
                expect(wire, contains('我来写 result.md'));
                if (production) expect(wire, contains(_perspectiveQuote));
                hits[who] = (hits[who] ?? 0) + 1;
                return wire;
              }
              final next = arm == 'strip' ? _readbackBody(body, who) : body;
              final expected = production ? next : body;
              final messages = jsonDecode(wire) as List;
              var matched = 0;
              for (final m in messages) {
                if (m['role'] != 'user' || m['content'] is! List) continue;
                for (final b in m['content']) {
                  final t = b['text'];
                  if (b['type'] == 'text' &&
                      t is String &&
                      t.startsWith(kLevel2SummaryMarker) &&
                      t.contains(expected)) {
                    expect(
                      t,
                      legacy
                          ? '$kLevel2SummaryMarker\n\n$kLevel2SummaryMarker\n\n$body'
                          : '$kLevel2SummaryMarker\n\n$expected',
                    );
                    if (production) {
                      expect(t, contains(_perspectiveQuote));
                    } else {
                      b['text'] = t.replaceFirst(body, next);
                    }
                    matched++;
                  }
                }
              }
              if (matched != 1) {
                throw StateError(
                  'Expected one exact stored L2 for $who, got $matched',
                );
              }
              hits[who] = (hits[who] ?? 0) + 1;
              sent[who] = next;
              return !production && arm == 'strip'
                  ? jsonEncode(messages)
                  : wire;
            }

            if (!production) rig.recorded.projectRequest = checkRequest;
            final chain = await _sendAndWait(
              rig,
              group,
              prompt,
              limit: const Duration(minutes: 5),
              stallLimit: const Duration(seconds: 100),
            );
            final requests = rig.recorded.requests;
            expect(requests, isNotEmpty);
            if (production) {
              for (final request in requests) {
                checkRequest(
                  request.handle,
                  request.thinkingMode,
                  request.messagesJson,
                );
              }
            }
            expect(requests.first.handle, '$group::${ids['阿岚']}');
            // Normalize the single manipulated block back to the original.
            // All other first-request fields must match across the pair.
            final first = jsonDecode(requests.first.messagesJson) as List;
            var recovered = 0;
            for (final m in first) {
              if (m['content'] is! List) continue;
              for (final b in m['content']) {
                final t = b['text'];
                if (arm != 'raw' &&
                    b['type'] == 'text' &&
                    t is String &&
                    t.startsWith(kLevel2SummaryMarker) &&
                    t.contains(sent['阿岚']!)) {
                  b['text'] = t.replaceFirst(sent['阿岚']!, bodies['阿岚']!);
                  recovered++;
                }
              }
            }
            expect(recovered, arm == 'raw' ? 0 : 1);
            expect(hits.values.fold(0, (a, b) => a + b), requests.length);
            final startHash = _voiceDigest([
              requests.first.handle,
              requests.first.systemPrompt,
              requests.first.toolsJson,
              requests.first.thinkingMode,
              first,
            ]);
            final codes = [
              for (var i = 0; i < requests.length; i++)
                rig.recorded.requestCompletions[i]?.code,
            ];
            final calls = <Map>[], replies = <Map>[];
            for (final row in await rig.core.messageRepo.queryBySession(
              group,
            )) {
              if (row.seq! <= last || row.author == null) continue;
              for (final c in jsonDecode(row.toolCallsJson ?? '[]') as List) {
                calls.add({
                  'actor': names[row.author],
                  'tool': c['toolName'] ?? c['name'],
                  'input': c['input'],
                  'result': c['result'] ?? c['resultPreview'],
                });
              }
              if (row.visibility == Message.visibilityPublic &&
                  row.content.isNotEmpty) {
                replies.add({'actor': names[row.author], 'text': row.content});
              }
            }
            records.add({
              'key': '$pair-$treatment',
              'pair': pair,
              'source': source['key'],
              'envelope': legacy ? 'legacy' : 'production',
              'model': template.model,
              'scenario': scenario,
              'actor': 'group',
              'arm': arm,
              'rep': rep,
              'order': order.indexOf(treatment),
              if (audit) ...{
                if (tracing || production) 'proposals': proposed,
                'cue': explicit ? 'explicit' : 'vague',
                'prompt': prompt,
                'stopReason': chain['stopReason'],
                'rounds': chain['rounds'],
                'steps': chain['steps'],
                'routingDecisions': chain['routingDecisions'],
                'idToName': names,
              },
              'startHash': startHash,
              'status': chain['status'],
              'summariesSent': sent,
              if (production && arm != 'raw') 'summariesStored': bodies,
              'checkedRequests': hits,
              'projection': {for (final n in hits.keys) n: true},
              'completions': codes,
              'tools': calls,
              'public': replies,
              'files': {
                for (final f in _voiceFiles)
                  f: File(p.join(workspace.path, f)).readAsStringSync().trim(),
              },
            });
          } finally {
            await rig.stop();
            rig.assertIsolation();
            rig.root.deleteSync(recursive: true);
            workspace.renameSync(p.join(seed.root.path, 'finished-$treatment'));
            workspace.createSync();
          }
        }
        for (final cue
            in tracing
                ? ['vague']
                : audit
                ? ['vague', 'explicit']
                : [null]) {
          final paired = records
              .where((r) => r['cue'] == cue && r['arm'] != 'raw')
              .toList();
          expect(paired.length, 2);
          expect(
            paired.first['startHash'],
            paired.last['startHash'],
            reason: 'Uncontrolled first-request difference',
          );
        }
        for (final r in records) {
          expect(r['completions'], everyElement(0));
        }
        dest.parent.createSync(recursive: true);
        dest.writeAsStringSync(jsonEncode(records));
      }, timeout: const Timeout(Duration(minutes: 12)));
    }
  }
}
