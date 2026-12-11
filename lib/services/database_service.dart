import 'dart:io';

// 用 sqflite_common（纯 Dart）而不是 sqflite Flutter 插件：无头核心在纯 Dart VM
// 下也要能打开同一个数据库。`databaseFactory` 由组合根/测试在启动时用
// `sqfliteFfiInit()` + `databaseFactoryFfi` 注入（change `web-ui-core-shim`）。
import 'package:sqflite_common/sqflite.dart';
import 'package:path/path.dart' as p;

import 'config_service.dart';

class DatabaseService {
  /// change `group-parallel-reactions`：v12 → v13 只加
  /// `sessions.parallel_enabled INTEGER NOT NULL DEFAULT 0`（组并行反应开关）。
  ///
  /// change `group-smart-routing`：v13 → v14 只加 `sessions.owner_member_id TEXT`
  /// （组群主成员 id；可空、无回填，NULL = 无群主 = 既有「全员可反应」行为）。
  ///
  /// change `add-external-harness-agent`：v14 → v15 加四列（全部可空、无回填）：
  /// `sessions.external_thread_id` / `sessions.external_last_seq` /
  /// `group_members.external_thread_id` / `group_members.external_last_seq`
  /// （外部 harness 的 native thread 与增量投递水位；NULL = 未启动过 / 内置）。
  /// v16 adds optional per-turn presentation order to messages.
  static const _schemaVersion = 21;
  static Database? _db;

  /// Whether a database is currently open. Compaction-tree persistence
  /// (summary_nodes) is gated on this: hermetic widget tests inject fake
  /// repositories and never open a DB, so those paths must NOT lazily open the
  /// real user database as a side effect.
  static bool get isOpen => _db != null;

  static Future<Database> get database async {
    if (_db != null) return _db!;
    _db = await _init();
    return _db!;
  }

  static Future<Database> _init() async {
    final dir = ConfigService.configDir;
    await Directory(dir).create(recursive: true);
    return _openAt(dir);
  }

  static Future<Database> _openAt(String dir) async {
    final path = p.join(dir, 'aliasagent.db');
    String? backup;
    try {
      return await openDatabase(
        path,
        version: _schemaVersion,
        onConfigure: (db) async {
          await db.execute('PRAGMA foreign_keys = ON');
          final version = await db.getVersion();
          if (version > _schemaVersion) {
            throw StateError('数据库版本 $version 高于当前支持的 $_schemaVersion，请使用较新的程序打开 $path');
          }
          if (version == _schemaVersion) return;
          if (version == 0) {
            if ((await db.rawQuery(
                    "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' LIMIT 1"))
                .isNotEmpty) {
              throw StateError('已有数据库缺少版本号，保留原文件：$path');
            }
            return;
          }
          // VACUUM INTO also captures committed pages that are still in the WAL.
          final backups = await Directory(p.join(dir, 'backups')).create(recursive: true);
          final folder = await backups.createTemp('v$version-');
          final snapshot = p.join(folder.path, 'aliasagent.db');
          final pending = '$snapshot.partial';
          await db.execute('VACUUM INTO ?', [pending]);
          await db.execute('ATTACH DATABASE ? AS migration_backup', [pending]);
          try {
            final integrity = await db.rawQuery('PRAGMA migration_backup.quick_check');
            final saved = await db.rawQuery('PRAGMA migration_backup.user_version');
            if (integrity.length != 1 || integrity.single.values.single != 'ok' ||
                saved.single.values.single != version) {
              throw StateError('迁移备份校验失败：$snapshot');
            }
          } finally {
            await db.execute('DETACH DATABASE migration_backup');
          }
          await File(pending).rename(snapshot);
          backup = snapshot;
        },
        onCreate: _onCreate,
        onUpgrade: _onUpgrade,
        onOpen: (db) async {
          // The runtime lock keeps this database exclusive to one core.
          await db.update('group_tasks', {'status': 'interrupted', 'stop_reason': 'interrupted'},
              where: "status IN ('accepted','running')");
          await db.update('send_receipts', {'status': 'interrupted'},
              where: "status = 'accepted'");
        },
        onDowngrade: (db, oldVersion, _) async {
          throw StateError('拒绝降级数据库 $path（版本 $oldVersion）');
        },
      );
    } catch (error) {
      if (backup != null) {
        throw StateError('迁移失败：$error。关闭应用后可从备份恢复：$backup');
      }
      rethrow;
    }
  }

