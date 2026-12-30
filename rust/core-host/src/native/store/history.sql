-- Append-only originals are separate from a node's eligibility for projection.
CREATE TABLE IF NOT EXISTS summary_originals (
  node INTEGER PRIMARY KEY REFERENCES summary_nodes(id) ON DELETE CASCADE,
  proof TEXT, document TEXT
);

CREATE TRIGGER IF NOT EXISTS keep_summary_original AFTER INSERT ON summary_nodes
BEGIN
 INSERT INTO summary_originals(node,proof,document) VALUES(NEW.id,NEW.source_proof,NEW.summary_json);
END;

-- Freeze ownership before the remote side effect. A lost acknowledgement is
-- NOT evidence that the provider did not produce a summary.
CREATE TABLE IF NOT EXISTS summary_inputs (
  session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  member TEXT NOT NULL, purpose TEXT NOT NULL, source TEXT NOT NULL,
  fingerprint TEXT NOT NULL, manifest TEXT NOT NULL, attempt TEXT NOT NULL, incomplete INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(session_id,member,purpose,source,attempt)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_summary_per_source ON summary_inputs(session_id,member,purpose,source)
 WHERE incomplete=0;
CREATE INDEX IF NOT EXISTS summary_input_attempt ON summary_inputs(attempt);

CREATE TABLE IF NOT EXISTS history_bytes (
  id INTEGER PRIMARY KEY, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  owner TEXT NOT NULL, digest TEXT NOT NULL, data BLOB NOT NULL, codec TEXT NOT NULL,
  UNIQUE(session_id,owner,digest)
);
CREATE TABLE IF NOT EXISTS history_events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  owner TEXT NOT NULL, run_id TEXT NOT NULL, attempt_id TEXT NOT NULL, kind TEXT NOT NULL,
  created INTEGER NOT NULL, payload INTEGER NOT NULL REFERENCES history_bytes(id) ON DELETE CASCADE,
  call_id TEXT, request_id TEXT, step TEXT, bytes INTEGER NOT NULL, ordinal INTEGER NOT NULL, original_digest TEXT NOT NULL,
  UNIQUE(session_id,owner,attempt_id,ordinal)
);
CREATE INDEX IF NOT EXISTS history_attempt ON history_events(session_id,owner,attempt_id,seq);
CREATE INDEX IF NOT EXISTS history_skipped_step ON history_events(session_id,step) WHERE kind='step.skipped';
CREATE INDEX IF NOT EXISTS history_session ON history_events(session_id,owner,kind,seq);
CREATE TABLE IF NOT EXISTS history_heads (
  sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, owner TEXT NOT NULL, attempt TEXT NOT NULL,
  last INTEGER NOT NULL, PRIMARY KEY(sid,owner,attempt)
);
CREATE TABLE IF NOT EXISTS history_scopes (
  sid TEXT NOT NULL, owner TEXT NOT NULL, attempt TEXT NOT NULL, run_id TEXT NOT NULL, request_id TEXT,
  PRIMARY KEY(sid,owner,attempt,run_id,request_id),
  FOREIGN KEY(sid,owner,attempt) REFERENCES history_heads(sid,owner,attempt) ON DELETE CASCADE
);
CREATE UNIQUE INDEX IF NOT EXISTS history_scope_no_request ON history_scopes(sid,owner,attempt,run_id) WHERE request_id IS NULL;
CREATE TRIGGER IF NOT EXISTS history_scope_insert AFTER INSERT ON history_events BEGIN
  INSERT INTO history_scopes VALUES(NEW.session_id,NEW.owner,NEW.attempt_id,NEW.run_id,NEW.request_id) ON CONFLICT DO NOTHING;
END;
CREATE INDEX IF NOT EXISTS history_payload ON history_events(payload);

CREATE TABLE IF NOT EXISTS history_messages (
  revision INTEGER PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  message TEXT NOT NULL, number INTEGER, author TEXT, visibility TEXT, role TEXT,
  content TEXT, tools TEXT, thinking TEXT, attachments TEXT, created INTEGER, display TEXT, input_tokens INTEGER, output_tokens INTEGER
);
CREATE INDEX IF NOT EXISTS history_message ON history_messages(sid,message);
DROP TRIGGER IF EXISTS history_before_edit;
CREATE TRIGGER history_before_edit BEFORE UPDATE OF
 seq,session_id,content,role,author,visibility,attachments,tool_calls,thinking_json,display_parts,token_count,output_token_count ON messages
WHEN OLD.seq IS NOT NULL
BEGIN
 INSERT INTO history_messages(sid,message,number,author,visibility,role,content,tools,thinking,attachments,created,display,input_tokens,output_tokens)
 VALUES(OLD.session_id,OLD.id,OLD.seq,OLD.author,OLD.visibility,OLD.role,OLD.content,OLD.tool_calls,OLD.thinking_json,OLD.attachments,OLD.created_at,OLD.display_parts,OLD.token_count,OLD.output_token_count);
END;

-- A display rename must not mutate the identity proof of a previous message.
CREATE TABLE IF NOT EXISTS history_labels(
  message TEXT PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE, label TEXT NOT NULL, at_upgrade INTEGER NOT NULL
);

CREATE TRIGGER IF NOT EXISTS history_author AFTER INSERT ON messages WHEN NEW.visibility='public'
BEGIN
 INSERT OR IGNORE INTO history_labels SELECT NEW.id,g.name,0 FROM group_members g
 WHERE g.id=NEW.author AND g.group_session_id=NEW.session_id;
END;

-- A legacy attempt without a leaf manifest cannot prove which old rows are unused.
CREATE TABLE IF NOT EXISTS summary_legacy_ranges (
 sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, owner TEXT NOT NULL, purpose TEXT NOT NULL,
 high INTEGER NOT NULL, PRIMARY KEY(sid,owner,purpose)
);

CREATE INDEX IF NOT EXISTS summary_manifest ON summary_inputs(session_id,member,purpose,manifest);

CREATE TABLE IF NOT EXISTS history_materials(
 sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 owner TEXT NOT NULL, reference TEXT NOT NULL, digest TEXT NOT NULL, body BLOB NOT NULL,
 PRIMARY KEY(sid,owner,reference)
);
CREATE TABLE IF NOT EXISTS history_restricted(
 sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE, owner TEXT NOT NULL,
 attempt TEXT NOT NULL, PRIMARY KEY(sid,owner,attempt)
);


DROP TRIGGER IF EXISTS history_external_label;
CREATE TRIGGER history_external_label AFTER INSERT ON messages WHEN NEW.visibility='public' AND NEW.author IS NOT NULL
BEGIN
 INSERT OR IGNORE INTO history_labels SELECT NEW.id,
 CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END,0
 FROM external_participants e WHERE NEW.session_id=e.target AND NEW.author=e.id;
END;
CREATE INDEX IF NOT EXISTS history_attempt_kind ON history_events(attempt_id, kind);
CREATE INDEX IF NOT EXISTS messages_with_attachments ON messages(session_id) WHERE attachments IS NOT NULL;
