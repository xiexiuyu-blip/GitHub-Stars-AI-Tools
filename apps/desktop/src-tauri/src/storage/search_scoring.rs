use super::*;

pub(super) fn score_search_row(
    row: SearchRepositoryRow,
    query: &str,
    query_tokens: &[String],
    query_coverage_tokens: &[String],
    context_tokens: &[String],
    context_repository_ids: &HashSet<&str>,
    vector_score: Option<f64>,
) -> Result<Option<AiSearchResultData>, String> {
    let topics = serde_json::from_str::<Vec<String>>(&row.topics_json)
        .map_err(|error| format!("SQLite topics_json 解析失败：{error}"))?;
    let ai_keywords = parse_optional_json_array(row.keywords_json.as_deref())?;
    let suggested_tags = parse_optional_json_array(row.suggested_tags_json.as_deref())?;
    let tag_names = parse_json_string_array(&row.tag_names_json, "SQLite 搜索标签解析失败")?;
    let topics_text = topics.join(" ");
    let ai_keywords_text = ai_keywords.join(" ");
    let suggested_tags_text = suggested_tags.join(" ");
    let tag_names_text = tag_names.join(" ");

    let fields = [
        ("仓库名称", row.full_name.as_str(), 34.0),
        ("描述", row.description.as_deref().unwrap_or_default(), 18.0),
        ("语言", row.language.as_deref().unwrap_or_default(), 12.0),
        ("Topics", topics_text.as_str(), 18.0),
        (
            "AI 摘要",
            row.summary_zh.as_deref().unwrap_or_default(),
            26.0,
        ),
        ("AI 关键词", ai_keywords_text.as_str(), 20.0),
        ("建议标签", suggested_tags_text.as_str(), 16.0),
        ("个人标签", tag_names_text.as_str(), 18.0),
        (
            "个人笔记",
            row.note_markdown.as_deref().unwrap_or_default(),
            16.0,
        ),
        (
            "README",
            row.readme_excerpt.as_deref().unwrap_or_default(),
            8.0,
        ),
    ];

    const MIN_LEXICAL_SCORE: f64 = 18.0;
    let mut lexical_score = 0.0_f64;
    let mut context_score = 0.0_f64;
    let mut reasons = Vec::new();
    let mut matched_keywords = Vec::new();
    let mut used_context_match = false;
    let lower_query = query.to_lowercase();
    let is_previous_result = context_repository_ids.contains(row.id.as_str());

    for token in query_tokens {
        for (label, value, weight) in &fields {
            if find_search_term_byte_index(value, token).is_some() {
                lexical_score += weight;
                push_unique(&mut matched_keywords, token);
                if reasons.len() < 5 {
                    reasons.push(SearchMatchReasonData {
                        label: format!("{label}命中"),
                        detail: format!("{label}包含“{token}”"),
                    });
                }
                break;
            }
        }
    }

    let full_name_query_match = find_search_term_byte_index(&row.full_name, &lower_query).is_some();
    if full_name_query_match {
        lexical_score += 20.0;
    }
    let summary_query_match =
        find_search_term_byte_index(row.summary_zh.as_deref().unwrap_or_default(), &lower_query)
            .is_some();
    if summary_query_match {
        lexical_score += 18.0;
    }

    let vector_score =
        vector_score.filter(|score| score.is_finite() && (0.0..=1.0).contains(score));
    let matched_coverage_tokens = query_coverage_tokens
        .iter()
        .filter(|token| {
            fields
                .iter()
                .any(|(_, value, _)| find_search_term_byte_index(value, token).is_some())
        })
        .count();
    let required_token_matches = match query_coverage_tokens.len() {
        0 | 1 => 1,
        2..=4 => 2,
        _ => 3,
    };
    let has_direct_match = lexical_score >= MIN_LEXICAL_SCORE
        && (matched_coverage_tokens >= required_token_matches
            || full_name_query_match
            || summary_query_match);
    let requires_exact_lexical_match = requires_exact_ascii_query_anchor(query);
    if !has_direct_match && (vector_score.is_none() || requires_exact_lexical_match) {
        return Ok(None);
    }

    if let Some(vector_score) = vector_score {
        reasons.insert(
            0,
            SearchMatchReasonData {
                label: "语义相似命中".to_owned(),
                detail: format!("向量相似度为 {:.0}%", vector_score * 100.0),
            },
        );
        reasons.truncate(5);
    }

    for token in context_tokens {
        if contains_token(query_tokens, token) {
            continue;
        }
        for (label, value, weight) in &fields {
            if find_search_term_byte_index(value, token).is_some() {
                context_score += *weight * 0.2;
                used_context_match = true;
                if !reasons.iter().any(is_context_reason) {
                    if reasons.len() >= 5 {
                        reasons.pop();
                    }
                    reasons.push(SearchMatchReasonData {
                        label: format!("上下文{label}命中"),
                        detail: format!("本轮上下文“{token}”在{label}中命中"),
                    });
                }
                break;
            }
        }
    }
    context_score = context_score.min(12.0);
    if is_previous_result {
        context_score += 6.0;
        used_context_match = true;
        if !reasons
            .iter()
            .any(|reason| reason.label == "上一轮结果命中")
        {
            if reasons.len() >= 5 {
                reasons.pop();
            }
            reasons.push(SearchMatchReasonData {
                label: "上一轮结果命中".to_owned(),
                detail: "该仓库来自本轮对话的上一轮搜索结果，并且本轮仍有直接或语义命中".to_owned(),
            });
        }
    }

    let mut score = if let Some(vector_score) = vector_score {
        lexical_score.min(80.0) * 0.55 + vector_score * 100.0 * 0.45
    } else {
        lexical_score
    };
    score += context_score;

    let explanation_zh = if let Some(summary) = row.summary_zh.as_deref() {
        let prefix = if vector_score.is_some() {
            "根据向量语义与本地知识字段，"
        } else if used_context_match {
            "结合本轮上下文，"
        } else {
            ""
        };
        format!(
            "{prefix}该仓库的名称、标签或 AI 摘要与“{query}”相关。摘要：{}",
            truncate_chars(summary, 120)
        )
    } else {
        let prefix = if vector_score.is_some() {
            "根据向量语义与本地知识字段，"
        } else if used_context_match {
            "结合本轮上下文，"
        } else {
            ""
        };
        format!("{prefix}该仓库的基础元数据与“{query}”匹配，可作为候选项目继续查看 README 与笔记。")
    };
    let citations = build_search_citations(&row, &matched_keywords, query_tokens);
    score += (row.stars_count as f64 + 1.0).log10().min(3.0);
    let score = score.min(99.0);
    let repository = RepositoryListItem {
        id: row.id,
        account_id: row.account_id,
        owner: row.owner,
        name: row.name,
        full_name: row.full_name.clone(),
        description: row.description,
        language: row.language,
        topics,
        html_url: row.html_url,
        stars_count: row.stars_count,
        forks_count: row.forks_count,
        starred_at: row.starred_at,
        pushed_at: row.pushed_at,
        reading_status: row.reading_status,
        has_readme: row.has_readme == 1,
        ai_summary: row.summary_zh.clone(),
        ai_keywords: ai_keywords.clone(),
        suggested_tags: suggested_tags.clone(),
        tag_ids: Vec::new(),
        tag_names,
        ai_generated_at: None,
    };

    Ok(Some(AiSearchResultData {
        repository,
        score: (score * 10.0).round() / 10.0,
        explanation_zh,
        reasons,
        citations,
        keywords: matched_keywords,
        ai_summary: row.summary_zh,
    }))
}

