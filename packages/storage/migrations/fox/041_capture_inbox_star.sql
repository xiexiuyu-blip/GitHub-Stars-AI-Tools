-- 对账记录 GitHub 的状态，资料库可见性还取决于用户是否明确留存。
ALTER TABLE repositories ADD COLUMN github_repository_id TEXT GENERATED ALWAYS AS (
  CASE WHEN substr(id,1,length(account_id)+1)=account_id||':'
    AND substr(id,length(account_id)+2) GLOB '[1-9]*'
    AND substr(id,length(account_id)+2) NOT GLOB '*[^0-9]*'
    AND (length(id)-length(account_id)-1 < 20 OR
        (length(id)-length(account_id)-1=20 AND substr(id,length(account_id)+2)<='18446744073709551615'))
    THEN substr(id,length(account_id)+2) END
) VIRTUAL;
ALTER TABLE repositories ADD COLUMN github_starred INTEGER NOT NULL DEFAULT 1
  CHECK (github_starred IN (0, 1));
ALTER TABLE repositories ADD COLUMN retained_locally INTEGER NOT NULL DEFAULT 0
  CHECK (retained_locally IN (0, 1));

UPDATE repositories
SET github_starred = (sync_status = 'active' AND id NOT LIKE 'imported:%'),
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
  state TEXT NOT NULL CHECK (state IN ('pending', 'starred_pending_sync', 'follow_up', 'imported', 'unstarred')),
  PRIMARY KEY (account_id, github_repository_id)
);

-- 一条推荐可以指向同一仓的不同 Skill，保留链接原文和逐条确认的身份。
ALTER TABLE capture_source_links ADD COLUMN repository_id TEXT REFERENCES repositories(id) ON DELETE SET NULL;
ALTER TABLE capture_source_links ADD COLUMN needs_review INTEGER NOT NULL DEFAULT 0 CHECK(needs_review IN (0,1));
CREATE INDEX idx_capture_target_identity ON capture_source_links(repository_id,source_id);
CREATE TABLE repository_renames(
  receipt_id TEXT NOT NULL,
  account_id TEXT NOT NULL REFERENCES github_accounts(id) ON DELETE CASCADE,
  repo_id TEXT NOT NULL,
  old_name TEXT NOT NULL COLLATE NOCASE CHECK(instr(old_name,'/')>1 AND old_name NOT LIKE '%/'),
  PRIMARY KEY(receipt_id,repo_id)
);
CREATE INDEX idx_repository_old_name ON repository_renames(account_id,old_name);
-- 历史凭据不随仓库行消失。旧回执完整、归属正确且逐项落表后才能删除。
CREATE TEMP TABLE rename_check(ok INTEGER NOT NULL CHECK(ok=1));
INSERT INTO rename_check SELECT type='sync_stars' AND status='succeeded'
 AND json_type(payload_json,'$.released')='object'
 AND EXISTS(SELECT 1 FROM json_each(payload_json,'$.released'))
 FROM jobs WHERE idempotency_key GLOB 'stars-rename:v1:*';
INSERT INTO rename_check SELECT kv.type='text' AND EXISTS(
 SELECT 1 FROM repositories r WHERE r.account_id=j.account_id AND r.id=kv.key)
 FROM jobs j,json_each(j.payload_json,'$.released') kv
 WHERE j.idempotency_key GLOB 'stars-rename:v1:*';
INSERT INTO repository_renames(receipt_id,account_id,repo_id,old_name)
 SELECT j.idempotency_key,j.account_id,kv.key,kv.value
 FROM jobs j,json_each(j.payload_json,'$.released') kv
 WHERE j.idempotency_key GLOB 'stars-rename:v1:*';
INSERT INTO rename_check SELECT (SELECT count(*) FROM repository_renames)=
 (SELECT count(*) FROM jobs j,json_each(j.payload_json,'$.released') kv WHERE j.idempotency_key GLOB 'stars-rename:v1:*');
DELETE FROM jobs WHERE idempotency_key GLOB 'stars-rename:v1:*';
DROP TABLE rename_check;
INSERT INTO schema_migrations(version, name) VALUES ('041', 'capture_reconcile_v2');
