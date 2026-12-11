import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/scenario_prompt_service.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;
  const library = ScenarioPromptService();
  late Directory dir;

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('scenario_library_');
    await DatabaseService.openAt(dir.path);
  });

  tearDown(() async {
    await DatabaseService.close();
    await dir.delete(recursive: true);
  });

  Map<String, dynamic> role(String scene, String body) => {
    'sceneId': scene,
    'kind': 'role',
    'name': '主持人',
    'summary': '控制节奏',
    'tags': ['主持'],
    'body': body,
    'capabilities': ['dice'],
  };

  Matcher failure(String code) => throwsA(
    isA<PromptLibraryException>().having((error) => error.code, 'code', code),
  );

  test('模板组合拒绝携带会话专属资料和内联正文', () async {
    final scene = (await library.createScene('跑团'))['id'];
    final item = await library.save(role(scene as String, '公共职责'));
    final ref = {'id': item['id'], 'revision': 1};
    for (final composition in [
      {'sceneId': scene, 'role': ref, 'privateNotes': '城主底稿'},
      {
        'sceneId': scene,
        'role': {...ref, 'body': '城主底稿'},
      },
    ]) {
      await expectLater(
        library.validateComposition(composition),
        failure('invalid'),
      );
    }
  });

  test(
    'scene search returns summaries, revisions conflict, archive preserves history',
    () async {
      final dev = (await library.createScene('开发'))['id'] as String;
      final game = (await library.createScene('跑团'))['id'] as String;
      await library.save(role(dev, 'development'));
      final item = await library.save(role(game, 'campaign'));
      final ref = {'id': item['id'], 'revision': 1};
      final results = await library.search({'sceneId': game, 'query': '主持'});
      expect(results.single['id'], item['id']);
      expect(results.single, isNot(contains('body')));

      final edited = await Future.wait([
        for (final body in ['campaign v2', 'campaign alternative'])
          library
              .save({
                'sceneId': game,
                'id': item['id'],
                'baseRevision': 1,
                'body': body,
              })
              .then<Object>((value) => value, onError: (Object error) => error),
      ]);
      expect(
        edited.whereType<PromptLibraryException>().single.code,
        'conflict',
      );
      expect(edited.whereType<Map>().single['revision'], 2);
      final shared = await library.publish(ref);
      expect(shared['sceneId'], 'shared');
      expect(shared['publishedFrom'], ref);
      expect((await library.publish(ref))['id'], shared['id']);
      await library.archive({...ref, 'revision': 2});
      expect(await library.search({'sceneId': game}), isEmpty);
      expect((await library.read(ref))['body'], 'campaign');
      expect(
        (await library.read({'id': shared['id'], 'revision': 1}))['body'],
        'campaign',
      );
    },
  );

  test(
    'model scope separates two campaigns and members who reuse one role',
    () async {
      final game = (await library.createScene('跑团'))['id'] as String;
      final secretScene = (await library.createScene('另一个场景'))['id'] as String;
      final offScene = await library.save(role(secretScene, 'other scene'));
      final card = await library.save(role(game, 'ROLE'));
      final fragment = await library.save({
        'sceneId': game,
        'kind': 'fragment',
        'name': '轮流发言',
        'summary': '顺序',
        'body': 'FRAGMENT',
      });
      final shared = await library.publish({
        'id': fragment['id'],
        'revision': 1,
      });
      final scenarios = SessionRepository();
      final first = await scenarios.create(kind: 'group');
      final second = await scenarios.create(kind: 'group');
      final db = await DatabaseService.database;
      await library.writeCommonNotes(db, first.id, 'COMMON1');
      await library.writeCommonNotes(db, second.id, 'COMMON2');
      const roster = {
        'lord': 'PRIVATE-LORD',
        'player': 'PRIVATE-PLAYER',
        'guest': 'PRIVATE-GUEST',
      };
      final composition = {
        'sceneId': game,
        'role': {'id': card['id'], 'revision': 1},
        'fragments': [
          {'id': shared['id'], 'revision': 1},
        ],
      };
      for (final entry in roster.entries) {
        final sessionId = entry.key == 'guest' ? second.id : first.id;
        await db.insert('group_members', {
          'id': entry.key,
          'group_session_id': sessionId,
          'name': entry.key,
          'template_name': 'same-template',
          'created_at': 1,
        });
        final snapshot = await library.preview({
          'sessionId': sessionId,
          'memberId': entry.key,
          'promptComposition': composition,
          'systemPrompt': 'SYSTEM',
          'privateNotes': entry.value,
          'systemPromptAppend': 'APPEND',
        });
        expect(snapshot['missingCapabilities'], ['dice']);
        await library.writeSnapshot(
          db,
          sessionId: sessionId,
          memberId: entry.key,
          snapshot: snapshot,
        );
      }
      final player = PromptActor(
        sceneId: game,
        sessionId: first.id,
        memberId: 'player',
      );
      expect((await library.listScenes(actor: player)).single['id'], game);
      expect(
        await library.search({'query': 'PRIVATE-LORD'}, actor: player),
        isEmpty,
      );
      expect(
        library.search({'sceneId': secretScene}, actor: player),
        failure('unavailable'),
      );
      for (final id in [offScene['id'], 'unknown', 'lord', shared['id']]) {
        expect(
          library.read({'id': id, 'revision': 1}, actor: player),
          failure('unavailable'),
        );
      }
      expect(
        library.save(role(game, 'denied'), actor: player),
        failure('forbidden'),
      );
      expect(
        library.preview({'memberId': 'lord'}, actor: player),
        failure('unavailable'),
      );
      expect(
        library.preview({'sessionId': second.id}, actor: player),
        failure('unavailable'),
      );
      expect(
        library.preview({'sessionId': second.id, 'memberId': 'player'}),
        failure('unavailable'),
      );
      final playerPreview = await library.preview({}, actor: player);
      expect(
        playerPreview['rendered'],
        'SYSTEM\n\nROLE\n\nFRAGMENT\n\nCOMMON1\n\nPRIVATE-PLAYER\n\nAPPEND',
      );
      final guest = PromptActor(
        sceneId: game,
        sessionId: second.id,
        memberId: 'guest',
        canWrite: true,
      );
      final guestPreview = await library.preview({}, actor: guest);
      expect(
        guestPreview['rendered'],
        'SYSTEM\n\nROLE\n\nFRAGMENT\n\nCOMMON2\n\nPRIVATE-GUEST\n\nAPPEND',
      );
      expect(
        (await library.save(
          role(game, 'authorized draft'),
          actor: guest,
        ))['body'],
        'authorized draft',
      );
      expect(
        library.save({...role(game, 'change'), 'id': card['id']}, actor: guest),
        failure('forbidden'),
      );
      expect(
        library.save({
          ...role(game, 'change'),
          'sessionId': first.id,
        }, actor: guest),
        failure('unavailable'),
      );
      expect(
        await library.commonNotesForMember(first.id, 'COMMON1'),
        'COMMON1',
      );
      expect(
        library.commonNotesForMember(second.id, 'COMMON1'),
        failure('invalid'),
      );
    },
  );
}
