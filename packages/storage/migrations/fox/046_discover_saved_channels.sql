-- 频道只保存主动提交的固定条件。归属、用户笔记和公开结果各自独立。
CREATE TABLE discover_channels (
    id TEXT PRIMARY KEY,
    owner_key TEXT NOT NULL,
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 32),
    position INTEGER NOT NULL,
    source TEXT NOT NULL,
    rules_version INTEGER NOT NULL CHECK(rules_version=1),
    rules_json TEXT NOT NULL CHECK(length(rules_json)<=4096),
    revision INTEGER NOT NULL CHECK(revision>0)
);
CREATE INDEX idx_channels_owner ON discover_channels(owner_key,position,id);

CREATE TABLE discover_channel_snapshots (
    channel_id TEXT PRIMARY KEY REFERENCES discover_channels(id) ON DELETE CASCADE,
    captured_at INTEGER NOT NULL,
    page INTEGER NOT NULL CHECK(page BETWEEN 1 AND 10),
    items_json TEXT NOT NULL CHECK(length(items_json)<=300000)
);
INSERT INTO schema_migrations(version,name) VALUES ('046','discover_saved_channels');
