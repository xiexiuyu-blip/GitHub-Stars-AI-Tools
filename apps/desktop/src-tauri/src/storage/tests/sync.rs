use super::{connection, seed_account, temp_storage, AppStorage, Scratch, StarredRepository};

#[test]
fn list_active_repositories_uses_supported_mode_and_tracks_renamed_full_name() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            r#"
INSERT INTO github_accounts (id, login, token_ref) VALUES ('1001', 'alice', 'test');
"#,
        )
        .expect("写入测试账号");

    let repository = StarredRepository {
        id: "1001:42".to_owned(),
        account_id: "1001".to_owned(),
        owner: "old-owner".to_owned(),
        name: "old-name".to_owned(),
        full_name: "old-owner/old-name".to_owned(),
        description: Some("旧仓库名".to_owned()),
        language: Some("TypeScript".to_owned()),
        topics_json: "[]".to_owned(),
        html_url: "https://github.com/old-owner/old-name".to_owned(),
        stars_count: 100,
        forks_count: 10,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: Some("2026-01-02T00:00:00Z".to_owned()),
        license_spdx: None,
        license_name: None,
        archived: None,
    };
    storage.sync_fixture(&[repository]).expect("首次写入仓库");

    let renamed_repository = StarredRepository {
        id: "1001:42".to_owned(),
        account_id: "1001".to_owned(),
        owner: "new-owner".to_owned(),
        name: "new-name".to_owned(),
        full_name: "new-owner/new-name".to_owned(),
        description: Some("新仓库名".to_owned()),
        language: Some("Rust".to_owned()),
        topics_json: "[\"desktop\"]".to_owned(),
        html_url: "https://github.com/new-owner/new-name".to_owned(),
        stars_count: 120,
        forks_count: 12,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: Some("2026-01-03T00:00:00Z".to_owned()),
        license_spdx: None,
        license_name: None,
        archived: None,
    };
    storage
        .sync_fixture(&[renamed_repository])
        .expect("仓库改名后应可更新");

    let repositories = storage
        .list_active_repositories(Some("1001"))
        .expect("应能读取改名后的活跃仓库列表");
    assert_eq!(repositories.len(), 1);
    assert_eq!(repositories[0].id, "1001:42");
    assert_eq!(repositories[0].full_name, "new-owner/new-name");
}

fn starred_for_license(id: &str, full_name: &str) -> StarredRepository {
    let name = full_name
        .split_once('/')
        .map(|(_, name)| name)
        .unwrap_or(full_name);
    StarredRepository {
        id: id.to_owned(),
        account_id: "1001".to_owned(),
        owner: "owner".to_owned(),
        name: name.to_owned(),
        full_name: full_name.to_owned(),
        description: None,
        language: None,
        topics_json: "[]".to_owned(),
        html_url: format!("https://github.com/{full_name}"),
        stars_count: 1,
        forks_count: 0,
        starred_at: "2026-01-01T00:00:00Z".to_owned(),
        pushed_at: None,
        license_spdx: None,
        license_name: None,
        archived: None,
    }
}

