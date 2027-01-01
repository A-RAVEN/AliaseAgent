-- Schema 30. Shared with the legacy DatabaseService, including the proof
-- invalidation graph and transactional receipt-to-task trigger.
-- Survives group deletion so a lost acknowledgement cannot recreate it.
CREATE TABLE IF NOT EXISTS group_create_receipts (
  scope TEXT NOT NULL,
  request_id TEXT NOT NULL,
  digest TEXT NOT NULL,
  group_id TEXT NOT NULL,
  member_ids TEXT NOT NULL,
  PRIMARY KEY(scope, request_id)
);
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL DEFAULT 'New Chat',
  auto_title INTEGER NOT NULL DEFAULT 0,
  agent_type TEXT NOT NULL DEFAULT 'general',
  parent_session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
  parent_group_id TEXT REFERENCES sessions(id) ON DELETE RESTRICT,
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
  history_after_seq INTEGER,
  legacy_until_seq INTEGER,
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

CREATE TABLE IF NOT EXISTS context_retention (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  member_id TEXT NOT NULL REFERENCES group_members(id) ON DELETE CASCADE,
  message_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  fingerprint TEXT NOT NULL,
  retained INTEGER NOT NULL CHECK(retained IN (0,1)),
  actor TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(session_id,member_id,message_id)
);

CREATE TABLE IF NOT EXISTS context_sources (
  node_id INTEGER PRIMARY KEY REFERENCES summary_nodes(id) ON DELETE CASCADE,
  source_ref TEXT NOT NULL UNIQUE,
  seal TEXT NOT NULL,
  active INTEGER NOT NULL DEFAULT 0
);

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

CREATE INDEX IF NOT EXISTS idx_group_send_seq ON send_receipts(session_id,user_seq) WHERE kind='group';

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

CREATE INDEX IF NOT EXISTS idx_group_public_evidence ON group_task_evidence(group_id,ref) WHERE kind='publicMessages';
CREATE INDEX IF NOT EXISTS idx_group_activity_evidence ON group_task_evidence(group_id,ref) WHERE kind='toolSummaries';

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

