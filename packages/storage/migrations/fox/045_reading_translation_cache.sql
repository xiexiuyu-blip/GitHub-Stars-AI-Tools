-- 仅存经核实的公开内容。没有账号、历史查询、阅读位置或会话。
CREATE TABLE reading_sources (
    repo_id TEXT NOT NULL,
    full_name TEXT NOT NULL COLLATE NOCASE,
    source_kind TEXT NOT NULL CHECK (source_kind IN ('readme','description')),
    source_path TEXT NOT NULL,
    git_ref TEXT NOT NULL,
    revision TEXT NOT NULL,
    markdown TEXT NOT NULL CHECK (length(CAST(markdown AS BLOB)) BETWEEN 1 AND 1000000),
    fetched_at INTEGER NOT NULL,
    etag TEXT,
    PRIMARY KEY (repo_id,source_kind),
    UNIQUE (full_name,source_kind)
);
CREATE INDEX reading_fetch ON reading_sources(fetched_at);
CREATE TABLE reading_translations (
    scope TEXT NOT NULL CHECK (scope='public'),
    repo_id TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    source_path TEXT NOT NULL,
    segment_hash TEXT NOT NULL,
    target_language TEXT NOT NULL,
    segmentation_version TEXT NOT NULL,
    prompt_version TEXT NOT NULL,
    translated_json TEXT NOT NULL CHECK (length(CAST(translated_json AS BLOB)) BETWEEN 1 AND 65536),
    saved_at INTEGER NOT NULL,
    PRIMARY KEY (scope,repo_id,source_kind,source_path,segment_hash,target_language,segmentation_version,prompt_version),
    FOREIGN KEY (repo_id,source_kind) REFERENCES reading_sources(repo_id,source_kind) ON DELETE CASCADE
);
CREATE INDEX reading_saved ON reading_translations(saved_at);
INSERT INTO schema_migrations(version,name) VALUES ('045','reading_translation_cache');