  /// Only for testing — inject a database opened at a custom path.
  ///
  /// 先关掉上一个连接：测试按文件顺序复用这个单例，不关会泄漏句柄，也会让
  /// "上一用例的库"继续挂在进程里（change `improve-chat-tool-experience` 1.1 的
  /// 用例隔离要求）。
  static Future<void> openAt(String dirPath) async {
    await _db?.close();
    _db = null;
    _db = await _openAt(dirPath);
  }

  /// Create the current schema. Used by both _init and openAt so the test path
  /// mirrors the production path exactly (spec: openAt mirrors schema).
  static Future<void> _onCreate(Database db, int version) async {
    await db.execute('''
      CREATE TABLE sessions (
        id TEXT PRIMARY KEY,
        title TEXT NOT NULL DEFAULT 'New Chat',
        agent_type TEXT NOT NULL DEFAULT 'general',
        parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        tree_version INTEGER NOT NULL DEFAULT 0,
        dirty_since_seq INTEGER NOT NULL DEFAULT 0,
        kind TEXT NOT NULL DEFAULT 'single',
        overrides_json TEXT,
        reactions_enabled INTEGER NOT NULL DEFAULT 1,
        max_reaction_rounds INTEGER,
        workspace TEXT,
        parallel_enabled INTEGER NOT NULL DEFAULT 0,
        owner_member_id TEXT,
        external_thread_id TEXT,
        external_last_seq INTEGER
      )
    ''');
    await db.execute('''
      CREATE TABLE messages (
        id TEXT PRIMARY KEY,
        seq INTEGER,
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        role TEXT NOT NULL CHECK(role IN ('user', 'assistant')),
        content TEXT NOT NULL,
        tool_calls TEXT,
        thinking_json TEXT,
        token_count INTEGER,
        output_token_count INTEGER,
        attachments TEXT,
        created_at INTEGER NOT NULL,
        author TEXT,
        visibility TEXT NOT NULL DEFAULT 'public',
        display_parts TEXT
      )
    ''');
    await db.execute(
        'CREATE INDEX idx_messages_session ON messages(session_id)');
    // Stable ordering key for compaction tree spans (per-session, monotonic).
    await db.execute(
        'CREATE INDEX idx_messages_seq ON messages(session_id, seq)');
    await db.execute(
        'CREATE INDEX idx_sessions_updated ON sessions(updated_at DESC)');
    await _createSummaryNodes(db);
    await _createGroupMembers(db);
    await _installSummaryIntegrity(db);
    await _createScenarioPromptLibrary(db);
    await _createSendReceipts(db);
    await _createGroupTasks(db);
  }

  static Future<void> _createGroupTasks(Database db) async {
    await db.execute("""
      CREATE TABLE IF NOT EXISTS group_tasks (
        group_id TEXT NOT NULL, client_send_id TEXT NOT NULL,
        status TEXT NOT NULL, stop_reason TEXT,
        PRIMARY KEY(group_id,client_send_id),
        FOREIGN KEY(group_id,client_send_id) REFERENCES send_receipts(session_id,client_send_id) ON DELETE CASCADE
      )
    """);
    // The existing receipt insert atomically accepts both text and speaker-only sends.
    await db.execute("""
      CREATE TRIGGER IF NOT EXISTS accept_group_task AFTER INSERT ON send_receipts
      WHEN NEW.kind = 'group' BEGIN
        INSERT INTO group_tasks(group_id,client_send_id,status)
        VALUES(NEW.session_id,NEW.client_send_id,'accepted');
      END
    """);
    await db.execute("""
      CREATE TABLE IF NOT EXISTS group_task_evidence (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        group_id TEXT NOT NULL, client_send_id TEXT NOT NULL,
        kind TEXT NOT NULL, ref TEXT, detail TEXT,
        FOREIGN KEY(group_id,client_send_id) REFERENCES group_tasks ON DELETE CASCADE,
        UNIQUE(group_id,client_send_id,kind,ref)
      )
    """);
    await db.execute('CREATE INDEX IF NOT EXISTS idx_group_task_page ON group_task_evidence(group_id,client_send_id,id)');
  }

