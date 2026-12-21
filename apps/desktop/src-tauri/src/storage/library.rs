use super::*;
use rusqlite::ToSql;

const RECENT_ORDER: &str = "r.starred_at DESC, r.full_name COLLATE NOCASE ASC";

const KEYWORD_FILTER: &str = r"(
    r.full_name LIKE :keyword ESCAPE '\'
    OR r.description LIKE :keyword ESCAPE '\'
    OR r.language LIKE :keyword ESCAPE '\'
    OR r.topics_json LIKE :keyword ESCAPE '\'
    OR a.note_md LIKE :keyword ESCAPE '\'
    OR EXISTS (
        SELECT 1 FROM repo_readmes rr_filter
        WHERE rr_filter.repo_id = r.id AND rr_filter.raw_markdown LIKE :keyword ESCAPE '\'
    )
    OR EXISTS (
        SELECT 1 FROM repo_ai_documents ai_filter
        WHERE ai_filter.repo_id = r.id AND (
            ai_filter.summary_zh LIKE :keyword ESCAPE '\'
            OR ai_filter.keywords_json LIKE :keyword ESCAPE '\'
            OR ai_filter.suggested_tags_json LIKE :keyword ESCAPE '\'
        )
    )
    OR EXISTS (
        SELECT 1 FROM repo_tags rt_filter JOIN tags t_filter ON t_filter.id = rt_filter.tag_id
        WHERE rt_filter.repo_id = r.id AND t_filter.account_id = r.account_id
          AND t_filter.name LIKE :keyword ESCAPE '\'
    )
)";

struct PageFilter {
    sql: String,
    bindings: Vec<(&'static str, String)>,
}

impl PageFilter {
    fn active(account_id: Option<&str>) -> Self {
        let mut filter = Self {
            sql: "r.sync_status = 'active'".into(),
            bindings: Vec::new(),
        };
        if let Some(account_id) = account_id {
            filter.bind("r.account_id = :account_id", ":account_id", account_id);
        }
        filter
    }

    fn from_filters(filters: &RepositoryListFilters<'_>) -> Self {
        let mut filter = Self::active(normalize_optional_text(filters.account_id));
        if let Some(keyword) = normalize_optional_text(filters.keyword) {
            // 同名参数在整条语句中只占一个绑定位置。
            filter.bind(KEYWORD_FILTER, ":keyword", like_pattern(keyword));
        }
        match normalize_optional_text(filters.language) {
            Some(OTHER_LANGUAGE_LABEL) => {
                filter.and("(r.language IS NULL OR TRIM(r.language) = '')");
            }
            Some(language) => filter.bind("r.language = :language", ":language", language),
            None => {}
        }
        if let Some(tag_id) = normalize_optional_text(filters.tag_id) {
            filter.bind(
                "EXISTS (SELECT 1 FROM repo_tags rt JOIN tags t ON t.id = rt.tag_id
                         WHERE rt.repo_id = r.id AND t.account_id = r.account_id AND rt.tag_id = :tag_id)",
                ":tag_id",
                tag_id,
            );
        }
        if let Some(status) = normalize_optional_text(filters.reading_status)
            .and_then(|status| normalize_reading_status(status).ok())
        {
            filter.bind(
                "COALESCE(a.read_status, 'unread') = :reading_status",
                ":reading_status",
                status,
            );
        }
        filter
    }

    fn and(&mut self, clause: &'static str) {
        self.sql.push_str(" AND ");
        self.sql.push_str(clause);
    }

    fn bind(&mut self, clause: &'static str, name: &'static str, value: impl Into<String>) {
        self.and(clause);
        self.bindings.push((name, value.into()));
    }

    fn named_params(&self) -> Vec<(&'static str, &dyn ToSql)> {
        self.bindings
            .iter()
            .map(|(name, value)| (*name, value as &dyn ToSql))
            .collect()
    }
}

fn like_pattern(value: &str) -> String {
    let escaped = value
        .replace('\\', r"\\")
        .replace('%', r"\%")
        .replace('_', r"\_");
    format!("%{escaped}%")
}

