ALTER TABLE ai_jobs ADD COLUMN reserved_tokens INTEGER NOT NULL DEFAULT 0 CHECK (reserved_tokens >= 0);

ALTER TABLE ai_jobs ADD COLUMN spend_scope TEXT NOT NULL DEFAULT 'legacy'
    CHECK (spend_scope IN ('legacy','background','full-scan','single-redo'));

CREATE TABLE ai_spend_requests (
    request_id TEXT PRIMARY KEY NOT NULL,
    usage_scope TEXT NOT NULL CHECK (usage_scope IN ('solve-rerank','read','search','probe')),
    account_id TEXT REFERENCES github_accounts(id) ON DELETE SET NULL,
    status TEXT NOT NULL CHECK (status IN ('reserved','sent','cancelled','succeeded')),
    reserved_tokens INTEGER NOT NULL CHECK (reserved_tokens >= 0),
    input_tokens INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    reserved_at TEXT NOT NULL,
    sent_at TEXT,
    settled_at TEXT,
    estimated INTEGER NOT NULL DEFAULT 0 CHECK (estimated IN (0,1))
);
CREATE INDEX idx_ai_spend_scope_time ON ai_spend_requests(usage_scope,settled_at);
CREATE INDEX idx_ai_spend_time ON ai_spend_requests(settled_at);
CREATE INDEX idx_ai_spend_open ON ai_spend_requests(status,reserved_at) WHERE settled_at IS NULL;
INSERT INTO schema_migrations(version,name) VALUES ('044','spend_scope_ledger');
