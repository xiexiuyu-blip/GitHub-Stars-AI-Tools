use super::*;
use rusqlite::{params_from_iter, types::ValueRef, Transaction};

impl AppStorage {
    pub fn get_dashboard_stats(
        &self,
        account_id: Option<&str>,
    ) -> Result<DashboardStatsData, String> {
        self.read(|db| {
            let total_repos = library::count_active_for_account(db, account_id)?;
            let total_stars = star_total(db, account_id)?;
            let active = active_predicate(account_id);
            let readme_sql = format!(
                "SELECT COUNT(*) FROM repo_readmes rr JOIN repositories r ON r.id = rr.repo_id
                 WHERE {active}"
            );
            let total_readmes = aggregate(
                db.prepare(&readme_sql).at("SQLite 查询准备失败")?,
                account_id,
                "README 数量统计失败",
                |row| row.get(0),
            )?;
            let (total_ai_summaries, total_ai_input_tokens, total_ai_output_tokens) =
                document_totals(db, account_id, DocumentMeasure::Count)?;

            let tags = if account_id.is_some() {
                "SELECT COUNT(*) FROM tags WHERE account_id = ?1"
            } else {
                "SELECT COUNT(*) FROM tags"
            };
            let total_tags = aggregate(
                db.prepare(tags).at("SQLite 查询准备失败")?,
                account_id,
                "标签数量统计失败",
                |row| row.get(0),
            )?;
            let total_notes = note_total(db, account_id)?;

            let sql = format!(
                "SELECT COALESCE(NULLIF(language, ''), '其他'), COUNT(*) AS count
                 FROM repositories r WHERE {active} GROUP BY COALESCE(NULLIF(language, ''), '其他')
                 ORDER BY count DESC LIMIT 10"
            );
            let rows = query_rows(
                db,
                &sql,
                params_from_iter(account_id),
                "语言分布查询失败",
                language_count,
            )?;
            let language_distribution = language_items(rows, |language, count, percentage| {
                LanguageDistributionItem {
                    language,
                    count,
                    percentage,
                }
            });
            let recent_repos = library::recent_items(db, account_id, 5)?;
            let sync_sql = format!("SELECT MAX(r.updated_at) FROM repositories r WHERE {active}");
            let last_sync: Option<String> = aggregate(
                db.prepare(&sync_sql).at("SQLite 查询准备失败")?,
                account_id,
                "最近同步时间查询失败",
                |row| row.get(0),
            )?;

            Ok(DashboardStatsData {
                total_repos,
                total_stars,
                total_readmes,
                total_ai_summaries,
                total_ai_input_tokens,
                total_ai_output_tokens,
                total_tags,
                total_notes,
                language_distribution,
                recent_repos,
                last_sync_at: normalize_optional_text(last_sync.as_deref()).map(str::to_owned),
            })
        })
    }

    pub fn get_tag_network_data(&self, account_id: Option<&str>) -> Result<TagNetworkData, String> {
        self.read(|db| {
            let tag_filter = if account_id.is_some() {
                "WHERE t.account_id = ?1"
            } else {
                ""
            };
            let node_sql = format!(
                "SELECT t.id, t.name, t.color, COUNT(DISTINCT r.id) AS repo_count
                 FROM tags t
                 LEFT JOIN repo_tags rt ON rt.tag_id = t.id
                 LEFT JOIN repositories r ON r.id = rt.repo_id AND r.account_id = t.account_id
                     AND r.sync_status = 'active'
                 {tag_filter}
                 GROUP BY t.id ORDER BY repo_count DESC"
            );
            let nodes = query_rows(
                db,
                &node_sql,
                params_from_iter(account_id),
                "标签网络节点查询失败",
                |row| {
                    Ok(TagNetworkNode {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                        repo_count: row.get(3)?,
                    })
                },
            )?;

            let edge_filter = if account_id.is_some() {
                "WHERE ta.account_id = ?1"
            } else {
                ""
            };
            let edge_sql = format!(
                "SELECT a.tag_id, b.tag_id, COUNT(*) AS weight
                 FROM repo_tags a
                 JOIN repo_tags b ON a.repo_id = b.repo_id AND a.tag_id < b.tag_id
                 JOIN tags ta ON ta.id = a.tag_id
                 JOIN tags tb ON tb.id = b.tag_id AND tb.account_id = ta.account_id
                 JOIN repositories r ON r.id = a.repo_id AND r.account_id = ta.account_id
                     AND r.sync_status = 'active'
                 {edge_filter}
                 GROUP BY a.tag_id, b.tag_id ORDER BY weight DESC LIMIT 100"
            );
            let edges = query_rows(
                db,
                &edge_sql,
                params_from_iter(account_id),
                "标签网络边查询失败",
                |row| {
                    Ok(TagNetworkEdge {
                        source: row.get(0)?,
                        target: row.get(1)?,
                        weight: row.get(2)?,
                    })
                },
            )?;
            Ok(TagNetworkData {
                total_repos: library::count_active_for_account(db, account_id)?,
                total_tags: nodes.len(),
                total_links: edges.len(),
                nodes,
                edges,
            })
        })
    }

