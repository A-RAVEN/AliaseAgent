-- Schema 21. Shared with the legacy DatabaseService, including the proof
-- invalidation graph and transactional receipt-to-task trigger.
CREATE TABLE IF NOT EXISTS sessions (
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
);

CREATE TABLE IF NOT EXISTS messages (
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
);

CREATE INDEX IF NOT EXISTS idx_messages_session ON messages(session_id);

CREATE INDEX IF NOT EXISTS idx_messages_seq ON messages(session_id, seq);

CREATE INDEX IF NOT EXISTS idx_sessions_updated ON sessions(updated_at DESC);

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
);

CREATE INDEX IF NOT EXISTS idx_group_members_group ON group_members(group_session_id);

CREATE UNIQUE INDEX IF NOT EXISTS idx_group_members_active_name ON group_members(group_session_id, name) WHERE removed_at IS NULL;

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
  covered_max_seq INTEGER NOT NULL,
  source_proof TEXT
);

CREATE INDEX IF NOT EXISTS idx_summary_nodes_session ON summary_nodes(session_id);

CREATE INDEX IF NOT EXISTS idx_summary_nodes_span ON summary_nodes(session_id, member_id, level, start_seq, end_seq);

CREATE INDEX IF NOT EXISTS idx_summary_nodes_leaf_owner ON summary_nodes(session_id, member_id, covered_min_seq, covered_max_seq);

CREATE TABLE IF NOT EXISTS summary_dependencies (
  node_id INTEGER NOT NULL REFERENCES summary_nodes(id) ON DELETE CASCADE,
  source_id INTEGER NOT NULL REFERENCES summary_nodes(id) ON DELETE CASCADE,
  PRIMARY KEY(node_id, source_id)
);

CREATE INDEX IF NOT EXISTS idx_summary_dependency_source ON summary_dependencies(source_id);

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
);

CREATE INDEX IF NOT EXISTS idx_group_activity_page ON group_activities(group_id, position);

CREATE INDEX IF NOT EXISTS idx_group_activity_run ON group_activities(group_id, run_id);

CREATE TABLE IF NOT EXISTS prompt_scenes (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL
);

INSERT OR IGNORE INTO prompt_scenes(id,name) VALUES ('shared','共享库');

CREATE TABLE IF NOT EXISTS prompt_items (
  id TEXT PRIMARY KEY,
  scene_id TEXT NOT NULL REFERENCES prompt_scenes(id),
  kind TEXT NOT NULL CHECK(kind IN ('role', 'fragment')),
  archived INTEGER NOT NULL DEFAULT 0,
  latest_revision INTEGER NOT NULL,
  published_from_id TEXT,
  published_from_revision INTEGER,
  UNIQUE(published_from_id, published_from_revision)
);

CREATE INDEX IF NOT EXISTS idx_prompt_items_scene ON prompt_items(scene_id, archived);

CREATE TABLE IF NOT EXISTS prompt_revisions (
  item_id TEXT NOT NULL REFERENCES prompt_items(id),
  revision INTEGER NOT NULL,
  content_json TEXT NOT NULL,
  PRIMARY KEY(item_id, revision)
);

