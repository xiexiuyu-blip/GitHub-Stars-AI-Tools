//! 外部只读检索。用同一份公开投影计算命中、总数和顺序，不读取个人笔记、收集正文或 README。
use crate::search_lexicon;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::Path;

// 只有多字母 URI scheme 后的 // 才不当作 UNC；单字母前缀按 Windows 盘符处理。
fn follows_url_scheme(prefix: &[u8]) -> bool {
    let Some(before_colon) = prefix.strip_suffix(b":") else {
        return false;
    };
    let name = before_colon
        .rsplit(|b| !b.is_ascii_alphanumeric() && !b"+-.".contains(b))
        .next()
        .unwrap_or_default();
    name.len() > 1 && name[0].is_ascii_alphabetic()
}

fn public_text(input: Option<&str>) -> Option<&str> {
    input.filter(|value| {
        let lower = value.to_ascii_lowercase();
        // 整个字段不参与检索及输出，避免删掉路径后仍能通过总数、摘要和排序推断命中。
        let mut drive_prefix = false;
        for (i, ch) in lower.char_indices() {
            if ch == ':' {
                let mut preceding = lower[..i].chars().rev();
                drive_prefix = preceding.next().is_some_and(|c| c.is_ascii_alphabetic())
                    && preceding.next().is_none_or(|c| !c.is_ascii_alphanumeric());
            } else if ch.is_whitespace() {
                drive_prefix = false;
            }
            if ch == '\\' {
                return false;
            }
            if ch != '/' {
                continue;
            }
            let prefix = &lower[..i];
            let prev = prefix.chars().next_back();
            let next = lower[i + ch.len_utf8()..].chars().next();
            if drive_prefix || (next == Some('/') && !follows_url_scheme(prefix.as_bytes())) {
                return false;
            }
            // 两侧都有空白的斜杠是词间分隔符，继续检查同一字段中的其他路径。
            if prev.is_some_and(char::is_whitespace) && next.is_some_and(char::is_whitespace) {
                continue;
            }
            if prev == Some(':') && next != Some('/') {
                return false;
            }
            // 中文标点、全角空格和不可见分隔符都能引出绝对路径。保留「前端/后端」等词间斜杠。
            if prev.is_none_or(|c| {
                c.is_whitespace()
                    || c.is_control()
                    || "~=([{<>\"'`,;".contains(c)
                    || (!c.is_ascii() && !c.is_alphanumeric())
            }) {
                return false;
            }
        }
        // 换行属于内嵌数据，确保链接后不同规则不会拼成一个看似真实的账号路径。
        !include_str!("readonly-path-markers.txt")
            .lines()
            .any(|marker| lower.contains(marker))
    })
}

fn valid_name(name: &str) -> bool {
    let Some((owner, repo)) = name.split_once('/') else {
        return false;
    };
    [owner, repo].iter().all(|part| {
        !matches!(*part, "" | "." | "..")
            && part
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"-_.".contains(&ch))
    })
}