    pub fn get_profile_stats(&self, account_id: &str) -> Result<ProfileStatsData, String> {
        self.read(|db| {
            let account = Some(account_id);
            let total_stars = star_total(db, account)?;
            let total_notes = note_total(db, account)?;
            let (total_ai_words, total_ai_input_tokens, total_ai_output_tokens) =
                document_totals(db, account, DocumentMeasure::SummaryCharacters)?;
            let rows = query_rows(
                db,
                "SELECT language, COUNT(*) AS count FROM repositories r
                 WHERE r.sync_status = 'active' AND r.account_id = ?1 AND language IS NOT NULL
                 GROUP BY language ORDER BY count DESC LIMIT 6",
                [account_id],
                "语言分布查询失败",
                language_count,
            )?;
            let language_breakdown =
                language_items(rows, |language, count, percentage| LanguageBreakdownItem {
                    language,
                    count,
                    percentage,
                });
            let monthly_trend = query_rows(
                db,
                "SELECT strftime('%Y-%m', starred_at) AS month, COUNT(*) FROM repositories r
                 WHERE r.sync_status = 'active' AND r.account_id = ?1
                   AND starred_at >= date('now', '-12 months', 'start of month')
                 GROUP BY month ORDER BY month",
                [account_id],
                "月度趋势查询失败",
                |row| {
                    Ok(MonthlyTrendItem {
                        month: row.get(0)?,
                        count: row.get(1)?,
                    })
                },
            )?;
            let recent_repos = library::recent_items(db, account, 8)?;
            Ok(ProfileStatsData {
                total_stars,
                total_notes,
                total_ai_words,
                total_ai_input_tokens,
                total_ai_output_tokens,
                language_breakdown,
                monthly_trend,
                recent_repos,
            })
        })
    }
}

// 全库与单账号沿用不同的谓词形状；单账号可使用 account_id 索引，不把值拼进 SQL。
fn active_predicate(account_id: Option<&str>) -> String {
    let account_filter = if account_id.is_some() {
        " AND r.account_id = ?1"
    } else {
        ""
    };
    format!("r.sync_status = 'active'{account_filter}")
}