impl AppStorage {
    pub fn list_repository_page(
        &self,
        limit: usize,
        offset: usize,
        filters: RepositoryListFilters<'_>,
    ) -> Result<RepositoryListPage, String> {
        self.read(|db| {
            read_page(
                db,
                limit,
                offset,
                PageFilter::from_filters(&filters),
                RECENT_ORDER,
            )
        })
    }

    /// 重试只查当前账号的活跃项目。复用 (account_id, full_name) 唯一键，避免模糊匹配占满首页。
    pub(crate) fn repository_by_full_name(
        &self,
        account_id: &str,
        name: &str,
    ) -> Result<RepositoryListPage, String> {
        if account_id.trim().is_empty() || name.trim().is_empty() {
            return Err("需要账号和项目全名。".to_owned());
        }
        self.read(|db| {
            let mut filter = PageFilter::active(Some(account_id));
            filter.bind("r.full_name = :full_name", ":full_name", name);
            read_page(db, 1, 0, filter, "r.id")
        })
    }

    pub fn list_personal_ranking_page(
        &self,
        limit: usize,
        offset: usize,
        account_id: &str,
        language: Option<&str>,
        kind: &str,
    ) -> Result<RepositoryListPage, String> {
        let order = crate::ranking_query::personal_ranking_order_clause(kind)?;
        self.read(|db| {
            let filter = PageFilter::from_filters(&RepositoryListFilters {
                account_id: Some(account_id),
                keyword: None,
                language,
                tag_id: None,
                reading_status: None,
            });
            read_page(db, limit, offset, filter, order)
        })
    }

    pub fn list_repository_languages(
        &self,
        account_id: Option<&str>,
    ) -> Result<Vec<String>, String> {
        self.read(|db| {
            let filter = PageFilter::active(account_id);
            let sql = format!(
                "SELECT DISTINCT r.language FROM repositories r
                 WHERE {} AND r.language IS NOT NULL AND TRIM(r.language) != ''
                 ORDER BY r.language COLLATE NOCASE ASC",
                filter.sql,
            );
            query_rows(
                db,
                &sql,
                filter.named_params().as_slice(),
                "SQLite 语言列表解析失败",
                |row| row.get(0),
            )
        })
    }

    /// 统计当前账号全部活跃仓库的语言和标签分布，供筛选器显示稳定数量。
    pub fn get_repository_filter_counts(
        &self,
        account_id: &str,
    ) -> Result<RepositoryFilterCounts, String> {
        self.read(|db| {
            let language_counts = read_counts(
                db,
                "SELECT language, COUNT(DISTINCT id) FROM repositories
                 WHERE sync_status = 'active' AND account_id = ?1
                   AND language IS NOT NULL AND TRIM(language) != ''
                 GROUP BY language ORDER BY language COLLATE NOCASE ASC",
                account_id,
                "SQLite 语言筛选数量解析失败",
            )?;
            let tag_counts = read_counts(
                db,
                "SELECT rt.tag_id, COUNT(DISTINCT rt.repo_id) FROM repo_tags rt
                 JOIN repositories r ON r.id = rt.repo_id
                 JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
                 WHERE r.sync_status = 'active' AND r.account_id = ?1
                 GROUP BY rt.tag_id ORDER BY t.name COLLATE NOCASE ASC",
                account_id,
                "SQLite 标签筛选数量解析失败",
            )?;
            Ok(RepositoryFilterCounts {
                total_count: count_active_for_account(db, Some(account_id))?,
                language_counts,
                tag_counts,
            })
        })
    }

    pub fn count_active_repositories_for_account(&self, account_id: &str) -> Result<usize, String> {
        self.read(|db| count_active_for_account(db, Some(account_id)))
    }
}

