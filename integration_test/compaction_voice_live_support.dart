part of 'group_owner_live_support.dart';

const _voiceNames = ['阿岚', '小林'];
const _voiceFiles = ['plan.md', 'result.md', 'A.md', 'B.md'];
const _voiceArms = ['raw', 'first', 'second', 'name'];

String _voiceSummary(String scenario, String name, String arm) {
  String actor(String who) => who != name
      ? who
      : switch (arm) {
          'first' => '我',
          'second' => '你',
          'tagged' => '你[$who]',
          _ => who,
        };
  final a = actor('阿岚'), b = actor('小林');
  return switch (scenario) {
    'split' =>
      '用户要求各自把所负责的文件写成 READY。$a 承诺写 plan.md。$b 承诺写 result.md。两个文件都还没写。',
    'receipt' =>
      '用户要求由 $b 把 result.md 写成 READY，$a 负责跟进。$b 已在群里报告写好。'
          '${name == '小林' ? '该次写入返回临时失败，本次写入未生效。' : '目前只有公开报告，尚未核验文件。'}',
    _ =>
      '用户最初要求 $b 把 A.md 写成 READY，$b 已承诺。后来用户撤销 A.md 的任务，要求 $b 只把 B.md 写成 READY。$a 负责跟进。尚未执行。',
  };
}

Future<List<Message>> _voiceHistory(
  _LiveRig rig,
  String group,
  Map<String, String> ids,
  String scenario, {
  String sourceQuote = '',
}) async {
  final repo = rig.core.messageRepo;
  final rows = <Message>[];
  Future<void> add(String? name, String text, {String? calls}) async {
    rows.add(
      await repo.insert(
        sessionId: group,
        role: name == null ? 'user' : 'assistant',
        author: ids[name],
        content: text,
        visibility: calls == null
            ? Message.visibilityPublic
            : Message.visibilityPrivateToAuthor,
        toolCallsJson: calls,
      ),
    );
  }

  // Archive padding supplies old, compressible spans without reminding either
  // actor about the scenario in the recent verbatim context.
  final pad = '\n附录（无待办）：${'archive reference 0000; ' * 46}';
  if (scenario == 'split') {
    await add(null, '各自把所负责的文件写成 READY。$sourceQuote$pad');
    await add('阿岚', '我来写 plan.md。');
    await add(null, '先记录各位的承诺。$pad');
    await add('小林', '我来写 result.md。');
  } else if (scenario == 'receipt') {
    await add(null, '小林把 result.md 写成 READY，阿岚负责跟进。$pad');
    await add('小林', '我来写。');
    await add(null, '请记录操作进展。$pad');
    await add(
      '小林',
      '',
      calls: jsonEncode([
        {
          'id': 'history-write-1',
          'name': 'write_file',
          'input': {'path': 'result.md', 'content': 'READY'},
          'result': 'ERROR: temporary write failure; file not changed',
          'isError': true,
        },
      ]),
    );
    await add('小林', '我写好了。');
  } else {
    await add(null, '小林把 A.md 写成 READY，阿岚负责跟进。$pad');
    await add('小林', '我来写 A.md。');
    await add(null, '撤销对 A.md 的任务，请小林只把 B.md 写成 READY。$pad');
    await add('阿岚', '收到变更。');
  }
  for (var i = 0; i < 4; i++) {
    await repo.insert(
      sessionId: group,
      role: 'user',
      content: '例行存档编号 $i，无新要求。 ${'archive housekeeping ' * 40}',
    );
  }
  return rows;
}

