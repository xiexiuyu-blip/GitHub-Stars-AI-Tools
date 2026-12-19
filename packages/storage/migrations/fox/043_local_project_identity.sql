-- 042 没有逐项目的核实记录。保留原关联，只有明确核实后才登记身份。
ALTER TABLE local_targets ADD COLUMN github_repository_id TEXT
  CHECK (github_repository_id IS NULL OR kind='项目');
CREATE UNIQUE INDEX idx_local_verified_project ON local_targets(github_repository_id)
  WHERE github_repository_id IS NOT NULL;

-- 更名时项目入口会变化，保存每篇原文确认过的地址，包括一篇里的多个别名。
CREATE TABLE local_project_urls (
    source_id TEXT NOT NULL REFERENCES local_captures(id),
    url TEXT NOT NULL,
    PRIMARY KEY(source_id,url)
);
INSERT INTO local_project_urls(source_id,url)
  SELECT o.source_id,t.url FROM local_origins o JOIN local_targets t ON t.id=o.target_id
  WHERE t.kind='项目';
CREATE TRIGGER remember_local_project_url AFTER INSERT ON local_origins
BEGIN
  INSERT INTO local_project_urls(source_id,url)
    SELECT NEW.source_id,url FROM local_targets WHERE id=NEW.target_id AND kind='项目'
    ON CONFLICT DO NOTHING;
END;
INSERT INTO schema_migrations(version,name) VALUES ('043','local_project_identity');