  static Future<void> _createSendReceipts(Database db) async {
    await db.execute("""
      CREATE TABLE send_receipts (
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        client_send_id TEXT NOT NULL,
        kind TEXT NOT NULL,
        fingerprint TEXT NOT NULL,
        user_seq INTEGER,
        status TEXT NOT NULL,
        result_json TEXT,
        PRIMARY KEY(session_id, client_send_id)
      )
    """);
  }

  static Future<void> _createScenarioPromptLibrary(Database db) async {
    await db.execute('''
      CREATE TABLE prompt_scenes (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL
      )
    ''');
    await db.insert('prompt_scenes', {'id': 'shared', 'name': '共享库'});
    await db.execute('''
      CREATE TABLE prompt_items (
        id TEXT PRIMARY KEY,
        scene_id TEXT NOT NULL REFERENCES prompt_scenes(id),
        kind TEXT NOT NULL CHECK(kind IN ('role', 'fragment')),
        archived INTEGER NOT NULL DEFAULT 0,
        latest_revision INTEGER NOT NULL,
        published_from_id TEXT,
        published_from_revision INTEGER,
        UNIQUE(published_from_id, published_from_revision)
      )
    ''');
    await db.execute('CREATE INDEX idx_prompt_items_scene ON prompt_items(scene_id, archived)');
    await db.execute('''
      CREATE TABLE prompt_revisions (
        item_id TEXT NOT NULL REFERENCES prompt_items(id),
        revision INTEGER NOT NULL,
        content_json TEXT NOT NULL,
        PRIMARY KEY(item_id, revision)
      )
    ''');
    await db.execute('''
      CREATE TABLE prompt_common_notes (
        session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
        body TEXT NOT NULL
      )
    ''');
    await db.execute('''
      CREATE TABLE prompt_snapshots (
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        recipient_key TEXT NOT NULL,
        member_id TEXT REFERENCES group_members(id) ON DELETE CASCADE,
        snapshot_json TEXT NOT NULL,
        PRIMARY KEY(session_id, recipient_key)
      )
    ''');
  }

  /// 组成员表（change `agent-group-chat` D14 / D17）。
  ///
  /// 成员 id 是**稳定身份**（`messages.author` 存它，改名不改归属）。移除是软删
  /// （写 `removed_at`、行保留）：唯一性只在**未移除**成员之间成立，靠部分唯一索引
  /// `WHERE removed_at IS NULL`，删掉之后同名重建是新 id、不撞旧行。
  static Future<void> _createGroupMembers(Database db) async {
    await db.execute('''
      CREATE TABLE IF NOT EXISTS group_members (
        id TEXT PRIMARY KEY,
        group_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        template_name TEXT NOT NULL,
        overrides_json TEXT,
        removed_at INTEGER,
        created_at INTEGER NOT NULL,
        external_thread_id TEXT,
        external_last_seq INTEGER
      )
    ''');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_group_members_group ON group_members(group_session_id)');
    await db.execute(
        'CREATE UNIQUE INDEX IF NOT EXISTS idx_group_members_active_name '
        'ON group_members(group_session_id, name) WHERE removed_at IS NULL');
  }