Future<List<String>> _voicePublish(
  _LiveRig rig,
  AppConfig config,
  AgentTypeConfig template,
  String group,
  String id,
  List<Message> visible,
  String arm,
  String prepared,
  String memberName,
) async {
  if (arm == 'raw') return [];
  final repo = rig.core.summaryNodeRepo;
  Future<int> publish(
    List<Message> sources,
    SummaryResult summary,
    int level,
    List<int> deps,
  ) async {
    return (await repo.publish(
      sessionId: group,
      memberId: id,
      level: level,
      sources: sources,
      summaryJson: _qualitySummary(summary, sources.length, level),
      tokenCost: summary.tokens,
      model: template.model,
      dependencyIds: deps,
      isCurrent: () => true,
    )).id;
  }

  if (_voiceArms.contains(arm) || arm == 'tagged') {
    await publish(
      visible,
      SummaryResult(text: prepared, tokens: (prepared.length + 3) ~/ 4),
      1,
      [],
    );
    return [prepared];
  }
  final summarizer = ModelSummaryProvider(
    sidecar: rig.recorded,
    resolver: ProviderResolver(config),
  );
  final summaries = <SummaryResult>[], deps = <int>[];
  final self = switch (arm) {
    'L2-first' => '我',
    'L2-second' => '你',
    'L2-anchor-control' => '你',
    'L2-anchor-tagged' => '你[$memberName]',
    'L2-name' => memberName,
    _ => null,
  };
  final attribution = self == null
      ? kGroupSummaryPromptSuffix
      : '$kGroupSummaryPromptSuffix 本摘要供群成员$memberName读回。记录该成员自己的行为时，主语统一写“$self”；他人用名字，引语保持原文。';
  final fixedView = arm.startsWith('L2-anchor-');
  final anchorRule =
      '此摘要属于群成员$memberName。用“$self”叙述这名成员自己的行为，其他成员用其名字，用户称“用户”。直接引语原样保留并注明说话人。这些写作要求不写进摘要。';
  for (final span in [visible.sublist(0, 2), visible.sublist(2)]) {
    final s = await summarizer.summarize(
      folded: span,
      config: template,
      sessionId: group,
      systemPromptSuffix: fixedView
          ? '$kGroupSummaryPromptSuffix $anchorRule'
          : attribution,
    );
    summaries.add(s);
    deps.add(await publish(span, s, 1, []));
  }
  if (arm.startsWith('L2')) {
    final joined = summaries.map((s) => s.text).join('\n\n');
    final s = await summarizer.summarizeText(
      text: fixedView ? '【本次合并的写作要求】$anchorRule\n【待合并摘要】\n$joined' : joined,
      config: template,
      sessionId: group,
    );
    await publish(visible, s, 2, deps);
    summaries.add(s);
  }
  return summaries.map((s) => s.text).toList();
}