CREATE TABLE IF NOT EXISTS prompt_common_notes (
  session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
  body TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_snapshots (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  recipient_key TEXT NOT NULL,
  member_id TEXT REFERENCES group_members(id) ON DELETE CASCADE,
  snapshot_json TEXT NOT NULL,
  PRIMARY KEY(session_id, recipient_key)
);

CREATE TABLE IF NOT EXISTS send_receipts (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  client_send_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  user_seq INTEGER,
  status TEXT NOT NULL,
  result_json TEXT,
  PRIMARY KEY(session_id, client_send_id)
);

CREATE TABLE IF NOT EXISTS group_tasks (
  group_id TEXT NOT NULL, client_send_id TEXT NOT NULL,
  status TEXT NOT NULL, stop_reason TEXT,
  PRIMARY KEY(group_id,client_send_id),
  FOREIGN KEY(group_id,client_send_id) REFERENCES send_receipts(session_id,client_send_id) ON DELETE CASCADE
);

CREATE TRIGGER IF NOT EXISTS accept_group_task AFTER INSERT ON send_receipts
WHEN NEW.kind = 'group' BEGIN
  INSERT INTO group_tasks(group_id,client_send_id,status)
  VALUES(NEW.session_id,NEW.client_send_id,'accepted');
END;

CREATE TABLE IF NOT EXISTS group_task_evidence (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id TEXT NOT NULL, client_send_id TEXT NOT NULL,
  kind TEXT NOT NULL, ref TEXT, detail TEXT,
  FOREIGN KEY(group_id,client_send_id) REFERENCES group_tasks ON DELETE CASCADE,
  UNIQUE(group_id,client_send_id,kind,ref)
);

CREATE INDEX IF NOT EXISTS idx_group_task_page ON group_task_evidence(group_id,client_send_id,id);

CREATE TRIGGER IF NOT EXISTS invalidate_summary_dependents
AFTER UPDATE OF source_proof ON summary_nodes
WHEN OLD.source_proof IS NOT NULL AND NEW.source_proof IS NULL
BEGIN UPDATE summary_nodes SET source_proof = NULL
WHERE source_proof IS NOT NULL AND id IN (
  WITH RECURSIVE dependents(id) AS (
    SELECT node_id FROM summary_dependencies WHERE source_id = OLD.id
    UNION
    SELECT edge.node_id FROM summary_dependencies edge
      JOIN dependents ON edge.source_id = dependents.id
  ) SELECT id FROM dependents); END;

CREATE TRIGGER IF NOT EXISTS invalidate_deleted_summary_dependents
BEFORE DELETE ON summary_nodes WHEN OLD.source_proof IS NOT NULL
BEGIN UPDATE summary_nodes SET source_proof = NULL
WHERE source_proof IS NOT NULL AND id IN (
  WITH RECURSIVE dependents(id) AS (
    SELECT node_id FROM summary_dependencies WHERE source_id = OLD.id
    UNION
    SELECT edge.node_id FROM summary_dependencies edge
      JOIN dependents ON edge.source_id = dependents.id
  ) SELECT id FROM dependents); END;

CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_edit AFTER UPDATE OF
  seq, session_id, content, role, author, visibility, attachments, tool_calls, thinking_json ON messages
BEGIN
  UPDATE summary_nodes SET source_proof = NULL
  WHERE source_proof IS NOT NULL AND ( (session_id = OLD.session_id AND OLD.seq BETWEEN covered_min_seq AND covered_max_seq
     AND (member_id IS NULL OR OLD.visibility != 'private-to-author' OR member_id = OLD.author)) OR (session_id = NEW.session_id AND NEW.seq BETWEEN covered_min_seq AND covered_max_seq
     AND (member_id IS NULL OR NEW.visibility != 'private-to-author' OR member_id = NEW.author)) );
END;

CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_INSERT AFTER INSERT ON messages
  BEGIN
    UPDATE summary_nodes SET source_proof = NULL
    WHERE source_proof IS NOT NULL AND session_id = NEW.session_id AND NEW.seq BETWEEN covered_min_seq AND covered_max_seq
           AND (member_id IS NULL OR NEW.visibility != 'private-to-author' OR member_id = NEW.author);
  END;

CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_DELETE AFTER DELETE ON messages
  BEGIN
    UPDATE summary_nodes SET source_proof = NULL
    WHERE source_proof IS NOT NULL AND session_id = OLD.session_id AND OLD.seq BETWEEN covered_min_seq AND covered_max_seq
           AND (member_id IS NULL OR OLD.visibility != 'private-to-author' OR member_id = OLD.author);
  END;

CREATE TRIGGER IF NOT EXISTS invalidate_summary_on_rename AFTER UPDATE OF name ON group_members
WHEN OLD.name != NEW.name
BEGIN
  UPDATE summary_nodes SET source_proof = NULL
  WHERE source_proof IS NOT NULL AND session_id = NEW.group_session_id
    AND member_id != NEW.id AND EXISTS (
      SELECT 1 FROM messages WHERE session_id = NEW.group_session_id AND author = NEW.id
      AND visibility = 'public' AND seq BETWEEN covered_min_seq AND covered_max_seq);
END;
