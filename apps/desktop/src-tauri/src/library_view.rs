// 资料库与今日的查询。不依赖 Tauri，测试用临时库。
// 计数的每一维都去掉「自己」那一个筛选，所以左侧数字会跟着其他条件变。
// `in_use` 是状态组的字面量，序列化时不能改成驼峰。

use rusqlite::{
    named_params, params, params_from_iter, Connection, OpenFlags, OptionalExtension, Row,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

mod local_sources;
use local_sources::{library_local_capture_sources, LocalLibraryCaptureSource};
const CORE_SORT_MAX: i64 = 7;
const NON_CORE_RANK: i64 = 99;
const PICK_LIMIT: usize = 3;
/// 「本周新收藏」最多给多少条。统计卡上的数字是全部，点进去要对得上，所以给得宽一些；只防一周内爆量。
const WEEK_LIMIT: i64 = 60;
const MAX_READING_BATCH: usize = 200;
const README_EXCERPT_CHARS: usize = 1500;

use crate::search_lexicon;

/// 最多支持几个关键词词项（超出的忽略）。
const MAX_KEYWORD_TERMS: usize = 4;

/// 活跃：距今不超过这么多天（含正好等于，也含比现在还晚的时钟误差）。
const MAINTENANCE_ACTIVE_DAYS: i64 = 90;
/// 疑似停更：距今超过这么多天。放缓是两者之间（含正好等于这一天）。
const MAINTENANCE_STALE_DAYS: i64 = 365;
/// 一天的秒数。门槛用「天数 × 这个数」绑进 SQL，语句里不写 90 / 365。
const SECONDS_PER_DAY: i64 = 86400;

/// 已在 GitHub 上归档。NULL 当没归档，避免「还不知道」从三档里消失。
macro_rules! is_archived {
    () => {
        "IFNULL(r.archived, 0) = 1"
    };
}

/// 最近推送能解析成整数秒，并且距 `:now` 不超过活跃门槛。解析不了的不算。已归档的不算。
macro_rules! is_active {
    () => {
        concat!(
            "IFNULL(r.archived, 0) <> 1 AND ",
            "CAST(strftime('%s', r.pushed_at) AS INTEGER) IS NOT NULL AND ",
            "(CAST(strftime('%s', :now) AS INTEGER) - CAST(strftime('%s', r.pushed_at) AS INTEGER)) <= :active_secs"
        )
    };
}

/// 超过活跃门槛，并且不超过停更门槛。已归档的不算。
macro_rules! is_slow {
    () => {
        concat!(
            "IFNULL(r.archived, 0) <> 1 AND ",
            "CAST(strftime('%s', r.pushed_at) AS INTEGER) IS NOT NULL AND ",
            "(CAST(strftime('%s', :now) AS INTEGER) - CAST(strftime('%s', r.pushed_at) AS INTEGER)) > :active_secs AND ",
            "(CAST(strftime('%s', :now) AS INTEGER) - CAST(strftime('%s', r.pushed_at) AS INTEGER)) <= :stale_secs"
        )
    };
}

/// 超过停更门槛。没有推送时间、空白、解析不了的都不算。已归档的不算。
macro_rules! is_stale {
    () => {
        concat!(
            "IFNULL(r.archived, 0) <> 1 AND ",
            "CAST(strftime('%s', r.pushed_at) AS INTEGER) IS NOT NULL AND ",
            "(CAST(strftime('%s', :now) AS INTEGER) - CAST(strftime('%s', r.pushed_at) AS INTEGER)) > :stale_secs"
        )
    };
}

/// 计数和筛选共用这一份，避免两边门槛各写各的。
const IS_ACTIVE: &str = is_active!();
const IS_SLOW: &str = is_slow!();
const IS_STALE: &str = is_stale!();
const IS_ARCHIVED: &str = is_archived!();

const FILTER_WHERE: &str = concat!(
    r#"
r.sync_status = 'active'
AND (
  :scenario = ''
  OR EXISTS (
    SELECT 1 FROM entity_scenarios es_filter
    WHERE es_filter.entity_type = 'repository'
      AND es_filter.entity_id = r.id
      AND es_filter.scenario_id = :scenario
      AND es_filter.status <> 'rejected'
  )
)
AND (
  :reading = ''
  OR (:reading = 'unseen' AND IFNULL(a.read_status, 'unread') IN ('unread', 'later'))
  OR (:reading = 'want' AND IFNULL(a.read_status, 'unread') IN ('want_to_try', 'watching'))
  OR (:reading = 'tried' AND IFNULL(a.read_status, 'unread') IN ('tried', 'read'))
  OR (:reading = 'in_use' AND IFNULL(a.read_status, 'unread') = 'in_use')
  OR (:reading = 'dropped' AND IFNULL(a.read_status, 'unread') = 'deprecated')
)
AND (
  :card = 'all'
  OR (:card = 'done' AND TRIM(IFNULL(d.one_liner_zh, '')) <> '')
  OR (:card = 'pending' AND TRIM(IFNULL(d.one_liner_zh, '')) = '')
)
AND (
  :form = ''
  OR (
    CASE
      WHEN json_valid(d.card_json) THEN
        CASE
          WHEN json_type(d.card_json, '$.form') = 'text' THEN json_extract(d.card_json, '$.form')
        END
    END
  ) = :form
)
AND (
  :maintenance = ''
  OR (:maintenance = 'active' AND "#,
    is_active!(),
    r#")
  OR (:maintenance = 'slow' AND "#,
    is_slow!(),
    r#")
  OR (:maintenance = 'stale' AND "#,
    is_stale!(),
    r#")
  OR (:maintenance = 'archived' AND "#,
    is_archived!(),
    r#")
)
"#,
    "AND r.account_id=:account_id
    AND (:tag IS NULL OR (:connected AND EXISTS (
      SELECT 1 FROM repo_tags rt JOIN tags t ON t.id=rt.tag_id
      WHERE rt.repo_id=r.id AND t.id=:tag AND t.account_id=r.account_id
    ))) AND (:matches IS NULL OR r.id IN (SELECT value FROM json_each(:matches)))",
);

const JOINS: &str = "
FROM repositories r
LEFT JOIN annotations a ON a.repo_id = r.id
LEFT JOIN repo_ai_documents d ON d.repo_id = r.id
";

const ITEM_SELECT: &str = "
SELECT r.id, r.full_name, r.html_url, r.description, r.language, r.stars_count,
       r.starred_at, r.pushed_at, d.one_liner_zh, d.card_json, a.read_status,
       r.archived
";

/// 相关度排序要在内存里打分，多带摘要、关键词、话题。其它排序仍用 `ITEM_SELECT`。
/// `r.archived` 仍是第 12 列（下标 11），摘要从下标 12 开始。
const ITEM_SELECT_RANK: &str = "
SELECT r.id, r.full_name, r.html_url, r.description, r.language, r.stars_count,
       r.starred_at, r.pushed_at, d.one_liner_zh, d.card_json, a.read_status,
       r.archived, d.summary_zh, d.keywords_json, r.topics_json
";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFilters {
    #[serde(default)]
    pub tag: Option<String>,
    /// 同步重读时检查原选择是否仍匹配，不影响列表的排序、计数和分页。
    #[serde(default)]
    pub selected_id: Option<String>,
    #[serde(default)]
    pub scenario: Option<String>,
    #[serde(default)]
    pub reading: Option<String>,
    #[serde(default)]
    pub card_state: Option<String>,
    #[serde(default)]
    pub form: Option<String>,
    /// `active` / `slow` / `stale` / `archived`。空、缺省 = 不筛。
    #[serde(default)]
    pub maintenance: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub sort: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: String,
    pub full_name: String,
    pub html_url: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub stars_count: i64,
    pub starred_at: String,
    pub pushed_at: Option<String>,
    pub one_liner: Option<String>,
    /// 列表第三行。为 `None` 时仍序列化成 `null`。
    pub highlight: Option<String>,
    pub form: Option<String>,
    pub scenario_ids: Vec<String>,
    pub reading_status: String,
    pub reading_group: String,
    pub has_card: bool,
    pub confidence: Option<f64>,
    pub card_review: Option<String>,
    /// 命中原因。只有带关键词的相关度排序才填；其它情况是空数组，序列化成 `[]`。
    pub match_reasons: Vec<String>,
    /// 相关度总分。只有带关键词的相关度排序才是 `Some`；其它情况是 `None`，序列化成 `null`。
    pub match_score: Option<i64>,
    /// 匹配度档位 1–4。只有带关键词的相关度排序才是 `Some`；其它情况是 `None`，序列化成 `null`。
    pub match_stars: Option<u8>,
    /// GitHub 上已归档。只有库里的 `archived = 1` 才是 true；NULL 和 0 都是 false。
    pub archived: bool,
}

/// 状态组的键保持契约里的字面量。`in_use` 不能被 serde 写成 `inUse`。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadingCounts {
    pub unseen: i64,
    pub want: i64,
    pub tried: i64,
    #[serde(rename = "in_use")]
    pub in_use: i64,
    pub dropped: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardStateCounts {
    pub done: i64,
    pub pending: i64,
}

/// 维护状态四档的个数。已归档压过按推送时间算的三档。没有推送时间、也没归档的不计入任何一档。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceCounts {
    pub active: i64,
    pub slow: i64,
    pub stale: i64,
    pub archived: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCounts {
    pub tags: Vec<tags::TagFilterCount>,
    pub total: i64,
    pub scenarios: BTreeMap<String, i64>,
    pub reading: ReadingCounts,
    pub card_state: CardStateCounts,
    pub forms: BTreeMap<String, i64>,
    /// 按其他筛选算，不按维护状态本身算。
    pub maintenance: MaintenanceCounts,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retained_id: Option<String>,
    pub items: Vec<LibraryItem>,
    pub total_count: i64,
    pub counts: LibraryCounts,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCaptureSource {
    pub id: String,
    pub title: String,
    pub original_url: String,
    pub platform: String,
    pub created_at: String,
    pub user_note: String,
    pub kind: LibraryCaptureSourceKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryCaptureSourceKind {
    Recommendation,
    CaptureNote,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDetail {
    #[serde(flatten)]
    pub item: LibraryItem,
    pub what_it_is: Option<String>,
    pub capabilities: Vec<String>,
    pub problems_solved: Vec<String>,
    pub use_when: Vec<String>,
    pub not_for: Vec<String>,
    pub how_to_try: Option<String>,
    pub integrates_with: Vec<String>,
    pub alternatives_hint: Vec<String>,
    pub inspiration_for_fox: Option<String>,
    pub risks: Vec<String>,
    pub license: Option<String>,
    pub maturity: Option<String>,
    pub zh_friendly: Option<bool>,
    pub keywords: Vec<String>,
    pub topics: Vec<String>,
    pub forks_count: i64,
    pub readme_excerpt: Option<String>,
    pub github_starred: bool,
    pub retained_locally: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capture_sources: Vec<LibraryCaptureSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_capture_sources: Vec<LocalLibraryCaptureSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trial: Option<crate::storage::trial::Snapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayCounts {
    pub total: i64,
    pub unseen: i64,
    pub week_new: i64,
    pub cards_pending: i64,
    pub cards_suggested: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayView {
    pub picks: Vec<LibraryItem>,
    pub week_new: Vec<LibraryItem>,
    pub counts: TodayCounts,
    pub synced_at: Option<String>,
}

#[derive(Clone)]
struct Normalized {
    tag: Option<String>,
    connected: bool,
    scenario: String,
    reading: String,
    card: String,
    form: String,
    account: String,
    matches: Option<std::sync::Arc<String>>,
    proofs: std::sync::Arc<HashMap<String, search_lexicon::Proof>>,
    terms: Vec<String>,
    /// 有关键词且 sort = relevance：取出全部匹配后再打分、排序、分页。
    rank_by_relevance: bool,
    /// `active` / `slow` / `stale` / `archived`；空 = 不筛。
    maintenance: String,
    /// 调用方给的当前时间（RFC 3339）。门槛按它和 `pushed_at` 的整数秒差算。
    now: String,
    order_sql: &'static str,
    limit: i64,
    offset: i64,
}

#[derive(Clone)]
struct RawItem {
    id: String,
    full_name: String,
    html_url: String,
    description: Option<String>,
    language: Option<String>,
    stars_count: i64,
    starred_at: String,
    pushed_at: Option<String>,
    one_liner_zh: Option<String>,
    card_json: Option<String>,
    read_status: Option<String>,
    /// 只有 `repositories.archived = 1` 才是 true。
    archived: bool,
    /// 只有相关度查询会填。其它查询保持 `None`，不参与列表字段。
    summary_zh: Option<String>,
    keywords_json: Option<String>,
    topics_json: Option<String>,
}

struct Candidate {
    raw: RawItem,
    rank: i64,
    confidence: Option<f64>,
}

/// 没有标注行时按 `unread`。不认识的值也归到没看，避免一条坏数据弄丢整页。
pub fn reading_group_name(status: Option<&str>) -> &'static str {
    match status.unwrap_or("unread") {
        "unread" | "later" => "unseen",
        "want_to_try" | "watching" => "want",
        "tried" | "read" => "tried",
        "in_use" => "in_use",
        "deprecated" => "dropped",
        _ => "unseen",
    }
}

/// 一个状态组在库里对应哪些原始状态。
pub fn reading_statuses_for_group(group: &str) -> Result<&'static [&'static str], String> {
    match group {
        "unseen" => Ok(&["unread", "later"]),
        "want" => Ok(&["want_to_try", "watching"]),
        "tried" => Ok(&["tried", "read"]),
        "in_use" => Ok(&["in_use"]),
        "dropped" => Ok(&["deprecated"]),
        _ => Err("状态组无效".to_owned()),
    }
}

pub fn reading_status_to_store(group: &str) -> Result<&'static str, String> {
    match group {
        "unseen" => Ok("unread"),
        "want" => Ok("want_to_try"),
        "tried" => Ok("tried"),
        "in_use" => Ok("in_use"),
        "dropped" => Ok("deprecated"),
        _ => Err("状态组无效".to_owned()),
    }
}

pub fn list_library_view(path: &Path, filters: &LibraryFilters) -> Result<LibraryPage, String> {
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|_| "当前时间格式化失败".to_owned())?;
    list_library_view_at(path, filters, &now)
}

/// 和 `list_library_view` 一样，只是「现在」由调用方给。测试用它固定时间。
/// `now` 不是合法时间时返回「时间格式无效」（和今日视图同一套检查）。
pub fn list_library_view_at(
    path: &Path,
    filters: &LibraryFilters,
    now: &str,
) -> Result<LibraryPage, String> {
    let connection = open_read(path)?;
    let now_ok: i64 = connection
        .query_row(
            "SELECT CASE WHEN julianday(?1) IS NULL THEN 0 ELSE 1 END",
            params![now],
            |row| row.get(0),
        )
        .map_err(|error| format!("时间读取失败：{error}"))?;
    if now_ok == 0 {
        return Err("时间格式无效".to_owned());
    }
    let connection = connection
        .unchecked_transaction()
        .map_err(|_| "无法读取资料库快照")?;
    let mut normalized = normalize(filters, now)?;
    if let Some((account, connected)) = crate::local_captures::delivery::visible(&connection)? {
        normalized.account = account;
        normalized.connected = connected;
    }
    let total = connection
        .query_row(
            "SELECT COUNT(*) FROM repositories WHERE sync_status='active' AND account_id=?1",
            [&normalized.account],
            |r| r.get(0),
        )
        .map_err(|_| "无法统计收藏")?;
    if !normalized.terms.is_empty() {
        let hits = search_lexicon::candidates(&connection, &normalized.account, &normalized.terms)?;
        let ids = hits.iter().map(|row| &row.id).collect::<Vec<_>>();
        normalized.matches = Some(std::sync::Arc::new(
            serde_json::to_string(&ids).map_err(|_| "无法核对命中结果")?,
        ));
        normalized.proofs =
            std::sync::Arc::new(hits.into_iter().map(|r| (r.id, r.proof)).collect());
    }
    let total_count = scalar(
        &connection,
        &format!("SELECT COUNT(*) {JOINS} WHERE {FILTER_WHERE}"),
        &normalized,
        true,
    )?;
    let items = query_items(&connection, &normalized)?;
    let counts = LibraryCounts {
        tags: tags::tag_counts(&connection, &normalized)?,
        total,
        scenarios: scenario_counts(&connection, &normalized.cleared_scenario())?,
        reading: reading_counts(&connection, &normalized.cleared_reading())?,
        card_state: card_state_counts(&connection, &normalized.cleared_card())?,
        forms: form_counts(&connection, &normalized.cleared_form())?,
        maintenance: maintenance_counts(&connection, &normalized.cleared_maintenance())?,
    };
    // 详情也能读到已取消的收藏。原选择被挤出当前页时，必须按同一组条件核实。
    let mut retained_id = None;
    if let Some(id) = filters
        .selected_id
        .as_deref()
        .filter(|id| total_count > items.len() as i64 && !items.iter().any(|item| item.id == *id))
    {
        if matches_selection(&connection, &normalized, id)? {
            retained_id = Some(id.to_owned());
        }
    }
    Ok(LibraryPage {
        retained_id,
        items,
        total_count,
        counts,
    })
}

pub fn get_library_detail(path: &Path, id: &str) -> Result<LibraryDetail, String> {
    let db = open_read(path)?;
    let connection = db.unchecked_transaction().map_err(|_| "打开只读详情失败")?;
    let sql = "
SELECT r.id, r.full_name, r.html_url, r.description, r.language, r.stars_count,
       r.starred_at, r.pushed_at, d.one_liner_zh, d.card_json, a.read_status,
       r.archived,
       r.forks_count, d.keywords_json, r.topics_json, rd.raw_markdown,
       r.license_spdx, r.license_name, r.account_id, r.github_starred, r.retained_locally
FROM repositories r
LEFT JOIN annotations a ON a.repo_id = r.id
LEFT JOIN repo_ai_documents d ON d.repo_id = r.id
LEFT JOIN repo_readmes rd ON rd.repo_id = r.id
WHERE r.id = ?1
";
    let found = connection
        .query_row(sql, params![id], |row| {
            Ok((
                read_raw(row)?,
                row.get::<_, i64>(12)?,
                row.get::<_, Option<String>>(13)?,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, Option<String>>(15)?,
                row.get::<_, Option<String>>(16)?,
                row.get::<_, Option<String>>(17)?,
                row.get::<_, String>(18)?,
                row.get::<_, bool>(19)?,
                row.get::<_, bool>(20)?,
            ))
        })
        .optional()
        .map_err(|error| format!("仓库详情读取失败：{error}"))?;
    let Some((
        raw,
        forks_count,
        keywords_json,
        topics_json,
        readme,
        license_spdx,
        license_name,
        account,
        github_starred,
        retained_locally,
    )) = found
    else {
        return Err("找不到这个仓库".to_owned());
    };
    let Some((visible, connected)) = crate::local_captures::delivery::visible(&connection)? else {
        return Err("无法确认当前账号，请重新打开资料库。".into());
    };
    if visible != account {
        return Err("账号已变化，请重新打开资料库。".into());
    }
    let trial = crate::storage::trial::snapshot(&connection, &account, id, connected)?;
    let local_capture_sources = if connected {
        library_local_capture_sources(&connection, &account, id, &raw.full_name)?
    } else {
        vec![]
    };
    let scenario_ids = scenario_ids_for(&connection, &[raw.id.clone()])?;
    let topics = parse_string_list(topics_json);
    let mut item = into_item(raw, scenario_ids.get(id).cloned().unwrap_or_default());
    if item
        .form
        .as_deref()
        .map_or(true, crate::repo_facts::is_unspecific_form)
    {
        item.form =
            crate::repo_facts::infer_form(&topics, &item.full_name, item.description.as_deref())
                .map(str::to_owned);
    }
    // 列表结构不带整张卡。详情字段从同一行再取一次。
    let card = load_card(&connection, id)?;
    let capture_sources = library_capture_sources(&connection, &account, id, &item.full_name)?;
    Ok(LibraryDetail {
        item,
        what_it_is: card_string(&card, "what_it_is"),
        capabilities: capabilities_of(&card),
        problems_solved: string_array(&card, "problems_solved"),
        use_when: string_array(&card, "use_when"),
        not_for: string_array(&card, "not_for"),
        how_to_try: how_to_try_of(&card),
        integrates_with: string_array(&card, "integrates_with"),
        alternatives_hint: string_array(&card, "alternatives_hint"),
        inspiration_for_fox: card_string(&card, "inspiration_for_fox"),
        risks: string_array(&card, "risks"),
        license: detail_license(license_spdx, license_name, &card),
        maturity: card_string(&card, "maturity"),
        zh_friendly: card.get("zh_friendly").and_then(Value::as_bool),
        keywords: parse_string_list(keywords_json),
        topics,
        forks_count,
        readme_excerpt: readme.as_deref().and_then(readme_excerpt),
        github_starred,
        retained_locally,
        capture_sources,
        local_capture_sources,
        trial,
    })
}

fn library_capture_sources(
    connection: &Connection,
    account: &str,
    repo_id: &str,
    full_name: &str,
) -> Result<Vec<LibraryCaptureSource>, String> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'capture_source_links')", [], |row| row.get(0)
    ).map_err(|error| format!("收集来源读取失败：{error}"))?;
    if !exists {
        return Ok(Vec::new());
    }
    let escape = |url: &str| url.replace('!', "!!").replace('%', "!%").replace('_', "!_");
    let lower_name = full_name.to_ascii_lowercase();
    let base = format!("https://github.com/{lower_name}");
    let pattern = format!("{}/%", escape(&base));
    let raw_pattern = format!(
        "{}%",
        escape(&format!("https://raw.githubusercontent.com/{lower_name}/"))
    );
    // 同一链接可由不同时期的帖子提到。只使用这条帖子的旧关联，不能复用另一帖的目标行。
    let mut statement = connection.prepare(
        "SELECT DISTINCT i.id, i.title, i.original_url, COALESCE(s.platform, i.source_platform), i.created_at, i.user_note, 0
         FROM capture_source_links l JOIN inbox_items i ON i.id = l.source_id
         LEFT JOIN capture_sources s ON s.source_id = i.id
         LEFT JOIN (
             SELECT e.src_id, e.dst_id, proof.value AS url
             FROM kg_edges e, json_each(e.evidence_json) proof
             WHERE e.account_id=?1 AND e.src_type='inbox_item' AND e.relation='mentions'
               AND e.dst_type='repository' AND e.id LIKE 'sync-source:%'
         ) history ON history.src_id=l.source_id AND history.url=l.target_url
         LEFT JOIN inbox_items known ON known.account_id=?1 AND known.normalized_url=l.target_url
            AND NOT EXISTS (SELECT 1 FROM repository_renames h WHERE h.account_id=?1 AND 'https://github.com/'||lower(h.old_name)=l.target_url)
         WHERE i.account_id = ?1 AND l.needs_review=0
           -- 仓库首页也可作为原文。排除同一仓库、尚未绑定 ID 的自身链接及直收条目。
           AND (i.item_type<>'github_repository' OR (
             s.source_id IS NOT NULL AND i.repository_id IS NOT ?5
             AND i.normalized_url <> ?2 COLLATE NOCASE
             AND i.normalized_url <> l.target_url COLLATE NOCASE
           )) AND (
             COALESCE(l.repository_id,history.dst_id,known.repository_id) = ?5 OR
             (l.repository_id IS NULL AND known.repository_id IS NULL AND history.dst_id IS NULL AND
              (l.target_url = ?2 OR l.target_url LIKE ?3 ESCAPE '!' OR l.target_url LIKE ?4 ESCAPE '!'))
         )
         UNION
         SELECT i.id,i.title,i.original_url,COALESCE(s.platform,i.source_platform),i.created_at,i.user_note,i.item_type='github_repository'
         FROM inbox_items i LEFT JOIN capture_sources s ON s.source_id=i.id
         WHERE i.account_id=?1 AND i.repository_id=?5 AND (i.item_type<>'github_repository' OR trim(i.user_note)<>'')
         ORDER BY 5 DESC,1 ASC LIMIT 20"
    ).map_err(|error| format!("收集来源读取失败：{error}"))?;
    let rows = statement
        .query_map(
            params![account, base, pattern, raw_pattern, repo_id],
            |row| {
                Ok(LibraryCaptureSource {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    original_url: row.get(2)?,
                    platform: row.get(3)?,
                    created_at: row.get(4)?,
                    user_note: row.get(5)?,
                    kind: if row.get(6)? {
                        LibraryCaptureSourceKind::CaptureNote
                    } else {
                        LibraryCaptureSourceKind::Recommendation
                    },
                })
            },
        )
        .map_err(|error| format!("收集来源读取失败：{error}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("收集来源读取失败：{error}"))
}

pub fn set_library_reading(path: &Path, ids: &[String], group: &str) -> Result<usize, String> {
    let stored = reading_status_to_store(group.trim())?;
    if ids.len() > MAX_READING_BATCH {
        return Err("一次最多设置 200 个".to_owned());
    }
    let connection = open_write(path)?;
    // 先读后写：一开始就拿写锁，避免和后台整理同时提交时立刻报 database is locked。
    let tx =
        rusqlite::Transaction::new_unchecked(&connection, rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| format!("状态写入失败：{error}"))?;
    let mut seen = HashSet::new();
    let mut changed = 0usize;
    for id in ids {
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        let account: Option<String> = tx
            .query_row(
                "SELECT account_id FROM repositories WHERE id = ?1 AND sync_status = 'active'",
                params![id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| format!("仓库读取失败：{error}"))?;
        let Some(account) = account else {
            continue;
        };
        tx.execute(
            "INSERT INTO annotations(repo_id, account_id, read_status, updated_at)
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ','now'))
             ON CONFLICT(repo_id) DO UPDATE SET
               read_status = excluded.read_status,
               updated_at = excluded.updated_at",
            params![id, account, stored],
        )
        .map_err(|error| format!("阅读状态写入失败：{error}"))?;
        changed += 1;
    }
    tx.commit()
        .map_err(|error| format!("状态写入失败：{error}"))?;
    Ok(changed)
}

/// `now` 是调用方给的当前时间（RFC 3339）。近 7 天按这个时刻往前推，测试可以固定。
pub fn get_today_view(path: &Path, now: &str) -> Result<TodayView, String> {
    let connection = open_read(path)?;
    let now_ok: i64 = connection
        .query_row(
            "SELECT CASE WHEN julianday(?1) IS NULL THEN 0 ELSE 1 END",
            params![now],
            |row| row.get(0),
        )
        .map_err(|error| format!("时间读取失败：{error}"))?;
    if now_ok == 0 {
        return Err("时间格式无效".to_owned());
    }
    let picks = pick_items(&connection)?;
    let week_new = week_items(&connection, now)?;
    let counts = today_counts(&connection, now)?;
    let synced_at = connection
        .query_row("SELECT MAX(updated_at) FROM repositories", [], |row| {
            row.get(0)
        })
        .map_err(|error| format!("同步时间读取失败：{error}"))?;
    Ok(TodayView {
        picks,
        week_new,
        counts,
        synced_at,
    })
}

fn normalize(filters: &LibraryFilters, now: &str) -> Result<Normalized, String> {
    let scenario = filters.scenario.as_deref().unwrap_or("").trim().to_owned();
    let reading_raw = filters.reading.as_deref().unwrap_or("").trim();
    if !reading_raw.is_empty() && reading_statuses_for_group(reading_raw).is_err() {
        return Err("状态组筛选无效".to_owned());
    }
    let card = match filters.card_state.as_deref().unwrap_or("").trim() {
        "" | "done" => "done",
        "pending" => "pending",
        "all" => "all",
        _ => return Err("卡片状态筛选无效".to_owned()),
    };
    let maintenance = filters.maintenance.as_deref().unwrap_or("").trim();
    if !matches!(maintenance, "" | "active" | "slow" | "stale" | "archived") {
        return Err("维护状态筛选无效".to_owned());
    }
    let terms = keyword_terms(filters.keyword.as_deref().unwrap_or(""));
    let sort = filters.sort.as_deref().unwrap_or("").trim();
    // 相关度但没有关键词：当作按收藏时间，不报错。有关键词才在取出之后按分数排。
    let rank_by_relevance = sort == "relevance" && !terms.is_empty();
    let order_sql = match sort {
        "" | "starred" | "relevance" => "r.starred_at DESC, r.id ASC",
        "stars" => "r.stars_count DESC, r.id ASC",
        "updated" => {
            "CASE WHEN r.pushed_at IS NULL OR TRIM(r.pushed_at) = '' THEN 1 ELSE 0 END, r.pushed_at DESC, r.id ASC"
        }
        _ => return Err("排序方式无效".to_owned()),
    };
    Ok(Normalized {
        tag: filters.tag.clone(),
        connected: false,
        scenario,
        reading: reading_raw.to_owned(),
        card: card.to_owned(),
        form: filters.form.as_deref().unwrap_or("").trim().to_owned(),
        account: String::new(),
        matches: None,
        proofs: Default::default(),
        terms,
        rank_by_relevance,
        maintenance: maintenance.to_owned(),
        now: now.to_owned(),
        order_sql,
        limit: filters.limit.unwrap_or(80).clamp(1, 200),
        offset: filters.offset.unwrap_or(0).max(0),
    })
}

impl Normalized {
    fn cleared_scenario(&self) -> Self {
        let mut copy = self.clone();
        copy.scenario.clear();
        copy
    }

    fn cleared_reading(&self) -> Self {
        let mut copy = self.clone();
        copy.reading.clear();
        copy
    }

    fn cleared_card(&self) -> Self {
        let mut copy = self.clone();
        copy.card = "all".to_owned();
        copy
    }

    fn cleared_form(&self) -> Self {
        let mut copy = self.clone();
        copy.form.clear();
        copy
    }

    fn cleared_maintenance(&self) -> Self {
        let mut copy = self.clone();
        copy.maintenance.clear();
        copy
    }
}

#[cfg(test)]
fn escape_like(term: &str) -> String {
    let escaped = term
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// 一段只由已知任务词（小红书、封面、字幕……）连起来的中文，拆成这些词：「小红书封面」→「小红书」「封面」。
/// 拆不干净（夹着不认识的字）就原样不拆，免得把正常的词切碎。
fn split_known_words(term: &str) -> Vec<String> {
    let lower = term.to_lowercase();
    if search_lexicon::registered(&search_lexicon::fold(term))
        || lower.chars().count() < 4
        || !lower
            .chars()
            .any(|ch| ('\u{4e00}'..='\u{9fff}').contains(&ch))
    {
        return vec![term.to_owned()];
    }
    let mut words: Vec<&str> = crate::solve::BASE_LEXICON.to_vec();
    words.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    let mut rest = lower.as_str();
    let mut found: Vec<String> = Vec::new();
    'outer: while !rest.is_empty() {
        for word in &words {
            if rest.starts_with(word) {
                found.push((*word).to_owned());
                rest = &rest[word.len()..];
                continue 'outer;
            }
        }
        return vec![term.to_owned()];
    }
    if found.len() >= 2 {
        found
    } else {
        vec![term.to_owned()]
    }
}

/// 关键词 → 最多四个词项（空格分开的、或一段连着的已知任务词拆开的）。
pub(crate) fn keyword_terms(keyword: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for part in &search_lexicon::phrases(keyword) {
        for word in split_known_words(part) {
            if terms.len() == MAX_KEYWORD_TERMS {
                return terms;
            }
            terms.push(word);
        }
    }
    terms
}

/// 词项 → LIKE 模式；不足四个的补空串（空串 = 这一项不限制）。
#[cfg(test)]
fn patterns_for_terms(terms: &[String]) -> [String; MAX_KEYWORD_TERMS] {
    let mut patterns: [String; MAX_KEYWORD_TERMS] = Default::default();
    for (slot, term) in patterns.iter_mut().zip(terms.iter()) {
        *slot = escape_like(term);
    }
    patterns
}

/// 关键词 → 最多四个词项，每项一个 LIKE 模式；不足的补空串。
/// 正式查询走 `keyword_terms` + `patterns_for_terms`；这个包装只留给原有测试。
#[cfg(test)]
fn like_patterns(keyword: &str) -> [String; MAX_KEYWORD_TERMS] {
    patterns_for_terms(&keyword_terms(keyword))
}

const WEIGHT_NAME: i64 = 100;
const WEIGHT_ONE_LINER: i64 = 60;
const WEIGHT_SUMMARY: i64 = 45;
const WEIGHT_DESCRIPTION: i64 = 30;
const WEIGHT_TOPIC: i64 = 20;
const BONUS_WORD_START: i64 = 20;
const BONUS_EXACT_REPO: i64 = 30;

const REASON_NAME: &str = "项目名";
const REASON_ZH: &str = "中文说明";
const REASON_EN: &str = "英文简介";
const REASON_TOPIC: &str = "话题";

/// 一条资料参与打分的字段。话题和关键词是库里的 JSON 原文，解析失败当没有。
struct MatchInput<'a> {
    full_name: &'a str,
    one_liner_zh: &'a str,
    summary_zh: &'a str,
    description: &'a str,
    topics_json: &'a str,
    keywords_json: &'a str,
}

struct MatchScore {
    score: i64,
    reasons: Vec<String>,
    /// 1–4。由总分和实际参与打分的词项个数算出。
    stars: u8,
}

/// 按「每个词平均得多少分」落到 1–4 档。`term_count` 是非空词项个数，至少按 1。0 分也是 1 档。
fn match_stars(score: i64, term_count: usize) -> u8 {
    let n = i64::try_from(term_count.max(1)).unwrap_or(1);
    if score >= 100 * n {
        4
    } else if score >= 60 * n {
        3
    } else if score >= 30 * n {
        2
    } else {
        1
    }
}

struct FoldedChar {
    ch: char,
    /// 原字符展开成多个小写字符时，只有第一个能当命中起点。
    origin_start: bool,
    /// 命中起点的前一个原字符是字母或数字。字符串开头为 false。
    prev_is_alnum: bool,
}

fn fold_chars(text: &str) -> Vec<FoldedChar> {
    let mut folded = Vec::new();
    let mut prev_is_alnum = false;
    let mut at_start = true;
    for ch in text.chars() {
        let mut origin_start = true;
        for lower in ch.to_lowercase() {
            folded.push(FoldedChar {
                ch: lower,
                origin_start,
                prev_is_alnum: !at_start && prev_is_alnum,
            });
            origin_start = false;
        }
        prev_is_alnum = ch.is_alphanumeric();
        at_start = false;
    }
    folded
}

/// 词项在项目名里至少有一处落在词首：字符串开头，或前一个字符不是字母 / 数字。
fn name_has_boundary_hit(full_name: &str, term_lower: &str) -> bool {
    let term: Vec<char> = term_lower.chars().collect();
    if term.is_empty() {
        return false;
    }
    let folded = fold_chars(full_name);
    if term.len() > folded.len() {
        return false;
    }
    let last = folded.len() - term.len();
    for start in 0..=last {
        if !folded[start].origin_start {
            continue;
        }
        let matched = folded[start..start + term.len()]
            .iter()
            .zip(term.iter())
            .all(|(item, expected)| item.ch == *expected);
        if matched && !folded[start].prev_is_alnum {
            return true;
        }
    }
    false
}

/// `owner/repo` 取最后一个 `/` 后面的仓库名；没有 `/` 时整段就是仓库名。
fn repo_name_lower(full_name: &str) -> String {
    let name = full_name
        .rsplit_once('/')
        .map(|(_, name)| name)
        .unwrap_or(full_name);
    name.to_lowercase()
}

fn json_text_list(raw: &str) -> Vec<String> {
    let parsed = if raw.is_empty() {
        Vec::new()
    } else {
        parse_string_list(Some(raw.to_owned()))
    };
    parsed.into_iter().map(|text| text.to_lowercase()).collect()
}

fn text_has(haystack_lower: &str, term_lower: &str) -> bool {
    !term_lower.is_empty() && haystack_lower.contains(term_lower)
}

fn list_has(items: &[String], term_lower: &str) -> bool {
    !term_lower.is_empty() && items.iter().any(|item| item.contains(term_lower))
}

/// 纯函数：词项 + 这一条的字段 → 总分、命中原因和匹配度档位。不读数据库。
/// 一个词项只取命中字段里的最高权重，再按词首、仓库名整词加分。各词项相加。
/// 空词项不参与打分，也不计入档位用的词项个数。
fn score_keyword_match(terms: &[String], fields: MatchInput<'_>) -> MatchScore {
    let name_lower = fields.full_name.to_lowercase();
    let line_lower = fields.one_liner_zh.to_lowercase();
    let summary_lower = fields.summary_zh.to_lowercase();
    let description_lower = fields.description.to_lowercase();
    let topics = json_text_list(fields.topics_json);
    let keywords = json_text_list(fields.keywords_json);
    let repo_lower = repo_name_lower(fields.full_name);
    let mut hit_name = false;
    let mut hit_zh = false;
    let mut hit_en = false;
    let mut hit_topic = false;
    let mut total = 0i64;
    let mut term_count = 0usize;
    for term in terms {
        let term_lower = term.to_lowercase();
        if term_lower.is_empty() {
            continue;
        }
        term_count += 1;
        let name_hit = text_has(&name_lower, &term_lower);
        let exact_repo = repo_lower == term_lower;
        let mut best = 0i64;
        if name_hit || exact_repo {
            best = best.max(WEIGHT_NAME);
            hit_name = true;
        }
        if text_has(&line_lower, &term_lower) {
            best = best.max(WEIGHT_ONE_LINER);
            hit_zh = true;
        }
        if text_has(&summary_lower, &term_lower) {
            best = best.max(WEIGHT_SUMMARY);
            hit_zh = true;
        }
        if text_has(&description_lower, &term_lower) {
            best = best.max(WEIGHT_DESCRIPTION);
            hit_en = true;
        }
        if list_has(&topics, &term_lower) || list_has(&keywords, &term_lower) {
            best = best.max(WEIGHT_TOPIC);
            hit_topic = true;
        }
        if name_hit || exact_repo {
            if exact_repo || name_has_boundary_hit(fields.full_name, &term_lower) {
                best += BONUS_WORD_START;
            }
            if exact_repo {
                best += BONUS_EXACT_REPO;
            }
        }
        total += best;
    }
    let mut reasons = Vec::new();
    if hit_name {
        reasons.push(REASON_NAME.to_owned());
    }
    if hit_zh {
        reasons.push(REASON_ZH.to_owned());
    }
    if hit_en {
        reasons.push(REASON_EN.to_owned());
    }
    if hit_topic {
        reasons.push(REASON_TOPIC.to_owned());
    }
    MatchScore {
        score: total,
        reasons,
        stars: match_stars(total, term_count),
    }
}

fn open_read(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("数据库打开失败：{error}"))?;
    connection
        .busy_timeout(Duration::from_millis(5000))
        .map_err(|error| format!("数据库参数设置失败：{error}"))?;
    Ok(connection)
}

fn open_write(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path).map_err(|error| format!("数据库打开失败：{error}"))?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")
        .map_err(|error| format!("数据库参数设置失败：{error}"))?;
    Ok(connection)
}

macro_rules! filter_params {
    ($filters:expr $(, $key:literal => $value:expr)?) => {
        named_params! {
            $($key: $value,)?
            ":scenario": $filters.scenario,
            ":reading": $filters.reading,
            ":card": $filters.card,
            ":form": $filters.form,
            ":maintenance": $filters.maintenance,
            ":now": $filters.now,
            ":active_secs": MAINTENANCE_ACTIVE_DAYS * SECONDS_PER_DAY,
            ":stale_secs": MAINTENANCE_STALE_DAYS * SECONDS_PER_DAY,
            ":account_id": $filters.account,
            ":connected": $filters.connected,
            ":tag": $filters.tag,
            ":matches": $filters.matches.as_deref(),
        }
    };
}

mod tags;

fn matches_selection(
    connection: &Connection,
    filters: &Normalized,
    id: &str,
) -> Result<bool, String> {
    let sql =
        format!("SELECT EXISTS(SELECT 1 {JOINS} WHERE r.id = :selected_id AND {FILTER_WHERE})");
    connection
        .query_row(&sql, filter_params!(filters, ":selected_id" => id), |row| {
            row.get(0)
        })
        .map_err(|error| format!("选中项目查询失败：{error}"))
}

fn scalar(
    connection: &Connection,
    sql: &str,
    filters: &Normalized,
    with_filters: bool,
) -> Result<i64, String> {
    let value = if with_filters {
        connection.query_row(sql, filter_params!(filters), |row| row.get(0))
    } else {
        connection.query_row(sql, [], |row| row.get(0))
    };
    value.map_err(|error| format!("资料库计数失败：{error}"))
}

fn query_items(connection: &Connection, filters: &Normalized) -> Result<Vec<LibraryItem>, String> {
    if filters.rank_by_relevance {
        return query_items_by_relevance(connection, filters);
    }
    let sql = format!(
        "{ITEM_SELECT} {JOINS} WHERE {FILTER_WHERE} ORDER BY {} LIMIT :limit OFFSET :offset",
        filters.order_sql
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("资料库查询准备失败：{error}"))?;
    let rows = statement
        .query_map(
            named_params! {
                ":scenario": filters.scenario,
                ":reading": filters.reading,
                ":card": filters.card,
                ":form": filters.form,
                ":maintenance": filters.maintenance,
                ":now": filters.now,
                ":active_secs": MAINTENANCE_ACTIVE_DAYS * SECONDS_PER_DAY,
                ":stale_secs": MAINTENANCE_STALE_DAYS * SECONDS_PER_DAY,
                ":account_id": filters.account,
                ":connected": filters.connected,
                ":tag": filters.tag,
                ":matches": filters.matches.as_deref(),
                ":limit": filters.limit,
                ":offset": filters.offset,
            },
            read_raw,
        )
        .map_err(|error| format!("资料库查询失败：{error}"))?;
    let mut raws = Vec::new();
    for row in rows {
        raws.push(row.map_err(|error| format!("资料库行读取失败：{error}"))?);
    }
    let ids: Vec<String> = raws.iter().map(|row| row.id.clone()).collect();
    let scenarios = scenario_ids_for(connection, &ids)?;
    Ok(raws
        .into_iter()
        .map(|raw| {
            let id = raw.id.clone();
            let mut item = into_item(raw, scenarios.get(&id).cloned().unwrap_or_default());
            // 显式排序只沿用本次实际命中的扩展词，无需重新打分或调整位置。
            if let Some(reason) = filters.proofs.get(&id).and_then(|p| p.reason.as_ref()) {
                item.match_reasons.push(reason.clone());
            }
            item
        })
        .collect())
}

struct RankedRaw {
    expanded: usize,
    raw: RawItem,
    score: i64,
    reasons: Vec<String>,
    stars: u8,
}

fn match_input_of(raw: &RawItem) -> MatchInput<'_> {
    MatchInput {
        full_name: raw.full_name.as_str(),
        one_liner_zh: raw.one_liner_zh.as_deref().unwrap_or(""),
        summary_zh: raw.summary_zh.as_deref().unwrap_or(""),
        description: raw.description.as_deref().unwrap_or(""),
        topics_json: raw.topics_json.as_deref().unwrap_or(""),
        keywords_json: raw.keywords_json.as_deref().unwrap_or(""),
    }
}

/// 相关度：先取出全部匹配（不在 SQL 里分页），打分排序后再按 offset / limit 切。
fn query_items_by_relevance(
    connection: &Connection,
    filters: &Normalized,
) -> Result<Vec<LibraryItem>, String> {
    let sql = format!("{ITEM_SELECT_RANK} {JOINS} WHERE {FILTER_WHERE}");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("资料库查询准备失败：{error}"))?;
    let rows = statement
        .query_map(filter_params!(filters), read_ranked)
        .map_err(|error| format!("资料库查询失败：{error}"))?;
    let mut ranked = Vec::new();
    for row in rows {
        let raw = row.map_err(|error| format!("资料库行读取失败：{error}"))?;
        let mut scored = score_keyword_match(&filters.terms, match_input_of(&raw));
        let proof = filters.proofs.get(&raw.id).ok_or("缺少关键词匹配记录")?;
        if let Some(reason) = &proof.reason {
            scored.reasons = vec![reason.clone()];
            scored.stars = 1;
        }
        ranked.push(RankedRaw {
            expanded: proof.expanded,
            raw,
            score: scored.score,
            reasons: scored.reasons,
            stars: scored.stars,
        });
    }
    ranked.sort_by(|left, right| {
        left.expanded
            .cmp(&right.expanded)
            .then(right.score.cmp(&left.score))
            .then(right.raw.stars_count.cmp(&left.raw.stars_count))
            .then(right.raw.starred_at.cmp(&left.raw.starred_at))
            .then(left.raw.id.cmp(&right.raw.id))
    });
    let offset = usize::try_from(filters.offset).unwrap_or(usize::MAX);
    let limit = usize::try_from(filters.limit).unwrap_or(0);
    let page: Vec<RankedRaw> = ranked.into_iter().skip(offset).take(limit).collect();
    let ids: Vec<String> = page.iter().map(|row| row.raw.id.clone()).collect();
    let scenarios = scenario_ids_for(connection, &ids)?;
    Ok(page
        .into_iter()
        .map(|row| {
            let id = row.raw.id.clone();
            let mut item = into_item(row.raw, scenarios.get(&id).cloned().unwrap_or_default());
            item.match_score = Some(row.score);
            item.match_reasons = row.reasons;
            item.match_stars = Some(row.stars);
            item
        })
        .collect())
}