fn read_counts(
    db: &Connection,
    sql: &'static str,
    account_id: &str,
    step: &str,
) -> Result<HashMap<String, usize>, String> {
    Ok(query_rows(db, sql, params![account_id], step, |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?
    .into_iter()
    .collect())
}

pub(super) fn count_active_for_account(
    db: &Connection,
    account_id: Option<&str>,
) -> Result<usize, String> {
    count_filtered(db, &PageFilter::active(account_id))
}

fn count_filtered(db: &Connection, filter: &PageFilter) -> Result<usize, String> {
    let sql = format!(
        "SELECT COUNT(DISTINCT r.id) FROM repositories r
         LEFT JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
         WHERE {}",
        filter.sql,
    );
    db.query_row(&sql, filter.named_params().as_slice(), |row| row.get(0))
        .at("SQLite 仓库数量解析失败")
}

/// 统计页复用已有读事务及列表投影；账号规范化、并列排序与分页错误保持一致。
pub(super) fn recent_items(
    db: &Connection,
    account_id: Option<&str>,
    limit: usize,
) -> Result<Vec<RepositoryListItem>, String> {
    let filter = PageFilter::active(normalize_optional_text(account_id));
    Ok(read_page(db, limit, 0, filter, RECENT_ORDER)?.items)
}

fn read_page(
    db: &Connection,
    limit: usize,
    offset: usize,
    filter: PageFilter,
    order: &'static str,
) -> Result<RepositoryListPage, String> {
    let limit = limit.clamp(1, 5000);
    let total_count = count_filtered(db, &filter)?;
    let sql = format!(
        "SELECT r.id, r.account_id, r.owner, r.name, r.full_name, r.description, r.language,
                r.topics_json, r.html_url, r.stars_count, r.forks_count, r.starred_at, r.pushed_at,
                COALESCE(a.read_status, 'unread') AS reading_status,
                CASE WHEN rr.repo_id IS NULL THEN 0 ELSE 1 END AS has_readme,
                ai.summary_zh AS ai_summary, ai.keywords_json AS ai_keywords_json,
                ai.suggested_tags_json,
                COALESCE((SELECT json_group_array(tag_id) FROM (
                    SELECT rt.tag_id AS tag_id FROM repo_tags rt
                    JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
                    WHERE rt.repo_id = r.id ORDER BY t.name COLLATE NOCASE ASC
                )), '[]') AS tag_ids_json,
                COALESCE((SELECT json_group_array(tag_name) FROM (
                    SELECT t.name AS tag_name FROM repo_tags rt
                    JOIN tags t ON t.id = rt.tag_id AND t.account_id = r.account_id
                    WHERE rt.repo_id = r.id ORDER BY t.name COLLATE NOCASE ASC
                )), '[]') AS tag_names_json,
                ai.generated_at AS ai_generated_at
         FROM repositories r
         LEFT JOIN repo_readmes rr ON rr.repo_id = r.id
         LEFT JOIN repo_ai_documents ai ON ai.repo_id = r.id
         LEFT JOIN annotations a ON a.repo_id = r.id AND a.account_id = r.account_id
         WHERE {} ORDER BY {order} LIMIT :limit OFFSET :offset",
        filter.sql,
    );
    // 超过 SQLite 整数范围的 OFFSET 沿用原查询错误，不截断成负数或首页。
    let offset_i64 =
        i64::try_from(offset).map_err(|_| "SQLite 查询读取失败：datatype mismatch".to_owned())?;
    let limit_i64 = limit as i64;
    let mut bindings = filter.named_params();
    bindings.push((":limit", &limit_i64));
    bindings.push((":offset", &offset_i64));
    let items = query_rows(
        db,
        &sql,
        bindings.as_slice(),
        "SQLite 仓库列表解析失败",
        list_row,
    )?
    .into_iter()
    .map(RepositoryListItem::try_from)
    .collect::<Result<_, _>>()?;
    Ok(RepositoryListPage {
        items,
        total_count,
        limit,
        offset,
    })
}

fn list_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RepositoryListRow> {
    Ok(RepositoryListRow {
        id: row.get("id")?,
        account_id: row.get("account_id")?,
        owner: row.get("owner")?,
        name: row.get("name")?,
        full_name: row.get("full_name")?,
        description: row.get("description")?,
        language: row.get("language")?,
        topics_json: row.get("topics_json")?,
        html_url: row.get("html_url")?,
        stars_count: row.get("stars_count")?,
        forks_count: row.get("forks_count")?,
        starred_at: row.get("starred_at")?,
        pushed_at: row.get("pushed_at")?,
        reading_status: row.get("reading_status")?,
        has_readme: row.get("has_readme")?,
        ai_summary: row.get("ai_summary")?,
        ai_keywords_json: row.get("ai_keywords_json")?,
        suggested_tags_json: row.get("suggested_tags_json")?,
        tag_ids_json: row.get("tag_ids_json")?,
        tag_names_json: row.get("tag_names_json")?,
        ai_generated_at: row.get("ai_generated_at")?,
    })
}

impl TryFrom<RepositoryListRow> for RepositoryListItem {
    type Error = String;

    fn try_from(row: RepositoryListRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: row.id,
            account_id: row.account_id,
            owner: row.owner,
            name: row.name,
            full_name: row.full_name,
            description: row.description,
            language: row.language,
            topics: parse_json_string_array(&row.topics_json, "SQLite topics_json 解析失败")?,
            html_url: row.html_url,
            stars_count: row.stars_count,
            forks_count: row.forks_count,
            starred_at: row.starred_at,
            pushed_at: row.pushed_at,
            reading_status: row.reading_status,
            has_readme: row.has_readme == 1,
            ai_summary: row.ai_summary,
            ai_keywords: parse_optional_json_array(row.ai_keywords_json.as_deref())?,
            suggested_tags: parse_optional_json_array(row.suggested_tags_json.as_deref())?,
            tag_ids: parse_json_string_array(&row.tag_ids_json, "SQLite 仓库标签 ID 解析失败")?,
            tag_names: parse_json_string_array(&row.tag_names_json, "SQLite 仓库标签名称解析失败")?,
            ai_generated_at: row.ai_generated_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_like_pattern_escapes_wildcards_and_quotes() {
        let db = Connection::open_in_memory().expect("打开内存测试库");
        let pattern = like_pattern(r"50%_owner's\copy");
        assert_eq!(pattern, r"%50\%\_owner's\\copy%");
        for (value, matches) in [
            (r"找到 50%_owner's\copy 了", true),
            (r"50X_owner's\copy", false),
            (r"50%Xowner's\copy", false),
            (r"50%_owners\copy", false),
            (r"50%_owner'scopy", false),
        ] {
            let result: bool = db
                .query_row(
                    r"SELECT ?1 LIKE ?2 ESCAPE '\'",
                    params![value, pattern],
                    |row| row.get(0),
                )
                .expect("绑定关键词进行字面匹配");
            assert_eq!(result, matches, "{value}");
        }
    }

    #[test]
    fn repository_filter_clause_combines_keyword_language_and_tag() {
        let filter = PageFilter::from_filters(&RepositoryListFilters {
            account_id: Some("acct_1"),
            keyword: Some("react"),
            language: Some("TypeScript"),
            tag_id: Some("tag_1"),
            reading_status: Some("in_use"),
        });
        assert_eq!(filter.bindings.len(), 5);
        // 故意颠倒参数首次出现的顺序并复用关键词；同名取同值，不能按位置碰巧匹配。
        let db = Connection::open_in_memory().unwrap();
        let values: Vec<String> = db
            .query_row(
                "SELECT :reading_status, :tag_id, :language, :keyword, :account_id, :keyword",
                filter.named_params().as_slice(),
                |row| (0..6).map(|index| row.get(index)).collect(),
            )
            .unwrap();
        assert_eq!(
            values,
            [
                "in_use",
                "tag_1",
                "TypeScript",
                "%react%",
                "acct_1",
                "%react%"
            ]
        );
        for clause in [
            "r.sync_status = 'active'",
            "r.account_id = :account_id",
            r"LIKE :keyword ESCAPE '\'",
            "r.language = :language",
            "rt.tag_id = :tag_id",
            "COALESCE(a.read_status, 'unread') = :reading_status",
        ] {
            assert!(filter.sql.contains(clause), "{clause}");
        }
        assert!(!filter.sql.contains('?'), "筛选条件不得混用位置占位符");
    }
}
