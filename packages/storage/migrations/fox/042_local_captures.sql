-- 本机原文不借用 GitHub 身份。账号断开、删除或切换都不级联到这里。
CREATE TABLE local_captures (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  body TEXT NOT NULL,
  source_url TEXT NOT NULL,
  platform TEXT NOT NULL,
  channel TEXT NOT NULL,
  note TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0,1)),
  revision INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE local_targets (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  url TEXT NOT NULL,
  label TEXT NOT NULL,
  UNIQUE(kind,url)
);
CREATE TABLE local_origins (
  source_id TEXT NOT NULL REFERENCES local_captures(id),
  target_id TEXT NOT NULL REFERENCES local_targets(id),
  PRIMARY KEY(source_id,target_id)
);
CREATE INDEX idx_local_target_origins ON local_origins(target_id,source_id);
CREATE TABLE local_receipts (
  request_id TEXT PRIMARY KEY,
  digest TEXT NOT NULL,
  source_id TEXT NOT NULL REFERENCES local_captures(id)
);
INSERT INTO schema_migrations(version,name) VALUES ('042','local_captures');
