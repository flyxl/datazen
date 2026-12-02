//! Shared SQLite schema for Desktop AppDb and the Rune jobs database.

pub const JOB_SCHEMA_V2: &str = r#"
CREATE TABLE jobs (
  job_id TEXT PRIMARY KEY NOT NULL,
  organization_id TEXT NOT NULL,
  owner_principal_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('queued','running','succeeded','failed','cancelled')),
  state_version INTEGER NOT NULL CHECK (state_version > 0),
  stage TEXT,
  owner_json TEXT NOT NULL,
  plan_json TEXT NOT NULL,
  execution_ids_json TEXT NOT NULL DEFAULT '[]',
  artifact_ids_json TEXT NOT NULL DEFAULT '[]',
  progress_json TEXT NOT NULL,
  effect_outcome TEXT,
  cancel_requested INTEGER NOT NULL DEFAULT 0 CHECK (cancel_requested IN (0,1)),
  pending_verification_reason TEXT,
  result_error_code TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  worker_id TEXT,
  claim_stage_id TEXT,
  claim_expires_at TEXT,
  claim_generation INTEGER NOT NULL DEFAULT 0 CHECK (claim_generation >= 0),
  cancel_requested_at TEXT,
  consumed_plan_id TEXT,
  CONSTRAINT ck_jobs_claim_pair CHECK ((worker_id IS NULL) = (claim_expires_at IS NULL)),
  CONSTRAINT ck_jobs_running_claim CHECK (state <> 'running' OR worker_id IS NOT NULL),
  UNIQUE (organization_id, consumed_plan_id)
);
CREATE INDEX idx_jobs_list ON jobs (organization_id, created_at, job_id);
CREATE INDEX idx_jobs_recovery ON jobs (organization_id, state, updated_at);
CREATE INDEX idx_jobs_claim_expiry ON jobs (claim_expires_at) WHERE state = 'running';

CREATE TABLE job_idempotency_receipts (
  organization_id TEXT NOT NULL,
  owner_principal_id TEXT NOT NULL,
  idempotency_key_hash TEXT NOT NULL,
  request_digest TEXT NOT NULL,
  receipt_projection TEXT NOT NULL,
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (organization_id, owner_principal_id, idempotency_key_hash)
);

CREATE TABLE job_stages (
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  stage_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  claimed_by TEXT,
  execution_ids_json TEXT NOT NULL DEFAULT '[]',
  started_at TEXT,
  finished_at TEXT,
  PRIMARY KEY (job_id, stage_id)
);

CREATE TABLE job_commit_boundaries (
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  sequence INTEGER NOT NULL,
  boundary_json TEXT NOT NULL,
  PRIMARY KEY (job_id, sequence)
);

CREATE TABLE job_checkpoints (
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  state_version INTEGER NOT NULL,
  checkpoint_json TEXT NOT NULL,
  PRIMARY KEY (job_id, state_version)
);

CREATE TABLE job_result_details (
  job_id TEXT PRIMARY KEY NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  plan_id TEXT,
  plan_digest TEXT,
  selection_revision INTEGER,
  recovery_json TEXT
);

CREATE TABLE job_domain_results (
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  stage_id TEXT NOT NULL,
  result_json TEXT NOT NULL,
  PRIMARY KEY (job_id, stage_id)
);

CREATE TABLE job_artifact_refs (
  job_id TEXT NOT NULL REFERENCES jobs(job_id) ON DELETE CASCADE,
  artifact_id TEXT NOT NULL,
  created_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  PRIMARY KEY (job_id, artifact_id)
);
CREATE INDEX idx_job_artifact_expiry ON job_artifact_refs (expires_at);
"#;

pub const JOB_CLAIM_CLIENT_V4: &str = "ALTER TABLE jobs ADD COLUMN claim_client_instance_id TEXT;";
