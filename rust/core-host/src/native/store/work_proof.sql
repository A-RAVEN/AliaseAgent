-- The outcome of an exempt call is independent of its permission decision.
CREATE INDEX IF NOT EXISTS work_audit_execution ON work_audit(execution,seq);
CREATE INDEX IF NOT EXISTS work_audit_work ON work_audit(work);
CREATE INDEX IF NOT EXISTS work_grants_work ON work_grants(work,claim_seq);
CREATE TABLE IF NOT EXISTS work_goals(
  work TEXT PRIMARY KEY REFERENCES group_work(id) ON DELETE CASCADE, goals TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS work_proofs(
  audit INTEGER PRIMARY KEY REFERENCES work_audit(seq) ON DELETE CASCADE,
  kind TEXT NOT NULL, target TEXT NOT NULL, source TEXT NOT NULL,
  batch TEXT NOT NULL, outcome TEXT NOT NULL, generation TEXT, artifact TEXT
);
CREATE TABLE IF NOT EXISTS work_reviews(
  execution TEXT PRIMARY KEY, sid TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  proof TEXT NOT NULL, summary TEXT NOT NULL
);

-- Opaque operation digest for version-sensitive recovery. No tool input is stored.
CREATE TABLE IF NOT EXISTS work_proof_identity(
  audit INTEGER PRIMARY KEY REFERENCES work_proofs(audit) ON DELETE CASCADE,
  method TEXT NOT NULL, operation TEXT NOT NULL, sources TEXT NOT NULL
);
-- Successfully read resource hashes are separate from requested arguments.
CREATE TABLE IF NOT EXISTS work_read_receipts(
  audit INTEGER PRIMARY KEY REFERENCES work_proofs(audit) ON DELETE CASCADE,
  requested INTEGER NOT NULL, targets TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS work_retry_evidence(
  work TEXT PRIMARY KEY REFERENCES group_work(id) ON DELETE CASCADE, scope TEXT NOT NULL,
  runner TEXT NOT NULL, evidence TEXT NOT NULL, redirect INTEGER NOT NULL
);