fn license_cell(storage: &AppStorage, id: &str) -> (Option<String>, Option<String>) {
    connection(storage)
        .query_row(
            "SELECT license_spdx, license_name FROM repositories WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("应能读回许可证")
}

fn prepare_license_storage() -> (Scratch, AppStorage) {
    let (scratch, storage) = temp_storage();
    seed_account(&connection(&storage), "1001");
    (scratch, storage)
}

#[test]
fn upsert_repositories_writes_license_and_reads_it_back() {
    let (_scratch, storage) = prepare_license_storage();
    let mut repository = starred_for_license("1001:1", "owner/one");
    repository.license_spdx = Some("MIT".to_owned());
    repository.license_name = Some("MIT License".to_owned());
    storage.sync_fixture(&[repository]).expect("应能写入许可证");
    assert_eq!(
        license_cell(&storage, "1001:1"),
        (Some("MIT".to_owned()), Some("MIT License".to_owned()))
    );
}

#[test]
fn upsert_repositories_updates_license_on_both_conflicts() {
    let (_scratch, storage) = prepare_license_storage();
    let mut first = starred_for_license("1001:1", "owner/one");
    first.license_spdx = Some("MIT".to_owned());
    first.license_name = Some("MIT License".to_owned());
    storage.sync_fixture(&[first]).expect("应能首次写入");

    let mut same_id = starred_for_license("1001:1", "owner/one");
    same_id.license_spdx = Some("Apache-2.0".to_owned());
    same_id.license_name = Some("Apache License 2.0".to_owned());
    storage
        .sync_fixture(&[same_id])
        .expect("同 id 冲突应更新许可证");
    assert_eq!(
        license_cell(&storage, "1001:1"),
        (
            Some("Apache-2.0".to_owned()),
            Some("Apache License 2.0".to_owned())
        )
    );

    let mut other_name = starred_for_license("1001:2", "owner/two");
    other_name.license_spdx = Some("MIT".to_owned());
    other_name.license_name = Some("MIT License".to_owned());
    storage.sync_fixture(&[other_name]).expect("应能写入第二条");
    let mut renamed_id = starred_for_license("1001:9", "owner/two");
    renamed_id.license_spdx = Some("GPL-3.0".to_owned());
    renamed_id.license_name = Some("GNU General Public License v3.0".to_owned());
    storage
        .sync_fixture(&[renamed_id])
        .expect("同 full_name 冲突应更新许可证");
    assert_eq!(
        license_cell(&storage, "1001:2"),
        (Some("MIT".to_owned()), Some("MIT License".to_owned()))
    );
    assert_eq!(
        license_cell(&storage, "1001:9"),
        (
            Some("GPL-3.0".to_owned()),
            Some("GNU General Public License v3.0".to_owned())
        )
    );
    let count: i64 = connection(&storage)
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE account_id = ?1 AND full_name = ?2",
            ["1001", "owner/two"],
            |row| row.get(0),
        )
        .expect("应能计数");
    assert_eq!(count, 1);
}

#[test]
fn upsert_repositories_clears_license_when_github_returns_null() {
    let (_scratch, storage) = prepare_license_storage();
    let mut first = starred_for_license("1001:1", "owner/one");
    first.license_spdx = Some("MIT".to_owned());
    first.license_name = Some("MIT License".to_owned());
    storage.sync_fixture(&[first]).expect("应能写入");
    let cleared = starred_for_license("1001:1", "owner/one");
    storage
        .sync_fixture(&[cleared])
        .expect("同 id 返回空许可证应清空");
    assert_eq!(license_cell(&storage, "1001:1"), (None, None));

    let mut other = starred_for_license("1001:2", "owner/two");
    other.license_spdx = Some("AGPL-3.0".to_owned());
    other.license_name = Some("GNU Affero General Public License v3.0".to_owned());
    storage.sync_fixture(&[other]).expect("应能写入第二条");
    let cleared_other = starred_for_license("1001:8", "owner/two");
    storage
        .sync_fixture(&[cleared_other])
        .expect("同 full_name 返回空许可证应清空");
    assert_eq!(
        license_cell(&storage, "1001:2"),
        (
            Some("AGPL-3.0".to_owned()),
            Some("GNU Affero General Public License v3.0".to_owned())
        )
    );
    assert_eq!(license_cell(&storage, "1001:8"), (None, None));
}

fn archived_cell(storage: &AppStorage, id: &str) -> Option<i64> {
    connection(storage)
        .query_row(
            "SELECT archived FROM repositories WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .expect("应能读回归档标记")
}

#[test]
fn upsert_repositories_writes_archived_variants() {
    let (_scratch, storage) = prepare_license_storage();
    let mut yes = starred_for_license("1001:1", "owner/yes");
    yes.archived = Some(true);
    let mut no = starred_for_license("1001:2", "owner/no");
    no.archived = Some(false);
    let unknown = starred_for_license("1001:3", "owner/unknown");
    storage
        .sync_fixture(&[yes, no, unknown])
        .expect("应能写入归档标记");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:2"), Some(0));
    assert_eq!(archived_cell(&storage, "1001:3"), None);
}

#[test]
fn upsert_repositories_overwrites_archived_on_same_id() {
    let (_scratch, storage) = prepare_license_storage();
    let mut first = starred_for_license("1001:1", "owner/one");
    first.archived = Some(false);
    storage.sync_fixture(&[first]).expect("应能首次写入");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(0));

    let mut archived = starred_for_license("1001:1", "owner/one");
    archived.archived = Some(true);
    storage
        .sync_fixture(&[archived])
        .expect("同 id 新归档应覆盖");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(1));

    let mut cleared = starred_for_license("1001:1", "owner/one");
    cleared.archived = Some(false);
    storage
        .sync_fixture(&[cleared])
        .expect("同 id 取消归档应覆盖");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(0));
}