fn scenario_counts(
    connection: &Connection,
    filters: &Normalized,
) -> Result<BTreeMap<String, i64>, String> {
    let sql = format!(
        "SELECT s.id, COUNT(DISTINCT CASE WHEN {FILTER_WHERE} THEN r.id END)
         FROM scenarios s
         LEFT JOIN entity_scenarios es
           ON es.scenario_id = s.id
          AND es.entity_type = 'repository'
          AND es.status <> 'rejected'
         LEFT JOIN repositories r ON r.id = es.entity_id
         LEFT JOIN annotations a ON a.repo_id = r.id
         LEFT JOIN repo_ai_documents d ON d.repo_id = r.id
         WHERE s.archived = 0
         GROUP BY s.id"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("场景计数准备失败：{error}"))?;
    let rows = statement
        .query_map(filter_params!(filters), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("场景计数失败：{error}"))?;
    let mut counts = BTreeMap::new();
    for row in rows {
        let (id, count) = row.map_err(|error| format!("场景计数读取失败：{error}"))?;
        counts.insert(id, count);
    }
    Ok(counts)
}

fn reading_counts(connection: &Connection, filters: &Normalized) -> Result<ReadingCounts, String> {
    let sql = format!(
        "SELECT
            COALESCE(SUM(CASE WHEN IFNULL(a.read_status, 'unread') IN ('unread', 'later') THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN IFNULL(a.read_status, 'unread') IN ('want_to_try', 'watching') THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN IFNULL(a.read_status, 'unread') IN ('tried', 'read') THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN IFNULL(a.read_status, 'unread') = 'in_use' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN IFNULL(a.read_status, 'unread') = 'deprecated' THEN 1 ELSE 0 END), 0)
         {JOINS}
         WHERE {FILTER_WHERE}"
    );
    connection
        .query_row(&sql, filter_params!(filters), |row| {
            Ok(ReadingCounts {
                unseen: row.get(0)?,
                want: row.get(1)?,
                tried: row.get(2)?,
                in_use: row.get(3)?,
                dropped: row.get(4)?,
            })
        })
        .map_err(|error| format!("状态计数失败：{error}"))
}

fn card_state_counts(
    connection: &Connection,
    filters: &Normalized,
) -> Result<CardStateCounts, String> {
    let sql = format!(
        "SELECT
            COALESCE(SUM(CASE WHEN TRIM(IFNULL(d.one_liner_zh, '')) <> '' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN TRIM(IFNULL(d.one_liner_zh, '')) = '' THEN 1 ELSE 0 END), 0)
         {JOINS}
         WHERE {FILTER_WHERE}"
    );
    connection
        .query_row(&sql, filter_params!(filters), |row| {
            Ok(CardStateCounts {
                done: row.get(0)?,
                pending: row.get(1)?,
            })
        })
        .map_err(|error| format!("卡片计数失败：{error}"))
}

fn form_counts(
    connection: &Connection,
    filters: &Normalized,
) -> Result<BTreeMap<String, i64>, String> {
    let sql = format!(
        "SELECT form, COUNT(*)
         FROM (
            SELECT CASE
                WHEN json_valid(d.card_json) THEN
                    CASE
                        WHEN json_type(d.card_json, '$.form') = 'text'
                        THEN json_extract(d.card_json, '$.form')
                    END
            END AS form
            {JOINS}
            WHERE {FILTER_WHERE}
         )
         WHERE form IS NOT NULL AND form <> ''
         GROUP BY form"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("形态计数准备失败：{error}"))?;
    let rows = statement
        .query_map(filter_params!(filters), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("形态计数失败：{error}"))?;
    let mut counts = BTreeMap::new();
    for row in rows {
        let (form, count) = row.map_err(|error| format!("形态计数读取失败：{error}"))?;
        counts.insert(form, count);
    }
    Ok(counts)
}

fn maintenance_counts(
    connection: &Connection,
    filters: &Normalized,
) -> Result<MaintenanceCounts, String> {
    let sql = format!(
        "SELECT
            COALESCE(SUM(CASE WHEN {IS_ACTIVE} THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN {IS_SLOW} THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN {IS_STALE} THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN {IS_ARCHIVED} THEN 1 ELSE 0 END), 0)
         {JOINS}
         WHERE {FILTER_WHERE}"
    );
    connection
        .query_row(&sql, filter_params!(filters), |row| {
            Ok(MaintenanceCounts {
                active: row.get(0)?,
                slow: row.get(1)?,
                stale: row.get(2)?,
                archived: row.get(3)?,
            })
        })
        .map_err(|error| format!("维护状态计数失败：{error}"))
}

fn scenario_ids_for(
    connection: &Connection,
    ids: &[String],
) -> Result<HashMap<String, Vec<String>>, String> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let placeholders = std::iter::repeat("?")
        .take(ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "SELECT es.entity_id, es.scenario_id
         FROM entity_scenarios es
         JOIN scenarios s ON s.id = es.scenario_id
         WHERE es.entity_type = 'repository'
           AND es.status <> 'rejected'
           AND es.entity_id IN ({placeholders})
         ORDER BY s.sort_order ASC, s.id ASC"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("场景读取准备失败：{error}"))?;
    let rows = statement
        .query_map(params_from_iter(ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| format!("场景读取失败：{error}"))?;
    for row in rows {
        let (repo_id, scenario_id) = row.map_err(|error| format!("场景行读取失败：{error}"))?;
        map.entry(repo_id).or_default().push(scenario_id);
    }
    Ok(map)
}

fn read_raw(row: &Row<'_>) -> rusqlite::Result<RawItem> {
    Ok(RawItem {
        id: row.get(0)?,
        full_name: row.get(1)?,
        html_url: row.get(2)?,
        description: row.get(3)?,
        language: row.get(4)?,
        stars_count: row.get(5)?,
        starred_at: row.get(6)?,
        pushed_at: blank_to_none(row.get(7)?),
        one_liner_zh: row.get(8)?,
        card_json: row.get(9)?,
        read_status: row.get(10)?,
        archived: row.get::<_, Option<i64>>(11)?.unwrap_or(0) == 1,
        summary_zh: None,
        keywords_json: None,
        topics_json: None,
    })
}

fn read_ranked(row: &Row<'_>) -> rusqlite::Result<RawItem> {
    let mut raw = read_raw(row)?;
    raw.summary_zh = row.get(12)?;
    raw.keywords_json = row.get(13)?;
    raw.topics_json = row.get(14)?;
    Ok(raw)
}

fn into_item(raw: RawItem, scenario_ids: Vec<String>) -> LibraryItem {
    let raw_card = parse_card_value(raw.card_json.as_deref());
    let stored = nonempty_spaces(raw.one_liner_zh);
    let has_card = stored.is_some();
    let one_liner = crate::card_view::display_one_liner(stored.as_deref(), &raw_card);
    let card = sanitized_card(raw_card);
    let reading_status = raw.read_status.unwrap_or_else(|| "unread".to_owned());
    LibraryItem {
        id: raw.id,
        full_name: raw.full_name,
        html_url: raw.html_url,
        description: raw.description,
        language: raw.language,
        stars_count: raw.stars_count,
        starred_at: raw.starred_at,
        pushed_at: raw.pushed_at,
        form: card_string(&card, "form"),
        scenario_ids,
        reading_group: reading_group_name(Some(reading_status.as_str())).to_owned(),
        reading_status,
        one_liner,
        highlight: highlight_of(&card),
        has_card,
        confidence: card_number(&card, "confidence"),
        card_review: card_review(has_card, &card),
        match_reasons: Vec::new(),
        match_score: None,
        match_stars: None,
        archived: raw.archived,
    }
}

fn load_card(connection: &Connection, id: &str) -> Result<Value, String> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT card_json FROM repo_ai_documents WHERE repo_id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("理解卡读取失败：{error}"))?
        .flatten();
    Ok(parse_card(raw.as_deref()))
}

fn pick_items(connection: &Connection) -> Result<Vec<LibraryItem>, String> {
    let sql = format!(
        "{ITEM_SELECT} {JOINS}
         WHERE r.sync_status = 'active'
           AND TRIM(IFNULL(d.one_liner_zh, '')) <> ''
           AND IFNULL(a.read_status, 'unread') IN ('unread', 'later')"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("今日挑选准备失败：{error}"))?;
    let rows = statement
        .query_map([], read_raw)
        .map_err(|error| format!("今日挑选失败：{error}"))?;
    let ranks = core_ranks(connection)?;
    let mut candidates = Vec::new();
    for row in rows {
        let raw = row.map_err(|error| format!("今日挑选行读取失败：{error}"))?;
        let card = parse_card(raw.card_json.as_deref());
        let rank = ranks.get(&raw.id).copied().unwrap_or(NON_CORE_RANK);
        candidates.push(Candidate {
            confidence: card_number(&card, "confidence"),
            rank,
            raw,
        });
    }
    candidates.sort_by(|left, right| {
        left.rank
            .cmp(&right.rank)
            .then(cmp_confidence_desc(left.confidence, right.confidence))
            .then(right.raw.starred_at.cmp(&left.raw.starred_at))
            .then(left.raw.id.cmp(&right.raw.id))
    });
    let indexes = select_pick_indexes(&candidates);
    let chosen: Vec<RawItem> = indexes
        .into_iter()
        .map(|index| candidates[index].raw.clone())
        .collect();
    items_from_raws(connection, chosen)
}

fn select_pick_indexes(items: &[Candidate]) -> Vec<usize> {
    let mut chosen = Vec::new();
    let mut seen = HashSet::new();
    for (index, item) in items.iter().enumerate() {
        if chosen.len() == PICK_LIMIT {
            break;
        }
        if seen.insert(item.rank) {
            chosen.push(index);
        }
    }
    if chosen.len() < PICK_LIMIT {
        for index in 0..items.len() {
            if chosen.len() == PICK_LIMIT {
                break;
            }
            if !chosen.contains(&index) {
                chosen.push(index);
            }
        }
    }
    chosen.sort_unstable();
    chosen
}

fn cmp_confidence_desc(left: Option<f64>, right: Option<f64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => right.partial_cmp(&left).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn core_ranks(connection: &Connection) -> Result<HashMap<String, i64>, String> {
    let mut statement = connection
        .prepare(
            "SELECT es.entity_id, MIN(s.sort_order)
             FROM entity_scenarios es
             JOIN scenarios s ON s.id = es.scenario_id
             WHERE es.entity_type = 'repository'
               AND es.status <> 'rejected'
               AND s.sort_order <= ?1
             GROUP BY es.entity_id",
        )
        .map_err(|error| format!("场景排名准备失败：{error}"))?;
    let rows = statement
        .query_map(params![CORE_SORT_MAX], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|error| format!("场景排名失败：{error}"))?;
    let mut ranks = HashMap::new();
    for row in rows {
        let (id, rank) = row.map_err(|error| format!("场景排名读取失败：{error}"))?;
        ranks.insert(id, rank);
    }
    Ok(ranks)
}

fn week_items(connection: &Connection, now: &str) -> Result<Vec<LibraryItem>, String> {
    let sql = format!(
        "{ITEM_SELECT} {JOINS}
         WHERE r.sync_status = 'active'
           AND julianday(r.starred_at) >= julianday(?1) - 7
         ORDER BY r.starred_at DESC, r.id ASC
         LIMIT {WEEK_LIMIT}"
    );
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| format!("本周新收藏准备失败：{error}"))?;
    let rows = statement
        .query_map(params![now], read_raw)
        .map_err(|error| format!("本周新收藏失败：{error}"))?;
    let mut raws = Vec::new();
    for row in rows {
        raws.push(row.map_err(|error| format!("本周新收藏行读取失败：{error}"))?);
    }
    items_from_raws(connection, raws)
}

fn items_from_raws(
    connection: &Connection,
    raws: Vec<RawItem>,
) -> Result<Vec<LibraryItem>, String> {
    let ids: Vec<String> = raws.iter().map(|row| row.id.clone()).collect();
    let scenarios = scenario_ids_for(connection, &ids)?;
    Ok(raws
        .into_iter()
        .map(|raw| {
            let id = raw.id.clone();
            into_item(raw, scenarios.get(&id).cloned().unwrap_or_default())
        })
        .collect())
}

fn today_counts(connection: &Connection, now: &str) -> Result<TodayCounts, String> {
    connection
        .query_row(
            "SELECT
                (SELECT COUNT(*) FROM repositories WHERE sync_status = 'active'),
                (SELECT COUNT(*)
                   FROM repositories r
                   LEFT JOIN annotations a ON a.repo_id = r.id
                  WHERE r.sync_status = 'active'
                    AND IFNULL(a.read_status, 'unread') IN ('unread', 'later')),
                (SELECT COUNT(*)
                   FROM repositories
                  WHERE sync_status = 'active'
                    AND julianday(starred_at) >= julianday(?1) - 7),
                (SELECT COUNT(*)
                   FROM repositories r
                   LEFT JOIN repo_ai_documents d ON d.repo_id = r.id
                  WHERE r.sync_status = 'active'
                    AND TRIM(IFNULL(d.one_liner_zh, '')) = ''),
                (SELECT COUNT(*)
                   FROM repositories r
                   LEFT JOIN repo_ai_documents d ON d.repo_id = r.id
                  WHERE r.sync_status = 'active'
                    AND TRIM(IFNULL(d.one_liner_zh, '')) <> ''
                    AND IFNULL(
                          CASE
                            WHEN json_valid(d.card_json) THEN json_extract(d.card_json, '$.review_status')
                          END,
                          ''
                        ) <> 'confirmed')",
            params![now],
            |row| {
                Ok(TodayCounts {
                    total: row.get(0)?,
                    unseen: row.get(1)?,
                    week_new: row.get(2)?,
                    cards_pending: row.get(3)?,
                    cards_suggested: row.get(4)?,
                })
            },
        )
        .map_err(|error| format!("今日计数失败：{error}"))
}

fn parse_card(raw: Option<&str>) -> Value {
    sanitized_card(parse_card_value(raw))
}

fn parse_card_value(raw: Option<&str>) -> Value {
    let Some(raw) = raw.map(str::trim).filter(|text| !text.is_empty()) else {
        return Value::Null;
    };
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

fn sanitized_card(value: Value) -> Value {
    match crate::card_view::sanitize(&value) {
        std::borrow::Cow::Borrowed(_) => value,
        std::borrow::Cow::Owned(clean) => clean,
    }
}

/// 已声明的 SPDX（含 NOASSERTION / Other）优先于 AI 卡。
/// 两列都是 NULL：还没同步。GitHub 返回 null 时同步也会写成 NULL，和「还没同步」相同，这时落到 AI 卡，没有就是 None。
/// 列里已经有空白标识时，视为明确未声明，返回「未声明」，不再退回 AI 卡。
fn detail_license(spdx: Option<String>, name: Option<String>, card: &Value) -> Option<String> {
    let label = crate::repo_facts::license_label(spdx.as_deref(), name.as_deref());
    if label.declared {
        return Some(label.text);
    }
    if spdx.is_none() && name.is_none() {
        return card_string(card, "license");
    }
    Some(label.text)
}

fn card_string(card: &Value, key: &str) -> Option<String> {
    let text = card.get(key)?.as_str()?.trim_matches(' ');
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

fn card_number(card: &Value, key: &str) -> Option<f64> {
    let number = card.get(key)?.as_f64()?;
    if number.is_finite() {
        Some(number)
    } else {
        None
    }
}

fn card_review(has_card: bool, card: &Value) -> Option<String> {
    if !has_card {
        return None;
    }
    match card.get("review_status").and_then(Value::as_str) {
        Some("confirmed") => Some("confirmed".to_owned()),
        Some("suggested") => Some("suggested".to_owned()),
        _ => None,
    }
}

/// 先取第一条非空的「解决的问题」，没有再取第一条能力名。不和一句话比较。
fn highlight_of(card: &Value) -> Option<String> {
    string_array(card, "problems_solved")
        .into_iter()
        .next()
        .or_else(|| capabilities_of(card).into_iter().next())
}

fn string_array(card: &Value, key: &str) -> Vec<String> {
    let Some(items) = card.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let text = item.as_str()?.trim_matches(' ');
            if text.is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        })
        .collect()
}

fn capabilities_of(card: &Value) -> Vec<String> {
    let Some(items) = card.get("capabilities").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            if let Some(text) = item.as_str() {
                let text = text.trim_matches(' ');
                return if text.is_empty() {
                    None
                } else {
                    Some(text.to_owned())
                };
            }
            let text = item.get("name_zh")?.as_str()?.trim_matches(' ');
            if text.is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        })
        .collect()
}