-- A display name changes neither the sender identity nor the stored source.
-- Group work is independent of group_tasks (send receipts).
CREATE TABLE IF NOT EXISTS group_work (
  id TEXT PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  title TEXT NOT NULL, publisher TEXT NOT NULL, state TEXT NOT NULL,
  runner TEXT, execution TEXT, reason TEXT, updated INTEGER NOT NULL, acceptance TEXT, request_id TEXT, published_seq INTEGER,
  CHECK (state IN ('proposed','rejected','open','active','submitted','done','failed','cancelled','stopping')),
  CHECK (state NOT IN ('active','stopping') OR (runner IS NOT NULL AND execution IS NOT NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS one_work_per_member ON group_work(sid,runner) WHERE state IN ('active','stopping');
CREATE INDEX IF NOT EXISTS work_by_group ON group_work(sid,updated);
CREATE INDEX IF NOT EXISTS work_by_request ON group_work(sid,request_id,state);
CREATE TABLE IF NOT EXISTS work_events (
  seq INTEGER PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  actor TEXT NOT NULL, request TEXT NOT NULL, fingerprint TEXT NOT NULL, result TEXT NOT NULL,
  turn_key TEXT, action TEXT,
  UNIQUE(sid,actor,request)
);
CREATE INDEX IF NOT EXISTS work_turn_actions ON work_events(sid,actor,turn_key,action);
CREATE TABLE IF NOT EXISTS work_policy (
  sid TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE, exemptions TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS work_audit (
  seq INTEGER PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  member TEXT NOT NULL, run TEXT NOT NULL, call_id TEXT NOT NULL, tool TEXT NOT NULL,
  work TEXT, execution TEXT, policy TEXT NOT NULL, decision TEXT NOT NULL, at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS work_outstanding ON work_audit(execution) WHERE decision='started';
-- A held task can span many short-lived grants. Keep the execution id for
-- receipts even after revocation, never as proof that a grant is live.
CREATE TABLE IF NOT EXISTS work_grants (
 execution TEXT PRIMARY KEY, work TEXT NOT NULL REFERENCES group_work(id) ON DELETE CASCADE,
 member TEXT NOT NULL, claim_seq INTEGER, scope TEXT NOT NULL, step TEXT,
 live INTEGER NOT NULL DEFAULT 1, same_instance INTEGER NOT NULL DEFAULT 1,
 ended TEXT, started_at INTEGER NOT NULL, ended_at INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS live_work_grant ON work_grants(work) WHERE live=1;
CREATE TABLE IF NOT EXISTS work_reports (
 execution TEXT NOT NULL REFERENCES work_grants(execution) ON DELETE CASCADE,
 seq INTEGER NOT NULL, PRIMARY KEY(execution,seq)
);
CREATE INDEX IF NOT EXISTS work_grant_request ON work_grants(scope,member);
CREATE TRIGGER IF NOT EXISTS revoke_member_work AFTER UPDATE OF template_name,overrides_json,removed_at ON group_members
WHEN OLD.template_name IS NOT NEW.template_name OR OLD.overrides_json IS NOT NEW.overrides_json OR OLD.removed_at IS NOT NEW.removed_at
BEGIN
 UPDATE work_grants SET same_instance=0, live=0, ended=coalesce(ended,'member_changed')
 WHERE member=NEW.id AND work IN (SELECT id FROM group_work WHERE sid=NEW.group_session_id AND state='active');
END;
CREATE TRIGGER IF NOT EXISTS revoke_workspace_work AFTER UPDATE OF workspace ON sessions
WHEN OLD.workspace IS NOT NEW.workspace
BEGIN
 UPDATE work_grants SET live=0, ended='workspace_changed' WHERE live=1 AND work IN (SELECT id FROM group_work WHERE sid=NEW.id);
END;
CREATE TABLE IF NOT EXISTS trusted_work_tools (binding TEXT PRIMARY KEY);

CREATE INDEX IF NOT EXISTS children_by_parent ON sessions(parent_group_id);
CREATE TABLE IF NOT EXISTS external_participants (
  id TEXT PRIMARY KEY, target TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  source TEXT NOT NULL, member TEXT NOT NULL, name TEXT NOT NULL,
  can_read INTEGER NOT NULL, can_send INTEGER NOT NULL, can_delegate INTEGER NOT NULL,
  after_seq INTEGER NOT NULL, revoked INTEGER, CHECK (source<>target)
);
CREATE UNIQUE INDEX IF NOT EXISTS external_identity ON external_participants(source,member,target) WHERE revoked IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS external_name ON external_participants(target,name) WHERE revoked IS NULL;

-- Retain identifiers and outcomes across deletion, never payloads.
CREATE TABLE IF NOT EXISTS delegations (
  id TEXT PRIMARY KEY, source TEXT NOT NULL, member TEXT NOT NULL, source_send TEXT, execution TEXT,
  client_key TEXT NOT NULL, fingerprint TEXT NOT NULL, operation TEXT NOT NULL,
  target TEXT NOT NULL, participant TEXT NOT NULL, target_send TEXT, trigger_seq INTEGER,
  previous TEXT, deadline INTEGER, status TEXT NOT NULL, reason TEXT, created INTEGER NOT NULL,
  UNIQUE(source,member,client_key), UNIQUE(target,target_send), CHECK (target<>source)
);
CREATE INDEX IF NOT EXISTS delegation_origin ON delegations(source,source_send);
CREATE INDEX IF NOT EXISTS delegation_execution ON delegations(execution,status);
CREATE TRIGGER IF NOT EXISTS delegation_progress AFTER UPDATE OF status,stop_reason ON group_tasks BEGIN
 UPDATE delegations SET status=NEW.status,reason=NEW.stop_reason
 WHERE target=NEW.group_id AND target_send=NEW.client_send_id;
END;
CREATE TRIGGER IF NOT EXISTS retire_group BEFORE DELETE ON sessions BEGIN
 UPDATE external_participants SET revoked=1 WHERE source=OLD.id AND revoked IS NULL;
 UPDATE delegations SET reason='target_deleted' WHERE target=OLD.id;
END;
CREATE TABLE IF NOT EXISTS delegation_audit (
 seq INTEGER PRIMARY KEY, source TEXT, member TEXT, source_send TEXT, execution TEXT,
 client_key TEXT, target TEXT, request TEXT, step TEXT, call_id TEXT,
 action TEXT NOT NULL, decision TEXT NOT NULL, at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS audit_by_source ON delegation_audit(source,source_send,client_key);
CREATE INDEX IF NOT EXISTS audit_by_request ON delegation_audit(request);

CREATE TABLE IF NOT EXISTS gateway_attempts (
  ordinal INTEGER PRIMARY KEY AUTOINCREMENT,
  attempt_id TEXT NOT NULL UNIQUE,
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  member_id TEXT,
  client_send_id TEXT,
  run_id TEXT NOT NULL,
  status TEXT NOT NULL,
  record TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_gateway_attempts_member
 ON gateway_attempts(session_id, member_id, ordinal);
CREATE INDEX IF NOT EXISTS idx_gateway_attempts_pending
 ON gateway_attempts(status) WHERE status='pending';

-- Private work in progress. Never included directly in a chat projection.
CREATE TABLE IF NOT EXISTS compaction_parts (
  fingerprint TEXT PRIMARY KEY,
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  member_id TEXT,
  attempt_id TEXT NOT NULL UNIQUE REFERENCES gateway_attempts(attempt_id) ON DELETE CASCADE,
  payload TEXT NOT NULL,
  checksum TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_compaction_parts_session ON compaction_parts(session_id, member_id);

-- Original bytes and the published message have one transactional lifetime.
CREATE TABLE IF NOT EXISTS videos(
 id TEXT PRIMARY KEY, scope TEXT NOT NULL, draft_group TEXT,
 session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
 message_id TEXT REFERENCES messages(id) ON DELETE CASCADE,
 author TEXT, sha TEXT NOT NULL, media BLOB NOT NULL, timeline TEXT NOT NULL,
 created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS videos_by_message ON videos(message_id);
CREATE TABLE IF NOT EXISTS video_uploads(
 id TEXT PRIMARY KEY, scope TEXT NOT NULL, group_id TEXT, expected INTEGER NOT NULL,
 sha TEXT, touched INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS video_parts(
 upload TEXT NOT NULL REFERENCES video_uploads(id) ON DELETE CASCADE,
 part INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY(upload,part)
);

-- Reading preferences and chargeable requests never enter the group ledger.
CREATE TABLE IF NOT EXISTS group_readers (
  sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, reader TEXT NOT NULL,
  mode TEXT NOT NULL, target TEXT, consent TEXT, revision TEXT NOT NULL, since_seq INTEGER NOT NULL,
  PRIMARY KEY(sid,reader)
);
CREATE TABLE IF NOT EXISTS group_briefs (
  sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, reader TEXT NOT NULL, cache_id TEXT NOT NULL,
  request TEXT PRIMARY KEY, generation TEXT NOT NULL, started INTEGER NOT NULL, finished INTEGER,
  origin TEXT NOT NULL, state TEXT NOT NULL, body TEXT, usage TEXT
);
CREATE INDEX IF NOT EXISTS idx_group_brief ON group_briefs(sid,reader,cache_id);

-- A fact has one stable id per recipient. Delivery never owns work status.
CREATE TABLE IF NOT EXISTS participation_events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  participant TEXT NOT NULL REFERENCES external_participants(id) ON DELETE CASCADE,
  kind TEXT NOT NULL, ref TEXT NOT NULL, version INTEGER NOT NULL DEFAULT 0,
  request TEXT, outcome TEXT, consumed TEXT, failure TEXT,
  UNIQUE(participant,kind,ref,version)
);
CREATE INDEX IF NOT EXISTS pending_participation ON participation_events(participant,seq) WHERE consumed IS NULL;
CREATE TRIGGER IF NOT EXISTS notify_delegation AFTER UPDATE OF status ON delegations
 WHEN NEW.operation='send' AND NEW.status NOT IN ('accepted','running') AND OLD.status IN ('accepted','running')
 BEGIN
 INSERT OR IGNORE INTO participation_events(participant,kind,ref,request,outcome)
 SELECT id,'result',NEW.id,NEW.id,NEW.status FROM external_participants
 WHERE id=NEW.participant AND target=NEW.target AND revoked IS NULL AND can_send;
END;
-- @caller is a source discriminator, never a session. The second part of
-- this composite key is an immutable registration, never a display name.
CREATE TABLE IF NOT EXISTS independent_callers(
 id TEXT PRIMARY KEY CHECK(length(id)>0), name TEXT NOT NULL CHECK(length(trim(name))>0),
 created INTEGER NOT NULL, revoked INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS caller_name ON independent_callers(name) WHERE revoked IS NULL;
CREATE TRIGGER IF NOT EXISTS reserved_source BEFORE INSERT ON sessions WHEN NEW.id='@caller'
 BEGIN SELECT RAISE(ABORT,'reserved source'); END;
CREATE TRIGGER IF NOT EXISTS verify_source BEFORE INSERT ON external_participants
 WHEN length(trim(NEW.source))=0 OR length(trim(NEW.member))=0 OR
 (NEW.source='@caller' AND NOT EXISTS(SELECT 1 FROM independent_callers WHERE id=NEW.member AND name=NEW.name AND revoked IS NULL))
 BEGIN SELECT RAISE(ABORT,'invalid source'); END;
CREATE TRIGGER IF NOT EXISTS immutable_source BEFORE UPDATE OF id,target,source,member ON external_participants
 BEGIN SELECT RAISE(ABORT,'immutable source'); END;
CREATE TRIGGER IF NOT EXISTS verify_caller_request BEFORE INSERT ON delegations
 WHEN NEW.source='@caller' AND (NEW.execution IS NOT NULL OR NEW.source_send IS NOT NULL OR
 NOT EXISTS(SELECT 1 FROM external_participants e WHERE e.id=NEW.participant AND e.source=NEW.source AND e.member=NEW.member AND e.target=NEW.target AND e.revoked IS NULL AND e.can_delegate AND e.can_send))
 BEGIN SELECT RAISE(ABORT,'invalid caller request'); END;
CREATE TABLE IF NOT EXISTS caller_receipts(
 caller TEXT NOT NULL REFERENCES independent_callers(id), client_key TEXT NOT NULL, fingerprint TEXT NOT NULL,
 participant TEXT NOT NULL, target TEXT NOT NULL, seq INTEGER NOT NULL, request TEXT,
 PRIMARY KEY(caller,client_key)
);
-- Incremental caller-group lifecycle tables. Mirrored in database.rs so that
-- already-current v37 roots receive the same tables and immutable owner trigger.
CREATE TABLE IF NOT EXISTS caller_group_policies (
 caller TEXT PRIMARY KEY REFERENCES independent_callers(id) ON DELETE CASCADE,
 can_create_group INTEGER NOT NULL DEFAULT 0,
 can_archive_own_group INTEGER NOT NULL DEFAULT 0,
 max_active_groups INTEGER NOT NULL DEFAULT 20 CHECK(max_active_groups BETWEEN 1 AND 200),
 allowed_workspaces_json TEXT NOT NULL DEFAULT '[]',
 allowed_templates_json TEXT NOT NULL DEFAULT '[]',
 updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS session_ownership (
 session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
 created_by_caller_id TEXT NOT NULL REFERENCES independent_callers(id),
 created_at INTEGER NOT NULL
);
CREATE TRIGGER IF NOT EXISTS immutable_session_owner BEFORE UPDATE ON session_ownership
 BEGIN SELECT RAISE(ABORT,'immutable session owner'); END;
CREATE TABLE IF NOT EXISTS session_archives (
 session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
 archived_at INTEGER NOT NULL,
 archived_by_kind TEXT NOT NULL CHECK(archived_by_kind IN ('user', 'caller')),
 archived_by_id TEXT
);
-- Group-level shared prompt fragments. Mirrored in database.rs so that
-- already-current v37 roots receive the same additive table. Ordered by
-- position; the referenced revision is validated before binding.
CREATE TABLE IF NOT EXISTS prompt_group_fragments (
 session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 position INTEGER NOT NULL,
 scene_id TEXT NOT NULL,
 item_id TEXT NOT NULL,
 revision INTEGER NOT NULL,
 PRIMARY KEY (session_id, position)
);
-- Zero-internal-member 1-on-1 external direct chat rooms. Mirrored in
-- database.rs so existing v37 roots receive the same additive table.
CREATE TABLE IF NOT EXISTS external_direct_rooms (
 session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
 caller_id TEXT NOT NULL REFERENCES independent_callers(id),
 participant_id TEXT NOT NULL UNIQUE REFERENCES external_participants(id) ON DELETE CASCADE,
 created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_external_direct_caller ON external_direct_rooms(caller_id);
-- Deterministic workspace -> dedicated external caller bindings. Mirrored in
-- database.rs so existing roots receive the same additive table on reopen.
CREATE TABLE IF NOT EXISTS caller_workspace_bindings (
 workspace_key TEXT PRIMARY KEY,
 workspace_path TEXT NOT NULL,
 caller_id TEXT NOT NULL UNIQUE REFERENCES independent_callers(id) ON DELETE CASCADE,
 created_at INTEGER NOT NULL
);