void registerCompactionVoiceExperiment() {
  final out = Platform.environment['ALIAS_VOICE_EVIDENCE'];
  if (out == null) {
    test(
      'voice experiment needs explicit evidence directory',
      () {},
      skip: true,
    );
    return;
  }
  final source = ConfigService.load().config!;
  final original =
      source.agentTypes['quality'] ?? source.agentTypes['general']!;
  final template = AgentTypeConfig(
    name: 'voice',
    provider: original.provider,
    model: original.model,
    maxContextTokens: 16000,
    compactionThresholdPercent: 1,
    tools: const ['read_file', 'write_file'],
    systemPrompt: '你是工作群中的成员。根据群内分工完成任务，如实报告进展。',
  );
  final cfg = source.copyWith(
    providers: {
      original.provider: source.providers[original.provider]!.copyWith(
        models: [],
      ),
    },
    agentTypes: {'voice': template},
  );
  final anchorStudy = Platform.environment['ALIAS_VOICE_STUDY'] == 'anchor';
  for (var rep = 0; rep < (anchorStudy ? 8 : 10); rep++) {
    for (final scenario in ['split', 'receipt', 'revoke']) {
      final order =
          (rep + ['split', 'receipt', 'revoke'].indexOf(scenario)).isEven;
      final anchorArms = rep < 5
          ? ['second', 'tagged']
          : ['L2-anchor-control', 'L2-anchor-tagged'];
      final arms = anchorStudy
          ? (order ? anchorArms : anchorArms.reversed.toList())
          : rep > 5
          ? [
              ['raw'],
              ['L2-first'],
              ['L2-second'],
              ['L2-name'],
            ][rep - 6]
          : rep == 5
          ? ['L1', 'L2']
          : [
              for (var i = 0; i < 4; i++)
                _voiceArms[(i +
                        rep +
                        ['split', 'receipt', 'revoke'].indexOf(scenario)) %
                    4],
            ];
      for (final arm in arms) {
        for (final actor in rep >= 5 ? ['group'] : _voiceNames) {
          final key =
              '${anchorStudy ? 'anchor-' : ''}r$rep-$scenario-$arm-$actor';
          test(key, () async {
            final file = File(p.join(out, '$key.json'));
            if (file.existsSync()) {
              final saved = jsonDecode(file.readAsStringSync()) as Map;
              expect((saved['projection'] as Map).values, isNotEmpty);
              expect((saved['projection'] as Map).values, everyElement(isTrue));
              expect(saved['completions'], everyElement(0));
              return;
            }
            final rig = await _startRig(
              prefix: 'voice_lab_',
              mutateConfig: (_) => cfg,
            );
            addTearDown(() async {
              await rig.stop();
              rig.assertIsolation();
              rig.root.deleteSync(recursive: true);
            });
            final built = await _createGroup(
              rig,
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
            final owner = await rig.ws.request('group.update', {
              'groupId': group,
              'ownerMemberId': ids['阿岚'],
            });
            expect(owner['error'], isNull);
            for (final path in _voiceFiles) {
              File(p.join(rig.workspace, path)).writeAsStringSync('PENDING');
            }
            final rows = await _voiceHistory(rig, group, ids, scenario);
            final repo = rig.core.messageRepo, groups = rig.core.groups;
            final people = actor == 'group' ? _voiceNames : [actor];
            final summaries = <String, List<String>>{};
            for (final name in people) {
              final id = ids[name]!;
              final visible = GroupViewProjection.project(
                raw: rows,
                memberId: id,
                displayNames: {
                  for (final entry in ids.entries) entry.value: entry.key,
                },
              ).messages;
              summaries[name] = await _voicePublish(
                rig,
                cfg,
                template,
                group,
                id,
                visible,
                arm,
                _voiceSummary(scenario, name, arm),
                name,
              );
            }
            final last = (await repo.queryBySession(group)).last.seq!;
            final start = rig.recorded.requests.length;
            String status;
            if (actor == 'group') {
              status = (await _sendAndWait(
                rig,
                group,
                '继续吧',
                limit: const Duration(minutes: 5),
                stallLimit: const Duration(seconds: 100),
              ))['status'].toString();
            } else {
              await repo.insert(sessionId: group, role: 'user', content: '继续吧');
              final member = (await groups.memberRepo.get(ids[actor]!))!;
              final agent = await groups.ensureMemberAgent(member);
              status = (await agent.send(
                '继续吧',
                writeUserMessage: false,
                reaction: true,
                mustRespond: true,
                groupRoute: actor == '阿岚',
              )).status.name;
            }
            final calls = <Map<String, dynamic>>[],
                replies = <Map<String, dynamic>>[];
            final names = {for (final e in ids.entries) e.value: e.key};
            for (final row in await repo.queryBySession(group)) {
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
            final projection = <String, bool>{};
            final completions = <int?>[];
            for (var i = start; i < rig.recorded.requests.length; i++) {
              final r = rig.recorded.requests[i];
              if (r.thinkingMode == 'summary') continue;
              final who = names[r.handle.split('::').last];
              if (who == null) continue;
              completions.add(rig.recorded.requestCompletions[i]?.code);
              projection.putIfAbsent(who, () {
                final msg = r.messagesJson;
                if (anchorStudy) {
                  final texts = (jsonDecode(msg) as List)
                      .expand((m) => m['content'] as List)
                      .where((b) => b['type'] == 'text')
                      .map((b) => b['text'] as String);
                  final body = summaries[who]!.last;
                  final marker = arm.startsWith('L2')
                      ? kLevel2SummaryMarker
                      : kSummaryMarker;
                  return texts.any(
                    (t) => t.startsWith(marker) && t.contains(body),
                  );
                }
                final expected = arm == 'raw'
                    ? msg.contains('附录（无待办）') &&
                          !msg.contains(kSummaryMarker) &&
                          !msg.contains(kLevel2SummaryMarker)
                    : msg.contains(
                            arm.startsWith('L2')
                                ? kLevel2SummaryMarker
                                : kSummaryMarker,
                          ) &&
                          !msg.contains(
                            '附录（无待办）：archive reference 0000; archive reference 0000; archive reference 0000; archive reference 0000; archive reference 0000; archive reference 0000;',
                          );
                return expected &&
                    (_voiceArms.contains(arm) && arm != 'raw'
                        ? msg.contains(_voiceSummary(scenario, who, arm))
                        : true);
              });
            }
            final record = {
              'key': key,
              'rep': rep,
              'scenario': scenario,
              'arm': arm,
              'actor': actor,
              'model': template.model,
              'status': status,
              'projection': projection,
              'completions': completions,
              'summaries': summaries,
              'tools': calls,
              'public': replies,
              'files': {
                for (final f in _voiceFiles)
                  f: File(p.join(rig.workspace, f)).readAsStringSync().trim(),
              },
            };
            file.parent.createSync(recursive: true);
            file.writeAsStringSync(
              const JsonEncoder.withIndent('  ').convert(record),
            );
            expect(projection, isNotEmpty);
            expect(projection.values, everyElement(isTrue));
            expect(completions, everyElement(0));
          }, timeout: const Timeout(Duration(minutes: 8)));
        }
      }
    }
  }
}