#[test]
fn upsert_repositories_keeps_archived_when_sync_omits_it() {
    let (_scratch, storage) = prepare_license_storage();
    let mut yes = starred_for_license("1001:1", "owner/yes");
    yes.archived = Some(true);
    let mut no = starred_for_license("1001:2", "owner/no");
    no.archived = Some(false);
    storage.sync_fixture(&[yes, no]).expect("应能写入");

    let again_yes = starred_for_license("1001:1", "owner/yes");
    let again_no = starred_for_license("1001:2", "owner/no");
    storage
        .sync_fixture(&[again_yes, again_no])
        .expect("不知道时应保留旧值");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:2"), Some(0));
}

#[test]
fn upsert_repositories_updates_archived_on_full_name_conflict() {
    let (_scratch, storage) = prepare_license_storage();
    let mut yes = starred_for_license("1001:2", "owner/two");
    yes.archived = Some(true);
    let mut no = starred_for_license("1001:3", "owner/three");
    no.archived = Some(false);
    storage.sync_fixture(&[yes, no]).expect("应能首次写入");

    let mut renamed_yes = starred_for_license("1001:9", "owner/two");
    renamed_yes.archived = Some(false);
    storage
        .sync_fixture(&[renamed_yes])
        .expect("同 full_name 冲突应更新归档标记");
    assert_eq!(archived_cell(&storage, "1001:2"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:9"), Some(0));
    let count: i64 = connection(&storage)
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE account_id = ?1 AND full_name = ?2",
            ["1001", "owner/two"],
            |row| row.get(0),
        )
        .expect("应能计数");
    assert_eq!(count, 1);

    let omitted_yes = starred_for_license("1001:10", "owner/two");
    let omitted_no = starred_for_license("1001:11", "owner/three");
    storage
        .sync_fixture(&[omitted_yes, omitted_no])
        .expect("同名异 ID 传空时，旧仓保留原值，新仓保持未知");
    assert_eq!(archived_cell(&storage, "1001:2"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:9"), Some(0));
    assert_eq!(archived_cell(&storage, "1001:3"), Some(0));

    assert_eq!(archived_cell(&storage, "1001:10"), None);
    assert_eq!(archived_cell(&storage, "1001:11"), None);
    let mut back = starred_for_license("1001:12", "owner/two");
    back.archived = Some(true);
    storage
        .sync_fixture(&[back])
        .expect("同 full_name 应能重新标成已归档");
    assert_eq!(archived_cell(&storage, "1001:2"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:12"), Some(1));
    let omitted_again = starred_for_license("1001:13", "owner/two");
    storage
        .sync_fixture(&[omitted_again])
        .expect("已归档后换新 ID 不能继承 1");
    assert_eq!(archived_cell(&storage, "1001:2"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:12"), Some(1));
    assert_eq!(archived_cell(&storage, "1001:13"), None);
}

#[test]
fn upsert_repositories_fills_archived_on_old_null_row() {
    let (_scratch, storage) = prepare_license_storage();
    connection(&storage)
        .execute_batch(
            "
INSERT INTO repositories (
  id, account_id, owner, name, full_name, topics_json, html_url, sync_status, starred_at
) VALUES (
  '1001:1', '1001', 'owner', 'one', 'owner/one', '[]', 'https://github.com/owner/one', 'active', '2026-01-01T00:00:00Z'
);
",
        )
        .expect("应能写入还没有 archived 的旧行");
    assert_eq!(archived_cell(&storage, "1001:1"), None);

    let mut synced = starred_for_license("1001:1", "owner/one");
    synced.archived = Some(true);
    storage.sync_fixture(&[synced]).expect("同步应补上归档标记");
    assert_eq!(archived_cell(&storage, "1001:1"), Some(1));
}

#[test]
fn list_readme_states_skips_removed_and_touch_only_updates_fetched_at() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test');
INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, sync_status, pushed_at) VALUES
  ('r1', 'acct', 'fox', 'demo', 'fox/demo', 'https://github.com/fox/demo', '2026-01-01T00:00:00Z', 'active', '2026-10-01T00:00:00Z'),
  ('r2', 'acct', 'fox', 'gone', 'fox/gone', 'https://github.com/fox/gone', '2026-01-01T00:00:00Z', 'removed', '2026-10-01T00:00:00Z');
INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at) VALUES
  ('r1', 'hello', 'h1', 'README.md', '2026-09-01T00:00:00Z');
",
        )
        .expect("夹具应能写入");
    let states = storage.list_readme_states("acct").expect("应能列出");
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].id, "r1");
    assert_eq!(states[0].full_name, "fox/demo");
    assert_eq!(states[0].pushed_at.as_deref(), Some("2026-10-01T00:00:00Z"));
    assert_eq!(
        states[0].readme_fetched_at.as_deref(),
        Some("2026-09-01T00:00:00Z")
    );
    storage
        .touch_readme_fetched("r1", "2026-10-05T00:00:00Z")
        .expect("应能拨动检查时间");
    let states = storage.list_readme_states("acct").expect("应能再列出");
    assert_eq!(
        states[0].readme_fetched_at.as_deref(),
        Some("2026-10-05T00:00:00Z")
    );
    assert_eq!(
        storage
            .get_readme_hash("r1")
            .expect("哈希应能读")
            .as_deref(),
        Some("h1")
    );
    let bare = storage
        .list_readme_states("other")
        .expect("别的账号应是空的");
    assert!(bare.is_empty());
}

#[test]
fn list_repositories_without_readme_only_returns_cache_less_active_repos_of_the_account() {
    let (_scratch, storage) = temp_storage();
    connection(&storage)
        .execute_batch(
            "
INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test'), ('other', 'bar', 'test');
INSERT INTO repositories(id, account_id, owner, name, full_name, html_url, starred_at, sync_status) VALUES
  ('old', 'acct', 'fox', 'old', 'fox/old', 'https://github.com/fox/old', '2026-01-01T00:00:00Z', 'active'),
  ('new', 'acct', 'fox', 'new', 'fox/new', 'https://github.com/fox/new', '2026-10-05T00:00:00Z', 'active'),
  ('mid', 'acct', 'fox', 'mid', 'fox/mid', 'https://github.com/fox/mid', '2026-06-01T00:00:00Z', 'active'),
  ('cached', 'acct', 'fox', 'cached', 'fox/cached', 'https://github.com/fox/cached', '2026-10-04T00:00:00Z', 'active'),
  ('gone', 'acct', 'fox', 'gone', 'fox/gone', 'https://github.com/fox/gone', '2026-10-03T00:00:00Z', 'removed'),
  ('elsewhere', 'other', 'bar', 'x', 'bar/x', 'https://github.com/bar/x', '2026-10-02T00:00:00Z', 'active'),
  ('unlisted', 'acct', 'fox', 'unlisted', 'fox/unlisted', 'https://github.com/fox/unlisted', '2026-10-01T00:00:00Z', 'active');
INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at) VALUES
  ('cached', 'hello', 'h1', 'README.md', '2026-09-01T00:00:00Z');
",
        )
        .expect("夹具应能写入");
    let ids = |values: &[&str]| values.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let found = storage
        .list_repositories_without_readme(
            "acct",
            &ids(&[
                "old",
                "new",
                "mid",
                "cached",
                "gone",
                "elsewhere",
                "missing",
            ]),
        )
        .expect("应能列出");
    assert_eq!(
        found,
        vec![
            ("new".to_owned(), "fox/new".to_owned()),
            ("mid".to_owned(), "fox/mid".to_owned()),
            ("old".to_owned(), "fox/old".to_owned()),
        ],
        "没有缓存的、还在收藏里的、这个账号的、在名单里的；最近收藏的在前"
    );
    assert!(storage
        .list_repositories_without_readme("acct", &[])
        .expect("空名单")
        .is_empty());
    // 名单超过 400 个也不出错（分批查）
    let mut many = ids(&["new"]);
    many.extend((0..900).map(|index| format!("nobody-{index}")));
    let found = storage
        .list_repositories_without_readme("acct", &many)
        .expect("长名单应能分批查");
    assert_eq!(found, vec![("new".to_owned(), "fox/new".to_owned())]);
}