pub(super) fn search(path: &Path, q: &str) -> rusqlite::Result<Value> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // SQL 只限定可见范围，避免中文原词的初筛漏掉公开英文同义词。
    // 与本机词典共用原词和整词边界。一条查询保留为完整短语。
    let keyword = q.trim();
    let groups = search_lexicon::expand_query_groups(&[keyword.to_owned()])
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let matches =
        |text: &str| search_lexicon::match_item(&groups, &search_lexicon::fold(text)).is_some();
    // 与桌面端当前账号的选择一致。最近更新时间相同、无法确定归属时返回空集。
    let mut stmt=conn.prepare(
        "WITH current_account AS (
            SELECT id FROM github_accounts WHERE updated_at=(SELECT max(updated_at) FROM github_accounts)
            GROUP BY updated_at HAVING count(*)=1 AND min(connection_status)='connected'
        )
        SELECT r.id,r.full_name,r.description,r.language,r.html_url,r.stars_count,
               a.read_status,d.one_liner_zh,d.summary_zh,r.topics_json
        FROM repositories r JOIN current_account c ON c.id=r.account_id
        LEFT JOIN annotations a ON a.repo_id=r.id AND a.account_id=r.account_id
        LEFT JOIN repo_ai_documents d ON d.repo_id=r.id
        WHERE r.sync_status='active'
        ORDER BY r.starred_at DESC,r.id ASC")?;
    let mut rows = stmt.query([])?;
    let mut items = Vec::new();
    let mut total = 0usize;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let full: String = row.get(1)?;
        if !valid_name(&full) || public_text(Some(&id)).is_none() {
            continue;
        }
        let description: Option<String> = row.get(2)?;
        let description = public_text(description.as_deref());
        let summary: Option<String> = row.get(8)?;
        let summary = public_text(summary.as_deref());
        let short: Option<String> = row.get(7)?;
        let short = public_text(short.as_deref());
        let mut fields = Vec::new();
        if !keyword.is_empty() {
            for (field, value) in [
                ("fullName", Some(full.as_str())),
                ("description", description),
                ("summaryZh", summary),
                ("oneLiner", short),
            ] {
                if value.is_some_and(matches) {
                    fields.push(field)
                }
            }
            // 只使用 GitHub 的公开主题。逐项解码后再过滤路径，不连接私人标签或原帖。
            let topics: String = row.get(9)?;
            if topics.len() <= 64 * 1024
                && serde_json::from_str::<Vec<String>>(&topics).is_ok_and(|values| {
                    values
                        .iter()
                        .any(|v| public_text(Some(v)).is_some_and(matches))
                })
            {
                fields.push("topics");
            }
            if fields.is_empty() {
                continue;
            }
        }
        total += 1;
        if items.len() >= 20 {
            continue;
        }
        let language: Option<String> = row.get(3)?;
        let url: String = row.get(4)?;
        let canonical = format!("https://github.com/{full}");
        let status: Option<String> = row.get(6)?;
        items.push(json!({
            "id":id, "fullName":full, "description":description, "language":public_text(language.as_deref()),
            "htmlUrl":if url.eq_ignore_ascii_case(&canonical){url.as_str()}else{""},
            "starsCount":row.get::<_,i64>(5)?, "readingLabel":crate::v2_ops::reading_label(status.as_deref()),
            "oneLiner":short.or(summary), "matchedFields":fields
        }));
    }
    Ok(json!({"items":items,"totalCount":total}))
}

#[cfg(test)]
#[test]
fn win01_readonly_marker_boundaries_preserve_each_denial() {
    for marker in [
        "FILE:",
        "/Users/",
        "/home/",
        "/tmp/",
        "/private/",
        "/Volumes/",
        "/var/",
        "/mnt/",
        "/root/",
        "/opt/",
        "/etc/",
        "/Applications/",
    ] {
        let text = format!("prefix{marker}private-marker");
        assert_eq!(public_text(Some(&text)), None);
    }
    let public = Some("CI / CD with public/guide");
    assert_eq!(public_text(public), public);
}

#[cfg(test)]
#[test]
fn local_captures_cannot_change_external_counts_or_order() {
    let root = std::env::temp_dir().join(format!("local-read-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("test.db");
    crate::db::migrations::migrate_database(&path).unwrap();
    crate::db::migrations::insert_test_account(&path);
    let c = Connection::open(&path).unwrap();
    c.execute_batch("INSERT INTO repositories(id,account_id,owner,name,full_name,html_url,starred_at) VALUES ('acct:2','acct','fox','two','fox/two','https://github.com/fox/two','2026-01-01'),('acct:1','acct','fox','one','fox/one','https://github.com/fox/one','2026-01-01')").unwrap();
    let all = search(&path, "").unwrap();
    assert_eq!(all["totalCount"], 2);
    crate::local_captures::seed_for_restore(&path);
    assert_eq!(search(&path, "").unwrap(), all);
    assert_eq!(search(&path, "canonical").unwrap()["totalCount"], 0);
    drop(c);
    std::fs::remove_dir_all(root).unwrap();
}