  /// Compaction tree table. Derived index over messages — originals are never
  /// deleted/overwritten by compaction. Keyed by (session_id, member_id, level,
  /// start_seq, end_seq) with a leaf-owner index and dense non-overlap constraint
  /// via covered_min/covered_max_seq.
  ///
  /// `member_id` 是**成员作用域**（change `agent-group-chat`）：单 Agent 会话为空
  /// （NULL），组会话按成员的投影视图各存一条；同一 span 两个成员各一行、互不覆盖。
  static Future<void> _createSummaryNodes(Database db) async {
    await db.execute('''
      CREATE TABLE IF NOT EXISTS summary_nodes (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        member_id TEXT,
        level INTEGER NOT NULL,
        start_seq INTEGER NOT NULL,
        end_seq INTEGER NOT NULL,
        node_type TEXT NOT NULL,
        parent_id INTEGER,
        summary_json TEXT,
        token_cost INTEGER,
        summary_prompt_version INTEGER,
        model TEXT,
        covered_min_seq INTEGER NOT NULL,
        covered_max_seq INTEGER NOT NULL
      )
    ''');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_summary_nodes_session ON summary_nodes(session_id)');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_summary_nodes_span ON summary_nodes(session_id, member_id, level, start_seq, end_seq)');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_summary_nodes_leaf_owner ON summary_nodes(session_id, member_id, covered_min_seq, covered_max_seq)');
    await _createGroupActivities(db);
  }

  static Future<void> _createGroupActivities(Database db) async {
    await db.execute('''
      CREATE TABLE IF NOT EXISTS group_activities (
        activity_order INTEGER PRIMARY KEY AUTOINCREMENT,
        id TEXT NOT NULL UNIQUE,
        group_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        member_id TEXT NOT NULL REFERENCES group_members(id) ON DELETE CASCADE,
        run_id TEXT NOT NULL,
        process_id TEXT NOT NULL,
        call_id TEXT NOT NULL,
        tool_name TEXT NOT NULL,
        position INTEGER NOT NULL,
        after_seq INTEGER NOT NULL,
        status TEXT NOT NULL,
        control INTEGER NOT NULL,
        UNIQUE(group_id, member_id, run_id, call_id)
      )
    ''');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_group_activity_page ON group_activities(group_id, position)');
    await db.execute(
        'CREATE INDEX IF NOT EXISTS idx_group_activity_run ON group_activities(group_id, run_id)');
  }

  /// A null proof marks a historical or invalidated row. Invalidation executes
  /// in the statement that changes the source, including during rollback.
  static Future<void> _installSummaryIntegrity(Database db) async {
    final cols = await db.rawQuery('PRAGMA table_info(summary_nodes)');
    if (cols.isEmpty) return; // Partial historical database fixtures.
    if (!cols.any((row) => row['name'] == 'source_proof')) {
      await db.execute('ALTER TABLE summary_nodes ADD COLUMN source_proof TEXT');
    }
    await db.execute('''
      CREATE TABLE IF NOT EXISTS summary_dependencies (
        node_id INTEGER NOT NULL REFERENCES summary_nodes(id) ON DELETE CASCADE,
        source_id INTEGER NOT NULL REFERENCES summary_nodes(id) ON DELETE CASCADE,
        PRIMARY KEY(node_id, source_id)
      )
    ''');
    await db.execute('CREATE INDEX IF NOT EXISTS idx_summary_dependency_source '
        'ON summary_dependencies(source_id)');
    // A reference can precede the new L1 span; its dependents cannot be
    // found by a source-message range alone. Walk all generations in one SQL
    // statement, independent of SQLite's recursive_triggers setting.
    const invalidateDependents = '''
      UPDATE summary_nodes SET source_proof = NULL
      WHERE source_proof IS NOT NULL AND id IN (
        WITH RECURSIVE dependents(id) AS (
          SELECT node_id FROM summary_dependencies WHERE source_id = OLD.id
          UNION
          SELECT edge.node_id FROM summary_dependencies edge
            JOIN dependents ON edge.source_id = dependents.id
        ) SELECT id FROM dependents);
    ''';
    await db.execute('''
      CREATE TRIGGER IF NOT EXISTS invalidate_summary_dependents
      AFTER UPDATE OF source_proof ON summary_nodes
      WHEN OLD.source_proof IS NOT NULL AND NEW.source_proof IS NULL
      BEGIN $invalidateDependents END
    ''');
    await db.execute('''
      CREATE TRIGGER IF NOT EXISTS invalidate_deleted_summary_dependents
      BEFORE DELETE ON summary_nodes WHEN OLD.source_proof IS NOT NULL
      BEGIN $invalidateDependents END
    ''');
    // Match both old and new visibility: moving a message between members
    // invalidates its old owner's projection as well as its new owner's.
    String covers(String row) =>
        '''session_id = $row.session_id AND $row.seq BETWEEN covered_min_seq AND covered_max_seq
           AND (member_id IS NULL OR $row.visibility != 'private-to-author' OR member_id = $row.author)''';

    await db.execute('''
      CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_edit AFTER UPDATE OF
        seq, session_id, content, role, author, visibility, attachments, tool_calls, thinking_json ON messages
      BEGIN
        UPDATE summary_nodes SET source_proof = NULL
        WHERE source_proof IS NOT NULL AND ( (${covers('OLD')}) OR (${covers('NEW')}) );
      END
    ''');
    for (final event in ['INSERT', 'DELETE']) {
      final row = event == 'INSERT' ? 'NEW' : 'OLD';
      await db.execute('''
        CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_$event AFTER $event ON messages
        BEGIN
          UPDATE summary_nodes SET source_proof = NULL
          WHERE source_proof IS NOT NULL AND ${covers(row)};
        END
      ''');
    }
    await db.execute('''
      CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_rename AFTER UPDATE OF name ON group_members
      WHEN OLD.name != NEW.name
      BEGIN
        UPDATE summary_nodes SET source_proof = NULL
        WHERE source_proof IS NOT NULL AND session_id = NEW.group_session_id
          AND member_id != NEW.id AND EXISTS (
            SELECT 1 FROM messages WHERE session_id = NEW.group_session_id AND author = NEW.id
            AND visibility = 'public' AND seq BETWEEN covered_min_seq AND covered_max_seq);
      END
    ''');
  }

  /// Migrate schema versions 1→current sequentially.
  static Future<void> _onUpgrade(Database db, int oldV, int newV) async {
    if (oldV <= 1) {
      await db.execute(
          'ALTER TABLE messages ADD COLUMN tool_calls TEXT');
    }
    if (oldV <= 2) {
      await db.execute(
          'ALTER TABLE messages ADD COLUMN thinking_json TEXT');
    }
    if (oldV <= 3) {
      // v3 → v4: stable seq ordering key + compaction tree table + per-session
      // tree_version. Legacy messages are NOT pre-built into rollups — they
      // remain uncompressed leaves, built lazily forward (design: no legacy
      // rollup). seq is backfilled best-effort by rowid (monotonic per insert).
      await db.execute('ALTER TABLE messages ADD COLUMN seq INTEGER');
      await db.execute(
          'CREATE INDEX IF NOT EXISTS idx_messages_seq ON messages(session_id, seq)');
      await db.execute(
          'ALTER TABLE sessions ADD COLUMN tree_version INTEGER NOT NULL DEFAULT 0');
      await _createSummaryNodes(db);
      // Backfill seq for existing rows: rowid is unique + monotonic, giving a
      // stable total order even for same-millisecond inserts. Best-effort.
      await db.execute('UPDATE messages SET seq = rowid WHERE seq IS NULL');
    }
    if (oldV <= 4) {
      // v4 → v5: dirty-since-seq watermark for lazy compaction recompute. The
      // low watermark (min changed seq) lets _resolveSummaries reuse cached
      // summaries for spans strictly below it (clean) and regenerate stale ones.
      await db.execute('ALTER TABLE sessions ADD COLUMN dirty_since_seq INTEGER NOT NULL DEFAULT 0');
    }
    if (oldV <= 5) {
      // v5 → v6: persist measured output tokens alongside input (task 7.3) so the
      // usage telemetry is complete, not just input-only.
      await db.execute('ALTER TABLE messages ADD COLUMN output_token_count INTEGER');
    }
    if (oldV <= 6) {
      // v6 → v7: 图片附件只记路径（add-image-input，用户要求"历史先只存路径"）。
      // 存的是 `[{"path":"…"}]`；旧行保持 NULL，等价于"没有附件"。
      await db.execute('ALTER TABLE messages ADD COLUMN attachments TEXT');
    }
    if (oldV <= 7) {
      // v7 → v8：一次性子 Agent 的运行记录指向父会话（add-spawn-subagent-tool）。
      // 既有顶层会话保持 NULL；列上的外键让删除父会话时子记录随父删除。
      await db.execute(
          'ALTER TABLE sessions ADD COLUMN parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE');
    }
    if (oldV <= 8) {
      // v8 → v9：群聊（change `agent-group-chat` D14）。只加列 / 加表 / 加索引，
      // 不删任何行；旧行语义：visibility='public'、author=NULL、kind='single'、
      // overrides_json=NULL、member_id=NULL（= 单会话路径）。
      await db.execute('ALTER TABLE messages ADD COLUMN author TEXT');
      await db.execute(
          "ALTER TABLE messages ADD COLUMN visibility TEXT NOT NULL DEFAULT 'public'");
      await db.execute(
          "ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'single'");
      await db.execute('ALTER TABLE sessions ADD COLUMN overrides_json TEXT');
      // 从更老的版本（≤3）升上来时 `_createSummaryNodes` 已经带 member_id，这里不能
      // 再 ADD 一次（SQLite 会报 duplicate column）；按真实列名判断。手工造的残缺
      // 旧库可能根本没有这张表（真实 v4 起一定有），那就不动它。
      final summaryTables = (await db.rawQuery(
              "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'summary_nodes'"))
          .isNotEmpty;
      final summaryColumns = summaryTables
          ? (await db.rawQuery('PRAGMA table_info(summary_nodes)'))
              .map((row) => row['name'])
              .toSet()
          : const <String>{};
      if (summaryTables && !summaryColumns.contains('member_id')) {
        await db.execute('ALTER TABLE summary_nodes ADD COLUMN member_id TEXT');
      }
      await _createGroupMembers(db);
      // 含成员作用域的索引：span 查询与 leaf_owner 查询都按 (session, member) 先过滤。
      // 旧索引（不含 member）在纯新增的升级里可以直接重建：它们只是索引，不承载数据。
      if (summaryTables) {
        await db.execute('DROP INDEX IF EXISTS idx_summary_nodes_span');
        await db.execute('DROP INDEX IF EXISTS idx_summary_nodes_leaf_owner');
        await db.execute(
            'CREATE INDEX IF NOT EXISTS idx_summary_nodes_span ON summary_nodes(session_id, member_id, level, start_seq, end_seq)');
        await db.execute(
            'CREATE INDEX IF NOT EXISTS idx_summary_nodes_leaf_owner ON summary_nodes(session_id, member_id, covered_min_seq, covered_max_seq)');
      }
    }
    if (oldV <= 9) {
      // v9 → v10：组的**自发反应开关**（change `group-reactive-mode` D1 / D8）。
      // 只加这一列 + 回填既有组行，不删行、不改既有列。
      //
      // 回填口径刻意是「新组默认开、旧组升级默认关」：升级用户的既有群聊保持原来的
      // 点名体验（他们可以在组视图里自己打开），而新建组享受自发反应。
      // 旧**单会话**行保持列默认 1（对单 Agent 行为无意义，但验收要能分别断言）。
      //
      // **不要在这里加 `max_reaction_rounds`**：它属于 v10 → v11（见下）。
      // 上一轮同步实现已经把这个库升到 v10、只加了本列；版本号在同步→异步返工之间
      // 撞车，若把上限列留在本分支，真实库（oldV=10）永远不会补列，导致
      // `INSERT ... max_reaction_rounds` 报「table sessions has no column named …」。
      await db.execute(
          'ALTER TABLE sessions ADD COLUMN reactions_enabled INTEGER NOT NULL DEFAULT 1');
      await db.execute(
          "UPDATE sessions SET reactions_enabled = 0 WHERE kind = 'group'");
    }
    if (oldV <= 10) {
      // v10 → v11：组的**反应轮数上限**（change `group-reactive-mode` R.1 / D13）。
      //
      // 两种库都走这里：① 从 v9 及更早升上来（上一个分支刚加了开关列）；
      // ② **已经是 v10、但缺上限列**的库 —— 即上一轮同步实现升上来的真实用户库。
      // 只加可空列，既有行保持 NULL（= 用产品默认 8），不回填。
      await db.execute(
          'ALTER TABLE sessions ADD COLUMN max_reaction_rounds INTEGER');
    }
    if (oldV <= 11) {
      // v11 → v12：会话 / 组的工作路径（change `custom-workspace` design D2）。
      //
      // 只加**可空**列，既有行保持 NULL（= 未设置，沿用既有缺省 `ConfigService.homeDir`）；
      // **不回填**缺省主目录 —— 那会把「缺省」冻成用户没选过的路径。不删行、不改既有列。
      await db.execute('ALTER TABLE sessions ADD COLUMN workspace TEXT');
    }
    if (oldV <= 12) {
      // v12 → v13：组的**并行反应开关**（change `group-parallel-reactions` D1）。
      //
      // 只加这一列、不删行、不改既有列。口径刻意是「新组默认开、旧组升级默认关」：
      // 既有群聊保持串行体验（升级零惊喜），想要并行的旧组在组视图里手动打开。
      // `NOT NULL DEFAULT 0` 让 SQLite 在 ADD COLUMN 时把既有行一并回填成 0；
      // 新建组的代码路径（`Session` 构造缺省 / `SessionRepository.create`）显式写 1。
      await db.execute(
          'ALTER TABLE sessions ADD COLUMN parallel_enabled INTEGER NOT NULL DEFAULT 0');
    }
    if (oldV <= 13) {
      // v13 → v14：组的**群主**（change `group-smart-routing` D1）。
      //
      // 只加**可空**列，既有行保持 NULL（= 无群主 = 编排未开启，行为与引入前逐字一致）；
      // **不回填**任何猜测值（谁当群主是用户的选择，不是迁移能拍的）。不删行、不改既有列。
      await db.execute('ALTER TABLE sessions ADD COLUMN owner_member_id TEXT');
    }
    if (oldV <= 14) {
      // v14 → v15：外部 harness 的 native thread 与增量水位（change
      // `add-external-harness-agent` D8）。四列全部**可空、无回填**；NULL 的语义是
      // 「未启动过 / 内置种类」，迁移不猜值、不删行、不改既有列。
      //
      // 从非常老的库（v8 及更早）升上来时，上面的 `oldV <= 8` 分支已经用**当前**的
      // `_createGroupMembers` 建过 group_members（它现在带这两列）—— 所以逐列检查
      // 「已存在就跳过」，避免 duplicate column（同一路径也保证幂等）。
      Future<void> addIfMissing(String table, String column, String type) async {
        // 手工夹具 / 极老库可能根本没有这张表：没有表就跳过（不制造空表）。
        final tableExists = (await db.rawQuery(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?",
                [table]))
            .isNotEmpty;
        if (!tableExists) return;
        final cols = await db.rawQuery('PRAGMA table_info($table)');
        if (cols.any((row) => row['name'] == column)) return;
        await db.execute('ALTER TABLE $table ADD COLUMN $column $type');
      }

      await addIfMissing('sessions', 'external_thread_id', 'TEXT');
      await addIfMissing('sessions', 'external_last_seq', 'INTEGER');
      await addIfMissing('group_members', 'external_thread_id', 'TEXT');
      await addIfMissing('group_members', 'external_last_seq', 'INTEGER');
    }
    if (oldV < 16) {
      await db.execute('ALTER TABLE messages ADD COLUMN display_parts TEXT');
    }
    if (oldV < 17) await _createGroupActivities(db);
    if (oldV < 18) await _createScenarioPromptLibrary(db);
    if (oldV < 19) await _createSendReceipts(db);
    if (oldV < 20) await _installSummaryIntegrity(db);
    if (oldV < 21) await _createGroupTasks(db);

  }

  /// Only for testing — reset singleton.
  static void reset() {
    _db = null;
  }

  /// Close the database connection. Must be called before deleting temp DB files.
  static Future<void> close() async {
    await _db?.close();
    _db = null;
  }
}