/// 字符串就用字符串。数组时把里面的字符串用换行接起来，类型不对就当没有。
fn how_to_try_of(card: &Value) -> Option<String> {
    let raw = card.get("how_to_try")?;
    if let Some(text) = raw.as_str() {
        let text = text.trim_matches(' ');
        return if text.is_empty() {
            None
        } else {
            Some(text.to_owned())
        };
    }
    let items = raw.as_array()?;
    let parts: Vec<String> = items
        .iter()
        .filter_map(|item| {
            let text = item.as_str()?.trim_matches(' ');
            if text.is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n"))
    }
}

fn parse_string_list(raw: Option<String>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(raw.trim()) else {
        return Vec::new();
    };
    string_array_value(&value)
}

fn string_array_value(value: &Value) -> Vec<String> {
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let text = item.as_str()?.trim_matches(' ');
            if text.is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        })
        .collect()
}

fn nonempty_spaces(value: Option<String>) -> Option<String> {
    let text = value?;
    let trimmed = text.trim_matches(' ');
    if trimmed.is_empty() {
        None
    } else if trimmed.len() == text.len() {
        Some(text)
    } else {
        Some(trimmed.to_owned())
    }
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn readme_excerpt(raw: &str) -> Option<String> {
    let without_comments = strip_html_comments(raw);
    let mut kept = Vec::new();
    for line in without_comments.lines() {
        if is_image_line(line) {
            continue;
        }
        kept.push(line);
    }
    let joined = kept.join("\n");
    let trimmed = joined.trim();
    if trimmed.is_empty() {
        return None;
    }
    let excerpt: String = trimmed.chars().take(README_EXCERPT_CHARS).collect();
    if excerpt.is_empty() {
        None
    } else {
        Some(excerpt)
    }
}

fn strip_html_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        if index + 3 < bytes.len()
            && bytes[index] == b'<'
            && bytes[index + 1] == b'!'
            && bytes[index + 2] == b'-'
            && bytes[index + 3] == b'-'
        {
            index += 4;
            let mut closed = false;
            while index + 2 < bytes.len() {
                if bytes[index] == b'-' && bytes[index + 1] == b'-' && bytes[index + 2] == b'>' {
                    index += 3;
                    closed = true;
                    break;
                }
                index += 1;
            }
            if !closed {
                break;
            }
            continue;
        }
        let Some(ch) = input[index..].chars().next() else {
            break;
        };
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

fn is_image_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if is_markdown_image_line(trimmed) {
        return true;
    }
    if !trimmed.to_ascii_lowercase().contains("<img") {
        return false;
    }
    strip_html_tags(trimmed).trim().is_empty()
}