fn build_search_citations(
    row: &SearchRepositoryRow,
    matched_keywords: &[String],
    query_tokens: &[String],
) -> Vec<SearchCitationData> {
    let keywords = if matched_keywords.is_empty() {
        query_tokens
    } else {
        matched_keywords
    };
    let candidates = [
        ("仓库描述", row.description.as_deref()),
        ("AI 中文摘要", row.summary_zh.as_deref()),
        ("个人笔记", row.note_markdown.as_deref()),
        ("README 片段", row.readme_excerpt.as_deref()),
    ];

    candidates
        .into_iter()
        .filter_map(|(title, content)| {
            build_search_citation(title, content.unwrap_or_default(), keywords)
        })
        .take(3)
        .collect()
}

fn build_search_citation(
    title: &str,
    content: &str,
    keywords: &[String],
) -> Option<SearchCitationData> {
    let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }

    let match_keyword = keywords
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|keyword| !keyword.is_empty())
        .find(|keyword| find_search_term_byte_index(&normalized, keyword).is_some());

    match match_keyword {
        Some(keyword) => Some(SearchCitationData {
            title: title.to_owned(),
            snippet: build_keyword_snippet(&normalized, keyword, 180),
        }),
        None if keywords.is_empty() => Some(SearchCitationData {
            title: title.to_owned(),
            snippet: truncate_chars(&normalized, 180),
        }),
        _ => None,
    }
}

fn build_keyword_snippet(content: &str, keyword: &str, max_chars: usize) -> String {
    let Some(byte_index) = find_search_term_byte_index(content, keyword) else {
        return truncate_chars(content, max_chars);
    };
    let match_char_index = content[..byte_index].chars().count();
    let context_before = max_chars / 3;
    let start_char = match_char_index.saturating_sub(context_before);
    let mut snippet = content
        .chars()
        .skip(start_char)
        .take(max_chars)
        .collect::<String>();

    if start_char > 0 {
        snippet = format!("...{snippet}");
    }
    if start_char + max_chars < content.chars().count() {
        snippet.push_str("...");
    }

    snippet
}

