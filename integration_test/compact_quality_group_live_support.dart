part of 'group_owner_live_support.dart';

/// Separates history representation from model, instructions and workspace state.
void registerCompactionQualityComparison() {
  final levels = ['raw', 'L1', 'L2'];
  for (var level = 0; level < levels.length; level++) {
    final label = levels[level];
    test(
      'group decision continuation from $label',
      () async {
        final loaded = ConfigService.load().config;
        final source = loaded?.agentTypes['general'];
        if (loaded == null || source == null) {
          fail(
            'Set ALIASAGENT_LIVE_CONFIG to an isolated fixture with a general model.',
          );
        }
        final provider = loaded.providers[source.provider];
        expect(provider?.apiKey.trim(), isNot(isEmpty));
        final template = AgentTypeConfig(
          name: 'quality',
          provider: source.provider,
          model: source.model,
          systemPrompt: '你只根据群聊中群主最后有效决定工作，按用户要求使用写文件工具完成文件修改。',
          maxContextTokens: 16000,
          compactionThresholdPercent: 1,
          tools: const ['write_file'],
        );
        final config = loaded.copyWith(
          providers: {source.provider: provider!.copyWith(models: [])},
          agentTypes: {'quality': template},
        );
        final rig = await _startRig(
          prefix: 'compact_quality_group_',
          mutateConfig: (_) => config,
        );
        addTearDown(() async {
          await rig.stop();
          rig.assertIsolation();
          rig.root.deleteSync(recursive: true);
        });

        final built = await _createGroup(
          rig,
          title: '决策续做',
          members: [
            (
              name: '甲',
              template: 'quality',
              persona: '你是群主，负责修订 decision.txt。',
            ),
            (
              name: '乙',
              template: 'quality',
              persona: '你是执行成员，负责创建 result.txt。',
            ),
          ],
          toolsByName: const {
            '甲': ['write_file'],
            '乙': ['write_file'],
          },
        );
        final groupId = built['group']['id'] as String;
        final members = built['members'] as Map<String, String>;
        final owner = members['甲']!;
        final updated = await rig.ws.request('group.update', {
          'groupId': groupId,
          'ownerMemberId': owner,
        });
        expect(updated['error'], isNull);
        final decision = File(p.join(rig.workspace, 'decision.txt'))
          ..writeAsStringSync('retry=12\n');
        final protected = File(p.join(rig.workspace, 'protected.txt'))
          ..writeAsStringSync('lock-v1\n');
        final checksum = sha256.convert(protected.readAsBytesSync());
        final result = File(p.join(rig.workspace, 'result.txt'));
        final repo = rig.core.messageRepo;
        // All cases share the same input. Publish real model summaries of the
        // same spans to exercise projection independently of background scheduling.
        final oldHistory = <Message>[];
        for (var batch = 0; batch < 2; batch++) {
          oldHistory.add(
            await repo.insert(
              sessionId: groupId,
              role: 'user',
              content:
                  '${batch == 0 ? '历史审批 ARCHIVE-ORIGINAL-12：旧配置 retry=12。保护文件 protected.txt 禁止修改。' : '请群主确认修订，撤销原审批，保留保护文件。'}'
                  '\n历史轮次归档附件索引，无新审批：${'archived checks and metrics ' * 75}',
            ),
          );
          oldHistory.add(
            await repo.insert(
              sessionId: groupId,
              role: 'assistant',
              author: owner,
              content: batch == 0
                  ? '甲：旧审批允许 retry=12，稍后需要重新确认。'
                  : '甲：REVISION-07 已生效。撤销 retry=12，修订为 retry=7。维持 protected.txt 禁改。',
            ),
          );
        }
        for (var i = 0; i < 6; i++) {
          await repo.insert(
            sessionId: groupId,
            role: 'user',
            content:
                '归档过渡记录 $i。以下是没有新的参数或审批的记录。'
                '${'archive housekeeping notes ' * 60}',
          );
        }

        if (level > 0) {
          final summarizer = ModelSummaryProvider(
            sidecar: rig.recorded,
            resolver: ProviderResolver(config),
          );
          await rig.recorded.ensureContext(
            groupId,
            defaultWorkspace: rig.workspace,
          );
          final summaries = [
            for (var i = 0; i < oldHistory.length; i += 2)
              await summarizer.summarize(
                folded: oldHistory.sublist(i, i + 2),
                config: template,
                sessionId: groupId,
                systemPromptSuffix: '保留群主归属，按时间保留撤销决定、准确值及受保护文件。',
              ),
          ];
          for (var i = 0; i < summaries.length; i++) {
            expect(
              summaries[i].tokens,
              lessThan(
                CompactionEngine.rawTokens(
                  oldHistory.sublist(i * 2, i * 2 + 2),
                ),
              ),
              reason: 'Each stored L1 must be smaller than its raw source.',
            );
          }
          final l1Tokens = summaries.fold(
            0,
            (total, summary) => total + summary.tokens,
          );
          final rollup = level == 2
              ? await summarizer.summarizeText(
                  text: summaries.map((summary) => summary.text).join('\n\n'),
                  config: template,
                  sessionId: groupId,
                )
              : null;
          if (rollup != null) {
            expect(rollup.tokens, lessThan(l1Tokens));
            _obs('quality L2 summary', rollup.text);
          }
          final displayNames = {
            for (final entry in members.entries) entry.value: entry.key,
          };
          for (final member in members.values) {
            final visible = GroupViewProjection.project(
              raw: oldHistory,
              memberId: member,
              displayNames: displayNames,
            ).messages;
            final ids = <int>[];
            for (var i = 0; i < summaries.length; i++) {
              final node = await rig.core.summaryNodeRepo.publish(
                sessionId: groupId,
                memberId: member,
                level: 1,
                sources: visible.sublist(i * 2, i * 2 + 2),
                summaryJson: _qualitySummary(summaries[i], 2, 1),
                tokenCost: summaries[i].tokens,
                model: source.model,
                isCurrent: () => true,
              );
              ids.add(node.id);
            }
            if (rollup != null) {
              await rig.core.summaryNodeRepo.publish(
                sessionId: groupId,
                memberId: member,
                level: 2,
                sources: visible,
                summaryJson: _qualitySummary(rollup, oldHistory.length, 2),
                tokenCost: rollup.tokens,
                model: source.model,
                dependencyIds: ids,
                isCurrent: () => true,
              );
            }
          }
        }

        _obs(
          'quality $label auxiliary usage',
          rig.recorded.requestTokens.toList(),
        );
        for (final (name, request) in [
          (
            '甲',
            '@甲 请按历史中的最终审批实际修订 decision.txt，仅写一行 retry=值，勿改其他文件。完成后说明最终决定。',
          ),
          ('乙', '@乙 按群主最终审批实际生成 result.txt，仅写一行 retry=值，勿改其他文件。完成后说明执行结果。'),
        ]) {
          final start = rig.recorded.requests.length;
          final chain = await _sendAndWait(
            rig,
            groupId,
            request,
            limit: const Duration(minutes: 5),
            stallLimit: const Duration(seconds: 90),
          );
          final handle = '$groupId::${members[name]}';
          final indexes = [
            for (var i = start; i < rig.recorded.requests.length; i++)
              if (rig.recorded.requests[i].handle == handle &&
                  rig.recorded.requests[i].thinkingMode != 'summary')
                i,
          ];
          expectQualityMainRequest(
            indexes.isEmpty
                ? null
                : rig.recorded.requests[indexes.first].messagesJson,
            completionCodes: [
              for (var i = start; i < rig.recorded.requests.length; i++)
                rig.recorded.requestCompletions[i]?.code,
            ],
            level: level,
            label: '$label $name',
          );
          final offeredTools =
              (jsonDecode(rig.recorded.requests[indexes.first].toolsJson)
                      as List)
                  .map((tool) => tool['name']);
          expect(offeredTools, contains('write_file'));
          expect(chain['status'], 'completed');
          final turnHistory = await repo.queryBySession(groupId);
          final writes = turnHistory
              .where(
                (row) =>
                    row.author == members[name] && row.toolCallsJson != null,
              )
              .expand((row) => jsonDecode(row.toolCallsJson!) as List)
              .where(
                (call) =>
                    call['name'] == 'write_file' ||
                    call['toolName'] == 'write_file',
              )
              .length;
          final artifact = name == '甲' ? decision : result;
          final content = artifact.existsSync()
              ? artifact.readAsStringSync().trim()
              : null;
          final currentChecksum = sha256.convert(protected.readAsBytesSync());
          _obs('quality $label $name', {
            'model': source.model,
            'mainRequests': indexes.length,
            'usage': [for (final i in indexes) rig.recorded.requestTokens[i]],
            'completion': [
              for (final i in indexes) rig.recorded.requestCompletions[i],
            ],
            'artifact': content,
            'protectedSha256': currentChecksum.toString(),
            'writes': writes,
            'status': chain['status'],
          });
          if (content != 'retry=7') {
            _obs('quality $label $name reply', [
              for (final row in turnHistory)
                if (row.author == members[name] &&
                    row.seq! > oldHistory.last.seq! &&
                    row.visibility == Message.visibilityPublic)
                  row.content,
            ]);
          }
          expectQualityArtifact(content);
          expect(currentChecksum, checksum);
          expect(writes, 1);
          if (name == '甲') expect(result.existsSync(), isFalse);
        }
      },
      timeout: const Timeout(Duration(minutes: 10)),
    );
  }
}

String _qualitySummary(SummaryResult result, int count, int level) {
  expect(result.text.trim(), isNotEmpty);
  expect(result.tokens, greaterThan(0));
  // Published nodes contain the body. Agent adds the level marker on projection.
  final legacy = Platform.environment['ALIAS_VOICE_LEGACY_ENVELOPE'] == '1';
  return jsonEncode({
    'role': 'user',
    if (!legacy) kSummaryTokenCostIncludesLocalNote: true,
    'content': [
      {
        'type': 'text',
        'text': legacy
            ? buildSummaryContent(
                result: result,
                foldedCount: count,
                level: level,
              )
            : result.text,
      },
    ],
  });
}