fn is_markdown_image_line(trimmed: &str) -> bool {
    let mut rest = trimmed;
    let mut saw = false;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return saw;
        }
        if !rest.starts_with("![") {
            return false;
        }
        let Some(alt_end) = rest[2..].find("](") else {
            return false;
        };
        let after_alt = &rest[2 + alt_end + 2..];
        let Some(end) = after_alt.find(')') else {
            return false;
        };
        saw = true;
        rest = &after_alt[end + 1..];
    }
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in input.chars() {
        if ch == '<' {
            in_tag = true;
            continue;
        }
        if in_tag {
            if ch == '>' {
                in_tag = false;
            }
            continue;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    mod repository_sources;
    mod tags;

    use super::*;
    use crate::db::migrations::migrate_database;
    use rusqlite::Connection;
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    struct Lab {
        path: PathBuf,
    }

    impl Lab {
        fn new(label: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let n = NEXT.fetch_add(1, AtomicOrdering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("系统时间应可用")
                .as_nanos();
            let path =
                std::env::temp_dir().join(format!("fsl-libview-{label}-{nanos}-{n}.sqlite3"));
            migrate_database(&path).expect("测试库应能迁移");
            let conn = Connection::open(&path).expect("应能打开测试库");
            conn.execute(
                "INSERT INTO github_accounts(id, login, token_ref) VALUES ('acct', 'fox', 'test')",
                [],
            )
            .expect("应能写入账号");
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            drop(conn);
            Self { path }
        }

        fn with<T>(&self, body: impl FnOnce(&mut Connection) -> T) -> T {
            let mut conn = Connection::open(&self.path).expect("应能打开测试库");
            conn.execute_batch("PRAGMA foreign_keys = ON;")
                .expect("应能打开外键");
            let value = body(&mut conn);
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
                .expect("应能检查点");
            value
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = fs::remove_file(format!("{}{suffix}", self.path.display()));
            }
        }
    }

    struct Repo {
        id: String,
        full_name: String,
        description: Option<String>,
        language: Option<String>,
        topics_json: String,
        stars: i64,
        forks: i64,
        starred_at: String,
        pushed_at: Option<String>,
        sync_status: String,
        updated_at: String,
        write_doc: bool,
        one_liner: Option<String>,
        summary: String,
        keywords_json: String,
        card_json: Option<String>,
        reading: Option<String>,
        note: String,
        rating: Option<i64>,
    }

    impl Repo {
        fn new(id: &str) -> Self {
            Self {
                id: id.to_owned(),
                full_name: format!("o/{id}"),
                description: None,
                language: None,
                topics_json: "[]".to_owned(),
                stars: 1,
                forks: 0,
                starred_at: "2026-10-01T00:00:00Z".to_owned(),
                pushed_at: None,
                sync_status: "active".to_owned(),
                updated_at: "2026-10-01T00:00:00Z".to_owned(),
                write_doc: true,
                one_liner: Some(format!("{id} 的一句话")),
                summary: "摘要".to_owned(),
                keywords_json: "[]".to_owned(),
                card_json: Some(
                    r#"{"form":"library","confidence":0.5,"review_status":"suggested"}"#.to_owned(),
                ),
                reading: None,
                note: String::new(),
                rating: None,
            }
        }

        fn save(&self, conn: &Connection) {
            conn.execute(
                "INSERT INTO repositories(
                    id, account_id, owner, name, full_name, description, language, topics_json,
                    html_url, stars_count, forks_count, starred_at, pushed_at, sync_status, updated_at
                 ) VALUES (?1, 'acct', 'o', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    self.id,
                    self.full_name,
                    self.description,
                    self.language,
                    self.topics_json,
                    format!("https://github.com/{}", self.full_name),
                    self.stars,
                    self.forks,
                    self.starred_at,
                    self.pushed_at,
                    self.sync_status,
                    self.updated_at,
                ],
            )
            .expect("应能写入仓库");
            if self.write_doc {
                conn.execute(
                    "INSERT INTO repo_ai_documents(
                        repo_id, summary_zh, keywords_json, suggested_tags_json, model,
                        prompt_version, source_hash, generated_at, one_liner_zh, card_json
                     ) VALUES (?1, ?2, ?3, '[]', 'test', 'v1', 'h', '2026-01-01T00:00:00Z', ?4, ?5)",
                    params![
                        self.id,
                        self.summary,
                        self.keywords_json,
                        self.one_liner.clone().unwrap_or_default(),
                        self.card_json,
                    ],
                )
                .expect("应能写入理解卡");
            }
            if self.reading.is_some() || !self.note.is_empty() || self.rating.is_some() {
                conn.execute(
                    "INSERT INTO annotations(repo_id, account_id, note_md, rating, read_status)
                     VALUES (?1, 'acct', ?2, ?3, ?4)",
                    params![
                        self.id,
                        self.note,
                        self.rating,
                        self.reading.clone().unwrap_or_else(|| "unread".to_owned()),
                    ],
                )
                .expect("应能写入标注");
            }
        }
    }

    fn scenario(conn: &Connection, id: &str, slug: &str, name: &str, sort: i64, archived: i64) {
        conn.execute(
            "INSERT INTO scenarios(id, account_id, slug, name_zh, sort_order, archived)
             VALUES (?1, 'acct', ?2, ?3, ?4, ?5)",
            params![id, slug, name, sort, archived],
        )
        .expect("应能写入场景");
    }

    fn link(conn: &Connection, repo: &str, scenario_id: &str, status: &str) {
        conn.execute(
            "INSERT INTO entity_scenarios(account_id, entity_type, entity_id, scenario_id, origin, status)
             VALUES ('acct', 'repository', ?1, ?2, 'rule', ?3)",
            params![repo, scenario_id, status],
        )
        .expect("应能写入归类");
    }

    fn readme(conn: &Connection, repo: &str, markdown: &str) {
        conn.execute(
            "INSERT INTO repo_readmes(repo_id, raw_markdown, content_hash, source_path, fetched_at)
             VALUES (?1, ?2, 'h', 'README.md', '2026-01-01T00:00:00Z')",
            params![repo, markdown],
        )
        .expect("应能写入 README");
    }

    fn page_ids(path: &Path, filters: LibraryFilters) -> Vec<String> {
        list_library_view(path, &filters)
            .expect("资料库查询应成功")
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    fn object_keys(value: &Value) -> BTreeSet<String> {
        value
            .as_object()
            .expect("应为对象")
            .keys()
            .cloned()
            .collect()
    }

    #[test]
    fn detail_includes_distinct_account_scoped_capture_sources() {
        let lab = Lab::new("capture-sources");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.full_name = "Acme/my_repo".to_owned();
            repo.save(conn);
            conn.execute("INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title, item_type, source_platform, created_at) VALUES ('post', 'acct', 'https://x.com/a/status/1', 'https://x.com/a/status/1', '原帖', 'webpage', 'x', '2026-01-01')", []).unwrap();
            conn.execute("INSERT INTO capture_sources(source_id, platform) VALUES ('post', 'x')", []).unwrap();
            for target in ["https://github.com/acme/my_repo", "https://github.com/acme/my_repo/blob/main/a/SKILL.md", "https://github.com/acme/myXrepo/blob/main/SKILL.md"] {
                conn.execute("INSERT INTO capture_source_links(source_id, target_url) VALUES ('post', ?1)", [target]).unwrap();
            }
            conn.execute("INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title, item_type, source_platform, created_at) VALUES ('unrelated', 'acct', 'https://x.com/a/status/2', 'https://x.com/a/status/2', '其他', 'webpage', 'x', '2026-01-02')", []).unwrap();
            conn.execute("INSERT INTO capture_source_links(source_id, target_url) VALUES ('unrelated', 'https://github.com/acme/myXrepo/blob/main/SKILL.md')", []).unwrap();
        });
        let detail = get_library_detail(&lab.path, "repo").unwrap();
        assert_eq!(detail.capture_sources.len(), 1);
        assert_eq!(detail.capture_sources[0].id, "post");
        assert_eq!(detail.capture_sources[0].title, "原帖");
        assert_eq!(detail.capture_sources[0].platform, "x");
        assert_eq!(
            detail.capture_sources[0].kind,
            LibraryCaptureSourceKind::Recommendation
        );
        assert_eq!(
            serde_json::to_value(&detail).unwrap()["captureSources"][0]["originalUrl"],
            "https://x.com/a/status/1"
        );
        lab.with(|conn| {
            conn.execute_batch("DROP TABLE capture_source_links;")
                .unwrap()
        });
        assert!(get_library_detail(&lab.path, "repo")
            .unwrap()
            .capture_sources
            .is_empty());
    }

    #[test]
    fn detail_distinguishes_capture_notes_and_excludes_unannotated_repository_sources() {
        let lab = Lab::new("capture-source-kinds");
        lab.with(|conn| {
            Repo::new("repo").save(conn);
            let mut renamed = Repo::new("renamed");
            renamed.full_name = "old/empty".to_owned();
            renamed.save(conn);
            for (id, url, note) in [
                ("empty", "https://github.com/old/empty", ""),
                ("spaces", "https://github.com/old/spaces", "   "),
                ("noted", "https://github.com/old/noted", "留存时写的备注"),
            ] {
                conn.execute(
                    "INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title,
                                             item_type, repository_id, user_note)
                     VALUES (?1, 'acct', ?2, ?2, ?1, 'github_repository', 'repo', ?3)",
                    params![id, url, note],
                ).unwrap();
            }
            conn.execute_batch(
                "INSERT INTO inbox_items(id, account_id, original_url, normalized_url, title, item_type)
                 VALUES ('post', 'acct', 'https://x.com/a/status/1', 'https://x.com/a/status/1', '推荐帖', 'webpage');
                 INSERT INTO capture_source_links(source_id, target_url)
                 VALUES ('post', 'https://github.com/old/empty'), ('empty', 'https://github.com/old/empty');",
            ).unwrap();
        });

        let detail = get_library_detail(&lab.path, "repo").unwrap();
        assert_eq!(detail.capture_sources.len(), 2);
        let sources: BTreeMap<_, _> = detail
            .capture_sources
            .iter()
            .map(|source| (source.id.as_str(), (source.kind, source.user_note.as_str())))
            .collect();
        assert_eq!(
            sources["post"],
            (LibraryCaptureSourceKind::Recommendation, "")
        );
        assert_eq!(
            sources["noted"],
            (LibraryCaptureSourceKind::CaptureNote, "留存时写的备注")
        );
        let serialized = serde_json::to_value(detail).unwrap();
        let kinds: BTreeSet<_> = serialized["captureSources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|source| source["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, BTreeSet::from(["capture_note", "recommendation"]));
        assert!(get_library_detail(&lab.path, "renamed")
            .unwrap()
            .capture_sources
            .is_empty());
    }

    #[test]
    fn reading_group_maps_every_raw_status_and_missing_annotation() {
        assert_eq!(reading_group_name(None), "unseen");
        assert_eq!(reading_group_name(Some("unread")), "unseen");
        assert_eq!(reading_group_name(Some("later")), "unseen");
        assert_eq!(reading_group_name(Some("want_to_try")), "want");
        assert_eq!(reading_group_name(Some("watching")), "want");
        assert_eq!(reading_group_name(Some("tried")), "tried");
        assert_eq!(reading_group_name(Some("read")), "tried");
        assert_eq!(reading_group_name(Some("in_use")), "in_use");
        assert_eq!(reading_group_name(Some("deprecated")), "dropped");
        assert_eq!(
            reading_statuses_for_group("unseen").unwrap(),
            &["unread", "later"][..]
        );
        assert_eq!(
            reading_statuses_for_group("want").unwrap(),
            &["want_to_try", "watching"][..]
        );
        assert_eq!(
            reading_statuses_for_group("tried").unwrap(),
            &["tried", "read"][..]
        );
        assert_eq!(
            reading_statuses_for_group("in_use").unwrap(),
            &["in_use"][..]
        );
        assert_eq!(
            reading_statuses_for_group("dropped").unwrap(),
            &["deprecated"][..]
        );
        assert!(reading_statuses_for_group("nope").is_err());

        let lab = Lab::new("groups");
        let rows = [
            ("unread", Some("unread"), "unseen"),
            ("later", Some("later"), "unseen"),
            ("want_to_try", Some("want_to_try"), "want"),
            ("watching", Some("watching"), "want"),
            ("tried", Some("tried"), "tried"),
            ("read", Some("read"), "tried"),
            ("in_use", Some("in_use"), "in_use"),
            ("deprecated", Some("deprecated"), "dropped"),
            ("missing", None, "unseen"),
        ];
        lab.with(|conn| {
            for (id, status, _) in rows {
                let mut repo = Repo::new(id);
                repo.reading = status.map(str::to_owned);
                repo.save(conn);
            }
        });
        let mut filters = LibraryFilters::default();
        filters.card_state = Some("all".to_owned());
        filters.limit = Some(20);
        let page = list_library_view(&lab.path, &filters).unwrap();
        assert_eq!(page.items.len(), rows.len());
        for (id, status, group) in rows {
            let item = page.items.iter().find(|item| item.id == id).unwrap();
            assert_eq!(item.reading_status, status.unwrap_or("unread"));
            assert_eq!(item.reading_group, group);
        }
    }

    #[test]
    fn card_state_defaults_to_done_and_can_show_pending() {
        let lab = Lab::new("card-state");
        lab.with(|conn| {
            let mut done = Repo::new("done");
            done.one_liner = Some("有卡".to_owned());
            done.save(conn);
            let mut empty = Repo::new("empty");
            empty.write_doc = false;
            empty.one_liner = None;
            empty.save(conn);
            let mut blank = Repo::new("blank");
            blank.one_liner = Some("   ".to_owned());
            blank.summary = "这是摘要不能拿来当一句话".to_owned();
            blank.save(conn);
        });
        let defaults = page_ids(&lab.path, LibraryFilters::default());
        assert_eq!(defaults, vec!["done".to_owned()]);

        let mut all = LibraryFilters::default();
        all.card_state = Some("all".to_owned());
        let page = list_library_view(&lab.path, &all).unwrap();
        let mut ids: Vec<_> = page.items.iter().map(|item| item.id.clone()).collect();
        ids.sort();
        assert_eq!(ids, vec!["blank", "done", "empty"]);
        let blank = page.items.iter().find(|item| item.id == "blank").unwrap();
        assert!(blank.one_liner.is_none());
        assert!(!blank.has_card);

        let mut pending = LibraryFilters::default();
        pending.card_state = Some("pending".to_owned());
        let mut pending_ids = page_ids(&lab.path, pending);
        pending_ids.sort();
        assert_eq!(pending_ids, vec!["blank", "empty"]);
    }

    #[test]
    fn one_liner_does_not_fall_back_to_summary() {
        let lab = Lab::new("one-liner");
        lab.with(|conn| {
            let mut with_line = Repo::new("with");
            with_line.one_liner = Some("真正的一句话".to_owned());
            with_line.summary = "另一段摘要".to_owned();
            with_line.save(conn);
            let mut summary_only = Repo::new("summary");
            summary_only.one_liner = Some(String::new());
            summary_only.summary = "只有摘要".to_owned();
            summary_only.save(conn);
        });
        let mut filters = LibraryFilters::default();
        filters.card_state = Some("all".to_owned());
        let page = list_library_view(&lab.path, &filters).unwrap();
        let with_line = page.items.iter().find(|item| item.id == "with").unwrap();
        assert_eq!(with_line.one_liner.as_deref(), Some("真正的一句话"));
        assert!(with_line.has_card);
        let summary_only = page.items.iter().find(|item| item.id == "summary").unwrap();
        assert!(summary_only.one_liner.is_none());
        assert!(!summary_only.has_card);
    }

    #[test]
    fn keyword_matches_each_column_case_insensitively() {
        let lab = Lab::new("keyword-cols");
        lab.with(|conn| {
            let mut name = Repo::new("name");
            name.full_name = "Alpha/Widget".to_owned();
            name.one_liner = Some("填充".to_owned());
            name.save(conn);
            let mut description = Repo::new("desc");
            description.description = Some("描述专用".to_owned());
            description.one_liner = Some("填充".to_owned());
            description.save(conn);
            let mut line = Repo::new("line");
            line.one_liner = Some("一句话专用".to_owned());
            line.save(conn);
            let mut summary = Repo::new("summary");
            summary.summary = "摘要专用".to_owned();
            summary.one_liner = Some("填充".to_owned());
            summary.save(conn);
            let mut keywords = Repo::new("keywords");
            keywords.keywords_json = r#"["关键词专用"]"#.to_owned();
            keywords.one_liner = Some("填充".to_owned());
            keywords.save(conn);
            let mut topics = Repo::new("topics");
            topics.topics_json = r#"["主题专用"]"#.to_owned();
            topics.one_liner = Some("填充".to_owned());
            topics.save(conn);
        });
        let cases = [
            ("wIdGeT", "name"),
            ("描述专用", "desc"),
            ("一句话专用", "line"),
            ("摘要专用", "summary"),
            ("关键词专用", "keywords"),
            ("主题专用", "topics"),
        ];
        for (keyword, id) in cases {
            let mut filters = LibraryFilters::default();
            filters.keyword = Some(keyword.to_owned());
            assert_eq!(
                page_ids(&lab.path, filters),
                vec![id.to_owned()],
                "{keyword}"
            );
        }
    }

    #[test]
    fn keyword_terms_may_sit_in_different_columns_in_any_order() {
        let lab = Lab::new("keyword-terms");
        lab.with(|conn| {
            // 「小红书」在名称里、「封面」在描述里：整句子串对不上，但每个词都对得上
            let mut both = Repo::new("both");
            both.full_name = "foo/xiaohongshu-tool".to_owned();
            both.description = Some("批量生成封面".to_owned());
            both.one_liner = Some("填充".to_owned());
            both.save(conn);
            let mut only_one = Repo::new("only-one");
            only_one.description = Some("只和封面有关".to_owned());
            only_one.one_liner = Some("填充".to_owned());
            only_one.save(conn);
            let mut other = Repo::new("other");
            other.description = Some("和这个词都无关".to_owned());
            other.one_liner = Some("填充".to_owned());
            other.save(conn);
        });
        for keyword in [
            "xiaohongshu 封面",
            "封面 xiaohongshu",
            "  xiaohongshu   封面  ",
        ] {
            let mut filters = LibraryFilters::default();
            filters.keyword = Some(keyword.to_owned());
            assert_eq!(
                page_ids(&lab.path, filters),
                vec!["both".to_owned()],
                "{keyword:?}"
            );
        }
        // 只写一个词时行为不变
        let mut single = LibraryFilters::default();
        single.keyword = Some("封面".to_owned());
        let mut ids = page_ids(&lab.path, single);
        ids.sort();
        assert_eq!(ids, vec!["both".to_owned(), "only-one".to_owned()]);
    }

    #[test]
    fn a_compound_of_known_task_words_is_split_into_terms() {
        let lab = Lab::new("keyword-compound");
        lab.with(|conn| {
            let mut both = Repo::new("both");
            both.full_name = "foo/xhs-helper".to_owned();
            both.description = Some("做小红书笔记和封面图".to_owned());
            both.one_liner = Some("填充".to_owned());
            both.save(conn);
            let mut other = Repo::new("other");
            other.description = Some("只做小红书运营".to_owned());
            other.one_liner = Some("填充".to_owned());
            other.save(conn);
        });
        // 「小红书封面」整串不是任何一处的子串，但拆成「小红书」「封面」就都对上了
        let mut filters = LibraryFilters::default();
        filters.keyword = Some("小红书封面".to_owned());
        assert_eq!(page_ids(&lab.path, filters), vec!["both".to_owned()]);
        // 夹着不认识的字就不拆（整串当子串找）
        let mut unknown = LibraryFilters::default();
        unknown.keyword = Some("小红书火箭封面".to_owned());
        assert!(page_ids(&lab.path, unknown).is_empty());
    }

    #[test]
    fn like_patterns_split_escape_and_cap_at_four_terms() {
        let patterns = like_patterns("a_b c%d");
        assert_eq!(patterns[0], "%a\\_b%");
        assert_eq!(patterns[1], "%c\\%d%");
        assert_eq!(patterns[2], "");
        assert_eq!(like_patterns("1 2 3 4 5 6")[3], "%4%");
        assert_eq!(like_patterns("   ")[0], "");
        assert_eq!(
            split_known_words("小红书封面"),
            vec!["小红书".to_owned(), "封面".to_owned()]
        );
        assert_eq!(split_known_words("封面"), vec!["封面".to_owned()]);
        assert_eq!(split_known_words("openai"), vec!["openai".to_owned()]);
    }

    #[test]
    fn keyword_escapes_percent_and_underscore() {
        let lab = Lab::new("keyword-escape");
        lab.with(|conn| {
            let mut literal = Repo::new("literal");
            literal.full_name = "o/100%_pure".to_owned();
            literal.save(conn);
            let mut other = Repo::new("other");
            other.full_name = "o/100XYpure".to_owned();
            other.save(conn);
            let mut plain = Repo::new("plain");
            plain.full_name = "o/plain".to_owned();
            plain.save(conn);
        });
        for keyword in ["%", "_", "100%_pure"] {
            let mut filters = LibraryFilters::default();
            filters.keyword = Some(keyword.to_owned());
            assert_eq!(
                page_ids(&lab.path, filters),
                vec!["literal".to_owned()],
                "{keyword}"
            );
        }
    }

    #[test]
    fn scenario_filter_skips_rejected_links() {
        let lab = Lab::new("scenario");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            scenario(conn, "scn-b", "b", "乙", 2, 0);
            Repo::new("kept").save(conn);
            Repo::new("rejected").save(conn);
            Repo::new("other").save(conn);
            Repo::new("both").save(conn);
            link(conn, "kept", "scn-a", "confirmed");
            link(conn, "rejected", "scn-a", "rejected");
            link(conn, "other", "scn-b", "suggested");
            link(conn, "both", "scn-a", "suggested");
            link(conn, "both", "scn-b", "suggested");
        });
        let mut filters = LibraryFilters::default();
        filters.scenario = Some("scn-a".to_owned());
        let mut ids = page_ids(&lab.path, filters);
        ids.sort();
        assert_eq!(ids, vec!["both", "kept"]);
        let mut filters = LibraryFilters::default();
        filters.scenario = Some("scn-b".to_owned());
        let mut ids = page_ids(&lab.path, filters);
        ids.sort();
        assert_eq!(ids, vec!["both", "other"]);
    }

    #[test]
    fn reading_filter_uses_the_group() {
        let lab = Lab::new("reading");
        let rows = [
            ("unread", Some("unread")),
            ("later", Some("later")),
            ("missing", None),
            ("want_to_try", Some("want_to_try")),
            ("watching", Some("watching")),
            ("tried", Some("tried")),
            ("read", Some("read")),
            ("in_use", Some("in_use")),
            ("deprecated", Some("deprecated")),
        ];
        lab.with(|conn| {
            for (id, status) in rows {
                let mut repo = Repo::new(id);
                repo.reading = status.map(str::to_owned);
                repo.save(conn);
            }
        });
        let expect = [
            ("unseen", vec!["later", "missing", "unread"]),
            ("want", vec!["want_to_try", "watching"]),
            ("tried", vec!["read", "tried"]),
            ("in_use", vec!["in_use"]),
            ("dropped", vec!["deprecated"]),
        ];
        for (group, mut expected) in expect {
            expected.sort();
            let mut filters = LibraryFilters::default();
            filters.reading = Some(group.to_owned());
            filters.limit = Some(20);
            let mut ids = page_ids(&lab.path, filters);
            ids.sort();
            assert_eq!(ids, expected, "{group}");
        }
    }

    #[test]
    fn form_filter_reads_card_form() {
        let lab = Lab::new("form");
        lab.with(|conn| {
            let mut app = Repo::new("app");
            app.card_json = Some(r#"{"form":"app","review_status":"suggested"}"#.to_owned());
            app.save(conn);
            let mut cli = Repo::new("cli");
            cli.card_json = Some(r#"{"form":"cli"}"#.to_owned());
            cli.save(conn);
            let mut bad = Repo::new("bad");
            bad.card_json = Some("{".to_owned());
            bad.save(conn);
            let mut number = Repo::new("number");
            number.card_json = Some(r#"{"form":1}"#.to_owned());
            number.save(conn);
        });
        let mut filters = LibraryFilters::default();
        filters.form = Some("app".to_owned());
        assert_eq!(page_ids(&lab.path, filters), vec!["app".to_owned()]);
        let mut filters = LibraryFilters::default();
        filters.form = Some("cli".to_owned());
        assert_eq!(page_ids(&lab.path, filters), vec!["cli".to_owned()]);
    }

    #[test]
    fn combined_filters_require_every_condition() {
        let lab = Lab::new("combine");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            let mut hit = Repo::new("hit");
            hit.description = Some("这里有专用词".to_owned());
            hit.reading = Some("want_to_try".to_owned());
            hit.card_json = Some(r#"{"form":"cli","review_status":"suggested"}"#.to_owned());
            hit.one_liner = Some("填充".to_owned());
            hit.save(conn);
            link(conn, "hit", "scn-a", "suggested");

            let mut wrong_form = Repo::new("wrong-form");
            wrong_form.description = Some("这里有专用词".to_owned());
            wrong_form.reading = Some("want_to_try".to_owned());
            wrong_form.card_json = Some(r#"{"form":"app"}"#.to_owned());
            wrong_form.one_liner = Some("填充".to_owned());
            wrong_form.save(conn);
            link(conn, "wrong-form", "scn-a", "suggested");

            let mut wrong_reading = Repo::new("wrong-reading");
            wrong_reading.description = Some("这里有专用词".to_owned());
            wrong_reading.reading = Some("unread".to_owned());
            wrong_reading.card_json = Some(r#"{"form":"cli"}"#.to_owned());
            wrong_reading.one_liner = Some("填充".to_owned());
            wrong_reading.save(conn);
            link(conn, "wrong-reading", "scn-a", "suggested");

            let mut wrong_keyword = Repo::new("wrong-keyword");
            wrong_keyword.reading = Some("watching".to_owned());
            wrong_keyword.card_json = Some(r#"{"form":"cli"}"#.to_owned());
            wrong_keyword.one_liner = Some("填充".to_owned());
            wrong_keyword.save(conn);
            link(conn, "wrong-keyword", "scn-a", "suggested");

            let mut wrong_scenario = Repo::new("wrong-scenario");
            wrong_scenario.description = Some("这里有专用词".to_owned());
            wrong_scenario.reading = Some("want_to_try".to_owned());
            wrong_scenario.card_json = Some(r#"{"form":"cli"}"#.to_owned());
            wrong_scenario.one_liner = Some("填充".to_owned());
            wrong_scenario.save(conn);
        });
        let mut filters = LibraryFilters::default();
        filters.scenario = Some("scn-a".to_owned());
        filters.reading = Some("want".to_owned());
        filters.form = Some("cli".to_owned());
        filters.keyword = Some("专用词".to_owned());
        assert_eq!(page_ids(&lab.path, filters), vec!["hit".to_owned()]);
    }

    #[test]
    fn sorts_keep_ties_stable_and_pages_cover_every_row_once() {
        let lab = Lab::new("sort");
        lab.with(|conn| {
            let specs = [
                (
                    "s1",
                    "2026-01-03T00:00:00Z",
                    10,
                    Some("2026-01-01T00:00:00Z"),
                ),
                ("s2", "2026-01-03T00:00:00Z", 50, None),
                (
                    "s3",
                    "2026-01-01T00:00:00Z",
                    50,
                    Some("2026-02-01T00:00:00Z"),
                ),
                (
                    "s4",
                    "2026-01-02T00:00:00Z",
                    5,
                    Some("2026-02-01T00:00:00Z"),
                ),
                ("s5", "2026-01-02T00:00:00Z", 5, None),
            ];
            for (id, starred, stars, pushed) in specs {
                let mut repo = Repo::new(id);
                repo.starred_at = starred.to_owned();
                repo.stars = stars;
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
            }
        });
        let starred = ["s1", "s2", "s4", "s5", "s3"];
        let stars = ["s2", "s3", "s1", "s4", "s5"];
        let updated = ["s3", "s4", "s1", "s2", "s5"];
        assert_eq!(
            page_ids(&lab.path, LibraryFilters::default()),
            owned(&starred)
        );
        let mut by_stars = LibraryFilters::default();
        by_stars.sort = Some("stars".to_owned());
        assert_eq!(page_ids(&lab.path, by_stars), owned(&stars));
        let mut by_updated = LibraryFilters::default();
        by_updated.sort = Some("updated".to_owned());
        assert_eq!(page_ids(&lab.path, by_updated), owned(&updated));

        let mut seen = Vec::new();
        for offset in [0, 2, 4] {
            let mut filters = LibraryFilters::default();
            filters.limit = Some(2);
            filters.offset = Some(offset);
            seen.extend(page_ids(&lab.path, filters));
        }
        assert_eq!(seen, owned(&starred));
    }

    #[test]
    fn sync_selection_outside_page_must_be_active_and_match_the_original_filters() {
        let lab = Lab::new("sync-selection");
        lab.with(|conn| {
            for id in ["a", "b", "c", "d", "e"] {
                let mut repo = Repo::new(id);
                if id == "d" {
                    repo.sync_status = "removed".to_owned();
                }
                if id == "e" {
                    repo.reading = Some("want_to_try".to_owned());
                }
                repo.save(conn);
            }
        });
        for id in ["c", "d", "e", "missing"] {
            let filters = LibraryFilters {
                selected_id: Some(id.to_owned()),
                reading: Some("unseen".to_owned()),
                limit: Some(1),
                ..LibraryFilters::default()
            };
            let page = list_library_view(&lab.path, &filters).unwrap();
            assert_eq!(page.total_count, 3);
            assert_eq!(page.items.len(), 1);
            assert_eq!(page.items[0].id, "a");
            assert_eq!(page.retained_id.as_deref(), (id == "c").then_some("c"));
        }
    }

    #[test]
    fn limit_clamps_to_range_and_negative_offset_is_zero() {
        let lab = Lab::new("limit");
        lab.with(|conn| {
            for id in ["a", "b", "c"] {
                let mut repo = Repo::new(id);
                repo.starred_at = format!("2026-01-0{}T00:00:00Z", 4 - id.len());
                repo.save(conn);
            }
            // 固定收藏时间，避免上面的写法把顺序弄乱。
            for (id, starred) in [
                ("a", "2026-01-03"),
                ("b", "2026-01-02"),
                ("c", "2026-01-01"),
            ] {
                conn.execute(
                    "UPDATE repositories SET starred_at = ?2 WHERE id = ?1",
                    params![id, format!("{starred}T00:00:00Z")],
                )
                .unwrap();
            }
        });
        let mut zero = LibraryFilters::default();
        zero.limit = Some(0);
        assert_eq!(page_ids(&lab.path, zero), vec!["a".to_owned()]);
        let mut negative = LibraryFilters::default();
        negative.limit = Some(-3);
        assert_eq!(page_ids(&lab.path, negative), vec!["a".to_owned()]);
        let mut huge = LibraryFilters::default();
        huge.limit = Some(500);
        assert_eq!(
            page_ids(&lab.path, huge),
            vec!["a".to_owned(), "b".into(), "c".into()]
        );
        let mut back = LibraryFilters::default();
        back.offset = Some(-8);
        assert_eq!(
            page_ids(&lab.path, back),
            vec!["a".to_owned(), "b".into(), "c".into()]
        );
    }

    #[test]
    fn bad_or_mistyped_card_json_does_not_fail_list() {
        let lab = Lab::new("bad-json");
        lab.with(|conn| {
            let mut good = Repo::new("good");
            good.card_json = Some(
                r#"{"form":"app","confidence":0.5,"review_status":"confirmed"}"#.to_owned(),
            );
            good.one_liner = Some("好卡".to_owned());
            good.save(conn);
            let mut broken = Repo::new("broken");
            broken.card_json = Some("{".to_owned());
            broken.one_liner = Some("坏卡也有一句话".to_owned());
            broken.save(conn);
            let mut empty = Repo::new("empty-json");
            empty.card_json = Some(String::new());
            empty.one_liner = Some("空卡".to_owned());
            empty.save(conn);
            let mut mistyped = Repo::new("mistyped");
            mistyped.card_json = Some(
                r#"{"form":1,"confidence":"high","review_status":"suggested","capabilities":{"name_zh":"不是数组"}}"#
                    .to_owned(),
            );
            mistyped.one_liner = Some("类型不对".to_owned());
            mistyped.save(conn);
            let mut no_line = Repo::new("no-line");
            no_line.one_liner = Some(String::new());
            no_line.card_json = Some(
                r#"{"form":"cli","review_status":"suggested","confidence":0.25}"#.to_owned(),
            );
            no_line.save(conn);
        });
        let mut filters = LibraryFilters::default();
        filters.card_state = Some("all".to_owned());
        let page = list_library_view(&lab.path, &filters).expect("坏 JSON 不能让查询失败");
        let by = |id: &str| page.items.iter().find(|item| item.id == id).unwrap();
        let good = by("good");
        assert!(good.has_card);
        assert_eq!(good.form.as_deref(), Some("app"));
        assert_eq!(good.confidence, Some(0.5));
        assert_eq!(good.card_review.as_deref(), Some("confirmed"));
        let broken = by("broken");
        assert!(broken.has_card);
        assert!(broken.form.is_none());
        assert!(broken.confidence.is_none());
        assert!(broken.card_review.is_none());
        let empty = by("empty-json");
        assert!(empty.has_card);
        assert!(empty.form.is_none());
        assert!(empty.card_review.is_none());
        let mistyped = by("mistyped");
        assert!(mistyped.has_card);
        assert!(mistyped.form.is_none());
        assert!(mistyped.confidence.is_none());
        assert_eq!(mistyped.card_review.as_deref(), Some("suggested"));
        let no_line = by("no-line");
        assert!(!no_line.has_card);
        assert!(no_line.one_liner.is_none());
        assert!(no_line.card_review.is_none());
        assert_eq!(no_line.form.as_deref(), Some("cli"));
        assert_eq!(no_line.confidence, Some(0.25));

        let defaults = page_ids(&lab.path, LibraryFilters::default());
        assert!(!defaults.iter().any(|id| id == "no-line"));
        assert!(defaults.iter().any(|id| id == "broken"));
    }

    #[test]
    fn counts_do_not_shrink_the_dimension_being_counted() {
        let lab = Lab::new("counts");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            scenario(conn, "scn-b", "b", "乙", 2, 0);
            scenario(conn, "scn-c", "c", "丙", 3, 0);
            scenario(conn, "scn-old", "old", "旧", 4, 1);
            let mut r1 = Repo::new("r1");
            r1.card_json = Some(r#"{"form":"app"}"#.to_owned());
            r1.save(conn);
            link(conn, "r1", "scn-a", "suggested");
            let mut r2 = Repo::new("r2");
            r2.reading = Some("want_to_try".to_owned());
            r2.card_json = Some(r#"{"form":"cli"}"#.to_owned());
            r2.save(conn);
            link(conn, "r2", "scn-a", "suggested");
            let mut r3 = Repo::new("r3");
            r3.card_json = Some(r#"{"form":"app"}"#.to_owned());
            r3.save(conn);
            link(conn, "r3", "scn-b", "confirmed");
            let mut r4 = Repo::new("r4");
            r4.reading = Some("tried".to_owned());
            r4.card_json = Some(r#"{"form":"library"}"#.to_owned());
            r4.save(conn);
            link(conn, "r4", "scn-b", "suggested");
            let mut r5 = Repo::new("r5");
            r5.card_json = Some(r#"{"form":"app"}"#.to_owned());
            r5.save(conn);
            let mut r7 = Repo::new("r7");
            r7.write_doc = false;
            r7.one_liner = None;
            r7.save(conn);
            link(conn, "r7", "scn-a", "suggested");
            let mut removed = Repo::new("removed");
            removed.sync_status = "removed".to_owned();
            removed.save(conn);
            link(conn, "removed", "scn-a", "suggested");
        });

        let base = list_library_view(&lab.path, &LibraryFilters::default()).unwrap();
        assert_eq!(base.counts.total, 6);
        assert_eq!(base.total_count, 5);
        assert_eq!(base.counts.scenarios.get("scn-a"), Some(&2));
        assert_eq!(base.counts.scenarios.get("scn-b"), Some(&2));
        assert_eq!(base.counts.scenarios.get("scn-c"), Some(&0));
        assert!(!base.counts.scenarios.contains_key("scn-old"));
        assert_eq!(base.counts.reading.unseen, 3);
        assert_eq!(base.counts.reading.want, 1);
        assert_eq!(base.counts.reading.tried, 1);
        assert_eq!(base.counts.reading.in_use, 0);
        assert_eq!(base.counts.reading.dropped, 0);
        assert_eq!(base.counts.card_state.done, 5);
        assert_eq!(base.counts.card_state.pending, 1);
        assert_eq!(base.counts.forms.get("app"), Some(&3));
        assert_eq!(base.counts.forms.get("cli"), Some(&1));
        assert_eq!(base.counts.forms.get("library"), Some(&1));

        let mut by_scenario = LibraryFilters::default();
        by_scenario.scenario = Some("scn-a".to_owned());
        let page = list_library_view(&lab.path, &by_scenario).unwrap();
        assert_eq!(page.counts.scenarios, base.counts.scenarios);
        assert_eq!(page.counts.reading.unseen, 1);
        assert_eq!(page.counts.reading.want, 1);
        assert_eq!(page.counts.reading.tried, 0);
        assert_eq!(page.counts.total, 6);
        assert_eq!(page.total_count, 2);

        let mut by_reading = LibraryFilters::default();
        by_reading.reading = Some("unseen".to_owned());
        let page = list_library_view(&lab.path, &by_reading).unwrap();
        assert_eq!(page.counts.reading, base.counts.reading);
        assert_eq!(page.counts.scenarios.get("scn-a"), Some(&1));
        assert_eq!(page.counts.scenarios.get("scn-b"), Some(&1));
        assert_eq!(page.counts.scenarios.get("scn-c"), Some(&0));
        assert_eq!(page.total_count, 3);

        let mut by_form = LibraryFilters::default();
        by_form.form = Some("app".to_owned());
        let page = list_library_view(&lab.path, &by_form).unwrap();
        assert_eq!(page.counts.forms, base.counts.forms);
        assert_eq!(page.total_count, 3);

        let mut by_pending = LibraryFilters::default();
        by_pending.card_state = Some("pending".to_owned());
        let page = list_library_view(&lab.path, &by_pending).unwrap();
        assert_eq!(page.counts.card_state.done, 5);
        assert_eq!(page.counts.card_state.pending, 1);
        assert_eq!(page.total_count, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "r7");
    }

    #[test]
    fn total_ignores_filters_and_unused_scenario_is_zero() {
        let lab = Lab::new("total");
        lab.with(|conn| {
            scenario(conn, "scn-used", "used", "用过", 1, 0);
            scenario(conn, "scn-empty", "empty", "空", 2, 0);
            scenario(conn, "scn-old", "old", "旧", 3, 1);
            Repo::new("one").save(conn);
            link(conn, "one", "scn-used", "suggested");
            Repo::new("two").save(conn);
            let mut removed = Repo::new("gone");
            removed.sync_status = "removed".to_owned();
            removed.save(conn);
        });
        let mut filters = LibraryFilters::default();
        filters.keyword = Some("绝对不会出现的词".to_owned());
        filters.scenario = Some("scn-used".to_owned());
        let page = list_library_view(&lab.path, &filters).unwrap();
        assert_eq!(page.total_count, 0);
        assert!(page.items.is_empty());
        assert_eq!(page.counts.total, 2);
        // 关键词仍作用在场景计数上；选中的场景不会让这一列只剩自己。
        assert_eq!(page.counts.scenarios.get("scn-empty"), Some(&0));
        assert_eq!(page.counts.scenarios.get("scn-used"), Some(&0));
        assert!(!page.counts.scenarios.contains_key("scn-old"));

        let mut by_scenario = LibraryFilters::default();
        by_scenario.scenario = Some("scn-used".to_owned());
        let page = list_library_view(&lab.path, &by_scenario).unwrap();
        assert_eq!(page.total_count, 1);
        assert_eq!(page.counts.total, 2);
        assert_eq!(page.counts.scenarios.get("scn-used"), Some(&1));
        assert_eq!(page.counts.scenarios.get("scn-empty"), Some(&0));
        assert!(!page.counts.scenarios.contains_key("scn-old"));
    }

    #[test]
    fn scenario_ids_are_ordered_and_rejected_is_omitted() {
        let lab = Lab::new("scenario-ids");
        lab.with(|conn| {
            scenario(conn, "scn-b", "b", "乙", 1, 0);
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            scenario(conn, "scn-late", "late", "晚", 3, 0);
            scenario(conn, "scn-no", "no", "拒", 0, 0);
            Repo::new("repo").save(conn);
            link(conn, "repo", "scn-late", "suggested");
            link(conn, "repo", "scn-b", "confirmed");
            link(conn, "repo", "scn-a", "suggested");
            link(conn, "repo", "scn-no", "rejected");
        });
        let page = list_library_view(&lab.path, &LibraryFilters::default()).unwrap();
        assert_eq!(
            page.items[0].scenario_ids,
            vec![
                "scn-a".to_owned(),
                "scn-b".to_owned(),
                "scn-late".to_owned()
            ]
        );
    }

    #[test]
    fn detail_reads_fields_and_falls_back_on_wrong_types() {
        let lab = Lab::new("detail");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 2, 0);
            scenario(conn, "scn-b", "b", "乙", 1, 0);
            let mut good = Repo::new("good");
            good.forks = 7;
            good.language = Some("Rust".to_owned());
            good.description = Some("描述".to_owned());
            good.keywords_json = r#"["封面", 1, ""]"#.to_owned();
            good.topics_json = "not-json".to_owned();
            good.one_liner = Some("  一句话  ".to_owned());
            good.summary = "摘要不应当作结论".to_owned();
            good.card_json = Some(
                r#"{
                    "what_it_is":"这是结论",
                    "form":"cli",
                    "capabilities":[{"name_zh":"生成封面"},{"name_zh":""}, "直接写的能力"],
                    "problems_solved":["配图慢", 1],
                    "use_when":["要做海报"],
                    "not_for":["写后端"],
                    "how_to_try":"直接运行",
                    "integrates_with":["Codex"],
                    "alternatives_hint":["other/repo"],
                    "inspiration_for_fox":"可以借鉴排版",
                    "risks":["授权不明"],
                    "license":"MIT",
                    "maturity":"usable",
                    "zh_friendly":true,
                    "confidence":0.5,
                    "review_status":"confirmed"
                }"#
                .to_owned(),
            );
            good.save(conn);
            link(conn, "good", "scn-a", "suggested");
            link(conn, "good", "scn-b", "suggested");
            readme(conn, "good", "短 README");

            let mut bad = Repo::new("bad");
            bad.one_liner = Some("坏类型也有卡".to_owned());
            bad.card_json = Some(
                r#"{
                    "how_to_try":["先安装","再运行", 3],
                    "capabilities":{"name_zh":"不是数组"},
                    "problems_solved":"不是数组",
                    "use_when":{"0":"对象"},
                    "zh_friendly":"yes",
                    "confidence":"high",
                    "form":["cli"],
                    "license":null,
                    "what_it_is":""
                }"#
                .to_owned(),
            );
            bad.keywords_json = "not-json".to_owned();
            bad.topics_json = r#"["Rust","CLI"]"#.to_owned();
            bad.save(conn);
        });
        let good = get_library_detail(&lab.path, "good").unwrap();
        assert_eq!(good.item.one_liner.as_deref(), Some("一句话"));
        assert!(good.item.has_card);
        assert_eq!(good.item.form.as_deref(), Some("cli"));
        assert_eq!(good.item.confidence, Some(0.5));
        assert_eq!(good.item.card_review.as_deref(), Some("confirmed"));
        assert_eq!(
            good.item.scenario_ids,
            vec!["scn-b".to_owned(), "scn-a".to_owned()]
        );
        assert_eq!(good.what_it_is.as_deref(), Some("这是结论"));
        assert_ne!(good.what_it_is.as_deref(), Some("摘要不应当作结论"));
        assert_eq!(
            good.capabilities,
            vec!["生成封面".to_owned(), "直接写的能力".to_owned()]
        );
        assert_eq!(good.problems_solved, vec!["配图慢".to_owned()]);
        assert_eq!(good.use_when, vec!["要做海报".to_owned()]);
        assert_eq!(good.not_for, vec!["写后端".to_owned()]);
        assert_eq!(good.how_to_try.as_deref(), Some("直接运行"));
        assert_eq!(good.integrates_with, vec!["Codex".to_owned()]);
        assert_eq!(good.alternatives_hint, vec!["other/repo".to_owned()]);
        assert_eq!(good.inspiration_for_fox.as_deref(), Some("可以借鉴排版"));
        assert_eq!(good.risks, vec!["授权不明".to_owned()]);
        assert_eq!(good.license.as_deref(), Some("MIT"));
        assert_eq!(good.maturity.as_deref(), Some("usable"));
        assert_eq!(good.zh_friendly, Some(true));
        assert_eq!(good.keywords, vec!["封面".to_owned()]);
        assert!(good.topics.is_empty());
        assert_eq!(good.forks_count, 7);
        assert_eq!(good.readme_excerpt.as_deref(), Some("短 README"));
        assert_eq!(good.item.language.as_deref(), Some("Rust"));
        assert_eq!(good.item.description.as_deref(), Some("描述"));

        let bad = get_library_detail(&lab.path, "bad").unwrap();
        assert_eq!(bad.how_to_try.as_deref(), Some("先安装\n再运行"));
        assert!(bad.capabilities.is_empty());
        assert!(bad.problems_solved.is_empty());
        assert!(bad.use_when.is_empty());
        assert!(bad.what_it_is.is_none());
        // 卡里的 form 是数组，仍然不算；话题 CLI 会按推断规则补成 cli。
        assert_eq!(bad.item.form.as_deref(), Some("cli"));
        assert!(bad.item.confidence.is_none());
        assert!(bad.zh_friendly.is_none());
        assert!(bad.license.is_none());
        assert!(bad.keywords.is_empty());
        assert_eq!(bad.topics, vec!["Rust".to_owned(), "CLI".to_owned()]);
        assert!(bad.readme_excerpt.is_none());
        assert!(bad.item.has_card);
    }

    #[test]
    fn detail_readme_excerpt_truncates_by_character() {
        let lab = Lab::new("readme");
        let body = "测".repeat(1800);
        let long = format!("<!-- 注释{body} -->\n![封面](https://img.example/a.png)\n{body}");
        let short = "<!-- secret -->\n![纯图](https://img.example/a.png)\n<p><img src=\"b.png\"></p>\n开头<!-- secret -->结尾\n见图 ![a](b)\n";
        lab.with(|conn| {
            Repo::new("long").save(conn);
            readme(conn, "long", &long);
            Repo::new("short").save(conn);
            readme(conn, "short", short);
        });
        let long = get_library_detail(&lab.path, "long").unwrap();
        let excerpt = long.readme_excerpt.expect("应有摘录");
        assert_eq!(excerpt.chars().count(), 1500);
        assert!(excerpt.chars().all(|ch| ch == '测'));
        assert!(!excerpt.contains("注释"));
        assert!(!excerpt.contains("img.example"));
        let short = get_library_detail(&lab.path, "short").unwrap();
        assert_eq!(
            short.readme_excerpt.as_deref(),
            Some("开头结尾\n见图 ![a](b)")
        );
    }

    #[test]
    fn detail_missing_id_returns_not_found() {
        let lab = Lab::new("missing-detail");
        let error = get_library_detail(&lab.path, "nope").expect_err("不存在的仓库应失败");
        assert_eq!(error, "找不到这个仓库");
    }

    fn set_license(conn: &Connection, id: &str, spdx: Option<&str>, name: Option<&str>) {
        conn.execute(
            "UPDATE repositories SET license_spdx = ?1, license_name = ?2 WHERE id = ?3",
            params![spdx, name, id],
        )
        .expect("应能写入许可证");
    }

    #[test]
    fn detail_license_prefers_github_then_card_then_unknown() {
        let lab = Lab::new("license-priority");
        lab.with(|conn| {
            let mut github = Repo::new("github");
            github.card_json = Some(r#"{"license":"Apache-2.0","form":"library"}"#.to_owned());
            github.save(conn);
            set_license(conn, "github", Some("MIT"), Some("MIT License"));

            let mut unrecognized = Repo::new("unrecognized");
            unrecognized.card_json = Some(r#"{"license":"MIT","form":"library"}"#.to_owned());
            unrecognized.save(conn);
            set_license(
                conn,
                "unrecognized",
                Some("NOASSERTION"),
                Some("自定义许可证"),
            );

            let mut other = Repo::new("other");
            other.card_json = Some(r#"{"license":"MIT","form":"library"}"#.to_owned());
            other.save(conn);
            set_license(conn, "other", Some("Other"), None);

            let mut from_card = Repo::new("card");
            from_card.card_json = Some(r#"{"license":"Apache-2.0","form":"library"}"#.to_owned());
            from_card.save(conn);

            let mut unknown = Repo::new("unknown");
            unknown.card_json = Some(r#"{"license":null,"form":"library"}"#.to_owned());
            unknown.save(conn);

            let mut bare = Repo::new("bare");
            bare.write_doc = false;
            bare.save(conn);
        });

        assert_eq!(
            get_library_detail(&lab.path, "github")
                .unwrap()
                .license
                .as_deref(),
            Some("MIT")
        );
        assert_eq!(
            get_library_detail(&lab.path, "unrecognized")
                .unwrap()
                .license
                .as_deref(),
            Some("自定义许可证")
        );
        assert_eq!(
            get_library_detail(&lab.path, "other")
                .unwrap()
                .license
                .as_deref(),
            Some("其他（见仓库）")
        );
        assert_eq!(
            get_library_detail(&lab.path, "card")
                .unwrap()
                .license
                .as_deref(),
            Some("Apache-2.0")
        );
        assert_eq!(
            get_library_detail(&lab.path, "unknown").unwrap().license,
            None
        );
        assert_eq!(get_library_detail(&lab.path, "bare").unwrap().license, None);
    }

    #[test]
    fn detail_license_blank_spdx_is_undeclared() {
        let lab = Lab::new("license-blank");
        lab.with(|conn| {
            let mut blank = Repo::new("blank");
            blank.card_json = Some(r#"{"license":"MIT","form":"library"}"#.to_owned());
            blank.save(conn);
            set_license(conn, "blank", Some("   "), Some("MIT License"));

            let mut empty = Repo::new("empty");
            empty.card_json = Some(r#"{"license":"Apache-2.0","form":"library"}"#.to_owned());
            empty.save(conn);
            set_license(conn, "empty", Some(""), None);
        });

        assert_eq!(
            get_library_detail(&lab.path, "blank")
                .unwrap()
                .license
                .as_deref(),
            Some("未声明")
        );
        assert_eq!(
            get_library_detail(&lab.path, "empty")
                .unwrap()
                .license
                .as_deref(),
            Some("未声明")
        );
    }

    #[test]
    fn detail_form_infers_topics_without_changing_list() {
        let lab = Lab::new("form-infer");
        lab.with(|conn| {
            let mut bare = Repo::new("bare");
            bare.write_doc = false;
            bare.one_liner = None;
            bare.full_name = "someone/plain".to_owned();
            bare.topics_json = r#"["MCP-Server", ""]"#.to_owned();
            bare.description = Some("这是一个 cli 营销简介".to_owned());
            bare.save(conn);

            let mut named = Repo::new("named");
            named.write_doc = false;
            named.one_liner = None;
            named.full_name = "mcp-fan/widget-mcp".to_owned();
            named.topics_json = "[]".to_owned();
            named.description = Some("electron desktop".to_owned());
            named.save(conn);

            let mut card = Repo::new("card");
            card.full_name = "someone/tool".to_owned();
            card.topics_json = r#"["mcp","cli"]"#.to_owned();
            card.card_json = Some(r#"{"form":"app"}"#.to_owned());
            card.save(conn);

            let mut plain = Repo::new("plain");
            plain.write_doc = false;
            plain.one_liner = None;
            plain.full_name = "mcp-fan/notes".to_owned();
            plain.topics_json = "[]".to_owned();
            plain.description = Some("mcp skill cli electron".to_owned());
            plain.save(conn);
        });

        let mut filters = LibraryFilters::default();
        filters.card_state = Some("all".to_owned());
        filters.limit = Some(20);
        let page = list_library_view(&lab.path, &filters).unwrap();
        let form_of = |id: &str| {
            page.items
                .iter()
                .find(|item| item.id == id)
                .and_then(|item| item.form.clone())
        };
        assert_eq!(form_of("bare"), None);
        assert_eq!(form_of("named"), None);
        assert_eq!(form_of("card").as_deref(), Some("app"));
        assert_eq!(form_of("plain"), None);
        assert!(page.counts.forms.get("mcp").is_none());
        assert_eq!(page.counts.forms.get("app"), Some(&1));

        assert_eq!(
            get_library_detail(&lab.path, "bare")
                .unwrap()
                .item
                .form
                .as_deref(),
            Some("mcp")
        );
        assert_eq!(
            get_library_detail(&lab.path, "named")
                .unwrap()
                .item
                .form
                .as_deref(),
            Some("mcp")
        );
        assert_eq!(
            get_library_detail(&lab.path, "card")
                .unwrap()
                .item
                .form
                .as_deref(),
            Some("app")
        );
        assert_eq!(
            get_library_detail(&lab.path, "plain").unwrap().item.form,
            None
        );
    }

    #[test]
    fn set_reading_writes_mapped_status_without_touching_note_or_rating() {
        let lab = Lab::new("set-reading");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.reading = Some("later".to_owned());
            repo.note = "别动这条笔记".to_owned();
            repo.rating = Some(4);
            repo.save(conn);
            let fresh = Repo::new("fresh");
            fresh.save(conn);
        });
        let cases = [
            ("unseen", "unread"),
            ("want", "want_to_try"),
            ("tried", "tried"),
            ("in_use", "in_use"),
            ("dropped", "deprecated"),
        ];
        for (group, stored) in cases {
            let changed = set_library_reading(&lab.path, &[("repo".to_owned())], group).unwrap();
            assert_eq!(changed, 1, "{group}");
            let (status, note, rating): (String, String, Option<i64>) = lab.with(|conn| {
                conn.query_row(
                    "SELECT read_status, note_md, rating FROM annotations WHERE repo_id = 'repo'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap()
            });
            assert_eq!(status, stored, "{group}");
            assert_eq!(note, "别动这条笔记");
            assert_eq!(rating, Some(4));
        }
        let changed = set_library_reading(&lab.path, &["fresh".to_owned()], "want").unwrap();
        assert_eq!(changed, 1);
        let (status, note, rating): (String, String, Option<i64>) = lab.with(|conn| {
            conn.query_row(
                "SELECT read_status, note_md, rating FROM annotations WHERE repo_id = 'fresh'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
        });
        assert_eq!(status, "want_to_try");
        assert_eq!(note, "");
        assert!(rating.is_none());
        let error = set_library_reading(&lab.path, &["repo".to_owned()], "nope").unwrap_err();
        assert!(error.contains("无效"), "{error}");
    }

    #[test]
    fn set_reading_ignores_unknown_and_removed_and_caps_at_200() {
        let lab = Lab::new("set-cap");
        lab.with(|conn| {
            let mut active = Repo::new("active");
            active.reading = Some("unread".to_owned());
            active.note = "保留".to_owned();
            active.rating = Some(2);
            active.save(conn);
            let mut removed = Repo::new("removed");
            removed.sync_status = "removed".to_owned();
            removed.reading = Some("unread".to_owned());
            removed.save(conn);
        });
        let changed = set_library_reading(
            &lab.path,
            &[
                "active".to_owned(),
                "removed".to_owned(),
                "missing".to_owned(),
                "active".to_owned(),
                String::new(),
            ],
            "in_use",
        )
        .unwrap();
        assert_eq!(changed, 1);
        let status: String = lab.with(|conn| {
            conn.query_row(
                "SELECT read_status FROM annotations WHERE repo_id = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(status, "in_use");
        let removed_status: String = lab.with(|conn| {
            conn.query_row(
                "SELECT read_status FROM annotations WHERE repo_id = 'removed'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(removed_status, "unread");

        let mut too_many: Vec<String> = (0..200).map(|index| format!("missing-{index}")).collect();
        too_many.push("active".to_owned());
        let error = set_library_reading(&lab.path, &too_many, "dropped").unwrap_err();
        assert!(error.contains("200"), "{error}");
        let status: String = lab.with(|conn| {
            conn.query_row(
                "SELECT read_status FROM annotations WHERE repo_id = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(status, "in_use");
        let note: String = lab.with(|conn| {
            conn.query_row(
                "SELECT note_md FROM annotations WHERE repo_id = 'active'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        });
        assert_eq!(note, "保留");
    }

    #[test]
    fn today_picks_prefer_distinct_core_directions() {
        let lab = Lab::new("picks");
        lab.with(|conn| {
            scenario(conn, "scn-1", "d1", "小红书", 1, 0);
            scenario(conn, "scn-2", "d2", "公众号", 2, 0);
            scenario(conn, "scn-7", "d7", "写作", 7, 0);
            scenario(conn, "scn-8", "d8", "调研", 8, 0);
            let mut best = Repo::new("p1");
            best.card_json =
                Some(r#"{"form":"app","confidence":0.9,"review_status":"suggested"}"#.to_owned());
            best.starred_at = "2026-10-01T00:00:00Z".to_owned();
            best.save(conn);
            link(conn, "p1", "scn-1", "suggested");
            let mut same_dir = Repo::new("p1b");
            same_dir.card_json =
                Some(r#"{"form":"app","confidence":0.2,"review_status":"suggested"}"#.to_owned());
            same_dir.starred_at = "2026-10-09T00:00:00Z".to_owned();
            same_dir.save(conn);
            link(conn, "p1b", "scn-1", "suggested");
            let mut second = Repo::new("p2");
            second.reading = Some("later".to_owned());
            second.card_json =
                Some(r#"{"form":"cli","confidence":0.4,"review_status":"suggested"}"#.to_owned());
            second.starred_at = "2026-10-02T00:00:00Z".to_owned();
            second.save(conn);
            link(conn, "p2", "scn-2", "confirmed");
            let mut seventh = Repo::new("p7");
            seventh.card_json =
                Some(r#"{"form":"app","confidence":0.3,"review_status":"suggested"}"#.to_owned());
            seventh.starred_at = "2026-10-03T00:00:00Z".to_owned();
            seventh.save(conn);
            link(conn, "p7", "scn-7", "suggested");
            let mut eighth = Repo::new("p8");
            eighth.card_json =
                Some(r#"{"form":"app","confidence":0.99,"review_status":"suggested"}"#.to_owned());
            eighth.starred_at = "2026-10-09T00:00:00Z".to_owned();
            eighth.save(conn);
            link(conn, "p8", "scn-8", "suggested");
            let mut wanted = Repo::new("pwant");
            wanted.reading = Some("want_to_try".to_owned());
            wanted.card_json =
                Some(r#"{"form":"app","confidence":0.99,"review_status":"suggested"}"#.to_owned());
            wanted.save(conn);
            link(conn, "pwant", "scn-1", "suggested");
            let mut no_card = Repo::new("pnocard");
            no_card.write_doc = false;
            no_card.one_liner = None;
            no_card.save(conn);
            link(conn, "pnocard", "scn-2", "suggested");
        });
        let view = get_today_view(&lab.path, "2026-10-10T00:00:00Z").unwrap();
        let ids: Vec<_> = view.picks.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["p1", "p2", "p7"]);
    }

    #[test]
    fn today_picks_relax_when_directions_are_not_enough() {
        let lab = Lab::new("picks-relax");
        lab.with(|conn| {
            scenario(conn, "scn-1", "d1", "小红书", 1, 0);
            scenario(conn, "scn-2", "d2", "公众号", 2, 0);
            let mut newer = Repo::new("a-new");
            newer.card_json = Some(r#"{"confidence":0.5,"review_status":"suggested"}"#.to_owned());
            newer.starred_at = "2026-10-08T00:00:00Z".to_owned();
            newer.save(conn);
            link(conn, "a-new", "scn-1", "suggested");
            let mut older = Repo::new("a-old");
            older.card_json = Some(r#"{"confidence":0.5,"review_status":"suggested"}"#.to_owned());
            older.starred_at = "2026-10-01T00:00:00Z".to_owned();
            older.save(conn);
            link(conn, "a-old", "scn-1", "suggested");
            let mut second = Repo::new("b1");
            second.card_json = Some(r#"{"confidence":0.1,"review_status":"suggested"}"#.to_owned());
            second.starred_at = "2026-10-02T00:00:00Z".to_owned();
            second.save(conn);
            link(conn, "b1", "scn-2", "suggested");
        });
        let view = get_today_view(&lab.path, "2026-10-10T00:00:00Z").unwrap();
        let ids: Vec<_> = view.picks.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, vec!["a-new", "a-old", "b1"]);
    }

    #[test]
    fn today_week_new_uses_seven_day_boundary() {
        let lab = Lab::new("week");
        let now = "2026-10-03T12:00:00Z";
        lab.with(|conn| {
            let specs = [
                ("w0a", "2026-10-03T12:00:00Z", true, None),
                ("w0b", "2026-10-03T12:00:00Z", true, None),
                ("w01", "2026-10-03T00:00:00Z", true, None),
                ("w02", "2026-10-02T00:00:00Z", false, Some("tried")),
                ("w03", "2026-10-01T00:00:00Z", true, None),
                ("w04", "2026-09-30T00:00:00Z", true, None),
                ("w05", "2026-09-29T00:00:00Z", true, None),
                ("w06", "2026-09-28T00:00:00Z", true, None),
                ("w07", "2026-09-27T00:00:00Z", true, None),
                ("w08", "2026-09-26T12:00:00Z", true, None),
                ("w-out", "2026-09-26T11:59:59Z", true, None),
            ];
            for (id, starred, has_card, reading) in specs {
                let mut repo = Repo::new(id);
                repo.starred_at = starred.to_owned();
                repo.reading = reading.map(str::to_owned);
                if !has_card {
                    repo.write_doc = false;
                    repo.one_liner = None;
                }
                repo.save(conn);
            }
        });
        let view = get_today_view(&lab.path, now).unwrap();
        let ids: Vec<_> = view.week_new.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["w0a", "w0b", "w01", "w02", "w03", "w04", "w05", "w06", "w07", "w08"]
        );
        assert_eq!(view.counts.week_new, 10);
        assert!(view
            .week_new
            .iter()
            .any(|item| item.id == "w02" && !item.has_card));
        // 正好七天前的算在内，差一秒的不算
        assert!(ids.contains(&"w08"));
        assert!(!ids.contains(&"w-out"));
    }

    #[test]
    fn today_week_new_list_matches_the_count_until_the_cap() {
        let lab = Lab::new("week-cap");
        let now = "2026-10-03T12:00:00Z";
        lab.with(|conn| {
            for index in 0..(WEEK_LIMIT + 5) {
                let mut repo = Repo::new(&format!("cap{index:03}"));
                repo.starred_at =
                    format!("2026-10-03T{:02}:{:02}:00Z", (index / 60) % 12, index % 60);
                repo.save(conn);
            }
        });
        let view = get_today_view(&lab.path, now).unwrap();
        // 统计卡是全部，列表只给到上限
        assert_eq!(view.counts.week_new, WEEK_LIMIT + 5);
        assert_eq!(view.week_new.len() as i64, WEEK_LIMIT);

        let small = Lab::new("week-small");
        small.with(|conn| {
            for index in 0..19 {
                let mut repo = Repo::new(&format!("s{index:02}"));
                repo.starred_at = format!("2026-10-02T{:02}:00:00Z", index);
                repo.save(conn);
            }
        });
        let view = get_today_view(&small.path, now).unwrap();
        // 十几个的时候，点进去的列表和统计卡上的数字一致
        assert_eq!(view.counts.week_new, 19);
        assert_eq!(view.week_new.len(), 19);
    }

    #[test]
    fn today_counts_and_synced_at_follow_the_rules() {
        let lab = Lab::new("today-counts");
        let now = "2026-10-03T00:00:00Z";
        let empty = get_today_view(&lab.path, now).unwrap();
        assert!(empty.picks.is_empty());
        assert!(empty.week_new.is_empty());
        assert_eq!(empty.counts.total, 0);
        assert_eq!(empty.counts.unseen, 0);
        assert_eq!(empty.counts.week_new, 0);
        assert_eq!(empty.counts.cards_pending, 0);
        assert_eq!(empty.counts.cards_suggested, 0);
        assert!(empty.synced_at.is_none());

        lab.with(|conn| {
            let mut plain = Repo::new("plain");
            plain.write_doc = false;
            plain.one_liner = None;
            plain.reading = Some("later".to_owned());
            plain.starred_at = "2026-09-01T00:00:00Z".to_owned();
            plain.updated_at = "2026-10-01T00:00:00Z".to_owned();
            plain.save(conn);
            let mut suggested = Repo::new("suggested");
            suggested.card_json = Some(r#"{"review_status":"suggested","form":"app"}"#.to_owned());
            suggested.starred_at = "2026-10-01T00:00:00Z".to_owned();
            suggested.updated_at = "2026-10-02T00:00:00Z".to_owned();
            suggested.save(conn);
            let mut confirmed = Repo::new("confirmed");
            confirmed.card_json = Some(r#"{"review_status":"confirmed","form":"app"}"#.to_owned());
            confirmed.reading = Some("read".to_owned());
            confirmed.starred_at = "2026-08-01T00:00:00Z".to_owned();
            confirmed.updated_at = "2026-10-03T00:00:00Z".to_owned();
            confirmed.save(conn);
            let mut bad = Repo::new("bad");
            bad.card_json = Some("{".to_owned());
            bad.starred_at = "2026-08-01T00:00:00Z".to_owned();
            bad.updated_at = "2026-10-04T00:00:00Z".to_owned();
            bad.save(conn);
            let mut no_review = Repo::new("noreview");
            no_review.card_json = Some(r#"{"form":"app"}"#.to_owned());
            no_review.starred_at = "2026-08-02T00:00:00Z".to_owned();
            no_review.updated_at = "2026-10-05T00:00:00Z".to_owned();
            no_review.save(conn);
            let mut blank = Repo::new("blank");
            blank.one_liner = Some("   ".to_owned());
            blank.starred_at = "2026-08-03T00:00:00Z".to_owned();
            blank.updated_at = "2026-10-06T00:00:00Z".to_owned();
            blank.save(conn);
            let mut removed = Repo::new("removed");
            removed.sync_status = "removed".to_owned();
            removed.starred_at = "2026-10-03T00:00:00Z".to_owned();
            removed.updated_at = "2026-10-09T00:00:00Z".to_owned();
            removed.save(conn);
        });
        let view = get_today_view(&lab.path, now).unwrap();
        assert_eq!(view.counts.total, 6);
        assert_eq!(view.counts.unseen, 5);
        assert_eq!(view.counts.week_new, 1);
        assert_eq!(view.counts.cards_pending, 2);
        assert_eq!(view.counts.cards_suggested, 3);
        assert_eq!(view.synced_at.as_deref(), Some("2026-10-09T00:00:00Z"));
        assert!(view.week_new.iter().any(|item| item.id == "suggested"));
    }

    fn highlight_of_id(path: &Path, id: &str) -> Option<String> {
        let mut filters = LibraryFilters::default();
        filters.card_state = Some("all".to_owned());
        filters.limit = Some(20);
        list_library_view(path, &filters)
            .expect("资料库查询应成功")
            .items
            .into_iter()
            .find(|item| item.id == id)
            .unwrap_or_else(|| panic!("应能找到 {id}"))
            .highlight
    }

    #[test]
    fn highlight_prefers_first_problem() {
        let lab = Lab::new("highlight-problem");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.one_liner = Some("配图慢".to_owned());
            repo.card_json = Some(
                r#"{"problems_solved":["  配图慢  ","另一条"],"capabilities":[{"name_zh":"生成封面"}]}"#
                    .to_owned(),
            );
            repo.save(conn);
        });
        assert_eq!(
            highlight_of_id(&lab.path, "repo").as_deref(),
            Some("配图慢")
        );
        let detail = get_library_detail(&lab.path, "repo").unwrap();
        assert_eq!(detail.item.highlight.as_deref(), Some("配图慢"));
        assert_eq!(detail.item.one_liner.as_deref(), Some("配图慢"));
    }

    #[test]
    fn highlight_uses_capability_string_when_problems_are_missing() {
        let lab = Lab::new("highlight-cap-str");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.card_json = Some(r#"{"capabilities":["  生成封面  ","第二能力"]}"#.to_owned());
            repo.save(conn);
        });
        assert_eq!(
            highlight_of_id(&lab.path, "repo").as_deref(),
            Some("生成封面")
        );
    }

    #[test]
    fn highlight_uses_capability_name_when_problems_are_missing() {
        let lab = Lab::new("highlight-cap-obj");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.card_json = Some(
                r#"{"problems_solved":[],"capabilities":[{"name_zh":""},{"name_zh":"  做字幕  "},"后面的字符串"]}"#
                    .to_owned(),
            );
            repo.save(conn);
        });
        assert_eq!(
            highlight_of_id(&lab.path, "repo").as_deref(),
            Some("做字幕")
        );
    }

    #[test]
    fn highlight_skips_blank_or_non_string_problems() {
        let lab = Lab::new("highlight-skip");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.card_json = Some(
                r#"{"problems_solved":["",1,"   ","配图慢"],"capabilities":[{"name_zh":"不该用这个"}]}"#
                    .to_owned(),
            );
            repo.save(conn);
        });
        assert_eq!(
            highlight_of_id(&lab.path, "repo").as_deref(),
            Some("配图慢")
        );
    }

    #[test]
    fn highlight_is_null_without_a_usable_card() {
        let lab = Lab::new("highlight-null");
        lab.with(|conn| {
            let mut missing = Repo::new("missing");
            missing.write_doc = false;
            missing.one_liner = None;
            missing.save(conn);
            let mut broken = Repo::new("broken");
            broken.card_json = Some("{".to_owned());
            broken.save(conn);
            let mut mistyped = Repo::new("mistyped");
            mistyped.card_json = Some(
                r#"{"problems_solved":"不是数组","capabilities":{"name_zh":"对象"}}"#.to_owned(),
            );
            mistyped.save(conn);
            let mut empty = Repo::new("empty");
            empty.card_json = Some(
                r#"{"problems_solved":["",1],"capabilities":[{"name_zh":"  "},""]}"#.to_owned(),
            );
            empty.save(conn);
        });
        for id in ["missing", "broken", "mistyped", "empty"] {
            assert_eq!(highlight_of_id(&lab.path, id), None, "{id}");
        }
    }

    #[test]
    fn contract_json_keys_and_types_match_typescript() {
        let item = sample_item(None);
        let item_json = serde_json::to_value(&item).unwrap();
        assert_eq!(
            object_keys(&item_json),
            set(&[
                "id",
                "fullName",
                "htmlUrl",
                "description",
                "language",
                "starsCount",
                "starredAt",
                "pushedAt",
                "oneLiner",
                "highlight",
                "form",
                "scenarioIds",
                "readingStatus",
                "readingGroup",
                "hasCard",
                "confidence",
                "cardReview",
                "matchReasons",
                "matchScore",
                "matchStars",
                "archived",
            ])
        );
        assert!(item_json["archived"].is_boolean());
        for key in [
            "description",
            "language",
            "pushedAt",
            "oneLiner",
            "highlight",
            "form",
            "confidence",
            "cardReview",
        ] {
            assert!(item_json[key].is_null(), "{key}");
        }
        assert!(item_json["scenarioIds"].is_array());
        assert!(item_json["matchReasons"].as_array().unwrap().is_empty());
        assert!(item_json["matchScore"].is_null());
        assert!(item_json["matchStars"].is_null());
        assert!(item_json["hasCard"].is_boolean());
        assert!(item_json["starsCount"].is_number());
        assert!(item_json["id"].is_string());
        assert_eq!(item_json["readingGroup"], "in_use");
        assert!(!item_json.to_string().contains("inUse"));

        let counts = LibraryCounts {
            tags: vec![],
            total: 1,
            scenarios: BTreeMap::from([("scn-a".to_owned(), 0)]),
            reading: ReadingCounts {
                unseen: 1,
                want: 0,
                tried: 0,
                in_use: 0,
                dropped: 0,
            },
            card_state: CardStateCounts {
                done: 1,
                pending: 0,
            },
            forms: BTreeMap::from([("cli".to_owned(), 1)]),
            maintenance: MaintenanceCounts {
                active: 2,
                slow: 3,
                stale: 4,
                archived: 5,
            },
        };
        let counts_json = serde_json::to_value(&counts).unwrap();
        assert_eq!(
            object_keys(&counts_json),
            set(&[
                "tags",
                "total",
                "scenarios",
                "reading",
                "cardState",
                "forms",
                "maintenance"
            ])
        );
        assert_eq!(counts_json["tags"], serde_json::json!([]));
        assert!(counts_json["total"].is_number());
        assert!(counts_json["scenarios"].is_object());
        assert!(counts_json["forms"].is_object());
        assert_eq!(
            object_keys(&counts_json["maintenance"]),
            set(&["active", "slow", "stale", "archived"])
        );
        assert!(counts_json["maintenance"]["active"].is_number());
        assert!(counts_json["maintenance"]["slow"].is_number());
        assert!(counts_json["maintenance"]["stale"].is_number());
        assert!(counts_json["maintenance"]["archived"].is_number());
        assert_eq!(
            object_keys(&counts_json["reading"]),
            set(&["unseen", "want", "tried", "in_use", "dropped"])
        );
        assert!(counts_json["reading"]["in_use"].is_number());
        assert_eq!(
            object_keys(&counts_json["cardState"]),
            set(&["done", "pending"])
        );

        let page = LibraryPage {
            retained_id: None,
            items: vec![item.clone()],
            total_count: 1,
            counts: counts.clone(),
        };
        let page_json = serde_json::to_value(&page).unwrap();
        assert_eq!(
            object_keys(&page_json),
            set(&["items", "totalCount", "counts"])
        );
        assert!(page_json["items"].is_array());
        assert!(page_json["totalCount"].is_number());
        assert_eq!(object_keys(&page_json["items"][0]), object_keys(&item_json));

        let detail = LibraryDetail {
            local_capture_sources: vec![],
            trial: None,
            item,
            what_it_is: None,
            capabilities: vec!["生成封面".to_owned()],
            problems_solved: vec!["配图慢".to_owned()],
            use_when: vec!["要做海报".to_owned()],
            not_for: vec!["写后端".to_owned()],
            how_to_try: None,
            integrates_with: vec!["Codex".to_owned()],
            alternatives_hint: vec!["other/repo".to_owned()],
            inspiration_for_fox: None,
            risks: vec!["授权不明".to_owned()],
            license: None,
            maturity: None,
            zh_friendly: None,
            keywords: vec!["封面".to_owned()],
            topics: vec!["Rust".to_owned()],
            forks_count: 0,
            readme_excerpt: None,
            github_starred: true,
            retained_locally: false,
            capture_sources: Vec::new(),
        };
        let detail_json = serde_json::to_value(&detail).unwrap();
        assert_eq!(
            object_keys(&detail_json),
            set(&[
                "id",
                "fullName",
                "htmlUrl",
                "description",
                "language",
                "starsCount",
                "starredAt",
                "pushedAt",
                "oneLiner",
                "highlight",
                "form",
                "scenarioIds",
                "readingStatus",
                "readingGroup",
                "hasCard",
                "confidence",
                "cardReview",
                "matchReasons",
                "matchScore",
                "matchStars",
                "archived",
                "whatItIs",
                "capabilities",
                "problemsSolved",
                "useWhen",
                "notFor",
                "howToTry",
                "integratesWith",
                "alternativesHint",
                "inspirationForFox",
                "risks",
                "license",
                "maturity",
                "zhFriendly",
                "keywords",
                "topics",
                "forksCount",
                "readmeExcerpt",
                "githubStarred",
                "retainedLocally",
            ])
        );
        for key in [
            "whatItIs",
            "howToTry",
            "inspirationForFox",
            "license",
            "maturity",
            "zhFriendly",
            "readmeExcerpt",
        ] {
            assert!(detail_json[key].is_null(), "{key}");
        }
        for key in [
            "capabilities",
            "problemsSolved",
            "useWhen",
            "notFor",
            "integratesWith",
            "alternativesHint",
            "risks",
            "keywords",
            "topics",
        ] {
            assert!(detail_json[key].is_array(), "{key}");
            assert!(detail_json[key][0].is_string(), "{key}");
        }
        assert!(detail_json["forksCount"].is_number());
        assert!(!detail_json.as_object().unwrap().contains_key("item"));

        let today = TodayView {
            picks: vec![sample_item(None)],
            week_new: vec![sample_item(Some(0.5))],
            counts: TodayCounts {
                total: 1,
                unseen: 1,
                week_new: 1,
                cards_pending: 0,
                cards_suggested: 1,
            },
            synced_at: None,
        };
        let today_json = serde_json::to_value(&today).unwrap();
        assert_eq!(
            object_keys(&today_json),
            set(&["picks", "weekNew", "counts", "syncedAt"])
        );
        assert!(today_json["picks"].is_array());
        assert!(today_json["weekNew"].is_array());
        assert!(today_json["syncedAt"].is_null());
        assert_eq!(
            object_keys(&today_json["picks"][0]),
            object_keys(&item_json)
        );
        assert!(today_json["weekNew"][0]["confidence"].is_number());
        assert_eq!(
            object_keys(&today_json["counts"]),
            set(&[
                "total",
                "unseen",
                "weekNew",
                "cardsPending",
                "cardsSuggested"
            ])
        );
        for key in [
            "total",
            "unseen",
            "weekNew",
            "cardsPending",
            "cardsSuggested",
        ] {
            assert!(today_json["counts"][key].is_number(), "{key}");
        }
    }

    #[test]
    fn default_query_on_3000_repos_stays_under_one_second() {
        let lab = Lab::new("bench");
        lab.with(|conn| {
            let tx = conn.transaction().unwrap();
            for index in 0..5 {
                scenario(
                    &tx,
                    &format!("scn-{index}"),
                    &format!("s{index}"),
                    &format!("场景{index}"),
                    index + 1,
                    0,
                );
            }
            scenario(&tx, "scn-empty", "empty", "空场景", 9, 0);
            scenario(&tx, "scn-arch", "arch", "归档", 10, 1);
            for index in 0..3000 {
                let mut repo = Repo::new(&format!("r{index:04}"));
                repo.starred_at = "2026-10-01T00:00:00Z".to_owned();
                repo.one_liner = Some(format!("仓库{index}的一句话"));
                if index % 17 == 0 {
                    repo.card_json = Some("{".to_owned());
                }
                repo.save(&tx);
                link(&tx, &repo.id, &format!("scn-{}", index % 5), "suggested");
            }
            tx.commit().unwrap();
        });
        let started = Instant::now();
        let page =
            list_library_view(&lab.path, &LibraryFilters::default()).expect("默认查询应成功");
        let elapsed = started.elapsed();
        let millis = elapsed.as_millis();
        eprintln!("list_library_view 3000 elapsed_ms={millis}");
        let _ = fs::write(
            std::env::temp_dir().join("fsl-07-library-view-bench.txt"),
            format!("{millis}"),
        );
        assert!(
            elapsed.as_secs_f64() < 1.0,
            "默认查询耗时 {millis} ms，超过 1 秒"
        );
        assert_eq!(page.items.len(), 80);
        assert_eq!(page.items[0].id, "r0000");
        assert_eq!(page.items[79].id, "r0079");
        assert_eq!(page.total_count, 3000);
        assert_eq!(page.counts.total, 3000);
        assert_eq!(page.counts.card_state.done, 3000);
        assert_eq!(page.counts.card_state.pending, 0);
        assert_eq!(page.counts.reading.unseen, 3000);
        assert_eq!(page.counts.scenarios.get("scn-empty"), Some(&0));
        assert!(!page.counts.scenarios.contains_key("scn-arch"));
        let bad = (0..3000).filter(|index| index % 17 == 0).count() as i64;
        assert_eq!(page.counts.forms.get("library"), Some(&(3000 - bad)));

        let mut wide = LibraryFilters::default();
        wide.limit = Some(10_000);
        let wide_page = list_library_view(&lab.path, &wide).unwrap();
        assert_eq!(wide_page.items.len(), 200);
        assert_eq!(wide_page.total_count, 3000);
    }

    #[test]
    fn imported_placeholder_cards_are_clean_in_library() {
        const SUMMARY_AWESOME: &str = "Awesome LLM Apps 是一个可运行的 LLM 应用模板集合，包含100+ AI Agent和RAG应用。每个模板均为原创、自包含的完整源代码，支持3条命令即可运行。覆盖AI Agents、多智能体团队、MCP、语音AI、RAG、微调等现代AI栈，支持Claude、Gemini、GPT、Llama等多种模型提供商。采用Apache-2.0许可证，可自由商用。";
        const SUMMARY_CHATCUT: &str = "ChatCut Agent Plugin 是一个连接 Codex 与 ChatCut 的插件，支持通过 AI 辅助编辑 ChatCut 视频项目，具体功能包括导入媒体、修改时间线、创建动态图形、生成素材、音频转录、添加字幕、导出视频以及验证编辑可见性。";
        const LINE_AWESOME: &str =
            "Awesome LLM Apps 是一个可运行的 LLM 应用模板集合，包含100+ AI Agent和RAG应用。";
        const LINE_CHATCUT: &str = "ChatCut Agent Plugin 是一个连接 Codex 与 ChatCut 的插件，支持通过 AI 辅助编辑 ChatCut 视频项目，具体功能包括导入媒体、修改时间线、创建动态图形…";
        let lab = Lab::new("legacy-card");
        lab.with(|conn| {
            for (id, summary) in [("awesome", SUMMARY_AWESOME), ("chatcut", SUMMARY_CHATCUT)] {
                let mut repo = Repo::new(id);
                repo.full_name = format!("lab/{id}");
                repo.summary = summary.to_owned();
                repo.card_json = None;
                repo.one_liner = None;
                repo.description = None;
                repo.save(conn);
            }
        });
        assert_eq!(
            crate::v2_ops::import_summary_cards(&lab.path).expect("应能导入占位卡"),
            2
        );
        lab.with(|conn| {
            let stored: String = conn
                .query_row(
                    "SELECT one_liner_zh FROM repo_ai_documents WHERE repo_id = 'awesome'",
                    [],
                    |row| row.get(0),
                )
                .expect("应能读到库里的一句话");
            let hard_cut: String = SUMMARY_AWESOME.chars().take(60).collect();
            assert_eq!(stored, hard_cut);
            assert_ne!(stored, LINE_AWESOME);
        });

        let page =
            list_library_view(&lab.path, &LibraryFilters::default()).expect("资料库应能列出");
        let item = |id: &str| {
            page.items
                .iter()
                .find(|item| item.id == id)
                .expect("应能找到仓库")
        };
        let awesome = item("awesome");
        let chatcut = item("chatcut");
        assert_eq!(awesome.one_liner.as_deref(), Some(LINE_AWESOME));
        assert_eq!(chatcut.one_liner.as_deref(), Some(LINE_CHATCUT));
        assert!(awesome.highlight.is_none());
        assert!(chatcut.highlight.is_none());
        assert!(awesome.has_card);
        assert!(chatcut.has_card);
        assert_eq!(awesome.form.as_deref(), Some("other"));
        assert_eq!(awesome.card_review.as_deref(), Some("suggested"));
        assert!((awesome.confidence.unwrap_or(0.0) - 0.4).abs() < 1e-9);

        let awesome_detail = get_library_detail(&lab.path, "awesome").expect("详情应能读取");
        let chatcut_detail = get_library_detail(&lab.path, "chatcut").expect("详情应能读取");
        for detail in [&awesome_detail, &chatcut_detail] {
            assert!(detail.capabilities.is_empty());
            assert!(detail.problems_solved.is_empty());
            assert!(detail.how_to_try.is_none());
            assert!(detail.item.highlight.is_none());
            assert!(detail.item.has_card);
        }
        assert_eq!(awesome_detail.what_it_is.as_deref(), Some(SUMMARY_AWESOME));
        assert_eq!(chatcut_detail.what_it_is.as_deref(), Some(SUMMARY_CHATCUT));
        assert_eq!(awesome_detail.item.one_liner.as_deref(), Some(LINE_AWESOME));
        assert_eq!(chatcut_detail.item.one_liner.as_deref(), Some(LINE_CHATCUT));

        let today = get_today_view(&lab.path, "2026-10-03T00:00:00Z").expect("今日应能读取");
        assert!(!today.picks.is_empty());
        for item in today.picks.iter().chain(today.week_new.iter()) {
            assert!(item.highlight.is_none());
            assert!(item.has_card);
            assert!(
                item.one_liner.as_deref() == Some(LINE_AWESOME)
                    || item.one_liner.as_deref() == Some(LINE_CHATCUT)
            );
        }

        let page_json = serde_json::to_string(&page).expect("列表应能序列化");
        let awesome_json = serde_json::to_string(&awesome_detail).expect("详情应能序列化");
        let chatcut_json = serde_json::to_string(&chatcut_detail).expect("详情应能序列化");
        let today_json = serde_json::to_string(&today).expect("今日应能序列化");
        for json in [&page_json, &awesome_json, &chatcut_json, &today_json] {
            assert_no_legacy_phrases(json);
        }
        let evidence = format!(
            "awesome.oneLiner={}\nawesome.highlight={:?}\nawesome.hasCard={}\nawesome.whatItIs={}\nawesome.capabilities={:?}\nawesome.problemsSolved={:?}\nawesome.howToTry={:?}\nawesome.confidence={:?}\nawesome.cardReview={:?}\n\nchatcut.oneLiner={}\nchatcut.highlight={:?}\nchatcut.hasCard={}\nchatcut.whatItIs={}\nchatcut.capabilities={:?}\nchatcut.problemsSolved={:?}\nchatcut.howToTry={:?}\n",
            awesome.one_liner.as_deref().unwrap_or(""),
            awesome.highlight,
            awesome.has_card,
            awesome_detail.what_it_is.as_deref().unwrap_or(""),
            awesome_detail.capabilities,
            awesome_detail.problems_solved,
            awesome_detail.how_to_try,
            awesome.confidence,
            awesome.card_review,
            chatcut.one_liner.as_deref().unwrap_or(""),
            chatcut.highlight,
            chatcut.has_card,
            chatcut_detail.what_it_is.as_deref().unwrap_or(""),
            chatcut_detail.capabilities,
            chatcut_detail.problems_solved,
            chatcut_detail.how_to_try,
        );
        fs::write(std::env::temp_dir().join("fsl-15-library.txt"), &evidence)
            .expect("应能写下核对文本");
    }

    fn assert_no_legacy_phrases(json: &str) {
        for phrase in [
            crate::card_view::LEGACY_PROBLEM,
            crate::card_view::LEGACY_CAPABILITY,
            crate::card_view::LEGACY_HOW_TO_TRY,
        ] {
            assert!(!json.contains(phrase), "不该出现「{phrase}」");
        }
    }

    fn sample_item(confidence: Option<f64>) -> LibraryItem {
        LibraryItem {
            id: "repo".to_owned(),
            full_name: "o/repo".to_owned(),
            html_url: "https://github.com/o/repo".to_owned(),
            description: None,
            language: None,
            stars_count: 0,
            starred_at: "2026-10-01T00:00:00Z".to_owned(),
            pushed_at: None,
            one_liner: None,
            highlight: None,
            form: None,
            scenario_ids: vec!["scn-a".to_owned()],
            reading_status: "in_use".to_owned(),
            reading_group: "in_use".to_owned(),
            has_card: false,
            confidence,
            card_review: None,
            match_reasons: Vec::new(),
            match_score: None,
            match_stars: None,
            archived: false,
        }
    }

    fn set(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    fn owned(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    // ───────────── 卡 37：「场景排名」读库出错时用现在的叫法 ─────────────

    #[test]
    fn the_scenario_ranking_errors_say_scenario_not_direction() {
        // 库里没有场景表：准备语句就失败
        let connection = Connection::open_in_memory().expect("应能打开内存库");
        let error = core_ranks(&connection).expect_err("没有表应失败");
        assert!(error.starts_with("场景排名准备失败："), "{error}");

        // 夹具表不带列类型，值按原样存。工具编号是文字时能读出排名……
        let connection = Connection::open_in_memory().expect("应能打开内存库");
        connection
            .execute_batch(
                "CREATE TABLE scenarios(id, sort_order);
                 CREATE TABLE entity_scenarios(entity_type, entity_id, scenario_id, status);
                 INSERT INTO scenarios VALUES ('scn-a', 1);
                 INSERT INTO entity_scenarios VALUES ('repository', '42', 'scn-a', 'suggested');",
            )
            .expect("应能建夹具");
        let ranks = core_ranks(&connection).expect("文字编号应能读");
        assert_eq!(ranks.get("42"), Some(&1));
        // ……存成整数就读成文字失败：走到「读取失败」那一句
        connection
            .execute("UPDATE entity_scenarios SET entity_id = 42", [])
            .expect("应能改夹具");
        let error = core_ranks(&connection).expect_err("整数编号读成文字应失败");
        assert!(error.starts_with("场景排名读取失败："), "{error}");
    }

    #[test]
    fn the_scenario_ranking_error_wording_in_the_source_is_the_new_one() {
        // 中间那句「场景排名失败」在测试里触发不了（query_map 在语句准备好之后不会单独失败），所以读本文件的源码来确认。
        // 只看测试模块之前的正式代码；分隔符和旧叫法都用 concat! 拼出来，免得这条测试自己把自己写进被检查的文字里。
        let source = include_str!("library_view.rs");
        let production = source
            .split(concat!("#[cfg(test)]\n", "mod tests {"))
            .next()
            .unwrap_or(source);
        for new in ["场景排名准备失败：", "场景排名失败：", "场景排名读取失败："]
        {
            assert!(production.contains(new), "少了新叫法：{new}");
        }
        for old in [
            concat!("方向", "排名准备失败"),
            concat!("方向", "排名失败"),
            concat!("方向", "排名读取失败"),
        ] {
            assert!(!source.contains(old), "还有旧叫法：{old}");
        }
    }

    // ───────────── 卡 50：相关度排序 ─────────────

    fn fields<'a>(
        full_name: &'a str,
        one_liner: &'a str,
        summary: &'a str,
        description: &'a str,
        topics_json: &'a str,
        keywords_json: &'a str,
    ) -> MatchInput<'a> {
        MatchInput {
            full_name,
            one_liner_zh: one_liner,
            summary_zh: summary,
            description,
            topics_json,
            keywords_json,
        }
    }

    fn score_term(term: &str, input: MatchInput<'_>) -> MatchScore {
        score_keyword_match(&[term.to_owned()], input)
    }

    fn search_filters(keyword: Option<&str>, sort: Option<&str>) -> LibraryFilters {
        LibraryFilters {
            card_state: Some("all".to_owned()),
            keyword: keyword.map(str::to_owned),
            sort: sort.map(str::to_owned),
            limit: Some(50),
            ..LibraryFilters::default()
        }
    }

    fn assert_match_empty(items: &[LibraryItem]) {
        for item in items {
            assert!(item.match_reasons.is_empty(), "{}", item.id);
            assert_eq!(item.match_score, None, "{}", item.id);
        }
    }

    #[test]
    fn relevance_weight_order_is_name_line_description_topic() {
        let name = score_term("zeta", fields("o/prezeta", "", "", "", "[]", "[]"));
        assert_eq!(name.score, 100);
        assert_eq!(name.reasons, owned(&["项目名"]));

        let line = score_term("zeta", fields("o/other", "含有 Zeta", "", "", "[]", "[]"));
        assert_eq!(line.score, 60);
        assert_eq!(line.reasons, owned(&["中文说明"]));

        let description = score_term("zeta", fields("o/other", "", "", "Has Zeta", "[]", "[]"));
        assert_eq!(description.score, 30);
        assert_eq!(description.reasons, owned(&["英文简介"]));

        let topic = score_term("zeta", fields("o/other", "", "", "", r#"["Zeta"]"#, "[]"));
        assert_eq!(topic.score, 20);
        assert_eq!(topic.reasons, owned(&["话题"]));
    }

    #[test]
    fn relevance_summary_scores_45_and_keywords_score_20() {
        let summary = score_term(
            "zeta",
            fields("o/other", "", "摘要里有 Zeta", "", "[]", "[]"),
        );
        assert_eq!(summary.score, 45);
        assert_eq!(summary.reasons, owned(&["中文说明"]));

        let keywords = score_term("zeta", fields("o/other", "", "", "", "[]", r#"["Zeta"]"#));
        assert_eq!(keywords.score, 20);
        assert_eq!(keywords.reasons, owned(&["话题"]));
    }

    #[test]
    fn relevance_keeps_only_the_highest_field_weight() {
        let both = score_term(
            "zeta",
            fields("o/prezeta", "", "", "zeta manual", "[]", "[]"),
        );
        assert_eq!(both.score, 100);
    }

    #[test]
    fn relevance_adds_word_start_bonus_only_at_a_boundary() {
        let boundary = score_term("note", fields("o/my-note-app", "", "", "", "[]", "[]"));
        assert_eq!(boundary.score, 120);
        let middle = score_term("note", fields("o/footnote", "", "", "", "[]", "[]"));
        assert_eq!(middle.score, 100);
        // 多字节字符紧挨分隔符：按字符切，不按下标切。
        let han = score_term("note", fields("o/笔记-note", "", "", "", "[]", "[]"));
        assert_eq!(han.score, 120);
    }

    #[test]
    fn relevance_adds_exact_repo_name_bonus() {
        let exact = score_term("react", fields("facebook/react", "", "", "", "[]", "[]"));
        assert_eq!(exact.score, 150);
        let partial = score_term(
            "react",
            fields("remix-run/react-router", "", "", "", "[]", "[]"),
        );
        assert_eq!(partial.score, 120);
    }

    #[test]
    fn relevance_sums_scores_across_terms() {
        let scored = score_keyword_match(
            &["小红书".to_owned(), "封面".to_owned()],
            fields("o/xx小红书yy", "做封面", "", "", "[]", "[]"),
        );
        assert_eq!(scored.score, 160);
        assert_eq!(scored.reasons, owned(&["项目名", "中文说明"]));
    }

    #[test]
    fn relevance_reasons_are_deduped_in_fixed_order() {
        let name_and_topic =
            score_term("zeta", fields("o/prezeta", "", "", "", r#"["zeta"]"#, "[]"));
        assert_eq!(name_and_topic.reasons, owned(&["项目名", "话题"]));

        let both_zh = score_term(
            "zeta",
            fields("o/other", "含 zeta", "zeta 的摘要", "", "[]", "[]"),
        );
        assert_eq!(both_zh.reasons, owned(&["中文说明"]));
        assert_eq!(both_zh.score, 60);
    }

    #[test]
    fn relevance_unmatched_term_scores_zero_without_error() {
        let missed = score_term(
            "没有这个词",
            fields("o/other", "填充", "摘要", "plain", "[]", "[]"),
        );
        assert_eq!(missed.score, 0);
        assert!(missed.reasons.is_empty());
    }

    #[test]
    fn relevance_bad_topic_or_keyword_json_counts_as_absent() {
        let bad = score_term("not-json", fields("o/other", "", "", "", "not-json", "[]"));
        assert_eq!(bad.score, 0);
        assert!(bad.reasons.is_empty());

        let numbers = score_term("123", fields("o/other", "", "", "", "[]", "[123]"));
        assert_eq!(numbers.score, 0);
        assert!(numbers.reasons.is_empty());

        let mixed = score_term(
            "zeta",
            fields("o/other", "", "", "", r#"[1, "zeta", 2]"#, "[3]"),
        );
        assert_eq!(mixed.score, 20);
        assert_eq!(mixed.reasons, owned(&["话题"]));

        let ignored_number = score_term("1", fields("o/other", "", "", "", r#"[1, "zeta"]"#, "[]"));
        assert_eq!(ignored_number.score, 0);

        // 一串括号、多字节紧跟反斜杠：解析失败当没有，并且不能扫很久。
        let mut hostile = String::from("[\"中文\\");
        hostile.extend(std::iter::repeat('(').take(100_000));
        let started = Instant::now();
        let hostile_score = score_term("中文", fields("o/other", "", "", "", &hostile, "not-json"));
        assert_eq!(hostile_score.score, 0);
        assert!(
            started.elapsed().as_millis() < 1_000,
            "坏 JSON 耗时 {}ms",
            started.elapsed().as_millis()
        );
    }

    #[test]
    fn relevance_matches_project_name_case_insensitively() {
        // 词在大写项目名中间：命中项目名，但不是词首，也不是仓库名整词。
        let middle = score_term(
            "widget",
            fields("Acme/FooWidgetPro", "", "", "", "[]", "[]"),
        );
        assert_eq!(middle.score, 100);
        assert_eq!(middle.reasons, owned(&["项目名"]));

        // 落在分隔符后的词首，仓库名是 Widget-Kit，不等于 widget。
        let boundary = score_term("widget", fields("Acme/Widget-Kit", "", "", "", "[]", "[]"));
        assert_eq!(boundary.score, 120);
        assert_eq!(boundary.reasons, owned(&["项目名"]));
    }

    #[test]
    fn keyword_terms_keeps_at_most_four_after_known_word_splits() {
        assert_eq!(
            keyword_terms("aa bb cc dd ee"),
            vec![
                "aa".to_owned(),
                "bb".to_owned(),
                "cc".to_owned(),
                "dd".to_owned()
            ]
        );
        // 连写的已知任务词先拆开，再和后面的词一起数，第五个丢掉。
        assert_eq!(
            split_known_words("小红书封面"),
            vec!["小红书".to_owned(), "封面".to_owned()]
        );
        assert_eq!(
            keyword_terms("小红书封面 aa bb cc"),
            vec![
                "小红书".to_owned(),
                "封面".to_owned(),
                "aa".to_owned(),
                "bb".to_owned()
            ]
        );
    }

    #[test]
    fn relevance_reasons_list_every_hit_field_in_fixed_order() {
        let all = score_term(
            "zeta",
            fields(
                "o/zeta-tool",
                "含 zeta",
                "",
                "has zeta",
                r#"["zeta"]"#,
                "[]",
            ),
        );
        assert_eq!(
            all.reasons,
            owned(&["项目名", "中文说明", "英文简介", "话题"])
        );
    }

    #[test]
    fn relevance_topic_and_keyword_match_by_contains() {
        let topic = score_term(
            "learning",
            fields("o/other", "", "", "", r#"["machine-learning"]"#, "[]"),
        );
        assert_eq!(topic.score, 20);
        assert_eq!(topic.reasons, owned(&["话题"]));

        let keywords = score_term(
            "learning",
            fields("o/other", "", "", "", "[]", r#"["deep-learning-kit"]"#),
        );
        assert_eq!(keywords.score, 20);
        assert_eq!(keywords.reasons, owned(&["话题"]));
    }

    #[test]
    fn relevance_word_start_bonus_applies_at_full_name_start() {
        // remix 在 full_name 开头；仓库名是 react-router，没有整词加分。
        let started = score_term(
            "remix",
            fields("remix-run/react-router", "", "", "", "[]", "[]"),
        );
        assert_eq!(started.score, 120);
        assert_eq!(started.reasons, owned(&["项目名"]));
    }

    #[test]
    fn relevance_word_start_bonus_accepts_any_boundary_occurrence() {
        // 第一处在 foot 里面，第二处在连字符后面。
        let later = score_term("note", fields("o/footnote-note", "", "", "", "[]", "[]"));
        assert_eq!(later.score, 120);
        // 第一处就是词首。
        let earlier = score_term("note", fields("o/note-footnote", "", "", "", "[]", "[]"));
        assert_eq!(earlier.score, 120);
        // 两处都在词中间。
        let neither = score_term("note", fields("o/footnote-xnote", "", "", "", "[]", "[]"));
        assert_eq!(neither.score, 100);
    }

    #[test]
    fn relevance_sort_orders_name_then_zh_then_description_then_topic() {
        let lab = Lab::new("rank-order");
        lab.with(|conn| {
            let mut name = Repo::new("name");
            name.full_name = "o/prezeta".to_owned();
            name.one_liner = Some("填充".to_owned());
            name.save(conn);
            let mut zh = Repo::new("zh");
            zh.full_name = "o/zh".to_owned();
            zh.one_liner = Some("含有 zeta".to_owned());
            zh.summary = "摘要".to_owned();
            zh.save(conn);
            let mut en = Repo::new("en");
            en.full_name = "o/en".to_owned();
            en.description = Some("has zeta".to_owned());
            en.one_liner = Some("填充".to_owned());
            en.save(conn);
            let mut topic = Repo::new("topic");
            topic.full_name = "o/topic".to_owned();
            topic.topics_json = r#"["Zeta"]"#.to_owned();
            topic.one_liner = Some("填充".to_owned());
            topic.save(conn);
        });
        let page = list_library_view(&lab.path, &search_filters(Some("Zeta"), Some("relevance")))
            .expect("相关度查询应成功");
        assert_eq!(
            page.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["name", "zh", "en", "topic"]
        );
        let reasons: Vec<_> = page
            .items
            .iter()
            .map(|item| item.match_reasons.clone())
            .collect();
        assert_eq!(
            reasons,
            vec![
                owned(&["项目名"]),
                owned(&["中文说明"]),
                owned(&["英文简介"]),
                owned(&["话题"]),
            ]
        );
        let scores: Vec<_> = page.items.iter().map(|item| item.match_score).collect();
        assert_eq!(scores, vec![Some(100), Some(60), Some(30), Some(20)]);
    }

    #[test]
    fn relevance_breaks_ties_by_stars_then_starred_at_then_id() {
        let lab = Lab::new("rank-ties");
        lab.with(|conn| {
            for (id, stars, starred_at) in [
                ("s-high", 9, "2026-01-01T00:00:00Z"),
                ("s-low", 1, "2026-09-01T00:00:00Z"),
                ("t-new", 5, "2026-08-01T00:00:00Z"),
                ("t-old", 5, "2026-02-01T00:00:00Z"),
                ("a", 4, "2026-04-01T00:00:00Z"),
                ("b", 4, "2026-04-01T00:00:00Z"),
            ] {
                let mut repo = Repo::new(id);
                repo.description = Some("has zeta".to_owned());
                repo.one_liner = Some("填充".to_owned());
                repo.stars = stars;
                repo.starred_at = starred_at.to_owned();
                repo.save(conn);
            }
        });
        let ids = page_ids(&lab.path, search_filters(Some("zeta"), Some("relevance")));
        assert_eq!(ids, owned(&["s-high", "t-new", "t-old", "a", "b", "s-low"]));
        let high = ids.iter().position(|id| id == "s-high").unwrap();
        let low = ids.iter().position(|id| id == "s-low").unwrap();
        assert!(high < low, "星数多的应在前");
        let newer = ids.iter().position(|id| id == "t-new").unwrap();
        let older = ids.iter().position(|id| id == "t-old").unwrap();
        assert!(newer < older, "星数相同时收藏时间新的应在前");
        let first = ids.iter().position(|id| id == "a").unwrap();
        let second = ids.iter().position(|id| id == "b").unwrap();
        assert!(first < second, "星数和收藏时间都相同时 id 小的应在前");
    }

    #[test]
    fn relevance_paginates_after_sorting() {
        let lab = Lab::new("rank-page");
        lab.with(|conn| {
            for index in 1..=6 {
                let mut repo = Repo::new(&format!("p{index}"));
                repo.description = Some("has zeta".to_owned());
                repo.stars = index;
                repo.one_liner = Some("填充".to_owned());
                repo.save(conn);
            }
            let mut nope = Repo::new("nope");
            nope.one_liner = Some("填充".to_owned());
            nope.save(conn);
        });
        let mut full = search_filters(Some("zeta"), Some("relevance"));
        full.limit = Some(10);
        let full_page = list_library_view(&lab.path, &full).expect("整页应成功");
        assert_eq!(full_page.total_count, 6);
        let all = page_ids(&lab.path, full);
        assert_eq!(all, owned(&["p6", "p5", "p4", "p3", "p2", "p1"]));

        let mut paged = Vec::new();
        for offset in [0_i64, 2, 4] {
            let mut filters = search_filters(Some("zeta"), Some("relevance"));
            filters.limit = Some(2);
            filters.offset = Some(offset);
            let page = list_library_view(&lab.path, &filters).expect("分页应成功");
            assert_eq!(page.total_count, 6, "offset {offset}");
            paged.extend(page.items.into_iter().map(|item| item.id));
        }
        assert_eq!(paged, all);
    }

    #[test]
    fn relevance_without_keyword_falls_back_to_starred() {
        let lab = Lab::new("rank-empty");
        lab.with(|conn| {
            let mut new_repo = Repo::new("new");
            new_repo.stars = 1;
            new_repo.starred_at = "2026-09-01T00:00:00Z".to_owned();
            new_repo.save(conn);
            let mut mid = Repo::new("mid");
            mid.stars = 100;
            mid.starred_at = "2026-05-01T00:00:00Z".to_owned();
            mid.save(conn);
            let mut old = Repo::new("old");
            old.stars = 50;
            old.starred_at = "2026-01-01T00:00:00Z".to_owned();
            old.save(conn);
        });
        let starred = page_ids(&lab.path, search_filters(None, Some("starred")));
        assert_eq!(starred, owned(&["new", "mid", "old"]));
        for keyword in [None, Some(""), Some("   "), Some(" \t\n ")] {
            let page = list_library_view(&lab.path, &search_filters(keyword, Some("relevance")))
                .unwrap_or_else(|error| panic!("空关键词不应报错：{error}；keyword={keyword:?}"));
            let ids: Vec<_> = page.items.into_iter().map(|item| item.id).collect();
            assert_eq!(ids, starred, "{keyword:?}");
            let again = list_library_view(&lab.path, &search_filters(keyword, Some("relevance")))
                .expect("应能再查一次");
            assert_match_empty(&again.items);
        }
    }

    #[test]
    fn other_sorts_ignore_relevance_when_keyword_is_set() {
        let lab = Lab::new("rank-other-sorts");
        lab.with(|conn| {
            let mut name = Repo::new("name");
            name.full_name = "o/alpha-tool".to_owned();
            name.one_liner = Some("填充".to_owned());
            name.stars = 10;
            name.starred_at = "2026-01-01T00:00:00Z".to_owned();
            name.pushed_at = Some("2026-01-01T00:00:00Z".to_owned());
            name.save(conn);
            let mut line = Repo::new("line");
            line.full_name = "o/line".to_owned();
            line.one_liner = Some("有 alpha".to_owned());
            line.stars = 50;
            line.starred_at = "2026-06-01T00:00:00Z".to_owned();
            line.pushed_at = Some("2026-03-01T00:00:00Z".to_owned());
            line.save(conn);
            let mut desc = Repo::new("desc");
            desc.full_name = "o/desc".to_owned();
            desc.description = Some("Alpha here".to_owned());
            desc.one_liner = Some("填充".to_owned());
            desc.stars = 5;
            desc.starred_at = "2026-03-01T00:00:00Z".to_owned();
            desc.pushed_at = None;
            desc.save(conn);
            let mut topic = Repo::new("topic");
            topic.full_name = "o/topic".to_owned();
            topic.topics_json = r#"["alpha"]"#.to_owned();
            topic.one_liner = Some("填充".to_owned());
            topic.stars = 80;
            topic.starred_at = "2026-09-01T00:00:00Z".to_owned();
            topic.pushed_at = Some("2026-08-01T00:00:00Z".to_owned());
            topic.save(conn);
        });
        let cases = [
            ("starred", vec!["topic", "line", "desc", "name"]),
            ("stars", vec!["topic", "line", "name", "desc"]),
            ("updated", vec!["topic", "line", "name", "desc"]),
        ];
        for (sort, expected) in cases {
            let page = list_library_view(&lab.path, &search_filters(Some("alpha"), Some(sort)))
                .expect("查询应成功");
            let ids: Vec<_> = page.items.iter().map(|item| item.id.clone()).collect();
            assert_eq!(ids, owned(&expected), "{sort}");
            assert_match_empty(&page.items);
        }
    }

    #[test]
    fn unknown_sort_is_still_rejected() {
        let lab = Lab::new("rank-bad-sort");
        let error = list_library_view(&lab.path, &search_filters(Some("alpha"), Some("foo")))
            .expect_err("不认识的排序应失败");
        assert_eq!(error, "排序方式无效");
    }

    #[test]
    fn relevance_returns_the_same_rows_as_starred_for_keyword_matches() {
        let lab = Lab::new("rank-same-rows");
        lab.with(|conn| {
            let mut name = Repo::new("name");
            name.full_name = "Alpha/Widget".to_owned();
            name.one_liner = Some("填充".to_owned());
            name.save(conn);
            let mut desc = Repo::new("desc");
            desc.description = Some("描述专用".to_owned());
            desc.one_liner = Some("填充".to_owned());
            desc.save(conn);
            let mut line = Repo::new("line");
            line.one_liner = Some("一句话专用".to_owned());
            line.save(conn);
            let mut summary = Repo::new("summary");
            summary.summary = "摘要专用".to_owned();
            summary.one_liner = Some("填充".to_owned());
            summary.save(conn);
            let mut keywords = Repo::new("keywords");
            keywords.keywords_json = r#"["关键词专用"]"#.to_owned();
            keywords.one_liner = Some("填充".to_owned());
            keywords.save(conn);
            let mut topics = Repo::new("topics");
            topics.topics_json = r#"["主题专用"]"#.to_owned();
            topics.one_liner = Some("填充".to_owned());
            topics.save(conn);
            let mut both = Repo::new("both");
            both.full_name = "foo/xiaohongshu-tool".to_owned();
            both.description = Some("批量生成封面".to_owned());
            both.one_liner = Some("填充".to_owned());
            both.save(conn);
            let mut only_one = Repo::new("only-one");
            only_one.description = Some("只和封面有关".to_owned());
            only_one.one_liner = Some("填充".to_owned());
            only_one.save(conn);
            let mut compound = Repo::new("compound");
            compound.full_name = "foo/xhs-helper".to_owned();
            compound.description = Some("做小红书笔记和封面图".to_owned());
            compound.one_liner = Some("填充".to_owned());
            compound.save(conn);
            let mut compound_other = Repo::new("compound-other");
            compound_other.description = Some("只做小红书运营".to_owned());
            compound_other.one_liner = Some("填充".to_owned());
            compound_other.save(conn);
            let mut split_rank = Repo::new("split-rank");
            split_rank.full_name = "o/xx小红书yy".to_owned();
            split_rank.description = Some("做封面".to_owned());
            split_rank.one_liner = Some("填充".to_owned());
            split_rank.save(conn);
            let mut literal = Repo::new("literal");
            literal.full_name = "o/100%_pure".to_owned();
            literal.save(conn);
            let mut other = Repo::new("other-escape");
            other.full_name = "o/100XYpure".to_owned();
            other.save(conn);
            let mut plain = Repo::new("plain");
            plain.full_name = "o/plain".to_owned();
            plain.save(conn);
            let mut numeric = Repo::new("numjson");
            numeric.keywords_json = "[123]".to_owned();
            numeric.full_name = "o/numjson".to_owned();
            numeric.one_liner = Some("填充".to_owned());
            numeric.save(conn);
        });

        let cases = [
            ("wIdGeT", vec!["name"]),
            ("描述专用", vec!["desc"]),
            ("一句话专用", vec!["line"]),
            ("摘要专用", vec!["summary"]),
            ("关键词专用", vec!["keywords"]),
            ("主题专用", vec!["topics"]),
            ("xiaohongshu 封面", vec!["both"]),
            ("封面 xiaohongshu", vec!["both"]),
            ("  xiaohongshu   封面  ", vec!["both"]),
            ("封面", vec!["both", "compound", "only-one", "split-rank"]),
            ("小红书封面", vec!["compound", "split-rank"]),
            ("小红书火箭封面", vec![]),
            ("%", vec!["literal"]),
            ("_", vec!["literal"]),
            ("100%_pure", vec!["literal"]),
            ("123", vec!["numjson"]),
        ];
        for (keyword, expected) in cases {
            let mut starred_ids =
                page_ids(&lab.path, search_filters(Some(keyword), Some("starred")));
            let ranked =
                list_library_view(&lab.path, &search_filters(Some(keyword), Some("relevance")))
                    .unwrap_or_else(|error| panic!("{keyword} 相关度查询失败：{error}"));
            let mut ranked_ids: Vec<_> = ranked.items.iter().map(|item| item.id.clone()).collect();
            starred_ids.sort();
            ranked_ids.sort();
            assert_eq!(
                ranked_ids, starred_ids,
                "{keyword} 出现的记录应与收藏时间排序相同"
            );
            // 原有字面命中一个都不能少。双向扩展只增加另外两种写法的项目。
            let direct = ranked
                .items
                .iter()
                .filter(|r| !r.match_reasons.iter().any(|v| v.starts_with("匹配")))
                .map(|r| r.id.clone())
                .collect::<Vec<_>>();
            let mut direct = direct;
            direct.sort();
            assert_eq!(direct, owned(&expected), "{keyword}");
            if keyword.contains("xiaohongshu") || keyword == "小红书封面" {
                assert_eq!(
                    ranked_ids,
                    owned(&["both", "compound", "split-rank"]),
                    "{keyword}"
                );
            } else {
                assert_eq!(ranked_ids, owned(&expected), "{keyword}");
            }
        }

        let widget = list_library_view(
            &lab.path,
            &search_filters(Some("wIdGeT"), Some("relevance")),
        )
        .unwrap();
        let name = widget.items.iter().find(|item| item.id == "name").unwrap();
        assert_eq!(name.match_reasons, owned(&["项目名"]));
        assert_eq!(name.match_score, Some(150));

        let split = list_library_view(
            &lab.path,
            &search_filters(Some("小红书封面"), Some("relevance")),
        )
        .unwrap();
        let split_rank = split
            .items
            .iter()
            .find(|item| item.id == "split-rank")
            .unwrap();
        assert_eq!(split_rank.match_reasons, owned(&["项目名", "英文简介"]));
        assert_eq!(split_rank.match_score, Some(130));

        let numeric =
            list_library_view(&lab.path, &search_filters(Some("123"), Some("relevance"))).unwrap();
        let numjson = numeric
            .items
            .iter()
            .find(|item| item.id == "numjson")
            .unwrap();
        assert_eq!(numjson.match_score, Some(0));
        assert!(numjson.match_reasons.is_empty());
    }

    #[test]
    fn relevance_keeps_filter_set_and_counts() {
        let lab = Lab::new("rank-filters");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            let mut high = Repo::new("high");
            high.full_name = "o/专用词工具".to_owned();
            high.one_liner = Some("填充".to_owned());
            high.reading = Some("want_to_try".to_owned());
            high.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            high.stars = 10;
            high.save(conn);
            link(conn, "high", "scn-a", "suggested");

            let mut low = Repo::new("low");
            low.description = Some("这里有专用词".to_owned());
            low.one_liner = Some("填充".to_owned());
            low.reading = Some("watching".to_owned());
            low.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            low.stars = 1;
            low.save(conn);
            link(conn, "low", "scn-a", "suggested");

            let mut zero = Repo::new("zero");
            zero.full_name = "o/zero".to_owned();
            zero.keywords_json = "not-json-专用词".to_owned();
            zero.one_liner = Some("填充".to_owned());
            zero.summary = "摘要".to_owned();
            zero.reading = Some("want_to_try".to_owned());
            zero.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            zero.save(conn);
            link(conn, "zero", "scn-a", "suggested");

            let mut wrong_form = Repo::new("wrong-form");
            wrong_form.description = Some("这里有专用词".to_owned());
            wrong_form.one_liner = Some("填充".to_owned());
            wrong_form.reading = Some("want_to_try".to_owned());
            wrong_form.card_json = Some(r#"{"form":"app"}"#.to_owned());
            wrong_form.save(conn);
            link(conn, "wrong-form", "scn-a", "suggested");

            let mut wrong_reading = Repo::new("wrong-reading");
            wrong_reading.description = Some("这里有专用词".to_owned());
            wrong_reading.one_liner = Some("填充".to_owned());
            wrong_reading.reading = Some("unread".to_owned());
            wrong_reading.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            wrong_reading.save(conn);
            link(conn, "wrong-reading", "scn-a", "suggested");

            let mut wrong_keyword = Repo::new("wrong-keyword");
            wrong_keyword.one_liner = Some("填充".to_owned());
            wrong_keyword.reading = Some("want_to_try".to_owned());
            wrong_keyword.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            wrong_keyword.save(conn);
            link(conn, "wrong-keyword", "scn-a", "suggested");

            let mut wrong_scenario = Repo::new("wrong-scenario");
            wrong_scenario.description = Some("这里有专用词".to_owned());
            wrong_scenario.one_liner = Some("填充".to_owned());
            wrong_scenario.reading = Some("want_to_try".to_owned());
            wrong_scenario.card_json = Some(r#"{"form":"skill"}"#.to_owned());
            wrong_scenario.save(conn);
        });
        let mut filters = search_filters(Some("专用词"), None);
        filters.scenario = Some("scn-a".to_owned());
        filters.reading = Some("want".to_owned());
        filters.form = Some("skill".to_owned());
        let mut relevance = filters.clone();
        relevance.sort = Some("relevance".to_owned());
        let starred = list_library_view(&lab.path, &filters).expect("收藏时间查询应成功");
        let ranked = list_library_view(&lab.path, &relevance).expect("相关度查询应成功");
        let mut starred_ids: Vec<_> = starred.items.iter().map(|item| item.id.clone()).collect();
        let mut ranked_ids: Vec<_> = ranked.items.iter().map(|item| item.id.clone()).collect();
        starred_ids.sort();
        ranked_ids.sort();
        assert_eq!(ranked_ids, owned(&["high", "low", "zero"]));
        assert_eq!(ranked_ids, starred_ids);
        assert_eq!(ranked.total_count, starred.total_count);
        assert_eq!(ranked.total_count, 3);
        assert_eq!(ranked.counts, starred.counts);
        assert_eq!(ranked.counts.reading.want, 3);
        let zero = ranked.items.iter().find(|item| item.id == "zero").unwrap();
        assert_eq!(zero.match_score, Some(0));
        assert!(zero.match_reasons.is_empty());
    }

    #[test]
    fn today_and_detail_leave_match_fields_empty() {
        let lab = Lab::new("rank-other-views");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.full_name = "o/zeta-tool".to_owned();
            repo.one_liner = Some("含 zeta".to_owned());
            repo.starred_at = "2026-10-09T00:00:00Z".to_owned();
            repo.save(conn);
        });
        let today = get_today_view(&lab.path, "2026-10-10T00:00:00Z").expect("今日应成功");
        assert!(today.picks.iter().any(|item| item.id == "repo"));
        assert!(today.week_new.iter().any(|item| item.id == "repo"));
        for item in today.picks.iter().chain(today.week_new.iter()) {
            assert!(item.match_reasons.is_empty(), "{}", item.id);
            assert_eq!(item.match_score, None, "{}", item.id);
        }
        let detail = get_library_detail(&lab.path, "repo").expect("详情应成功");
        assert!(detail.item.match_reasons.is_empty());
        assert_eq!(detail.item.match_score, None);
    }

    #[test]
    fn library_item_serializes_empty_match_fields() {
        let json = serde_json::to_string(&sample_item(None)).expect("应能序列化");
        assert!(json.contains("\"matchReasons\":[]"), "{json}");
        assert!(json.contains("\"matchScore\":null"), "{json}");

        let lab = Lab::new("rank-json");
        lab.with(|conn| {
            Repo::new("repo").save(conn);
        });
        let page = list_library_view(&lab.path, &search_filters(None, Some("starred")))
            .expect("列表应成功");
        let item_json = serde_json::to_string(&page.items[0]).expect("条目应能序列化");
        assert!(item_json.contains("\"matchReasons\":[]"), "{item_json}");
        assert!(item_json.contains("\"matchScore\":null"), "{item_json}");
    }

    // ───────────── 卡 51：匹配度档位 ─────────────

    /// 同一个词只落在一个字段上：项目名 / 中文一句话 / 英文简介 / 话题。
    fn save_zeta_ladder(conn: &Connection) {
        let mut name = Repo::new("name");
        name.full_name = "o/prezeta".to_owned();
        name.one_liner = Some("填充".to_owned());
        name.save(conn);
        let mut zh = Repo::new("zh");
        zh.one_liner = Some("含有 zeta".to_owned());
        zh.save(conn);
        let mut en = Repo::new("en");
        en.description = Some("has zeta".to_owned());
        en.one_liner = Some("填充".to_owned());
        en.save(conn);
        let mut topic = Repo::new("topic");
        topic.topics_json = r#"["Zeta"]"#.to_owned();
        topic.one_liner = Some("填充".to_owned());
        topic.save(conn);
    }

    #[test]
    fn match_stars_boundaries_follow_average_score() {
        let cases = [
            (150, 1, 4),
            (100, 1, 4),
            (99, 1, 3),
            (60, 1, 3),
            (59, 1, 2),
            (30, 1, 2),
            (29, 1, 1),
            (0, 1, 1),
            (200, 2, 4),
            (199, 2, 3),
            (120, 2, 3),
            (119, 2, 2),
            (60, 2, 2),
            (59, 2, 1),
            (400, 4, 4),
            (399, 4, 3),
            (240, 4, 3),
            (239, 4, 2),
            (120, 4, 2),
            (119, 4, 1),
            // 词项个数为 0 时至少按 1 算，不能因为 100 * 0 = 0 变成 4 档。
            (0, 0, 1),
            (99, 0, 3),
            (100, 0, 4),
        ];
        for (score, term_count, stars) in cases {
            assert_eq!(
                match_stars(score, term_count),
                stars,
                "score={score} n={term_count}"
            );
        }
    }

    #[test]
    fn relevance_match_stars_follow_the_hit_field() {
        let lab = Lab::new("stars-fields");
        lab.with(|conn| save_zeta_ladder(conn));
        let page = list_library_view(&lab.path, &search_filters(Some("zeta"), Some("relevance")))
            .expect("相关度查询应成功");
        let got: Vec<_> = page
            .items
            .iter()
            .map(|item| {
                (
                    item.id.as_str(),
                    item.match_stars,
                    item.match_reasons.clone(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("name", Some(4), owned(&["项目名"])),
                ("zh", Some(3), owned(&["中文说明"])),
                ("en", Some(2), owned(&["英文简介"])),
                ("topic", Some(1), owned(&["话题"])),
            ]
        );
    }

    #[test]
    fn relevance_match_stars_for_summary_keyword_and_zero() {
        let lab = Lab::new("stars-bands");
        lab.with(|conn| {
            let mut summary = Repo::new("sumhit");
            summary.one_liner = Some("填充".to_owned());
            summary.summary = "摘要里有 zeta".to_owned();
            summary.save(conn);
            let mut keywords = Repo::new("kwhit");
            keywords.one_liner = Some("填充".to_owned());
            keywords.keywords_json = r#"["zeta"]"#.to_owned();
            keywords.save(conn);
            let mut zero = Repo::new("zerohit");
            zero.one_liner = Some("填充".to_owned());
            zero.keywords_json = "not-json-zeta".to_owned();
            zero.save(conn);
        });
        let page = list_library_view(&lab.path, &search_filters(Some("zeta"), Some("relevance")))
            .expect("相关度查询应成功");
        let by_id = |id: &str| page.items.iter().find(|item| item.id == id).unwrap();
        let summary = by_id("sumhit");
        assert_eq!(summary.match_score, Some(45));
        assert_eq!(summary.match_stars, Some(2));
        let keywords = by_id("kwhit");
        assert_eq!(keywords.match_score, Some(20));
        assert_eq!(keywords.match_stars, Some(1));
        let zero = by_id("zerohit");
        assert_eq!(zero.match_score, Some(0));
        assert!(zero.match_reasons.is_empty());
        assert_eq!(zero.match_stars, Some(1));
    }

    #[test]
    fn relevance_match_stars_average_two_terms() {
        let lab = Lab::new("stars-average");
        lab.with(|conn| {
            let mut mixed = Repo::new("mixed");
            mixed.full_name = "o/my-note-app".to_owned();
            mixed.one_liner = Some("填充".to_owned());
            mixed.topics_json = r#"["quill"]"#.to_owned();
            mixed.save(conn);
            let mut topics = Repo::new("topics");
            topics.full_name = "o/plainbox".to_owned();
            topics.one_liner = Some("填充".to_owned());
            topics.topics_json = r#"["note","quill"]"#.to_owned();
            topics.save(conn);
        });
        let page = list_library_view(
            &lab.path,
            &search_filters(Some("note quill"), Some("relevance")),
        )
        .expect("相关度查询应成功");
        let mixed = page.items.iter().find(|item| item.id == "mixed").unwrap();
        assert_eq!(mixed.match_score, Some(140));
        assert_eq!(mixed.match_stars, Some(3));
        let topics = page.items.iter().find(|item| item.id == "topics").unwrap();
        assert_eq!(topics.match_score, Some(40));
        assert_eq!(topics.match_stars, Some(1));
    }

    #[test]
    fn match_stars_ignores_empty_terms() {
        let with_empty = score_keyword_match(
            &["note".to_owned(), String::new()],
            fields("o/my-note-app", "", "", "", "[]", "[]"),
        );
        let only = score_keyword_match(
            &["note".to_owned()],
            fields("o/my-note-app", "", "", "", "[]", "[]"),
        );
        assert_eq!(with_empty.stars, only.stars);
        assert_eq!(with_empty.score, only.score);
        assert_eq!(with_empty.stars, 4);
    }

    #[test]
    fn match_stars_absent_unless_relevance_with_keyword() {
        let lab = Lab::new("stars-absent");
        lab.with(|conn| {
            let mut repo = Repo::new("hit");
            repo.description = Some("has zeta".to_owned());
            repo.one_liner = Some("填充".to_owned());
            repo.stars = 3;
            repo.starred_at = "2026-06-01T00:00:00Z".to_owned();
            repo.pushed_at = Some("2026-08-01T00:00:00Z".to_owned());
            repo.save(conn);
        });
        for sort in ["starred", "stars", "updated"] {
            let page = list_library_view(&lab.path, &search_filters(Some("zeta"), Some(sort)))
                .unwrap_or_else(|error| panic!("{sort} 查询失败：{error}"));
            assert!(
                page.items.iter().any(|item| item.id == "hit"),
                "{sort} 应能查到这条"
            );
            for item in &page.items {
                assert_eq!(item.match_stars, None, "{sort} {}", item.id);
            }
        }
        for keyword in [None, Some(""), Some("   "), Some(" \t\n ")] {
            let page = list_library_view(&lab.path, &search_filters(keyword, Some("relevance")))
                .unwrap_or_else(|error| panic!("空关键词不应报错：{error}"));
            assert!(
                page.items.iter().any(|item| item.id == "hit"),
                "{keyword:?} 应仍列出这条"
            );
            for item in &page.items {
                assert_eq!(item.match_stars, None, "{keyword:?} {}", item.id);
            }
        }
    }

    #[test]
    fn today_and_detail_leave_match_stars_empty() {
        let lab = Lab::new("stars-other-views");
        lab.with(|conn| {
            let mut repo = Repo::new("repo");
            repo.full_name = "o/zeta-tool".to_owned();
            repo.one_liner = Some("含 zeta".to_owned());
            repo.starred_at = "2026-10-09T00:00:00Z".to_owned();
            repo.save(conn);
        });
        let today = get_today_view(&lab.path, "2026-10-10T00:00:00Z").expect("今日应成功");
        assert!(today.picks.iter().any(|item| item.id == "repo"));
        assert!(today.week_new.iter().any(|item| item.id == "repo"));
        for item in today.picks.iter().chain(today.week_new.iter()) {
            assert_eq!(item.match_stars, None, "{}", item.id);
        }
        let detail = get_library_detail(&lab.path, "repo").expect("详情应成功");
        assert_eq!(detail.item.match_stars, None);
    }

    #[test]
    fn library_item_serializes_match_stars() {
        let empty = serde_json::to_value(sample_item(None)).expect("应能序列化");
        assert!(empty.get("match_stars").is_none(), "{empty}");
        assert!(empty["matchStars"].is_null(), "{empty}");

        let mut scored = sample_item(None);
        scored.match_stars = Some(3);
        let json = serde_json::to_value(&scored).expect("应能序列化");
        assert!(json.get("match_stars").is_none(), "{json}");
        assert_eq!(json["matchStars"], 3);
        assert!(json["matchStars"].is_number());

        let lab = Lab::new("stars-json");
        lab.with(|conn| {
            let mut repo = Repo::new("name");
            repo.full_name = "o/prezeta".to_owned();
            repo.one_liner = Some("填充".to_owned());
            repo.save(conn);
        });
        let page = list_library_view(&lab.path, &search_filters(Some("zeta"), Some("relevance")))
            .expect("相关度查询应成功");
        let item_json = serde_json::to_value(&page.items[0]).expect("条目应能序列化");
        assert!(item_json.get("match_stars").is_none(), "{item_json}");
        assert_eq!(item_json["matchStars"], 4);
        assert!(item_json["matchStars"].is_number());
    }

    #[test]
    fn relevance_match_stars_never_increase_down_the_list() {
        let lab = Lab::new("stars-mono");
        lab.with(|conn| save_zeta_ladder(conn));
        let page = list_library_view(&lab.path, &search_filters(Some("zeta"), Some("relevance")))
            .expect("相关度查询应成功");
        let stars: Vec<u8> = page
            .items
            .iter()
            .map(|item| item.match_stars.expect("相关度结果应有档位"))
            .collect();
        assert!(stars.len() >= 2, "{stars:?}");
        let mut distinct = stars.clone();
        distinct.sort();
        distinct.dedup();
        assert!(distinct.len() >= 2, "至少两档才看得出会不会变大：{stars:?}");
        for pair in stars.windows(2) {
            assert!(pair[1] <= pair[0], "往下档位变大了：{stars:?}");
        }
    }

    // ───────────── 卡 49：维护状态 ─────────────

    const MAINT_NOW: &str = "2026-10-22T12:00:00Z";

    fn maint_filters(maintenance: Option<&str>) -> LibraryFilters {
        LibraryFilters {
            card_state: Some("all".to_owned()),
            maintenance: maintenance.map(str::to_owned),
            limit: Some(50),
            ..LibraryFilters::default()
        }
    }

    fn maint_page(path: &Path, filters: LibraryFilters) -> LibraryPage {
        list_library_view_at(path, &filters, MAINT_NOW).expect("维护状态查询应成功")
    }

    fn maint_ids(path: &Path, maintenance: Option<&str>) -> Vec<String> {
        maint_page(path, maint_filters(maintenance))
            .items
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    fn sorted_ids(mut ids: Vec<String>) -> Vec<String> {
        ids.sort();
        ids
    }

    fn card_form(form: &str) -> String {
        format!(r#"{{"form":"{form}"}}"#)
    }

    /// 固定 now = 2026-10-22T12:00:00Z 的边界仓库。每个 pushed_at 一条。
    fn seed_boundary(conn: &mut Connection) {
        let rows: &[(&str, Option<&str>)] = &[
            ("at-now", Some(MAINT_NOW)),
            ("future", Some("2026-10-23T12:00:00Z")),
            ("d90", Some("2026-07-24T12:00:00Z")),
            ("d90-plus", Some("2026-07-24T11:59:59Z")),
            ("d365", Some("2025-10-22T12:00:00Z")),
            ("d365-plus", Some("2025-10-22T11:59:59Z")),
            ("years", Some("2021-10-22T12:00:00Z")),
            ("null-at", None),
            ("empty-at", Some("")),
            ("blank-at", Some("   ")),
            ("bad-at", Some("not-a-date")),
        ];
        for (id, pushed) in rows {
            let mut repo = Repo::new(id);
            repo.pushed_at = pushed.map(str::to_owned);
            repo.save(conn);
        }
    }

    fn tier_of(
        active: &BTreeSet<String>,
        slow: &BTreeSet<String>,
        stale: &BTreeSet<String>,
        id: &str,
    ) -> Option<&'static str> {
        let hits = [active.contains(id), slow.contains(id), stale.contains(id)]
            .iter()
            .filter(|hit| **hit)
            .count();
        assert!(hits <= 1, "{id} 同时落在 {hits} 档");
        if active.contains(id) {
            Some("active")
        } else if slow.contains(id) {
            Some("slow")
        } else if stale.contains(id) {
            Some("stale")
        } else {
            None
        }
    }

    #[test]
    fn maintenance_boundary_table() {
        assert_eq!(MAINTENANCE_ACTIVE_DAYS, 90);
        assert_eq!(MAINTENANCE_STALE_DAYS, 365);
        let lab = Lab::new("maint-boundary");
        lab.with(seed_boundary);
        let active: BTreeSet<String> = maint_ids(&lab.path, Some("active")).into_iter().collect();
        let slow: BTreeSet<String> = maint_ids(&lab.path, Some("slow")).into_iter().collect();
        let stale: BTreeSet<String> = maint_ids(&lab.path, Some("stale")).into_iter().collect();
        let expect = [
            ("at-now", Some("active")),
            ("future", Some("active")),
            ("d90", Some("active")),
            ("d90-plus", Some("slow")),
            ("d365", Some("slow")),
            ("d365-plus", Some("stale")),
            ("years", Some("stale")),
            ("null-at", None),
            ("empty-at", None),
            ("blank-at", None),
            ("bad-at", None),
        ];
        for (id, tier) in expect {
            assert_eq!(tier_of(&active, &slow, &stale, id), tier, "{id}");
        }
        let all = maint_ids(&lab.path, None);
        assert_eq!(all.len(), expect.len());
    }

    #[test]
    fn maintenance_filter_returns_only_that_tier() {
        let lab = Lab::new("maint-filter");
        lab.with(seed_boundary);
        let active = maint_page(&lab.path, maint_filters(Some("active")));
        assert_eq!(
            sorted_ids(active.items.iter().map(|item| item.id.clone()).collect()),
            owned(&["at-now", "d90", "future"])
        );
        assert_eq!(active.total_count, 3);

        let slow = maint_page(&lab.path, maint_filters(Some("slow")));
        assert_eq!(
            sorted_ids(slow.items.iter().map(|item| item.id.clone()).collect()),
            owned(&["d365", "d90-plus"])
        );
        assert_eq!(slow.total_count, 2);

        let stale = maint_page(&lab.path, maint_filters(Some("stale")));
        assert_eq!(
            sorted_ids(stale.items.iter().map(|item| item.id.clone()).collect()),
            owned(&["d365-plus", "years"])
        );
        assert_eq!(stale.total_count, 2);

        let all = maint_page(&lab.path, maint_filters(None));
        assert_eq!(all.total_count, 11);
        assert_eq!(all.items.len(), 11);
        for id in [
            "null-at", "empty-at", "blank-at", "bad-at", "at-now", "years",
        ] {
            assert!(all.items.iter().any(|item| item.id == id), "{id}");
        }
    }

    #[test]
    fn maintenance_counts_ignore_their_own_filter() {
        let lab = Lab::new("maint-counts");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            scenario(conn, "scn-b", "b", "乙", 2, 0);

            let mut active = Repo::new("active-one");
            active.pushed_at = Some(MAINT_NOW.to_owned());
            active.reading = Some("want_to_try".to_owned());
            active.card_json = Some(card_form("cli"));
            active.save(conn);
            link(conn, "active-one", "scn-a", "suggested");

            let mut slow = Repo::new("slow-one");
            slow.pushed_at = Some("2026-01-01T00:00:00Z".to_owned());
            slow.reading = Some("tried".to_owned());
            slow.card_json = Some(card_form("library"));
            slow.save(conn);
            link(conn, "slow-one", "scn-a", "suggested");

            let mut stale = Repo::new("stale-one");
            stale.pushed_at = Some("2020-01-01T00:00:00Z".to_owned());
            stale.reading = Some("deprecated".to_owned());
            stale.one_liner = Some("   ".to_owned());
            stale.card_json = Some(card_form("skill"));
            stale.save(conn);
            link(conn, "stale-one", "scn-b", "suggested");

            let mut none = Repo::new("none-one");
            none.reading = Some("in_use".to_owned());
            none.card_json = Some(card_form("app"));
            none.save(conn);
            link(conn, "none-one", "scn-a", "suggested");
        });

        let open = maint_page(&lab.path, maint_filters(None));
        assert_eq!(open.total_count, 4);
        assert_eq!(open.counts.total, 4);
        assert_eq!(
            open.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 1,
                stale: 1,
                archived: 0,
            }
        );
        assert_eq!(open.counts.reading.want, 1);
        assert_eq!(open.counts.reading.tried, 1);
        assert_eq!(open.counts.reading.dropped, 1);
        assert_eq!(open.counts.reading.in_use, 1);
        assert_eq!(open.counts.card_state.done, 3);
        assert_eq!(open.counts.card_state.pending, 1);

        let narrowed = maint_page(&lab.path, maint_filters(Some("stale")));
        assert_eq!(
            narrowed
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["stale-one"]
        );
        assert_eq!(narrowed.total_count, 1);
        assert_eq!(narrowed.counts.total, 4);
        assert_eq!(narrowed.counts.maintenance, open.counts.maintenance);
        assert_eq!(
            narrowed.counts.reading,
            ReadingCounts {
                unseen: 0,
                want: 0,
                tried: 0,
                in_use: 0,
                dropped: 1,
            }
        );
        assert_eq!(
            narrowed.counts.card_state,
            CardStateCounts {
                done: 0,
                pending: 1,
            }
        );
        assert_eq!(narrowed.counts.forms.get("skill"), Some(&1));
        assert_eq!(narrowed.counts.forms.len(), 1);
        assert_eq!(narrowed.counts.scenarios.get("scn-a"), Some(&0));
        assert_eq!(narrowed.counts.scenarios.get("scn-b"), Some(&1));
    }

    #[test]
    fn maintenance_intersects_other_filters_and_counts_follow() {
        let lab = Lab::new("maint-mix");
        lab.with(|conn| {
            scenario(conn, "scn-x", "x", "场景", 1, 0);
            let rows: &[(&str, &str, bool, bool, &str, &str)] = &[
                (
                    "hit",
                    "2020-01-01T00:00:00Z",
                    true,
                    true,
                    "want_to_try",
                    "cli",
                ),
                ("active-hit", MAINT_NOW, true, true, "want_to_try", "cli"),
                (
                    "no-word",
                    "2020-01-01T00:00:00Z",
                    false,
                    true,
                    "want_to_try",
                    "cli",
                ),
                (
                    "no-scn",
                    "2020-01-01T00:00:00Z",
                    true,
                    false,
                    "want_to_try",
                    "cli",
                ),
                (
                    "other-read",
                    "2020-01-01T00:00:00Z",
                    true,
                    true,
                    "tried",
                    "cli",
                ),
                (
                    "other-form",
                    "2020-01-01T00:00:00Z",
                    true,
                    true,
                    "want_to_try",
                    "skill",
                ),
                (
                    "slow-only",
                    "2026-04-01T12:00:00Z",
                    false,
                    false,
                    "unread",
                    "library",
                ),
            ];
            for (id, pushed, keyword, linked, reading, form) in rows {
                let mut repo = Repo::new(id);
                repo.pushed_at = Some((*pushed).to_owned());
                repo.description = Some(if *keyword {
                    "含有 zzmaint 的说明".to_owned()
                } else {
                    "别的说明".to_owned()
                });
                repo.reading = Some((*reading).to_owned());
                repo.card_json = Some(card_form(form));
                repo.save(conn);
                if *linked {
                    link(conn, id, "scn-x", "suggested");
                }
            }
        });

        let open = maint_page(&lab.path, maint_filters(None));
        assert_eq!(
            open.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 1,
                stale: 5,
                archived: 0,
            }
        );

        let mut by_word = maint_filters(None);
        by_word.keyword = Some("zzmaint".to_owned());
        let word = maint_page(&lab.path, by_word);
        assert_eq!(
            word.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 0,
                stale: 4,
                archived: 0,
            }
        );

        let mut by_word_scn = maint_filters(None);
        by_word_scn.keyword = Some("zzmaint".to_owned());
        by_word_scn.scenario = Some("scn-x".to_owned());
        let word_scn = maint_page(&lab.path, by_word_scn);
        assert_eq!(
            word_scn.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 0,
                stale: 3,
                archived: 0,
            }
        );

        let mut all = maint_filters(Some("stale"));
        all.keyword = Some("zzmaint".to_owned());
        all.scenario = Some("scn-x".to_owned());
        all.reading = Some("want".to_owned());
        all.form = Some("cli".to_owned());
        let hit = maint_page(&lab.path, all);
        assert_eq!(
            hit.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["hit"]
        );
        assert_eq!(hit.total_count, 1);
        // 个数不按维护状态自己算：活跃那条仍符合关键词、场景、状态和类型，所以活跃还是 1。
        assert_eq!(
            hit.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 0,
                stale: 1,
                archived: 0,
            }
        );
    }

    #[test]
    fn maintenance_filter_rejects_unknown_values() {
        let lab = Lab::new("maint-validate");
        lab.with(|conn| {
            let mut repo = Repo::new("one");
            repo.pushed_at = Some(MAINT_NOW.to_owned());
            repo.save(conn);
        });
        for bad in ["dead", "Active"] {
            let filters = maint_filters(Some(bad));
            let err = list_library_view_at(&lab.path, &filters, MAINT_NOW)
                .expect_err("非法维护状态应失败");
            assert_eq!(err, "维护状态筛选无效", "{bad}");
        }
        let baseline = sorted_ids(maint_ids(&lab.path, None));
        assert_eq!(sorted_ids(maint_ids(&lab.path, Some(""))), baseline);
        assert_eq!(sorted_ids(maint_ids(&lab.path, Some("  "))), baseline);
        let mut missing = LibraryFilters::default();
        missing.card_state = Some("all".to_owned());
        missing.limit = Some(50);
        assert!(missing.maintenance.is_none());
        let page = maint_page(&lab.path, missing);
        assert_eq!(
            sorted_ids(page.items.into_iter().map(|item| item.id).collect()),
            baseline
        );
    }

    #[test]
    fn maintenance_rejects_an_invalid_clock() {
        let lab = Lab::new("maint-bad-clock");
        lab.with(|conn| {
            let mut repo = Repo::new("one");
            repo.pushed_at = Some(MAINT_NOW.to_owned());
            repo.save(conn);
        });
        for bad in ["not-a-time", "", "2026-13-45T00:00:00Z"] {
            for filters in [maint_filters(None), maint_filters(Some("active"))] {
                let err =
                    list_library_view_at(&lab.path, &filters, bad).expect_err("非法时间应失败");
                assert_eq!(err, "时间格式无效", "{bad} {:?}", filters.maintenance);
            }
        }
    }

    #[test]
    fn maintenance_filter_keeps_sort_order() {
        let lab = Lab::new("maint-sort");
        lab.with(|conn| {
            let rows = [
                ("a", "2026-09-01T00:00:00Z", 10, Some(MAINT_NOW)),
                (
                    "b",
                    "2026-08-01T00:00:00Z",
                    50,
                    Some("2026-04-01T12:00:00Z"),
                ),
                (
                    "c",
                    "2026-07-01T00:00:00Z",
                    30,
                    Some("2026-10-01T12:00:00Z"),
                ),
                (
                    "d",
                    "2026-06-01T00:00:00Z",
                    40,
                    Some("2024-01-01T12:00:00Z"),
                ),
                ("e", "2026-05-01T00:00:00Z", 60, None),
            ];
            for (id, starred, stars, pushed) in rows {
                let mut repo = Repo::new(id);
                repo.starred_at = starred.to_owned();
                repo.stars = stars;
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
            }
        });
        let members = [
            ("active", &["a", "c"][..]),
            ("slow", &["b"][..]),
            ("stale", &["d"][..]),
        ];
        let sorts = [
            (None, owned(&["a", "b", "c", "d", "e"])),
            (Some("stars"), owned(&["e", "b", "d", "c", "a"])),
            (Some("updated"), owned(&["a", "c", "b", "d", "e"])),
        ];
        for (sort, expected_full) in sorts {
            let mut open = maint_filters(None);
            open.sort = sort.map(str::to_owned);
            let full = maint_page(&lab.path, open);
            let full_ids: Vec<String> = full.items.into_iter().map(|item| item.id).collect();
            assert_eq!(full_ids, expected_full, "{sort:?}");
            for (tier, keep) in members {
                let mut filters = maint_filters(Some(tier));
                filters.sort = sort.map(str::to_owned);
                let got: Vec<String> = maint_page(&lab.path, filters)
                    .items
                    .into_iter()
                    .map(|item| item.id)
                    .collect();
                let expected: Vec<String> = full_ids
                    .iter()
                    .filter(|id| keep.contains(&id.as_str()))
                    .cloned()
                    .collect();
                assert_eq!(got, expected, "{sort:?} {tier}");
            }
        }
    }

    #[test]
    fn maintenance_list_library_view_uses_the_clock() {
        let lab = Lab::new("maint-clock");
        let now = OffsetDateTime::now_utc();
        let recent = (now - time::Duration::days(1))
            .format(&Rfc3339)
            .expect("应能格式化时间");
        let old = (now - time::Duration::days(400))
            .format(&Rfc3339)
            .expect("应能格式化时间");
        lab.with(|conn| {
            let mut fresh = Repo::new("fresh");
            fresh.pushed_at = Some(recent);
            fresh.save(conn);
            let mut ancient = Repo::new("ancient");
            ancient.pushed_at = Some(old);
            ancient.save(conn);
        });
        let mut active = LibraryFilters::default();
        active.card_state = Some("all".to_owned());
        active.maintenance = Some("active".to_owned());
        assert_eq!(page_ids(&lab.path, active), vec!["fresh".to_owned()]);
        let mut stale = LibraryFilters::default();
        stale.card_state = Some("all".to_owned());
        stale.maintenance = Some("stale".to_owned());
        assert_eq!(page_ids(&lab.path, stale), vec!["ancient".to_owned()]);
    }

    fn set_archived(conn: &Connection, id: &str, value: Option<i64>) {
        conn.execute(
            "UPDATE repositories SET archived = ?1 WHERE id = ?2",
            params![value, id],
        )
        .expect("应能写入归档标记");
    }

    #[test]
    fn archived_flag_is_on_list_detail_today_and_relevance() {
        let lab = Lab::new("arch-json");
        lab.with(|conn| {
            let mut yes = Repo::new("yes");
            yes.description = Some("含有 zzarch 的说明".to_owned());
            yes.starred_at = "2026-10-08T00:00:00Z".to_owned();
            yes.pushed_at = Some("2026-10-09T00:00:00Z".to_owned());
            yes.save(conn);
            set_archived(conn, "yes", Some(1));

            let mut no = Repo::new("no");
            no.description = Some("别的说明".to_owned());
            no.starred_at = "2026-10-07T00:00:00Z".to_owned();
            no.pushed_at = Some("2026-10-09T00:00:00Z".to_owned());
            no.save(conn);
            set_archived(conn, "no", Some(0));
        });
        let now = "2026-10-10T00:00:00Z";
        let page = list_library_view_at(&lab.path, &maint_filters(None), now).expect("列表");
        let page_json = serde_json::to_value(&page).expect("列表应能序列化");
        assert_eq!(
            object_keys(&page_json["counts"]["maintenance"]),
            set(&["active", "archived", "slow", "stale"])
        );
        for key in ["active", "slow", "stale", "archived"] {
            assert!(page_json["counts"]["maintenance"][key].is_number(), "{key}");
        }
        assert_eq!(page_json["counts"]["maintenance"]["active"], 1);
        assert_eq!(page_json["counts"]["maintenance"]["archived"], 1);
        for item in &page.items {
            let json = serde_json::to_value(item).expect("条目应能序列化");
            assert!(json["archived"].is_boolean(), "{}", item.id);
        }
        let yes = page
            .items
            .iter()
            .find(|item| item.id == "yes")
            .expect("yes");
        let no = page.items.iter().find(|item| item.id == "no").expect("no");
        assert!(yes.archived);
        assert!(!no.archived);

        let detail = get_library_detail(&lab.path, "yes").expect("详情");
        let detail_json = serde_json::to_value(&detail).expect("详情应能序列化");
        assert_eq!(detail_json["archived"], true);
        assert!(detail.item.archived);

        let today = get_today_view(&lab.path, now).expect("今日");
        for item in today.picks.iter().chain(today.week_new.iter()) {
            let json = serde_json::to_value(item).expect("今日行应能序列化");
            assert!(json["archived"].is_boolean(), "{}", item.id);
        }
        assert!(today
            .picks
            .iter()
            .any(|item| item.id == "yes" && item.archived));
        assert!(today
            .week_new
            .iter()
            .any(|item| item.id == "yes" && item.archived));
        assert!(today
            .picks
            .iter()
            .any(|item| item.id == "no" && !item.archived));
        assert!(today
            .week_new
            .iter()
            .any(|item| item.id == "no" && !item.archived));

        let mut filters = maint_filters(None);
        filters.keyword = Some("zzarch".to_owned());
        filters.sort = Some("relevance".to_owned());
        let ranked = list_library_view_at(&lab.path, &filters, now).expect("相关度");
        assert_eq!(ranked.items.len(), 1);
        assert_eq!(ranked.items[0].id, "yes");
        assert!(ranked.items[0].archived);
        let ranked_json = serde_json::to_value(&ranked.items[0]).expect("相关度行应能序列化");
        assert_eq!(ranked_json["archived"], true);
        assert!(ranked.items[0].match_score.is_some());
    }

    #[test]
    fn archived_overrides_the_three_push_time_tiers() {
        let lab = Lab::new("arch-priority");
        lab.with(|conn| {
            let rows = [
                ("recent", Some("2026-10-21T12:00:00Z")),
                ("slowish", Some("2026-04-01T12:00:00Z")),
                ("old", Some("2021-10-22T12:00:00Z")),
                ("missing", None),
            ];
            for (id, pushed) in rows {
                let mut repo = Repo::new(id);
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
                set_archived(conn, id, Some(1));
            }
        });
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("archived"))),
            owned(&["missing", "old", "recent", "slowish"])
        );
        for tier in ["active", "slow", "stale"] {
            let ids = maint_ids(&lab.path, Some(tier));
            assert!(ids.is_empty(), "{tier} 不该包含已归档：{ids:?}");
        }
        assert!(maint_page(&lab.path, maint_filters(Some("archived")))
            .items
            .iter()
            .all(|item| item.archived));
    }

    #[test]
    fn null_and_zero_archived_follow_push_time() {
        let lab = Lab::new("arch-null-zero");
        lab.with(|conn| {
            let rows = [
                ("null-recent", Some("2026-10-21T12:00:00Z"), None),
                ("zero-recent", Some("2026-10-21T12:00:00Z"), Some(0)),
                ("null-old", Some("2021-10-22T12:00:00Z"), None),
                ("zero-old", Some("2021-10-22T12:00:00Z"), Some(0)),
                ("null-none", None, None),
                ("zero-none", None, Some(0)),
            ];
            for (id, pushed, archived) in rows {
                let mut repo = Repo::new(id);
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
                if let Some(value) = archived {
                    set_archived(conn, id, Some(value));
                }
            }
        });
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("active"))),
            owned(&["null-recent", "zero-recent"])
        );
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("stale"))),
            owned(&["null-old", "zero-old"])
        );
        assert!(maint_ids(&lab.path, Some("slow")).is_empty());
        assert!(maint_ids(&lab.path, Some("archived")).is_empty());
        assert_eq!(maint_ids(&lab.path, None).len(), 6);
        assert!(maint_page(&lab.path, maint_filters(None))
            .items
            .iter()
            .all(|item| !item.archived));
    }

    #[test]
    fn archived_filter_is_exclusive_and_unfiltered_keeps_everyone() {
        let lab = Lab::new("arch-filter");
        lab.with(|conn| {
            let rows: &[(&str, Option<&str>, Option<i64>)] = &[
                ("live", Some(MAINT_NOW), Some(0)),
                ("slowing", Some("2026-04-01T12:00:00Z"), None),
                ("quiet", Some("2020-01-01T00:00:00Z"), Some(0)),
                ("boxed", Some(MAINT_NOW), Some(1)),
                ("boxed-slow", Some("2026-04-01T12:00:00Z"), Some(1)),
                ("unknown", None, None),
            ];
            for (id, pushed, archived) in rows {
                let mut repo = Repo::new(id);
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
                if let Some(value) = archived {
                    set_archived(conn, id, Some(*value));
                }
            }
        });
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("archived"))),
            owned(&["boxed", "boxed-slow"])
        );
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("active"))),
            owned(&["live"])
        );
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("slow"))),
            owned(&["slowing"])
        );
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, Some("stale"))),
            owned(&["quiet"])
        );
        assert_eq!(
            sorted_ids(maint_ids(&lab.path, None)),
            owned(&["boxed", "boxed-slow", "live", "quiet", "slowing", "unknown"])
        );
    }

    #[test]
    fn archived_counts_are_exclusive_and_ignore_their_own_filter() {
        let lab = Lab::new("arch-counts");
        lab.with(|conn| {
            scenario(conn, "scn-a", "a", "甲", 1, 0);
            scenario(conn, "scn-b", "b", "乙", 2, 0);

            let mut active = Repo::new("active-one");
            active.pushed_at = Some(MAINT_NOW.to_owned());
            active.reading = Some("want_to_try".to_owned());
            active.card_json = Some(card_form("cli"));
            active.save(conn);
            link(conn, "active-one", "scn-a", "suggested");

            let mut slow = Repo::new("slow-one");
            slow.pushed_at = Some("2026-01-01T00:00:00Z".to_owned());
            slow.reading = Some("tried".to_owned());
            slow.card_json = Some(card_form("library"));
            slow.save(conn);
            set_archived(conn, "slow-one", Some(0));

            let mut stale = Repo::new("stale-one");
            stale.pushed_at = Some("2020-01-01T00:00:00Z".to_owned());
            stale.reading = Some("deprecated".to_owned());
            stale.card_json = Some(card_form("skill"));
            stale.save(conn);
            link(conn, "stale-one", "scn-b", "suggested");

            let mut none = Repo::new("none-one");
            none.reading = Some("in_use".to_owned());
            none.card_json = Some(card_form("app"));
            none.save(conn);
            set_archived(conn, "none-one", Some(0));

            let mut recent = Repo::new("arch-recent");
            recent.pushed_at = Some(MAINT_NOW.to_owned());
            recent.reading = Some("want_to_try".to_owned());
            recent.card_json = Some(card_form("cli"));
            recent.save(conn);
            link(conn, "arch-recent", "scn-a", "suggested");
            set_archived(conn, "arch-recent", Some(1));

            let mut old = Repo::new("arch-old");
            old.pushed_at = Some("2020-01-01T00:00:00Z".to_owned());
            old.reading = Some("tried".to_owned());
            old.card_json = Some(card_form("library"));
            old.save(conn);
            link(conn, "arch-old", "scn-b", "suggested");
            set_archived(conn, "arch-old", Some(1));

            let mut slow_archived = Repo::new("arch-slow");
            slow_archived.pushed_at = Some("2026-04-01T12:00:00Z".to_owned());
            slow_archived.reading = Some("tried".to_owned());
            slow_archived.card_json = Some(card_form("library"));
            slow_archived.save(conn);
            link(conn, "arch-slow", "scn-b", "suggested");
            set_archived(conn, "arch-slow", Some(1));

            let mut missing = Repo::new("arch-none");
            missing.one_liner = None;
            missing.card_json = Some(card_form("skill"));
            missing.save(conn);
            set_archived(conn, "arch-none", Some(1));
        });

        let open = maint_page(&lab.path, maint_filters(None));
        assert_eq!(open.total_count, 8);
        assert_eq!(open.counts.total, 8);
        let maintenance = MaintenanceCounts {
            active: 1,
            slow: 1,
            stale: 1,
            archived: 4,
        };
        assert_eq!(open.counts.maintenance, maintenance);
        assert_eq!(
            open.total_count
                - maintenance.active
                - maintenance.slow
                - maintenance.stale
                - maintenance.archived,
            1
        );

        let narrowed = maint_page(&lab.path, maint_filters(Some("archived")));
        assert_eq!(
            sorted_ids(narrowed.items.iter().map(|item| item.id.clone()).collect()),
            owned(&["arch-none", "arch-old", "arch-recent", "arch-slow"])
        );
        assert_eq!(narrowed.total_count, 4);
        assert_eq!(narrowed.counts.total, 8);
        assert_eq!(narrowed.counts.maintenance, maintenance);
        assert_eq!(
            narrowed.counts.reading,
            ReadingCounts {
                unseen: 1,
                want: 1,
                tried: 2,
                in_use: 0,
                dropped: 0,
            }
        );
        assert_eq!(
            narrowed.counts.card_state,
            CardStateCounts {
                done: 3,
                pending: 1
            }
        );
        assert_eq!(narrowed.counts.forms.get("cli"), Some(&1));
        assert_eq!(narrowed.counts.forms.get("library"), Some(&2));
        assert_eq!(narrowed.counts.forms.get("skill"), Some(&1));
        assert_eq!(narrowed.counts.forms.len(), 3);
        assert_eq!(narrowed.counts.scenarios.get("scn-a"), Some(&1));
        assert_eq!(narrowed.counts.scenarios.get("scn-b"), Some(&2));
    }

    #[test]
    fn archived_filter_intersects_sorts_and_keeps_relevance() {
        let sort_lab = Lab::new("arch-sort");
        sort_lab.with(|conn| {
            let rows = [
                (
                    "a",
                    "2026-09-01T00:00:00Z",
                    10_i64,
                    Some(MAINT_NOW),
                    Some(0_i64),
                ),
                (
                    "b",
                    "2026-08-01T00:00:00Z",
                    50,
                    Some("2026-04-01T12:00:00Z"),
                    None,
                ),
                (
                    "c",
                    "2026-07-01T00:00:00Z",
                    30,
                    Some("2026-10-01T12:00:00Z"),
                    Some(1),
                ),
                (
                    "d",
                    "2026-06-01T00:00:00Z",
                    40,
                    Some("2024-01-01T12:00:00Z"),
                    Some(1),
                ),
                ("e", "2026-05-01T00:00:00Z", 60, None, Some(0)),
            ];
            for (id, starred, stars, pushed, archived) in rows {
                let mut repo = Repo::new(id);
                repo.starred_at = starred.to_owned();
                repo.stars = stars;
                repo.pushed_at = pushed.map(str::to_owned);
                repo.save(conn);
                if let Some(value) = archived {
                    set_archived(conn, id, Some(value));
                }
            }
        });
        let archived_ids = ["c", "d"];
        let sorts = [
            (None, owned(&["a", "b", "c", "d", "e"])),
            (Some("stars"), owned(&["e", "b", "d", "c", "a"])),
            (Some("updated"), owned(&["a", "c", "b", "d", "e"])),
        ];
        for (sort, expected_full) in sorts {
            let mut open = maint_filters(None);
            open.sort = sort.map(str::to_owned);
            let full: Vec<String> = maint_page(&sort_lab.path, open)
                .items
                .into_iter()
                .map(|item| item.id)
                .collect();
            assert_eq!(full, expected_full, "{sort:?}");
            let mut filters = maint_filters(Some("archived"));
            filters.sort = sort.map(str::to_owned);
            let got: Vec<String> = maint_page(&sort_lab.path, filters)
                .items
                .into_iter()
                .map(|item| item.id)
                .collect();
            let expected: Vec<String> = full
                .iter()
                .filter(|id| archived_ids.contains(&id.as_str()))
                .cloned()
                .collect();
            assert_eq!(got, expected, "{sort:?}");
        }

        let mix = Lab::new("arch-mix");
        mix.with(|conn| {
            scenario(conn, "scn-x", "x", "场景", 1, 0);
            let rows: &[(&str, &str, bool, bool, &str, &str, i64)] = &[
                ("hit", MAINT_NOW, true, true, "want_to_try", "cli", 1),
                ("miss-word", MAINT_NOW, false, true, "want_to_try", "cli", 1),
                ("miss-scn", MAINT_NOW, true, false, "want_to_try", "cli", 1),
                ("miss-read", MAINT_NOW, true, true, "tried", "cli", 1),
                (
                    "miss-form",
                    MAINT_NOW,
                    true,
                    true,
                    "want_to_try",
                    "skill",
                    1,
                ),
                ("live", MAINT_NOW, true, true, "want_to_try", "cli", 0),
                (
                    "quiet",
                    "2020-01-01T00:00:00Z",
                    true,
                    true,
                    "want_to_try",
                    "cli",
                    0,
                ),
            ];
            for (id, pushed, keyword, linked, reading, form, archived) in rows {
                let mut repo = Repo::new(id);
                repo.pushed_at = Some((*pushed).to_owned());
                repo.description = Some(if *keyword {
                    "含有 zzarch 的说明".to_owned()
                } else {
                    "别的说明".to_owned()
                });
                repo.reading = Some((*reading).to_owned());
                repo.card_json = Some(card_form(form));
                repo.save(conn);
                set_archived(conn, id, Some(*archived));
                if *linked {
                    link(conn, id, "scn-x", "suggested");
                }
            }
        });
        let mut all = maint_filters(Some("archived"));
        all.keyword = Some("zzarch".to_owned());
        all.scenario = Some("scn-x".to_owned());
        all.reading = Some("want".to_owned());
        all.form = Some("cli".to_owned());
        let hit = maint_page(&mix.path, all);
        assert_eq!(
            hit.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["hit"]
        );
        assert_eq!(hit.total_count, 1);
        assert_eq!(
            hit.counts.maintenance,
            MaintenanceCounts {
                active: 1,
                slow: 0,
                stale: 1,
                archived: 1,
            }
        );

        let rank = Lab::new("arch-rank");
        rank.with(|conn| {
            let mut by_name = Repo::new("by-name");
            by_name.full_name = "o/zzarch".to_owned();
            by_name.description = Some("无关".to_owned());
            by_name.save(conn);
            set_archived(conn, "by-name", Some(1));

            let mut by_desc = Repo::new("by-desc");
            by_desc.description = Some("含有 zzarch".to_owned());
            by_desc.save(conn);
            set_archived(conn, "by-desc", Some(1));

            let mut live = Repo::new("live-desc");
            live.description = Some("含有 zzarch".to_owned());
            live.save(conn);
            set_archived(conn, "live-desc", Some(0));
        });
        let mut open = maint_filters(None);
        open.keyword = Some("zzarch".to_owned());
        open.sort = Some("relevance".to_owned());
        let open_page = maint_page(&rank.path, open);
        let mut filtered = maint_filters(Some("archived"));
        filtered.keyword = Some("zzarch".to_owned());
        filtered.sort = Some("relevance".to_owned());
        let filtered_page = maint_page(&rank.path, filtered);
        let expected: Vec<LibraryItem> = open_page
            .items
            .iter()
            .filter(|item| item.archived)
            .cloned()
            .collect();
        assert_eq!(
            filtered_page
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            expected
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>()
        );
        assert!(
            expected.len() >= 2,
            "{:?}",
            expected.iter().map(|item| &item.id).collect::<Vec<_>>()
        );
        assert!(open_page
            .items
            .iter()
            .any(|item| item.id == "live-desc" && !item.archived));
        for (got, want) in filtered_page.items.iter().zip(expected.iter()) {
            assert_eq!(got.match_reasons, want.match_reasons, "{}", got.id);
            assert_eq!(got.match_score, want.match_score, "{}", got.id);
            assert_eq!(got.match_stars, want.match_stars, "{}", got.id);
            assert!(got.match_score.is_some(), "{}", got.id);
            assert!(got.match_stars.is_some(), "{}", got.id);
            assert!(!got.match_reasons.is_empty(), "{}", got.id);
        }
    }

    #[test]
    fn archived_maintenance_value_is_case_sensitive() {
        let lab = Lab::new("arch-validate");
        lab.with(|conn| {
            let mut boxed = Repo::new("boxed");
            boxed.pushed_at = Some(MAINT_NOW.to_owned());
            boxed.save(conn);
            set_archived(conn, "boxed", Some(1));
            let mut live = Repo::new("live");
            live.pushed_at = Some(MAINT_NOW.to_owned());
            live.save(conn);
        });
        for bad in ["Archived", "dead"] {
            let err = list_library_view_at(&lab.path, &maint_filters(Some(bad)), MAINT_NOW)
                .expect_err("非法维护状态应失败");
            assert_eq!(err, "维护状态筛选无效", "{bad}");
        }
        assert_eq!(
            maint_ids(&lab.path, Some("archived")),
            vec!["boxed".to_owned()]
        );
        let baseline = sorted_ids(maint_ids(&lab.path, None));
        assert_eq!(sorted_ids(maint_ids(&lab.path, Some(""))), baseline);
        assert_eq!(sorted_ids(maint_ids(&lab.path, Some("  "))), baseline);
        let mut missing = LibraryFilters::default();
        missing.card_state = Some("all".to_owned());
        missing.limit = Some(50);
        assert!(missing.maintenance.is_none());
        assert_eq!(
            sorted_ids(
                maint_page(&lab.path, missing)
                    .items
                    .into_iter()
                    .map(|item| item.id)
                    .collect()
            ),
            baseline
        );
    }
}