pub(super) fn find_search_term_byte_index(content: &str, term: &str) -> Option<usize> {
    let normalized_term = term.trim();
    if normalized_term.is_empty() {
        return None;
    }
    if normalized_term
        .chars()
        .all(|character| character.is_ascii_alphanumeric())
    {
        let normalized_content = content.to_ascii_lowercase();
        let normalized_term = normalized_term.to_ascii_lowercase();
        return normalized_content
            .match_indices(&normalized_term)
            .map(|(index, _)| index)
            .find(|index| {
                let bytes = normalized_content.as_bytes();
                let start_boundary = *index == 0 || !bytes[*index - 1].is_ascii_alphanumeric();
                let end = *index + normalized_term.len();
                let end_boundary = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
                start_boundary && end_boundary
            });
    }
    // 小写化可能展开字符，也可能改变字节宽度。将命中点映回原文，包括展开后的第二个字符。
    let folded = content
        .to_lowercase()
        .find(&normalized_term.to_lowercase())?;
    let mut offset = 0;
    content.char_indices().find_map(|(start, ch)| {
        offset += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        (offset > folded).then_some(start)
    })
}

/// 判断单个 ASCII 技术名是否必须由原始词法证据确认。
pub(crate) fn requires_exact_ascii_query_anchor(query: &str) -> bool {
    let normalized = query.trim();
    let is_ascii_term = normalized
        .chars()
        .all(|character| character.is_ascii_alphanumeric());
    is_ascii_term
        && ((1..=3).contains(&normalized.len())
            || ((1..=12).contains(&normalized.len())
                && normalized
                    .chars()
                    .any(|character| character.is_ascii_uppercase() || character.is_ascii_digit())))
}

pub(super) fn tokenize_query(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let segments = query
        .split(is_query_separator)
        .map(str::trim)
        .filter(|token| token.chars().count() >= 2)
        .collect::<Vec<_>>();
    for token in &segments {
        push_unique(&mut tokens, token);
    }

    for segment in segments {
        let chinese_chars = segment
            .chars()
            .filter(|character| is_cjk_character(*character))
            .collect::<Vec<_>>();
        for window in chinese_chars.windows(2) {
            let token = window.iter().collect::<String>();
            push_unique(&mut tokens, &token);
        }
    }

    if tokens.is_empty() {
        push_unique(&mut tokens, query);
    }

    tokens
}

pub(super) fn tokenize_query_coverage(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for segment in query
        .split(is_query_separator)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
    {
        let mut run = String::new();
        let mut run_is_cjk = None;
        for character in segment.chars() {
            let is_cjk = is_cjk_character(character);
            if !is_cjk && !character.is_ascii_alphanumeric() {
                push_query_coverage_run(&mut tokens, &mut run, run_is_cjk.unwrap_or(false));
                run_is_cjk = None;
                continue;
            }
            if run_is_cjk.is_some_and(|current| current != is_cjk) {
                push_query_coverage_run(&mut tokens, &mut run, run_is_cjk.unwrap_or(false));
            }
            run_is_cjk = Some(is_cjk);
            run.push(character);
        }
        push_query_coverage_run(&mut tokens, &mut run, run_is_cjk.unwrap_or(false));
    }
    if tokens.is_empty() {
        push_unique(&mut tokens, query);
    }
    tokens
}

fn push_query_coverage_run(tokens: &mut Vec<String>, run: &mut String, is_cjk: bool) {
    if run.is_empty() {
        return;
    }
    if !is_cjk {
        if run.chars().count() >= 2 {
            push_unique(tokens, run);
        }
        run.clear();
        return;
    }

    let characters = run.chars().collect::<Vec<_>>();
    let mut start = 0;
    while characters.len().saturating_sub(start) >= 2 {
        let remaining = characters.len() - start;
        let width = if remaining == 3 { 3 } else { 2 };
        let term = characters[start..start + width].iter().collect::<String>();
        push_unique(tokens, &term);
        start += width;
    }
    run.clear();
}

fn is_query_separator(character: char) -> bool {
    character.is_whitespace()
        || [
            ',', '，', '.', '。', ';', '；', '!', '！', '?', '？', '(', ')', '（', '）', '[', ']',
            '【', '】',
        ]
        .contains(&character)
}

fn is_cjk_character(character: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&character)
}

fn contains_token(tokens: &[String], needle: &str) -> bool {
    tokens
        .iter()
        .any(|token| token.eq_ignore_ascii_case(needle))
}

pub(super) fn search_result_uses_context(result: &AiSearchResultData) -> bool {
    result.reasons.iter().any(is_context_reason)
}

pub(super) fn search_result_uses_vector(result: &AiSearchResultData) -> bool {
    result
        .reasons
        .iter()
        .any(|reason| reason.label == "语义相似命中")
}

pub(super) fn is_context_reason(reason: &SearchMatchReasonData) -> bool {
    reason.label.starts_with("上下文") || reason.label == "上一轮结果命中"
}

pub(super) fn push_unique(values: &mut Vec<String>, value: &str) {
    let normalized = value.trim();
    if !normalized.is_empty() && !values.iter().any(|existing| existing == normalized) {
        values.push(normalized.to_owned());
    }
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    let mut result = value.chars().take(max_chars).collect::<String>();
    if value.chars().count() > max_chars {
        result.push_str("...");
    }
    result
}
