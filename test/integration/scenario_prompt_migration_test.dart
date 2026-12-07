import 'dart:io';

import 'package:alias_agent/services/database_service.dart';
import 'package:alias_agent/services/scenario_prompt_service.dart';
import 'package:alias_agent/services/session_repository.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as path;
import 'package:sqflite_common_ffi/sqflite_ffi.dart';

void main() {
  sqfliteFfiInit();
  databaseFactory = databaseFactoryFfi;

  test(
    'v17 sessions survive upgrade and prompt libraries are isolated by environment',
    () async {
      final root = await Directory.systemTemp.createTemp(
        'scenario_prompt_migration_',
      );
      addTearDown(() async {
        await DatabaseService.close();
        await root.delete(recursive: true);
      });
      final dev = await Directory(path.join(root.path, 'dev')).create();
      final testEnv = await Directory(path.join(root.path, 'test')).create();
      final old = await openDatabase(
        path.join(dev.path, 'aliasagent.db'),
        version: 17,
        onCreate: (db, _) async {
          await db.execute('''
          CREATE TABLE sessions (
            id TEXT PRIMARY KEY, title TEXT NOT NULL, agent_type TEXT NOT NULL,
            parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
            created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
            tree_version INTEGER NOT NULL DEFAULT 0, dirty_since_seq INTEGER NOT NULL DEFAULT 0,
            kind TEXT NOT NULL DEFAULT 'single', overrides_json TEXT,
            reactions_enabled INTEGER NOT NULL DEFAULT 1, max_reaction_rounds INTEGER,
            workspace TEXT, parallel_enabled INTEGER NOT NULL DEFAULT 0,
            owner_member_id TEXT, external_thread_id TEXT, external_last_seq INTEGER
          )
        ''');
          await db.execute('CREATE TABLE group_members (id TEXT PRIMARY KEY)');
        },
      );
      await old.insert('sessions', {
        'id': 'legacy-session',
        'title': 'Legacy',
        'agent_type': 'general',
        'created_at': 100,
        'updated_at': 200,
        'external_thread_id': 'codex-thread',
      });
      await old.close();

      const library = ScenarioPromptService();
      await DatabaseService.openAt(dev.path);
      final recovered = await SessionRepository().get('legacy-session');
      expect(recovered?.title, 'Legacy');
      expect(recovered?.externalThreadId, 'codex-thread');
      expect(await library.readSnapshot('legacy-session'), isNull);
      expect(await (await DatabaseService.database).getVersion(), 18);
      final scene = await library.createScene('Development');
      await library.save({
        'sceneId': scene['id'],
        'kind': 'fragment',
        'name': 'Development entry',
        'summary': 'dev only',
        'body': 'DEV',
      });

      await DatabaseService.openAt(testEnv.path);
      expect((await library.listScenes()).single['id'], 'shared');
      expect(await library.search({'sceneId': scene['id']}), isEmpty);
      expect(await SessionRepository().get('legacy-session'), isNull);
      final testScene = await library.createScene('Test');
      await DatabaseService.openAt(dev.path);
      expect(
        (await library.listScenes()).map((item) => item['id']),
        unorderedEquals([scene['id'], 'shared']),
      );
      expect(await library.search({'sceneId': testScene['id']}), isEmpty);
      expect(
        (await library.search({'sceneId': scene['id']})).single['name'],
        'Development entry',
      );
    },
  );
}
