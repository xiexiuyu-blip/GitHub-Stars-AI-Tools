-- 对账记录 GitHub 的状态，资料库可见性还取决于用户是否明确留存。
ALTER TABLE repositories ADD COLUMN github_repository_id TEXT;
ALTER TABLE repositories ADD COLUMN github_starred INTEGER NOT NULL DEFAULT 1
  CHECK (github_starred IN (0, 1));
ALTER TABLE repositories ADD COLUMN retained_locally INTEGER NOT NULL DEFAULT 0
  CHECK (retained_locally IN (0, 1));

UPDATE repositories
SET github_repository_id = CASE
      WHEN substr(id, 1, length(account_id) + 1) = account_id || ':'
       AND length(substr(id, length(account_id) + 2)) > 0
       AND substr(id, length(account_id) + 2) NOT GLOB '*[^0-9]*'
      THEN substr(id, length(account_id) + 2)
    END,
    github_starred = (sync_status = 'active' AND id NOT LIKE 'imported:%'),
    retained_locally = (sync_status = 'active' AND id LIKE 'imported:%');
CREATE UNIQUE INDEX idx_repositories_github_identity
  ON repositories(account_id, github_repository_id);

-- 请求前先记录目标，以便在断网或重启后按同一个 GitHub ID 核对和继续。
ALTER TABLE inbox_items ADD COLUMN star_github_repository_id TEXT;
ALTER TABLE inbox_items ADD COLUMN star_import_error TEXT NOT NULL DEFAULT ''
  CHECK (length(star_import_error) <= 500);
CREATE INDEX idx_inbox_items_star_target
  ON inbox_items(account_id, star_github_repository_id);

CREATE TABLE capture_star_imports (
  account_id TEXT NOT NULL REFERENCES github_accounts(id) ON DELETE CASCADE,
  github_repository_id TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('pending', 'starred_pending_sync', 'follow_up', 'imported')),
  PRIMARY KEY (account_id, github_repository_id)
);

INSERT INTO schema_migrations(version, name) VALUES ('041', 'capture_inbox_star');