// 无 GROUP BY 的聚合恰好返回一行。保留 prepare / bind / step 的错误边界，
// 特别是 SUM 整数溢出必须报查询读取失败，不能被当作零。
fn aggregate<T>(
    mut stmt: rusqlite::Statement<'_>,
    account_id: Option<&str>,
    step: &str,
    map: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<T, String> {
    let mut rows = stmt
        .query(params_from_iter(account_id))
        .at("SQLite 查询执行失败")?;
    let row = rows
        .next()
        .at("SQLite 查询读取失败")?
        .ok_or_else(|| step.to_owned())?;
    map(row).at(step)
}

fn star_total(db: &Transaction<'_>, account_id: Option<&str>) -> Result<u64, String> {
    let active = active_predicate(account_id);
    let sql = format!("SELECT COALESCE(SUM(r.stars_count), 0) FROM repositories r WHERE {active}");
    let stmt = db.prepare(&sql).at("SQLite 查询准备失败")?;
    aggregate(stmt, account_id, "仓库星标总数统计失败", |row| {
        // 旧版逐列读取星数，负数回落为零；历史 REAL 若能表示为整数字符串仍可解析。
        Ok(match row.get_ref(0)? {
            ValueRef::Integer(n) => u64::try_from(n).unwrap_or(0),
            ValueRef::Real(n) => n.to_string().parse().unwrap_or(0),
            _ => 0,
        })
    })
}

fn note_total(db: &Transaction<'_>, account_id: Option<&str>) -> Result<usize, String> {
    let active = active_predicate(account_id);
    let sql = format!(
        "SELECT COUNT(*) FROM annotations a
         JOIN repositories r ON r.id = a.repo_id AND r.account_id = a.account_id
         WHERE {active} AND a.note_md != ''"
    );
    let stmt = db.prepare(&sql).at("SQLite 查询准备失败")?;
    aggregate(stmt, account_id, "笔记数量统计失败", |row| {
        row.get(0)
    })
}

enum DocumentMeasure {
    Count,
    SummaryCharacters,
}

fn document_totals(
    db: &Transaction<'_>,
    account_id: Option<&str>,
    measure: DocumentMeasure,
) -> Result<(usize, u64, u64), String> {
    let active = active_predicate(account_id);
    let summary = match measure {
        DocumentMeasure::Count => "COUNT(*)",
        DocumentMeasure::SummaryCharacters => "COALESCE(SUM(LENGTH(ai.summary_zh)), 0)",
    };
    let sql = format!(
        "SELECT {summary}, COALESCE(SUM(ai.input_tokens), 0), COALESCE(SUM(ai.output_tokens), 0)
         FROM repo_ai_documents ai JOIN repositories r ON r.id = ai.repo_id WHERE {active}"
    );
    let stmt = db.prepare(&sql).at("SQLite 查询准备失败")?;
    aggregate(stmt, account_id, "AI 用量统计解析失败", |row| {
        // 用量原先按 SQLite 文本逐列解析，负数与 REAL 都不能当作无符号整数。
        let tokens = |col: usize| -> rusqlite::Result<u64> {
            Ok(match row.get_ref(col)? {
                ValueRef::Integer(n) => u64::try_from(n).unwrap_or(0),
                _ => 0,
            })
        };
        Ok((row.get(0)?, tokens(1)?, tokens(2)?))
    })
}

fn language_count(row: &rusqlite::Row<'_>) -> rusqlite::Result<(String, usize)> {
    Ok((row.get(0)?, row.get(1)?))
}

fn language_items<T>(rows: Vec<(String, usize)>, item: impl Fn(String, usize, u32) -> T) -> Vec<T> {
    // 与原图表保持一致：分母只包含 LIMIT 后实际展示的分组。
    let total = rows.iter().map(|(_, count)| *count).sum::<usize>().max(1);
    rows.into_iter()
        .map(|(language, count)| {
            let percentage = ((count as f64 / total as f64) * 100.0).round() as u32;
            item(language, count, percentage)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_scratch::Scratch;
    use rusqlite::{params, Connection};

    const ACCOUNT: &str = "fixture-a'_";

    // 与 arch-03-3 基线夹具使用同一组账号、时间和投影值。连接只打开临时目录里的库。
    fn parity_fixture() -> (Scratch, AppStorage, Connection) {
        let path = Scratch::database();
        crate::db::migrations::migrate_database(&path).unwrap();
        let mut db = Connection::open(&path).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute(
            "INSERT INTO github_accounts(id, login, token_ref)
             VALUES (?1, 'fixture-a', 'fixture'), ('b', 'fixture-b', 'fixture')",
            [ACCOUNT],
        )
        .unwrap();
        for (id, account, name, language, stars, status, date) in [
            ("r1", ACCOUNT, "z_50%读", "Rust", 13, "active", "2001-01-01"),
            ("r2", ACCOUNT, "quiet", "Rust", 7, "active", "2001-01-02"),
            ("r3", ACCOUNT, "gone", "Go", 99, "removed", "2001-01-03"),
            ("r4", "b", "z_50%读", "Python", 101, "active", "2001-01-04"),
        ] {
            tx.execute(
                r#"INSERT INTO repositories(id, account_id, owner, name, full_name, language,
                       topics_json, html_url, stars_count, starred_at, sync_status, updated_at)
                   VALUES (?1, ?2, 'fixture', ?3, 'fixture/' || ?3, ?4, '["工具"]',
                           'https://example.org/tool', ?5, ?6, ?7, '2001-01-05')"#,
                params![id, account, name, language, stars, date, status],
            )
            .unwrap();
        }
        tx.execute(
            "INSERT INTO annotations(repo_id, account_id, note_md, read_status)
             VALUES ('r1', ?1, '保留笔记', 'read')",
            [ACCOUNT],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO tags(id, account_id, name) VALUES ('t1', ?1, '人工')",
            [ACCOUNT],
        )
        .unwrap();
        tx.execute_batch(
            r#"INSERT INTO repo_tags(repo_id, tag_id) VALUES ('r1', 't1');
               INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at)
               VALUES ('r1', '第一行
.github/workflows', 'fixture-hash', 'README.md', '2001-01-05');
               INSERT INTO repo_ai_documents(repo_id, summary_zh, keywords_json, suggested_tags_json,
                   model, prompt_version, source_hash, input_tokens, output_tokens, generated_at)
               VALUES ('r1', '本地摘要', '["kw"]', '["建议"]', 'fixture', '1', 'fixture-hash',
                       17, 5, '2001-01-05');"#,
        )
        .unwrap();
        tx.commit().unwrap();
        let storage = AppStorage::for_test(path.to_path_buf());
        (path, storage, db)
    }

    fn ids(items: &[RepositoryListItem]) -> Vec<&str> {
        items.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn matches_baseline_stats_and_recent_item_projection() {
        let (_dir, store, _db) = parity_fixture();
        let d = store.get_dashboard_stats(Some(ACCOUNT)).unwrap();
        assert_eq!(
            (d.total_repos, d.total_stars, d.total_readmes, d.total_notes),
            (2, 20, 1, 1)
        );
        assert_eq!(
            (
                d.total_ai_summaries,
                d.total_ai_input_tokens,
                d.total_ai_output_tokens
            ),
            (1, 17, 5)
        );
        assert_eq!(
            (d.total_tags, d.last_sync_at.as_deref()),
            (1, Some("2001-01-05"))
        );
        assert_eq!(ids(&d.recent_repos), ["r2", "r1"]);
        let lang = &d.language_distribution;
        assert_eq!(lang.len(), 1);
        assert_eq!(
            (lang[0].language.as_str(), lang[0].count, lang[0].percentage),
            ("Rust", 2, 100)
        );

        let p = store.get_profile_stats(ACCOUNT).unwrap();
        assert_eq!((p.total_stars, p.total_notes, p.total_ai_words), (20, 1, 4));
        assert_eq!((p.total_ai_input_tokens, p.total_ai_output_tokens), (17, 5));
        assert!(p.monthly_trend.is_empty());
        let page = store
            .list_repository_page(
                5,
                0,
                RepositoryListFilters {
                    account_id: Some(ACCOUNT),
                    keyword: None,
                    language: None,
                    tag_id: None,
                    reading_status: None,
                },
            )
            .unwrap();
        let expected = serde_json::to_value(page.items).unwrap();
        assert_eq!(serde_json::to_value(&d.recent_repos).unwrap(), expected);
        assert_eq!(serde_json::to_value(&p.recent_repos).unwrap(), expected);

        let n = store.get_tag_network_data(Some(ACCOUNT)).unwrap();
        assert_eq!((n.total_repos, n.total_tags, n.total_links), (2, 1, 0));
        assert_eq!(
            (
                n.nodes[0].id.as_str(),
                n.nodes[0].color.as_deref(),
                n.nodes[0].repo_count
            ),
            ("t1", None, 1)
        );
        let all = store.get_dashboard_stats(None).unwrap();
        assert_eq!(
            (all.total_repos, all.total_stars, ids(&all.recent_repos)),
            (3, 121, vec!["r4", "r2", "r1"])
        );
        let empty = store.get_dashboard_stats(Some("missing")).unwrap();
        assert_eq!(
            (
                empty.total_repos,
                empty.total_stars,
                empty.total_ai_input_tokens
            ),
            (0, 0, 0)
        );
        assert!(
            empty.last_sync_at.is_none()
                && empty.recent_repos.is_empty()
                && empty.language_distribution.is_empty()
        );
    }

    #[test]
    fn null_empty_and_space_languages_tied_dates_and_tag_pairs() {
        let (_dir, store, db) = parity_fixture();
        // 远期、定月的行命中原查询仅有的下界；2001 年的行始终排除，不依赖执行月份。
        for (name, language, starred) in [
            ("Zulu", Some(""), "9998-02-02"),
            ("alpha", None, "9998-02-02"),
            ("space", Some(" "), "9998-01-01"),
        ] {
            db.execute(
                "INSERT INTO repositories(id, account_id, owner, name, full_name, language, html_url, starred_at, updated_at)
                 VALUES (?1, ?2, 'fixture', ?1, 'fixture/' || ?1, ?3, '', ?4, '2002-01-01  ')",
                params![name, ACCOUNT, language, starred],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO tags(id, account_id, name, color)
             VALUES ('t2', ?1, '标签二', '#fff'), ('t3', ?1, '空标签', NULL), ('t4', 'b', '他人', NULL)",
            [ACCOUNT],
        )
        .unwrap();
        db.execute_batch(
            "INSERT INTO repo_tags(repo_id, tag_id) VALUES
                ('r1','t2'), ('alpha','t1'), ('alpha','t2'), ('r3','t1'), ('r3','t2'),
                ('r4','t1'), ('r4','t2'), ('r4','t4'), ('r1','t4');
             INSERT INTO annotations(repo_id, account_id, note_md) VALUES ('alpha','b','错配');",
        )
        .unwrap();

        let d = store.get_dashboard_stats(Some(ACCOUNT)).unwrap();
        assert_eq!(d.total_notes, 1);
        assert_eq!(d.last_sync_at.as_deref(), Some("2002-01-01"));
        assert_eq!(ids(&d.recent_repos), ["alpha", "Zulu", "space", "r2", "r1"]);
        let mut dashboard: Vec<_> = d
            .language_distribution
            .iter()
            .map(|l| (l.language.as_str(), l.count, l.percentage))
            .collect();
        assert!(dashboard.windows(2).all(|w| w[0].1 >= w[1].1));
        dashboard.sort_unstable();
        assert_eq!(dashboard, [(" ", 1, 20), ("Rust", 2, 40), ("其他", 2, 40)]);

        let p = store.get_profile_stats(ACCOUNT).unwrap();
        let mut profile: Vec<_> = p
            .language_breakdown
            .iter()
            .map(|l| (l.language.as_str(), l.count, l.percentage))
            .collect();
        assert!(profile.windows(2).all(|w| w[0].1 >= w[1].1));
        profile.sort_unstable();
        assert_eq!(profile, [("", 1, 25), (" ", 1, 25), ("Rust", 2, 50)]);
        let months: Vec<_> = p
            .monthly_trend
            .iter()
            .map(|m| (m.month.as_str(), m.count))
            .collect();
        assert_eq!(months, [("9998-01", 1), ("9998-02", 2)]);

        let n = store.get_tag_network_data(Some(ACCOUNT)).unwrap();
        assert_eq!((n.total_repos, n.total_tags, n.total_links), (5, 3, 1));
        assert_eq!(
            n.nodes.iter().map(|t| t.repo_count).collect::<Vec<_>>(),
            [2, 2, 0]
        );
        assert_eq!(n.nodes[2].id, "t3");
        assert_eq!(
            n.nodes
                .iter()
                .find(|t| t.id == "t2")
                .unwrap()
                .color
                .as_deref(),
            Some("#fff")
        );
        assert_eq!(
            (
                n.edges[0].source.as_str(),
                n.edges[0].target.as_str(),
                n.edges[0].weight
            ),
            ("t1", "t2", 2)
        );
        let all = store.get_tag_network_data(None).unwrap();
        assert_eq!(
            (all.total_repos, all.total_tags, all.total_links),
            (6, 4, 1)
        );
        assert_eq!(
            all.nodes.iter().find(|t| t.id == "t4").unwrap().repo_count,
            1
        );
        assert_eq!(all.edges[0].weight, 2);
    }

    #[test]
    fn language_percentages_use_displayed_counts_and_edges_are_capped() {
        let (_dir, store, db) = parity_fixture();
        // 12 种语言，各 12..1 项；两种上限分别展示 75、57 项，各排名没有并列。
        db.execute_batch(
            "INSERT INTO github_accounts(id, login, token_ref) VALUES ('many','many','fixture');
             WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<12)
             INSERT INTO repositories(id, account_id, owner, name, full_name, language, html_url, starred_at)
             SELECT printf('%02d/%02d', x.n, y.n), 'many', 'fixture', 'repo',
                    printf('fixture/%02d-%02d', x.n, y.n), printf('L%02d', x.n), '', '2001-01-01'
             FROM seq x JOIN seq y ON y.n <= 13-x.n;",
        )
        .unwrap();
        let d = store.get_dashboard_stats(Some("many")).unwrap();
        assert_eq!(
            (
                d.total_repos,
                d.language_distribution.len(),
                d.recent_repos.len()
            ),
            (78, 10, 5)
        );
        assert_eq!(d.language_distribution[0].percentage, 16); // 12 / 75，非 12 / 78
        assert_eq!(d.language_distribution[9].language, "L10");
        let p = store.get_profile_stats("many").unwrap();
        assert_eq!((p.language_breakdown.len(), p.recent_repos.len()), (6, 8));
        assert_eq!(p.language_breakdown[0].percentage, 21); // 12 / 57
        assert_eq!(p.language_breakdown[5].language, "L06");

        db.execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<16)
             INSERT INTO tags(id, account_id, name) SELECT printf('tag%02d', n), 'many', n FROM seq;
             INSERT INTO repo_tags(repo_id, tag_id) SELECT '01/01', id FROM tags WHERE account_id='many';
             INSERT INTO repo_tags(repo_id, tag_id) VALUES ('01/02','tag01'), ('01/02','tag02');",
        )
        .unwrap();
        let n = store.get_tag_network_data(Some("many")).unwrap();
        assert_eq!(
            (n.total_repos, n.total_tags, n.total_links, n.edges.len()),
            (78, 16, 100, 100)
        );
        assert_eq!(
            (
                n.edges[0].source.as_str(),
                n.edges[0].target.as_str(),
                n.edges[0].weight
            ),
            ("tag01", "tag02", 2)
        );
        assert!(n.edges[1..]
            .iter()
            .all(|e| e.source < e.target && e.weight == 1));
    }

    #[test]
    fn invalid_historical_token_totals_fall_back_per_column() {
        let (_dir, store, db) = parity_fixture();
        db.execute(
            "UPDATE repo_ai_documents SET input_tokens = -17 WHERE repo_id = 'r1'",
            [],
        )
        .unwrap();
        let p = store.get_profile_stats(ACCOUNT).unwrap();
        assert_eq!((p.total_ai_input_tokens, p.total_ai_output_tokens), (0, 5));
        db.execute(
            "UPDATE repo_ai_documents SET input_tokens = 17, output_tokens = 1.25",
            [],
        )
        .unwrap();
        let d = store.get_dashboard_stats(Some(ACCOUNT)).unwrap();
        assert_eq!((d.total_ai_input_tokens, d.total_ai_output_tokens), (17, 0));
    }

    #[test]
    fn recent_items_keep_list_normalization_and_json_errors() {
        let (_dir, store, db) = parity_fixture();
        let padded = format!("  {ACCOUNT}  ");
        let d = store.get_dashboard_stats(Some(&padded)).unwrap();
        // 聚合按原始账号精确匹配；最近列表单独沿用分页的 trim 语义。
        assert_eq!(d.total_repos, 0);
        assert_eq!(ids(&d.recent_repos), ["r2", "r1"]);
        db.execute(
            "UPDATE repositories SET topics_json = 'not-json' WHERE id = 'r2'",
            [],
        )
        .unwrap();
        let page_error = store
            .list_repository_page(
                5,
                0,
                RepositoryListFilters {
                    account_id: Some(ACCOUNT),
                    keyword: None,
                    language: None,
                    tag_id: None,
                    reading_status: None,
                },
            )
            .err()
            .unwrap();
        assert!(page_error.starts_with("SQLite topics_json 解析失败："));
        assert_eq!(
            store.get_dashboard_stats(Some(ACCOUNT)).err().unwrap(),
            page_error
        );
        assert_eq!(store.get_profile_stats(ACCOUNT).err().unwrap(), page_error);
    }
}
